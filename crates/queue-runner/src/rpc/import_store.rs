use std::{
  collections::{BTreeMap, BTreeSet},
  ffi::OsStr,
  io::ErrorKind,
  path::{Path, PathBuf},
  process::Stdio,
  sync::Arc,
  time::Duration,
};

use circus_nix::NixHash;
use misstep::{Report, ResultExt as _, ensure, report};
use nix::{
  dir::{Dir, Type},
  errno::Errno,
  fcntl::{OFlag, open, openat},
  sys::stat::{Mode, fchmod},
  unistd::dup,
};
use tokio::{fs, io::AsyncReadExt as _, process::Command, time::timeout};
use tokio_util::sync::CancellationToken;

use crate::{
  dispatch::invalid_store_paths,
  rpc::import_sandbox::{ImportSandbox, stderr_suffix},
};

const COMMAND_TIMEOUT: Duration = Duration::from_mins(10);
const MAX_METADATA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_STDERR_BYTES: u64 = 16 * 1024;
const ARGV_PATHS: usize = 256;
const STAGING_PREFIX: &str = "output-import-";

pub struct OutputGraph {
  pub outputs: Vec<String>,
  /// Outputs of every derivation in the build graph.
  pub allowed: BTreeSet<String>,
  /// Non-derivation inputs of the build graph, which outputs may reference.
  pub sources: BTreeSet<String>,
}

impl OutputGraph {
  pub(crate) async fn query(
    nix_store: impl AsRef<OsStr>,
    drv_path: &str,
    cancel: &CancellationToken,
  ) -> misstep::Result<Self> {
    let nix_store = nix_store.as_ref();
    let outputs = query_paths(
      Command::new(nix_store).args(["--query", "--outputs", drv_path]),
      cancel,
    )
    .await?;
    ensure!(
      !outputs.is_empty(),
      "derivation has no resolved output paths"
    );

    let (derivations, sources): (Vec<String>, Vec<String>) = query_paths(
      Command::new(nix_store).args(["--query", "--requisites", drv_path]),
      cancel,
    )
    .await?
    .into_iter()
    .filter(|path| path != drv_path)
    .partition(|path| is_derivation(path));
    let mut allowed: BTreeSet<String> = outputs.iter().cloned().collect();
    for paths in derivations.chunks(ARGV_PATHS) {
      allowed.extend(
        query_paths(
          Command::new(nix_store)
            .args(["--query", "--outputs"])
            .args(paths),
          cancel,
        )
        .await?,
      );
    }
    Ok(Self {
      outputs,
      allowed,
      sources: sources.into_iter().collect(),
    })
  }
}

pub struct ImportStore {
  directory: PathBuf,
  sandbox:   Arc<ImportSandbox>,
  drv_path:  String,
  graph:     OutputGraph,
  cancel:    CancellationToken,
}

impl ImportStore {
  pub(crate) async fn new(
    sandbox: Arc<ImportSandbox>,
    import_dir: &Path,
    drv_path: &str,
    cancel: CancellationToken,
  ) -> misstep::Result<Self> {
    let graph =
      OutputGraph::query(sandbox.nix_store(), drv_path, &cancel).await?;

    fs::create_dir_all(import_dir).await?;
    let absolute_dir = fs::canonicalize(import_dir).await?;
    let directory = tempfile::Builder::new()
      .prefix(STAGING_PREFIX)
      .tempdir_in(absolute_dir)?;
    for child in ["store/nix/store", "tmp", "etc"] {
      fs::create_dir_all(directory.path().join(child)).await?;
    }
    Ok(Self {
      directory: directory.keep(),
      sandbox,
      drv_path: drv_path.to_owned(),
      graph,
      cancel,
    })
  }

  pub(crate) fn archive_path(&self) -> PathBuf {
    self.directory.join("archive")
  }

  /// Imports the archive and returns the paths the agent shipped.
  pub(crate) async fn validate(&self) -> misstep::Result<Vec<String>> {
    let present = self.register_present().await?;

    let archive = std::fs::File::open(self.archive_path())?;
    let mut import = self.sandbox.command(&self.directory, "nix-store")?;
    import.arg("--import").stdin(archive);
    run_command(&mut import, &self.cancel)
      .await
      .context("import staged output closure")?;
    fs::remove_file(self.archive_path()).await?;

    let mut dump = self.sandbox.command(&self.directory, "nix-store")?;
    dump.arg("--dump-db");
    let registrations = run_command(&mut dump, &self.cancel).await?;
    let graph = reference_graph(&String::from_utf8(registrations)?)?;
    shipped_paths(&self.graph.outputs, &graph, &present, &self.graph.allowed)
  }

  /// Pre-registers paths the runner already has so references in a partial
  /// archive resolve. Non-`.drv` paths use empty placeholders; `.drv` files are
  /// copied because `--register-validity` parses them.
  async fn register_present(&self) -> misstep::Result<BTreeSet<String>> {
    let nix_store = self.sandbox.nix_store();
    let present = query_paths(
      Command::new(&nix_store).args([
        "--query",
        "--requisites",
        "--include-outputs",
        &self.drv_path,
      ]),
      &self.cancel,
    )
    .await?;

    let mut registration = Vec::new();
    for paths in present.chunks(ARGV_PATHS) {
      registration.extend(
        run_command(
          Command::new(&nix_store).arg("--dump-db").args(paths),
          &self.cancel,
        )
        .await?,
      );
    }
    let registration_path = self.directory.join("tmp/registration");
    fs::write(&registration_path, registration).await?;

    let store = self.directory.join("store");
    let placeholders = present.clone();
    tokio::task::spawn_blocking(move || {
      for path in &placeholders {
        let target = store.join(path.trim_start_matches('/'));
        if is_derivation(path) {
          std::fs::copy(path, target)?;
        } else {
          std::fs::File::create(target)?;
        }
      }
      Ok::<_, std::io::Error>(())
    })
    .await??;

    let mut register = self.sandbox.command(&self.directory, "nix-store")?;
    register
      .args(["--register-validity", "--hash-given"])
      .stdin(std::fs::File::open(registration_path)?);
    run_command(&mut register, &self.cancel)
      .await
      .context("register trusted closure paths")?;
    Ok(present.into_iter().collect())
  }

  /// Verifies the runner already has every output (valid when the agent
  /// streamed nothing).
  pub(crate) async fn ensure_outputs_present(&self) -> misstep::Result<()> {
    let missing = invalid_store_paths(&self.graph.outputs)
      .await
      .map_err(Report::msg)?;
    ensure!(
      missing.is_empty(),
      "agent reported success without returning {}",
      missing.join(", ")
    );
    Ok(())
  }

  pub(crate) async fn promote(&self, paths: &[String]) -> misstep::Result<()> {
    if paths.is_empty() {
      return self.ensure_outputs_present().await;
    }

    let manifest = self.directory.join("tmp/manifest");
    fs::write(&manifest, paths.join("\n")).await?;
    let mut copy = Command::new(self.sandbox.nix());
    copy
      .args([
        "--extra-experimental-features",
        "nix-command",
        "copy",
        "--no-check-sigs",
        "--no-recursive",
        "--stdin",
        "--from",
      ])
      .arg(self.directory.join("store"))
      .stdin(std::fs::File::open(manifest)?);
    run_command(&mut copy, &self.cancel)
      .await
      .context("promote validated output closure")?;
    Ok(())
  }
}

impl Drop for ImportStore {
  fn drop(&mut self) {
    let directory = std::mem::take(&mut self.directory);
    let cleanup = move || remove_logged(&directory);
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
      runtime.spawn_blocking(cleanup);
    } else {
      cleanup();
    }
  }
}

/// Removes staging stores a killed runner left behind.
pub fn sweep_stale(import_dir: &Path) {
  let Ok(entries) = std::fs::read_dir(import_dir) else {
    return;
  };
  for entry in entries.flatten() {
    if entry
      .file_name()
      .to_string_lossy()
      .starts_with(STAGING_PREFIX)
    {
      remove_logged(&entry.path());
    }
  }
}

fn remove_logged(directory: &Path) {
  match remove_staging_directory(directory) {
    Ok(()) => {},
    Err(error) if error.kind() == ErrorKind::NotFound => {},
    Err(error) => {
      tracing::warn!(path = %directory.display(), "failed to remove staged output store {error}");
    },
  }
}

/// Parses `nix-store --dump-db` into each path's references.
fn reference_graph(
  text: &str,
) -> misstep::Result<BTreeMap<String, BTreeSet<String>>> {
  let mut lines = text.lines();
  let mut graph = BTreeMap::new();
  while let Some(path) = lines.next() {
    let mut field = || {
      lines
        .next()
        .ok_or_else(|| report!("truncated Nix registration for {path}"))
    };
    // Hash, size and deriver.
    for _ in 0..3 {
      field()?;
    }
    let count: usize = field()?.parse()?;
    let references = std::iter::repeat_with(|| field().map(str::to_owned))
      .take(count)
      .collect::<misstep::Result<_>>()?;
    graph.insert(path.to_owned(), references);
  }
  Ok(graph)
}

/// Checks that the outputs' closure is complete and every shipped path is
/// authorized by the derivation graph and reachable from `outputs`.
fn shipped_paths(
  outputs: &[String],
  graph: &BTreeMap<String, BTreeSet<String>>,
  present: &BTreeSet<String>,
  allowed: &BTreeSet<String>,
) -> misstep::Result<Vec<String>> {
  let mut reachable = BTreeSet::new();
  let mut pending: Vec<&str> = outputs.iter().map(String::as_str).collect();
  while let Some(path) = pending.pop() {
    if !reachable.insert(path) {
      continue;
    }
    let references = graph
      .get(path)
      .ok_or_else(|| report!("output closure is missing {path}"))?;
    pending.extend(references.iter().map(String::as_str));
  }

  let shipped: Vec<String> = graph
    .keys()
    .filter(|path| !present.contains(*path))
    .cloned()
    .collect();
  for path in &shipped {
    ensure!(
      allowed.contains(path),
      "unauthorized output closure path {path}"
    );
    ensure!(
      reachable.contains(path.as_str()),
      "import contains {path} outside the assigned output closure"
    );
  }
  Ok(shipped)
}

fn is_derivation(path: &str) -> bool {
  Path::new(path).extension().is_some_and(|ext| ext == "drv")
}

fn remove_staging_directory(directory: &Path) -> std::io::Result<()> {
  let flags =
    OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
  let root = open(directory, flags, Mode::empty())?;
  fchmod(&root, Mode::S_IRWXU)?;
  let entries = Dir::from_fd(dup(&root)?)?.into_iter();
  let mut pending = vec![(root, entries)];
  while let Some((parent, entries)) = pending.last_mut() {
    let Some(entry) = entries.next() else {
      pending.pop();
      continue;
    };
    let entry = entry?;
    let name = entry.file_name();
    if name == c"."
      || name == c".."
      || entry
        .file_type()
        .is_some_and(|kind| kind != Type::Directory)
    {
      continue;
    }
    let child = match openat(parent, name, flags, Mode::empty()) {
      Ok(descriptor) => descriptor,
      Err(Errno::ENOTDIR | Errno::ELOOP) => continue,
      Err(error) => return Err(error.into()),
    };
    fchmod(&child, Mode::S_IRWXU)?;
    let children = Dir::from_fd(dup(&child)?)?.into_iter();
    pending.push((child, children));
  }
  std::fs::remove_dir_all(directory)
}

fn valid_store_path(path: &str) -> bool {
  let Some(name) = path.strip_prefix("/nix/store/") else {
    return false;
  };
  let Some((hash, suffix)) = name.split_once('-') else {
    return false;
  };
  NixHash::is_valid(hash)
    && !suffix.is_empty()
    && suffix
      .bytes()
      .all(|byte| byte.is_ascii_alphanumeric() || b"+-._?=".contains(&byte))
}

async fn query_paths(
  command: &mut Command,
  cancel: &CancellationToken,
) -> misstep::Result<Vec<String>> {
  let bytes = run_command(command, cancel).await?;
  String::from_utf8(bytes)?
    .lines()
    .map(|path| {
      ensure!(
        valid_store_path(path),
        "invalid or unresolved store path {path}"
      );
      Ok(path.to_owned())
    })
    .collect()
}

async fn run_command(
  command: &mut Command,
  cancel: &CancellationToken,
) -> misstep::Result<Vec<u8>> {
  let mut child = command
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true)
    .spawn()?;
  let stdout = child
    .stdout
    .take()
    .ok_or_else(|| report!("Nix command has no stdout"))?;
  let mut stderr = child
    .stderr
    .take()
    .ok_or_else(|| report!("Nix command has no stderr"))?;
  let operation = async {
    let read_stdout = async {
      let mut bytes = Vec::new();
      stdout
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .await?;
      ensure!(
        bytes.len() as u64 <= MAX_METADATA_BYTES,
        "Nix metadata exceeds the size limit"
      );
      Ok::<_, Report>(bytes)
    };
    let read_stderr = async {
      let mut text = Vec::new();
      (&mut stderr)
        .take(MAX_STDERR_BYTES)
        .read_to_end(&mut text)
        .await?;
      tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await?;
      Ok::<_, Report>(text)
    };
    let (bytes, text, status) =
      tokio::try_join!(read_stdout, read_stderr, async {
        Ok::<_, Report>(child.wait().await?)
      })?;
    ensure!(
      status.success(),
      "Nix command exited with {status}{}",
      stderr_suffix(&text)
    );
    Ok(bytes)
  };
  let result = tokio::select! {
    result = timeout(COMMAND_TIMEOUT, operation) => result
      .unwrap_or_else(|_| Err(report!("Nix import operation timed out"))),
    () = cancel.cancelled() => Err(report!("output import was cancelled")),
  };
  if result.is_err() {
    let _ = child.kill().await;
  }
  result
}
