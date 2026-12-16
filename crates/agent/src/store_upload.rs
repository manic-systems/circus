//! Copy build outputs to the runner's Nix store cache.
//!
//! Agents connect as an untrusted user, so the runner signs outputs and
//! unsigned source paths with the ingest key before the agent attaches those
//! signatures locally and runs `nix copy`.

use std::{
  collections::{BTreeSet, HashSet, VecDeque},
  time::{Duration, Instant},
};

use circus_nix::daemon::{DaemonProcess, PathInfo};
use circus_proto::runner;
use misstep::{ResultExt as _, bail, report};

use crate::{build::ResolvedOutput, sandbox::NixTool};

pub struct StoreUpload {
  pub store_uri:   String,
  pub max_retries: u32,
}

/// Returns the elapsed milliseconds.
///
/// # Errors
///
/// Returns an error if the closure cannot be read, the runner refuses a
/// signature, or `nix copy` keeps failing.
pub async fn upload(
  runner_cap: &runner::Client,
  machine_id: &str,
  build_id: &str,
  opts: &StoreUpload,
  outputs: &[ResolvedOutput],
  rootless: bool,
) -> misstep::Result<u64> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let started = Instant::now();
  let mut daemon = local_daemon(rootless).await?;
  let unsigned = unsigned_closure(&mut daemon, outputs).await?;
  let signatures =
    request_signatures(runner_cap, machine_id, build_id, &unsigned).await?;
  for (path, signature) in signatures {
    daemon
      .add_signatures(&path, &[signature])
      .await
      .with_context(|| format!("sign {path} locally"))?;
  }
  drop(daemon);

  let paths = outputs.iter().map(|o| o.path.as_str()).collect::<Vec<_>>();
  let mut attempt = 0;
  loop {
    match copy(&opts.store_uri, &paths, rootless).await {
      Ok(()) => break,
      Err(error) if attempt < opts.max_retries => {
        attempt += 1;
        tracing::warn!(%build_id, attempt, "nix copy failed, retrying: {error}");
        tokio::time::sleep(Duration::from_secs(u64::from(attempt) * 2)).await;
      },
      Err(error) => return Err(error),
    }
  }
  Ok(started.elapsed().as_millis() as u64)
}

async fn local_daemon(rootless: bool) -> misstep::Result<DaemonProcess> {
  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixDaemon)?;
  cmd.arg("--stdio");
  let cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  DaemonProcess::spawn(cmd)
    .await
    .context("connect to the local nix-daemon")
    .erase()
}

/// Outputs and unsigned, non-CA closure paths that need an ingest signature.
async fn unsigned_closure(
  daemon: &mut DaemonProcess,
  outputs: &[ResolvedOutput],
) -> misstep::Result<Vec<(String, PathInfo)>> {
  let outputs = outputs
    .iter()
    .map(|output| output.path.clone())
    .collect::<HashSet<_>>();
  let mut seen = outputs.iter().cloned().collect::<BTreeSet<_>>();
  let mut queue = outputs.iter().cloned().collect::<VecDeque<_>>();
  let mut unsigned = Vec::new();
  while let Some(path) = queue.pop_front() {
    let info = daemon
      .query_path_info(&path)
      .await
      .with_context(|| format!("query {path}"))?
      .ok_or_else(|| report!("{path} is not valid in the local store"))?;
    for reference in &info.references {
      if seen.insert(reference.clone()) {
        queue.push_back(reference.clone());
      }
    }
    if outputs.contains(&path)
      || (info.signatures.is_empty() && info.ca.is_none())
    {
      unsigned.push((path, info));
    }
  }
  Ok(unsigned)
}

async fn request_signatures(
  runner_cap: &runner::Client,
  machine_id: &str,
  build_id: &str,
  paths: &[(String, PathInfo)],
) -> misstep::Result<Vec<(String, String)>> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut req = runner_cap.sign_store_uploads_request();
  {
    let mut params = req.get();
    params.set_machine_id(machine_id);
    params.set_build_id(build_id);
    let mut list = params.init_paths(paths.len() as u32);
    for (i, (path, info)) in paths.iter().enumerate() {
      let mut entry = list.reborrow().get(i as u32);
      entry.set_store_path(path.as_str());
      entry.set_nar_hash(info.nar_hash.as_str());
      entry.set_nar_size(info.nar_size);
      entry.set_ca(info.ca.as_deref().unwrap_or_default());
      let mut references = entry.init_references(info.references.len() as u32);
      for (j, reference) in info.references.iter().enumerate() {
        references.set(j as u32, reference.as_str());
      }
    }
  }
  let response = req.send().promise.await?;
  let signatures = response.get()?.get_signatures()?;
  if signatures.len() as usize != paths.len() {
    bail!(
      "runner signed {} of {} paths",
      signatures.len(),
      paths.len()
    );
  }
  let mut signed = Vec::with_capacity(paths.len());
  let mut refused = Vec::new();
  for ((path, _), entry) in paths.iter().zip(signatures.iter()) {
    let error = entry.get_error_message()?.to_str()?;
    if !error.is_empty() {
      refused.push(format!("{path}: {error}"));
      continue;
    }
    let signature = entry.get_signature()?.to_str()?;
    if !signature.is_empty() {
      signed.push((path.clone(), signature.to_owned()));
    }
  }
  if !refused.is_empty() {
    bail!("runner refused to sign {}", refused.join(", "));
  }
  Ok(signed)
}

async fn copy(
  store_uri: &str,
  paths: &[&str],
  rootless: bool,
) -> misstep::Result<()> {
  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::Nix)?;
  cmd
    .args(["copy", "--to", store_uri])
    .args(paths)
    .kill_on_drop(true);
  let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  let output = cmd.output().await.context("run nix copy")?;
  if !output.status.success() {
    bail!(
      "nix copy exited with {}: {}",
      output.status,
      String::from_utf8_lossy(&output.stderr).trim()
    );
  }
  Ok(())
}
