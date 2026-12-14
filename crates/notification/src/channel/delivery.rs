use std::{
  collections::HashMap,
  future,
  sync::{LazyLock, Mutex, PoisonError},
  time::{Duration, Instant},
};

use circus_common::{
  gerrit::ChangeRef,
  github_app::{GithubApp, TokenPermission},
  models::BuildStatus,
};
use circus_config::EmailConfig;
use circus_http::{RequestExt as _, ResponseExt as _, guard::resolve_public};
use circus_logs::ErrorChain;
use jiff::Timestamp;
use lettre::{
  AsyncSmtpTransport,
  AsyncTransport,
  Message,
  Tokio1Executor,
  message::{Mailbox, header::ContentType},
  transport::smtp::{
    authentication::Credentials,
    client::{Tls, TlsParameters},
  },
};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::{
  BREWERY_EXTERNAL_ID,
  BreweryCheckChannel,
  DiscordChannel,
  GerritReviewChannel,
  GiteaStatusChannel,
  GithubStatusChannel,
  GitlabStatusChannel,
  Notifier,
  Origin,
  PullRequestHead,
  RESERVED_HEADERS,
  SIGNATURE_HEADER,
  SlackChannel,
  WebhookChannel,
  sign_body,
};
use crate::{
  BuildEvent,
  parse_gitea_repo,
  parse_github_repo,
  parse_gitlab_project,
};

impl Notifier for WebhookChannel {
  fn applies_to(&self, event: &BuildEvent) -> bool {
    !self.on_failure_only || event.is_failure()
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let payload = serde_json::json!({
      "build_id":     event.build_id,
      "build_status": event.generic_status(),
      "build_job":    event.job_name,
      "build_drv":    event.drv_path,
      "build_output": event.build_output.as_deref().unwrap_or(""),
      "project_name": event.project_name,
      "project_url":  event.project_url,
      "commit_hash":  event.commit_hash,
    });
    let body = serde_json::to_vec(&payload)
      .map_err(|e| format!("Failed to serialize webhook payload: {e}"))?;

    let mut req = http
      .post(&self.url)
      .header("Content-Type", "application/json");

    if let Some(secret) = &self.secret {
      req = req.header(SIGNATURE_HEADER, sign_body(secret.as_bytes(), &body)?);
    }
    for (name, value) in &self.headers {
      if RESERVED_HEADERS
        .iter()
        .any(|r| r.eq_ignore_ascii_case(name))
      {
        warn!(header = %name, "Ignoring reserved webhook header override");
        continue;
      }
      req = req.header(name, value);
    }

    req
      .body(body)
      .send_checked()
      .await
      .map_err(|e| format!("Webhook failed: {}", ErrorChain(&e)))?;
    info!(build_id = %event.build_id, "Webhook notification sent");
    Ok(())
  }
}

#[derive(Serialize)]
struct GithubGiteaCommitStatusPayload<'a> {
  state:       &'a str,
  description: &'a str,
  context:     String,
  #[serde(skip_serializing_if = "Option::is_none")]
  target_url:  Option<&'a str>,
}

impl<'a> GithubGiteaCommitStatusPayload<'a> {
  fn new(event: &'a BuildEvent, state: &'a str, description: &'a str) -> Self {
    Self {
      state,
      description,
      context: format!("circus/{}", event.job_name),
      target_url: event.build_url.as_deref(),
    }
  }
}

#[derive(Serialize)]
struct GitlabCommitStatusPayload<'a> {
  state:       &'a str,
  description: &'a str,
  name:        String,
  #[serde(skip_serializing_if = "Option::is_none")]
  target_url:  Option<&'a str>,
}

impl<'a> GitlabCommitStatusPayload<'a> {
  fn new(event: &'a BuildEvent, state: &'a str, description: &'a str) -> Self {
    Self {
      state,
      description,
      name: format!("circus/{}", event.job_name),
      target_url: event.build_url.as_deref(),
    }
  }
}

impl Notifier for GerritReviewChannel {
  fn applies_to(&self, _event: &BuildEvent) -> bool {
    false
  }

  fn deliver(
    &self,
    _event: &BuildEvent,
    _origin: Origin,
  ) -> impl Future<Output = Result<(), String>> {
    future::ready(Err(
      "Gerrit reviews are posted per patchset, not per build".to_owned(),
    ))
  }
}

#[derive(Serialize)]
struct ReviewInput<'a> {
  labels:  VerifiedLabel,
  message: &'a str,
  tag:     &'static str,
  notify:  Notify,
}

/// Who Gerrit emails about a review.
#[derive(Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Notify {
  None,
  Owner,
}

#[derive(Serialize)]
struct VerifiedLabel {
  #[serde(rename = "Verified")]
  verified: i8,
}

/// Where a GitHub check run stands, and how it ended once it has.
#[derive(Debug, Clone, Copy)]
pub enum CheckState {
  Queued,
  InProgress,
  Completed(CheckConclusion),
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckConclusion {
  Success,
  Failure,
  Cancelled,
  TimedOut,
  Neutral,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum CheckStatus {
  Queued,
  InProgress,
  Completed,
}

/// One check run on a pull request's head.
#[derive(Debug)]
pub struct GithubCheck<'a> {
  pub name:         &'a str,
  pub state:        CheckState,
  pub summary:      &'a str,
  pub details_url:  &'a str,
  pub started_at:   Option<Timestamp>,
  pub completed_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct CheckRunInput<'a> {
  name:         &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  head_sha:     Option<&'a str>,
  status:       CheckStatus,
  #[serde(skip_serializing_if = "Option::is_none")]
  conclusion:   Option<CheckConclusion>,
  details_url:  &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  started_at:   Option<Timestamp>,
  #[serde(skip_serializing_if = "Option::is_none")]
  completed_at: Option<Timestamp>,
  output:       CheckOutput<'a>,
}

#[derive(Serialize)]
struct CheckOutput<'a> {
  title:   &'a str,
  summary: &'a str,
}

#[derive(Deserialize)]
struct CheckRun {
  id:  u64,
  app: Option<CheckApp>,
}

#[derive(Deserialize)]
struct CheckApp {
  id: u64,
}

#[derive(Deserialize)]
struct CheckRuns {
  check_runs: Vec<CheckRun>,
}

/// Installation tokens by app and repository, with when they were minted.
/// GitHub expires one after an hour.
type TokenCache = HashMap<(u64, String, String), (String, Instant)>;
static GITHUB_TOKENS: LazyLock<Mutex<TokenCache>> =
  LazyLock::new(Mutex::default);
const GITHUB_TOKEN_REUSE: Duration = Duration::from_mins(55);

/// Check run ids by owner, repository, head and name, so a run is updated in
/// place instead of looked up again.
type CheckRunIds = HashMap<(String, String, String, String), u64>;
static CHECK_RUN_IDS: LazyLock<Mutex<CheckRunIds>> =
  LazyLock::new(Mutex::default);
/// Heads of finished pull requests stop getting updates, so the cache is
/// cleared past this many runs.
const CHECK_RUN_IDS_CAP: usize = 4096;

const GITHUB_API: &str = "https://api.github.com";

impl GerritReviewChannel {
  /// Whether the channel can post check runs on pull requests.
  #[must_use]
  pub const fn posts_github_checks(&self) -> bool {
    self.github_app_id.is_some() && self.github_app_private_key.is_some()
  }

  async fn github_token(
    &self,
    head: &PullRequestHead,
  ) -> Result<(u64, String), String> {
    let (Some(app_id), Some(key)) =
      (self.github_app_id, &self.github_app_private_key)
    else {
      return Err("gerrit_review has no GitHub App".to_owned());
    };
    let slot = (app_id, head.owner.clone(), head.repo.clone());
    if let Some((token, minted)) = GITHUB_TOKENS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .get(&slot)
      && minted.elapsed() < GITHUB_TOKEN_REUSE
    {
      return Ok((app_id, token.clone()));
    }
    let token = GithubApp::from_key(app_id, key, GITHUB_API)
      .map_err(|e| format!("GitHub App key: {e:#}"))?
      .repository_token(&head.owner, &head.repo, &[], TokenPermission::Checks)
      .await
      .map_err(|e| format!("GitHub App token: {e:#}"))?;
    GITHUB_TOKENS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(slot, (token.clone(), Instant::now()));
    Ok((app_id, token))
  }

  /// The id of this app's latest `name` run on `head`, if it has one.
  async fn find_check_run(
    origin: Origin,
    head: &PullRequestHead,
    (app_id, token): (u64, &str),
    name: &str,
  ) -> Result<Option<u64>, String> {
    let url = format!(
      "{GITHUB_API}/repos/{}/{}/commits/{}/check-runs?check_name={}&\
       filter=latest",
      head.owner,
      head.repo,
      head.sha,
      urlencoding::encode(name)
    );
    let runs = crate::http_client(origin)
      .get(&url)
      .bearer_auth(token)
      .header("Accept", "application/vnd.github+json")
      .header("X-GitHub-Api-Version", circus_http::GITHUB_API_VERSION)
      .send_checked()
      .await
      .map_err(|e| {
        format!("GitHub check run lookup failed: {}", ErrorChain(&e))
      })?
      .json_capped::<CheckRuns>(circus_http::JSON_LIMIT)
      .await
      .map_err(|e| {
        format!("GitHub check run lookup failed: {}", ErrorChain(&e))
      })?;
    Ok(
      runs
        .check_runs
        .into_iter()
        .find(|run| run.app.as_ref().is_some_and(|app| app.id == app_id))
        .map(|run| run.id),
    )
  }

  /// Create or update the check run `check.name` on `head`.
  ///
  /// # Errors
  ///
  /// Returns an error if the channel has no GitHub App, or GitHub refuses the
  /// token or the check run.
  pub async fn post_github_check(
    &self,
    origin: Origin,
    head: &PullRequestHead,
    check: &GithubCheck<'_>,
  ) -> Result<(), String> {
    let (app_id, token) = self.github_token(head).await?;
    let slot = (
      head.owner.clone(),
      head.repo.clone(),
      head.sha.clone(),
      check.name.to_owned(),
    );
    let cached = CHECK_RUN_IDS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .get(&slot)
      .copied();
    let id = match cached {
      Some(id) => Some(id),
      None => {
        Self::find_check_run(origin, head, (app_id, &token), check.name).await?
      },
    };
    let (status, conclusion) = match check.state {
      CheckState::Queued => (CheckStatus::Queued, None),
      CheckState::InProgress => (CheckStatus::InProgress, None),
      CheckState::Completed(conclusion) => {
        (CheckStatus::Completed, Some(conclusion))
      },
    };
    let body = CheckRunInput {
      name: check.name,
      head_sha: id.is_none().then_some(head.sha.as_str()),
      status,
      conclusion,
      details_url: check.details_url,
      started_at: check.started_at,
      completed_at: check.completed_at,
      output: CheckOutput {
        title:   check.summary,
        summary: check.summary,
      },
    };
    let runs =
      format!("{GITHUB_API}/repos/{}/{}/check-runs", head.owner, head.repo);
    let client = crate::http_client(origin);
    let request = id.map_or_else(
      || client.post(&runs),
      |id| client.patch(format!("{runs}/{id}")),
    );
    let resp = request
      .bearer_auth(&token)
      .header("Accept", "application/vnd.github+json")
      .header("X-GitHub-Api-Version", circus_http::GITHUB_API_VERSION)
      .json(&body)
      .send_checked()
      .await
      .map_err(|e| format!("GitHub check run failed: {}", ErrorChain(&e)))?;
    let rate_limit =
      super::super::extract_rate_limit_from_headers(resp.headers());
    let run = resp
      .json_capped::<CheckRun>(circus_http::JSON_LIMIT)
      .await
      .map_err(|e| format!("GitHub check run failed: {}", ErrorChain(&e)))?;
    {
      let mut ids =
        CHECK_RUN_IDS.lock().unwrap_or_else(PoisonError::into_inner);
      if ids.len() >= CHECK_RUN_IDS_CAP {
        ids.clear();
      }
      ids.insert(slot, run.id);
    }
    super::super::apply_github_rate_limit(rate_limit).await;
    Ok(())
  }

  /// Vote Verified on the patchset `revision` of `change_ref`, with
  /// `message` as the change log entry.
  ///
  /// # Errors
  ///
  /// Returns an error if the request fails or Gerrit rejects the review.
  pub async fn post_review(
    &self,
    origin: Origin,
    change_ref: ChangeRef,
    revision: &str,
    passed: bool,
    message: &str,
  ) -> Result<(), circus_http::Error> {
    let url = self.api_url(&format!(
      "changes/{}/revisions/{revision}/review",
      self.change_id(change_ref.change())
    ));
    let body = ReviewInput {
      labels: VerifiedLabel {
        verified: if passed { 1 } else { -1 },
      },
      message,
      tag: "autogenerated:circus",
      notify: if passed { Notify::None } else { Notify::Owner },
    };

    crate::http_client(origin)
      .post(&url)
      .basic_auth(&self.username, Some(&self.http_password))
      .json(&body)
      .send_checked()
      .await?;
    info!(%change_ref, passed, "Posted Gerrit review");
    Ok(())
  }
}

impl Notifier for GithubStatusChannel {
  fn applies_to(&self, _event: &BuildEvent) -> bool {
    true
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let (owner, repo) =
      parse_github_repo(&event.project_url).ok_or_else(|| {
        format!("Cannot parse GitHub repo from {}", event.project_url)
      })?;
    let (state, description) = event.github_state();
    let url = format!(
      "https://api.github.com/repos/{owner}/{repo}/statuses/{}",
      event.commit_hash
    );
    let body = GithubGiteaCommitStatusPayload::new(event, state, description);

    let resp = http
      .post(&url)
      .bearer_auth(&self.token)
      .header("Accept", "application/vnd.github+json")
      .header("X-GitHub-Api-Version", circus_http::GITHUB_API_VERSION)
      .json(&body)
      .send_checked()
      .await
      .map_err(|e| format!("GitHub status failed: {}", ErrorChain(&e)))?;
    let rate_limit =
      super::super::extract_rate_limit_from_headers(resp.headers());
    info!(build_id = %event.build_id, "Set GitHub commit status: {state}");
    super::super::apply_github_rate_limit(rate_limit).await;
    Ok(())
  }
}

impl Notifier for GiteaStatusChannel {
  fn applies_to(&self, _event: &BuildEvent) -> bool {
    true
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let (owner, repo) = parse_gitea_repo(&event.project_url, &self.base_url)
      .ok_or_else(|| {
        format!("Cannot parse Gitea repo from {}", event.project_url)
      })?;
    let (state, description) = event.github_state();
    let url = format!(
      "{}/api/v1/repos/{owner}/{repo}/statuses/{}",
      self.base_url.trim_end_matches('/'),
      event.commit_hash
    );
    let body = GithubGiteaCommitStatusPayload::new(event, state, description);

    http
      .post(&url)
      .header("Authorization", format!("token {}", self.token))
      .json(&body)
      .send_checked()
      .await
      .map_err(|e| format!("Gitea status failed: {}", ErrorChain(&e)))?;
    info!(build_id = %event.build_id, "Set Gitea commit status: {state}");
    Ok(())
  }
}

#[derive(Serialize)]
struct BreweryCheckUpdate<'a> {
  version:     u32,
  sequence:    i64,
  sha:         &'a str,
  context:     String,
  title:       &'a str,
  summary:     &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  details_url: Option<&'a str>,
  status:      BreweryStatus,
  #[serde(skip_serializing_if = "Option::is_none")]
  conclusion:  Option<BreweryConclusion>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum BreweryStatus {
  Queued,
  InProgress,
  Completed,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum BreweryConclusion {
  Success,
  Failure,
  Cancelled,
  TimedOut,
  Error,
}

const fn brewery_run(
  status: BuildStatus,
) -> (i64, BreweryStatus, Option<BreweryConclusion>) {
  let conclusion = match status {
    BuildStatus::Pending => return (1, BreweryStatus::Queued, None),
    BuildStatus::Running => return (2, BreweryStatus::InProgress, None),
    BuildStatus::Succeeded => BreweryConclusion::Success,
    BuildStatus::Failed
    | BuildStatus::DependencyFailed
    | BuildStatus::FailedWithOutput
    | BuildStatus::NonDeterministic
    | BuildStatus::CachedFailure
    | BuildStatus::OomKilled => BreweryConclusion::Failure,
    BuildStatus::Cancelled | BuildStatus::Aborted => {
      BreweryConclusion::Cancelled
    },
    BuildStatus::Timeout => BreweryConclusion::TimedOut,
    BuildStatus::UnsupportedSystem
    | BuildStatus::LogLimitExceeded
    | BuildStatus::NarSizeLimitExceeded => BreweryConclusion::Error,
  };
  (3, BreweryStatus::Completed, Some(conclusion))
}

impl Notifier for BreweryCheckChannel {
  fn applies_to(&self, _event: &BuildEvent) -> bool {
    true
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let key = self.key().map_err(|e| e.to_string())?;
    let (sequence, status, conclusion) = brewery_run(event.status);
    let update = BreweryCheckUpdate {
      version: 1,
      sequence,
      sha: &event.commit_hash,
      context: format!("circus/{}", event.job_name),
      title: &event.job_name,
      summary: event.github_state().1,
      details_url: event.build_url.as_deref(),
      status,
      conclusion,
    };
    let body = serde_json::to_vec(&update)
      .map_err(|e| format!("Failed to serialize Brewery check: {e}"))?;
    let run_id = format!("{}-{}", event.build_id, event.attempt);
    let url = self.callback_url.replace(BREWERY_EXTERNAL_ID, &run_id);

    crate::http_client(origin)
      .put(&url)
      .header("Content-Type", "application/json")
      .header("X-Brewery-Signature-256", sign_body(&key, &body)?)
      .body(body)
      .send_checked()
      .await
      .map_err(|e| format!("Brewery check failed: {}", ErrorChain(&e)))?;
    info!(build_id = %event.build_id, ?status, "Set Brewery check");
    Ok(())
  }
}

impl Notifier for GitlabStatusChannel {
  fn applies_to(&self, _event: &BuildEvent) -> bool {
    true
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let project_path = parse_gitlab_project(&event.project_url, &self.base_url)
      .ok_or_else(|| {
        format!("Cannot parse GitLab project from {}", event.project_url)
      })?;
    let (state, description) = event.gitlab_state();
    let encoded_project = urlencoding::encode(&project_path);
    let url = format!(
      "{}/api/v4/projects/{}/statuses/{}",
      self.base_url.trim_end_matches('/'),
      encoded_project,
      event.commit_hash
    );
    let body = GitlabCommitStatusPayload::new(event, state, description);

    http
      .post(&url)
      .header("PRIVATE-TOKEN", &self.token)
      .json(&body)
      .send_checked()
      .await
      .map_err(|e| format!("GitLab status failed: {}", ErrorChain(&e)))?;
    info!(build_id = %event.build_id, "Set GitLab commit status: {state}");
    Ok(())
  }
}

impl Notifier for SlackChannel {
  fn applies_to(&self, event: &BuildEvent) -> bool {
    !self.on_failure_only || event.is_failure()
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let status = event.generic_status();
    let body = serde_json::json!({
      "text": format!("CI: {} - {status}", event.job_name),
      "blocks": [{
        "type": "section",
        "text": {
          "type": "mrkdwn",
          "text": format!(
            "*{}* - *{status}*\nProject: {} | Commit: `{}`",
            event.job_name, event.project_name, event.commit_hash
          ),
        },
      }],
    });

    let resp = http
      .post(&self.webhook_url)
      .json(&body)
      .send_redacted()
      .await
      .map_err(|e| notification_delivery_failed("Slack", e))?;

    if resp.status() == StatusCode::TOO_MANY_REQUESTS {
      let retry = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("60");
      return Err(format!("Slack rate limited; retry-after={retry}"));
    }

    resp
      .checked()
      .await
      .map_err(|e| notification_delivery_failed("Slack", e))?;
    info!(build_id = %event.build_id, "Slack notification sent");
    Ok(())
  }
}

impl Notifier for EmailConfig {
  fn applies_to(&self, event: &BuildEvent) -> bool {
    !self.on_failure_only || event.is_failure()
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let status = event.email_status();
    let subject = format!(
      "[circus] {status} - {} ({})",
      event.job_name, event.project_name
    );
    let body = format!(
      "Build notification from circus\n\nProject: {}\nJob: {}\nStatus: \
       {}\nDerivation: {}\nOutput: {}\nBuild ID: {}\n",
      event.project_name,
      event.job_name,
      status,
      event.drv_path,
      event.build_output.as_deref().unwrap_or("N/A"),
      event.build_id,
    );

    let from: Mailbox = self.from_address.parse().map_err(|e| {
      format!("Invalid from address '{}': {e}", self.from_address)
    })?;

    let transport = |server: String| {
      let mailer =
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(server)
          .port(self.smtp_port);
      let mailer = if self.tls {
        let tls = TlsParameters::new(self.smtp_host.clone())
          .map_err(|e| format!("Failed to create SMTP transport: {e}"))?;
        mailer.tls(Tls::Wrapper(tls))
      } else {
        mailer
      };
      let mailer = if let (Some(user), Some(pass)) =
        (&self.smtp_user, &self.smtp_password)
      {
        mailer.credentials(Credentials::new(user.clone(), pass.clone()))
      } else {
        mailer
      };

      Ok::<_, String>(mailer.build())
    };

    // lettre resolves the host itself, so project channels connect to an
    // address checked here and keep the name for TLS.
    let mailer = match origin {
      Origin::Instance => transport(self.smtp_host.clone())?,
      Origin::Project => {
        let addrs = resolve_public(&self.smtp_host, self.smtp_port)
          .await
          .map_err(|e| format!("Failed to resolve SMTP host: {e}"))?;
        let mut last_error = String::new();
        let mut reachable = None;

        for addr in addrs {
          let mailer = transport(addr.ip().to_string())?;

          match mailer.test_connection().await {
            Ok(true) => {
              reachable = Some(mailer);
              break;
            },
            Ok(false) => last_error = format!("{addr} did not answer NOOP"),
            Err(e) => last_error = format!("{addr}: {e}"),
          }
        }

        reachable.ok_or_else(|| {
          format!("Failed to connect to SMTP host: {last_error}")
        })?
      },
    };

    for to_addr in &self.to_addresses {
      let to: Mailbox = match to_addr.parse() {
        Ok(addr) => addr,
        Err(e) => {
          warn!("Invalid to address '{to_addr}': {e}");
          continue;
        },
      };
      let email = Message::builder()
        .from(from.clone())
        .to(to)
        .subject(&subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body.clone())
        .map_err(|e| format!("Failed to build email: {e}"))?;
      AsyncTransport::send(&mailer, email)
        .await
        .map_err(|e| format!("Failed to send email to {to_addr}: {e}"))?;
      info!(build_id = %event.build_id, to = to_addr, "Email notification sent");
    }
    Ok(())
  }
}

impl Notifier for DiscordChannel {
  fn applies_to(&self, event: &BuildEvent) -> bool {
    !self.on_failure_only || event.is_failure()
  }

  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    let http = crate::http_client(origin);
    let status = event.generic_status();
    let build_url = event
      .build_url
      .as_deref()
      .map_or_else(String::new, |url| format!("\nBuild URL: {url}"));
    let body = serde_json::json!({
      "content": format!(
        "**{}** - *{status}*\nProject: {} | Commit: `{}`{build_url}",
        event.job_name, event.project_name, event.commit_hash
        ),
        "allowed_mentions": {"parse": []},
    });

    let resp = http
      .post(&self.webhook_url)
      .json(&body)
      .send_redacted()
      .await
      .map_err(|e| notification_delivery_failed("Discord", e))?;

    if resp.status() == StatusCode::TOO_MANY_REQUESTS {
      let retry = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("60");
      return Err(format!("Discord rate limited; retry-after={retry}"));
    }

    resp
      .checked()
      .await
      .map_err(|e| notification_delivery_failed("Discord", e))?;
    info!(build_id = %event.build_id, "Discord notification sent");
    Ok(())
  }
}

/// The webhook URL is itself the Discord or Slack credential, so the error
/// leaves it out.
fn notification_delivery_failed(
  channel: &str,
  error: circus_http::Error,
) -> String {
  match error {
    circus_http::Error::Status { status, body, .. } => {
      format!("{channel} returned {status}: {body}")
    },
    other => {
      std::error::Error::source(&other).map_or_else(
        || format!("{channel} webhook failed"),
        |cause| format!("{channel} webhook failed: {}", ErrorChain(cause)),
      )
    },
  }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "Fine in tests")]
mod tests {
  use circus_common::models::BuildStatus;
  use uuid::Uuid;

  use super::*;

  fn event(build_url: Option<&str>) -> BuildEvent {
    BuildEvent {
      build_id:     Uuid::nil(),
      build_url:    build_url.map(str::to_owned),
      status:       BuildStatus::Succeeded,
      job_name:     "job".to_owned(),
      drv_path:     "/nix/store/job.drv".to_owned(),
      build_output: None,
      project_name: "project".to_owned(),
      project_url:  "https://example.org/project".to_owned(),
      commit_hash:  "abc".to_owned(),
      attempt:      0,
    }
  }

  fn status_payloads(
    event: &BuildEvent,
  ) -> (serde_json::Value, serde_json::Value) {
    let github_gitea = serde_json::to_value(
      GithubGiteaCommitStatusPayload::new(event, "success", "ok"),
    )
    .unwrap();
    let gitlab = serde_json::to_value(GitlabCommitStatusPayload::new(
      event, "success", "ok",
    ))
    .unwrap();
    (github_gitea, gitlab)
  }

  #[test]
  fn forge_status_payloads_include_and_omit_build_target_url() {
    let configured = event(Some("https://circus.example.org/build/123"));
    let (github_gitea, gitlab) = status_payloads(&configured);

    for body in [&github_gitea, &gitlab] {
      assert_eq!(body["target_url"], "https://circus.example.org/build/123");
    }
    assert_eq!(github_gitea["context"], "circus/job");
    assert!(github_gitea.get("name").is_none());
    assert_eq!(gitlab["name"], "circus/job");
    assert!(gitlab.get("context").is_none());

    let unconfigured = event(None);
    let (github_gitea, gitlab) = status_payloads(&unconfigured);
    assert!(github_gitea.get("target_url").is_none());
    assert!(gitlab.get("target_url").is_none());
  }
}
