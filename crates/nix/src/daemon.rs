//! Local and `ssh-ng` Nix daemon sessions backed by [`medium`].

use std::{
  ffi::OsString,
  io::{self, Write as _},
  path::PathBuf,
  pin::Pin,
  process::Stdio,
  str::FromStr,
  task::{Context, Poll},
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
use serde_json::{Value, json};
use tempfile::NamedTempFile;
use tokio::{
  io::{AsyncRead, DuplexStream, Join, ReadBuf, duplex, join},
  process::{Child, ChildStdin, ChildStdout, Command},
  sync::oneshot,
  task::JoinHandle,
};

const NAR_BUFFER_BYTES: usize = 64 << 10;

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
  destination:    String,
  host:           String,
  port:           Option<u16>,
  ssh_key:        Option<PathBuf>,
  host_key:       Option<String>,
  remote_program: String,
}

impl SshStore {
  #[must_use]
  pub fn host(&self) -> &str {
    &self.host
  }
}

impl FromStr for SshStore {
  type Err = DaemonError;

  fn from_str(uri: &str) -> Result<Self, Self::Err> {
    let invalid = || DaemonError::InvalidStoreUri(uri.to_owned());
    let rest = uri.strip_prefix("ssh-ng://").ok_or_else(invalid)?;
    let (authority, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (user, host_port) = match authority.rsplit_once('@') {
      Some((user, host_port)) if !user.is_empty() => (Some(user), host_port),
      Some(_) => return Err(invalid()),
      None => (None, authority),
    };
    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
      let (host, after) = bracketed.split_once(']').ok_or_else(invalid)?;
      let port = match after.strip_prefix(':') {
        Some(port) => Some(port.parse::<u16>().map_err(|_| invalid())?),
        None if after.is_empty() => None,
        None => return Err(invalid()),
      };
      (host, port)
    } else {
      match host_port.split_once(':') {
        Some((host, port)) => {
          (host, Some(port.parse::<u16>().map_err(|_| invalid())?))
        },
        None => (host_port, None),
      }
    };
    if host.is_empty()
      || host.starts_with('-')
      || user.is_some_and(|user| user.starts_with('-'))
    {
      return Err(invalid());
    }

    let mut store = Self {
      destination: user
        .map_or_else(|| host.to_owned(), |user| format!("{user}@{host}")),
      host: host.to_owned(),
      port,
      ssh_key: None,
      host_key: None,
      remote_program: "nix-daemon".to_owned(),
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
      let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
      match key {
        "ssh-key" => store.ssh_key = Some(PathBuf::from(value)),
        "base64-ssh-public-host-key" => store.host_key = Some(value.to_owned()),
        "remote-program" => value.clone_into(&mut store.remote_program),
        _ => {},
      }
    }
    Ok(store)
  }
}

/// A daemon connection over a child process, `nix-daemon --stdio` locally or
/// over `ssh`.
pub struct DaemonProcess {
  _child:       Child,
  _known_hosts: Option<NamedTempFile>,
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
    Self::start(command, None).await
  }

  /// # Errors
  ///
  /// Returns an error if `ssh` cannot be started, the host key is malformed,
  /// or the handshake fails.
  pub async fn ssh(store: &SshStore) -> Result<Self, DaemonError> {
    let mut command = Command::new("ssh");
    command.args(["-x", "-a", "-T", "-o", "BatchMode=yes"]);
    if let Some(port) = store.port {
      command.arg("-p").arg(port.to_string());
    }
    if let Some(key) = &store.ssh_key {
      command.arg("-i").arg(key);
    }
    let known_hosts = match &store.host_key {
      Some(host_key) => Some(known_hosts_file(store, host_key)?),
      None => None,
    };
    if let Some(file) = &known_hosts {
      let mut option = OsString::from("UserKnownHostsFile=");
      option.push(file.path());
      command.arg("-o").arg(option);
      command.args(["-o", "StrictHostKeyChecking=yes"]);
    }
    command
      .arg("--")
      .arg(&store.destination)
      .arg(&store.remote_program)
      .arg("--stdio");
    Self::start(command, known_hosts).await
  }

  async fn start(
    mut command: Command,
    known_hosts: Option<NamedTempFile>,
  ) -> Result<Self, DaemonError> {
    let mut child = command
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::inherit())
      .kill_on_drop(true)
      .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take())
    else {
      return Err(DaemonError::Protocol("no stdio pipes"));
    };
    let client = Client::connect(join(stdout, stdin)).await?;
    Ok(Self {
      _child: child,
      _known_hosts: known_hosts,
      client,
    })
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

fn known_hosts_file(
  store: &SshStore,
  host_key: &str,
) -> Result<NamedTempFile, DaemonError> {
  let invalid = || DaemonError::InvalidStoreUri(store.destination.clone());
  let decoded = BASE64.decode(host_key.as_bytes()).map_err(|_| invalid())?;
  let key = String::from_utf8(decoded).map_err(|_| invalid())?;
  let pattern = store.port.map_or_else(
    || store.host.clone(),
    |port| format!("[{}]:{port}", store.host),
  );
  let mut file = NamedTempFile::new()?;
  writeln!(file, "{pattern} {}", key.trim())?;
  Ok(file)
}
