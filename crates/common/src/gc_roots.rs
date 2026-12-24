//! GC root management - prevents nix-store --gc from deleting build outputs

use std::{
  collections::{HashMap, HashSet},
  hash::BuildHasher,
  io::ErrorKind,
  os::unix::fs::symlink,
  path::{Path, PathBuf},
  time::{Duration, SystemTime},
};

use tracing::{debug, info, warn};
use uuid::Uuid;

/// List existing store paths protected by Circus's output roots.
///
/// # Errors
///
/// Returns errors reading the root directory or inspecting links and targets,
/// except for roots or targets that have disappeared.
pub fn rooted_output_paths(
  roots_dir: &Path,
  store_dir: &Path,
) -> std::io::Result<Vec<String>> {
  let entries = match std::fs::read_dir(roots_dir) {
    Ok(entries) => entries,
    Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
    Err(e) => return Err(e),
  };
  let store = store_dir.to_string_lossy();
  let mut paths = HashSet::new();
  for entry in entries {
    let entry = entry?;
    if !entry.file_type()?.is_symlink() {
      continue;
    }
    let target = match std::fs::read_link(entry.path()) {
      Ok(target) => target,
      Err(e) if e.kind() == ErrorKind::NotFound => continue,
      Err(e) => return Err(e),
    };
    let Some(path) = target.to_str() else {
      continue;
    };
    if !circus_nix::StorePath::is_valid(path, &store) {
      continue;
    }
    match target.symlink_metadata() {
      Ok(_) => {
        paths.insert(path.to_owned());
      },
      Err(e) if e.kind() == ErrorKind::NotFound => {},
      Err(e) => return Err(e),
    }
  }
  Ok(paths.into_iter().collect())
}

/// Remove old or superseded GC roots. Roots are skipped when they belong to
/// a kept build, match a pinned root path, or protect a retained output.
///
/// # Errors
///
/// Returns error if directory read fails.
pub fn cleanup_old_roots<S1: BuildHasher, S2: BuildHasher, S3: BuildHasher>(
  roots_dir: &Path,
  max_age: Duration,
  pinned_build_ids: &HashSet<Uuid, S1>,
  pinned_root_paths: &HashSet<PathBuf, S2>,
  pinned_output_paths: &HashSet<PathBuf, S3>,
  superseded_roots: &HashMap<PathBuf, PathBuf, impl BuildHasher>,
  scan_started_at: SystemTime,
) -> std::io::Result<u64> {
  if !roots_dir.exists() {
    return Ok(0);
  }

  let mut count = 0u64;
  let now = SystemTime::now();

  for entry in std::fs::read_dir(roots_dir)? {
    let entry = entry?;

    let entry_path = entry.path();
    let Ok(target) = std::fs::read_link(&entry_path) else {
      continue;
    };
    if is_pinned_root(
      &entry_path,
      &entry.file_name(),
      &target,
      pinned_build_ids,
      pinned_root_paths,
      pinned_output_paths,
    ) {
      continue;
    }

    let Ok(metadata) = entry.metadata() else {
      continue;
    };

    let Ok(modified) = metadata.modified() else {
      continue;
    };

    // A restarted build may replace its root while the policy is being read.
    let superseded = modified < scan_started_at
      && superseded_roots.get(&entry_path) == Some(&target);
    if superseded || now.duration_since(modified).is_ok_and(|age| age > max_age)
    {
      if let Err(e) = std::fs::remove_file(&entry_path) {
        warn!("Failed to remove old GC root {}: {e}", entry_path.display());
      } else {
        count += 1;
      }
    }
  }

  Ok(count)
}

/// Root every derivation in `active_drvs` under `roots_dir`, one symlink per
/// store path basename, and drop roots whose derivation is no longer active.
/// Returns `(added, removed)`.
///
/// # Errors
///
/// Returns error if `roots_dir` cannot be created or read.
pub fn reconcile_drv_roots<S: BuildHasher>(
  roots_dir: &Path,
  store_dir: &Path,
  active_drvs: &HashSet<String, S>,
) -> std::io::Result<(u64, u64)> {
  std::fs::create_dir_all(roots_dir)?;

  let store = store_dir.to_string_lossy();
  let wanted = active_drvs
    .iter()
    .filter(|drv| circus_nix::StorePath::is_valid(drv, &store))
    .filter_map(|drv| Some((Path::new(drv).file_name()?.to_owned(), drv)))
    .collect::<HashMap<_, _>>();

  let mut removed = 0u64;
  for entry in std::fs::read_dir(roots_dir)? {
    let entry = entry?;
    if wanted.contains_key(&entry.file_name()) {
      continue;
    }
    match std::fs::remove_file(entry.path()) {
      Ok(()) => removed += 1,
      Err(e) => {
        warn!(
          "Failed to remove drv GC root {}: {e}",
          entry.path().display()
        );
      },
    }
  }

  let mut added = 0u64;
  for (name, drv) in wanted {
    let link = roots_dir.join(name);
    if link.symlink_metadata().is_ok() || !Path::new(drv).exists() {
      continue;
    }
    match symlink(drv, &link) {
      Ok(()) => added += 1,
      Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {},
      Err(e) => warn!("Failed to root {drv}: {e}"),
    }
  }

  Ok((added, removed))
}

fn is_pinned_root<S1: BuildHasher, S2: BuildHasher, S3: BuildHasher>(
  entry_path: &Path,
  file_name: &std::ffi::OsStr,
  target: &Path,
  pinned_build_ids: &HashSet<Uuid, S1>,
  pinned_root_paths: &HashSet<PathBuf, S2>,
  pinned_output_paths: &HashSet<PathBuf, S3>,
) -> bool {
  if pinned_root_paths.contains(entry_path) {
    debug!(root = %entry_path.display(), "Skipping pinned GC root by path");
    return true;
  }

  if let Some(name) = file_name.to_str()
    && let Ok(build_id) = name.parse::<Uuid>()
    && pinned_build_ids.contains(&build_id)
  {
    debug!(build_id = %build_id, "Skipping pinned GC root by build ID");
    return true;
  }

  if pinned_output_paths.contains(target) {
    debug!(root = %entry_path.display(), target = %target.display(), "Skipping pinned GC root by target");
    return true;
  }

  false
}

pub struct GcRoots {
  roots_dir: PathBuf,
  store_dir: PathBuf,
  enabled:   bool,
}

impl GcRoots {
  /// Create a GC roots manager. Creates the directory if enabled.
  ///
  /// # Errors
  ///
  /// Returns error if directory creation or permission setting fails.
  pub fn new(
    roots_dir: PathBuf,
    store_dir: PathBuf,
    enabled: bool,
  ) -> std::io::Result<Self> {
    if enabled {
      std::fs::create_dir_all(&roots_dir)?;
      #[cfg(unix)]
      {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
          &roots_dir,
          std::fs::Permissions::from_mode(0o700),
        )?;
      }
    }
    Ok(Self {
      roots_dir,
      store_dir,
      enabled,
    })
  }

  /// Register a GC root for a build output. Returns the symlink path.
  ///
  /// # Errors
  ///
  /// Returns error if path is invalid or symlink creation fails.
  pub fn register(
    &self,
    build_id: &uuid::Uuid,
    output_path: &str,
  ) -> std::io::Result<Option<PathBuf>> {
    if !self.enabled {
      return Ok(None);
    }
    if !circus_nix::StorePath::is_valid(
      output_path,
      &self.store_dir.to_string_lossy(),
    ) {
      return Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!("Invalid store path: {output_path}"),
      ));
    }
    let link_path = self.roots_dir.join(build_id.to_string());
    // Remove existing symlink if present
    if link_path.exists() || link_path.symlink_metadata().is_ok() {
      std::fs::remove_file(&link_path)?;
    }
    symlink(output_path, &link_path)?;
    info!(build_id = %build_id, output = output_path, "Registered GC root");
    Ok(Some(link_path))
  }

  /// Remove a GC root for a build.
  pub fn remove(&self, build_id: &uuid::Uuid) {
    if !self.enabled {
      return;
    }
    let link_path = self.roots_dir.join(build_id.to_string());
    if let Err(e) = std::fs::remove_file(&link_path) {
      if e.kind() != std::io::ErrorKind::NotFound {
        warn!(build_id = %build_id, "Failed to remove GC root: {e}");
      }
    } else {
      info!(build_id = %build_id, "Removed GC root");
    }
  }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "Fine in tests")]
mod tests {
  use super::*;

  #[test]
  fn superseded_roots_expire_without_removing_pins_or_replaced_roots() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let roots = dir.path().join("roots");
    std::fs::create_dir(&store).unwrap();
    std::fs::create_dir(&roots).unwrap();
    let latest = store.join("latest");
    let previous = store.join("previous");
    let missing = store.join("missing");
    for target in [&latest, &previous] {
      std::fs::create_dir(target).unwrap();
    }

    let superseded = roots.join("superseded");
    let pinned_id = Uuid::new_v4();
    let pinned = roots.join(pinned_id.to_string());
    let shared = roots.join("shared");
    let unchanged = roots.join("unchanged");
    symlink(&previous, &superseded).unwrap();
    symlink(&previous, &pinned).unwrap();
    symlink(&latest, &shared).unwrap();
    symlink(&missing, roots.join("dangling")).unwrap();
    symlink(&previous, &unchanged).unwrap();

    let paths = rooted_output_paths(&roots, &store).unwrap();
    assert_eq!(
      paths.into_iter().map(PathBuf::from).collect::<HashSet<_>>(),
      HashSet::from([latest.clone(), previous.clone()])
    );

    let cleanup = |scan_started_at| {
      cleanup_old_roots(
        &roots,
        Duration::from_hours(24 * 30),
        &HashSet::from([pinned_id]),
        &HashSet::<_>::new(),
        &HashSet::from([latest.clone()]),
        &HashMap::from([
          (superseded.clone(), previous.clone()),
          (pinned.clone(), previous.clone()),
          (shared.clone(), latest.clone()),
          (unchanged.clone(), latest.clone()),
        ]),
        scan_started_at,
      )
      .unwrap()
    };

    assert_eq!(cleanup(SystemTime::UNIX_EPOCH), 0);
    assert_eq!(cleanup(SystemTime::now() + Duration::from_secs(1)), 1);
    assert!(!superseded.exists());
    assert!(pinned.exists());
    assert!(shared.exists());
    assert!(unchanged.exists());
  }
}
