//! Notification dispatch for build events.
//!
//! Delivery is driven by per-project [`notification_configs`] rows, merged with
//! the global `[notifications]` config as a fallback for any channel a project
//! has not configured. The same [`NotificationChannel`] objects are used on
//! both the immediate path and the persistent retry-queue path, so behavior is
//! identical regardless of `enable_retry_queue`.

mod channel;
mod event;

use std::{
  borrow::Cow,
  collections::HashMap,
  sync::{LazyLock, Mutex, PoisonError},
  time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub use channel::{
  CheckConclusion,
  CheckState,
  GerritAccount,
  GerritChange,
  GerritChangeKind,
  GerritChangeStatus,
  GerritLabel,
  GerritMessage,
  GerritReviewChannel,
  GerritRevision,
  GerritVote,
  GithubCheck,
  NotificationChannel,
  Origin,
  PullRequestHead,
};
use circus_common::{
  PgPool,
  gerrit::ChangeRef,
  models::{
    Build,
    BuildStatus,
    DEPENDENCY_JOB_PREFIX,
    NotificationConfig,
    NotificationType,
    Project,
  },
  repo,
};
use circus_config::NotificationsConfig;
use circus_logs::ErrorChain;
pub use event::BuildEvent;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};
use url::Url;
use uuid::Uuid;

static INSTANCE_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
  circus_http::api()
    .build()
    .expect("build notification HTTP client")
});
static PROJECT_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
  circus_http::public_only(circus_http::api())
    .build()
    .expect("build notification HTTP client")
});

/// The shared client for channels of `origin`.
pub(crate) fn http_client(origin: Origin) -> &'static reqwest::Client {
  match origin {
    Origin::Instance => &INSTANCE_HTTP,
    Origin::Project => &PROJECT_HTTP,
  }
}

#[derive(Debug, Clone, Copy)]
pub struct RateLimitState {
  pub limit:     u64,
  pub remaining: u64,
  pub reset_at:  u64,
}

#[must_use]
pub fn extract_rate_limit_from_headers(
  headers: &reqwest::header::HeaderMap,
) -> Option<RateLimitState> {
  let limit = headers
    .get("X-RateLimit-Limit")?
    .to_str()
    .ok()?
    .parse()
    .ok()?;
  let remaining = headers
    .get("X-RateLimit-Remaining")?
    .to_str()
    .ok()?
    .parse()
    .ok()?;
  let reset_at = headers
    .get("X-RateLimit-Reset")?
    .to_str()
    .ok()?
    .parse()
    .ok()?;
  Some(RateLimitState {
    limit,
    remaining,
    reset_at,
  })
}

#[must_use]
pub fn calculate_delay(state: &RateLimitState, now: u64) -> u64 {
  let seconds_until_reset = state.reset_at.saturating_sub(now).max(1);
  let consumed = state.limit.saturating_sub(state.remaining);
  let delay = (consumed * 5) / seconds_until_reset;
  delay.max(1)
}

fn unix_now_secs() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map_or(0, |duration| duration.as_secs())
}

/// Log when the GitHub rate budget runs low and sleep when it is critical,
/// mirroring Hydra's adaptive backoff thresholds (2000 warn / 1000 sleep).
pub(crate) async fn apply_github_rate_limit(
  rate_limit: Option<RateLimitState>,
) {
  let Some(rate_limit) = rate_limit else {
    return;
  };
  let now = unix_now_secs();
  if rate_limit.remaining <= 2000 {
    let seconds_until_reset = rate_limit.reset_at.saturating_sub(now);
    info!(
      "GitHub rate limit: {}/{}, resets in {}s",
      rate_limit.remaining, rate_limit.limit, seconds_until_reset
    );
  }
  if rate_limit.remaining <= 1000 {
    let delay = calculate_delay(&rate_limit, now);
    warn!(
      "GitHub rate limit critical: {}/{}, sleeping {}s",
      rate_limit.remaining, rate_limit.limit, delay
    );
    tokio::time::sleep(Duration::from_secs(delay)).await;
  }
}

fn project_channels<'a>(
  rows: &'a [NotificationConfig],
  encryption_key: Option<&'a str>,
) -> impl Iterator<Item = NotificationChannel> + 'a {
  rows.iter().filter_map(move |row| {
    NotificationChannel::from_stored(
      row.notification_type,
      &row.config,
      encryption_key,
      Origin::Project,
    )
    .inspect_err(|e| {
      warn!(
        project_id = %row.project_id,
        notification_type = %row.notification_type,
        "Skipping invalid per-project notification config: {e}"
      );
    })
    .ok()
  })
}

/// Resolve the effective notification channels for a project: per-project
/// configs take precedence, and the global config fills in any channel kind the
/// project has not configured.
async fn resolve_channels(
  pool: Option<&PgPool>,
  project: &Project,
  config: &NotificationsConfig,
  encryption_key: Option<&str>,
) -> Vec<(NotificationChannel, Origin)> {
  let mut channels = Vec::new();
  let mut configured_types: Vec<NotificationType> = Vec::new();

  // Per-project channels (decrypted from the database).
  if let Some(pool) = pool {
    match repo::notification_configs::list_for_project(pool, project.id).await {
      Ok(rows) => {
        for channel in project_channels(&rows, encryption_key) {
          configured_types.push(channel.notification_type());
          channels.push((channel, Origin::Project));
        }
      },
      Err(e) => {
        error!(
          project = %project.name,
          "Failed to load per-project notification configs: {e}"
        );
      },
    }
  }

  // Global fallback for any channel kind the project did not configure.
  for channel in global_fallback_channels(config) {
    if inherits_channel(
      channel.notification_type(),
      &project.repository_url,
      &configured_types,
    ) {
      channels.push((channel, Origin::Instance));
    }
  }

  channels
}

/// Global channel names before project-specific filtering and overrides.
#[must_use]
pub fn global_channel_names(config: &NotificationsConfig) -> Vec<&'static str> {
  global_fallback_channels(config)
    .iter()
    .map(|channel| channel.notification_type().as_str())
    .collect()
}

/// Validate runtime-checked global notification secrets (such as RSA PEM keys).
///
/// # Errors
///
/// Returns a validation error when a configured global secret fails parsing.
pub fn validate_global_config(
  config: &NotificationsConfig,
) -> circus_common::Result<()> {
  if let Some(key) = config
    .github_app_private_key
    .as_deref()
    .filter(|key| !key.trim().is_empty())
  {
    circus_common::github_app::validate_private_key(key).map_err(|e| {
      circus_common::CiError::Validation(format!(
        "invalid notifications.github_app_private_key: {e:#}"
      ))
    })?;
  }
  Ok(())
}

fn inherits_channel(
  kind: NotificationType,
  project_url: &str,
  overrides: &[NotificationType],
) -> bool {
  (kind != NotificationType::GithubStatus || project_url.contains("github.com"))
    && !overrides.contains(&kind)
}

/// Channel types inherited by a project, without delivery credentials.
#[must_use]
pub fn inherited_channels(
  config: &circus_config::Config,
  project_url: &str,
  rows: &[NotificationConfig],
) -> Vec<NotificationType> {
  let overrides: Vec<_> = project_channels(
    rows,
    config.server.webhook_secret_encryption_key.as_deref(),
  )
  .map(|channel| channel.notification_type())
  .collect();
  let mut kinds = config.ui.global_channels.clone();
  for channel in global_fallback_channels(&config.notifications) {
    let kind = channel.notification_type();
    if !kinds.contains(&kind) {
      kinds.push(kind);
    }
  }
  kinds.retain(|kind| inherits_channel(*kind, project_url, &overrides));
  kinds
}

fn global_fallback_channels(
  config: &NotificationsConfig,
) -> Vec<NotificationChannel> {
  use channel::{
    DiscordChannel,
    GiteaStatusChannel,
    GithubStatusChannel,
    GitlabStatusChannel,
    SlackChannel,
    WebhookChannel,
  };

  let mut out = Vec::new();
  if let Some(url) = &config.webhook_url {
    out.push(NotificationChannel::Webhook(WebhookChannel {
      url: url.clone(),
      ..Default::default()
    }));
  }
  let github_token = config
    .github_token
    .as_deref()
    .filter(|token| !token.trim().is_empty());
  let github_app_key = config
    .github_app_private_key
    .as_deref()
    .filter(|key| !key.trim().is_empty());
  if let (Some(app_id), Some(key)) = (config.github_app_id, github_app_key) {
    out.push(NotificationChannel::GithubStatus(GithubStatusChannel {
      github_app_id: Some(app_id),
      github_app_private_key: Some(key.to_owned()),
      ..Default::default()
    }));
  } else if let Some(token) = github_token {
    out.push(NotificationChannel::GithubStatus(GithubStatusChannel {
      token: token.to_owned(),
      ..Default::default()
    }));
  }
  if let (Some(base_url), Some(token)) =
    (&config.gitea_url, &config.gitea_token)
  {
    out.push(NotificationChannel::GiteaStatus(GiteaStatusChannel {
      base_url: base_url.clone(),
      token: token.clone(),
      ..Default::default()
    }));
  }
  if let (Some(base_url), Some(token)) =
    (&config.gitlab_url, &config.gitlab_token)
  {
    out.push(NotificationChannel::GitlabStatus(GitlabStatusChannel {
      base_url: base_url.clone(),
      token: token.clone(),
      ..Default::default()
    }));
  }
  if let Some(slack) = &config.slack {
    out.push(NotificationChannel::Slack(SlackChannel {
      webhook_url: slack.webhook_url.clone(),
      on_failure_only: slack.on_failure_only,
      ..Default::default()
    }));
  }
  if let Some(email) = &config.email {
    let mut email = email.clone();
    email.smtp_password_file = None;
    out.push(NotificationChannel::Email(email));
  }
  if let Some(discord) = &config.discord {
    out.push(NotificationChannel::Discord(DiscordChannel {
      webhook_url: discord.webhook_url.clone(),
      on_failure_only: discord.on_failure_only,
      ..Default::default()
    }));
  }
  out
}

/// Deliver the applicable channels for an event, either immediately or by
/// enqueuing retry-queue tasks. `commit_status_only` restricts delivery to the
/// forge commit-status channels (used on build-created/started transitions).
async fn dispatch(
  pool: Option<&PgPool>,
  build: &Build,
  project: &Project,
  commit_hash: &str,
  config: &NotificationsConfig,
  encryption_key: Option<&str>,
  commit_status_only: bool,
) {
  let event = BuildEvent::from_build(
    build,
    project,
    commit_hash,
    config.public_url.as_ref(),
  );

  // Intermediate dependency builds are internal scheduling artifacts; their
  // status is rolled up into the top-level job. Forwarding them would pollute
  // commit statuses (and every other channel) with one entry per dependency.
  if event.is_dependency() {
    return;
  }

  let channels = resolve_channels(pool, project, config, encryption_key).await;

  if let Some(pool) = pool {
    for (channel, _) in &channels {
      if let NotificationChannel::GerritReview(gerrit) = channel
        && gerrit.posts_github_checks()
      {
        let (pool, gerrit, build) =
          (pool.clone(), gerrit.clone(), build.clone());
        tokio::spawn(async move {
          mirror_job_check(&pool, &gerrit, &build).await;
        });
      }
    }
  }

  // The retry queue persists secrets in the task payload, so it requires an
  // encryption key. Without one, fall back to immediate delivery rather than
  // writing plaintext secrets to the database.
  let use_queue =
    config.enable_retry_queue && pool.is_some() && encryption_key.is_some();
  if config.enable_retry_queue && encryption_key.is_none() {
    warn!(
      build_id = %build.id,
      "Notification retry queue is enabled but \
       server.webhook_secret_encryption_key is unset; delivering immediately"
    );
  }

  for (channel, origin) in &channels {
    if commit_status_only && !channel.is_commit_status() {
      continue;
    }
    if !channel.applies_to(&event) {
      continue;
    }

    match (use_queue, pool) {
      (true, Some(pool)) => {
        enqueue(
          pool,
          channel,
          *origin,
          &event,
          config.max_retry_attempts,
          encryption_key,
        )
        .await;
      },
      (false, Some(pool)) => {
        if channel.is_commit_status() {
          match stale_commit_status_event(pool, channel, &event).await {
            Ok(true) => continue,
            Ok(false) => (),
            Err(e) => {
              warn!(
                  build_id = %build.id,
                  notification_type = %channel.notification_type(),
                  "Skipping commit status, freshness check failed: {e}"
              );
              continue;
            },
          }
        }

        if let Err(e) = channel.deliver(&event, *origin).await {
          error!(
              build_id = %build.id,
              notification_type = %channel.notification_type(),
              "Notification delivery failed: {e}"
          );
        }
      },
      (_, None) => {
        if channel.is_commit_status() {
          warn!(
              build_id = %build.id,
              notification_type = %channel.notification_type(),
              "Delivering commit status without freshness check"
          );
        }

        if let Err(e) = channel.deliver(&event, *origin).await {
          error!(
              build_id = %build.id,
              notification_type = %channel.notification_type(),
              "Notification delivery failed: {e}"
          );
        }
      },
    }
  }
}

/// A retry-queue task's payload, with the channel's secrets encrypted.
#[derive(Serialize, Deserialize)]
struct TaskPayload<'a> {
  channel: serde_json::Value,
  // Tasks queued before `origin` existed get the stricter guard.
  #[serde(default)]
  origin:  Origin,
  event:   Cow<'a, BuildEvent>,
}

/// Serialize a channel + event into a retry-queue task (secrets re-encrypted).
async fn enqueue(
  pool: &PgPool,
  channel: &NotificationChannel,
  origin: Origin,
  event: &BuildEvent,
  max_attempts: i32,
  encryption_key: Option<&str>,
) {
  let (notification_type, stored) = match channel.to_stored(encryption_key) {
    Ok(parts) => parts,
    Err(e) => {
      error!("Failed to serialize notification for queue: {e}");
      return;
    },
  };
  let payload = TaskPayload {
    channel: stored,
    origin,
    event: Cow::Borrowed(event),
  };
  let payload = match serde_json::to_value(payload) {
    Ok(payload) => payload,
    Err(e) => {
      error!("Failed to serialize notification for queue: {e}");
      return;
    },
  };
  if let Err(e) = repo::notification_tasks::create(
    pool,
    notification_type,
    payload,
    max_attempts,
  )
  .await
  {
    error!(build_id = %event.build_id, "Failed to enqueue {notification_type} notification: {e}");
  }
}

/// Dispatch all configured notifications for a completed build.
pub async fn dispatch_build_finished(
  pool: Option<&PgPool>,
  build: &Build,
  project: &Project,
  commit_hash: &str,
  config: &NotificationsConfig,
  encryption_key: Option<&str>,
) {
  info!(
    build_id = %build.id,
    enable_retry_queue = config.enable_retry_queue,
    pool_present = pool.is_some(),
    "Dispatching build finished notifications"
  );
  dispatch(
    pool,
    build,
    project,
    commit_hash,
    config,
    encryption_key,
    false,
  )
  .await;
}

/// Dispatch commit-status notifications when a build is created (pending).
pub async fn dispatch_build_created(
  pool: &PgPool,
  build: &Build,
  project: &Project,
  commit_hash: &str,
  config: &NotificationsConfig,
  encryption_key: Option<&str>,
) {
  dispatch(
    Some(pool),
    build,
    project,
    commit_hash,
    config,
    encryption_key,
    true,
  )
  .await;
  info!(
    build_id = %build.id,
    job = %build.job_name,
    status = %build.status,
    "Dispatched commit status notification for build creation"
  );
}

/// Dispatch commit-status notifications when a build starts (running).
pub async fn dispatch_build_started(
  pool: &PgPool,
  build: &Build,
  project: &Project,
  commit_hash: &str,
  config: &NotificationsConfig,
  encryption_key: Option<&str>,
) {
  dispatch(
    Some(pool),
    build,
    project,
    commit_hash,
    config,
    encryption_key,
    true,
  )
  .await;
  info!(
    build_id = %build.id,
    job = %build.job_name,
    status = %build.status,
    "Dispatched commit status notification for build start"
  );
}

/// Process a notification task from the retry queue.
///
/// # Errors
///
/// Returns an error string if notification delivery fails, so the caller can
/// record it and schedule a retry.
pub async fn process_notification_task(
  pool: &PgPool,
  task: &circus_common::models::NotificationTask,
  encryption_key: Option<&str>,
) -> Result<(), String> {
  let payload = TaskPayload::deserialize(&task.payload)
    .map_err(|e| format!("Invalid notification task payload: {e}"))?;
  let channel = NotificationChannel::from_stored(
    task.notification_type,
    &payload.channel,
    encryption_key,
    payload.origin,
  )
  .map_err(|e| format!("Invalid stored notification channel: {e}"))?;
  let event = payload.event;

  if event.is_dependency() {
    return Ok(());
  }

  if channel.is_commit_status()
    && stale_commit_status_event(pool, &channel, &event).await?
  {
    info!(
      build_id = %event.build_id,
      notification_type = %task.notification_type,
      status = ?event.status,
      "Skipping stale commit status notification"
    );
    return Ok(());
  }

  channel.deliver(&event, payload.origin).await
}

const fn status_rank(status: BuildStatus) -> u8 {
  match status {
    BuildStatus::Pending => 0,
    BuildStatus::Running => 1,
    _ => 2,
  }
}

async fn stale_commit_status_event(
  pool: &PgPool,
  channel: &NotificationChannel,
  event: &BuildEvent,
) -> Result<bool, String> {
  let build = repo::builds::get(pool, event.build_id).await.map_err(|e| {
    format!("Failed to load build for notification freshness: {e}")
  })?;
  // Brewery opens one run per attempt, so an earlier attempt still has to
  // close its own run.
  if event.attempt < build.attempt {
    let closes_own_run =
      matches!(channel, NotificationChannel::BreweryCheck(_))
        && event.status.is_finished();
    return Ok(!closes_own_run);
  }
  if build.status == event.status {
    return Ok(false);
  }
  if status_rank(build.status) > status_rank(event.status) {
    return Ok(true);
  }
  Ok(event.status.is_finished() && !build.status.is_finished())
}

/// The project's Gerrit review channel, if one is configured and enabled.
///
/// # Errors
///
/// Returns an error if the configs cannot be loaded or the stored channel is
/// invalid.
pub async fn gerrit_review_channel(
  pool: &PgPool,
  project_id: Uuid,
  encryption_key: Option<&str>,
) -> circus_common::error::Result<Option<GerritReviewChannel>> {
  let rows =
    repo::notification_configs::list_for_project(pool, project_id).await?;
  let Some(row) = rows
    .into_iter()
    .find(|row| row.notification_type == NotificationType::GerritReview)
  else {
    return Ok(None);
  };

  match NotificationChannel::from_stored(
    row.notification_type,
    &row.config,
    encryption_key,
    Origin::Project,
  )? {
    NotificationChannel::GerritReview(channel) => Ok(Some(channel)),
    other => {
      Err(circus_common::error::CiError::Internal(format!(
        "gerrit_review config parsed as {}",
        other.notification_type()
      )))
    },
  }
}

/// Whether Gerrit cannot have recorded a review that failed this way, so
/// posting it again cannot add a second change log entry.
fn review_not_recorded(error: &circus_http::Error) -> bool {
  match error {
    circus_http::Error::Status { status, .. } => {
      matches!(status.as_u16(), 429 | 502 | 503 | 504)
    },
    circus_http::Error::Request { source, .. } => source.is_connect(),
    _ => false,
  }
}

/// Vote Verified once on every patchset whose evaluations all finished.
///
/// A verdict is claimed in the database before it is posted. A failure that
/// Gerrit may have recorded keeps the claim, so that verdict is never posted
/// again.
pub async fn post_gerrit_verdicts(pool: &PgPool, encryption_key: Option<&str>) {
  let due = match repo::gerrit_reviews::list_due(pool).await {
    Ok(due) => due,
    Err(e) => {
      warn!("Failed to list due Gerrit verdicts: {e}");
      return;
    },
  };

  for verdict in due {
    let channel = match gerrit_review_channel(
      pool,
      verdict.project_id,
      encryption_key,
    )
    .await
    {
      Ok(Some(channel)) => channel,
      Ok(None) => continue,
      Err(e) => {
        warn!(project_id = %verdict.project_id, "Skipping Gerrit verdict: {e}");
        continue;
      },
    };

    let current = match channel
      .change(Origin::Project, verdict.change_ref.change())
      .await
    {
      Ok(change) => change.current_revision == verdict.commit_hash,
      Err(e) => {
        warn!(change_ref = %verdict.change_ref, "Gerrit change read failed, retrying later: {}", ErrorChain(&e));
        continue;
      },
    };
    if !current {
      // Uploading the newer patchset cancels this one's builds, so its verdict
      // would be a failure that says nothing about the code.
      let recorded = match repo::gerrit_reviews::claim(pool, &verdict).await {
        Ok(true) => {
          repo::gerrit_reviews::mark_failed(
            pool,
            &verdict,
            "patchset is no longer current",
          )
          .await
        },
        Ok(false) => Ok(()),
        Err(e) => Err(e),
      };
      if let Err(e) = recorded {
        error!(change_ref = %verdict.change_ref, "Failed to record Gerrit verdict: {e}");
      }
      continue;
    }

    let outcome = if verdict.passed { "passed" } else { "failed" };
    let links = verdict
      .evaluation_ids
      .iter()
      .map(|id| {
        format!(
          "{}/evaluation/{id}",
          channel.circus_url.trim_end_matches('/')
        )
      })
      .collect::<Vec<_>>()
      .join("\n");
    let message = format!("circus {outcome}\n\n{links}");
    post_gerrit_verdict(pool, &channel, &verdict, &message).await;
  }
}

/// Set the `circus` check run on the GitHub pull request `change_ref` was
/// imported from, when the channel has a GitHub App and it was imported.
pub async fn mirror_github_check(
  channel: &GerritReviewChannel,
  change_ref: ChangeRef,
  state: CheckState,
  summary: &str,
) {
  let Some(head) = pull_request_head(channel, change_ref).await else {
    return;
  };
  let now = Timestamp::now();
  let details_url = checks_url(channel, change_ref, None);
  let check = GithubCheck {
    name: "circus",
    state,
    title: summary,
    summary,
    text: None,
    details_url: Some(&details_url),
    external_id: None,
    started_at: matches!(state, CheckState::InProgress).then_some(now),
    completed_at: matches!(state, CheckState::Completed(_)).then_some(now),
  };
  if let Err(e) = channel
    .post_github_check(Origin::Project, &head, &check)
    .await
  {
    warn!(%change_ref, "Cannot set the GitHub check of {change_ref}: {e}");
  }
}

/// Set the `circus / <job>` check run of `build` on the GitHub pull request
/// its Gerrit patchset was imported from.
async fn mirror_job_check(
  pool: &PgPool,
  channel: &GerritReviewChannel,
  build: &Build,
) {
  let evaluation = match repo::evaluations::get(pool, build.evaluation_id).await
  {
    Ok(evaluation) => evaluation,
    Err(e) => {
      warn!(build_id = %build.id, "Cannot read the evaluation of {}: {e}", build.id);
      return;
    },
  };
  let Some(change_ref) = evaluation
    .pr_head_branch
    .as_deref()
    .and_then(|branch| branch.parse::<ChangeRef>().ok())
  else {
    return;
  };
  let Some(head) = pull_request_head(channel, change_ref).await else {
    return;
  };
  let jobs = match repo::builds::list_for_evaluation(pool, build.evaluation_id)
    .await
  {
    Ok(jobs) => jobs,
    Err(e) => {
      warn!(build_id = %build.id, "Cannot list the builds beside {}: {e}", build.id);
      return;
    },
  };
  let shown = shown_job_name(build, &jobs);
  let took = build
    .started_at
    .zip(build.completed_at)
    .and_then(|(start, end)| Duration::try_from(end.duration_since(start)).ok())
    .map_or_default(took);
  let kind = build.status.to_string().replace('_', " ");
  let (state, summary) = match build.status {
    BuildStatus::Pending => (CheckState::Queued, "queued".to_owned()),
    BuildStatus::Running => (CheckState::InProgress, "running".to_owned()),
    BuildStatus::Succeeded => {
      (
        CheckState::Completed(CheckConclusion::Success),
        format!("succeeded{took}"),
      )
    },
    BuildStatus::UnsupportedSystem => {
      (
        CheckState::Completed(CheckConclusion::Neutral),
        "no builder for its system".to_owned(),
      )
    },
    BuildStatus::Aborted | BuildStatus::Cancelled => {
      (CheckState::Completed(CheckConclusion::Cancelled), kind)
    },
    BuildStatus::Timeout => {
      (
        CheckState::Completed(CheckConclusion::TimedOut),
        format!("{kind}{took}"),
      )
    },
    BuildStatus::Failed
    | BuildStatus::DependencyFailed
    | BuildStatus::FailedWithOutput
    | BuildStatus::CachedFailure
    | BuildStatus::LogLimitExceeded
    | BuildStatus::NarSizeLimitExceeded
    | BuildStatus::NonDeterministic
    | BuildStatus::OomKilled => {
      (
        CheckState::Completed(CheckConclusion::Failure),
        format!("{kind}{took}"),
      )
    },
  };
  let name = format!("circus / {shown}");
  let details_url = checks_url(channel, change_ref, Some(shown));
  let completed = matches!(state, CheckState::Completed(_));
  let check = GithubCheck {
    name: &name,
    state,
    title: &summary,
    summary: &summary,
    text: None,
    details_url: Some(&details_url),
    external_id: None,
    started_at: build
      .started_at
      .filter(|_| !matches!(state, CheckState::Queued)),
    completed_at: build
      .completed_at
      .or_else(|| completed.then(Timestamp::now))
      .filter(|_| completed),
  };
  if let Err(e) = channel
    .post_github_check(Origin::Project, &head, &check)
    .await
  {
    warn!(%change_ref, job = %build.job_name, "Cannot set the GitHub check of {change_ref}: {e}");
  }
}

/// " in 2m 12s", for a check run summary.
fn took(elapsed: Duration) -> String {
  let seconds = elapsed.as_secs();
  match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
    (0, 0, s) => format!(" in {s}s"),
    (0, m, s) => format!(" in {m}m {s}s"),
    (h, m, _) => format!(" in {h}h {m}m"),
  }
}

/// The Checks tab of `change_ref` in Gerrit, with `job`'s run selected.
/// A job without its system, and a dependency by its store path name.
fn short_name(build: &Build) -> &str {
  let job = build.job_name.as_str();
  if build.is_dependency() {
    return job
      .strip_prefix(DEPENDENCY_JOB_PREFIX)
      .and_then(|path| path.get(33..))
      .unwrap_or(job);
  }
  build
    .system
    .as_deref()
    .and_then(|system| job.strip_prefix(system)?.strip_prefix('.'))
    .unwrap_or(job)
}

/// The name Gerrit's Checks tab gives `build`, which its link selects. The
/// circus plugin shortens every name, and keeps the full job name of any
/// build whose short name another build of the evaluation shares.
fn shown_job_name<'a>(build: &'a Build, evaluation: &[Build]) -> &'a str {
  let short = short_name(build);
  let shared = evaluation
    .iter()
    .any(|other| other.id != build.id && short_name(other) == short);
  if shared { &build.job_name } else { short }
}

fn checks_url(
  channel: &GerritReviewChannel,
  change_ref: ChangeRef,
  job: Option<&str>,
) -> String {
  let selected = job.map_or_default(|job| {
    format!("&checksRunsSelected={}", urlencoding::encode(job))
  });
  format!(
    "{}/c/{}/+/{}/{}?tab=checks{selected}",
    channel.base_url.trim_end_matches('/'),
    channel.project,
    change_ref.change(),
    change_ref.patchset()
  )
}

/// Pull request heads by Gerrit project and patchset, so a patchset's builds
/// read its change log once.
type HeadCache =
  HashMap<(String, ChangeRef), (Option<PullRequestHead>, Instant)>;
static PULL_REQUEST_HEADS: LazyLock<Mutex<HeadCache>> =
  LazyLock::new(Mutex::default);
const HEAD_REUSE: Duration = Duration::from_mins(2);

/// The pull request commit `change_ref` was imported from, when the channel
/// posts GitHub check runs and it was imported.
async fn pull_request_head(
  channel: &GerritReviewChannel,
  change_ref: ChangeRef,
) -> Option<PullRequestHead> {
  if !channel.posts_github_checks() {
    return None;
  }
  let slot = (channel.project.clone(), change_ref);
  {
    let mut heads = PULL_REQUEST_HEADS
      .lock()
      .unwrap_or_else(PoisonError::into_inner);
    heads.retain(|_, (_, read)| read.elapsed() < HEAD_REUSE);
    if let Some((head, _)) = heads.get(&slot) {
      return head.clone();
    }
  }
  let head = match channel.pull_request_head(Origin::Project, change_ref).await
  {
    Ok(head) => head,
    Err(e) => {
      warn!(%change_ref, "Cannot read the pull request of {change_ref}: {}", ErrorChain(&e));
      return None;
    },
  };
  PULL_REQUEST_HEADS
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
    .insert(slot, (head.clone(), Instant::now()));
  head
}

/// Claim `verdict` and vote it with `message` as the change log entry.
///
/// A failure that Gerrit may have recorded keeps the claim, so that verdict is
/// never posted again.
pub async fn post_gerrit_verdict(
  pool: &PgPool,
  channel: &GerritReviewChannel,
  verdict: &repo::gerrit_reviews::DueVerdict,
  message: &str,
) {
  match repo::gerrit_reviews::claim(pool, verdict).await {
    Ok(true) => {},
    Ok(false) => return,
    Err(e) => {
      warn!(change_ref = %verdict.change_ref, "Failed to claim Gerrit verdict: {e}");
      return;
    },
  }

  let posted = channel
    .post_review(
      Origin::Project,
      verdict.change_ref,
      &verdict.commit_hash,
      verdict.passed,
      message,
    )
    .await;
  let recorded = match posted {
    Ok(()) => {
      let (conclusion, summary) = if verdict.passed {
        (CheckConclusion::Success, "circus passed")
      } else {
        (CheckConclusion::Failure, "circus failed")
      };
      mirror_github_check(
        channel,
        verdict.change_ref,
        CheckState::Completed(conclusion),
        summary,
      )
      .await;
      repo::gerrit_reviews::mark_posted(pool, verdict).await
    },
    Err(e) if review_not_recorded(&e) => {
      warn!(change_ref = %verdict.change_ref, "Gerrit review failed, retrying later: {}", ErrorChain(&e));
      repo::gerrit_reviews::release(pool, verdict).await
    },
    Err(e) => {
      let reason = ErrorChain(&e).to_string();
      error!(change_ref = %verdict.change_ref, "Gerrit review failed, not retrying: {reason}");
      repo::gerrit_reviews::mark_failed(pool, verdict, &reason).await
    },
  };

  if let Err(e) = recorded {
    error!(change_ref = %verdict.change_ref, "Failed to record Gerrit verdict: {e}");
  }
}

/// Resolve `*_file` secrets, validate, and encrypt the secret fields of every
/// declarative notification config in place, ahead of
/// [`circus_common::bootstrap::run`].
///
/// The notification repo layer stores config blobs verbatim, so secret-file
/// resolution, encryption, and validation happen here, where the channel types
/// live. This keeps `circus-common` free of any dependency on this crate.
///
/// # Errors
///
/// Returns an error if a `*_file` secret cannot be read, is empty, or collides
/// with an inline field, if any declarative notification config is invalid (bad
/// URL, unknown type, ...), or if encryption fails (e.g. a secret is configured
/// but no encryption key is available).
pub fn encrypt_declarative_notifications(
  config: &mut circus_config::DeclarativeConfig,
  encryption_key: Option<&str>,
) -> circus_common::error::Result<()> {
  for project in &mut config.projects {
    for notification in &mut project.notifications {
      notification.config =
        NotificationChannel::encrypt_declarative_into_stored(
          notification.notification_type,
          &notification.config,
          encryption_key,
          Origin::Project,
        )?;
    }
  }
  Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForgeUrl {
  host: String,
  path: String,
}

impl ForgeUrl {
  pub(crate) fn parse(raw: &str) -> Option<Self> {
    let raw = raw.trim();
    if raw.is_empty() {
      return None;
    }

    if let Ok(url) = Url::parse(raw) {
      let host = url.host_str()?.to_ascii_lowercase();
      let path = normalize_repo_path(url.path())?;
      return Some(Self { host, path });
    }

    let (prefix, path) = raw.split_once(':')?;
    let host = prefix.strip_prefix("git@")?.to_ascii_lowercase();
    let path = normalize_repo_path(path)?;
    Some(Self { host, path })
  }

  fn matches_base(&self, base_url: &str) -> bool {
    Url::parse(base_url)
      .ok()
      .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
      .is_some_and(|host| host == self.host)
  }

  fn owner_repo(&self) -> Option<(String, String)> {
    let (owner, repo) = self.path.split_once('/')?;
    Some((owner.to_string(), repo.to_string()))
  }

  fn project_path(&self) -> String {
    self.path.clone()
  }
}

fn normalize_repo_path(path: &str) -> Option<String> {
  let path = path.trim_start_matches('/').trim_end_matches(".git");
  (!path.is_empty()).then(|| path.to_string())
}

pub(crate) fn parse_github_repo(url: &str) -> Option<(String, String)> {
  let url = ForgeUrl::parse(url)?;
  (url.host == "github.com").then_some(())?;
  url.owner_repo()
}

pub(crate) fn parse_gitea_repo(
  repo_url: &str,
  base_url: &str,
) -> Option<(String, String)> {
  let url = ForgeUrl::parse(repo_url)?;
  url.matches_base(base_url).then_some(())?;
  url.owner_repo()
}

pub(crate) fn parse_gitlab_project(
  repo_url: &str,
  base_url: &str,
) -> Option<String> {
  let url = ForgeUrl::parse(repo_url)?;
  url.matches_base(base_url).then_some(())?;
  Some(url.project_path())
}

#[cfg(test)]
#[expect(clippy::unwrap_used, clippy::panic, reason = "fine in tests")]
mod tests {
  use super::*;

  #[test]
  fn test_parse_github_repo_https() {
    let result = parse_github_repo("https://github.com/owner/repo.git");
    assert_eq!(result, Some(("owner".to_string(), "repo".to_string())));

    let result = parse_github_repo("https://github.com/owner/repo");
    assert_eq!(result, Some(("owner".to_string(), "repo".to_string())));
  }

  #[test]
  fn test_parse_github_repo_ssh() {
    let result = parse_github_repo("git@github.com:owner/repo.git");
    assert_eq!(result, Some(("owner".to_string(), "repo".to_string())));
  }

  #[test]
  fn test_parse_github_repo_invalid() {
    assert_eq!(parse_github_repo("https://gitlab.com/owner/repo"), None);
    assert_eq!(parse_github_repo("invalid-url"), None);
  }

  #[test]
  fn test_parse_gitea_repo() {
    let result = parse_gitea_repo(
      "https://gitea.example.com/owner/repo.git",
      "https://gitea.example.com",
    );
    assert_eq!(result, Some(("owner".to_string(), "repo".to_string())));

    let result = parse_gitea_repo(
      "https://gitea.example.com/owner/repo",
      "https://gitea.example.com/",
    );
    assert_eq!(result, Some(("owner".to_string(), "repo".to_string())));
  }

  #[test]
  fn test_parse_gitlab_project() {
    let result = parse_gitlab_project(
      "https://gitlab.com/group/subgroup/repo.git",
      "https://gitlab.com",
    );
    assert_eq!(result, Some("group/subgroup/repo".to_string()));

    let result = parse_gitlab_project(
      "https://gitlab.com/owner/repo",
      "https://gitlab.com/",
    );
    assert_eq!(result, Some("owner/repo".to_string()));
  }

  #[test]
  fn test_parse_gitlab_project_ssh() {
    let result = parse_gitlab_project(
      "git@gitlab.com:group/repo.git",
      "https://gitlab.com",
    );
    assert_eq!(result, Some("group/repo".to_string()));
  }

  #[test]
  fn test_parse_gitlab_project_ssh_nested_group() {
    let result = parse_gitlab_project(
      "git@gitlab.com:group/subgroup/repo.git",
      "https://gitlab.com",
    );
    assert_eq!(result, Some("group/subgroup/repo".to_string()));
  }

  #[test]
  fn global_channel_names_skip_incomplete_configs() {
    let config = NotificationsConfig {
      github_token: Some("github-secret".into()),
      gitea_url: Some("https://codeberg.org".into()),
      gitea_token: Some("codeberg-secret".into()),
      gitlab_token: Some("missing-base-url".into()),
      ..Default::default()
    };
    assert_eq!(global_channel_names(&config), [
      "github_status",
      "gitea_status"
    ]);
    let server = circus_config::Config {
      notifications: config,
      ..Default::default()
    };
    assert_eq!(
      inherited_channels(&server, "https://codeberg.org/example/project", &[]),
      [NotificationType::GiteaStatus]
    );

    let app_only = NotificationsConfig {
      github_app_id: Some(42),
      github_app_private_key: Some("pem".into()),
      ..Default::default()
    };
    assert_eq!(global_channel_names(&app_only), ["github_status"]);

    let partial_app = NotificationsConfig {
      github_app_id: Some(42),
      ..Default::default()
    };
    assert_eq!(global_channel_names(&partial_app), Vec::<&str>::new());
  }

  #[test]
  fn global_email_fallback_strips_resolved_password_file_for_queue() {
    let config = NotificationsConfig {
      email: Some(circus_config::EmailConfig {
        smtp_host:          "smtp.example.com".into(),
        smtp_port:          587,
        smtp_user:          Some("ci".into()),
        smtp_password:      Some("smtp-secret".into()),
        smtp_password_file: Some("/nonexistent/smtp-password".into()),
        from_address:       "ci@example.com".into(),
        to_addresses:       vec!["dev@example.com".into()],
        tls:                true,
        on_failure_only:    false,
      }),
      ..Default::default()
    };
    let channels = global_fallback_channels(&config);
    assert_eq!(channels.len(), 1);
    let NotificationChannel::Email(email) = &channels[0] else {
      panic!("expected email channel");
    };
    assert!(email.smtp_password_file.is_none());

    let key = Some("test-encryption-key");
    let (kind, stored) = channels[0].to_stored(key).unwrap();
    let loaded =
      NotificationChannel::from_stored(kind, &stored, key, Origin::Instance)
        .unwrap();
    let NotificationChannel::Email(loaded) = loaded else {
      panic!("expected email channel");
    };
    assert_eq!(loaded.smtp_password.as_deref(), Some("smtp-secret"));
    assert!(loaded.smtp_password_file.is_none());
  }
}
