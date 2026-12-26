//! Copy build outputs to the runner's Nix store cache.
//!
//! Agents connect as an untrusted user, so the runner signs outputs and
//! unsigned source paths with the ingest key. The agent then streams each
//! path the cache store lacks from its local store, with that signature
//! attached. The `ssh` session runs outside the sandbox, so rootless agents
//! upload the same way.

use std::{
  collections::{HashMap, HashSet},
  time::{Duration, Instant},
};

use circus_nix::daemon::{DaemonError, DaemonProcess, PathInfo, SshStore};
use circus_proto::{limits::MAX_STORE_UPLOAD_PATHS, runner};
use misstep::{ResultExt as _, bail, report};
use tokio::io::duplex;

use crate::{build::ResolvedOutput, sandbox::NixTool};

const NAR_PIPE_BYTES: usize = 256 << 10;

pub struct StoreUpload {
  pub store_uri:   String,
  pub max_retries: u32,
}

/// Returns the elapsed milliseconds.
///
/// # Errors
///
/// Returns an error if the closure cannot be read, the runner refuses a
/// signature, or the copy keeps failing.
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
  let store = opts
    .store_uri
    .parse::<SshStore>()
    .context("parse the cache store URI")?;
  let outputs = outputs
    .iter()
    .map(|output| output.path.clone())
    .collect::<HashSet<_>>();
  let mut local = local_daemon(rootless).await?;
  let closure = closure(&mut local, &outputs).await?;

  let mut attempt = 0;
  loop {
    let copied = copy(
      runner_cap,
      (machine_id, build_id),
      &store,
      &mut local,
      &closure,
      &outputs,
    )
    .await;
    match copied {
      Ok(()) => break,
      Err(error) if attempt < opts.max_retries => {
        attempt += 1;
        tracing::warn!(%build_id, attempt, "store upload failed, retrying: {error:#}");
        tokio::time::sleep(Duration::from_secs(u64::from(attempt) * 2)).await;
        local = local_daemon(rootless).await?;
      },
      Err(error) => return Err(error),
    }
  }
  Ok(started.elapsed().as_millis() as u64)
}

pub(crate) async fn local_daemon(
  rootless: bool,
) -> misstep::Result<DaemonProcess> {
  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixDaemon)?;
  cmd.arg("--stdio");
  let cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  DaemonProcess::spawn(cmd)
    .await
    .context("connect to the local nix-daemon")
    .erase()
}

/// The closure of `outputs`, each path after everything it references.
async fn closure(
  daemon: &mut DaemonProcess,
  outputs: &HashSet<String>,
) -> misstep::Result<Vec<(String, medium::PathInfo)>> {
  let mut infos = HashMap::new();
  let mut order = Vec::new();
  let mut stack = outputs
    .iter()
    .map(|path| (path.clone(), false))
    .collect::<Vec<_>>();
  while let Some((path, expanded)) = stack.pop() {
    if expanded {
      order.push(path);
      continue;
    }
    if infos.contains_key(&path) {
      continue;
    }
    let info = daemon
      .query_raw_path_info(&path)
      .await
      .with_context(|| format!("query {path}"))?
      .ok_or_else(|| report!("{path} is not valid in the local store"))?;
    stack.push((path.clone(), true));
    for reference in info.references.iter().filter(|r| **r != path) {
      if !infos.contains_key(reference) {
        stack.push((reference.clone(), false));
      }
    }
    infos.insert(path, info);
  }
  Ok(
    order
      .into_iter()
      .filter_map(|path| infos.remove(&path).map(|info| (path, info)))
      .collect(),
  )
}

async fn copy(
  runner_cap: &runner::Client,
  ids: (&str, &str),
  store: &SshStore,
  local: &mut DaemonProcess,
  closure: &[(String, medium::PathInfo)],
  outputs: &HashSet<String>,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut remote = DaemonProcess::ssh(store)
    .await
    .with_context(|| format!("connect to {}", store.host()))?;
  // Temp roots last until this session ends, so a collection on the store
  // host cannot take a valid reference before the path that needs it lands.
  let paths = closure
    .iter()
    .map(|(path, _)| path.clone())
    .collect::<Vec<_>>();
  let valid = match hold_and_query(&mut remote, &paths).await {
    Ok(valid) => valid,
    Err(error) => {
      return Err(remote.explain(error).await)
        .context("query the cache store")
        .erase();
    },
  };
  let missing = closure
    .iter()
    .filter(|(path, _)| !valid.contains(path))
    .collect::<Vec<_>>();
  let unsigned = closure
    .iter()
    .filter(|(path, info)| {
      outputs.contains(path)
        || (!valid.contains(path) && info.sigs.is_empty() && info.ca.is_none())
    })
    .map(|(path, info)| (path.clone(), PathInfo::from(info.clone())))
    .collect::<Vec<_>>();
  let signatures = request_signatures(runner_cap, ids, &unsigned).await?;

  for (path, info) in missing {
    let mut info = info.clone();
    info.ultimate = false;
    info.sigs.extend(signatures.get(path).cloned());
    let (mut writer, mut reader) = duplex(NAR_PIPE_BYTES);
    let (read, added) = tokio::join!(
      async {
        let read = local.nar_from_path(path, &mut writer).await;
        drop(writer);
        read
      },
      async {
        let added = remote.add_to_store_nar(path, &info, &mut reader).await;
        drop(reader);
        added
      },
    );
    match (read, added) {
      (Ok(()), Ok(())) => {},
      (Err(read), Ok(())) => {
        return Err(read)
          .with_context(|| format!("read {path} from the local store"))
          .erase();
      },
      (read, Err(added)) => {
        let added = remote.explain(added).await;
        return match read {
          Ok(()) => {
            Err(added)
              .with_context(|| format!("add {path} to the cache store"))
              .erase()
          },
          Err(read) => {
            bail!(
              "add {path} to the cache store: {added}, reading it from the \
               local store also failed, {read}"
            )
          },
        };
      },
    }
  }
  Ok(())
}

/// Hold every path in `paths` alive and return those the store has.
async fn hold_and_query(
  remote: &mut DaemonProcess,
  paths: &[String],
) -> Result<HashSet<String>, DaemonError> {
  for path in paths {
    remote.add_temp_root(path).await?;
  }
  Ok(remote.query_valid_paths(paths).await?.into_iter().collect())
}

/// Ingest signatures by path, requested in batches the runner accepts.
async fn request_signatures(
  runner_cap: &runner::Client,
  (machine_id, build_id): (&str, &str),
  paths: &[(String, PathInfo)],
) -> misstep::Result<HashMap<String, String>> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut signed = HashMap::with_capacity(paths.len());
  let mut refused = Vec::new();
  for batch in paths.chunks(MAX_STORE_UPLOAD_PATHS as usize) {
    let mut req = runner_cap.sign_store_uploads_request();
    {
      let mut params = req.get();
      params.set_machine_id(machine_id);
      params.set_build_id(build_id);
      let mut list = params.init_paths(batch.len() as u32);
      for (i, (path, info)) in batch.iter().enumerate() {
        let mut entry = list.reborrow().get(i as u32);
        entry.set_store_path(path.as_str());
        entry.set_nar_hash(info.nar_hash.as_str());
        entry.set_nar_size(info.nar_size);
        entry.set_ca(info.ca.as_deref().unwrap_or_default());
        let mut references =
          entry.init_references(info.references.len() as u32);
        for (j, reference) in info.references.iter().enumerate() {
          references.set(j as u32, reference.as_str());
        }
      }
    }
    let response = req.send().promise.await?;
    let signatures = response.get()?.get_signatures()?;
    if signatures.len() as usize != batch.len() {
      bail!(
        "runner signed {} of {} paths",
        signatures.len(),
        batch.len()
      );
    }
    for ((path, _), entry) in batch.iter().zip(signatures.iter()) {
      let error = entry.get_error_message()?.to_str()?;
      if !error.is_empty() {
        refused.push(format!("{path}: {error}"));
        continue;
      }
      let signature = entry.get_signature()?.to_str()?;
      if !signature.is_empty() {
        signed.insert(path.clone(), signature.to_owned());
      }
    }
  }
  if !refused.is_empty() {
    bail!("runner refused to sign {}", refused.join(", "));
  }
  Ok(signed)
}
