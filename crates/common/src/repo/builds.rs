use std::{
  collections::{BTreeMap, HashMap, HashSet},
  path::PathBuf,
  time::Duration,
};

use circus_codegen::queries::builds as q;
use jiff::Timestamp;
use serde::Serialize;
use tokio_postgres::types::Json;
use uuid::Uuid;

use crate::{
  db::{
    DbTransaction,
    GenericClient,
    PgPool,
    from_pg_timestamp,
    is_unique_violation,
    to_pg_timestamp,
  },
  error::{CiError, Result},
  models::{
    Build,
    BuildKind,
    BuildStats,
    BuildStatus,
    CreateBuild,
    DEPENDENCY_JOB_PREFIX,
    EFFECT_OUTCOME_UNKNOWN_ERROR,
  },
};

impl TryFrom<q::BuildRow> for Build {
  type Error = CiError;

  fn try_from(r: q::BuildRow) -> Result<Self> {
    let status = r.status.parse::<BuildStatus>().map_err(|e| {
      CiError::Internal(format!("build {} in the database has {e}", r.id))
    })?;
    let kind = r.kind.parse::<BuildKind>().map_err(|e| {
      CiError::Internal(format!("build {} in the database has {e}", r.id))
    })?;
    Ok(Self {
      id: r.id,
      evaluation_id: r.evaluation_id,
      job_name: r.job_name,
      drv_path: r.drv_path,
      status,
      started_at: r.started_at.map(from_pg_timestamp),
      completed_at: r.completed_at.map(from_pg_timestamp),
      log_path: r.log_path,
      build_output_path: r.build_output_path,
      error_message: r.error_message,
      system: r.system,
      priority: r.priority,
      retry_count: r.retry_count,
      attempt: r.attempt,
      max_retries: r.max_retries,
      notification_pending_since: r
        .notification_pending_since
        .map(from_pg_timestamp),
      created_at: from_pg_timestamp(r.created_at),
      outputs: r.outputs,
      is_aggregate: r.is_aggregate,
      constituents: r.constituents,
      builder_id: r.builder_id,
      agent_machine_id: r.agent_machine_id,
      signed: r.signed,
      keep: r.keep,
      is_fod: r.is_fod,
      fod_hash: r.fod_hash,
      meta_description: r.meta_description,
      meta_license: r.meta_license,
      meta_homepage: r.meta_homepage,
      meta_maintainers: r.meta_maintainers,
      required_features: r.required_features,
      effective_features: r.effective_features,
      closure_size: r.closure_size,
      kind,
    })
  }
}

impl From<q::GetStats> for BuildStats {
  fn from(r: q::GetStats) -> Self {
    Self {
      total_builds:         r.total_builds,
      completed_builds:     r.completed_builds,
      failed_builds:        r.failed_builds,
      running_builds:       r.running_builds,
      pending_builds:       r.pending_builds,
      avg_duration_seconds: r.avg_duration_seconds,
    }
  }
}

/// Create a new build record in pending state.
///
/// # Errors
///
/// Returns error if database insert fails or job already exists.
pub async fn create(pool: &PgPool, input: CreateBuild) -> Result<Build> {
  let client = pool.get().await?;
  create_with(&client, input).await
}

/// Create a new build record within an existing transaction.
///
/// # Errors
///
/// Returns an error if database insert fails or job already exists.
pub async fn create_in_transaction(
  tx: &DbTransaction<'_>,
  input: CreateBuild,
) -> Result<Build> {
  create_with(tx, input).await
}

async fn create_with<C: GenericClient>(
  client: &C,
  input: CreateBuild,
) -> Result<Build> {
  let is_aggregate = input.is_aggregate.unwrap_or(false);
  let is_fod = input.is_fod.unwrap_or(false);
  let row = q::create()
    .bind(
      client,
      &input.evaluation_id,
      &input.job_name,
      &input.drv_path,
      &input.system,
      &input.outputs,
      &is_aggregate,
      &input.constituents,
      &is_fod,
      &input.fod_hash,
      &input.meta_description,
      &input.meta_license,
      &input.meta_homepage,
      &input.meta_maintainers,
      &input.required_features,
      &input.kind.as_db_str(),
    )
    .one()
    .await
    .map_err(|e| {
      if is_unique_violation(&e) {
        CiError::Conflict(format!(
          "Build for job '{}' already exists in this evaluation",
          input.job_name
        ))
      } else {
        CiError::Database(e)
      }
    })?;
  Build::try_from(row)
}

/// Delete a build within an existing transaction.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn delete_in_transaction(
  tx: &DbTransaction<'_>,
  id: Uuid,
) -> Result<()> {
  q::delete().bind(tx, &id).await?;
  Ok(())
}

/// Delete an evaluation's builds that neither appear in `kept` nor are a
/// dependency of one, within an existing transaction.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn delete_unreached_in_transaction(
  tx: &DbTransaction<'_>,
  evaluation_id: Uuid,
  kept: &[Uuid],
) -> Result<u64> {
  Ok(
    q::delete_unreached()
      .bind(tx, &kept, &evaluation_id)
      .await?,
  )
}

/// Give a dependency build the name and metadata of the job that turned out to
/// share its derivation.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn adopt_dependency_in_transaction(
  tx: &DbTransaction<'_>,
  id: Uuid,
  input: &CreateBuild,
) -> Result<Build> {
  let row = q::adopt_dependency()
    .bind(
      tx,
      &input.job_name,
      &input.meta_description,
      &input.meta_license,
      &input.meta_homepage,
      &input.meta_maintainers,
      &id,
    )
    .one()
    .await?;
  Build::try_from(row)
}

/// Claim non-aggregate, top-level builds that have not yet dispatched their
/// build-created (or adopted-finished) notification.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn claim_unnotified_created(
  pool: &PgPool,
  limit: i64,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::claim_unnotified_created()
    .bind(&client, &DEPENDENCY_JOB_PREFIX, &limit)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Find a succeeded build by derivation path (for build result caching).
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_completed_by_drv_path(
  pool: &PgPool,
  drv_path: &str,
) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::get_completed_by_drv_path()
    .bind(&client, &drv_path)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// Resolve the project a build belongs to.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn project_id_for_build(
  pool: &PgPool,
  id: Uuid,
) -> Result<Option<Uuid>> {
  let client = pool.get().await?;
  Ok(q::project_id_for_build().bind(&client, &id).opt().await?)
}

/// The build timeout its jobset overrides the global one with, in seconds.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn jobset_build_timeout(
  pool: &PgPool,
  id: Uuid,
) -> Result<Option<i32>> {
  let client = pool.get().await?;
  Ok(
    q::jobset_build_timeout_for_build()
      .bind(&client, &id)
      .opt()
      .await?
      .flatten(),
  )
}

/// Get a build by ID.
///
/// # Errors
///
/// Returns error if database query fails or build not found.
pub async fn get(pool: &PgPool, id: Uuid) -> Result<Build> {
  let client = pool.get().await?;
  q::get()
    .bind(&client, &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()?
    .ok_or_else(|| CiError::NotFound(format!("Build {id} not found")))
}

/// List all builds for a given evaluation.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_for_evaluation(
  pool: &PgPool,
  evaluation_id: Uuid,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_for_evaluation()
    .bind(&client, &evaluation_id)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Whether any build of the evaluation is still pending or running.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn has_active_for_evaluation(
  pool: &PgPool,
  evaluation_id: Uuid,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::has_active_for_evaluation()
      .bind(&client, &evaluation_id)
      .one()
      .await?,
  )
}

/// List builds for a jobset across a bounded set of evaluations.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_for_jobset_evaluations(
  pool: &PgPool,
  jobset_id: Uuid,
  evaluation_ids: &[Uuid],
) -> Result<Vec<Build>> {
  if evaluation_ids.is_empty() {
    return Ok(Vec::new());
  }

  let client = pool.get().await?;
  let rows = q::list_for_jobset_evaluations()
    .bind(&client, &jobset_id, &evaluation_ids)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// A builder the queue runner can hand work to right now, as seen by
/// [`list_pending`].
#[derive(Debug, Serialize)]
pub struct BuildVenue<'a> {
  pub systems:            &'a [String],
  pub supported_features: &'a [String],
  pub mandatory_features: &'a [String],
  /// Builds without a system run only on the runner host.
  pub runs_systemless:    bool,
}

/// List pending builds some venue can take, plus any older than
/// `unsupported_before`, prioritizing constrained jobs before fungible ones so
/// scarce builder capabilities are reserved for the work that needs them.
///
/// `schedulable_capacity` is the fair-share denominator, so it needs to
/// include agent slots as well as local workers.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn list_pending(
  pool: &PgPool,
  venues: &[BuildVenue<'_>],
  unsupported_before: Option<Timestamp>,
  limit: i64,
  schedulable_capacity: i32,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_pending()
    .bind(
      &client,
      &Json(venues),
      &unsupported_before.map(to_pg_timestamp),
      &schedulable_capacity,
      &limit,
    )
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Pending builds with a dependency that finished without succeeding.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn list_pending_with_failed_deps(
  pool: &PgPool,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_pending_with_failed_deps()
    .bind(&client)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Mark a pending build `dependency_failed`. Returns `None` when no
/// dependency is failed anymore, so a racing restart wins.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn complete_dependency_failed(
  pool: &PgPool,
  id: Uuid,
  error_message: &str,
) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::complete_dependency_failed()
    .bind(&client, &Some(error_message), &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// Whether an effect of the project is running for another evaluation.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn project_has_running_effect(
  pool: &PgPool,
  project_id: Uuid,
  evaluation_id: Uuid,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::project_has_running_effect()
      .bind(&client, &project_id, &evaluation_id)
      .one()
      .await?,
  )
}

/// Whether the agent-active IDs include an effect from another evaluation of
/// this project.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn project_has_active_effect_among(
  pool: &PgPool,
  project_id: Uuid,
  evaluation_id: Uuid,
  active_build_ids: &[Uuid],
) -> Result<bool> {
  if active_build_ids.is_empty() {
    return Ok(false);
  }
  let client = pool.get().await?;
  Ok(
    q::project_has_active_effect_among()
      .bind(&client, &active_build_ids, &project_id, &evaluation_id)
      .one()
      .await?,
  )
}

/// Atomically claim a pending build by setting it to running. The advisory
/// lock and the running twin check keep duplicate pending builds of one
/// `drv_path` from both dispatching.
///
/// # Returns
///
/// Returns `None` if the build was already claimed by another worker.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn start(pool: &PgPool, id: Uuid) -> Result<Option<Build>> {
  start_with_agent(pool, id, Uuid::nil()).await
}

/// Atomically claim a pending build and record its selected agent.
///
/// # Returns
///
/// Returns `None` if the build was already claimed by another worker.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn start_with_agent(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::start()
    .bind(&client, &id, &machine_id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// Record that a build-start notification has been attempted.
///
/// Requeues keep this marker because they are infrastructure retries, whereas
/// manual restarts clear it because they are user-visible new runs.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn mark_started_notified(pool: &PgPool, id: Uuid) -> Result<bool> {
  let client = pool.get().await?;
  let claimed = q::mark_started_notified().bind(&client, &id).opt().await?;
  Ok(claimed.is_some())
}

/// Return a running build to the pending queue without counting a retry.
///
/// Use this for infrastructure loss rather than build failure. The status
/// guard protects builds that finished or were cancelled meanwhile.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn requeue(pool: &PgPool, id: Uuid) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::requeue()
    .bind(&client, &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// Count an agent lost while running the build, returning the new total.
///
/// # Returns
///
/// Returns `None` if the build is no longer running.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn record_agent_loss(pool: &PgPool, id: Uuid) -> Result<Option<i32>> {
  let client = pool.get().await?;
  Ok(q::record_agent_loss().bind(&client, &id).opt().await?)
}

/// Quarantine a running effect whose outcome became unknowable.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn quarantine_effect(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
  attempt: i32,
  error_message: &str,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::quarantine_effect()
      .bind(&client, &error_message, &id, &machine_id, &attempt)
      .opt()
      .await?
      .is_some(),
  )
}

/// Return a failed build to the pending queue, counting a retry and clearing
/// dispatch-time effective features so they are recomputed on redispatch.
///
/// # Returns
///
/// Returns `false` if the build is no longer running, e.g. it was cancelled
/// mid-dispatch.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn retry(pool: &PgPool, id: Uuid) -> Result<bool> {
  let client = pool.get().await?;
  Ok(q::retry().bind(&client, &id).await? == 1)
}

/// Mark a regular build as completed with final status and outputs.
///
/// # Returns
///
/// Returns `None` if the build is no longer pending or running, e.g. it was
/// cancelled mid-dispatch.
///
/// # Errors
///
/// Returns an error if the database update fails.
pub async fn complete(
  pool: &PgPool,
  id: Uuid,
  status: BuildStatus,
  log_path: Option<&str>,
  build_output_path: Option<&str>,
  error_message: Option<&str>,
) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::complete()
    .bind(
      &client,
      &status.as_db_str(),
      &log_path,
      &build_output_path,
      &error_message,
      &id,
    )
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// Atomically finish a build only while it is still pending.
///
/// # Errors
///
/// Returns an error if the database update fails or the build is no longer
/// pending.
pub async fn complete_pending(
  pool: &PgPool,
  id: Uuid,
  status: BuildStatus,
  log_path: Option<&str>,
  build_output_path: Option<&str>,
  error_message: Option<&str>,
) -> Result<Build> {
  let client = pool.get().await?;
  q::complete_pending()
    .bind(
      &client,
      &status.as_db_str(),
      &log_path,
      &build_output_path,
      &error_message,
      &id,
    )
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()?
    .ok_or_else(|| {
      CiError::NotFound(format!("Build {id} not found or no longer pending"))
    })
}

/// List pending builds in scheduler order: highest priority first, then
/// constrained builds before fungible builds, then oldest first. Mirrors the
/// ordering the queue runner uses (minus the share-deficit factor, which
/// depends on live worker counts) so the dashboard queue page can show builds
/// in the order they will be picked.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_pending_in_scheduler_order(
  pool: &PgPool,
  limit: i64,
  offset: i64,
) -> Result<Vec<Build>> {
  list_pending_in_scheduler_order_filtered(pool, None, None, limit, offset)
    .await
}

/// Pending builds in scheduler order, optionally narrowed by system and a
/// case-insensitive job-name substring.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_pending_in_scheduler_order_filtered(
  pool: &PgPool,
  system: Option<&str>,
  job_name: Option<&str>,
  limit: i64,
  offset: i64,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_pending_in_scheduler_order()
    .bind(&client, &system, &job_name, &limit, &offset)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// List up to 512 pending builds for any of the given systems, in dispatch
/// priority order. Used by the ephemeral-agent autoscaler to estimate demand.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn list_pending_for_systems(
  pool: &PgPool,
  systems: &[String],
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_pending_for_systems()
    .bind(&client, &systems)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// How many pending builds for `system` require each system feature.
///
/// This is used by capability-preserving scheduling to decide which builder
/// capabilities are currently contended, so a versatile builder is not handed
/// fungible work while a build that needs one of its scarce features is queued.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn pending_feature_demand(
  pool: &PgPool,
  system: &str,
) -> Result<HashMap<String, i64>> {
  let client = pool.get().await?;
  let rows = q::pending_feature_demand()
    .bind(&client, &system)
    .all()
    .await?;
  Ok(
    rows
      .into_iter()
      .map(|row| (row.feature, row.builds))
      .collect(),
  )
}

/// Atomically increment a pending build's priority by `delta`. The row is
/// only updated if the build is still in the pending state, so a build
/// the scheduler has already claimed is left alone.
///
/// # Returns
///
/// The updated `Build` row, or `None` if the build does not exist or is
/// no longer pending.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn bump_priority(
  pool: &PgPool,
  id: Uuid,
  delta: i32,
) -> Result<Option<Build>> {
  let client = pool.get().await?;
  q::bump_priority()
    .bind(&client, &delta, &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()
}

/// List recent builds ordered by creation time.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_recent(pool: &PgPool, limit: i64) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_recent().bind(&client, &limit).all().await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// List a page of builds for a project, newest first.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_for_project(
  pool: &PgPool,
  project_id: Uuid,
  limit: i64,
  offset: i64,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_for_project()
    .bind(&client, &project_id, &limit, &offset)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// The newest top-level job builds of a project, skipping dependency builds.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_recent_jobs_for_project(
  pool: &PgPool,
  project_id: Uuid,
  limit: i64,
  include_hidden: bool,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_recent_jobs_for_project()
    .bind(
      &client,
      &project_id,
      &DEPENDENCY_JOB_PREFIX,
      &include_hidden,
      &limit,
    )
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

pub struct ProjectBuildSummary {
  pub failing: i64,
  pub queued:  i64,
  pub systems: Vec<String>,
}

/// Count a project's failing and queued builds and collect their systems.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn project_summary(
  pool: &PgPool,
  project_id: Uuid,
  failed_statuses: &[BuildStatus],
) -> Result<ProjectBuildSummary> {
  let failed_statuses: Vec<&str> = failed_statuses
    .iter()
    .map(|status| status.as_db_str())
    .collect();
  let client = pool.get().await?;
  let row = q::project_build_summary()
    .bind(&client, &failed_statuses, &project_id)
    .one()
    .await?;
  Ok(ProjectBuildSummary {
    failing: row.failing,
    queued:  row.queued,
    systems: row.systems,
  })
}

/// The first failing build of a job since its most recent success on the
/// same branch.
pub struct BrokeIn {
  pub build_id:              Uuid,
  pub commit_hash:           String,
  pub commit_subject:        Option<String>,
  pub last_success_build_id: Uuid,
  pub last_success_commit:   String,
}

/// Find where the job of a failed branch build started failing.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn broke_in(pool: &PgPool, id: Uuid) -> Result<Option<BrokeIn>> {
  let client = pool.get().await?;
  let row = q::broke_in().bind(&client, &id).opt().await?;
  Ok(row.map(|found| {
    BrokeIn {
      build_id:              found.build_id,
      commit_hash:           found.commit_hash,
      commit_subject:        found.commit_subject,
      last_success_build_id: found.last_success_build_id,
      last_success_commit:   found.last_success_commit,
    }
  }))
}

/// An earlier finished build of the same job.
#[derive(Debug, Clone, Serialize)]
pub struct JobHistoryEntry {
  pub build_id:        Uuid,
  pub status:          BuildStatus,
  pub commit_hash:     String,
  pub evaluation_time: Timestamp,
  pub started_at:      Option<Timestamp>,
  pub completed_at:    Option<Timestamp>,
  pub closure_size:    Option<i64>,
}

/// List the finished builds of a branch build's job from earlier
/// evaluations, newest first.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn job_history(
  pool: &PgPool,
  id: Uuid,
  limit: i64,
) -> Result<Vec<JobHistoryEntry>> {
  let client = pool.get().await?;
  let rows = q::job_history().bind(&client, &id, &limit).all().await?;
  rows
    .into_iter()
    .map(|row| {
      let status = row.status.parse::<BuildStatus>().map_err(|error| {
        CiError::Internal(format!(
          "build {} in the database has {error}",
          row.build_id
        ))
      })?;
      Ok(JobHistoryEntry {
        build_id: row.build_id,
        status,
        commit_hash: row.commit_hash,
        evaluation_time: from_pg_timestamp(row.evaluation_time),
        started_at: row.started_at.map(from_pg_timestamp),
        completed_at: row.completed_at.map(from_pg_timestamp),
        closure_size: row.closure_size,
      })
    })
    .collect()
}

/// How long each build is expected to take, in seconds, from the job's real
/// runs in the last 200 evaluations of the same jobset and system. Runs that
/// reused an earlier build's output are skipped. Builds with no such runs, or a
/// usual time under a second, are absent.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn expected_durations(
  pool: &PgPool,
  ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>> {
  let client = pool.get().await?;
  let rows = q::expected_durations().bind(&client, &ids).all().await?;
  Ok(
    rows
      .into_iter()
      .map(|row| (row.build_id, row.expected_secs))
      .collect(),
  )
}

/// # Errors
///
/// Returns error if database update fails.
pub async fn set_closure_size(
  pool: &PgPool,
  id: Uuid,
  closure_size: i64,
) -> Result<()> {
  let client = pool.get().await?;
  q::set_closure_size()
    .bind(&client, &closure_size, &id)
    .await?;
  Ok(())
}

/// Get aggregate build statistics.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_stats(pool: &PgPool) -> Result<BuildStats> {
  let client = pool.get().await?;
  match q::get_stats().bind(&client).opt().await {
    Ok(Some(stats)) => Ok(BuildStats::from(stats)),
    Ok(None) => {
      tracing::warn!(
        "build_stats view returned no rows, returning default stats"
      );
      Ok(BuildStats::default())
    },
    Err(e) => {
      tracing::error!(error = %e, "Failed to fetch build stats");
      Err(CiError::Database(e))
    },
  }
}

/// Reset regular builds left in `running`, excluding IDs known to still be
/// active in the current runner process. Builds on an agent stay unless
/// `reset_agent_builds`, so a restarted runner can wait for their agents to
/// reattach them.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn reset_orphaned_excluding(
  pool: &PgPool,
  older_than_secs: i64,
  excluded_ids: &[Uuid],
  reset_agent_builds: bool,
) -> Result<u64> {
  let client = pool.get().await?;
  Ok(
    q::reset_orphaned()
      .bind(
        &client,
        &older_than_secs,
        &excluded_ids,
        &reset_agent_builds,
      )
      .await?,
  )
}

/// Reset regular builds left in `running` by a crashed runner.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn reset_orphaned(
  pool: &PgPool,
  older_than_secs: i64,
) -> Result<u64> {
  reset_orphaned_excluding(pool, older_than_secs, &[], true).await
}

/// List builds matching optional filters, with pagination.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_filtered(
  pool: &PgPool,
  evaluation_id: Option<Uuid>,
  status: Option<&str>,
  system: Option<&str>,
  job_name: Option<&str>,
  kind: Option<&str>,
  limit: i64,
  offset: i64,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_filtered()
    .bind(
      &client,
      &evaluation_id,
      &status,
      &system,
      &job_name,
      &kind,
      &limit,
      &offset,
    )
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Count builds matching filter criteria.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn count_filtered(
  pool: &PgPool,
  evaluation_id: Option<Uuid>,
  status: Option<&str>,
  system: Option<&str>,
  job_name: Option<&str>,
  kind: Option<&str>,
) -> Result<i64> {
  let client = pool.get().await?;
  Ok(
    q::count_filtered()
      .bind(&client, &evaluation_id, &status, &system, &job_name, &kind)
      .one()
      .await?,
  )
}

/// Return the subset of the given build IDs that were cancelled or deleted.
/// Used by the cancel-checker loop to stop builds that no longer should run.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_cancelled_among(
  pool: &PgPool,
  build_ids: &[Uuid],
) -> Result<Vec<Uuid>> {
  if build_ids.is_empty() {
    return Ok(Vec::new());
  }
  let client = pool.get().await?;
  Ok(
    q::get_cancelled_among()
      .bind(&client, &build_ids)
      .all()
      .await?,
  )
}

/// Cancel a build.
///
/// # Errors
///
/// Returns error if database update fails or build not in cancellable state.
pub async fn cancel(pool: &PgPool, id: Uuid) -> Result<Build> {
  let client = pool.get().await?;
  q::cancel()
    .bind(&client, &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()?
    .ok_or_else(|| {
      CiError::NotFound(format!(
        "Build {id} not found or not in a cancellable state"
      ))
    })
}

/// Cancel a build and all its transitive dependents.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn cancel_cascade(pool: &PgPool, id: Uuid) -> Result<Vec<Build>> {
  // Cancel the target build
  let mut cancelled = match cancel(pool, id).await {
    Ok(build) => vec![build],
    Err(CiError::NotFound(_)) => return Ok(Vec::new()),
    Err(e) => return Err(e),
  };

  // Find and cancel all dependents recursively
  let mut to_cancel: Vec<Uuid> = vec![id];
  while let Some(build_id) = to_cancel.pop() {
    let dependents = {
      let client = pool.get().await?;
      q::cancel_cascade_dependents()
        .bind(&client, &build_id)
        .all()
        .await?
    };

    for dep_id in dependents {
      match cancel(pool, dep_id).await {
        Ok(build) => {
          to_cancel.push(dep_id);
          cancelled.push(build);
        },
        Err(CiError::NotFound(_)) => {},
        Err(e) => return Err(e),
      }
    }
  }

  Ok(cancelled)
}

/// Restart a build by resetting any terminal state to pending.
/// Transitive dependents that were marked `dependency_failed` because of this
/// build are returned to pending as well.
///
/// # Errors
///
/// Returns error if database update fails or build not in restartable state.
pub async fn restart(pool: &PgPool, id: Uuid) -> Result<Build> {
  let build = {
    let client = pool.get().await?;
    q::restart()
      .bind(&client, &id)
      .opt()
      .await?
      .map(Build::try_from)
      .transpose()?
      .ok_or_else(|| {
        CiError::NotFound(format!(
          "Build {id} not found or not in a restartable state"
        ))
      })?
  };

  let revived = {
    let client = pool.get().await?;
    q::reset_dependency_failed_dependents()
      .bind(&client, &id)
      .all()
      .await?
  };
  if !revived.is_empty() {
    tracing::info!(
      build_id = %id,
      count = revived.len(),
      "Returned dependency-failed dependents to pending"
    );
  }

  if let Err(e) =
    super::failed_paths_cache::invalidate(pool, &build.drv_path).await
  {
    tracing::warn!(build_id = %id, "Failed to invalidate failed paths cache: {e}");
  }

  Ok(build)
}

/// Persist the dispatch-time effective features for a build.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn set_effective_features(
  pool: &PgPool,
  id: Uuid,
  features: &[String],
) -> Result<()> {
  let client = pool.get().await?;
  q::set_effective_features()
    .bind(&client, &features, &id)
    .await?;
  Ok(())
}

/// Mark a build's outputs as signed.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn mark_signed(pool: &PgPool, id: Uuid) -> Result<()> {
  let client = pool.get().await?;
  q::mark_signed().bind(&client, &id).await?;
  Ok(())
}

/// Batch-fetch completed builds by derivation paths.
///
/// # Returns
///
/// Returns a map from `drv_path` to Build for deduplication.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn get_completed_by_drv_paths(
  pool: &PgPool,
  drv_paths: &[String],
) -> Result<HashMap<String, Build>> {
  if drv_paths.is_empty() {
    return Ok(HashMap::new());
  }
  let client = pool.get().await?;
  let rows = q::get_completed_by_drv_paths()
    .bind(&client, &drv_paths)
    .all()
    .await?;

  rows
    .into_iter()
    .map(|r| Build::try_from(r).map(|b| (b.drv_path.clone(), b)))
    .collect()
}

/// The builds among `ids` that an agent is still running.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_running_on_agent(
  pool: &PgPool,
  ids: &[Uuid],
) -> Result<HashSet<Uuid>> {
  let client = pool.get().await?;
  let rows = q::list_running_on_agent().bind(&client, &ids).all().await?;
  Ok(rows.into_iter().collect())
}

/// Return the set of build IDs that have `keep = true` (GC-pinned).
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_pinned_ids(pool: &PgPool) -> Result<HashSet<Uuid>> {
  let client = pool.get().await?;
  let rows = q::list_pinned_ids().bind(&client).all().await?;
  Ok(rows.into_iter().collect())
}

#[derive(Default)]
pub struct SuccessfulBuildRoots {
  pub keep_outputs: HashSet<PathBuf>,
  pub expire_roots: HashMap<PathBuf, PathBuf>,
}

/// Resolve automatic retention against the outputs still rooted in this store.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn successful_build_roots(
  pool: &PgPool,
  default_limit: u32,
  project_limits: &BTreeMap<String, u32>,
  rooted_paths: &[String],
) -> Result<SuccessfulBuildRoots> {
  let client = pool.get().await?;
  let rows = q::successful_build_roots()
    .bind(
      &client,
      &Json(project_limits),
      &i64::from(default_limit),
      &DEPENDENCY_JOB_PREFIX.to_owned(),
      &rooted_paths,
    )
    .all()
    .await?;
  let mut roots = SuccessfulBuildRoots::default();
  for row in rows {
    if let Some(target) = row.root_target {
      roots.expire_roots.insert(row.path.into(), target.into());
    } else {
      roots.keep_outputs.insert(row.path.into());
    }
  }
  Ok(roots)
}

/// Derivations of builds that are still pending or running, or that finished
/// unsuccessfully within `max_age` and may be restarted.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_rooted_drv_paths(
  pool: &PgPool,
  max_age: Duration,
) -> Result<HashSet<String>> {
  let max_age_secs = i64::try_from(max_age.as_secs()).unwrap_or(i64::MAX);
  let client = pool.get().await?;
  let rows = q::list_rooted_drv_paths()
    .bind(&client, &max_age_secs)
    .all()
    .await?;
  Ok(rows.into_iter().collect())
}

/// Set the `keep` (GC pin) flag on a build.
///
/// # Errors
///
/// Returns error if database update fails or build not found.
pub async fn set_keep(pool: &PgPool, id: Uuid, keep: bool) -> Result<Build> {
  let client = pool.get().await?;
  q::set_keep()
    .bind(&client, &keep, &id)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()?
    .ok_or_else(|| CiError::NotFound(format!("Build {id} not found")))
}

/// Set the `builder_id` for a build.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn set_builder(
  pool: &PgPool,
  id: Uuid,
  builder_id: Uuid,
) -> Result<()> {
  let client = pool.get().await?;
  q::set_builder().bind(&client, &builder_id, &id).await?;
  Ok(())
}

/// Set the `agent_machine_id` for a build.
///
/// # Errors
///
/// Returns error if database update fails.
pub async fn set_agent(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
) -> Result<()> {
  let client = pool.get().await?;
  q::set_agent().bind(&client, &machine_id, &id).await?;
  Ok(())
}

/// Record that an agent has acknowledged termination of a cancelled effect.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn acknowledge_effect_stopped(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
  attempt: i32,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::acknowledge_effect_stopped()
      .bind(&client, &id, &machine_id, &attempt)
      .opt()
      .await?
      .is_some(),
  )
}

/// Clear a cancelled Effect assignment that was never handed to an agent
/// connection task.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn release_unhanded_effect(pool: &PgPool, id: Uuid) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::release_unhanded_effect()
      .bind(&client, &id)
      .opt()
      .await?
      .is_some(),
  )
}

/// Persist the terminal outcome an assigned agent actually reported.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn record_assigned_effect_outcome(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
  attempt: i32,
  status: BuildStatus,
  error_message: Option<&str>,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::record_assigned_effect_outcome()
      .bind(
        &client,
        &status.as_db_str(),
        &error_message,
        &id,
        &machine_id,
        &attempt,
      )
      .opt()
      .await?
      .is_some(),
  )
}

/// Attach worker-owned log metadata to the exact terminal Effect attempt.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn finalize_assigned_effect_attempt(
  pool: &PgPool,
  id: Uuid,
  machine_id: Uuid,
  attempt: i32,
  status: BuildStatus,
  log_path: Option<&str>,
  build_output_path: Option<&str>,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::finalize_assigned_effect_attempt()
      .bind(
        &client,
        &log_path,
        &build_output_path,
        &id,
        &status.as_db_str(),
        &machine_id,
        &attempt,
      )
      .opt()
      .await?
      .is_some(),
  )
}

/// Release the worker-finalization barrier for an exact Effect attempt whose
/// connection-owned terminal outcome is already durable.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn release_terminal_effect_attempt(
  pool: &PgPool,
  id: Uuid,
  attempt: i32,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(
    q::release_terminal_effect_attempt()
      .bind(&client, &id, &attempt)
      .opt()
      .await?
      .is_some(),
  )
}

/// Explicitly terminate and release the persisted agent assignment for a
/// quarantined, outcome-unknown effect.
///
/// # Errors
///
/// Returns an error if the query fails or the build is not an assigned effect
/// carrying the exact outcome-unknown quarantine marker.
pub async fn force_release_effect(pool: &PgPool, id: Uuid) -> Result<Build> {
  let client = pool.get().await?;
  q::force_release_effect()
    .bind(&client, &id, &EFFECT_OUTCOME_UNKNOWN_ERROR)
    .opt()
    .await?
    .map(Build::try_from)
    .transpose()?
    .ok_or_else(|| {
      CiError::NotFound(format!(
        "Effect {id} not found or not awaiting explicit release"
      ))
    })
}

/// Mark assigned Effects that have no live runner task as outcome-unknown.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn quarantine_orphaned_effects(
  pool: &PgPool,
  active_build_ids: &[Uuid],
) -> Result<u64> {
  let client = pool.get().await?;
  Ok(
    q::quarantine_orphaned_effects()
      .bind(&client, &EFFECT_OUTCOME_UNKNOWN_ERROR, &active_build_ids)
      .await?,
  )
}

/// Release worker-finalization barriers left on already-terminal Effects by a
/// runner process crash.
///
/// # Errors
///
/// Returns an error if the database query fails.
pub async fn release_orphaned_terminal_effects(pool: &PgPool) -> Result<u64> {
  let client = pool.get().await?;
  Ok(q::release_orphaned_terminal_effects().bind(&client).await?)
}

/// List constituent builds of an aggregate build.
///
/// # Errors
///
/// Returns error if database query fails.
pub async fn list_constituents(
  pool: &PgPool,
  build_id: Uuid,
) -> Result<Vec<Build>> {
  let client = pool.get().await?;
  let rows = q::list_constituents()
    .bind(&client, &build_id)
    .all()
    .await?;
  rows.into_iter().map(Build::try_from).collect()
}

/// Delete a build by ID.
///
/// # Errors
///
/// Returns error if database query fails or build not found.
pub async fn delete(pool: &PgPool, id: Uuid) -> Result<()> {
  let client = pool.get().await?;
  let affected = q::delete().bind(&client, &id).await?;
  if affected == 0 {
    return Err(CiError::NotFound(format!("Build {id} not found")));
  }
  Ok(())
}
