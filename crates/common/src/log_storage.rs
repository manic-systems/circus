//! Build log storage - captures and serves build logs

use std::{
  collections::VecDeque,
  fs::Permissions,
  io::{self, ErrorKind},
  os::unix::fs::PermissionsExt,
  path::{Path, PathBuf},
};

use async_compression::tokio::{bufread::ZstdDecoder, write::ZstdEncoder};
use cognos::internal::json::{self as nix_json, Actions, ResultType};
use tempfile::{Builder, TempPath};
use tokio::{
  fs::{self, File},
  io::{
    AsyncBufReadExt,
    AsyncRead,
    AsyncReadExt,
    AsyncWriteExt,
    BufReader,
    copy,
  },
};
use uuid::Uuid;

/// Prefix of logs still being written.
pub const PARTIAL_LOG_PREFIX: &str = ".partial-";

pub struct LogStorage {
  log_dir:  PathBuf,
  compress: bool,
}

impl LogStorage {
  /// Create a log storage instance. Creates the directory if needed.
  ///
  /// # Errors
  ///
  /// Returns error if directory creation fails.
  pub fn new(log_dir: PathBuf, compress: bool) -> io::Result<Self> {
    std::fs::create_dir_all(&log_dir)?;
    Ok(Self { log_dir, compress })
  }

  /// Returns the filesystem path where a completed build's log is stored.
  #[must_use]
  pub fn log_path(&self, build_id: &Uuid) -> PathBuf {
    let suffix = if self.compress { "log.zst" } else { "log" };
    self.log_dir.join(format!("{build_id}.{suffix}"))
  }

  /// Returns the filesystem path for an active (in-progress) build log.
  #[must_use]
  pub fn log_path_for_active(&self, build_id: &Uuid) -> PathBuf {
    self.log_dir.join(format!("{build_id}.active.log"))
  }

  /// Locate a completed log, including logs written before a config change.
  ///
  /// # Errors
  ///
  /// Returns errors checking file metadata other than a missing file.
  pub async fn find_log_path(
    &self,
    build_id: &Uuid,
  ) -> io::Result<Option<PathBuf>> {
    let preferred = self.log_path(build_id);
    let other = self.log_dir.join(format!(
      "{build_id}.{}",
      if self.compress { "log" } else { "log.zst" }
    ));
    for path in [preferred, other] {
      match fs::metadata(&path).await {
        Ok(_) => return Ok(Some(path)),
        Err(e) if e.kind() == ErrorKind::NotFound => {},
        Err(e) => return Err(e),
      }
    }
    Ok(None)
  }

  /// Write build output, publishing the completed log only after it is closed.
  ///
  /// # Errors
  ///
  /// Returns error if writing or publishing the log fails.
  pub async fn write_log(
    &self,
    build_id: &Uuid,
    stdout: &str,
    stderr: &str,
  ) -> io::Result<PathBuf> {
    let separator: &[u8] = if stdout.is_empty() || stderr.is_empty() {
      b""
    } else {
      b"\n"
    };
    let mut reader =
      stdout.as_bytes().chain(separator).chain(stderr.as_bytes());
    self.write_reader(build_id, &mut reader, None).await
  }

  /// Finalize an active log without buffering the entire log in memory.
  ///
  /// # Errors
  ///
  /// Returns error if reading or publishing the log fails.
  pub async fn finalize_log(&self, build_id: &Uuid) -> io::Result<PathBuf> {
    let active = self.log_path_for_active(build_id);
    if !self.compress {
      let path = self.log_path(build_id);
      fs::rename(active, &path).await?;
      self.remove_other_log(build_id).await;
      return Ok(path);
    }
    let mut reader = File::open(&active).await?;
    let permissions = reader.metadata().await?.permissions();
    let path = self
      .write_reader(build_id, &mut reader, Some(permissions))
      .await?;
    remove_published_log_source(&active).await;
    Ok(path)
  }

  async fn write_reader(
    &self,
    build_id: &Uuid,
    reader: &mut (impl AsyncRead + Unpin),
    permissions: Option<Permissions>,
  ) -> io::Result<PathBuf> {
    let path = self.log_path(build_id);
    // Existing logs stay private until their original permissions are restored.
    // New logs use ordinary creation permissions filtered by the service umask.
    let mode = if permissions.is_some() { 0o600 } else { 0o666 };
    let temporary = Builder::new()
      .prefix(PARTIAL_LOG_PREFIX)
      .permissions(Permissions::from_mode(mode))
      .tempfile_in(&self.log_dir)?;
    let (file, temporary) = temporary.into_parts();
    let file = File::from_std(file);
    if self.compress {
      let mut encoder = ZstdEncoder::new(file);
      copy(reader, &mut encoder).await?;
      encoder.shutdown().await?;
    } else {
      let mut file = file;
      copy(reader, &mut file).await?;
      file.shutdown().await?;
    }
    publish_log(temporary, &path, permissions).await?;
    self.remove_other_log(build_id).await;
    tracing::debug!(build_id = %build_id, path = %path.display(), "Wrote build log");
    Ok(path)
  }

  async fn remove_other_log(&self, build_id: &Uuid) {
    let suffix = if self.compress { "log" } else { "log.zst" };
    remove_published_log_source(
      &self.log_dir.join(format!("{build_id}.{suffix}")),
    )
    .await;
  }

  /// Read a build log from disk. Returns None if the file doesn't exist.
  ///
  /// # Errors
  ///
  /// Returns error if reading or decompressing the log fails.
  pub async fn read_log(&self, build_id: &Uuid) -> io::Result<Option<String>> {
    match self.find_log_path(build_id).await? {
      Some(path) => read_log_file(&path).await.map(Some),
      None => Ok(None),
    }
  }

  /// Delete both representations of a completed build log.
  ///
  /// # Errors
  ///
  /// Returns error if file deletion fails, other than a missing file.
  pub async fn delete_log(&self, build_id: &Uuid) -> io::Result<()> {
    for suffix in ["log", "log.zst"] {
      let path = self.log_dir.join(format!("{build_id}.{suffix}"));
      match fs::remove_file(path).await {
        Ok(()) => {},
        Err(e) if e.kind() == ErrorKind::NotFound => {},
        Err(e) => return Err(e),
      }
    }
    Ok(())
  }
}

async fn publish_log(
  temporary: TempPath,
  path: &Path,
  permissions: Option<Permissions>,
) -> io::Result<()> {
  if let Some(permissions) = permissions {
    fs::set_permissions(&temporary, permissions).await?;
  }
  temporary.persist(path).map_err(|e| e.error)?;
  Ok(())
}

// Publication has committed: cleanup errors must not hide the saved log.
async fn remove_published_log_source(path: &Path) {
  if let Err(error) = fs::remove_file(path).await
    && error.kind() != ErrorKind::NotFound
  {
    tracing::warn!(path = %path.display(), %error, "Failed to remove obsolete build log");
  }
}

/// Read a plain or zstd-compressed log at a caller-validated path.
///
/// # Errors
///
/// Returns error if reading or decompressing the log fails.
pub async fn read_log_file(path: &Path) -> io::Result<String> {
  let file = File::open(path).await?;
  let mut content = String::new();
  if path.extension().is_some_and(|extension| extension == "zst") {
    ZstdDecoder::new(BufReader::new(file))
      .read_to_string(&mut content)
      .await?;
  } else {
    BufReader::new(file).read_to_string(&mut content).await?;
  }
  Ok(content)
}

/// Tail of a build log, decoded from Nix internal-JSON lines and stripped of
/// ANSI escape sequences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
  pub text:      String,
  pub truncated: bool,
}

/// Strip ANSI escape sequences and non-whitespace control characters.
#[must_use]
pub fn strip_ansi(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  let mut chars = s.chars().peekable();

  while let Some(ch) = chars.next() {
    if ch != '\x1b' {
      if !ch.is_control() || ch == '\n' || ch == '\t' {
        out.push(ch);
      }
      continue;
    }

    match chars.next() {
      Some('[') => {
        for next in chars.by_ref() {
          if ('\x40'..='\x7e').contains(&next) {
            break;
          }
        }
      },
      Some(']' | 'P' | 'X' | '^' | '_') => {
        while let Some(next) = chars.next() {
          if next == '\x07' {
            break;
          }
          if next == '\x1b' && chars.peek() == Some(&'\\') {
            chars.next();
            break;
          }
        }
      },
      Some(next) if ('\x20'..='\x2f').contains(&next) => {
        while chars.next_if(|c| ('\x20'..='\x2f').contains(c)).is_some() {}
        chars.next();
      },
      Some(_) | None => {},
    }
  }

  out
}

fn decode_log_line(raw: &str) -> Option<String> {
  match nix_json::parse_line(raw) {
    Some(Actions::Message { msg, raw_msg, .. }) => {
      Some(
        strip_ansi(raw_msg.as_deref().unwrap_or(&msg))
          .trim_end()
          .to_owned(),
      )
    },
    Some(Actions::Result {
      result_type: ResultType::BuildLogLine | ResultType::PostBuildLogLine,
      fields,
      ..
    }) => {
      fields
        .first()
        .and_then(serde_json::Value::as_str)
        .map(|s| strip_ansi(s).trim_end().to_owned())
    },
    Some(Actions::Result {
      result_type: ResultType::SetPhase,
      fields,
      ..
    }) => {
      fields
        .first()
        .and_then(serde_json::Value::as_str)
        .map(|s| strip_ansi(s).trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|phase| format!("--- phase: {phase} ---"))
    },
    Some(_) => None,
    None => Some(strip_ansi(raw).trim_end().to_owned()),
  }
}

async fn collect_log_tail<R: tokio::io::AsyncBufRead + Unpin>(
  mut reader: R,
  max_lines: usize,
  max_bytes: usize,
) -> io::Result<LogTail> {
  let mut buf = Vec::new();
  let mut ring = VecDeque::with_capacity(max_lines);
  let mut truncated = false;

  loop {
    buf.clear();
    if reader.read_until(b'\n', &mut buf).await? == 0 {
      break;
    }
    if buf.ends_with(b"\n") {
      buf.pop();
    }
    if buf.ends_with(b"\r") {
      buf.pop();
    }
    let raw = String::from_utf8_lossy(&buf);
    let Some(decoded) = decode_log_line(&raw) else {
      continue;
    };
    if max_lines > 0 && ring.len() == max_lines {
      ring.pop_front();
      truncated = true;
    }
    if max_lines > 0 {
      ring.push_back(decoded);
    }
  }

  let joined = ring
    .into_iter()
    .collect::<Vec<_>>()
    .join("\n")
    .trim_matches('\n')
    .to_owned();
  if joined.len() <= max_bytes {
    return Ok(LogTail {
      text: joined,
      truncated,
    });
  }

  let mut start = joined.ceil_char_boundary(joined.len() - max_bytes);
  if let Some(nl) = joined[start..].find('\n') {
    start += nl + 1;
  }
  Ok(LogTail {
    text:      joined[start..].to_owned(),
    truncated: true,
  })
}

/// Stream the last `max_lines` decoded lines (at most `max_bytes`) from a
/// plain or zstd-compressed build log without buffering the full file.
///
/// # Errors
///
/// Returns error if reading or decompressing the log fails.
pub async fn read_log_tail(
  path: &Path,
  max_lines: usize,
  max_bytes: usize,
) -> io::Result<LogTail> {
  let file = File::open(path).await?;
  if path.extension().is_some_and(|extension| extension == "zst") {
    let decoder = BufReader::new(ZstdDecoder::new(BufReader::new(file)));
    collect_log_tail(decoder, max_lines, max_bytes).await
  } else {
    collect_log_tail(BufReader::new(file), max_lines, max_bytes).await
  }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "Fine in tests")]
mod tests {
  use super::*;

  #[tokio::test]
  async fn read_log_tail_decodes_nix_json_strips_ansi_and_truncates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("build.log");
    let mut bytes = [
      r#"@nix {"action":"start","id":1,"level":0,"text":"building","type":105}"#,
      r#"@nix {"action":"result","id":1,"type":101,"fields":["\u001b[31merror[E0308]\u001b[0m: mismatch"]}"#,
      r#"@nix {"action":"msg","level":0,"msg":"plain msg"}"#,
    ]
    .join("\n")
    .into_bytes();
    bytes.extend_from_slice(b"\nfinal \xff line\n");
    fs::write(&path, bytes).await.unwrap();

    let tail = read_log_tail(&path, 2, 1024).await.unwrap();
    assert!(tail.truncated);
    assert_eq!(tail.text, "plain msg\nfinal \u{fffd} line");

    let full = read_log_tail(&path, 10, 1024).await.unwrap();
    assert!(!full.truncated);
    assert_eq!(
      full.text,
      "error[E0308]: mismatch\nplain msg\nfinal \u{fffd} line"
    );
  }
}
