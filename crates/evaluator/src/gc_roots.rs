use std::path::{Path, PathBuf};

use uuid::Uuid;

fn sanitize_name(name: &str) -> String {
  let clean = name
    .chars()
    .map(|ch| {
      if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
        ch
      } else {
        '_'
      }
    })
    .collect::<String>();
  if clean.is_empty() || matches!(clean.as_str(), "." | "..") {
    "evaluator".to_owned()
  } else {
    clean
  }
}

pub fn cleanup_stale(root: &Path, evaluator_name: &str) {
  let dir = root.join(sanitize_name(evaluator_name));
  if let Err(e) = std::fs::remove_dir_all(&dir)
    && e.kind() != std::io::ErrorKind::NotFound
  {
    tracing::warn!(path = %dir.display(), "Failed to remove stale evaluator GC roots: {e}");
  }
  if let Err(e) = std::fs::create_dir_all(&dir) {
    tracing::warn!(path = %dir.display(), "Failed to prepare evaluator GC roots directory: {e}");
  }
}

pub struct EvalRoots(PathBuf);

impl EvalRoots {
  pub fn create(
    root: &Path,
    evaluator_name: &str,
    eval_id: Uuid,
  ) -> std::io::Result<Self> {
    let dir = root
      .join(sanitize_name(evaluator_name))
      .join(eval_id.to_string());
    std::fs::create_dir_all(&dir)?;
    Ok(Self(dir))
  }

  pub fn dir(&self) -> &Path {
    &self.0
  }
}

impl Drop for EvalRoots {
  fn drop(&mut self) {
    if let Err(e) = std::fs::remove_dir_all(&self.0)
      && e.kind() != std::io::ErrorKind::NotFound
    {
      tracing::warn!(path = %self.0.display(), "Failed to remove evaluator GC roots directory: {e}");
    }
  }
}

pub fn symlink_drv(dir: &Path, drv_path: &str) {
  let Some(name) = Path::new(drv_path).file_name() else {
    return;
  };
  let link = dir.join(name);
  #[cfg(unix)]
  if let Err(e) = std::os::unix::fs::symlink(drv_path, &link)
    && e.kind() != std::io::ErrorKind::AlreadyExists
  {
    tracing::warn!(link = %link.display(), drv_path, "Failed to create evaluator GC root symlink: {e}");
  }
  #[cfg(not(unix))]
  let _ = (&link, drv_path);
}
