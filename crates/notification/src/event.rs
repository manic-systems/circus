//! The delivery-facing snapshot of a build event.
//!
//! [`BuildEvent`] is built once from a [`Build`] and [`Project`] and carries
//! everything a notification channel needs to render and deliver a message. It
//! is also the unit serialized into the retry-queue task payload, so it owns
//! the status-to-forge mappings that delivery relies on.

use std::time::Duration;

use circus_common::models::{Build, BuildStatus, Project};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

/// A point-in-time view of a build, decoupled from the live database rows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildEvent {
  pub build_id:      Uuid,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub build_url:     Option<String>,
  pub status:        BuildStatus,
  pub job_name:      String,
  pub drv_path:      String,
  pub build_output:  Option<String>,
  pub project_name:  String,
  /// The project's repository URL (used to derive forge owner/repo/project).
  pub project_url:   String,
  pub commit_hash:   String,
  #[serde(default)]
  pub attempt:       i32,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub started_at:    Option<Timestamp>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub completed_at:  Option<Timestamp>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub system:        Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub error_message: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub log_path:      Option<String>,
}

fn build_page_url(public_url: Option<&Url>, build_id: Uuid) -> Option<String> {
  let base = public_url?.as_str().trim_end_matches('/');
  Some(format!("{base}/build/{build_id}"))
}

impl BuildEvent {
  /// Capture a build event from the live build and project rows.
  #[must_use]
  pub fn from_build(
    build: &Build,
    project: &Project,
    commit_hash: &str,
    public_url: Option<&Url>,
  ) -> Self {
    Self {
      build_id:      build.id,
      build_url:     build_page_url(public_url, build.id),
      status:        build.status,
      job_name:      build.job_name.clone(),
      drv_path:      build.drv_path.clone(),
      build_output:  build.build_output_path.clone(),
      project_name:  project.name.clone(),
      project_url:   project.repository_url.clone(),
      commit_hash:   commit_hash.to_string(),
      attempt:       build.attempt,
      started_at:    build.started_at,
      completed_at:  build.completed_at,
      system:        build.system.clone(),
      error_message: build.error_message.clone(),
      log_path:      build.log_path.clone(),
    }
  }

  /// Elapsed build duration when both `started_at` and `completed_at` are set.
  #[must_use]
  pub fn duration(&self) -> Option<Duration> {
    let (start, end) = self.started_at.zip(self.completed_at)?;
    Duration::try_from(end.duration_since(start)).ok()
  }

  /// Raw log endpoint derived from `build_url`, when configured.
  #[must_use]
  pub fn raw_log_url(&self) -> Option<String> {
    let suffix = format!("/build/{}", self.build_id);
    let base = self.build_url.as_deref()?.strip_suffix(&suffix)?;
    Some(format!("{base}/api/v1/builds/{}/log", self.build_id))
  }

  /// Whether this event represents a failed build (anything that is not a
  /// success). Used by channels honoring `on_failure_only`.
  #[must_use]
  pub const fn is_failure(&self) -> bool {
    !self.status.is_success()
  }

  /// Whether this event is an intermediate dependency build synthesized from
  /// the derivation graph rather than a top-level jobset job. Such builds are
  /// excluded from notification dispatch to avoid polluting commit statuses.
  #[must_use]
  pub fn is_dependency(&self) -> bool {
    self
      .job_name
      .starts_with(circus_common::models::DEPENDENCY_JOB_PREFIX)
  }

  /// Coarse status string for generic webhook payloads.
  #[must_use]
  pub const fn generic_status(&self) -> &'static str {
    match self.status {
      BuildStatus::Succeeded => "success",
      BuildStatus::Failed
      | BuildStatus::CachedFailure
      | BuildStatus::DependencyFailed
      | BuildStatus::FailedWithOutput
      | BuildStatus::Timeout
      | BuildStatus::LogLimitExceeded
      | BuildStatus::NarSizeLimitExceeded
      | BuildStatus::NonDeterministic
      | BuildStatus::OomKilled => "failure",
      BuildStatus::Cancelled => "cancelled",
      BuildStatus::Aborted => "aborted",
      BuildStatus::UnsupportedSystem => "skipped",
      BuildStatus::Pending | BuildStatus::Running => "pending",
    }
  }

  /// GitHub/Gitea commit-status `(state, description)` mapping.
  #[must_use]
  pub const fn github_state(&self) -> (&'static str, &'static str) {
    match self.status {
      BuildStatus::Succeeded => ("success", "Build succeeded"),
      BuildStatus::Failed
      | BuildStatus::DependencyFailed
      | BuildStatus::FailedWithOutput
      | BuildStatus::NonDeterministic => ("failure", "Build failed"),
      BuildStatus::CachedFailure => ("failure", "Build failed previously"),
      BuildStatus::Running => ("pending", "Build in progress"),
      BuildStatus::Pending => ("pending", "Build queued"),
      BuildStatus::Cancelled => ("error", "Build cancelled"),
      BuildStatus::Aborted => ("error", "Build aborted"),
      BuildStatus::Timeout => ("error", "Build timed out"),
      BuildStatus::UnsupportedSystem => ("error", "Unsupported system"),
      BuildStatus::LogLimitExceeded => ("error", "Log limit exceeded"),
      BuildStatus::NarSizeLimitExceeded => ("error", "NAR size limit exceeded"),
      BuildStatus::OomKilled => ("failure", "Build failed (OOM)"),
    }
  }

  /// GitLab commit-status `(state, description)` mapping (distinct state
  /// vocabulary from GitHub/Gitea).
  #[must_use]
  pub const fn gitlab_state(&self) -> (&'static str, &'static str) {
    match self.status {
      BuildStatus::Succeeded => ("success", "Build succeeded"),
      BuildStatus::Failed
      | BuildStatus::DependencyFailed
      | BuildStatus::FailedWithOutput
      | BuildStatus::NonDeterministic => ("failed", "Build failed"),
      BuildStatus::CachedFailure => ("failed", "Build failed previously"),
      BuildStatus::Running => ("running", "Build in progress"),
      BuildStatus::Pending => ("pending", "Build queued"),
      BuildStatus::Cancelled => ("canceled", "Build cancelled"),
      BuildStatus::Aborted => ("canceled", "Build aborted"),
      BuildStatus::Timeout => ("failed", "Build timed out"),
      BuildStatus::UnsupportedSystem => ("skipped", "Unsupported system"),
      BuildStatus::LogLimitExceeded => ("failed", "Log limit exceeded"),
      BuildStatus::NarSizeLimitExceeded => {
        ("failed", "NAR size limit exceeded")
      },
      BuildStatus::OomKilled => ("failed", "Build failed (OOM)"),
    }
  }

  /// Human-facing status label for email subjects/bodies.
  #[must_use]
  pub const fn email_status(&self) -> &'static str {
    match self.status {
      BuildStatus::Succeeded => "SUCCESS",
      BuildStatus::Failed
      | BuildStatus::CachedFailure
      | BuildStatus::DependencyFailed
      | BuildStatus::FailedWithOutput
      | BuildStatus::Timeout
      | BuildStatus::LogLimitExceeded
      | BuildStatus::NarSizeLimitExceeded
      | BuildStatus::NonDeterministic
      | BuildStatus::OomKilled => "FAILURE",
      BuildStatus::Cancelled => "CANCELLED",
      BuildStatus::Aborted => "ABORTED",
      BuildStatus::UnsupportedSystem => "UNSUPPORTED",
      BuildStatus::Pending | BuildStatus::Running => "PENDING",
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn event_with_job(job_name: &str) -> BuildEvent {
    BuildEvent {
      build_id:      Uuid::nil(),
      build_url:     None,
      status:        BuildStatus::Succeeded,
      job_name:      job_name.to_string(),
      drv_path:      "/nix/store/x.drv".to_string(),
      build_output:  None,
      project_name:  "proj".to_string(),
      project_url:   "https://github.com/owner/repo".to_string(),
      commit_hash:   "abc".to_string(),
      attempt:       0,
      started_at:    None,
      completed_at:  None,
      system:        None,
      error_message: None,
      log_path:      None,
    }
  }

  #[test]
  fn top_level_job_is_not_a_dependency() {
    assert!(!event_with_job("hello").is_dependency());
  }

  #[test]
  fn drv_prefixed_job_is_a_dependency() {
    assert!(event_with_job("drv:abc-foo-1.0").is_dependency());
  }

  #[test]
  #[expect(clippy::unwrap_used, reason = "The URL is a fixed test input")]
  fn build_page_url_uses_configured_public_url() {
    let public_url = Url::parse("https://circus.example.org///").unwrap();

    assert_eq!(
      build_page_url(Some(&public_url), Uuid::nil()),
      Some(format!("https://circus.example.org/build/{}", Uuid::nil()))
    );
    assert_eq!(build_page_url(None, Uuid::nil()), None);
  }

  #[test]
  #[expect(clippy::unwrap_used, reason = "Fixed test inputs")]
  fn timestamps_round_trip_and_default_when_absent() {
    let base = event_with_job("hello");
    let raw = serde_json::to_value(&base).unwrap();
    assert!(
      raw.get("started_at").is_none() && raw.get("completed_at").is_none()
    );
    let decoded: BuildEvent = serde_json::from_value(raw).unwrap();
    assert_eq!((decoded.started_at, decoded.completed_at), (None, None));

    let t0 = "2026-12-29T12:00:00Z".parse::<Timestamp>().unwrap();
    let t1 = "2026-12-29T12:01:30Z".parse::<Timestamp>().unwrap();
    let json = serde_json::to_value(BuildEvent {
      started_at: Some(t0),
      completed_at: Some(t1),
      ..base
    })
    .unwrap();
    let rt: BuildEvent = serde_json::from_value(json).unwrap();
    assert_eq!((rt.started_at, rt.completed_at), (Some(t0), Some(t1)));
  }
}
