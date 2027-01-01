use circus_common::{
  PgPool,
  models::{Evaluation, EvaluationStatus},
  repo,
};

pub enum ExistingEvaluationClaim {
  Claimed(Box<Evaluation>),
  Completed { build_count: i64 },
  Running,
  Cancelled,
}

/// Claim an existing evaluation for a fresh attempt when its state permits it.
pub async fn claim_existing(
  pool: &PgPool,
  existing: Evaluation,
  claimed_by: &str,
  lease_secs: f64,
) -> misstep::Result<ExistingEvaluationClaim> {
  match existing.status {
    EvaluationStatus::Pending => {
      Ok(
        repo::evaluations::try_claim(
          pool,
          existing.id,
          claimed_by,
          lease_secs,
          false,
        )
        .await?
        .map_or(ExistingEvaluationClaim::Running, |evaluation| {
          ExistingEvaluationClaim::Claimed(Box::new(evaluation))
        }),
      )
    },
    EvaluationStatus::Failed | EvaluationStatus::TimedOut => {
      if repo::evaluations::restart(pool, existing.id)
        .await?
        .is_none()
      {
        return Ok(ExistingEvaluationClaim::Running);
      }
      Ok(
        repo::evaluations::try_claim(
          pool,
          existing.id,
          claimed_by,
          lease_secs,
          false,
        )
        .await?
        .map_or(ExistingEvaluationClaim::Running, |evaluation| {
          ExistingEvaluationClaim::Claimed(Box::new(evaluation))
        }),
      )
    },
    EvaluationStatus::Completed => {
      let build_count = repo::builds::count_filtered(
        pool,
        Some(existing.id),
        None,
        None,
        None,
        None,
      )
      .await?;
      if build_count > 0 {
        return Ok(ExistingEvaluationClaim::Completed { build_count });
      }
      Ok(
        repo::evaluations::try_claim(
          pool,
          existing.id,
          claimed_by,
          lease_secs,
          true,
        )
        .await?
        .map_or(ExistingEvaluationClaim::Running, |evaluation| {
          ExistingEvaluationClaim::Claimed(Box::new(evaluation))
        }),
      )
    },
    EvaluationStatus::Running => Ok(ExistingEvaluationClaim::Running),
    EvaluationStatus::Cancelled => Ok(ExistingEvaluationClaim::Cancelled),
  }
}
