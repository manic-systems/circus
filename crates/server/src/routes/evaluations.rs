use std::collections::HashMap;

use axum::{
  Json,
  Router,
  extract::{Path, Query, State},
  http::Extensions,
  routing::{get, post},
};
use circus_common::{
  BuildDependency,
  CreateEvaluation,
  Evaluation,
  JobsetTriggerMode,
  PaginatedResponse,
  PaginationParams,
  Validate,
  repo,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
  error::ApiError,
  permissions::{self, Permission},
  state::AppState,
};

#[derive(Debug, Deserialize)]
struct ListEvaluationsParams {
  jobset_id: Option<Uuid>,
  status:    Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  commit:    Option<String>,
  limit:     Option<i64>,
  offset:    Option<i64>,
}

async fn list_evaluations(
  State(state): State<AppState>,
  Query(params): Query<ListEvaluationsParams>,
  extensions: Extensions,
) -> Result<Json<PaginatedResponse<Evaluation>>, ApiError> {
  let include_hidden = permissions::check(&extensions, Permission::Admin);
  let pagination = PaginationParams {
    limit:  params.limit,
    offset: params.offset,
  };
  let limit = pagination.limit();
  let offset = pagination.offset();
  let items = circus_common::repo::evaluations::list_filtered_with_visibility(
    &state.pool,
    params.jobset_id,
    params.status.as_deref(),
    params.commit.as_deref(),
    limit,
    offset,
    include_hidden,
  )
  .await?;
  let total = circus_common::repo::evaluations::count_filtered_with_visibility(
    &state.pool,
    params.jobset_id,
    params.status.as_deref(),
    params.commit.as_deref(),
    include_hidden,
  )
  .await?;
  Ok(Json(PaginatedResponse {
    items,
    total,
    limit,
    offset,
  }))
}

async fn get_evaluation(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
  extensions: Extensions,
) -> Result<Json<Evaluation>, ApiError> {
  let evaluation = circus_common::repo::evaluations::get_visible(
    &state.pool,
    id,
    permissions::check(&extensions, Permission::Admin),
  )
  .await?;
  Ok(Json(evaluation))
}

async fn restart_evaluation(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Evaluation>, ApiError> {
  permissions::require_api(&extensions, Permission::RestartJobs)?;
  let evaluation = repo::evaluations::restart(&state.pool, id)
    .await?
    .ok_or_else(|| {
      ApiError(circus_common::CiError::Conflict(
        "Only failed, cancelled, or timed-out evaluations, or completed ones \
         with failed builds, can be restarted when their jobset is active"
          .to_owned(),
      ))
    })?;
  Ok(Json(evaluation))
}

async fn trigger_evaluation(
  extensions: Extensions,
  State(state): State<AppState>,
  Json(input): Json<CreateEvaluation>,
) -> Result<Json<Evaluation>, ApiError> {
  permissions::require_api(&extensions, Permission::EvalJobset)?;
  input
    .validate()
    .map_err(|msg| ApiError(circus_common::CiError::Validation(msg)))?;

  let jobset = repo::jobsets::get(&state.pool, input.jobset_id).await?;
  if jobset.trigger_mode != JobsetTriggerMode::SourceChange {
    return Err(ApiError(circus_common::CiError::Validation(
      "manual evaluation triggers are disabled for interval-mode jobsets"
        .to_string(),
    )));
  }

  let evaluation = repo::evaluations::create_manual(&state.pool, input).await?;
  Ok(Json(evaluation))
}

#[derive(Debug, Deserialize)]
struct CompareParams {
  to: Uuid,
}

#[derive(Debug, Serialize)]
struct EvalComparison {
  from_id:         Uuid,
  to_id:           Uuid,
  new_jobs:        Vec<JobDiff>,
  removed_jobs:    Vec<JobDiff>,
  changed_jobs:    Vec<JobChange>,
  unchanged_count: usize,
}

#[derive(Debug, Serialize)]
struct JobDiff {
  job_name: String,
  system:   Option<String>,
  drv_path: String,
  status:   String,
}

#[derive(Debug, Serialize)]
struct JobChange {
  job_name:   String,
  system:     Option<String>,
  old_drv:    String,
  new_drv:    String,
  old_status: String,
  new_status: String,
}

async fn list_evaluation_dependencies(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<BuildDependency>>, ApiError> {
  circus_common::repo::evaluations::get(&state.pool, id).await?;
  let edges = circus_common::repo::build_dependencies::list_for_evaluation(
    &state.pool,
    id,
  )
  .await?;
  Ok(Json(edges))
}

async fn compare_evaluations(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
  Query(params): Query<CompareParams>,
) -> Result<Json<EvalComparison>, ApiError> {
  // Verify both evaluations exist
  let _from_eval =
    circus_common::repo::evaluations::get(&state.pool, id).await?;
  let _to_eval =
    circus_common::repo::evaluations::get(&state.pool, params.to).await?;

  let from_builds =
    circus_common::repo::builds::list_for_evaluation(&state.pool, id).await?;
  let to_builds =
    circus_common::repo::builds::list_for_evaluation(&state.pool, params.to)
      .await?;

  let from_map: HashMap<&str, &circus_common::Build> = from_builds
    .iter()
    .map(|b| (b.job_name.as_str(), b))
    .collect();
  let to_map: HashMap<&str, &circus_common::Build> =
    to_builds.iter().map(|b| (b.job_name.as_str(), b)).collect();

  let mut new_jobs = Vec::new();
  let mut removed_jobs = Vec::new();
  let mut changed_jobs = Vec::new();
  let mut unchanged_count = 0;

  // Jobs in `to` but not in `from` are new
  for (name, build) in &to_map {
    if !from_map.contains_key(name) {
      new_jobs.push(JobDiff {
        job_name: name.to_string(),
        system:   build.system.clone(),
        drv_path: build.drv_path.clone(),
        status:   format!("{:?}", build.status),
      });
    }
  }

  // Jobs in `from` but not in `to` are removed
  for (name, build) in &from_map {
    if !to_map.contains_key(name) {
      removed_jobs.push(JobDiff {
        job_name: name.to_string(),
        system:   build.system.clone(),
        drv_path: build.drv_path.clone(),
        status:   format!("{:?}", build.status),
      });
    }
  }

  // Jobs in both: compare derivation paths
  for (name, from_build) in &from_map {
    if let Some(to_build) = to_map.get(name) {
      if from_build.drv_path == to_build.drv_path {
        unchanged_count += 1;
      } else {
        changed_jobs.push(JobChange {
          job_name:   name.to_string(),
          system:     to_build.system.clone(),
          old_drv:    from_build.drv_path.clone(),
          new_drv:    to_build.drv_path.clone(),
          old_status: format!("{:?}", from_build.status),
          new_status: format!("{:?}", to_build.status),
        });
      }
    }
  }

  Ok(Json(EvalComparison {
    from_id: id,
    to_id: params.to,
    new_jobs,
    removed_jobs,
    changed_jobs,
    unchanged_count,
  }))
}

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/evaluations", get(list_evaluations))
    .route("/evaluations/{id}", get(get_evaluation))
    .route("/evaluations/{id}/compare", get(compare_evaluations))
    .route(
      "/evaluations/{id}/dependencies",
      get(list_evaluation_dependencies),
    )
    .route("/evaluations/{id}/restart", post(restart_evaluation))
    .route("/evaluations/trigger", post(trigger_evaluation))
}
