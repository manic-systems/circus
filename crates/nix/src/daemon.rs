//! Local and `ssh-ng` Nix daemon sessions backed by [`medium`].

use std::{
  env,
  ffi::OsString,
  io::{self, Write as _},
  path::PathBuf,
  pin::Pin,
  process::Stdio,
  str::FromStr,
  sync::{Arc, Mutex},
  task::{Context, Poll},
  time::Duration,
};

use data_encoding::BASE64;
use medium::{
  Client,
  GcAction,
  GcOptions,
  GcResult,
  Trust,
  stderr::{Field, Message},
};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use tokio::{
  io::{
    AsyncRead,
    AsyncReadExt as _,
    AsyncWrite,
    DuplexStream,
    Join,
    ReadBuf,
    duplex,
    join,
  },
  process::{Child, ChildStderr, ChildStdin, ChildStdout, Command},
  sync::oneshot,
  task::JoinHandle,
};

const NAR_BUFFER_BYTES: usize = 64 << 10;
const STDERR_TAIL_BYTES: usize = 4 << 10;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
/// A dead link or host ends the session within about 45 seconds.
const SSH_OPTIONS: [&str; 4] = [
  "BatchMode=yes",
  "ConnectTimeout=15",
  "ServerAliveInterval=15",
  "ServerAliveCountMax=3",
];

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
  #[error("nix-daemon connection failed")]
  Io(#[source] io::Error),
  #[error(transparent)]
  Medium(medium::Error),
  #[error("nix-daemon sent {0}")]
  Protocol(&'static str),
  #[error("invalid store URI {0}")]
  InvalidStoreUri(String),
  #[error("nix-daemon {0} timed out")]
  Timeout(&'static str),
  #[error("{source}, ssh said: {stderr}")]
  Session {
    stderr: String,
    #[source]
    source: Box<Self>,
  },
}

impl From<io::Error> for DaemonError {
  fn from(error: io::Error) -> Self {
    Self::Io(error)
  }
}

impl From<medium::Error> for DaemonError {
  fn from(error: medium::Error) -> Self {
    Self::Medium(error)
  }
}

/// Valid path metadata with `nar_hash` formatted as `sha256:<nix32>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathInfo {
  pub deriver:    Option<String>,
  pub nar_hash:   String,
  pub references: Vec<String>,
  pub nar_size:   u64,
  pub signatures: Vec<String>,
  pub ca:         Option<String>,
}

impl From<medium::PathInfo> for PathInfo {
  fn from(info: medium::PathInfo) -> Self {
    Self {
      deriver:    info.deriver,
      nar_hash:   format!(
        "sha256:{}",
        crate::base32::encode_sha256(&info.nar_hash)
      ),
      references: info.references,
      nar_size:   info.nar_size,
      signatures: info.sigs,
      ca:         info.ca,
    }
  }
}

/// Re-encode a daemon stderr frame as the `@nix {...}` lines
/// `--log-format internal-json` emits.
#[must_use]
pub fn format_log_message(message: Message) -> Vec<String> {
  let line = match message {
    Message::Next(text) => {
      return text
        .trim_end_matches('\n')
        .lines()
        .map(str::to_owned)
        .collect();
    },
    Message::StartActivity {
      id,
      level,
      kind,
      text,
      fields,
      parent,
    } => {
      let fields = encode_fields(fields);
      let mut entry = json!({
        "action": "start",
        "id": id,
        "level": level,
        "parent": parent,
        "text": text,
        "type": kind,
      });
      if !fields.is_empty() {
        entry["fields"] = Value::Array(fields);
      }
      entry
    },
    Message::StopActivity { id } => json!({ "action": "stop", "id": id }),
    Message::Result { id, kind, fields } => {
      json!({
        "action": "result",
        "fields": encode_fields(fields),
        "id": id,
        "type": kind,
      })
    },
    Message::Error(_) | Message::Last => return Vec::new(),
  };
  vec![format!("@nix {line}")]
}

fn encode_fields(fields: Vec<Field>) -> Vec<Value> {
  fields
    .into_iter()
    .map(|field| {
      match field {
        Field::Int(value) => Value::from(value),
        Field::String(text) => Value::from(text),
      }
    })
    .collect()
}

/// An `ssh-ng://[user@]host[:port]` store with Nix's `ssh-key`,
/// `base64-ssh-public-host-key`, and `remote-program` query settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshStore {
  user:           Option<String>,
  host:           String,
  port:           Option<u16>,
  ssh_key:        Option<PathBuf>,
  /// `<key type> <base64 key>`, as a `known_hosts` line carries it.
  host_key:       Option<String>,
  remote_program: String,
}

impl SshStore {
  #[must_use]
  pub fn host(&self) -> &str {
    &self.host
  }

  /// Whether both stores log in as the same user on the same host and port.
  #[must_use]
  pub fn same_login(&self, other: &Self) -> bool {
    self.user == other.user
      && self.host == other.host
      && self.port.unwrap_or(22) == other.port.unwrap_or(22)
  }

  fn destination(&self) -> String {
    self
      .user
      .as_ref()
      .map_or_else(|| self.host.clone(), |user| format!("{user}@{}", self.host))
  }

  /// The `known_hosts` line pinning this store's host key, if one is set.
  #[must_use]
  pub fn known_hosts_line(&self) -> Option<String> {
    let key = self.host_key.as_ref()?;
    Some(match self.port {
      None | Some(22) => format!("{} {key}", self.host),
      Some(port) => format!("[{}]:{port} {key}", self.host),
    })
  }
}

impl FromStr for SshStore {
  type Err = DaemonError;

  fn from_str(uri: &str) -> Result<Self, Self::Err> {
    let invalid =
      |reason: &str| DaemonError::InvalidStoreUri(format!("{uri}: {reason}"));
    let rest = uri
      .strip_prefix("ssh-ng://")
      .ok_or_else(|| invalid("not an ssh-ng:// URI"))?;
    let (authority, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (user, host_port) = match authority.rsplit_once('@') {
      Some((user, host_port)) => (Some(user), host_port),
      None => (None, authority),
    };
    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
      let (host, after) = bracketed
        .split_once(']')
        .ok_or_else(|| invalid("unterminated [host]"))?;
      let port = match after.strip_prefix(':') {
        Some(port) => Some(port),
        None if after.is_empty() => None,
        None => return Err(invalid("junk after [host]")),
      };
      (host, port)
    } else {
      match host_port.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_port, None),
      }
    };
    let port = port
      .map(|port| port.parse::<u16>().map_err(|_| invalid("bad port")))
      .transpose()?;
    if !is_ssh_word(host) || user.is_some_and(|user| !is_ssh_word(user)) {
      return Err(invalid("bad user or host"));
    }

    let mut store = Self {
      user: user.map(ToOwned::to_owned),
      host: host.to_owned(),
      port,
      ssh_key: None,
      host_key: None,
      remote_program: "nix-daemon".to_owned(),
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
      let (key, value) = pair
        .split_once('=')
        .ok_or_else(|| invalid("query setting without a value"))?;
      let value = percent_decode_str(value)
        .decode_utf8()
        .map_err(|_| invalid("query value is not UTF-8"))?;
      match key {
        "ssh-key" => store.ssh_key = Some(PathBuf::from(value.as_ref())),
        "base64-ssh-public-host-key" => {
          store.host_key = Some(
            parse_host_key(&value).ok_or_else(|| invalid("bad host key"))?,
          );
        },
        "remote-program" if is_ssh_word(&value) => {
          store.remote_program = value.into_owned();
        },
        "remote-program" => return Err(invalid("bad remote-program")),
        _ => {},
      }
    }
    Ok(store)
  }
}

/// Non-empty, printable, no whitespace, and not an `ssh` option.
fn is_ssh_word(text: &str) -> bool {
  !text.is_empty()
    && !text.starts_with('-')
    && text
      .bytes()
      .all(|byte| byte.is_ascii_graphic() || byte >= 0x80)
}

/// Nix encodes the host key as base64 of a `<type> <base64 key>` line. The
/// raw SSH wire blob is accepted too, with its type read from its header.
fn parse_host_key(encoded: &str) -> Option<String> {
  let decoded = BASE64.decode(encoded.trim().as_bytes()).ok()?;
  if let Ok(line) = str::from_utf8(&decoded) {
    let mut words = line.split_ascii_whitespace();
    let kind = words.next()?;
    let key = words.next()?;
    let blob = BASE64.decode(key.as_bytes()).ok()?;
    return (key_type(&blob)? == kind).then(|| format!("{kind} {key}"));
  }
  Some(format!(
    "{} {}",
    key_type(&decoded)?,
    BASE64.encode(&decoded)
  ))
}

/// The key type an SSH public key blob names in its first string field.
fn key_type(blob: &[u8]) -> Option<&str> {
  let (len, rest) = blob.split_first_chunk::<4>()?;
  let kind =
    str::from_utf8(rest.get(..u32::from_be_bytes(*len) as usize)?).ok()?;
  (kind.starts_with("ssh-")
    || kind.starts_with("ecdsa-")
    || kind.starts_with("sk-"))
  .then_some(kind)
}

/// A daemon connection over a child process, `nix-daemon --stdio` locally or
/// over `ssh`.
pub struct DaemonProcess {
  child:        Child,
  _known_hosts: Option<NamedTempFile>,
  stderr:       Option<StderrTail>,
  client:       Client<Join<ChildStdout, ChildStdin>>,
}

impl DaemonProcess {
  /// # Errors
  ///
  /// Returns an error if `nix-daemon` cannot be started or the handshake fails.
  pub async fn local() -> Result<Self, DaemonError> {
    let mut command = Command::new("nix-daemon");
    command.arg("--stdio");
    Self::spawn(command).await
  }

  /// # Errors
  ///
  /// Returns an error if `command` cannot be started or the handshake fails.
  pub async fn spawn(command: Command) -> Result<Self, DaemonError> {
    Self::start(command, None, false).await
  }

  /// # Errors
  ///
  /// Returns an error if `ssh` cannot be started or the handshake fails. The
  /// error carries the end of `ssh`'s stderr.
  pub async fn ssh(store: &SshStore) -> Result<Self, DaemonError> {
    let mut command = Command::new("ssh");
    command.args(["-x", "-a", "-T"]);
    if let Some(options) = env::var_os("NIX_SSHOPTS") {
      command.args(options.to_string_lossy().split_whitespace());
    }
    for option in SSH_OPTIONS {
      command.arg("-o").arg(option);
    }
    if let Some(port) = store.port {
      command.arg("-p").arg(port.to_string());
    }
    if let Some(key) = &store.ssh_key {
      command.arg("-i").arg(key);
    }
    let known_hosts = match store.known_hosts_line() {
      Some(line) => {
        let mut file = NamedTempFile::new()?;
        writeln!(file, "{line}")?;
        Some(file)
      },
      None => None,
    };
    if let Some(file) = &known_hosts {
      let mut option = OsString::from("UserKnownHostsFile=");
      option.push(file.path());
      command.arg("-o").arg(option);
      command.args([
        "-o",
        "GlobalKnownHostsFile=/dev/null",
        "-o",
        "StrictHostKeyChecking=yes",
      ]);
    }
    command
      .arg("--")
      .arg(store.destination())
      .arg(&store.remote_program)
      .arg("--stdio");
    Self::start(command, known_hosts, true).await
  }

  async fn start(
    mut command: Command,
    known_hosts: Option<NamedTempFile>,
    capture_stderr: bool,
  ) -> Result<Self, DaemonError> {
    let mut child = command
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(if capture_stderr {
        Stdio::piped()
      } else {
        Stdio::inherit()
      })
      .kill_on_drop(true)
      .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take())
    else {
      return Err(DaemonError::Protocol("no stdio pipes"));
    };
    let stderr = child.stderr.take().map(StderrTail::spawn);
    let connected = tokio::time::timeout(
      HANDSHAKE_TIMEOUT,
      Client::connect(join(stdout, stdin)),
    )
    .await;
    let client = match connected {
      Ok(Ok(client)) => client,
      Ok(Err(error)) => {
        return Err(Self::session_error(stderr, error.into()).await);
      },
      Err(_) => {
        return Err(
          Self::session_error(stderr, DaemonError::Timeout("handshake")).await,
        );
      },
    };
    Ok(Self {
      child,
      _known_hosts: known_hosts,
      stderr,
      client,
    })
  }

  async fn session_error(
    stderr: Option<StderrTail>,
    error: DaemonError,
  ) -> DaemonError {
    let Some(stderr) = stderr else {
      return error;
    };
    let stderr = stderr.finish().await;
    if stderr.is_empty() {
      return error;
    }
    DaemonError::Session {
      stderr,
      source: Box::new(error),
    }
  }

  /// Whether the transport process is still running.
  pub fn is_open(&mut self) -> bool {
    matches!(self.child.try_wait(), Ok(None))
  }

  /// Close the connection and wait for the store's end of it to exit.
  ///
  /// # Errors
  ///
  /// Returns an error if the transport process cannot be waited on.
  pub async fn close(mut self) -> Result<(), DaemonError> {
    drop(self.client);
    self.child.wait().await?;
    Ok(())
  }

  /// Attach what `ssh` printed to an error this session raised.
  pub async fn explain(self, error: DaemonError) -> DaemonError {
    drop(self.client);
    Self::session_error(self.stderr, error).await
  }

  #[must_use]
  pub fn trust(&self) -> Option<Trust> {
    self.client.trust()
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects the query.
  pub async fn query_path_info(
    &mut self,
    path: &str,
  ) -> Result<Option<PathInfo>, DaemonError> {
    Ok(self.client.query_path_info(path).await?.map(PathInfo::from))
  }

  /// Path metadata as the daemon sends it, for passing on to another store.
  ///
  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects the query.
  pub async fn query_raw_path_info(
    &mut self,
    path: &str,
  ) -> Result<Option<medium::PathInfo>, DaemonError> {
    Ok(self.client.query_path_info(path).await?)
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects the query.
  pub async fn query_valid_paths(
    &mut self,
    paths: &[String],
  ) -> Result<Vec<String>, DaemonError> {
    Ok(self.client.query_valid_paths(paths, false).await?)
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects the query.
  pub async fn find_roots(
    &mut self,
  ) -> Result<Vec<(String, String)>, DaemonError> {
    Ok(
      self
        .client
        .find_roots()
        .await?
        .into_iter()
        .map(|root| (root.link, root.target))
        .collect(),
    )
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon refuses to collect.
  pub async fn collect_garbage(&mut self) -> Result<GcResult, DaemonError> {
    let options = GcOptions {
      action:    GcAction::DeleteDead,
      max_freed: None,
    };
    Ok(self.client.collect_garbage(&options, async |_| {}).await?)
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects the root.
  pub async fn add_perm_root(
    &mut self,
    path: &str,
    root: &str,
  ) -> Result<String, DaemonError> {
    Ok(self.client.add_perm_root(path, root).await?)
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the daemon rejects a
  /// signature.
  pub async fn add_signatures(
    &mut self,
    path: &str,
    signatures: &[String],
  ) -> Result<(), DaemonError> {
    Ok(self.client.add_signatures(path, signatures).await?)
  }

  /// Keep `path` alive until this session ends. A path made valid after
  /// this call survives a concurrent garbage collection.
  ///
  /// # Errors
  ///
  /// Returns an error if the connection fails.
  pub async fn add_temp_root(&mut self, path: &str) -> Result<(), DaemonError> {
    Ok(self.client.add_temp_root(path).await?)
  }

  /// # Errors
  ///
  /// Returns an error if the connection fails or the path is not valid.
  pub async fn nar_from_path<W>(
    &mut self,
    path: &str,
    out: &mut W,
  ) -> Result<(), DaemonError>
  where
    W: AsyncWrite + Unpin + ?Sized,
  {
    Ok(self.client.nar_from_path(path, out).await?)
  }

  /// Add `path` from `nar`. The store checks `info`'s signatures unless the
  /// session is trusted.
  ///
  /// # Errors
  ///
  /// Returns an error if the connection fails or the store rejects the path.
  pub async fn add_to_store_nar<R>(
    &mut self,
    path: &str,
    info: &medium::PathInfo,
    nar: &mut R,
  ) -> Result<(), DaemonError>
  where
    R: AsyncRead + Unpin + ?Sized,
  {
    Ok(self.client.add_to_store_nar(path, info, nar, true).await?)
  }

  /// Consume this session to stream `path`'s NAR.
  #[must_use]
  pub fn into_nar(mut self, path: &str) -> NarStream {
    let (mut writer, reader) = duplex(NAR_BUFFER_BYTES);
    let (err_tx, error) = oneshot::channel();
    let path = path.to_owned();
    let task = tokio::spawn(async move {
      if let Err(err) = self.client.nar_from_path(&path, &mut writer).await {
        let _ = err_tx.send(DaemonError::from(err));
      }
      drop(self);
    });
    NarStream {
      reader,
      error,
      task,
    }
  }
}

/// A NAR streamed by [`DaemonProcess::into_nar`].
pub struct NarStream {
  reader: DuplexStream,
  error:  oneshot::Receiver<DaemonError>,
  task:   JoinHandle<()>,
}

impl Drop for NarStream {
  fn drop(&mut self) {
    self.task.abort();
  }
}

impl AsyncRead for NarStream {
  fn poll_read(
    self: Pin<&mut Self>,
    cx: &mut Context<'_>,
    buf: &mut ReadBuf<'_>,
  ) -> Poll<io::Result<()>> {
    let this = self.get_mut();
    let before = buf.filled().len();
    match Pin::new(&mut this.reader).poll_read(cx, buf) {
      Poll::Ready(Ok(())) if buf.filled().len() == before => {
        Poll::Ready(
          this
            .error
            .try_recv()
            .map_or(Ok(()), |err| Err(io::Error::other(err))),
        )
      },
      other => other,
    }
  }
}

/// The last few KiB `ssh` printed, kept to explain a broken session.
struct StderrTail {
  tail: Arc<Mutex<Vec<u8>>>,
  task: JoinHandle<()>,
}

impl StderrTail {
  fn spawn(mut stderr: ChildStderr) -> Self {
    let tail = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&tail);
    let task = tokio::spawn(async move {
      let mut chunk = [0; 1024];
      while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
        let mut tail = sink
          .lock()
          .unwrap_or_else(std::sync::PoisonError::into_inner);
        tail.extend_from_slice(&chunk[..read]);
        let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
        tail.drain(..excess);
      }
    });
    Self { tail, task }
  }

  /// Wait briefly for `ssh` to exit, then return what it printed.
  async fn finish(mut self) -> String {
    let _ = tokio::time::timeout(Duration::from_secs(2), &mut self.task).await;
    self.task.abort();
    let tail = self
      .tail
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    String::from_utf8_lossy(&tail).trim().replace('\n', "; ")
  }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "fine in tests")]
mod tests {
  use super::SshStore;

  const KEY: &str =
    "AAAAC3NzaC1lZDI1NTE5AAAAIFQI9ZqE8WNgbC1p2QSFlxtVURdVAvoquxKZMDAlY0Ao";

  fn known_hosts(uri: &str) -> Option<String> {
    uri.parse::<SshStore>().unwrap().known_hosts_line()
  }

  #[test]
  fn host_key_from_nix_line_or_raw_blob() {
    // base64 of "ssh-ed25519 <KEY> root@rauk", as `nix store ping` takes it.
    let line = "c3NoLWVkMjU1MTkgQUFBQUMzTnphQzFsWkRJMU5URTVBQUFBSUZRSTlacUU4V05nYkMxcDJRU0ZseHRWVVJkVkF2b3F1eEtaTURBbFkwQW8gcm9vdEByYXVr";
    let expected = format!("[rauk]:2001 ssh-ed25519 {KEY}");
    assert_eq!(
      known_hosts(&format!(
        "ssh-ng://admin@rauk:2001?base64-ssh-public-host-key={line}"
      )),
      Some(expected.clone()),
    );
    let raw = KEY.replace('+', "%2B").replace('/', "%2F");
    assert_eq!(
      known_hosts(&format!(
        "ssh-ng://admin@rauk:2001?base64-ssh-public-host-key={raw}"
      )),
      Some(expected),
    );
    assert_eq!(
      known_hosts(&format!(
        "ssh-ng://rauk:22?base64-ssh-public-host-key={line}"
      )),
      Some(format!("rauk ssh-ed25519 {KEY}")),
    );
  }

  #[test]
  fn rejects_uris_that_inject_into_ssh() {
    for uri in [
      "ssh-ng://rauk\n",
      "ssh-ng://-oProxyCommand=x",
      "ssh-ng://admin@rauk?remote-program=-x",
      "ssh-ng://admin@rauk?remote-program=nix-daemon%20--x",
      "ssh-ng://rauk?base64-ssh-public-host-key=bm90IGEga2V5",
      "ssh-ng://rauk:99999",
    ] {
      assert!(uri.parse::<SshStore>().is_err(), "{uri}");
    }
  }

  #[test]
  fn same_login_ignores_default_port_and_settings() {
    let parse = |uri: &str| uri.parse::<SshStore>().unwrap();
    assert!(
      parse("ssh-ng://admin@rauk")
        .same_login(&parse("ssh-ng://admin@rauk:22?ssh-key=/k"))
    );
    assert!(
      !parse("ssh-ng://admin@rauk").same_login(&parse("ssh-ng://ingest@rauk"))
    );
  }
}
