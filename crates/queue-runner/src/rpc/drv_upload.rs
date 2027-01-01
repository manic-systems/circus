//! Remote evaluator derivation-closure upload session and GC-root handoff.

use std::{
  cell::{Cell, RefCell},
  collections::{HashMap, HashSet},
  io::ErrorKind,
  path::{Path, PathBuf},
  rc::Rc,
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  time::{Duration, Instant},
};

use capnp::capability::Promise;
use circus_logs::ErrorChain;
use circus_nix::{StorePath, base32::decode_sha256, daemon::DaemonProcess};
use circus_proto::{evaluator_session, limits, store_path_info};
use parking_lot::Mutex;
use tokio::{
  io::{AsyncWriteExt as _, DuplexStream, duplex},
  sync::{OwnedSemaphorePermit, Semaphore},
  time::Instant as TokioInstant,
};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};
use uuid::Uuid;

const MAX_CONCURRENT_BATCHES: usize = 4;
const NAR_PIPE_BYTES: usize = 256 << 10;
const DEFAULT_PIN_TTL: Duration = Duration::from_mins(15);
const BATCH_IDLE_TIMEOUT: Duration = Duration::from_mins(2);

/// Tracks uploaded derivation roots between `pinRoots` and `tx.commit()`.
/// Lock order is always `fs_lock` -> `state`, so `LocalSet` handlers never
/// block on filesystem syscalls.
pub struct InflightDrvRoots {
  ttl:     Duration,
  fs_lock: Mutex<()>,
  state:   Mutex<InflightState>,
}

#[derive(Default)]
struct InflightState {
  active:   HashMap<Uuid, (Vec<String>, Instant)>,
  released: HashMap<String, Instant>,
}

impl Default for InflightDrvRoots {
  fn default() -> Self {
    Self::with_ttl(DEFAULT_PIN_TTL)
  }
}

impl InflightDrvRoots {
  #[must_use]
  pub fn with_ttl(ttl: Duration) -> Self {
    Self {
      ttl,
      fs_lock: Mutex::new(()),
      state: Mutex::new(InflightState::default()),
    }
  }

  /// Create symlinks in `roots_dir` and register `pin_id` under `fs_lock`.
  ///
  /// # Errors
  ///
  /// Returns an error if a path is invalid or symlink creation fails.
  pub fn pin_and_symlink(
    &self,
    roots_dir: &Path,
    store_dir: &Path,
    paths: Vec<String>,
    pin_id: Uuid,
    aborted: Option<&AtomicBool>,
  ) -> std::io::Result<()> {
    let store = store_dir.to_string_lossy();
    for drv in &paths {
      if !StorePath::is_valid(drv, &store) {
        return Err(std::io::Error::new(
          ErrorKind::InvalidInput,
          format!("invalid store path: {drv}"),
        ));
      }
    }
    if aborted.is_some_and(|f| f.load(Ordering::Acquire)) {
      return Ok(());
    }

    let _fs = self.fs_lock.lock();
    std::fs::create_dir_all(roots_dir)?;
    for drv in &paths {
      let Some(name) = Path::new(drv).file_name() else {
        continue;
      };
      let link = roots_dir.join(name);
      if link.symlink_metadata().is_ok() {
        continue;
      }
      #[cfg(unix)]
      match std::os::unix::fs::symlink(drv, &link) {
        Ok(()) => {},
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {},
        Err(e) => return Err(e),
      }
    }

    let now = Instant::now();
    {
      let mut state = self.state.lock();
      if aborted.is_some_and(|f| f.load(Ordering::Acquire)) {
        return Ok(());
      }
      purge_expired(&mut state, now, self.ttl);
      state.active.insert(pin_id, (paths, now + self.ttl));
    }
    Ok(())
  }

  pub fn refresh_pins(&self, pin_ids: &[Uuid]) {
    if pin_ids.is_empty() {
      return;
    }
    let now = Instant::now();
    let mut state = self.state.lock();
    purge_expired(&mut state, now, self.ttl);
    for id in pin_ids {
      if let Some((_, exp)) = state.active.get_mut(id) {
        *exp = now + self.ttl;
      }
    }
  }

  /// Release `pin_ids`, returning `true` if any were active. When
  /// `keep_handoff` is true, paths keep a release timestamp so an already
  /// started reconciliation whose DB query ran earlier still preserves them.
  pub fn release_all(
    &self,
    pin_ids: impl IntoIterator<Item = Uuid>,
    keep_handoff: bool,
  ) -> bool {
    let now = Instant::now();
    let mut state = self.state.lock();
    let mut removed = false;
    for id in pin_ids {
      let Some((paths, _)) = state.active.remove(&id) else {
        continue;
      };
      removed = true;
      if keep_handoff {
        for path in paths {
          state
            .released
            .entry(path)
            .and_modify(|ts| *ts = (*ts).max(now))
            .or_insert(now);
        }
      }
    }
    removed
  }

  /// Merge in-flight and recently committed pins into `active_drvs` and
  /// reconcile `roots_dir` under `fs_lock`.
  ///
  /// # Errors
  ///
  /// Returns an error if `roots_dir` cannot be created or read.
  pub fn reconcile_with(
    &self,
    roots_dir: &Path,
    store_dir: &Path,
    query_started: Instant,
    active_drvs: &mut HashSet<String>,
  ) -> std::io::Result<(u64, u64)> {
    let _fs = self.fs_lock.lock();
    {
      let now = Instant::now();
      let mut state = self.state.lock();
      purge_expired(&mut state, now, self.ttl);
      for (paths, _) in state.active.values() {
        active_drvs.extend(paths.iter().cloned());
      }
      for (path, ts) in &state.released {
        if *ts >= query_started {
          active_drvs.insert(path.clone());
        }
      }
      state.released.retain(|_, ts| *ts >= query_started);
    }
    circus_common::gc_roots::reconcile_drv_roots(
      roots_dir,
      store_dir,
      active_drvs,
    )
  }
}

fn purge_expired(s: &mut InflightState, now: Instant, ttl: Duration) {
  s.active.retain(|_, (_, exp)| *exp > now);
  s.released
    .retain(|_, ts| now.saturating_duration_since(*ts) < ttl);
}

pub struct DrvUploadContext {
  batch_permits:  Arc<Semaphore>,
  inflight_roots: Arc<InflightDrvRoots>,
  drv_roots_dir:  PathBuf,
  store_dir:      PathBuf,
}

impl DrvUploadContext {
  #[must_use]
  pub fn new(
    inflight_roots: Arc<InflightDrvRoots>,
    drv_roots_dir: PathBuf,
    store_dir: PathBuf,
  ) -> Self {
    Self {
      batch_permits: Arc::new(Semaphore::new(MAX_CONCURRENT_BATCHES)),
      inflight_roots,
      drv_roots_dir,
      store_dir,
    }
  }
}

struct ActiveStream {
  writer:   DuplexStream,
  expected: u64,
  written:  u64,
  task:     AbortOnDropHandle<Result<DaemonProcess, String>>,
}

struct BatchInner {
  _permit:     OwnedSemaphorePermit,
  batch_bytes: u64,
  daemon:      Option<DaemonProcess>,
  stream:      Option<ActiveStream>,
}

enum BatchSlot {
  Idle,
  Busy,
  Open(Box<BatchInner>),
}

/// Resets `BatchSlot::Busy` back to `Idle` if an RPC errors or is cancelled.
struct BusyGuard<'a> {
  slot:  &'a RefCell<BatchSlot>,
  armed: bool,
}

impl Drop for BusyGuard<'_> {
  fn drop(&mut self) {
    if self.armed {
      *self.slot.borrow_mut() = BatchSlot::Idle;
    }
  }
}

/// Releases an in-flight pin if `pin_roots` is cancelled during
/// `spawn_blocking`.
struct CancelPin {
  aborted:  Arc<AtomicBool>,
  inflight: Arc<InflightDrvRoots>,
  pin_id:   Uuid,
  armed:    bool,
}

impl Drop for CancelPin {
  fn drop(&mut self) {
    if self.armed {
      self.aborted.store(true, Ordering::Release);
      self.inflight.release_all([self.pin_id], false);
    }
  }
}

pub struct EvaluatorSessionImpl {
  name:      String,
  store_dir: String,
  ctx:       Arc<DrvUploadContext>,
  closed:    CancellationToken,
  pins:      RefCell<HashSet<Uuid>>,
  slot:      Rc<RefCell<BatchSlot>>,
  deadline:  Rc<Cell<TokioInstant>>,
  _watchdog: AbortOnDropHandle<()>,
}

impl Drop for EvaluatorSessionImpl {
  fn drop(&mut self) {
    let dangling = self.pins.borrow_mut().drain().collect::<Vec<Uuid>>();
    if !dangling.is_empty() {
      tracing::debug!(evaluator = %self.name, count = dangling.len(), "releasing dangling drv pins");
      self.ctx.inflight_roots.release_all(dangling, true);
    }
  }
}

fn capnp_err(msg: impl Into<String>) -> capnp::Error {
  capnp::Error::failed(msg.into())
}

async fn with_timeout<T>(
  label: &str,
  fut: impl std::future::Future<Output = T>,
) -> Result<T, capnp::Error> {
  tokio::time::timeout(BATCH_IDLE_TIMEOUT, fut)
    .await
    .map_err(|_| capnp_err(format!("{label} timed out")))
}

async fn root_and_query_valid(
  daemon: &mut DaemonProcess,
  paths: &[String],
) -> Result<HashSet<String>, capnp::Error> {
  for path in paths {
    with_timeout("add temp root", daemon.add_temp_root(path))
      .await?
      .map_err(|e| {
        capnp_err(format!("temp root {path}: {}", ErrorChain(&e)))
      })?;
  }
  let valid =
    with_timeout("query valid paths", daemon.query_valid_paths(paths))
      .await?
      .map_err(|e| {
        capnp_err(format!("query valid paths: {}", ErrorChain(&e)))
      })?;
  Ok(valid.into_iter().collect::<HashSet<String>>())
}

impl EvaluatorSessionImpl {
  #[must_use]
  pub fn new(
    name: String,
    ctx: Arc<DrvUploadContext>,
    closed: CancellationToken,
  ) -> Self {
    let store_dir = ctx.store_dir.to_string_lossy().into_owned();
    let slot = Rc::new(RefCell::new(BatchSlot::Idle));
    let deadline = Rc::new(Cell::new(TokioInstant::now() + BATCH_IDLE_TIMEOUT));
    let weak = Rc::downgrade(&slot);
    let wd = Rc::clone(&deadline);
    let wd_closed = closed.clone();
    let wd_name = name.clone();
    let watchdog = AbortOnDropHandle::new(tokio::task::spawn_local(
      async move {
        loop {
          tokio::select! {
            () = wd_closed.cancelled() => {
              if let Some(s) = weak.upgrade() {
                let mut slot = s.borrow_mut();
                if matches!(*slot, BatchSlot::Open(_)) {
                  *slot = BatchSlot::Idle;
                }
              }
              return;
            },
            () = tokio::time::sleep_until(wd.get()) => {
              if TokioInstant::now() < wd.get() { continue; }
              let Some(s) = weak.upgrade() else { return; };
              let closed = {
                let mut slot = s.borrow_mut();
                if matches!(*slot, BatchSlot::Open(_)) {
                  *slot = BatchSlot::Idle;
                  true
                } else {
                  false
                }
              };
              if closed {
                tracing::warn!(evaluator = %wd_name, "closed idle drv upload batch");
              }
              wd.set(TokioInstant::now() + BATCH_IDLE_TIMEOUT);
            },
          }
        }
      },
    ));
    Self {
      name,
      store_dir,
      ctx,
      closed,
      pins: RefCell::new(HashSet::new()),
      slot,
      deadline,
      _watchdog: watchdog,
    }
  }

  fn refresh_pins(&self) {
    let live = self.pins.borrow().iter().copied().collect::<Vec<Uuid>>();
    self.ctx.inflight_roots.refresh_pins(&live);
  }

  #[expect(clippy::future_not_send, reason = "capnp LocalSet handler")]
  async fn take_or_open(
    &self,
  ) -> Result<(Box<BatchInner>, BusyGuard<'_>), capnp::Error> {
    let existing = {
      let mut slot = self.slot.borrow_mut();
      match std::mem::replace(&mut *slot, BatchSlot::Busy) {
        BatchSlot::Busy => {
          *slot = BatchSlot::Busy;
          return Err(capnp_err("concurrent RPC on evaluator session"));
        },
        BatchSlot::Open(inner) => Some(inner),
        BatchSlot::Idle => None,
      }
    };
    let guard = BusyGuard {
      slot:  &self.slot,
      armed: true,
    };
    self.deadline.set(TokioInstant::now() + BATCH_IDLE_TIMEOUT);
    if let Some(inner) = existing {
      return Ok((inner, guard));
    }
    drop(existing);
    self.refresh_pins();
    let permit = tokio::select! {
      p = Arc::clone(&self.ctx.batch_permits).acquire_owned() => {
        p.map_err(|_| capnp_err("drv upload semaphore closed"))?
      },
      () = self.closed.cancelled() => return Err(capnp_err("session closed")),
    };
    let daemon = tokio::select! {
      r = with_timeout("connect local nix-daemon", DaemonProcess::local()) => {
        r?.map_err(|e| capnp_err(format!("nix-daemon: {}", ErrorChain(&e))))?
      },
      () = self.closed.cancelled() => return Err(capnp_err("session closed")),
    };
    Ok((
      Box::new(BatchInner {
        _permit:     permit,
        batch_bytes: 0,
        daemon:      Some(daemon),
        stream:      None,
      }),
      guard,
    ))
  }

  fn finish(&self, mut guard: BusyGuard<'_>, inner: Box<BatchInner>) {
    guard.armed = false;
    self.deadline.set(TokioInstant::now() + BATCH_IDLE_TIMEOUT);
    *self.slot.borrow_mut() = BatchSlot::Open(inner);
  }

  #[expect(clippy::future_not_send, reason = "capnp LocalSet handler")]
  async fn handle_begin_path(
    &self,
    path: String,
    info: medium::PathInfo,
  ) -> Result<bool, capnp::Error> {
    let (mut inner, guard) = self.take_or_open().await?;
    let Some(mut daemon) = inner.daemon.take() else {
      return Err(capnp_err("another path upload is already in progress"));
    };
    let Some(next) = inner
      .batch_bytes
      .checked_add(info.nar_size)
      .filter(|&t| t <= limits::MAX_DRV_BATCH_TOTAL_BYTES)
    else {
      return Err(capnp_err("drv upload batch exceeds byte cap"));
    };
    if !root_and_query_valid(&mut daemon, std::slice::from_ref(&path))
      .await?
      .is_empty()
    {
      inner.daemon = Some(daemon);
      self.finish(guard, inner);
      return Ok(true);
    }

    let expected = info.nar_size;
    let (writer, mut reader) = duplex(NAR_PIPE_BYTES);
    let task = AbortOnDropHandle::new(tokio::task::spawn_local(async move {
      daemon
        .add_to_store_nar(&path, &info, &mut reader)
        .await
        .map_err(|e| format!("import {path}: {}", ErrorChain(&e)))?;
      Ok(daemon)
    }));
    inner.batch_bytes = next;
    inner.stream = Some(ActiveStream {
      writer,
      expected,
      written: 0,
      task,
    });
    self.finish(guard, inner);
    Ok(false)
  }

  #[expect(
    clippy::future_not_send,
    clippy::significant_drop_tightening,
    reason = "capnp LocalSet handler; inner and guard move into finish()"
  )]
  async fn handle_write_chunk(&self, chunk: &[u8]) -> Result<(), capnp::Error> {
    let mut inner = {
      let mut slot = self.slot.borrow_mut();
      match std::mem::replace(&mut *slot, BatchSlot::Busy) {
        BatchSlot::Open(inner) => inner,
        other => {
          *slot = other;
          return Err(capnp_err("writeChunk without an active path"));
        },
      }
    };
    let guard = BusyGuard {
      slot:  &self.slot,
      armed: true,
    };
    self.deadline.set(TokioInstant::now() + BATCH_IDLE_TIMEOUT);
    let Some(mut stream) = inner.stream.take() else {
      return Err(capnp_err("writeChunk without an active path"));
    };
    if chunk.is_empty() || chunk.len() > limits::MAX_NAR_CHUNK_BYTES {
      return Err(capnp_err(format!("invalid NAR chunk size {}", chunk.len())));
    }
    let next = stream
      .written
      .checked_add(chunk.len() as u64)
      .filter(|&t| t <= stream.expected)
      .ok_or_else(|| capnp_err("NAR stream exceeded declared nar_size"))?;

    if let Err(err) =
      with_timeout("write NAR chunk", stream.writer.write_all(chunk)).await?
    {
      drop(stream.writer);
      if let Ok(Ok(Err(e))) =
        tokio::time::timeout(Duration::from_secs(5), stream.task).await
      {
        return Err(capnp_err(e));
      }
      return Err(capnp_err(format!("write NAR chunk: {err}")));
    }
    if next < stream.expected {
      stream.written = next;
      inner.stream = Some(stream);
      self.finish(guard, inner);
      return Ok(());
    }

    let shutdown_err = with_timeout("close NAR pipe", stream.writer.shutdown())
      .await?
      .err();
    drop(stream.writer);
    let daemon = with_timeout("nix-daemon import", stream.task)
      .await?
      .map_err(|e| capnp_err(format!("import task failed: {e}")))?
      .map_err(capnp_err)?;
    if let Some(err) = shutdown_err {
      return Err(capnp_err(format!("close NAR pipe: {err}")));
    }
    inner.daemon = Some(daemon);
    self.finish(guard, inner);
    Ok(())
  }

  #[expect(clippy::future_not_send, reason = "capnp LocalSet handler")]
  async fn handle_pin_roots(
    &self,
    drv_paths: Vec<String>,
  ) -> Result<String, capnp::Error> {
    let (mut inner, _guard) = self.take_or_open().await?;
    let Some(mut daemon) = inner.daemon.take() else {
      return Err(capnp_err("cannot pinRoots during an active upload"));
    };
    if drv_paths.is_empty() {
      return Ok(String::new());
    }

    let mut seen = HashSet::with_capacity(drv_paths.len());
    let unique = drv_paths
      .into_iter()
      .filter(|p| seen.insert(p.clone()))
      .collect::<Vec<String>>();
    let valid = root_and_query_valid(&mut daemon, &unique).await?;
    if let Some(missing) = unique.iter().find(|p| !valid.contains(*p)) {
      return Err(capnp_err(format!("cannot pin missing drv: {missing}")));
    }
    self.refresh_pins();

    let pin_id = Uuid::new_v4();
    let aborted = Arc::new(AtomicBool::new(false));
    let mut cancel = CancelPin {
      aborted: Arc::clone(&aborted),
      inflight: Arc::clone(&self.ctx.inflight_roots),
      pin_id,
      armed: true,
    };
    let inflight = Arc::clone(&self.ctx.inflight_roots);
    let (roots_dir, store_dir) =
      (self.ctx.drv_roots_dir.clone(), self.ctx.store_dir.clone());
    tokio::task::spawn_blocking(move || {
      inflight.pin_and_symlink(
        &roots_dir,
        &store_dir,
        unique,
        pin_id,
        Some(&aborted),
      )
    })
    .await
    .map_err(|e| capnp_err(format!("pin drv GC roots task: {e}")))?
    .map_err(|e| capnp_err(format!("pin drv GC roots: {e}")))?;

    // Drop daemon and permit on return so temp roots do not linger past
    // pinRoots.
    drop(daemon);
    cancel.armed = false;
    self.pins.borrow_mut().insert(pin_id);
    Ok(pin_id.to_string())
  }
}

#[allow(refining_impl_trait_internal, refining_impl_trait_reachable)]
impl evaluator_session::Server for EvaluatorSessionImpl {
  fn missing(
    self: capnp::capability::Rc<Self>,
    params: evaluator_session::MissingParams,
    mut results: evaluator_session::MissingResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let paths = read_valid_store_paths(
        params.get()?.get_paths()?,
        &self.store_dir,
        limits::MAX_CLOSURE_PATHS,
        false,
      )?;
      let (mut inner, guard) = self.take_or_open().await?;
      let Some(daemon) = inner.daemon.as_mut() else {
        return Err(capnp_err("cannot query missing during an active upload"));
      };
      let missing = if paths.is_empty() {
        Vec::new()
      } else {
        let valid = root_and_query_valid(daemon, &paths).await?;
        paths
          .into_iter()
          .filter(|p| !valid.contains(p))
          .collect::<Vec<_>>()
      };
      self.finish(guard, inner);
      let mut out = results.get().init_missing(missing.len() as u32);
      for (idx, path) in missing.iter().enumerate() {
        out.set(idx as u32, path.as_str());
      }
      Ok(())
    })
  }

  fn begin_path(
    self: capnp::capability::Rc<Self>,
    params: evaluator_session::BeginPathParams,
    mut results: evaluator_session::BeginPathResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let (path, info) =
        parse_store_path_info(params.get()?.get_info()?, &self.store_dir)?;
      results
        .get()
        .set_skip(self.handle_begin_path(path, info).await?);
      Ok(())
    })
  }

  fn write_chunk(
    self: capnp::capability::Rc<Self>,
    params: evaluator_session::WriteChunkParams,
    _results: evaluator_session::WriteChunkResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      self.handle_write_chunk(params.get()?.get_chunk()?).await
    })
  }

  fn pin_roots(
    self: capnp::capability::Rc<Self>,
    params: evaluator_session::PinRootsParams,
    mut results: evaluator_session::PinRootsResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let drv_paths = read_valid_store_paths(
        params.get()?.get_drv_paths()?,
        &self.store_dir,
        limits::MAX_DRV_PIN_ROOTS,
        true,
      )?;
      let pin_id = self.handle_pin_roots(drv_paths).await?;
      results.get().set_pin_id(pin_id.as_str());
      Ok(())
    })
  }

  fn release_pin(
    self: capnp::capability::Rc<Self>,
    params: evaluator_session::ReleasePinParams,
    _results: evaluator_session::ReleasePinResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let pr = params.get()?;
      let pin_str = pr.get_pin_id()?.to_str()?;
      if pin_str.is_empty() {
        return Ok(());
      }
      let committed = pr.get_committed();
      let pin_id = Uuid::parse_str(pin_str)
        .map_err(|e| capnp_err(format!("bad pin_id: {e}")))?;
      // Only let a session release pins it created.
      if self.pins.borrow_mut().remove(&pin_id)
        && !self.ctx.inflight_roots.release_all([pin_id], committed)
        && committed
      {
        tracing::warn!(evaluator = %self.name, %pin_id, "committed expired drv pin");
      }
      Ok(())
    })
  }
}

fn read_valid_store_paths(
  list: capnp::text_list::Reader<'_>,
  store_dir: &str,
  max_items: u32,
  drv_only: bool,
) -> Result<Vec<String>, capnp::Error> {
  if list.len() > max_items {
    return Err(capnp_err(format!(
      "store path list exceeds cap {max_items}"
    )));
  }
  list
    .iter()
    .enumerate()
    .map(|(idx, item)| {
      let path = item?.to_str()?;
      if path.len() > limits::MAX_STORE_PATH_LEN
        || !StorePath::is_valid(path, store_dir)
      {
        return Err(capnp_err(format!(
          "paths[{idx}] is not a valid store path"
        )));
      }
      if drv_only && Path::new(path).extension().is_none_or(|ext| ext != "drv")
      {
        return Err(capnp_err(format!("pinRoots path must be a .drv: {path}")));
      }
      Ok(path.to_owned())
    })
    .collect()
}

fn parse_store_path_info(
  h: store_path_info::Reader<'_>,
  store_dir: &str,
) -> Result<(String, medium::PathInfo), capnp::Error> {
  let path = h.get_store_path()?.to_str()?;
  if path.len() > limits::MAX_STORE_PATH_LEN
    || !StorePath::is_valid(path, store_dir)
  {
    return Err(capnp_err(format!("invalid store_path: {path}")));
  }
  let nar_hash: [u8; 32] = h
    .get_nar_hash()?
    .to_str()?
    .strip_prefix("sha256:")
    .ok_or_else(|| capnp_err("nar_hash must start with sha256:"))
    .and_then(|s| {
      decode_sha256(s).map_err(|e| capnp_err(format!("bad nar_hash: {e}")))
    })?
    .try_into()
    .map_err(|_| capnp_err("nar_hash must decode to 32 bytes"))?;
  let nar_size = h.get_nar_size();
  if nar_size == 0 || nar_size > limits::MAX_DRV_PATH_NAR_BYTES {
    return Err(capnp_err(format!("invalid nar_size: {nar_size}")));
  }
  let references = read_valid_store_paths(
    h.get_references()?,
    store_dir,
    limits::MAX_CLOSURE_PATHS,
    false,
  )?;
  let ca = h.get_ca()?.to_str()?;
  if !(ca.starts_with("text:") || ca.starts_with("fixed:"))
    || ca.len() > limits::MAX_DRV_CA_LEN
    || !ca.bytes().all(|b| b.is_ascii_graphic())
  {
    return Err(capnp_err(format!(
      "evaluator upload requires text:/fixed: ca, got {ca:?}"
    )));
  }
  if ca.starts_with("text:") && references.iter().any(|r| r == path) {
    return Err(capnp_err(format!(
      "text: path cannot self-reference: {path}"
    )));
  }
  Ok((path.to_owned(), medium::PathInfo {
    deriver: None,
    nar_hash,
    references,
    registration_time: 0,
    nar_size,
    // nix-daemon verifies the upload solely via `ca`; never trust
    // sigs/ultimate.
    ultimate: false,
    sigs: Vec::new(),
    ca: Some(ca.to_owned()),
  }))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "fine in tests")]
mod tests {
  use super::*;

  #[test]
  fn inflight_roots_handoff_disconnect_and_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let (store, roots) = (tmp.path().join("store"), tmp.path().join("roots"));
    std::fs::create_dir(&store).unwrap();
    let drv = |n: &str| {
      format!(
        "{}/0c0b5wcc1mlhbzd4k5pwz0mwfnqklfyx-{n}.drv",
        store.display()
      )
    };
    let (d_commit, d_abort) = (drv("commit"), drv("abort"));
    let link = |p: &str| roots.join(Path::new(p).file_name().unwrap());
    let inflight = InflightDrvRoots::with_ttl(Duration::from_millis(120));
    let (p_commit, p_abort) = (Uuid::new_v4(), Uuid::new_v4());
    inflight
      .pin_and_symlink(&roots, &store, vec![d_commit.clone()], p_commit, None)
      .unwrap();
    inflight
      .pin_and_symlink(&roots, &store, vec![d_abort.clone()], p_abort, None)
      .unwrap();

    std::thread::sleep(Duration::from_millis(70));
    inflight.refresh_pins(&[p_commit, p_abort]);
    std::thread::sleep(Duration::from_millis(70));

    let q_before = Instant::now();
    std::thread::sleep(Duration::from_millis(5));
    assert!(inflight.release_all([p_commit], true));
    assert!(inflight.release_all([p_abort], false));

    inflight
      .reconcile_with(&roots, &store, q_before, &mut HashSet::new())
      .unwrap();
    assert!(link(&d_commit).symlink_metadata().is_ok());
    assert!(link(&d_abort).symlink_metadata().is_err());

    std::thread::sleep(Duration::from_millis(5));
    inflight
      .reconcile_with(&roots, &store, Instant::now(), &mut HashSet::new())
      .unwrap();
    assert!(link(&d_commit).symlink_metadata().is_err());
  }

  #[test]
  fn parse_store_path_info_enforces_ca_and_size() {
    let drv = "/nix/store/0c0b5wcc1mlhbzd4k5pwz0mwfnqklfyx-foo.drv";
    let dep = "/nix/store/1c0b5wcc1mlhbzd4k5pwz0mwfnqklfyx-bar.drv";
    let hash = "sha256:0000000000000000000000000000000000000000000000000000";
    let parse = |size: u64, ca: &str, refs: &[&str]| {
      let mut msg = capnp::message::Builder::new_default();
      let mut b = msg.init_root::<store_path_info::Builder<'_>>();
      b.set_store_path(drv);
      b.set_nar_hash(hash);
      b.set_nar_size(size);
      b.set_ca(ca);
      let mut r = b.reborrow().init_references(refs.len() as u32);
      for (i, p) in refs.iter().enumerate() {
        r.set(i as u32, p);
      }
      parse_store_path_info(b.into_reader(), "/nix/store")
    };

    let (p, info) = parse(42, "text:sha256:abc", &[dep]).unwrap();
    assert_eq!(p, drv);
    assert!(!info.ultimate && info.deriver.is_none() && info.sigs.is_empty());
    assert_eq!(info.ca.as_deref(), Some("text:sha256:abc"));
    assert!(parse(42, "fixed:r:sha256:abc", &[drv]).is_ok());

    for (size, ca, refs) in [
      (0, "text:sha256:abc", &[][..]),
      (42, "", &[]),
      (42, "bogus:sha256:abc", &[]),
      (42, "text:sha256:abc", &[drv]),
    ] {
      assert!(parse(size, ca, refs).is_err(), "accepted ({size}, {ca:?})");
    }
  }
}
