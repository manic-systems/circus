use axum::{
  Json,
  Router,
  body::Body,
  extract::{Path, Query, State},
  http::{Extensions, HeaderValue, StatusCode, header},
  response::{IntoResponse, Response},
  routing::{get, post, put},
};
use circus_common::{
  Build,
  BuildKind,
  BuildProduct,
  CiError,
  PaginatedResponse,
  PaginationParams,
  repo::{build_closure_diffs::ClosureDiff, builds::JobHistoryEntry},
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
  error::ApiError,
  permissions::{self, Permission},
  state::AppState,
};

#[derive(Debug, Deserialize)]
struct ListBuildsParams {
  evaluation_id: Option<Uuid>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  status:        Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  system:        Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  job_name:      Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  kind:          Option<String>,
  limit:         Option<i64>,
  offset:        Option<i64>,
}

#[derive(Debug, Deserialize)]
struct ForceReleaseEffectRequest {
  acknowledge_outcome_unknown: bool,
}

async fn list_builds(
  State(state): State<AppState>,
  Query(params): Query<ListBuildsParams>,
) -> Result<Json<PaginatedResponse<Build>>, ApiError> {
  let pagination = PaginationParams {
    limit:  params.limit,
    offset: params.offset,
  };
  let limit = pagination.limit();
  let offset = pagination.offset();
  let status = params.status.as_deref();
  let system = params.system.as_deref();
  let job_name = params.job_name.as_deref();
  let kind = params
    .kind
    .as_deref()
    .map(str::parse::<BuildKind>)
    .transpose()
    .map_err(|error| ApiError(CiError::Validation(error)))?
    .map(BuildKind::as_db_str);
  let items = circus_common::repo::builds::list_filtered(
    &state.pool,
    params.evaluation_id,
    status,
    system,
    job_name,
    kind,
    limit,
    offset,
  )
  .await?;
  let total = circus_common::repo::builds::count_filtered(
    &state.pool,
    params.evaluation_id,
    status,
    system,
    job_name,
    kind,
  )
  .await?;
  Ok(Json(PaginatedResponse {
    items,
    total,
    limit,
    offset,
  }))
}

async fn get_build(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Build>, ApiError> {
  let build = circus_common::repo::builds::get(&state.pool, id).await?;
  Ok(Json(build))
}

async fn cancel_build(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<Build>>, ApiError> {
  permissions::require_api(&extensions, Permission::CancelBuild)?;
  let cancelled =
    circus_common::repo::builds::cancel_cascade(&state.pool, id).await?;
  if cancelled.is_empty() {
    return Err(ApiError(circus_common::CiError::NotFound(
      "Build not found or not in a cancellable state".to_string(),
    )));
  }
  Ok(Json(cancelled))
}

async fn list_build_products(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<BuildProduct>>, ApiError> {
  let products =
    circus_common::repo::build_products::list_for_build(&state.pool, id)
      .await?;
  Ok(Json(products))
}

async fn list_build_dependencies(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<Build>>, ApiError> {
  let deps = circus_common::repo::build_dependencies::list_dependency_builds(
    &state.pool,
    id,
  )
  .await?;
  Ok(Json(deps))
}

#[derive(Deserialize)]
struct HistoryParams {
  limit: Option<i64>,
}

async fn build_history(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
  Query(params): Query<HistoryParams>,
) -> Result<Json<Vec<JobHistoryEntry>>, ApiError> {
  let limit = params.limit.unwrap_or(20).clamp(1, 200);
  let history =
    circus_common::repo::builds::job_history(&state.pool, id, limit).await?;
  Ok(Json(history))
}

async fn build_closure_diff(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<ClosureDiff>, ApiError> {
  circus_common::repo::build_closure_diffs::get(&state.pool, id)
    .await?
    .map(Json)
    .ok_or_else(|| {
      ApiError(circus_common::CiError::NotFound(
        "No closure diff recorded for this build".to_string(),
      ))
    })
}

async fn list_build_dependents(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<Build>>, ApiError> {
  let dependents =
    circus_common::repo::build_dependencies::list_dependent_builds(
      &state.pool,
      id,
    )
    .await?;
  Ok(Json(dependents))
}

async fn build_stats(
  State(state): State<AppState>,
) -> Result<Json<circus_common::BuildStats>, ApiError> {
  let build_stats = circus_common::repo::builds::get_stats(&state.pool).await?;
  Ok(Json(build_stats))
}

async fn recent_builds(
  State(state): State<AppState>,
) -> Result<Json<Vec<Build>>, ApiError> {
  let builds =
    circus_common::repo::builds::list_recent(&state.pool, 20).await?;
  Ok(Json(builds))
}

async fn list_project_builds(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
  Query(pagination): Query<PaginationParams>,
) -> Result<Json<Vec<Build>>, ApiError> {
  let builds = circus_common::repo::builds::list_for_project(
    &state.pool,
    id,
    pagination.limit(),
    pagination.offset(),
  )
  .await?;
  Ok(Json(builds))
}

async fn restart_build(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Build>, ApiError> {
  permissions::require_api(&extensions, Permission::RestartJobs)?;
  // Before the restart, the scheduler rechecks this cache on the NOTIFY.
  let build = circus_common::repo::builds::get(&state.pool, id).await?;
  circus_common::repo::failed_paths_cache::invalidate(
    &state.pool,
    &build.drv_path,
  )
  .await?;
  let build = circus_common::repo::builds::restart(&state.pool, id).await?;

  tracing::info!(
      build_id = %id,
      job = %build.job_name,
      "Build restarted"
  );

  Ok(Json(build))
}

async fn force_release_effect(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
  Json(input): Json<ForceReleaseEffectRequest>,
) -> Result<Json<Build>, ApiError> {
  permissions::require_api(&extensions, Permission::Admin)?;
  if !input.acknowledge_outcome_unknown {
    return Err(ApiError(CiError::Validation(
      "acknowledge_outcome_unknown must be true".to_string(),
    )));
  }
  let build =
    circus_common::repo::builds::force_release_effect(&state.pool, id).await?;

  tracing::warn!(
    build_id = %id,
    job = %build.job_name,
    "Operator force-released an effect with an unacknowledged agent assignment"
  );

  Ok(Json(build))
}

async fn bump_build(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Build>, ApiError> {
  permissions::require_api(&extensions, Permission::BumpToFront)?;
  let build = circus_common::repo::builds::bump_priority(&state.pool, id, 10)
    .await?
    .ok_or_else(|| {
      ApiError(circus_common::CiError::Validation(
        "Build not found or no longer pending".to_string(),
      ))
    })?;

  Ok(Json(build))
}

async fn download_build_product(
  State(state): State<AppState>,
  Path((build_id, product_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
  // Verify build exists
  let _build = circus_common::repo::builds::get(&state.pool, build_id).await?;

  let product =
    circus_common::repo::build_products::get(&state.pool, product_id).await?;

  if product.build_id != build_id {
    return Err(ApiError(circus_common::CiError::NotFound(
      "Product does not belong to this build".to_string(),
    )));
  }

  let store_dir = state.config.nix.store_dir.to_string_lossy();
  if !circus_nix::StorePath::is_valid(
    &product.path,
    store_dir.trim_end_matches('/'),
  ) {
    return Err(ApiError(circus_common::CiError::Validation(
      "Invalid store path".to_string(),
    )));
  }

  if product.is_directory {
    // Stream as NAR using nix store dump-path
    let child = tokio::process::Command::new("nix")
      .args(["store", "dump-path", &product.path])
      .stdout(std::process::Stdio::piped())
      .stderr(std::process::Stdio::null())
      .spawn();

    let mut child = match child {
      Ok(c) => c,
      Err(e) => {
        return Err(ApiError(circus_common::CiError::Build(format!(
          "Failed to dump path: {e}"
        ))));
      },
    };

    let Some(stdout) = child.stdout.take() else {
      return Err(ApiError(circus_common::CiError::Build(
        "Failed to capture output".to_string(),
      )));
    };

    let stream = tokio_util::io::ReaderStream::new(stdout);
    let body = Body::from_stream(stream);

    let disposition = attachment_disposition(&format!("{product_id}.nar"));

    let mut response = (StatusCode::OK, body).into_response();
    response.headers_mut().insert(
      header::CONTENT_TYPE,
      HeaderValue::from_static("application/x-nix-nar"),
    );
    response
      .headers_mut()
      .insert(header::CONTENT_DISPOSITION, disposition);
    Ok(response)
  } else {
    serve_file(std::path::Path::new(&product.path), &product_id.to_string())
      .await
  }
}

/// Download one file inside a directory product, such as `lib/foo.so`.
async fn download_build_product_file(
  State(state): State<AppState>,
  Path((build_id, product_id, path)): Path<(Uuid, Uuid, String)>,
) -> Result<Response, ApiError> {
  let product =
    circus_common::repo::build_products::get(&state.pool, product_id).await?;
  if product.build_id != build_id || !product.is_directory {
    return Err(ApiError(CiError::NotFound(
      "No such directory product in this build".to_string(),
    )));
  }

  let relative = std::path::Path::new(&path);
  let plain = relative
    .components()
    .all(|part| matches!(part, std::path::Component::Normal(_)));
  if !plain {
    return Err(ApiError(CiError::Validation(
      "The path must stay inside the product".to_string(),
    )));
  }

  // A symlink inside the product could still point anywhere in the store.
  let root = tokio::fs::canonicalize(&product.path)
    .await
    .map_err(|e| ApiError(CiError::Io(e)))?;
  let file =
    tokio::fs::canonicalize(root.join(relative))
      .await
      .map_err(|_| {
        ApiError(CiError::NotFound(format!("No {path} in the product")))
      })?;
  if !file.starts_with(&root) || !file.is_file() {
    return Err(ApiError(CiError::NotFound(format!(
      "No file {path} in the product"
    ))));
  }

  let name = relative.file_name().map_or_else(
    || product_id.to_string(),
    |name| name.to_string_lossy().into_owned(),
  );
  serve_file(&file, &name).await
}

async fn serve_file(
  path: &std::path::Path,
  name: &str,
) -> Result<Response, ApiError> {
  let file = tokio::fs::File::open(path)
    .await
    .map_err(|e| ApiError(CiError::Io(e)))?;

  let stream = tokio_util::io::ReaderStream::new(file);
  let body = Body::from_stream(stream);

  let disposition = attachment_disposition(name);

  let mut response = (StatusCode::OK, body).into_response();
  response.headers_mut().insert(
    header::CONTENT_TYPE,
    HeaderValue::from_static("application/octet-stream"),
  );
  response
    .headers_mut()
    .insert(header::CONTENT_DISPOSITION, disposition);
  Ok(response)
}

/// RFC 8187 `attr-char` keeps alphanumerics and these marks unencoded.
const ATTR_CHAR: &AsciiSet = &NON_ALPHANUMERIC
  .remove(b'!')
  .remove(b'#')
  .remove(b'$')
  .remove(b'&')
  .remove(b'+')
  .remove(b'-')
  .remove(b'.')
  .remove(b'^')
  .remove(b'_')
  .remove(b'`')
  .remove(b'|')
  .remove(b'~');

/// An RFC 6266 `attachment` disposition. `filename*` carries the exact name,
/// and `filename` is an ASCII fallback for clients that ignore it, with
/// quotes, backslashes, `%` and non-ASCII replaced by `_`.
fn attachment_disposition(name: &str) -> HeaderValue {
  let fallback: String = name
    .chars()
    .map(|c| {
      if (c.is_ascii_graphic() || c == ' ') && !matches!(c, '"' | '\\' | '%') {
        c
      } else {
        '_'
      }
    })
    .collect();
  let encoded = utf8_percent_encode(name, ATTR_CHAR);
  HeaderValue::from_str(&format!(
    "attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
  ))
  .expect("printable ASCII is a valid header value")
}

async fn list_build_constituents(
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Json<Vec<Build>>, ApiError> {
  let build = circus_common::repo::builds::get(&state.pool, id).await?;
  if !build.is_aggregate {
    return Err(ApiError(circus_common::CiError::Validation(
      "Build is not an aggregate build".into(),
    )));
  }
  let constituents =
    circus_common::repo::builds::list_constituents(&state.pool, id).await?;
  Ok(Json(constituents))
}

async fn set_keep_flag(
  _auth: crate::auth_middleware::RequireAdmin,
  State(state): State<AppState>,
  Path((id, value)): Path<(Uuid, bool)>,
) -> Result<Json<Build>, ApiError> {
  let build =
    circus_common::repo::builds::set_keep(&state.pool, id, value).await?;

  tracing::info!(
      build_id = %id,
      keep = value,
      "Build keep flag updated"
  );

  Ok(Json(build))
}

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/builds", get(list_builds))
    .route("/builds/stats", get(build_stats))
    .route("/builds/recent", get(recent_builds))
    .route("/builds/{id}", get(get_build))
    .route("/builds/{id}/cancel", post(cancel_build))
    .route("/builds/{id}/restart", post(restart_build))
    .route(
      "/builds/{id}/force-release-effect",
      post(force_release_effect),
    )
    .route("/builds/{id}/bump", post(bump_build))
    .route("/builds/{id}/keep/{value}", put(set_keep_flag))
    .route("/builds/{id}/products", get(list_build_products))
    .route("/builds/{id}/dependencies", get(list_build_dependencies))
    .route("/builds/{id}/dependents", get(list_build_dependents))
    .route("/builds/{id}/history", get(build_history))
    .route("/builds/{id}/closure-diff", get(build_closure_diff))
    .route(
      "/builds/{build_id}/products/{product_id}/download",
      get(download_build_product),
    )
    .route(
      "/builds/{build_id}/products/{product_id}/download/{*path}",
      get(download_build_product_file),
    )
    .route("/projects/{id}/builds", get(list_project_builds))
    .route("/builds/{id}/constituents", get(list_build_constituents))
}
