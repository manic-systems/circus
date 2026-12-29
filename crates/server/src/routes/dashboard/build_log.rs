//! Structured Nix build-log parsing for the dashboard log page.

use std::collections::HashMap;

use circus_common::{log_storage::read_log_file, models::Build};
use circus_config::LogConfig;
use cognos::internal::json::{
  self as nix_json,
  Actions,
  Activities,
  Id,
  ResultType,
};

use super::shared::{
  classify_plain_line,
  classify_verbosity,
  display_log_line,
  strip_ansi,
};
use crate::routes::logs::{ActiveLogFile, resolve_log_path};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Severity {
  Error,
  Warn,
  Notice,
  Info,
  Debug,
  Phase,
}

impl Severity {
  const fn css_class(self) -> &'static str {
    match self {
      Self::Error => "error",
      Self::Warn => "warn",
      Self::Notice => "notice",
      Self::Info => "info",
      Self::Debug => "debug",
      Self::Phase => "phase",
    }
  }
}

impl From<&'static str> for Severity {
  fn from(class: &'static str) -> Self {
    match class {
      "error" => Self::Error,
      "warn" => Self::Warn,
      "notice" => Self::Notice,
      "debug" => Self::Debug,
      "phase" => Self::Phase,
      _ => Self::Info,
    }
  }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ActivityStatus {
  Running,
  Success,
  Failed,
  Open,
}

impl ActivityStatus {
  const fn label(self) -> &'static str {
    match self {
      Self::Running => "running",
      Self::Success => "completed",
      Self::Failed => "failed",
      Self::Open => "open",
    }
  }

  const fn css_class(self) -> &'static str {
    match self {
      Self::Running | Self::Open => "running",
      Self::Success => "success",
      Self::Failed => "failed",
    }
  }
}

#[derive(Clone, Copy)]
enum ActivityKind {
  Unknown,
  CopyPath,
  FileTransfer,
  Realise,
  CopyPaths,
  Builds,
  Build,
  OptimiseStore,
  VerifyPath,
  Substitute,
  QueryPathInfo,
  PostBuildHook,
  BuildWaiting,
  FetchTree,
  FetchToStore,
}

impl ActivityKind {
  const fn label(self) -> &'static str {
    match self {
      Self::Unknown => "activity",
      Self::CopyPath => "copy path",
      Self::FileTransfer => "file transfer",
      Self::Realise => "realise",
      Self::CopyPaths => "copy paths",
      Self::Builds => "build set",
      Self::Build => "build",
      Self::OptimiseStore => "optimise store",
      Self::VerifyPath => "verify path",
      Self::Substitute => "substitute",
      Self::QueryPathInfo => "query path",
      Self::PostBuildHook => "post-build hook",
      Self::BuildWaiting => "waiting",
      Self::FetchTree => "fetch tree",
      Self::FetchToStore => "fetch to store",
    }
  }
}

impl From<Activities> for ActivityKind {
  fn from(activity: Activities) -> Self {
    match activity {
      Activities::Unknown => Self::Unknown,
      Activities::CopyPath => Self::CopyPath,
      Activities::FileTransfer => Self::FileTransfer,
      Activities::Realise => Self::Realise,
      Activities::CopyPaths => Self::CopyPaths,
      Activities::Builds => Self::Builds,
      Activities::Build => Self::Build,
      Activities::OptimiseStore => Self::OptimiseStore,
      Activities::VerifyPath => Self::VerifyPath,
      Activities::Substitute => Self::Substitute,
      Activities::QueryPathInfo => Self::QueryPathInfo,
      Activities::PostBuildHook => Self::PostBuildHook,
      Activities::BuildWaiting => Self::BuildWaiting,
      Activities::FetchTree => Self::FetchTree,
      Activities::FetchToStore => Self::FetchToStore,
    }
  }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum BuildLogLineKind {
  Message,
  Phase,
}

pub(super) struct BuildLogSummaryView {
  pub(super) visible_lines:  usize,
  pub(super) activity_count: usize,
  pub(super) error_count:    usize,
  pub(super) warning_count:  usize,
}

pub(super) struct BuildLogActivityView {
  pub(super) depth:      usize,
  kind:                  ActivityKind,
  pub(super) label:      String,
  pub(super) detail:     String,
  status:                ActivityStatus,
  pub(super) line_count: usize,
  pub(super) line_range: String,
  first_line:            Option<usize>,
  last_line:             Option<usize>,
}

impl BuildLogActivityView {
  pub(super) const fn kind(&self) -> &'static str {
    self.kind.label()
  }

  pub(super) const fn status(&self) -> &'static str {
    self.status.label()
  }

  pub(super) const fn status_class(&self) -> &'static str {
    self.status.css_class()
  }

  pub(super) const fn is_failed(&self) -> bool {
    matches!(self.status, ActivityStatus::Failed)
  }
}

pub(super) struct BuildLogLineView {
  pub(super) number: usize,
  level:             Severity,
  kind:              BuildLogLineKind,
  pub(super) text:   String,
}

impl BuildLogLineView {
  pub(super) const fn level_class(&self) -> &'static str {
    self.level.css_class()
  }

  pub(super) const fn is_phase(&self) -> bool {
    matches!(self.kind, BuildLogLineKind::Phase)
  }
}

fn field_as_display(value: &serde_json::Value) -> Option<String> {
  match value {
    serde_json::Value::String(s) => Some(s.clone()),
    serde_json::Value::Number(n) => Some(n.to_string()),
    serde_json::Value::Bool(b) => Some(b.to_string()),
    _ => None,
  }
}

fn first_field(fields: &[serde_json::Value]) -> String {
  fields.iter().find_map(field_as_display).unwrap_or_default()
}

fn field_at(fields: &[serde_json::Value], index: usize) -> String {
  fields
    .get(index)
    .and_then(field_as_display)
    .unwrap_or_default()
}

fn activity_depth(
  activities: &[BuildLogActivityView],
  activity_index: &HashMap<Id, usize>,
  parent: Id,
) -> usize {
  if parent == 0 {
    return 0;
  }
  activity_index
    .get(&parent)
    .map_or(0, |idx| activities[*idx].depth.saturating_add(1))
    .min(6)
}

fn activity_label(text: &str, fields: &[serde_json::Value]) -> String {
  let text = strip_ansi(text).trim().to_string();
  if text.is_empty() {
    first_field(fields)
  } else {
    text
  }
}

fn activity_detail(
  kind: ActivityKind,
  fields: &[serde_json::Value],
  label: &str,
) -> String {
  let detail = match kind {
    ActivityKind::Builds | ActivityKind::Unknown => String::new(),
    ActivityKind::Build => field_at(fields, 0),
    ActivityKind::Substitute => {
      let cache = field_at(fields, 1);
      if cache.starts_with("http://") || cache.starts_with("https://") {
        format!("from {cache}")
      } else {
        field_at(fields, 0)
      }
    },
    _ => first_field(fields),
  };

  if detail == label {
    String::new()
  } else {
    detail
  }
}

fn record_activity_line(
  activities: &mut [BuildLogActivityView],
  idx: usize,
  line_number: usize,
) {
  let activity = &mut activities[idx];
  activity.line_count += 1;
  if activity.first_line.is_none() {
    activity.first_line = Some(line_number);
  }
  activity.last_line = Some(line_number);
  activity.line_range = match (activity.first_line, activity.last_line) {
    (Some(first), Some(last)) if first == last => format!("line {first}"),
    (Some(first), Some(last)) => format!("lines {first}-{last}"),
    _ => String::new(),
  };
}

#[derive(Default)]
pub(super) struct BuildLogParser {
  activities:     Vec<BuildLogActivityView>,
  activity_index: HashMap<Id, usize>,
  active_stack:   Vec<Id>,
  lines:          Vec<BuildLogLineView>,
  error_count:    usize,
  warning_count:  usize,
}

impl BuildLogParser {
  pub(super) fn new() -> Self {
    Self::default()
  }

  pub(super) fn parse_finished(raw: &str) -> Self {
    let mut parser = Self::new();
    for line in raw.lines() {
      parser.push_line(line);
    }
    parser.finish();
    parser
  }

  pub(super) const fn summary(&self) -> BuildLogSummaryView {
    BuildLogSummaryView {
      visible_lines:  self.lines.len(),
      activity_count: self.activities.len(),
      error_count:    self.error_count,
      warning_count:  self.warning_count,
    }
  }

  pub(super) fn activities(&self) -> &[BuildLogActivityView] {
    &self.activities
  }

  pub(super) fn lines(&self) -> &[BuildLogLineView] {
    &self.lines
  }

  pub(super) fn finish(&mut self) {
    for activity in &mut self.activities {
      if activity.status == ActivityStatus::Running {
        activity.status = ActivityStatus::Open;
      }
    }
  }

  pub(super) fn push_line(&mut self, raw_line: &str) {
    match nix_json::parse_line(raw_line) {
      Some(Actions::Start {
        id,
        parent,
        text,
        activity,
        fields,
        ..
      }) => {
        let kind = ActivityKind::from(activity);
        let label = activity_label(&text, &fields);
        let detail = activity_detail(kind, &fields, &label);
        let depth =
          activity_depth(&self.activities, &self.activity_index, parent);
        self.activity_index.insert(id, self.activities.len());
        self.activities.push(BuildLogActivityView {
          depth,
          kind,
          label: if label.is_empty() {
            kind.label().to_string()
          } else {
            label
          },
          detail,
          status: ActivityStatus::Running,
          line_count: 0,
          line_range: String::new(),
          first_line: None,
          last_line: None,
        });
        self.active_stack.push(id);
      },
      Some(Actions::Stop { id }) => {
        if let Some(idx) = self.activity_index.get(&id).copied()
          && self.activities[idx].status == ActivityStatus::Running
        {
          self.activities[idx].status = ActivityStatus::Success;
        }
        while let Some(active_id) = self.active_stack.pop() {
          if active_id == id {
            break;
          }
        }
      },
      Some(Actions::Message {
        level,
        msg,
        raw_msg,
        ..
      }) => {
        let text = display_log_line(raw_msg.as_deref().unwrap_or(&msg));
        if text.is_empty() {
          return;
        }
        let level = Severity::from(classify_verbosity(level));
        if level == Severity::Error {
          self.error_count += 1;
          if let Some(idx) = self
            .active_stack
            .last()
            .and_then(|id| self.activity_index.get(id))
            .copied()
          {
            self.activities[idx].status = ActivityStatus::Failed;
          }
        } else if level == Severity::Warn {
          self.warning_count += 1;
        }
        if let Some(idx) = self
          .active_stack
          .last()
          .and_then(|id| self.activity_index.get(id))
          .copied()
        {
          record_activity_line(&mut self.activities, idx, self.lines.len() + 1);
        }
        self.lines.push(BuildLogLineView {
          number: self.lines.len() + 1,
          level,
          kind: BuildLogLineKind::Message,
          text,
        });
      },
      Some(Actions::Result {
        id,
        result_type: ResultType::BuildLogLine | ResultType::PostBuildLogLine,
        fields,
      }) => {
        let Some(text) = fields.first().and_then(serde_json::Value::as_str)
        else {
          return;
        };
        let text = display_log_line(text);
        if text.is_empty() {
          return;
        }
        let level = Severity::from(classify_plain_line(&text));
        if level == Severity::Error {
          self.error_count += 1;
        } else if level == Severity::Warn {
          self.warning_count += 1;
        }
        if let Some(idx) = self.activity_index.get(&id).copied() {
          record_activity_line(&mut self.activities, idx, self.lines.len() + 1);
          if level == Severity::Error {
            self.activities[idx].status = ActivityStatus::Failed;
          }
        }
        self.lines.push(BuildLogLineView {
          number: self.lines.len() + 1,
          level,
          kind: BuildLogLineKind::Message,
          text,
        });
      },
      Some(Actions::Result {
        result_type: ResultType::SetPhase,
        fields,
        ..
      }) => {
        let phase = first_field(&fields);
        if !phase.is_empty() {
          self.lines.push(BuildLogLineView {
            number: self.lines.len() + 1,
            level:  Severity::Phase,
            kind:   BuildLogLineKind::Phase,
            text:   phase,
          });
        }
      },
      None if !raw_line.starts_with("@nix ") => {
        let text = display_log_line(raw_line);
        if text.is_empty() {
          return;
        }
        let level = Severity::from(classify_plain_line(&text));
        if level == Severity::Error {
          self.error_count += 1;
        } else if level == Severity::Warn {
          self.warning_count += 1;
        }
        self.lines.push(BuildLogLineView {
          number: self.lines.len() + 1,
          level,
          kind: BuildLogLineKind::Message,
          text,
        });
      },
      Some(Actions::Result { .. }) | None => {},
    }
  }
}

/// Follows a running build's `.active.log` incrementally and loads finalized
/// logs once the build finishes.
pub(super) struct LogTail {
  config: LogConfig,
  active: Option<ActiveLogFile>,
  parser: BuildLogParser,
}

impl LogTail {
  pub(super) async fn open(config: &LogConfig, build: &Build) -> Option<Self> {
    let mut tail = Self {
      config: config.clone(),
      active: None,
      parser: BuildLogParser::new(),
    };

    if build.status.is_finished() && !tail.load_finished(build).await {
      tail.active = Some(ActiveLogFile::open(config, build.id).await?);
      tail.drain(true).await;
      tail.parser.finish();
    } else if !build.status.is_finished() {
      tail.active = ActiveLogFile::open(config, build.id).await;
      tail.drain(false).await;
    }

    Some(tail)
  }

  pub(super) const fn parser(&self) -> &BuildLogParser {
    &self.parser
  }

  /// Reads newly appended lines, reopens `.active.log` if requeuing replaced
  /// it, and finalizes the parser once `build` completes.
  pub(super) async fn sync(&mut self, build: &Build) -> bool {
    if build.status.is_finished() {
      if !self.load_finished(build).await {
        if self.active.is_none() {
          self.active = ActiveLogFile::open(&self.config, build.id).await;
        }
        self.drain(true).await;
        self.parser.finish();
      }

      return true;
    }

    if self.active.is_some() {
      let added = self.drain(false).await;

      if added == 0
        && let Some(active) = &self.active
        && active.was_replaced().await
      {
        self.active = ActiveLogFile::open(&self.config, build.id).await;
        self.parser = BuildLogParser::new();
        self.drain(false).await;
        return true;
      }

      return added > 0;
    }

    if let Some(active) = ActiveLogFile::open(&self.config, build.id).await {
      self.active = Some(active);
      self.drain(false).await;
      return true;
    }

    false
  }

  async fn drain(&mut self, flush_eof: bool) -> usize {
    let Some(active) = self.active.as_mut() else {
      return 0;
    };

    let mut added = 0;

    while let Some(line) = active.next_line(flush_eof).await {
      self.parser.push_line(&line);
      added += 1;
    }

    added
  }

  async fn load_finished(&mut self, build: &Build) -> bool {
    let Some(path) = resolve_log_path(&self.config, build).await.ok().flatten()
    else {
      return false;
    };

    let Ok(raw) = read_log_file(&path).await else {
      return false;
    };

    self.parser = BuildLogParser::parse_finished(&raw);
    true
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parse_build_log_decodes_internal_json() {
    let raw = [
      r#"@nix {"action":"start","id":1}"#,
      r#"@nix {"action":"result","id":1,"type":101,"fields":["cc -c main.c"]}"#,
      r#"@nix {"action":"result","id":1,"type":105,"fields":[0,1]}"#,
      r#"@nix {"action":"msg","level":0,"msg":"error: build failed"}"#,
      "plain stdout line",
      r#"@nix {"action":"stop","id":1}"#,
    ]
    .join("\n");

    let log = BuildLogParser::parse_finished(&raw);
    let summary = log.summary();
    assert_eq!(summary.visible_lines, 3);
    assert_eq!(summary.error_count, 1);
    assert_eq!(log.lines()[0].text, "cc -c main.c");
    assert_eq!(log.lines()[1].text, "error: build failed");
    assert_eq!(log.lines()[2].text, "plain stdout line");
  }
}
