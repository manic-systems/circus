use axum::{
  Json,
  body::Bytes,
  extract::{Path, State},
  http::{HeaderMap, StatusCode},
};
use circus_common::{CiError, models::ForgeType, repo};
use data_encoding::BASE64URL_NOPAD;
use serde::Deserialize;
use uuid::Uuid;

use super::{
  ChangeRequestEvaluation,
  WebhookResponse,
  header_value,
  invalid_signature_response,
  is_deleted_commit,
  normalize_branch_name,
  parse_push_ref,
  trigger_change_request_evaluations,
  trigger_push_evaluations,
  verify_signature,
  webhook_not_configured,
};
use crate::{error::ApiError, state::AppState};

const DISPLAY_NAME: &str = "Brewery";
const SIGNATURE_HEADER: &str = "x-brewery-signature-256";
const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
struct Delivery {
  version: u32,
  #[serde(flatten)]
  event:   Event,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
  Push { changes: Vec<PushChange> },
  ChangeRequest(ChangeRequest),
}

#[derive(Debug, Deserialize)]
struct PushChange {
  #[serde(rename = "ref")]
  git_ref: String,
  before:  String,
  after:   String,
}

#[derive(Debug, Deserialize)]
struct ChangeRequest {
  action:   Action,
  number:   i32,
  revision: i64,
  trusted:  bool,
  source:   RefAt,
  target:   RefAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
  Opened,
  Synchronized,
  Reopened,
  Approved,
  Closed,
}

#[derive(Debug, Deserialize)]
struct RefAt {
  #[serde(rename = "ref")]
  git_ref: String,
  sha:     String,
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

pub(super) async fn handle_webhook(
  State(state): State<AppState>,
  Path(project_id): Path<Uuid>,
  headers: HeaderMap,
  body: Bytes,
) -> Result<(StatusCode, Json<WebhookResponse>), ApiError> {
  let webhook_config = repo::webhook_configs::get_by_project_and_forge(
    &state.pool,
    project_id,
    ForgeType::Brewery,
    state.config.server.webhook_secret_encryption_key.as_deref(),
  )
  .await?;

  let Some(secret) = webhook_config.and_then(|config| config.secret_hash)
  else {
    return Ok(webhook_not_configured(DISPLAY_NAME));
  };
  let key = BASE64URL_NOPAD
    .decode(secret.trim().as_bytes())
    .map_err(|e| {
      ApiError(CiError::Internal(format!(
        "Brewery webhook secret is not unpadded base64url: {e}"
      )))
    })?;
  if !verify_signature(&key, &body, header_value(&headers, SIGNATURE_HEADER)) {
    return Ok(invalid_signature_response());
  }

  let delivery: Delivery = serde_json::from_slice(&body).map_err(|e| {
    ApiError(CiError::Validation(format!("Invalid Brewery event: {e}")))
  })?;
  if delivery.version != PROTOCOL_VERSION {
    return Err(ApiError(CiError::Validation(format!(
      "Unsupported Brewery CI protocol version {}",
      delivery.version
    ))));
  }

  match delivery.event {
    Event::Push { changes } => {
      let mut triggered = 0;
      for change in &changes {
        if is_deleted_commit(&change.after) {
          continue;
        }
        let previous = (!is_deleted_commit(&change.before))
          .then_some(change.before.as_str());
        triggered += trigger_push_evaluations(
          &state,
          project_id,
          &change.after,
          previous,
          parse_push_ref(&change.git_ref),
        )
        .await?;
      }
      Ok(accepted(format!(
        "Triggered {triggered} evaluations for {} ref updates",
        changes.len()
      )))
    },
    Event::ChangeRequest(change) => {
      if change.action == Action::Closed {
        return Ok(accepted(format!(
          "Pull {} closed, skipping",
          change.number
        )));
      }

      if !change.trusted {
        return Ok(accepted(format!(
          "Pull {} has no writer's approval, skipping",
          change.number
        )));
      }

      let triggered = trigger_change_request_evaluations(
        &state,
        project_id,
        &ChangeRequestEvaluation {
          commit:          change.source.sha.clone(),
          previous_commit: None,
          revision:        Some(change.revision),
          first:           change.action == Action::Opened,
          number:          Some(change.number),
          head_branch:     Some(change.source.git_ref),
          base_branch:     Some(
            normalize_branch_name(&change.target.git_ref).to_owned(),
          ),
          action:          Some(format!("{:?}", change.action).to_lowercase()),
        },
      )
      .await?;
      Ok(accepted(format!(
        "Triggered {triggered} evaluations for pull {} commit {}",
        change.number, change.source.sha
      )))
    },
  }
}
