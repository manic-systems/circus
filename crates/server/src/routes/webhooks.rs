use std::sync::Arc;

use axum::{
  Extension,
  Json,
  Router,
  http::{HeaderMap, StatusCode},
  middleware,
  routing::post,
};
use circus_common::{
  glob::glob_matches,
  models::{CreateEvaluation, Jobset, JobsetTriggerMode},
  repo,
};
use data_encoding::HEXLOWER_PERMISSIVE;
use hmac::KeyInit;
use serde::Serialize;
use uuid::Uuid;

use crate::{error::ApiError, state::AppState};

mod brewery;
mod forgejo;
mod gerrit;
mod gitea;
mod gitea_compatible;
mod github;
mod gitlab;
mod rate_limit;

#[cfg(test)] mod tests;

#[derive(Debug, Serialize)]
struct WebhookResponse {
  accepted: bool,
  message:  String,
}

pub fn router() -> Router<AppState> {
  Router::new()
    .route(
      "/api/v1/webhooks/{project_id}/github",
      post(github::handle_webhook),
    )
    .route(
      "/api/v1/webhooks/{project_id}/gitea",
      post(gitea::handle_webhook),
    )
    .route(
      "/api/v1/webhooks/{project_id}/forgejo",
      post(forgejo::handle_webhook),
    )
    .route(
      "/api/v1/webhooks/{project_id}/gitlab",
      post(gitlab::handle_webhook),
    )
    .route(
      "/api/v1/webhooks/{project_id}/brewery",
      post(brewery::handle_webhook),
    )
    .route(
      "/api/v1/webhooks/{project_id}/gerrit",
      post(gerrit::handle_webhook),
    )
    .route_layer(middleware::from_fn(rate_limit::middleware))
    .layer(Extension(Arc::new(rate_limit::WebhookRateLimiter::new())))
}

fn trace_webhook_repo(
  forge: &str,
  project_id: Uuid,
  clone_url: Option<&str>,
  html_url: Option<&str>,
) {
  tracing::debug!(
    forge,
    %project_id,
    clone_url,
    html_url,
    "webhook payload repository"
  );
}

/// A push ref classified by kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PushedRef<'a> {
  Branch(&'a str),
  Tag(&'a str),
  Other(&'a str),
}

/// Classify a raw push ref.
fn parse_push_ref(git_ref: &str) -> PushedRef<'_> {
  git_ref.strip_prefix("refs/heads/").map_or_else(
    || {
      git_ref
        .strip_prefix("refs/tags/")
        .map_or(PushedRef::Other(git_ref), PushedRef::Tag)
    },
    PushedRef::Branch,
  )
}

fn normalize_branch_name(branch: &str) -> &str {
  branch.strip_prefix("refs/heads/").unwrap_or(branch)
}

/// Matches `branch_pattern` as a glob if set, otherwise `branch` exactly.
/// A jobset with neither matches every branch unless it is tag-only.
fn jobset_matches_branch(jobset: &Jobset, pushed_branch: &str) -> bool {
  if let Some(pattern) = jobset.branch_pattern.as_deref() {
    return glob_matches(pattern, pushed_branch);
  }
  jobset
    .branch
    .as_deref()
    .map(normalize_branch_name)
    .map_or_else(
      || jobset.tag_pattern.is_none(),
      |branch| branch == pushed_branch,
    )
}

/// Whether a tag push should trigger `jobset`.
fn jobset_matches_tag(jobset: &Jobset, pushed_tag: &str) -> bool {
  jobset
    .tag_pattern
    .as_deref()
    .is_some_and(|pattern| glob_matches(pattern, pushed_tag))
}

/// Whether a push to `pushed_ref` should trigger `jobset`.
fn jobset_matches_push_ref(jobset: &Jobset, pushed_ref: PushedRef<'_>) -> bool {
  match pushed_ref {
    PushedRef::Branch(branch) => jobset_matches_branch(jobset, branch),
    PushedRef::Tag(tag) => jobset_matches_tag(jobset, tag),
    PushedRef::Other(_) => false,
  }
}

fn jobset_accepts_source_trigger(jobset: &Jobset) -> bool {
  jobset.enabled && jobset.trigger_mode == JobsetTriggerMode::SourceChange
}

fn is_deleted_commit(commit: &str) -> bool {
  commit.is_empty() || commit == "0000000000000000000000000000000000000000"
}

fn push_source_scope(pushed_ref: PushedRef<'_>) -> String {
  match pushed_ref {
    PushedRef::Branch(branch) => format!("branch:{branch}"),
    PushedRef::Tag(_) => "tags".to_string(),
    PushedRef::Other(git_ref) => format!("ref:{git_ref}"),
  }
}

fn push_pr_action(pushed_ref: PushedRef<'_>) -> Option<String> {
  match pushed_ref {
    PushedRef::Tag(tag) => Some(format!("tag:{tag}")),
    PushedRef::Branch(_) | PushedRef::Other(_) => None,
  }
}

fn push_source_order<'a>(
  pushed_ref: PushedRef<'_>,
  previous_commit: Option<&'a str>,
) -> repo::evaluations::SourceOrder<'a> {
  match pushed_ref {
    PushedRef::Branch(_) => {
      previous_commit.map_or(
        repo::evaluations::SourceOrder::First,
        repo::evaluations::SourceOrder::After,
      )
    },
    PushedRef::Tag(_) | PushedRef::Other(_) => {
      repo::evaluations::SourceOrder::Unchecked
    },
  }
}

async fn trigger_push_evaluations(
  state: &AppState,
  project_id: Uuid,
  commit: &str,
  previous_commit: Option<&str>,
  pushed_ref: PushedRef<'_>,
) -> Result<usize, ApiError> {
  let jobsets =
    repo::jobsets::list_all_for_project(&state.pool, project_id).await?;

  let mut triggered = 0;
  for jobset in &jobsets {
    if !jobset_accepts_source_trigger(jobset) {
      continue;
    }
    if !jobset_matches_push_ref(jobset, pushed_ref) {
      continue;
    }
    let source_scope = push_source_scope(pushed_ref);
    let source_order = push_source_order(pushed_ref, previous_commit);
    let pr_action = push_pr_action(pushed_ref);
    let pr_head_branch = match pushed_ref {
      PushedRef::Branch(branch) => Some(branch.to_owned()),
      PushedRef::Tag(_) | PushedRef::Other(_) => None,
    };
    match repo::evaluations::enqueue_source(
      &state.pool,
      CreateEvaluation {
        jobset_id: jobset.id,
        commit_hash: commit.to_string(),
        pr_number: None,
        pr_head_branch,
        pr_base_branch: jobset.branch.clone(),
        pr_action,
      },
      &source_scope,
      source_order,
    )
    .await
    {
      Ok(_) => triggered += 1,
      Err(circus_common::CiError::Conflict(_)) => {},
      Err(e) => tracing::warn!("Failed to create evaluation: {e}"),
    }
  }

  Ok(triggered)
}

struct ChangeRequestEvaluation {
  commit:          String,
  previous_commit: Option<String>,
  revision:        Option<i64>,
  first:           bool,
  number:          Option<i32>,
  head_branch:     Option<String>,
  base_branch:     Option<String>,
  action:          Option<String>,
}

async fn trigger_change_request_evaluations(
  state: &AppState,
  project_id: Uuid,
  input: &ChangeRequestEvaluation,
) -> Result<usize, ApiError> {
  let jobsets =
    repo::jobsets::list_all_for_project(&state.pool, project_id).await?;

  let base = input.base_branch.as_deref().unwrap_or("");

  let mut triggered = 0;
  for jobset in &jobsets {
    if !jobset_accepts_source_trigger(jobset) {
      continue;
    }
    if !jobset_matches_branch(jobset, base) {
      continue;
    }
    let source_scope = input.number.map_or_else(
      || {
        format!(
          "change-request:{}",
          input.head_branch.as_deref().unwrap_or("unknown")
        )
      },
      |number| format!("change-request:{number}"),
    );
    let source_order = match (input.revision, input.first) {
      (Some(revision), _) => repo::evaluations::SourceOrder::Revision(revision),
      (None, true) => repo::evaluations::SourceOrder::First,
      (None, false) => {
        input.previous_commit.as_deref().map_or(
          repo::evaluations::SourceOrder::Unchecked,
          repo::evaluations::SourceOrder::After,
        )
      },
    };
    match repo::evaluations::enqueue_source(
      &state.pool,
      CreateEvaluation {
        jobset_id:      jobset.id,
        commit_hash:    input.commit.clone(),
        pr_number:      input.number,
        pr_head_branch: input.head_branch.clone(),
        pr_base_branch: input.base_branch.clone(),
        pr_action:      input.action.clone(),
      },
      &source_scope,
      source_order,
    )
    .await
    {
      Ok(_) => triggered += 1,
      Err(circus_common::CiError::Conflict(_)) => {},
      Err(e) => tracing::warn!("Failed to create evaluation: {e}"),
    }
  }

  Ok(triggered)
}

/// Verify HMAC-SHA256 webhook signature.
fn verify_signature(key: &[u8], body: &[u8], signature: &str) -> bool {
  use hmac::{Hmac, Mac};
  use sha2::Sha256;

  let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
    return false;
  };
  mac.update(body);

  let hex_sig = signature
    .strip_prefix("sha256=")
    .or_else(|| signature.strip_prefix("sha1="))
    .unwrap_or(signature);

  let Ok(sig_bytes) = HEXLOWER_PERMISSIVE.decode(hex_sig.as_bytes()) else {
    return false;
  };

  mac.verify_slice(&sig_bytes).is_ok()
}

fn header_value<'a>(headers: &'a HeaderMap, name: &'static str) -> &'a str {
  headers
    .get(name)
    .and_then(|v| v.to_str().ok())
    .unwrap_or("")
}

fn webhook_not_configured(
  forge_name: &str,
) -> (StatusCode, Json<WebhookResponse>) {
  (
    StatusCode::NOT_FOUND,
    Json(WebhookResponse {
      accepted: false,
      message:  format!("No {forge_name} webhook configured for this project"),
    }),
  )
}

fn invalid_signature_response() -> (StatusCode, Json<WebhookResponse>) {
  (
    StatusCode::UNAUTHORIZED,
    Json(WebhookResponse {
      accepted: false,
      message:  "Invalid webhook signature".to_string(),
    }),
  )
}

fn branch_deletion_response() -> (StatusCode, Json<WebhookResponse>) {
  (
    StatusCode::OK,
    Json(WebhookResponse {
      accepted: true,
      message:  "Branch deletion event, skipping".to_string(),
    }),
  )
}

fn triggered_push_response(
  triggered: usize,
  commit: &str,
) -> (StatusCode, Json<WebhookResponse>) {
  (
    StatusCode::OK,
    Json(WebhookResponse {
      accepted: true,
      message:  format!(
        "Triggered {triggered} evaluations for commit {commit}"
      ),
    }),
  )
}
