use circus_codegen::queries::{evaluations as q, jobsets as jobset_q};
use uuid::Uuid;

use crate::{
  db::{DbTransaction, PgPool, from_pg_timestamp, is_unique_violation},
  error::{CiError, Result},
  models::{
    CreateEvaluation,
    Evaluation,
    EvaluationStatus,
    EvaluationTriggerKind,
  },
};

#[derive(Clone, Copy)]
pub enum SourceOrder<'a> {
  Unchecked,
  First,
  After(&'a str),
  /// A forge-assigned revision number that only grows.
  Revision(i64),
}

impl SourceOrder<'_> {
  fn accepts(self, latest: Option<&q::GetSourceHead>) -> bool {
    match self {
      Self::Unchecked => true,
      Self::First => latest.is_none(),
      Self::After(previous) => {
        latest.is_none_or(|head| head.commit_hash == previous)
      },
      Self::Revision(revision) => {
        latest
          .and_then(|head| head.revision)
          .is_none_or(|latest| revision >= latest)
      },
    }
  }

  fn base_commit(self, latest_commit: Option<String>) -> Option<String> {
    match self {
      Self::Unchecked | Self::Revision(_) => latest_commit,
      Self::First => None,
      Self::After(previous) => Some(previous.to_owned()),
    }
  }

  const fn revision(self) -> Option<i64> {
    match self {
      Self::Revision(revision) => Some(revision),
      Self::Unchecked | Self::First | Self::After(_) => None,
    }
  }
}

impl TryFrom<q::EvaluationRow> for Evaluation {
  type Error = CiError;

  fn try_from(r: q::EvaluationRow) -> Result<Self> {
    Ok(Self {
      id:                 r.id,
      jobset_id:          r.jobset_id,
      commit_hash:        r.commit_hash,
      evaluation_time:    from_pg_timestamp(r.evaluation_time),
      status:             r.status.parse().map_err(CiError::Internal)?,
      error_message:      r.error_message,
      inputs_hash:        r.inputs_hash,
      trigger_kind:       r.trigger_kind.parse().map_err(CiError::Internal)?,
      hidden:             r.hidden,
      pr_number:          r.pr_number,
      pr_head_branch:     r.pr_head_branch,
      pr_base_branch:     r.pr_base_branch,
      pr_action:          r.pr_action,
      source_scope:       r.source_scope,
      superseded_by:      r.superseded_by,
      source_base_commit: r.source_base_commit,
      started_at:         r.started_at.map(from_pg_timestamp),
      finished_at:        r.finished_at.map(from_pg_timestamp),
      commit_subject:     r.commit_subject,
      attrs_done:         r.attrs_done,
      attrs_total:        r.attrs_total,
      claim_token:        r.claim_token,
      claimed_by:         r.claimed_by,
      lease_expires_at:   r.lease_expires_at.map(from_pg_timestamp),
    })
  }
}

/// Create a new evaluation in pending state.
///
/// # Errors
///
/// Returns error if database insert fails or evaluation already exists.
pub async fn create(
  pool: &PgPool,
  input: CreateEvaluation,
) -> Result<Evaluation> {
  create_with_kind(
    pool,
    input,
    EvaluationTriggerKind::SourceChange,
    EvaluationStatus::Pending,
    None,
    None,
  )
  .await
}

/// Create a manually-triggered evaluation in pending state.
///
/// # Errors
///
/// Returns error if database insert fails or evaluation already exists.
pub async fn create_manual(
  pool: &PgPool,
  input: CreateEvaluation,
) -> Result<Evaluation> {
  create_with_kind(
    pool,
    input,
    EvaluationTriggerKind::Manual,
    EvaluationStatus::Pending,
    None,
    None,
  )
  .await
}

/// Create a source-change poll evaluation that is already being processed.
///
/// # Errors
///
/// Returns error if database insert fails or evaluation already exists.
pub async fn create_running_source_change(
  pool: &PgPool,
  input: CreateEvaluation,
  source_scope: &str,
  claimed_by: &str,
  lease_secs: f64,
) -> Result<Evaluation> {
  create_automated(
    pool,
    input,
    EvaluationStatus::Running,
    source_scope,
    SourceOrder::Unchecked,
    Some((Uuid::new_v4(), claimed_by, lease_secs)),
  )
  .await
}

/// Enqueue an automated source evaluation and apply the jobset's latest-only
/// policy atomically.
///
/// # Errors
///
/// Returns an error if the jobset is missing, the evaluation already exists,
/// or the transaction fails.
pub async fn enqueue_source(
  pool: &PgPool,
  input: CreateEvaluation,
  source_scope: &str,
  source_order: SourceOrder<'_>,
) -> Result<Evaluation> {
  create_automated(
    pool,
    input,
    EvaluationStatus::Pending,
    source_scope,
    source_order,
    None,
  )
  .await
}

/// Create an interval-triggered evaluation that is already being processed.
///
/// Interval evaluations intentionally do not deduplicate on commit hash: each
/// interval tick is a fresh CI run for the same jobset state.
///
/// # Errors
///
/// Returns error if database insert fails.
pub async fn create_interval(
  pool: &PgPool,
  input: CreateEvaluation,
  claimed_by: &str,
  lease_secs: f64,
) -> Result<Evaluation> {
  create_with_kind(
    pool,
    input,
    EvaluationTriggerKind::Interval,
    EvaluationStatus::Running,
    None,
    Some((Uuid::new_v4(), claimed_by, lease_secs)),
  )
  .await
}

/// Queue a scheduled run.
///
/// # Errors
///
/// Returns error if database insert fails.
pub async fn create_scheduled(
  pool: &PgPool,
  input: CreateEvaluation,
) -> Result<Evaluation> {
  create_with_kind(
    pool,
    input,
    EvaluationTriggerKind::Schedule,
    EvaluationStatus::Pending,
    None,
    None,
  )
  .await
}

async fn create_with_kind(
  pool: &PgPool,
  input: CreateEvaluation,
  trigger_kind: EvaluationTriggerKind,
  status: EvaluationStatus,
  source_scope: Option<&str>,
  lease: Option<(Uuid, &str, f64)>,
) -> Result<Evaluation> {
  let (claim_token, claimed_by, lease_secs) = match lease {
    Some((token, owner, secs)) => (Some(token), Some(owner), Some(secs)),
    None => (None, None, None),
  };
  let client = pool.get().await?;
  let row = q::create_with_kind()
    .bind(
      &client,
      &input.jobset_id,
      &input.commit_hash,
      &status.as_db_str(),
      &trigger_kind.as_db_str(),
      &input.pr_number,
      &input.pr_head_branch,
      &input.pr_base_branch,
      &input.pr_action,
      &source_scope,
      &None::<&str>,
      &claim_token,
      &claimed_by,
      &lease_secs,
    )
    .one()
    .await
    .map_err(|e| {
      if is_unique_violation(&e) {
        CiError::Conflict(format!(
          "Evaluation for commit '{}' already exists in this jobset",
          input.commit_hash
        ))
      } else {
        CiError::Database(e)
      }
    })?;
  row.try_into()
}

async fn create_automated(
  pool: &PgPool,
  input: CreateEvaluation,
  status: EvaluationStatus,
  source_scope: &str,
  source_order: SourceOrder<'_>,
  lease: Option<(Uuid, &str, f64)>,
) -> Result<Evaluation> {
  let (claim_token, claimed_by, lease_secs) = match lease {
    Some((token, owner, secs)) => (Some(token), Some(owner), Some(secs)),
    None => (None, None, None),
  };
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;
  let only_build_latest = jobset_q::lock_latest_policy()
    .bind(&tx, &input.jobset_id)
    .opt()
    .await?
    .ok_or_else(|| {
      CiError::NotFound(format!("Jobset {} not found", input.jobset_id))
    })?;

  let scope = Some(source_scope);
  let latest = q::get_source_head()
    .bind(&tx, &input.jobset_id, &source_scope)
    .opt()
    .await?;
  if only_build_latest && !source_order.accepts(latest.as_ref()) {
    return Err(CiError::Conflict(format!(
      "Source update for '{source_scope}' is older than the current revision"
    )));
  }
  let source_base_commit =
    source_order.base_commit(latest.map(|head| head.commit_hash));
  let row = q::create_with_kind()
    .bind(
      &tx,
      &input.jobset_id,
      &input.commit_hash,
      &status.as_db_str(),
      &EvaluationTriggerKind::SourceChange.as_db_str(),
      &input.pr_number,
      &input.pr_head_branch,
      &input.pr_base_branch,
      &input.pr_action,
      &scope,
      &source_base_commit.as_deref(),
      &claim_token,
      &claimed_by,
      &lease_secs,
    )
    .one()
    .await
    .map_err(|error| {
      if is_unique_violation(&error) {
        CiError::Conflict(format!(
          "Evaluation for commit '{}' already exists in this jobset",
          input.commit_hash
        ))
      } else {
        CiError::Database(error)
      }
    })?;
  let evaluation = Evaluation::try_from(row)?;
  q::set_source_head()
    .bind(
      &tx,
      &evaluation.jobset_id,
      &source_scope,
      &evaluation.commit_hash,
      &source_order.revision(),
    )
    .await?;

  if only_build_latest {
    q::supersede_source_evaluations()
      .bind(&tx, &evaluation.id, &evaluation.jobset_id, &scope)
      .await?;
    q::cancel_superseded_builds()
      .bind(&tx, &evaluation.id, &evaluation.jobset_id, &scope)
      .await?;
  }

  tx.commit().await?;
  Ok(evaluation)
}

/// Get an evaluation by ID.
///
/// # Errors
///
/// Returns error if database query fails or evaluation not found.
pub async fn get(pool: &PgPool, id: Uuid) -> Result<Evaluation> {
  let client = pool.get().await?;
  q::get()
    .bind(&client, &id)
    .opt()
    .await?
    .ok_or_else(|| CiError::NotFound(format!("Evaluation {id} not found")))?
    .try_into()
}

/// Get an evaluation by ID, optionally allowing hidden rows.
///
/// # Errors
///
/// Returns error if database query fails or evaluation not found.
pub async fn get_visible(
  pool: &PgPool,
  id: Uuid,
  include_hidden: bool,
) -> Result<Evaluation> {
  let client = pool.get().await?;
  q::get_visible()
    .bind(&client, &id, &include_hidden)
    .opt()
    .await?
    .ok_or_else(|| CiError::NotFound(format!("Evaluation {id} not found")))?
    .try_into()
}

/// List all evaluations for a jobset.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_for_jobset(
  pool: &PgPool,
  jobset_id: Uuid,
) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  let rows = q::list_for_jobset().bind(&client, &jobset_id).all().await?;
  rows.into_iter().map(Evaluation::try_from).collect()
}

/// List evaluations with optional `jobset_id` and status filters, with
/// pagination.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_filtered(
  pool: &PgPool,
  jobset_id: Option<Uuid>,
  status: Option<&str>,
  limit: i64,
  offset: i64,
) -> Result<Vec<Evaluation>> {
  list_filtered_with_visibility(
    pool, jobset_id, status, None, limit, offset, false,
  )
  .await
}

/// List evaluations with optional filters, optionally including hidden rows.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_filtered_with_visibility(
  pool: &PgPool,
  jobset_id: Option<Uuid>,
  status: Option<&str>,
  commit_hash: Option<&str>,
  limit: i64,
  offset: i64,
  include_hidden: bool,
) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  let rows = q::list_filtered_with_visibility()
    .bind(
      &client,
      &jobset_id,
      &status,
      &commit_hash,
      &include_hidden,
      &limit,
      &offset,
    )
    .all()
    .await?;
  rows.into_iter().map(Evaluation::try_from).collect()
}

/// Count evaluations matching filter criteria.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn count_filtered(
  pool: &PgPool,
  jobset_id: Option<Uuid>,
  status: Option<&str>,
) -> Result<i64> {
  count_filtered_with_visibility(pool, jobset_id, status, None, false).await
}

/// Count evaluations matching filter criteria, optionally including hidden
/// rows.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn count_filtered_with_visibility(
  pool: &PgPool,
  jobset_id: Option<Uuid>,
  status: Option<&str>,
  commit_hash: Option<&str>,
  include_hidden: bool,
) -> Result<i64> {
  let client = pool.get().await?;
  Ok(
    q::count_filtered_with_visibility()
      .bind(&client, &jobset_id, &status, &commit_hash, &include_hidden)
      .one()
      .await?,
  )
}

/// Filters for the dashboard evaluation list. Name filters match
/// case-insensitive substrings (like the builds job filter); `commit` matches
/// a hash prefix.
#[derive(Debug, Clone, Copy, Default)]
pub struct EvaluationListFilter<'a> {
  pub project:        Option<&'a str>,
  pub jobset:         Option<&'a str>,
  pub commit:         Option<&'a str>,
  pub status:         Option<&'a str>,
  pub include_hidden: bool,
}

/// List evaluations for the dashboard list page, filtered by project/jobset
/// name, commit prefix, and status.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_page_filtered(
  pool: &PgPool,
  filter: EvaluationListFilter<'_>,
  limit: i64,
  offset: i64,
) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  let rows = q::list_page_filtered()
    .bind(
      &client,
      &filter.project,
      &filter.jobset,
      &filter.commit,
      &filter.status,
      &filter.include_hidden,
      &limit,
      &offset,
    )
    .all()
    .await?;
  rows.into_iter().map(Evaluation::try_from).collect()
}

/// Count evaluations matching [`EvaluationListFilter`].
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn count_page_filtered(
  pool: &PgPool,
  filter: EvaluationListFilter<'_>,
) -> Result<i64> {
  let client = pool.get().await?;
  Ok(
    q::count_page_filtered()
      .bind(
        &client,
        &filter.project,
        &filter.jobset,
        &filter.commit,
        &filter.status,
        &filter.include_hidden,
      )
      .one()
      .await?,
  )
}

/// Hide or unhide an evaluation in dashboard listings.
///
/// Hidden evaluations remain in the database and continue to count for build
/// history, but non-admin dashboard/API views omit them.
///
/// # Errors
///
/// Returns error if database update fails or evaluation not found.
pub async fn set_hidden(
  pool: &PgPool,
  id: Uuid,
  hidden: bool,
) -> Result<Evaluation> {
  let client = pool.get().await?;
  q::set_hidden()
    .bind(&client, &hidden, &id)
    .opt()
    .await?
    .ok_or_else(|| CiError::NotFound(format!("Evaluation {id} not found")))?
    .try_into()
}

/// Atomically transition an evaluation from `pending` to `running`.
/// Returns the updated row if the transition succeeded, or `None` if the
/// evaluation was no longer pending (already claimed, completed, or failed).
///
/// Used by the evaluator to claim push-driven work and avoid double-processing
/// when multiple NOTIFY wake-ups land for the same row.
///
/// # Errors
///
/// Returns error if database query fails.
/// Atomically claim a pending evaluation (or, when `allow_empty_completed` is
/// set, a completed evaluation with zero builds) with a fresh `claim_token`.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn try_claim(
  pool: &PgPool,
  id: Uuid,
  claimed_by: &str,
  lease_secs: f64,
  allow_empty_completed: bool,
) -> Result<Option<Evaluation>> {
  let claim_token = Uuid::new_v4();
  let client = pool.get().await?;
  q::try_claim()
    .bind(
      &client,
      &claim_token,
      &claimed_by,
      &lease_secs,
      &id,
      &allow_empty_completed,
    )
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()
}

/// Extend a running evaluation's lease while this evaluator still owns
/// `claim_token`.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn renew_lease(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
  lease_secs: f64,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::renew_lease()
      .bind(&client, &lease_secs, &id, &claim_token)
      .await?
      == 1,
  )
}

/// Update evaluation status and optional error message.
///
/// # Errors
///
/// Returns error if database update fails or evaluation not found.
pub async fn update_status(
  pool: &PgPool,
  id: Uuid,
  status: EvaluationStatus,
  error_message: Option<&str>,
) -> Result<Evaluation> {
  let client = pool.get().await?;
  q::update_status()
    .bind(&client, &status.as_db_str(), &error_message, &id)
    .opt()
    .await?
    .ok_or_else(|| CiError::NotFound(format!("Evaluation {id} not found")))?
    .try_into()
}

/// Finish an evaluation only while this evaluator still owns its running state.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn finish_running(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
  status: EvaluationStatus,
  error_message: Option<&str>,
) -> Result<Option<Evaluation>> {
  let client = pool.get().await?;
  q::finish_running()
    .bind(
      &client,
      &status.as_db_str(),
      &error_message,
      &id,
      &claim_token,
    )
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()
}

/// Remove a claimed source update that path filters excluded before it created
/// any builds.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn discard_filtered_running(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::discard_filtered_running()
      .bind(&client, &id, &claim_token)
      .await?
      == 1,
  )
}

/// Cancel an evaluation that has not reached a terminal state, along with its
/// unfinished builds.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn cancel(pool: &PgPool, id: Uuid) -> Result<Option<Evaluation>> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;
  let Some(row) = q::cancel().bind(&tx, &id).opt().await? else {
    return Ok(None);
  };
  q::cancel_unfinished_builds()
    .bind(&tx, &"evaluation cancelled", &id)
    .await?;
  tx.commit().await?;
  Evaluation::try_from(row).map(Some)
}

/// List source evaluations in `source_scope` that are running or still have
/// unfinished builds.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn list_unfinished_source(
  pool: &PgPool,
  jobset_id: Uuid,
  source_scope: &str,
) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  q::list_unfinished_source()
    .bind(&client, &jobset_id, &source_scope)
    .all()
    .await?
    .into_iter()
    .map(Evaluation::try_from)
    .collect()
}

/// Cancel an evaluation and its unfinished builds, recording `reason` on both.
///
/// # Errors
///
/// Returns an error if the database transaction fails.
pub async fn cancel_with_builds(
  pool: &PgPool,
  id: Uuid,
  reason: &str,
) -> Result<()> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;
  q::cancel_with_reason().bind(&tx, &reason, &id).await?;
  q::cancel_unfinished_builds()
    .bind(&tx, &reason, &id)
    .await?;
  tx.commit().await?;
  Ok(())
}

/// Requeue a cancelled, failed, or timed-out evaluation, or a completed one
/// with failed builds, keeping its running and succeeded builds for the new
/// attempt. The re-evaluation instantiates the dropped builds' derivations
/// again and forgets their cached failures and the Gerrit verdict of their
/// patchset, so the new attempt votes. A disabled jobset rejects the restart,
/// and a retained one-shot jobset is re-enabled.
///
/// # Errors
///
/// Returns an error if the database transaction fails.
pub async fn restart(pool: &PgPool, id: Uuid) -> Result<Option<Evaluation>> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;
  let evaluation = q::restart_requeue()
    .bind(&tx, &id)
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()?;

  if evaluation.is_some() {
    q::restart_forget_failed_paths().bind(&tx, &id).await?;
    q::restart_delete_builds().bind(&tx, &id).await?;
    q::restart_reenable_one_shot().bind(&tx, &id).await?;
    q::restart_forget_verdict().bind(&tx, &id).await?;
  }
  tx.commit().await?;
  Ok(evaluation)
}

/// Lock a running evaluation before atomically persisting its result.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn lock_running(
  tx: &DbTransaction<'_>,
  id: Uuid,
  claim_token: Uuid,
) -> Result<bool> {
  Ok(
    q::lock_running()
      .bind(tx, &id, &claim_token)
      .opt()
      .await?
      .is_some(),
  )
}

/// Finish a locked running evaluation within its result transaction.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn finish_running_in_transaction(
  tx: &DbTransaction<'_>,
  id: Uuid,
  claim_token: Uuid,
  status: EvaluationStatus,
  error_message: Option<&str>,
) -> Result<bool> {
  Ok(
    q::finish_running()
      .bind(tx, &status.as_db_str(), &error_message, &id, &claim_token)
      .opt()
      .await?
      .is_some(),
  )
}

/// Return whether an evaluator should cancel its currently-running work.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn is_cancelled(pool: &PgPool, id: Uuid) -> Result<bool> {
  let client = pool.get().await?;
  let status: Option<String> = q::status_of().bind(&client, &id).opt().await?;
  Ok(
    status
      .is_some_and(|status| status == EvaluationStatus::Cancelled.as_db_str()),
  )
}

/// Get the latest completed evaluation for a jobset.
///
/// Only completed evaluations are returned. Failed or running evaluations are
/// excluded so that a previously-failed evaluation does not permanently block
/// re-evaluation of the same commit via the inputs-hash cache check.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_latest(
  pool: &PgPool,
  jobset_id: Uuid,
) -> Result<Option<Evaluation>> {
  let client = pool.get().await?;
  q::get_latest()
    .bind(&client, &jobset_id)
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()
}

/// Set the inputs hash for an evaluation (used for eval caching).
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn set_inputs_hash(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
  hash: &str,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::set_inputs_hash()
      .bind(&client, &hash, &id, &claim_token)
      .await?
      == 1,
  )
}

/// # Errors
///
/// Returns error if database update fails.
pub async fn set_commit_subject(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
  subject: &str,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::set_commit_subject()
      .bind(&client, &subject, &id, &claim_token)
      .await?
      == 1,
  )
}

/// # Errors
///
/// Returns error if database update fails.
pub async fn set_progress(
  pool: &PgPool,
  id: Uuid,
  claim_token: Uuid,
  attrs_done: Option<i32>,
  attrs_total: Option<i32>,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::set_progress()
      .bind(&client, &attrs_done, &attrs_total, &id, &claim_token)
      .await?
      == 1,
  )
}

/// Check if an evaluation with the same `inputs_hash` already exists for this
/// jobset.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_by_inputs_hash(
  pool: &PgPool,
  jobset_id: Uuid,
  inputs_hash: &str,
) -> Result<Option<Evaluation>> {
  let client = pool.get().await?;
  q::get_by_inputs_hash()
    .bind(&client, &jobset_id, &inputs_hash)
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()
}

/// Count total evaluations.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn count(pool: &PgPool) -> Result<i64> {
  let client = pool.get().await?;
  Ok(q::count().bind(&client).one().await?)
}

/// List all pending evaluations, oldest first. The evaluator drains
/// this queue every cycle: each row is push-driven work (webhook commit
/// or `/evaluations/trigger` call) that must run at its declared
/// `commit_hash`, independent of jobset polling.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_pending(pool: &PgPool) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  let rows = q::list_pending().bind(&client).all().await?;
  rows.into_iter().map(Evaluation::try_from).collect()
}

/// List jobset IDs with at least one pending evaluation.
///
/// Used by the evaluator to find jobsets that have explicit push-driven
/// work waiting (webhook commits, manual /evaluations/trigger calls).
/// These bypass the periodic `check_interval` poll because the work was
/// pushed in, not discovered by git polling.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_jobsets_with_pending(pool: &PgPool) -> Result<Vec<Uuid>> {
  let client = pool.get().await?;
  Ok(q::list_jobsets_with_pending().bind(&client).all().await?)
}

/// Get an evaluation by `jobset_id` and `commit_hash`.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_by_jobset_and_commit(
  pool: &PgPool,
  jobset_id: Uuid,
  commit_hash: &str,
) -> Result<Option<Evaluation>> {
  let client = pool.get().await?;
  q::get_by_jobset_and_commit()
    .bind(&client, &jobset_id, &commit_hash)
    .opt()
    .await?
    .map(Evaluation::try_from)
    .transpose()
}

/// Project and jobset identity for an evaluation, used to annotate build
/// listings without a per-build join.
#[derive(Debug, Clone)]
pub struct BuildContext {
  pub evaluation_id: Uuid,
  pub project_id:    Uuid,
  pub project_name:  String,
  pub jobset_id:     Uuid,
  pub jobset_name:   String,
}

/// Resolve project and jobset context for a set of evaluation IDs.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_build_contexts(
  pool: &PgPool,
  evaluation_ids: &[Uuid],
) -> Result<Vec<BuildContext>> {
  if evaluation_ids.is_empty() {
    return Ok(Vec::new());
  }
  let client = pool.get().await?;
  let rows = q::get_build_contexts()
    .bind(&client, &evaluation_ids)
    .all()
    .await?;
  Ok(
    rows
      .into_iter()
      .map(|r| {
        BuildContext {
          evaluation_id: r.evaluation_id,
          project_id:    r.project_id,
          project_name:  r.project_name,
          jobset_id:     r.jobset_id,
          jobset_name:   r.jobset_name,
        }
      })
      .collect(),
  )
}

/// Recover running evaluations whose claim is older than `deadline_secs`.
///
/// A row can only stay running that long if the evaluator that claimed it
/// died before finishing, so it is requeued as pending. After three
/// orphanings the row is marked failed instead to keep a crash-inducing
/// evaluation from cycling forever.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn sweep_orphaned(
  pool: &PgPool,
  deadline_secs: f64,
) -> Result<Vec<Evaluation>> {
  let client = pool.get().await?;
  let rows = q::sweep_orphaned()
    .bind(&client, &deadline_secs)
    .all()
    .await?;
  rows.into_iter().map(Evaluation::try_from).collect()
}
