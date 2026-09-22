use std::{
  env,
  os::unix::fs::PermissionsExt as _,
  path::{Path, PathBuf},
};

use misstep::{ResultExt as _, bail, ensure, report};
use tokio::process::Command;

#[cfg(target_os = "macos")] use crate::rpc::seatbelt;

const NIX_CONFIG: [&str; 3] = [
  "experimental-features = nix-command",
  "build-users-group =",
  "substituters =",
];

/// `--unshare-all` only tries a user namespace, so `--unshare-user` makes it
/// mandatory.
#[cfg(target_os = "linux")]
const BWRAP_ISOLATION: [&str; 8] = [
  "--unshare-all",
  "--unshare-user",
  "--die-with-parent",
  "--new-session",
  "--cap-drop",
  "ALL",
  "--dev",
  "/dev",
];

/// Runs Nix against a staging store with no access to the runner's store,
/// network, or signing key. Resolved once at startup.
pub struct ImportSandbox {
  nix:     PathBuf,
  #[cfg(target_os = "linux")]
  bwrap:   PathBuf,
  runtime: Vec<String>,
}

impl ImportSandbox {
  pub(crate) fn detect() -> misstep::Result<Self> {
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    bail!("isolated output imports require Linux or macOS");
    let nix = find_executable("nix")?;
    let package = nix
      .parent()
      .and_then(Path::parent)
      .ok_or_else(|| report!("Nix executable has no package directory"))?;
    ensure!(
      package.starts_with("/nix/store"),
      "Nix must be installed in /nix/store for isolated imports"
    );
    let output = std::process::Command::new(nix.with_file_name("nix-store"))
      .args(["--query", "--requisites"])
      .arg(package)
      .output()
      .context("query the Nix runtime closure")?;
    ensure!(
      output.status.success(),
      "nix-store --query --requisites exited with {}{}",
      output.status,
      stderr_suffix(&output.stderr)
    );
    let runtime = String::from_utf8(output.stdout)?
      .lines()
      .map(str::to_owned)
      .collect();
    #[cfg(target_os = "macos")]
    ensure!(
      Path::new("/usr/bin/sandbox-exec").is_file(),
      "isolated output imports need /usr/bin/sandbox-exec"
    );
    Ok(Self {
      #[cfg(target_os = "linux")]
      bwrap: find_executable("bwrap")?,
      nix,
      runtime,
    })
  }

  pub(crate) fn nix(&self) -> &Path {
    &self.nix
  }

  pub(crate) fn nix_store(&self) -> PathBuf {
    self.nix.with_file_name("nix-store")
  }

  pub(crate) fn command(
    &self,
    directory: &Path,
    tool: &str,
  ) -> misstep::Result<Command> {
    let program = self.nix.with_file_name(tool);
    let mut command = self.isolate(directory, &program)?;
    command
      .env_clear()
      .env("HOME", directory.join("tmp"))
      .env("TMPDIR", directory.join("tmp"))
      .env("USER", "circus-import")
      .env("NIX_CONF_DIR", directory.join("etc"))
      .env("NIX_CONFIG", NIX_CONFIG.join("\n"))
      .arg("--store")
      .arg(directory.join("store"))
      .current_dir(directory);
    Ok(command)
  }

  #[cfg(target_os = "linux")]
  #[allow(
    clippy::unnecessary_wraps,
    reason = "the other platforms' variants can fail"
  )]
  fn isolate(
    &self,
    directory: &Path,
    program: &Path,
  ) -> misstep::Result<Command> {
    let mut command = Command::new(&self.bwrap);
    command.args(BWRAP_ISOLATION);
    // Nix resolves its own binary via /proc/self/exe; fake the link instead of
    // mounting /proc.
    command.args(["--dir", "/proc/self", "--symlink"]);
    command.arg(program).arg("/proc/self/exe");
    for path in &self.runtime {
      command.args(["--ro-bind", path, path]);
    }
    command.arg("--bind").arg(directory).arg(directory);
    command.arg("--chdir").arg(directory).arg("--").arg(program);
    Ok(command)
  }

  #[cfg(target_os = "macos")]
  fn isolate(
    &self,
    directory: &Path,
    program: &Path,
  ) -> misstep::Result<Command> {
    let profile = seatbelt::import_profile(directory, &self.runtime)?;
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.arg("-p").arg(profile.to_string()).arg(program);
    Ok(command)
  }

  #[cfg(not(any(target_os = "linux", target_os = "macos")))]
  fn isolate(
    &self,
    _directory: &Path,
    _program: &Path,
  ) -> misstep::Result<Command> {
    bail!("isolated output imports require Linux or macOS")
  }
}

/// Formats captured stderr to append to an exit status.
pub fn stderr_suffix(stderr: &[u8]) -> String {
  let text = String::from_utf8_lossy(stderr);
  let trimmed = text.trim();
  if trimmed.is_empty() {
    String::new()
  } else {
    format!(": {trimmed}")
  }
}

fn find_executable(name: &str) -> misstep::Result<PathBuf> {
  let path = env::var_os("PATH").ok_or_else(|| report!("PATH is unset"))?;
  for directory in env::split_paths(&path) {
    let candidate = directory.join(name);
    let executable = candidate.metadata().is_ok_and(|meta| {
      meta.is_file() && meta.permissions().mode() & 0o111 != 0
    });
    if executable {
      return candidate
        .canonicalize()
        .with_context(|| format!("resolve {name}"))
        .erase();
    }
  }
  bail!("required program {name} is not on PATH")
}
