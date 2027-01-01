//! Remote runner Cap'n Proto client for uploading derivation closures before
//! committing build rows.

use std::{collections::HashSet, time::Duration};

use capnp_rpc::rpc_twoparty_capnp;
use circus_config::{EvaluatorRunnerConfig, parse_rpc_endpoint};
use circus_nix::daemon::{DaemonProcess, PathInfo};
use circus_proto::{
  PROTO_VERSION,
  evaluator_session,
  limits,
  runner,
  tls::{RpcEndpoint, build_client_connector},
};
use misstep::{ResultExt as _, bail, report};
use tokio::{
  io::{AsyncReadExt as _, AsyncWriteExt as _, duplex},
  sync::{mpsc, oneshot},
};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};

const CMD_CHANNEL_CAP: usize = 32;
const NAR_PIPE_BYTES: usize = 256 << 10;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RPC_CALL_TIMEOUT: Duration = Duration::from_secs(60);
const CHUNK_TIMEOUT: Duration = Duration::from_secs(30);
const RELEASE_TIMEOUT: Duration = Duration::from_secs(10);
const DISCONNECT_GRACE: Duration = Duration::from_secs(2);
const MAX_UPLOAD_ATTEMPTS: usize = 3;
const MAX_KNOWN_UPLOADED: usize = 65_536;

#[derive(Debug, Clone)]
struct UploadedPin {
  generation: u64,
  pin_id:     String,
}

/// Releases pinned derivation GC roots on the runner once the DB transaction
/// commits, or immediately as uncommitted if dropped first.
pub struct PinGuard<'a> {
  uploader: &'a DrvUploader,
  pins:     Vec<UploadedPin>,
}

impl PinGuard<'_> {
  pub fn commit(mut self) {
    let pins = std::mem::take(&mut self.pins);
    if !pins.is_empty() {
      self.uploader.release_pins(pins, true);
    }
  }
}

impl Drop for PinGuard<'_> {
  fn drop(&mut self) {
    let pins = std::mem::take(&mut self.pins);
    if !pins.is_empty() {
      self.uploader.release_pins(pins, false);
    }
  }
}

/// Runs a dedicated `LocalSet` OS thread maintaining an `EvaluatorSession`.
pub struct DrvUploader {
  cmd_tx:     mpsc::Sender<UploaderCmd>,
  release_tx: mpsc::UnboundedSender<(Vec<UploadedPin>, bool)>,
}

enum UploaderCmd {
  CacheSubstituter(oneshot::Sender<Option<String>>),
  UploadAndPin {
    drv_paths: Vec<String>,
    cancel:    CancellationToken,
    reply:     oneshot::Sender<misstep::Result<Option<Vec<UploadedPin>>>>,
  },
}

impl DrvUploader {
  pub fn new(
    evaluator_name: String,
    config: EvaluatorRunnerConfig,
  ) -> misstep::Result<Self> {
    let (host, port, want_tls) =
      parse_rpc_endpoint(&config.url).context("evaluator.runner.url")?;
    let token = config
      .token
      .filter(|t| !t.trim().is_empty())
      .ok_or_else(|| report!("evaluator.runner.token is not resolved"))?;
    let tls = (want_tls || config.tls.is_some())
      .then(|| config.tls.unwrap_or_default());
    if let Some(ref tls_cfg) = tls {
      // Fail fast on bad TLS files; reconnects rebuild the connector for
      // rotation.
      let _ = build_client_connector(tls_cfg)?;
    }

    let endpoint = RpcEndpoint { host, port, tls };
    let (cmd_tx, cmd_rx) = mpsc::channel(CMD_CHANNEL_CAP);
    let (release_tx, release_rx) = mpsc::unbounded_channel();

    std::thread::Builder::new()
      .name("circus-drv-upload".into())
      .spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
          .enable_all()
          .build()
          .inspect_err(
            |e| tracing::error!(error = %e, "drv upload runtime failed"),
          )
        else {
          return;
        };
        let local = tokio::task::LocalSet::new();
        rt.block_on(local.run_until(rpc_worker_loop(
          endpoint,
          evaluator_name,
          token,
          cmd_rx,
          release_rx,
        )));
      })
      .context("spawn evaluator drv upload thread")?;

    Ok(Self { cmd_tx, release_tx })
  }

  pub async fn cache_substituter(&self) -> Option<String> {
    let (tx, rx) = oneshot::channel();
    if self
      .cmd_tx
      .send(UploaderCmd::CacheSubstituter(tx))
      .await
      .is_ok()
    {
      rx.await.ok().flatten()
    } else {
      None
    }
  }

  pub async fn upload_and_pin<'a>(
    &'a self,
    drv_paths: &[String],
    cancel: &CancellationToken,
  ) -> misstep::Result<Option<PinGuard<'a>>> {
    if drv_paths.is_empty() {
      return Ok(Some(PinGuard {
        uploader: self,
        pins:     Vec::new(),
      }));
    }
    if cancel.is_cancelled() {
      return Ok(None);
    }

    let (reply_tx, reply_rx) = oneshot::channel();
    let permit = tokio::select! {
      biased;
      () = cancel.cancelled() => return Ok(None),
      p = self.cmd_tx.reserve() => p.map_err(|_| report!("drv upload worker stopped"))?,
    };
    permit.send(UploaderCmd::UploadAndPin {
      drv_paths: drv_paths.to_vec(),
      cancel:    cancel.clone(),
      reply:     reply_tx,
    });
    let result = tokio::select! {
      biased;
      () = cancel.cancelled() => return Ok(None),
      r = reply_rx => r.map_err(|_| report!("drv upload worker dropped request"))?,
    };
    Ok(result?.map(|pins| {
      PinGuard {
        uploader: self,
        pins,
      }
    }))
  }

  fn release_pins(&self, pins: Vec<UploadedPin>, committed: bool) {
    let _ = self.release_tx.send((pins, committed));
  }
}

pub fn normalize_substituter_url(raw: &str) -> Option<String> {
  let trimmed = raw.trim();
  if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
    return None;
  }
  let base = trimmed.split_once('?').map_or(trimmed, |(base, _)| base);
  Some(base.trim_end_matches('/').to_owned())
}

struct ActiveSession {
  generation:   u64,
  session:      evaluator_session::Client,
  disconnector: capnp_rpc::Disconnector<rpc_twoparty_capnp::Side>,
  rpc_task:     AbortOnDropHandle<()>,
}

struct SessionState {
  endpoint:          RpcEndpoint,
  evaluator_name:    String,
  token:             String,
  cache_known:       bool,
  cache_substituter: Option<String>,
  active:            Option<ActiveSession>,
  next_gen:          u64,
  known_uploaded:    HashSet<String>,
  nar_buf:           Vec<u8>,
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn rpc<T>(
  limit: Duration,
  label: &str,
  promise: capnp::capability::Promise<T, capnp::Error>,
) -> misstep::Result<T> {
  tokio::time::timeout(limit, promise)
    .await
    .map_err(|_| report!("{label} timed out"))?
    .with_context(|| label.to_owned())
    .erase()
}

impl SessionState {
  #[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
  async fn ensure_session(
    &mut self,
  ) -> misstep::Result<(u64, evaluator_session::Client)> {
    if self
      .active
      .as_ref()
      .is_some_and(|s| s.rpc_task.is_finished())
    {
      self.disconnect().await;
    }
    if let Some(active) = self.active.as_ref() {
      return Ok((active.generation, active.session.clone()));
    }

    let mut rpc_sys = self.endpoint.dial(Some(CONNECT_TIMEOUT)).await?;
    let runner_cap: runner::Client =
      rpc_sys.bootstrap(rpc_twoparty_capnp::Side::Server);
    let disconnector = rpc_sys.get_disconnector();
    let rpc_task =
      AbortOnDropHandle::new(tokio::task::spawn_local(async move {
        if let Err(error) = rpc_sys.await {
          tracing::debug!(%error, "evaluator drv upload RPC loop ended");
        }
      }));

    let mut req = runner_cap.open_drv_upload_request();
    {
      let mut auth = req.get().init_auth();
      auth.set_name(self.evaluator_name.as_str());
      auth.set_auth_token(self.token.as_str());
      auth.set_proto_version(PROTO_VERSION);
    }
    let resp =
      rpc(CONNECT_TIMEOUT, "openDrvUpload", req.send().promise).await?;
    let reader = resp.get().context("openDrvUpload response")?;
    let session = reader.get_session().context("openDrvUpload session")?;
    self.cache_substituter =
      normalize_substituter_url(reader.get_cache_substituter()?.to_str()?);
    self.cache_known = true;

    let generation = self.next_gen;
    self.next_gen = self.next_gen.wrapping_add(1).max(1);
    tracing::info!(host = %self.endpoint.host, port = self.endpoint.port, generation, "opened evaluator drv-upload session");
    self.active = Some(ActiveSession {
      generation,
      session: session.clone(),
      disconnector,
      rpc_task,
    });
    Ok((generation, session))
  }

  #[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
  async fn disconnect(&mut self) {
    self.known_uploaded.clear();
    if let Some(active) = self.active.take() {
      let _ = tokio::time::timeout(DISCONNECT_GRACE, active.disconnector).await;
      drop(active.rpc_task);
    }
  }

  #[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
  async fn release_pins(&mut self, pins: &[UploadedPin], committed: bool) {
    let Some((generation, session)) = self
      .active
      .as_ref()
      .filter(|s| !s.rpc_task.is_finished())
      .map(|s| (s.generation, s.session.clone()))
    else {
      return;
    };
    for pin in pins {
      if pin.generation != generation || pin.pin_id.is_empty() {
        continue;
      }
      let mut req = session.release_pin_request();
      req.get().set_pin_id(pin.pin_id.as_str());
      req.get().set_committed(committed);
      match tokio::time::timeout(RELEASE_TIMEOUT, req.send().promise).await {
        Ok(Ok(_)) => {},
        Ok(Err(error)) => {
          tracing::warn!(pin_id = %pin.pin_id, committed, %error, "releasePin failed");
          if error.kind == capnp::ErrorKind::Disconnected {
            self.disconnect().await;
            return;
          }
        },
        Err(_) => {
          tracing::warn!(pin_id = %pin.pin_id, committed, "releasePin timed out");
          self.disconnect().await;
          return;
        },
      }
    }
  }
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn rpc_worker_loop(
  endpoint: RpcEndpoint,
  evaluator_name: String,
  token: String,
  mut cmd_rx: mpsc::Receiver<UploaderCmd>,
  mut release_rx: mpsc::UnboundedReceiver<(Vec<UploadedPin>, bool)>,
) {
  let mut state = SessionState {
    endpoint,
    evaluator_name,
    token,
    cache_known: false,
    cache_substituter: None,
    active: None,
    next_gen: 1,
    known_uploaded: HashSet::new(),
    nar_buf: vec![0u8; NAR_PIPE_BYTES],
  };

  loop {
    tokio::select! {
      biased;
      Some((pins, committed)) = release_rx.recv() => {
        state.release_pins(&pins, committed).await;
      },
      cmd = cmd_rx.recv() => {
        let Some(cmd) = cmd else { break };
        match cmd {
          UploaderCmd::CacheSubstituter(reply) => {
            if !state.cache_known
              && let Err(e) = state.ensure_session().await
            {
              tracing::warn!(error = %format_args!("{e:#}"), "failed to query runner cache_substituter");
            }
            let _ = reply.send(state.cache_substituter.clone());
          },
          UploaderCmd::UploadAndPin { drv_paths, cancel, reply } => {
            let res = upload_with_retries(&mut state, &drv_paths, &cancel).await;
            if let Err(Ok(Some(orphaned))) = reply.send(res) {
              state.release_pins(&orphaned, false).await;
            }
          },
        }
      },
    }
  }

  while let Ok((pins, committed)) = release_rx.try_recv() {
    state.release_pins(&pins, committed).await;
  }
  state.disconnect().await;
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn upload_with_retries(
  state: &mut SessionState,
  drv_paths: &[String],
  cancel: &CancellationToken,
) -> misstep::Result<Option<Vec<UploadedPin>>> {
  let mut backoff = Duration::from_millis(250);
  for attempt in 1..=MAX_UPLOAD_ATTEMPTS {
    if cancel.is_cancelled() {
      return Ok(None);
    }
    let mut pins = Vec::new();
    let step: misstep::Result<Option<()>> = async {
      let (generation, session) = state.ensure_session().await?;
      let mut local = DaemonProcess::local()
        .await
        .context("connect local nix-daemon")?;
      for chunk in drv_paths.chunks(limits::MAX_DRV_PIN_ROOTS as usize) {
        if cancel.is_cancelled() {
          return Ok(None);
        }
        let Some(pin) = upload_chunk(
          &session,
          generation,
          &mut local,
          &mut state.nar_buf,
          &mut state.known_uploaded,
          chunk,
          cancel,
        )
        .await?
        else {
          return Ok(None);
        };
        pins.push(pin);
      }
      Ok(Some(()))
    }
    .await;

    match step {
      Ok(Some(())) => return Ok(Some(pins)),
      Ok(None) => {
        state.release_pins(&pins, false).await;
        state.disconnect().await;
        return Ok(None);
      },
      Err(error) => {
        state.release_pins(&pins, false).await;
        state.disconnect().await;
        if cancel.is_cancelled() {
          return Ok(None);
        }
        if attempt == MAX_UPLOAD_ATTEMPTS {
          return Err(error);
        }
        tracing::warn!(attempt, error = %format_args!("{error:#}"), "drv closure upload failed, retrying");
        tokio::select! {
          () = cancel.cancelled() => return Ok(None),
          () = tokio::time::sleep(backoff) => {},
        }
        backoff *= 4;
      },
    }
  }
  bail!("drv closure upload exhausted retries")
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn upload_chunk(
  session: &evaluator_session::Client,
  generation: u64,
  local: &mut DaemonProcess,
  nar_buf: &mut [u8],
  known_uploaded: &mut HashSet<String>,
  drv_paths: &[String],
  cancel: &CancellationToken,
) -> misstep::Result<Option<UploadedPin>> {
  let (mut walk, mut missing) = loop {
    let walk = collect_closure_topo(
      async |p| {
        local
          .query_path_info(p)
          .await
          .with_context(|| format!("query_path_info {p}"))
          .erase()
      },
      drv_paths,
      known_uploaded,
    )
    .await?;
    if cancel.is_cancelled() {
      return Ok(None);
    }
    let missing = query_missing(session, &walk).await?;
    if !known_uploaded.is_empty()
      && walk.boundary.iter().any(|p| missing.contains(p))
    {
      known_uploaded.clear();
      continue;
    }
    break (walk, missing);
  };

  for (path, info) in &walk.ordered {
    if cancel.is_cancelled() {
      return Ok(None);
    }
    if missing.remove(path) {
      upload_one_path(session, local, nar_buf, path, info).await?;
    }
  }
  if cancel.is_cancelled() {
    return Ok(None);
  }

  let mut req = session.pin_roots_request();
  {
    let mut list = req.get().init_drv_paths(drv_paths.len() as u32);
    for (idx, path) in drv_paths.iter().enumerate() {
      list.set(idx as u32, path.as_str());
    }
  }
  let pin_id = rpc(RPC_CALL_TIMEOUT, "pinRoots", req.send().promise)
    .await?
    .get()?
    .get_pin_id()?
    .to_str()?
    .to_owned();

  if known_uploaded.len().saturating_add(walk.ordered.len())
    > MAX_KNOWN_UPLOADED
  {
    known_uploaded.clear();
  }
  known_uploaded.extend(walk.ordered.drain(..).map(|(p, _)| p));
  Ok(Some(UploadedPin { generation, pin_id }))
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn query_missing(
  session: &evaluator_session::Client,
  walk: &ClosureWalk,
) -> misstep::Result<HashSet<String>> {
  let all = walk
    .ordered
    .iter()
    .map(|(p, _)| p.as_str())
    .chain(walk.boundary.iter().map(String::as_str))
    .collect::<Vec<&str>>();
  let mut missing = HashSet::new();
  for chunk in all.chunks(limits::MAX_CLOSURE_PATHS as usize) {
    let mut req = session.missing_request();
    {
      let mut list = req.get().init_paths(chunk.len() as u32);
      for (idx, path) in chunk.iter().enumerate() {
        list.set(idx as u32, *path);
      }
    }
    let resp = rpc(RPC_CALL_TIMEOUT, "missing", req.send().promise).await?;
    for item in resp.get()?.get_missing()? {
      missing.insert(item?.to_str()?.to_owned());
    }
  }
  Ok(missing)
}

#[expect(clippy::future_not_send, reason = "capnp-rpc runs on LocalSet")]
async fn upload_one_path(
  session: &evaluator_session::Client,
  local: &mut DaemonProcess,
  nar_buf: &mut [u8],
  path: &str,
  info: &PathInfo,
) -> misstep::Result<()> {
  let ca = info
    .ca
    .as_deref()
    .ok_or_else(|| report!("cannot upload non-CA store path {path}"))?;
  let mut req = session.begin_path_request();
  {
    let mut h = req.get().init_info();
    h.set_store_path(path);
    h.set_nar_hash(info.nar_hash.as_str());
    h.set_nar_size(info.nar_size);
    h.set_ca(ca);
    let mut refs = h.reborrow().init_references(info.references.len() as u32);
    for (idx, r) in info.references.iter().enumerate() {
      refs.set(idx as u32, r.as_str());
    }
  }
  if rpc(
    RPC_CALL_TIMEOUT,
    &format!("beginPath {path}"),
    req.send().promise,
  )
  .await?
  .get()?
  .get_skip()
  {
    return Ok(());
  }

  let (mut writer, mut reader) = duplex(NAR_PIPE_BYTES);
  let (read_res, write_res) = tokio::join!(
    async {
      let res = local.nar_from_path(path, &mut writer).await;
      let _ = writer.shutdown().await;
      drop(writer);
      res
    },
    async {
      let mut total = 0u64;
      let res: misstep::Result<u64> = loop {
        let n = match reader.read(nar_buf).await {
          Ok(0) => break Ok(total),
          Ok(n) => n,
          Err(e) => break Err(e).context("read NAR pipe").erase(),
        };
        total = total.saturating_add(n as u64);
        let limit = if total >= info.nar_size {
          RPC_CALL_TIMEOUT
        } else {
          CHUNK_TIMEOUT
        };
        let mut req = session.write_chunk_request();
        req.get().set_chunk(&nar_buf[..n]);
        if let Err(e) =
          rpc(limit, &format!("writeChunk {path}"), req.send().promise).await
        {
          break Err(e);
        }
      };
      drop(reader);
      res
    },
  );
  // Check write_res first: dropping `reader` after an RPC error turns
  // `nar_from_path` into BrokenPipe, which would mask the RPC error.
  let written = write_res?;
  read_res.with_context(|| format!("stream NAR for {path}"))?;
  if written != info.nar_size {
    bail!(
      "NAR stream for {path} ended at {written} bytes, expected {}",
      info.nar_size
    );
  }
  Ok(())
}

struct ClosureWalk {
  ordered:  Vec<(String, PathInfo)>,
  boundary: Vec<String>,
}

/// Collect the dependency closure of `roots` in topological order, skipping
/// `skip` subtrees while recording their roots in `boundary` so `missing()`
/// detects runner GC eviction.
async fn collect_closure_topo(
  mut query: impl AsyncFnMut(&str) -> misstep::Result<Option<PathInfo>>,
  roots: &[String],
  skip: &HashSet<String>,
) -> misstep::Result<ClosureWalk> {
  let mut seen = HashSet::new();
  let mut ordered = Vec::new();
  let mut boundary = Vec::new();
  let mut boundary_seen = HashSet::new();
  let mut stack: Vec<(String, Option<PathInfo>)> = Vec::new();

  for root in roots {
    if skip.contains(root) {
      if boundary_seen.insert(root.clone()) {
        boundary.push(root.clone());
      }
      continue;
    }
    if !seen.contains(root) {
      stack.push((root.clone(), None));
    }
    while let Some((path, pending)) = stack.pop() {
      if let Some(info) = pending {
        ordered.push((path, info));
        continue;
      }
      if !seen.insert(path.clone()) {
        continue;
      }
      let info = query(&path)
        .await?
        .ok_or_else(|| report!("local store path missing: {path}"))?;
      let refs = info.references.clone();
      stack.push((path.clone(), Some(info)));
      for reference in refs {
        if reference == path {
          continue;
        }
        if skip.contains(&reference) {
          if boundary_seen.insert(reference.clone()) {
            boundary.push(reference);
          }
        } else if !seen.contains(&reference) {
          stack.push((reference, None));
        }
      }
    }
  }
  Ok(ClosureWalk { ordered, boundary })
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "fine in tests")]
mod tests {
  use std::collections::{HashMap, HashSet};

  use super::{PathInfo, collect_closure_topo};

  fn info(refs: &[&str]) -> PathInfo {
    PathInfo {
      deriver:    None,
      nar_hash:   "sha256:0".to_owned(),
      references: refs.iter().map(|s| (*s).to_owned()).collect(),
      nar_size:   64,
      signatures: Vec::new(),
      ca:         None,
    }
  }

  #[tokio::test]
  async fn closure_topo_orders_deps_handles_self_ref_and_prunes_skip() {
    let graph = HashMap::from([
      ("A".to_owned(), info(&["B", "C"])),
      ("B".to_owned(), info(&["D", "E"])),
      ("C".to_owned(), info(&["D"])),
      ("D".to_owned(), info(&["D"])),
      ("E".to_owned(), info(&[])),
    ]);
    let walk = collect_closure_topo(
      async |p| Ok(graph.get(p).cloned()),
      &["A".to_owned()],
      &HashSet::new(),
    )
    .await
    .unwrap();
    let order = walk
      .ordered
      .iter()
      .map(|(p, _)| p.as_str())
      .collect::<Vec<&str>>();
    let pos = |n: &str| order.iter().position(|&p| p == n).unwrap();
    assert_eq!(order.len(), 5);
    assert!(
      pos("D") < pos("B")
        && pos("E") < pos("B")
        && pos("D") < pos("C")
        && pos("B") < pos("A")
        && pos("C") < pos("A")
    );

    let mut queried = Vec::new();
    let skip = HashSet::from(["B".to_owned()]);
    let pruned = collect_closure_topo(
      async |p| {
        queried.push(p.to_owned());
        Ok(graph.get(p).cloned())
      },
      &["A".to_owned()],
      &skip,
    )
    .await
    .unwrap();
    assert_eq!(pruned.boundary, vec!["B".to_owned()]);
    assert_eq!(
      pruned
        .ordered
        .iter()
        .map(|(p, _)| p.as_str())
        .collect::<Vec<&str>>(),
      vec!["D", "C", "A"]
    );
    assert!(!queried.iter().any(|p| p == "B" || p == "E"));
  }
}
