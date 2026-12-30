//! GitHub App installation tokens and Check Runs delivery.

use std::{
  collections::HashMap,
  fmt::Write as _,
  path::Path,
  sync::{LazyLock, Mutex, PoisonError},
  time::{Duration, Instant},
};

use circus_common::{
  github_app::{GithubApp, TokenPermission},
  log_storage::{read_log_tail, strip_ansi},
  models::BuildStatus,
};
use circus_http::{RequestExt as _, ResponseExt as _};
use circus_logs::ErrorChain;
use jiff::Timestamp;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use super::Origin;
use crate::BuildEvent;

pub(super) const GITHUB_API: &str = "https://api.github.com";

const GITHUB_TOKEN_REUSE: Duration = Duration::from_mins(55);
const CHECK_RUN_IDS_CAP: usize = 4096;
const MAX_ERROR_SUMMARY_BYTES: usize = 4_096;
const MAX_LOG_TAIL_LINES: usize = 100;
const MAX_LOG_TAIL_BYTES: usize = 58_000;

/// State of a GitHub Check Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
  Queued,
  InProgress,
  Completed(CheckConclusion),
}

/// Conclusion of a completed GitHub Check Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckConclusion {
  Success,
  Failure,
  Neutral,
  Cancelled,
  TimedOut,
  Skipped,
}

/// Payload for creating or updating a GitHub Check Run.
#[derive(Debug)]
pub struct GithubCheck<'a> {
  pub name:         &'a str,
  pub state:        CheckState,
  pub title:        &'a str,
  pub summary:      &'a str,
  pub text:         Option<&'a str>,
  pub details_url:  Option<&'a str>,
  pub external_id:  Option<&'a str>,
  pub started_at:   Option<Timestamp>,
  pub completed_at: Option<Timestamp>,
}

#[derive(Serialize)]
struct CheckRunInput<'a> {
  name:         &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  head_sha:     Option<&'a str>,
  #[serde(skip_serializing_if = "Option::is_none")]
  external_id:  Option<&'a str>,
  status:       &'static str,
  #[serde(skip_serializing_if = "Option::is_none")]
  conclusion:   Option<CheckConclusion>,
  #[serde(skip_serializing_if = "Option::is_none")]
  details_url:  Option<&'a str>,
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
  #[serde(skip_serializing_if = "Option::is_none")]
  text:    Option<&'a str>,
}

impl<'a> CheckRunInput<'a> {
  const fn new(check: &GithubCheck<'a>, head_sha: Option<&'a str>) -> Self {
    let (status, conclusion) = match check.state {
      CheckState::Queued => ("queued", None),
      CheckState::InProgress => ("in_progress", None),
      CheckState::Completed(conclusion) => ("completed", Some(conclusion)),
    };
    Self {
      name: check.name,
      head_sha,
      external_id: check.external_id,
      status,
      conclusion,
      details_url: check.details_url,
      started_at: check.started_at,
      completed_at: check.completed_at,
      output: CheckOutput {
        title:   check.title,
        summary: check.summary,
        text:    check.text,
      },
    }
  }
}

#[derive(Deserialize)]
struct CheckRun {
  id:     u64,
  #[serde(default)]
  status: Option<String>,
  app:    Option<CheckApp>,
}

#[derive(Deserialize)]
struct CheckApp {
  id: u64,
}

#[derive(Deserialize)]
struct CheckRuns {
  check_runs: Vec<CheckRun>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct TokenSlot {
  app_id:     u64,
  key_hash:   [u8; 32],
  owner:      String,
  repo:       String,
  permission: TokenPermission,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct RunSlot {
  app_id: u64,
  owner:  String,
  repo:   String,
  sha:    String,
  name:   String,
}

/// Installation tokens by app, key digest, repository, and permission. GitHub
/// expires one after an hour.
static GITHUB_TOKENS: LazyLock<Mutex<HashMap<TokenSlot, (String, Instant)>>> =
  LazyLock::new(Mutex::default);

/// Open check run ids by app, repo, sha, and name so updates PATCH in place.
static CHECK_RUN_IDS: LazyLock<Mutex<HashMap<RunSlot, u64>>> =
  LazyLock::new(Mutex::default);

/// Scoped GitHub App client for creating and updating Check Runs on one repo.
pub(super) struct GithubChecksClient<'a> {
  pub origin: Origin,
  pub app_id: u64,
  pub key:    &'a str,
  pub owner:  &'a str,
  pub repo:   &'a str,
}

impl GithubChecksClient<'_> {
  fn token_slot(&self, permission: TokenPermission) -> TokenSlot {
    TokenSlot {
      app_id: self.app_id,
      key_hash: Sha256::digest(self.key.as_bytes()).into(),
      owner: self.owner.to_owned(),
      repo: self.repo.to_owned(),
      permission,
    }
  }

  fn run_slot(&self, sha: &str, name: &str) -> RunSlot {
    RunSlot {
      app_id: self.app_id,
      owner:  self.owner.to_owned(),
      repo:   self.repo.to_owned(),
      sha:    sha.to_owned(),
      name:   name.to_owned(),
    }
  }

  async fn token(&self, slot: &TokenSlot) -> Result<String, String> {
    if let Some((token, minted)) = GITHUB_TOKENS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .get(slot)
      && minted.elapsed() < GITHUB_TOKEN_REUSE
    {
      return Ok(token.clone());
    }

    let token = GithubApp::from_key(self.app_id, self.key, GITHUB_API)
      .map_err(|e| format!("GitHub App key: {e:#}"))?
      .repository_token(self.owner, self.repo, &[], slot.permission)
      .await
      .map_err(|e| format!("GitHub App token: {e:#}"))?;
    GITHUB_TOKENS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(slot.clone(), (token.clone(), Instant::now()));
    Ok(token)
  }

  async fn send(
    &self,
    request: reqwest::RequestBuilder,
    token: &str,
    slot: &TokenSlot,
    context: &str,
  ) -> Result<reqwest::Response, String> {
    request
      .bearer_auth(token)
      .header("Accept", "application/vnd.github+json")
      .header("X-GitHub-Api-Version", circus_http::GITHUB_API_VERSION)
      .send_checked()
      .await
      .map_err(|e| {
        if e.status() == Some(StatusCode::UNAUTHORIZED) {
          GITHUB_TOKENS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(slot);
        }
        format!("{context}: {}", ErrorChain(&e))
      })
  }

  async fn find_open_run(
    &self,
    sha: &str,
    name: &str,
    token: &str,
    slot: &TokenSlot,
  ) -> Result<Option<u64>, String> {
    let url = format!(
      "{GITHUB_API}/repos/{}/{}/commits/{sha}/check-runs?check_name={}&\
       filter=latest",
      self.owner,
      self.repo,
      urlencoding::encode(name)
    );
    let resp = self
      .send(
        crate::http_client(self.origin).get(&url),
        token,
        slot,
        "GitHub check run lookup failed",
      )
      .await?;
    let runs = resp
      .json_capped::<CheckRuns>(circus_http::JSON_LIMIT)
      .await
      .map_err(|e| {
        format!("GitHub check run lookup failed: {}", ErrorChain(&e))
      })?;
    Ok(
      runs
        .check_runs
        .into_iter()
        .find(|run| {
          run.app.as_ref().is_some_and(|app| app.id == self.app_id)
            && run.status.as_deref() != Some("completed")
        })
        .map(|run| run.id),
    )
  }

  pub(super) async fn post_check_run(
    &self,
    sha: &str,
    check: &GithubCheck<'_>,
  ) -> Result<(), String> {
    let token_slot = self.token_slot(TokenPermission::Checks);
    let token = self.token(&token_slot).await?;

    let run_slot = self.run_slot(sha, check.name);
    let cached = CHECK_RUN_IDS
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .get(&run_slot)
      .copied();
    let id = match cached {
      Some(id) => Some(id),
      None => {
        self
          .find_open_run(sha, check.name, &token, &token_slot)
          .await?
      },
    };

    let body = CheckRunInput::new(check, id.is_none().then_some(sha));
    let runs_url =
      format!("{GITHUB_API}/repos/{}/{}/check-runs", self.owner, self.repo);
    let http = crate::http_client(self.origin);
    let req = id
      .map_or_else(
        || http.post(&runs_url),
        |id| http.patch(format!("{runs_url}/{id}")),
      )
      .json(&body);
    let resp = self
      .send(req, &token, &token_slot, "GitHub check run failed")
      .await?;

    let rate_limit =
      super::super::extract_rate_limit_from_headers(resp.headers());
    let run = resp
      .json_capped::<CheckRun>(circus_http::JSON_LIMIT)
      .await
      .map_err(|e| format!("GitHub check run failed: {}", ErrorChain(&e)))?;

    {
      let mut ids =
        CHECK_RUN_IDS.lock().unwrap_or_else(PoisonError::into_inner);
      if matches!(check.state, CheckState::Completed(_)) {
        ids.remove(&run_slot);
      } else {
        if ids.len() >= CHECK_RUN_IDS_CAP {
          ids.clear();
        }
        ids.insert(run_slot, run.id);
      }
    }

    super::super::apply_github_rate_limit(rate_limit).await;
    Ok(())
  }
}

pub(super) async fn deliver_build_check(
  origin: Origin,
  app_id: u64,
  key: &str,
  owner: &str,
  repo: &str,
  event: &BuildEvent,
) -> Result<(), String> {
  let name = format!("circus/{}", event.job_name);
  let external_id = event.build_id.to_string();
  let state = build_check_state(event.status);
  let title = check_title(event);
  let summary = check_summary(event);
  let text = check_log_text(event).await;
  let (started_at, completed_at) = check_timestamps(state, event);

  let check = GithubCheck {
    name: &name,
    state,
    title: &title,
    summary: &summary,
    text: text.as_deref(),
    details_url: event.build_url.as_deref(),
    external_id: Some(&external_id),
    started_at,
    completed_at,
  };
  let client = GithubChecksClient {
    origin,
    app_id,
    key,
    owner,
    repo,
  };
  client.post_check_run(&event.commit_hash, &check).await?;
  info!(build_id = %event.build_id, ?state, "Set GitHub check run");
  Ok(())
}

const fn build_check_state(status: BuildStatus) -> CheckState {
  match status {
    BuildStatus::Pending => CheckState::Queued,
    BuildStatus::Running => CheckState::InProgress,
    BuildStatus::Succeeded => CheckState::Completed(CheckConclusion::Success),
    BuildStatus::Cancelled | BuildStatus::Aborted => {
      CheckState::Completed(CheckConclusion::Cancelled)
    },
    BuildStatus::Timeout => CheckState::Completed(CheckConclusion::TimedOut),
    BuildStatus::UnsupportedSystem => {
      CheckState::Completed(CheckConclusion::Skipped)
    },
    BuildStatus::Failed
    | BuildStatus::DependencyFailed
    | BuildStatus::FailedWithOutput
    | BuildStatus::CachedFailure
    | BuildStatus::LogLimitExceeded
    | BuildStatus::NarSizeLimitExceeded
    | BuildStatus::NonDeterministic
    | BuildStatus::OomKilled => CheckState::Completed(CheckConclusion::Failure),
  }
}

fn check_timestamps(
  state: CheckState,
  event: &BuildEvent,
) -> (Option<Timestamp>, Option<Timestamp>) {
  match state {
    CheckState::Queued => (None, None),
    CheckState::InProgress => (event.started_at, None),
    CheckState::Completed(_) => {
      let end = event.completed_at;
      let start = match (event.started_at, end) {
        (Some(s), Some(e)) => Some(s.min(e)),
        (s, e) => s.or(e),
      };
      (start, end)
    },
  }
}

fn format_duration(duration: Duration) -> String {
  let secs = duration.as_secs();
  if secs >= 3600 {
    format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
  } else if secs >= 60 {
    format!("{}m {}s", secs / 60, secs % 60)
  } else {
    format!("{secs}s")
  }
}

fn check_title(event: &BuildEvent) -> String {
  if event.status == BuildStatus::Succeeded
    && event.started_at.is_none()
    && event.completed_at.is_some()
  {
    return "Cached build succeeded".to_owned();
  }

  let base = match event.status {
    BuildStatus::DependencyFailed => "Dependency failed",
    _ => event.github_state().1,
  };
  match event.duration() {
    Some(duration) if event.status.is_finished() => {
      format!("{base} in {}", format_duration(duration))
    },
    _ => base.to_owned(),
  }
}

fn format_fenced_block(lang: &str, body: &str) -> String {
  let (mut max_run, mut run) = (0usize, 0usize);
  for byte in body.bytes() {
    run = if byte == b'`' { run + 1 } else { 0 };
    max_run = max_run.max(run);
  }
  let fence = "`".repeat(max_run.max(2) + 1);
  format!("{fence}{lang}\n{body}\n{fence}")
}

fn check_summary(event: &BuildEvent) -> String {
  let mut out = format!(
    "| Field | Value |\n| --- | --- |\n| Job | `{}` |\n",
    event.job_name
  );
  if let Some(system) = event.system.as_deref().filter(|s| !s.is_empty()) {
    let _ = writeln!(out, "| System | `{system}` |");
  }
  if let Some(duration) = event.duration() {
    let _ = writeln!(out, "| Duration | {} |", format_duration(duration));
  }
  if event.attempt > 0 {
    let _ = writeln!(out, "| Attempt | {} |", event.attempt + 1);
  }
  let _ = writeln!(out, "| Derivation | `{}` |", event.drv_path);
  if event.status == BuildStatus::Succeeded
    && let Some(output) =
      event.build_output.as_deref().filter(|s| !s.is_empty())
  {
    let _ = writeln!(out, "| Output | `{output}` |");
  }

  if event.is_failure()
    && let Some(raw) = event.error_message.as_deref()
  {
    let cleaned = strip_ansi(raw);
    let trimmed = cleaned.trim();
    if !trimmed.is_empty() {
      let body = if trimmed.len() > MAX_ERROR_SUMMARY_BYTES {
        let end = trimmed.floor_char_boundary(MAX_ERROR_SUMMARY_BYTES);
        format!("{}...", &trimmed[..end])
      } else {
        trimmed.to_owned()
      };
      let _ =
        writeln!(out, "\n**Error**\n\n{}", format_fenced_block("text", &body));
    }
  }

  if let Some(url) = event.build_url.as_deref() {
    let mut links = vec![format!("[View build]({url})")];
    if event.log_path.is_some() || event.status == BuildStatus::Running {
      links.push(format!("[Build log]({url}/log)"));
    }
    if event.log_path.is_some()
      && let Some(raw) = event.raw_log_url()
    {
      links.push(format!("[Raw log]({raw})"));
    }
    let _ = write!(out, "\n{}", links.join(" · "));
  }

  out.trim_end().to_owned()
}

async fn check_log_text(event: &BuildEvent) -> Option<String> {
  if !event.status.is_finished()
    || event.status.is_success()
    || event.status == BuildStatus::UnsupportedSystem
  {
    return None;
  }
  let path = event.log_path.as_deref().filter(|p| !p.is_empty())?;
  let tail = read_log_tail(
    Path::new(path),
    MAX_LOG_TAIL_LINES,
    MAX_LOG_TAIL_BYTES,
  )
  .await
  .inspect_err(|e| {
    warn!(build_id = %event.build_id, path, "Cannot read build log for check run: {e}");
  })
  .ok()?;
  if tail.text.is_empty() {
    return None;
  }

  let heading = if tail.truncated {
    let shown = tail.text.lines().count();
    let unit = if shown == 1 { "line" } else { "lines" };
    format!("### Build log (last {shown} {unit})")
  } else {
    "### Build log".to_owned()
  };
  Some(format!(
    "{heading}\n\n{}",
    format_fenced_block("text", &tail.text)
  ))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "Fine in tests")]
mod tests {
  use uuid::Uuid;

  use super::*;

  fn check_json(
    event: &BuildEvent,
    head_sha: Option<&str>,
  ) -> serde_json::Value {
    let state = build_check_state(event.status);
    let (title, summary) = (check_title(event), check_summary(event));
    let (started_at, completed_at) = check_timestamps(state, event);
    let external_id = event.build_id.to_string();
    serde_json::to_value(CheckRunInput::new(
      &GithubCheck {
        name: "circus/job",
        state,
        title: &title,
        summary: &summary,
        text: None,
        details_url: event.build_url.as_deref(),
        external_id: Some(&external_id),
        started_at,
        completed_at,
      },
      head_sha,
    ))
    .unwrap()
  }

  #[test]
  fn build_status_maps_to_github_check_state_and_payload() {
    use BuildStatus as S;
    use CheckConclusion as C;
    for (status, expected) in [
      (S::Pending, CheckState::Queued),
      (S::Running, CheckState::InProgress),
      (S::Succeeded, CheckState::Completed(C::Success)),
      (S::Cancelled, CheckState::Completed(C::Cancelled)),
      (S::Aborted, CheckState::Completed(C::Cancelled)),
      (S::Timeout, CheckState::Completed(C::TimedOut)),
      (S::UnsupportedSystem, CheckState::Completed(C::Skipped)),
      (S::Failed, CheckState::Completed(C::Failure)),
      (S::OomKilled, CheckState::Completed(C::Failure)),
    ] {
      assert_eq!(build_check_state(status), expected, "for {status:?}");
    }

    let t0 = "2026-12-29T12:00:00Z".parse::<Timestamp>().unwrap();
    let t1 = "2026-12-29T12:00:40Z".parse::<Timestamp>().unwrap();
    let base = BuildEvent {
      build_id:      Uuid::nil(),
      build_url:     Some(format!(
        "https://circus.example.org/build/{}",
        Uuid::nil()
      )),
      status:        S::Succeeded,
      job_name:      "checks.clippy".to_owned(),
      drv_path:      "/nix/store/abc.drv".to_owned(),
      build_output:  None,
      project_name:  "circus".to_owned(),
      project_url:   "https://github.com/o/r".to_owned(),
      commit_hash:   "deadbeef".to_owned(),
      attempt:       0,
      started_at:    None,
      completed_at:  None,
      system:        Some("x86_64-linux".to_owned()),
      error_message: None,
      log_path:      None,
    };

    let pending = check_json(
      &BuildEvent {
        status: S::Pending,
        build_url: None,
        started_at: Some(t0),
        completed_at: Some(t1),
        ..base.clone()
      },
      Some("deadbeef"),
    );
    assert_eq!(pending["status"], "queued");
    assert!(pending.get("details_url").is_none());
    assert!(pending.get("started_at").is_none());
    assert!(pending.get("completed_at").is_none());

    let cached = check_json(
      &BuildEvent {
        completed_at: Some(t1),
        build_output: Some("/nix/store/out".to_owned()),
        ..base.clone()
      },
      None,
    );
    assert_eq!(cached["output"]["title"], "Cached build succeeded");
    assert_eq!(cached["started_at"], "2026-12-29T12:00:40Z");
    assert!(
      cached["output"]["summary"]
        .as_str()
        .unwrap()
        .contains("| Output | `/nix/store/out` |")
    );

    let failed = check_json(
      &BuildEvent {
        status: S::Failed,
        started_at: Some(t0),
        completed_at: Some(t1),
        attempt: 1,
        error_message: Some("\x1b[31mclippy failed\x1b[0m".to_owned()),
        log_path: Some("/var/lib/circus/logs/x.log.zst".to_owned()),
        ..base
      },
      None,
    );
    assert_eq!(failed["output"]["title"], "Build failed in 40s");
    let summary = failed["output"]["summary"].as_str().unwrap();
    assert!(summary.contains("| Attempt | 2 |"));
    assert!(summary.contains("clippy failed") && !summary.contains("\x1b["));
    assert!(
      summary
        .contains("/api/v1/builds/00000000-0000-0000-0000-000000000000/log")
    );

    let block = format_fenced_block("text", "a\n```rust\nerr\n```\nb");
    assert!(block.starts_with("````text\n") && block.ends_with("\n````"));
  }
}
