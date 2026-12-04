use circus_codegen::queries::gerrit_reviews as q;
use uuid::Uuid;

use crate::{db::PgPool, error::Result, gerrit::ChangeRef};

/// The Verified vote for every evaluation of one patchset, once all of them
/// have finished.
#[derive(Debug, Clone)]
pub struct DueVerdict {
  pub project_id:     Uuid,
  pub change_ref:     ChangeRef,
  pub commit_hash:    String,
  pub evaluation_ids: Vec<Uuid>,
  pub passed:         bool,
}

const fn verified(passed: bool) -> i16 {
  if passed { 1 } else { -1 }
}

/// Patchsets whose evaluations all finished in the last week and whose
/// verdict has not been claimed yet.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn list_due(pool: &PgPool) -> Result<Vec<DueVerdict>> {
  let client = pool.get().await?;
  let rows = q::list_due().bind(&client).all().await?;

  Ok(
    rows
      .into_iter()
      .filter_map(|row| {
        let change_ref = match row.change_ref.parse() {
          Ok(change_ref) => change_ref,
          Err(error) => {
            tracing::warn!(project_id = %row.project_id, "Skipping Gerrit verdict: {error}");
            return None;
          },
        };
        Some(DueVerdict {
          project_id: row.project_id,
          change_ref,
          commit_hash: row.commit_hash,
          evaluation_ids: row.evaluation_ids,
          passed: row.verified == 1,
        })
      })
      .collect(),
  )
}

/// Claim the right to post `verdict`. Returns false when another poster
/// already claimed it, so it must not be posted again.
///
/// # Errors
///
/// Returns error if the database insert fails.
pub async fn claim(pool: &PgPool, verdict: &DueVerdict) -> Result<bool> {
  let client = pool.get().await?;
  let claimed = q::claim()
    .bind(
      &client,
      &verdict.project_id,
      &verdict.change_ref.to_string(),
      &verified(verdict.passed),
    )
    .opt()
    .await?;
  Ok(claimed.is_some())
}

/// # Errors
///
/// Returns error if the database update fails.
pub async fn mark_posted(pool: &PgPool, verdict: &DueVerdict) -> Result<()> {
  let client = pool.get().await?;
  q::mark_posted()
    .bind(
      &client,
      &verdict.project_id,
      &verdict.change_ref.to_string(),
      &verified(verdict.passed),
    )
    .await?;
  Ok(())
}

/// Keep the claim so the verdict is never retried, and record why.
///
/// # Errors
///
/// Returns error if the database update fails.
pub async fn mark_failed(
  pool: &PgPool,
  verdict: &DueVerdict,
  error: &str,
) -> Result<()> {
  let client = pool.get().await?;
  q::mark_failed()
    .bind(
      &client,
      &error,
      &verdict.project_id,
      &verdict.change_ref.to_string(),
      &verified(verdict.passed),
    )
    .await?;
  Ok(())
}

/// Drop an unposted claim so the next sweep retries it.
///
/// # Errors
///
/// Returns error if the database delete fails.
pub async fn release(pool: &PgPool, verdict: &DueVerdict) -> Result<()> {
  let client = pool.get().await?;
  q::release()
    .bind(
      &client,
      &verdict.project_id,
      &verdict.change_ref.to_string(),
      &verified(verdict.passed),
    )
    .await?;
  Ok(())
}

/// The verdict last posted on `change_ref`, as whether it passed.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn posted_verdict(
  pool: &PgPool,
  project_id: Uuid,
  change_ref: ChangeRef,
) -> Result<Option<bool>> {
  let client = pool.get().await?;
  let verified = q::posted_verdict()
    .bind(&client, &project_id, &change_ref.to_string())
    .opt()
    .await?;
  Ok(verified.map(|verified| verified == 1))
}

/// Drop every verdict of `change_ref`, so its next one is posted even if it
/// matches an earlier one.
///
/// # Errors
///
/// Returns error if the database delete fails.
pub async fn forget(
  pool: &PgPool,
  project_id: Uuid,
  change_ref: ChangeRef,
) -> Result<()> {
  let client = pool.get().await?;
  q::forget()
    .bind(&client, &project_id, &change_ref.to_string())
    .await?;
  Ok(())
}
