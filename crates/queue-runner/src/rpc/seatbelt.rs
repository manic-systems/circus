//! macOS Seatbelt profile builder for `sandbox-exec -p`.

use std::{fmt, path::Path};

use Filter::{Literal, Subpath, SysctlName, SysctlPrefix, TargetSelf};
use Operation::{
  FileMapExecutable,
  FileRead,
  FileReadMetadata,
  FileWrite,
  FileWriteData,
  ProcessExec,
  ProcessFork,
  Signal,
  SysctlRead,
};
use misstep::{ensure, report};

const KERNEL_SYSCTLS: [&str; 6] = [
  "kern.ostype",
  "kern.osrelease",
  "kern.osversion",
  "kern.version",
  "kern.hv_support",
  "kern.hv_vmm_present",
];

/// Lets Nix read its runtime closure and write only the staging `directory`.
pub fn import_profile(
  directory: &Path,
  runtime: &[String],
) -> misstep::Result<Profile> {
  let path = |path: &str| ProfilePath::try_from(Path::new(path));
  let mut profile = Profile::default();
  profile.allow(&[ProcessFork], []);
  profile.allow(
    &[SysctlRead],
    std::iter::once(SysctlPrefix("hw."))
      .chain(KERNEL_SYSCTLS.into_iter().map(SysctlName)),
  );
  profile.allow(&[Signal], [TargetSelf]);
  profile.allow(&[FileRead, FileMapExecutable], [
    Subpath(path("/System/Library")?),
    Subpath(path("/usr/lib")?),
    Literal(path("/dev/random")?),
    Literal(path("/dev/urandom")?),
  ]);
  profile.allow(&[FileRead, FileWriteData], [Literal(path("/dev/null")?)]);
  profile.allow(&[FileRead, FileWrite], [Subpath(ProfilePath::try_from(
    directory,
  )?)]);
  profile.allow(
    &[FileRead, FileMapExecutable, ProcessExec],
    runtime
      .iter()
      .map(|store_path| path(store_path).map(Subpath))
      .collect::<misstep::Result<Vec<_>>>()?,
  );
  profile.allow(
    &[FileReadMetadata],
    directory
      .ancestors()
      .skip(1)
      .chain(Path::new("/nix/store").ancestors())
      .map(|ancestor| ProfilePath::try_from(ancestor).map(Literal))
      .collect::<misstep::Result<Vec<_>>>()?,
  );
  Ok(profile)
}

#[derive(Debug, Clone, Copy)]
pub enum Operation {
  FileMapExecutable,
  FileRead,
  FileReadMetadata,
  FileWrite,
  FileWriteData,
  ProcessExec,
  ProcessFork,
  Signal,
  SysctlRead,
}

impl Operation {
  const fn name(self) -> &'static str {
    match self {
      Self::FileMapExecutable => "file-map-executable",
      Self::FileRead => "file-read*",
      Self::FileReadMetadata => "file-read-metadata",
      Self::FileWrite => "file-write*",
      Self::FileWriteData => "file-write-data",
      Self::ProcessExec => "process-exec",
      Self::ProcessFork => "process-fork",
      Self::Signal => "signal",
      Self::SysctlRead => "sysctl-read",
    }
  }
}

/// Path safe to embed in a Seatbelt string literal without escaping.
#[derive(Debug)]
pub struct ProfilePath(String);

impl TryFrom<&Path> for ProfilePath {
  type Error = misstep::Report;

  fn try_from(path: &Path) -> misstep::Result<Self> {
    let text = path
      .to_str()
      .ok_or_else(|| report!("non-UTF-8 sandbox path {}", path.display()))?;
    ensure!(
      !text
        .chars()
        .any(|ch| ch == '"' || ch == '\\' || ch.is_control()),
      "sandbox path {text} contains characters a profile cannot quote"
    );
    Ok(Self(text.to_owned()))
  }
}

#[derive(Debug)]
pub enum Filter {
  Literal(ProfilePath),
  Subpath(ProfilePath),
  SysctlName(&'static str),
  SysctlPrefix(&'static str),
  TargetSelf,
}

impl fmt::Display for Filter {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Literal(path) => write!(f, "(literal \"{}\")", path.0),
      Self::Subpath(path) => write!(f, "(subpath \"{}\")", path.0),
      Self::SysctlName(name) => write!(f, "(sysctl-name \"{name}\")"),
      Self::SysctlPrefix(prefix) => {
        write!(f, "(sysctl-name-prefix \"{prefix}\")")
      },
      Self::TargetSelf => f.write_str("(target self)"),
    }
  }
}

#[derive(Debug)]
struct Rule {
  operations: Vec<Operation>,
  filters:    Vec<Filter>,
}

/// Denies everything except the rules added with [`Profile::allow`].
#[derive(Debug, Default)]
pub struct Profile {
  rules: Vec<Rule>,
}

impl Profile {
  pub fn allow(
    &mut self,
    operations: &[Operation],
    filters: impl IntoIterator<Item = Filter>,
  ) {
    self.rules.push(Rule {
      operations: operations.to_vec(),
      filters:    filters.into_iter().collect(),
    });
  }
}

impl fmt::Display for Profile {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    writeln!(f, "(version 1)")?;
    writeln!(f, "(deny default)")?;
    for rule in &self.rules {
      f.write_str("(allow")?;
      for operation in &rule.operations {
        write!(f, " {}", operation.name())?;
      }
      for filter in &rule.filters {
        write!(f, " {filter}")?;
      }
      writeln!(f, ")")?;
    }
    Ok(())
  }
}
