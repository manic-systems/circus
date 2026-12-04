use std::num::NonZeroU32;

use axum::{
  Json,
  body::Bytes,
  extract::{Path, Query, State},
  http::StatusCode,
};
use circus_common::{CiError, gerrit::ChangeRef, models::ForgeType, repo};
use circus_logs::ErrorChain;
use circus_notification::{
  GerritChange,
  GerritChangeKind,
  GerritChangeStatus,
  GerritReviewChannel,
  Origin,
};
use serde::Deserialize;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::{
  ChangeRequestEvaluation,
  WebhookResponse,
  invalid_signature_response,
  trigger_change_request_evaluations,
  webhook_not_configured,
};
use crate::{error::ApiError, state::AppState};

const DISPLAY_NAME: &str = "Gerrit";
const PATCHSET_CREATED: &str = "patchset-created";
const COMMENT_ADDED: &str = "comment-added";
const CODE_REVIEW: &str = "Code-Review";

/// The webhooks plugin cannot sign or add headers, so the secret rides in
/// the URL it posts to.
#[derive(Debug, Deserialize)]
pub(super) struct GerritWebhookQuery {
  secret: Option<String>,
}

/// A `stream-events` event as the webhooks plugin serializes it.
#[derive(Debug, Deserialize)]
struct GerritEvent {
  #[serde(rename = "type")]
  kind:      String,
  change:    Option<GerritEventChange>,
  #[serde(rename = "patchSet")]
  patch_set: Option<GerritEventPatchSet>,
  #[serde(default)]
  approvals: Vec<GerritEventApproval>,
}

#[derive(Debug, Deserialize)]
struct GerritEventChange {
  project: String,
  number:  NonZeroU32,
}

#[derive(Debug, Deserialize)]
struct GerritEventPatchSet {
  revision: String,
}

#[derive(Debug, Deserialize)]
struct GerritEventApproval {
  #[serde(rename = "type")]
  label: String,
  value: String,
}

impl GerritEventApproval {
  fn approves(&self) -> bool {
    self.label == CODE_REVIEW
      && self
        .value
        .trim_start_matches('+')
        .parse::<i16>()
        .is_ok_and(|value| value >= 1)
  }
}

/// Whether the current patchset runs, and why not when it does not.
enum Gate {
  Run(ChangeRef),
  Skip(String),
}

const fn accepted(message: String) -> (StatusCode, Json<WebhookResponse>) {
  (
    StatusCode::OK,
    Json(WebhookResponse {
      accepted: true,
      message,
    }),
  )
}

fn gerrit_failed(error: &circus_http::Error) -> ApiError {
  ApiError(CiError::Internal(format!(
    "Gerrit REST request failed: {}",
    ErrorChain(error)
  )))
}

pub(super) async fn handle_webhook(
  State(state): State<AppState>,
  Path(project_id): Path<Uuid>,
  Query(query): Query<GerritWebhookQuery>,
  body: Bytes,
) -> Result<(StatusCode, Json<WebhookResponse>), ApiError> {
  let encryption_key =
    state.config.server.webhook_secret_encryption_key.as_deref();
  let webhook_config = repo::webhook_configs::get_by_project_and_forge(
    &state.pool,
    project_id,
    ForgeType::Gerrit,
    encryption_key,
  )
  .await?;

  let Some(secret) = webhook_config.and_then(|config| config.secret_hash)
  else {
    return Ok(webhook_not_configured(DISPLAY_NAME));
  };
  let provided = query.secret.unwrap_or_default();
  if !bool::from(provided.as_bytes().ct_eq(secret.as_bytes())) {
    return Ok(invalid_signature_response());
  }

  let event: GerritEvent = serde_json::from_slice(&body).map_err(|e| {
    ApiError(CiError::Validation(format!("Invalid Gerrit event: {e}")))
  })?;

  match event.kind.as_str() {
    PATCHSET_CREATED => {},
    COMMENT_ADDED
      if event.approvals.iter().any(GerritEventApproval::approves) => {},
    COMMENT_ADDED => {
      return Ok(accepted(
        "Comment without Code-Review +1, skipping".to_owned(),
      ));
    },
    other => return Ok(accepted(format!("Ignored Gerrit event: {other}"))),
  }

  let (Some(event_change), Some(event_patch_set)) =
    (event.change, event.patch_set)
  else {
    return Err(ApiError(CiError::Validation(format!(
      "Gerrit {} event has no change or patchSet",
      event.kind
    ))));
  };

  let Some(channel) = circus_notification::gerrit_review_channel(
    &state.pool,
    project_id,
    encryption_key,
  )
  .await?
  else {
    return Ok(webhook_not_configured("Gerrit review"));
  };
  if event_change.project != channel.project {
    return Ok(accepted(format!(
      "Gerrit project {} is not {}, skipping",
      event_change.project, channel.project
    )));
  }

  // The event is unsigned. It only picks the change, and the gate decides on
  // what Gerrit returns.
  let change = channel
    .change(Origin::Project, event_change.number)
    .await
    .map_err(|e| gerrit_failed(&e))?;
  if change.current_revision != event_patch_set.revision {
    return Ok(accepted(format!(
      "Patchset {} is no longer current, skipping",
      event_patch_set.revision
    )));
  }

  match gate(&state, project_id, &channel, &change).await? {
    Gate::Run(change_ref) => {
      trigger(&state, project_id, &change, change_ref, &event.kind).await
    },
    Gate::Skip(reason) => Ok(accepted(reason)),
  }
}

async fn gate(
  state: &AppState,
  project_id: Uuid,
  channel: &GerritReviewChannel,
  change: &GerritChange,
) -> Result<Gate, ApiError> {
  let number = change.number;
  if change.project != channel.project {
    return Err(ApiError(CiError::Validation(format!(
      "Gerrit returned change {number} of project {}",
      change.project
    ))));
  }
  if change.status != GerritChangeStatus::New {
    return Ok(Gate::Skip(format!("Change {number} is closed, skipping")));
  }
  if change.work_in_progress || change.is_private {
    return Ok(Gate::Skip(format!(
      "Change {number} is WIP or private, skipping"
    )));
  }

  let Some(current) = change.current() else {
    return Err(ApiError(CiError::Validation(format!(
      "Gerrit returned change {number} without its current revision"
    ))));
  };
  let change_ref = ChangeRef::new(number, current.number);

  if repo::gerrit_reviews::has_posted(&state.pool, project_id, change_ref)
    .await?
  {
    return Ok(Gate::Skip(format!(
      "{change_ref} already has a verdict, skipping"
    )));
  }

  let trivial = match current.kind {
    GerritChangeKind::TrivialRebase | GerritChangeKind::NoCodeChange => true,
    GerritChangeKind::Rework
    | GerritChangeKind::TrivialRebaseWithMessageUpdate
    | GerritChangeKind::MergeFirstParentUpdate
    | GerritChangeKind::NoChange => false,
  };
  if trivial
    && let Some(previous) = change_ref.previous()
    && repo::gerrit_reviews::has_posted(&state.pool, project_id, previous)
      .await?
  {
    return Ok(Gate::Skip(format!(
      "{change_ref} is a {:?} of a patchset with a verdict, skipping",
      current.kind
    )));
  }

  let trusted = channel
    .trusted_accounts(Origin::Project)
    .await
    .map_err(|e| gerrit_failed(&e))?;
  if !trusted.contains(&change.owner.account_id)
    && !change
      .voters_at_least(CODE_REVIEW, 1)
      .any(|account| trusted.contains(&account))
  {
    return Ok(Gate::Skip(format!(
      "Change {number} needs an owner in {} or a Code-Review +1 from it",
      channel.trusted_group
    )));
  }

  Ok(Gate::Run(change_ref))
}

async fn trigger(
  state: &AppState,
  project_id: Uuid,
  change: &GerritChange,
  change_ref: ChangeRef,
  event_kind: &str,
) -> Result<(StatusCode, Json<WebhookResponse>), ApiError> {
  let number = i32::try_from(change.number.get()).map_err(|_| {
    ApiError(CiError::Validation(format!(
      "Gerrit change number {} does not fit",
      change.number
    )))
  })?;

  let triggered = trigger_change_request_evaluations(
    state,
    project_id,
    &ChangeRequestEvaluation {
      commit:          change.current_revision.clone(),
      previous_commit: None,
      first:           false,
      number:          Some(number),
      head_branch:     Some(change_ref.to_string()),
      base_branch:     Some(change.branch.clone()),
      action:          Some(event_kind.to_owned()),
    },
  )
  .await?;

  Ok(accepted(format!(
    "Triggered {triggered} evaluations for {change_ref}"
  )))
}

#[cfg(test)]
mod tests {
  #![expect(clippy::unwrap_used, reason = "Fine in tests")]

  use super::*;

  #[test]
  fn test_parse_gerrit_comment_added_payload() {
    let payload = r#"{
      "author": {"name": "Reviewer", "username": "rev", "accountId": 1000001},
      "approvals": [
        {"type": "Verified", "description": "Verified", "value": "0"},
        {"type": "Code-Review", "description": "Code-Review", "value": "1", "oldValue": "0"}
      ],
      "comment": "Patch Set 2: Code-Review+1",
      "patchSet": {
        "number": 2,
        "revision": "abc123def456789012345678901234567890abcd",
        "parents": ["def456"],
        "ref": "refs/changes/45/12345/2",
        "kind": "REWORK"
      },
      "change": {
        "project": "sunbird",
        "branch": "main",
        "id": "I0123456789abcdef0123456789abcdef01234567",
        "number": 12345,
        "owner": {"name": "Owner", "username": "owner", "accountId": 1000002},
        "status": "NEW",
        "wip": true,
        "isPrivate": false
      },
      "project": {"name": "sunbird"},
      "refName": "refs/heads/main",
      "changeKey": {"key": "I0123456789abcdef0123456789abcdef01234567"},
      "type": "comment-added",
      "eventCreatedOn": 1764806400
    }"#;

    let parsed: GerritEvent = serde_json::from_str(payload).unwrap();
    assert_eq!(parsed.kind, COMMENT_ADDED);
    assert!(parsed.approvals.iter().any(GerritEventApproval::approves));

    let change = parsed.change.unwrap();
    assert_eq!(change.project, "sunbird");
    assert_eq!(change.number.get(), 12345);
    assert_eq!(
      parsed.patch_set.unwrap().revision,
      "abc123def456789012345678901234567890abcd"
    );
  }
}
