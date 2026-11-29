//! Closure transfer between the runner and agents, shared by the `DrvSink`
//! and `OutputSink` directions.

use std::{collections::HashSet, process::Stdio};

use circus_proto::{drv_sink, limits, output_sink};
use misstep::{ResultExt as _, bail, report};
use tokio::{io::AsyncReadExt as _, process::Command};

/// Well under the `MAX_CLOSURE_PATHS` bound per `missing` call.
const MISSING_QUERY_PATHS: usize = 8192;

const MAX_ARGV_BYTES: usize = 512 * 1024;

/// Builds a `nix-store` command from flags and store paths.
pub trait NixStore:
  Fn(&[&str], &[String]) -> misstep::Result<Command> + Send + Sync
{
}

impl<F> NixStore for F where
  F: Fn(&[&str], &[String]) -> misstep::Result<Command> + Send + Sync
{
}

/// # Errors
///
/// Never fails.
pub fn nix_store(flags: &[&str], paths: &[String]) -> misstep::Result<Command> {
  let mut cmd = Command::new("nix-store");
  cmd.args(flags).args(paths);
  Ok(cmd)
}

#[expect(
  async_fn_in_trait,
  reason = "capnp futures are not Send; callers run on a local task"
)]
pub trait ClosureSink {
  async fn write(&self, chunk: &[u8]) -> Result<(), capnp::Error>;

  async fn missing(
    &self,
    paths: &[String],
  ) -> Result<Vec<String>, capnp::Error>;
}

macro_rules! closure_sink {
  ($client:ty) => {
    #[expect(
      clippy::future_not_send,
      reason = "capnp futures are not Send; callers run on a local task"
    )]
    impl ClosureSink for $client {
      async fn write(&self, chunk: &[u8]) -> Result<(), capnp::Error> {
        let mut req = self.write_request();
        req.get().set_chunk(chunk);
        req.send().promise.await.map(drop)
      }

      async fn missing(
        &self,
        paths: &[String],
      ) -> Result<Vec<String>, capnp::Error> {
        let mut req = self.missing_request();
        let mut list = req.get().init_paths(paths.len() as u32);
        for (idx, path) in paths.iter().enumerate() {
          list.set(idx as u32, path);
        }
        let resp = req.send().promise.await?;
        resp
          .get()?
          .get_missing()?
          .iter()
          .map(|path| Ok(path?.to_str()?.to_owned()))
          .collect()
      }
    }
  };
}

closure_sink!(output_sink::Client);
closure_sink!(drv_sink::Client);

/// # Errors
///
/// Returns an error if the list or any path exceeds the protocol limits.
pub fn read_store_paths(
  list: capnp::text_list::Reader<'_>,
) -> Result<Vec<String>, capnp::Error> {
  if list.len() > limits::MAX_CLOSURE_PATHS {
    return Err(capnp::Error::failed(format!(
      "paths has too many entries: {} > {}",
      list.len(),
      limits::MAX_CLOSURE_PATHS
    )));
  }
  list
    .iter()
    .enumerate()
    .map(|(idx, path)| {
      let path = path?.to_str()?;
      if !is_store_path(path) {
        return Err(capnp::Error::failed(format!(
          "paths[{idx}] is not a store path"
        )));
      }
      Ok(path.to_owned())
    })
    .collect()
}

/// Anything looser could reach `nix-store` as an option.
fn is_store_path(path: &str) -> bool {
  const HASH_LEN: usize = 32;
  const MAX_NAME_LEN: usize = 211;

  let Some(base) = path.strip_prefix("/nix/store/") else {
    return false;
  };
  let Some((hash, name)) = base.split_at_checked(HASH_LEN) else {
    return false;
  };
  let Some(name) = name.strip_prefix('-') else {
    return false;
  };
  hash.bytes().all(|b| {
    b.is_ascii_digit() || (b.is_ascii_lowercase() && !b"eotu".contains(&b))
  }) && !name.is_empty()
    && name.len() <= MAX_NAME_LEN
    && !name.starts_with('.')
    && name
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b"+-._?=".contains(&b))
}

/// Split `paths` into runs whose combined argv stays far below `ARG_MAX`,
/// keeping order so dependencies still come first.
#[must_use]
pub fn argv_chunks(paths: &[String]) -> Vec<&[String]> {
  let mut chunks = Vec::new();
  let (mut start, mut bytes) = (0, 0);
  for (pos, path) in paths.iter().enumerate() {
    if pos > start && bytes + path.len() + 1 > MAX_ARGV_BYTES {
      chunks.push(&paths[start..pos]);
      (start, bytes) = (pos, 0);
    }
    bytes += path.len() + 1;
  }
  if start < paths.len() {
    chunks.push(&paths[start..]);
  }
  chunks
}

async fn run_lines(
  flags: &[&str],
  paths: &[String],
  nix_store: &impl NixStore,
) -> misstep::Result<Vec<String>> {
  let mut cmd = nix_store(flags, paths)?;
  let out = cmd
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .output()
    .await
    .with_context(|| format!("nix-store {}", flags.join(" ")))?;
  if !out.status.success() {
    bail!(
      "nix-store {} exited with {}: {}",
      flags.join(" "),
      out.status,
      String::from_utf8_lossy(&out.stderr).trim()
    );
  }
  Ok(
    String::from_utf8_lossy(&out.stdout)
      .lines()
      .map(str::trim)
      .filter(|line| !line.is_empty())
      .map(str::to_owned)
      .collect(),
  )
}

async fn query_lines(
  flags: &[&str],
  paths: &[String],
  nix_store: impl NixStore,
) -> misstep::Result<Vec<String>> {
  let mut lines = Vec::new();
  for chunk in argv_chunks(paths) {
    lines.extend(run_lines(flags, chunk, &nix_store).await?);
  }
  Ok(lines)
}

/// # Errors
///
/// Returns an error if `nix-store --query --requisites` fails.
pub async fn requisites(
  paths: &[String],
  nix_store: impl NixStore,
) -> misstep::Result<Vec<String>> {
  run_lines(&["--query", "--requisites"], paths, &nix_store).await
}

/// # Errors
///
/// Returns an error if `nix-store --check-validity` fails.
pub async fn invalid_paths(
  paths: &[String],
  nix_store: impl NixStore,
) -> misstep::Result<Vec<String>> {
  query_lines(&["--check-validity", "--print-invalid"], paths, nix_store).await
}

/// # Errors
///
/// Returns an error if `nix-store --query --size` fails.
pub async fn nar_size(
  paths: &[String],
  nix_store: impl NixStore,
) -> misstep::Result<u64> {
  let mut total = 0;
  for line in query_lines(&["--query", "--size"], paths, nix_store).await? {
    total += line
      .parse::<u64>()
      .with_context(|| format!("bad nar size {line:?}"))?;
  }
  Ok(total)
}

/// # Errors
///
/// Returns the RPC error unless the peer answers `Unimplemented`.
pub async fn wanted_paths<S: ClosureSink>(
  sink: &S,
  closure: &[String],
) -> Result<Vec<String>, capnp::Error> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; callers run on a local task"
  )]
  let mut wanted = Vec::new();
  for chunk in closure.chunks(MISSING_QUERY_PATHS) {
    match sink.missing(chunk).await {
      // An untrusted peer must not widen or reorder what gets exported.
      Ok(missing) => {
        let missing: HashSet<String> = missing.into_iter().collect();
        wanted
          .extend(chunk.iter().filter(|path| missing.contains(*path)).cloned());
      },
      // Peers predating `missing` answer Unimplemented and get everything.
      // Drop this once PROTO_VERSION moves past circus-proto/2.
      Err(e) if e.kind == capnp::ErrorKind::Unimplemented => {
        return Ok(closure.to_vec());
      },
      Err(e) => return Err(e),
    }
  }
  Ok(wanted)
}

/// # Errors
///
/// Returns an error if exporting or writing to the sink fails.
pub async fn export<S: ClosureSink>(
  paths: &[String],
  sink: &S,
  nix_store: impl NixStore,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; callers run on a local task"
  )]
  let chunks = argv_chunks(paths);
  for (idx, chunk) in chunks.iter().enumerate() {
    export_chunk(chunk, idx + 1 < chunks.len(), sink, &nix_store).await?;
  }
  Ok(())
}

/// `strip_trailer` drops the export's end-of-stream marker so the next
/// export continues the same `nix-store --import` stream.
async fn export_chunk<S: ClosureSink>(
  paths: &[String],
  strip_trailer: bool,
  sink: &S,
  nix_store: &impl NixStore,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; callers run on a local task"
  )]
  const TRAILER: [u8; 8] = [0; 8];

  let mut cmd = nix_store(&["--export"], paths)?;
  let mut child = cmd
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .kill_on_drop(true)
    .spawn()
    .context("spawn nix-store --export")?;
  let mut stdout = child
    .stdout
    .take()
    .ok_or_else(|| report!("export stdout missing"))?;

  let mut buf = vec![0u8; 1024 * 1024];
  let mut held = 0;
  loop {
    let n = stdout
      .read(&mut buf[held..])
      .await
      .map_err(|e| report!("read nix-store --export: {e}"))?;
    if n == 0 {
      break;
    }
    let len = held + n;
    let send = if strip_trailer {
      len.saturating_sub(TRAILER.len())
    } else {
      len
    };
    if send > 0 {
      sink
        .write(&buf[..send])
        .await
        .map_err(|e| report!("stream closure: {e}"))?;
    }
    buf.copy_within(send..len, 0);
    held = len - send;
  }
  if strip_trailer && buf[..held] != TRAILER {
    bail!("nix-store --export stream lacks its end marker");
  }

  let status = child.wait().await?;
  if !status.success() {
    bail!("nix-store --export exited with {status}");
  }
  Ok(())
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  clippy::unused_async_trait_impl,
  clippy::future_not_send,
  reason = "Fine in tests"
)]
mod tests {
  use std::cell::RefCell;

  use super::*;

  struct FakeSink {
    replies: RefCell<Vec<Result<Vec<String>, capnp::Error>>>,
  }

  impl FakeSink {
    fn new(replies: Vec<Result<Vec<String>, capnp::Error>>) -> Self {
      Self {
        replies: RefCell::new(replies),
      }
    }
  }

  impl ClosureSink for FakeSink {
    async fn write(&self, _chunk: &[u8]) -> Result<(), capnp::Error> {
      Ok(())
    }

    async fn missing(
      &self,
      _paths: &[String],
    ) -> Result<Vec<String>, capnp::Error> {
      self.replies.borrow_mut().remove(0)
    }
  }

  fn paths(names: &[&str]) -> Vec<String> {
    names
      .iter()
      .map(|name| format!("/nix/store/{name}"))
      .collect()
  }

  #[test]
  fn is_store_path_accepts_only_canonical_paths() {
    let hash = "0c0b5wcc1mlhbzd4k5pwz0mwfnqklfyx";
    assert!(is_store_path(&format!("/nix/store/{hash}-hello-2.12.1")));
    assert!(is_store_path(&format!("/nix/store/{hash}-a+b_c.drv")));

    for bad in [
      String::new(),
      "--store".to_owned(),
      "/etc/passwd".to_owned(),
      "/nix/store/".to_owned(),
      format!("/nix/store/{hash}"),
      format!("/nix/store/{hash}-"),
      format!("/nix/store/{hash}-.hidden"),
      format!("/nix/store/{hash}-a/b"),
      format!("/nix/store/{hash}-a\nb"),
      format!("/nix/store/../store/{hash}-a"),
      format!("/nix/store/{}-a", hash.replace('0', "e")),
      format!("/nix/store/{hash}-{}", "a".repeat(212)),
    ] {
      assert!(!is_store_path(&bad), "{bad:?}");
    }
  }

  #[tokio::test]
  async fn wanted_paths_drops_paths_outside_the_closure() {
    let closure = paths(&["a", "b", "c"]);
    let mut reply = paths(&["b", "secret"]);
    reply.push("--option".to_owned());
    let sink = FakeSink::new(vec![Ok(reply)]);

    let wanted = wanted_paths(&sink, &closure).await.unwrap();
    assert_eq!(wanted, paths(&["b"]));
  }

  #[tokio::test]
  async fn wanted_paths_keeps_closure_order_and_drops_duplicates() {
    let closure = paths(&["a", "b", "c"]);
    let sink = FakeSink::new(vec![Ok(paths(&["c", "a", "c"]))]);

    let wanted = wanted_paths(&sink, &closure).await.unwrap();
    assert_eq!(wanted, paths(&["a", "c"]));
  }

  #[tokio::test]
  async fn wanted_paths_sends_everything_to_a_peer_without_missing() {
    let closure = paths(&["a", "b"]);
    let sink =
      FakeSink::new(vec![Err(capnp::Error::unimplemented("missing".into()))]);

    let wanted = wanted_paths(&sink, &closure).await.unwrap();
    assert_eq!(wanted, closure);
  }

  #[tokio::test]
  async fn wanted_paths_propagates_other_errors() {
    let closure = paths(&["a"]);
    let sink = FakeSink::new(vec![Err(capnp::Error::failed("boom".into()))]);

    let err = wanted_paths(&sink, &closure).await.unwrap_err();
    assert_eq!(err.kind, capnp::ErrorKind::Failed);
  }
}

#[cfg(test)]
mod argv_tests {
  use super::*;

  #[test]
  fn argv_chunks_partition_paths_within_budget() {
    let half = MAX_ARGV_BYTES / 2;
    // Path lengths, and how many chunks they split into.
    let cases: [(&[usize], usize); 6] = [
      (&[], 0),
      (&[1, 2, 3], 1),
      (&[half - 1, half - 1], 1),
      (&[half, half], 2),
      (&[MAX_ARGV_BYTES + 10], 1),
      (&[1, MAX_ARGV_BYTES + 10, 1, half, half], 4),
    ];
    for (lens, expected) in cases {
      let paths: Vec<String> =
        lens.iter().map(|&len| "x".repeat(len)).collect();
      let chunks = argv_chunks(&paths);

      assert_eq!(chunks.len(), expected, "{lens:?}");
      assert_eq!(chunks.concat(), paths, "{lens:?}");
      for chunk in chunks {
        let bytes: usize = chunk.iter().map(|path| path.len() + 1).sum();
        assert!(!chunk.is_empty(), "{lens:?}");
        assert!(chunk.len() == 1 || bytes <= MAX_ARGV_BYTES, "{lens:?}");
      }
    }
  }
}
