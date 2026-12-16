//! In-memory registry of connected agents.
//!
//! The pool is the runner's source of truth for "who can I send work to
//! right now". A row in `builder_sessions` survives across restarts, but a
//! cold row is not useful for dispatch: only a live entry here represents
//! an agent we can currently call.
//!
//! Cross-thread design: capnp-rpc capabilities are `!Send` (they're
//! `Rc`-backed). The scheduler runs on the multi-threaded runtime, the
//! RPC server runs in its own `LocalSet`. We bridge the two with a
//! per-agent `tokio::sync::mpsc` channel: the scheduler pushes a
//! [`DispatchCommand`], the per-connection task pops it off and invokes
//! the local `Builder` capability. The capability never leaves the
//! connection task.

use std::{
  collections::{HashMap, HashSet},
  sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
  },
  time::Instant,
};

use circus_common::models::builds_system;
use parking_lot::RwLock;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Upper bound on an agent's advertised `max_jobs`.
pub const MAX_AGENT_MAX_JOBS: u32 = 670;

/// Fired when an agent registers or frees a build slot.
pub static AGENT_CAPACITY_CHANGED: Notify = Notify::const_new();

/// One command queued from the scheduler to a connected agent.
pub struct DispatchCommand {
  pub build_id:         Uuid,
  /// Retry generation used to reject late results from an older assignment.
  pub attempt:          i32,
  pub drv_path:         String,
  pub is_fod:           bool,
  pub effect:           Option<EffectContext>,
  pub max_log_size:     u64,
  pub max_silent_time:  u32,
  pub build_timeout:    u32,
  pub extra_args:       Vec<String>,
  pub log_path:         std::path::PathBuf,
  pub upload:           AgentUpload,
  /// Signals the connection task to abort the assignment on drop.
  pub abort:            tokio::sync::oneshot::Receiver<()>,
  /// Keep the agent slot reservation with the command so failed handoff and
  /// connection-task cleanup use the same release path.
  pub reservation:     SlotGuard,
  /// Rebind a build the agent already runs instead of assigning a new one.
  pub adopt:           bool,
  /// Completion signal: the per-connection task sends the outcome here
  /// after the agent reports via `ResultSink`. Some scheduler errors are
  /// also surfaced here (queue full, connection closed mid-dispatch).
  pub completion:      tokio::sync::oneshot::Sender<DispatchResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectContext {
  pub project_id:        String,
  pub project_path:      String,
  pub owner:             String,
  pub repo:              String,
  pub branch:            String,
  pub tag:               String,
  pub is_default_branch: bool,
}

/// Where an agent puts a successful build's outputs.
#[derive(Debug, Clone)]
pub enum AgentUpload {
  /// Streamed back into the runner's store, which pushes them on with its
  /// own `nix copy` if a cache is configured.
  StreamBack,
  /// Each output's NAR goes straight to S3 through a URL the runner
  /// presigns.
  Presigned {
    compression:                String,
    fail_build_on_upload_error: bool,
  },
  /// `nix copy` into the runner's Nix store cache, after the runner signs
  /// the outputs for upload.
  NixStore {
    store_uri:                  String,
    fail_build_on_upload_error: bool,
    max_retries:                u32,
  },
}

impl AgentUpload {
  #[must_use]
  pub const fn fail_build_on_upload_error(&self) -> bool {
    match self {
      Self::StreamBack => false,
      Self::Presigned {
        fail_build_on_upload_error,
        ..
      }
      | Self::NixStore {
        fail_build_on_upload_error,
        ..
      } => *fail_build_on_upload_error,
    }
  }
}

#[derive(Debug)]
pub enum DispatchResult {
  Succeeded {
    error_message: Option<String>,
  },
  Failed(String),
  InfraFailed(String),
  /// The derivation failed in a way Nix expects a retry might fix.
  TransientFailed(String),
  TimedOut,
  Aborted,
  OomKilled(String),
  /// Agent connection dropped before the result arrived.
  Disconnected,
  Refused(String),
}

/// The metadata side of an agent. This is held in an [`AgentPool`] and shared
/// with the scheduler.
pub struct AgentMeta {
  pub machine_id:         Uuid,
  pub connection_id:      Uuid,
  pub name:               String,
  pub hostname:           String,
  pub systems:            Vec<String>,
  pub supported_features: Vec<String>,
  pub mandatory_features: Vec<String>,
  pub speed_factor:       f32,
  pub cpu_count:          u32,
  pub max_jobs:           u32,
  pub ephemeral:          bool,
  /// Agent opted in to running post-build effects.
  pub effects:            bool,
  pub auth_kind:          circus_common::models::AuthKind,
  pub oidc_repository:    Option<String>,
  pub oidc_subject:       Option<String>,

  current_jobs:      Arc<AtomicU32>,
  pub active_builds: RwLock<HashSet<Uuid>>,

  pub heartbeat:     RwLock<HeartbeatSnapshot>,
  pub registered_at: Instant,

  /// Hand-off into the connection task.
  pub tx:     mpsc::UnboundedSender<DispatchCommand>,
  /// Cancelled once this connection's RPC system has finished.
  pub closed: CancellationToken,
}

impl AgentMeta {
  fn same_identity(
    &self,
    auth_kind: circus_common::models::AuthKind,
    repository: Option<&str>,
    subject: Option<&str>,
  ) -> bool {
    self.auth_kind == auth_kind
      && self.oidc_repository.as_deref() == repository
      && self.oidc_subject.as_deref() == subject
  }

  /// Build agent metadata from registration data. `current_jobs` starts at
  /// zero and is thereafter mutated only via [`Self::try_acquire_slot`].
  #[must_use]
  #[expect(
    clippy::too_many_arguments,
    reason = "fields come straight from the agent's registration record"
  )]
  pub fn new(
    machine_id: Uuid,
    connection_id: Uuid,
    name: String,
    hostname: String,
    systems: Vec<String>,
    supported_features: Vec<String>,
    mandatory_features: Vec<String>,
    speed_factor: f32,
    cpu_count: u32,
    max_jobs: u32,
    ephemeral: bool,
    effects: bool,
    auth_kind: circus_common::models::AuthKind,
    oidc_repository: Option<String>,
    oidc_subject: Option<String>,
    tx: mpsc::UnboundedSender<DispatchCommand>,
    closed: CancellationToken,
  ) -> Self {
    Self {
      machine_id,
      connection_id,
      name,
      hostname,
      systems,
      supported_features,
      mandatory_features,
      speed_factor,
      cpu_count,
      max_jobs,
      ephemeral,
      effects,
      auth_kind,
      oidc_repository,
      oidc_subject,
      current_jobs: Arc::new(AtomicU32::new(0)),
      active_builds: RwLock::new(HashSet::new()),
      heartbeat: RwLock::new(HeartbeatSnapshot::default()),
      registered_at: Instant::now(),
      tx,
      closed,
    }
  }

  /// # Returns
  ///
  /// Returns [`None`] when the agent is already at
  /// [`max_jobs`][`Self::max_jobs`].
  ///
  /// The guard moves into [`DispatchCommand`], keeping the slot held until
  /// the send fails or the connection task finishes the build.
  #[must_use]
  pub fn try_acquire_slot(self: &Arc<Self>) -> Option<SlotGuard> {
    let mut cur = self.current_jobs.load(Ordering::Relaxed);
    loop {
      if cur >= self.max_jobs {
        return None;
      }
      match self.current_jobs.compare_exchange_weak(
        cur,
        cur + 1,
        Ordering::AcqRel,
        Ordering::Relaxed,
      ) {
        Ok(_) => {
          return Some(SlotGuard {
            meta: Arc::clone(self),
          });
        },
        Err(actual) => cur = actual,
      }
    }
  }

  #[must_use]
  pub fn current_snapshot(&self) -> AgentSnapshot {
    self.snapshot(self.current_jobs.load(Ordering::Relaxed))
  }

  #[must_use]
  pub fn snapshot(&self, current_jobs: u32) -> AgentSnapshot {
    let hb = *self.heartbeat.read();
    AgentSnapshot {
      machine_id: self.machine_id,
      name: self.name.clone(),
      systems: self.systems.clone(),
      supported_features: self.supported_features.clone(),
      mandatory_features: self.mandatory_features.clone(),
      speed_factor: self.speed_factor,
      cpu_count: self.cpu_count,
      max_jobs: self.max_jobs,
      current_jobs,
      ephemeral: self.ephemeral,
      effects: self.effects,
      auth_kind: self.auth_kind,
      oidc_repository: self.oidc_repository.clone(),
      oidc_subject: self.oidc_subject.clone(),
      heartbeat: hb,
    }
  }
}

/// Releases one agent build slot when dropped.
pub struct SlotGuard {
  meta: Arc<AgentMeta>,
}

impl Drop for SlotGuard {
  fn drop(&mut self) {
    self.meta.current_jobs.fetch_sub(1, Ordering::AcqRel);
    AGENT_CAPACITY_CHANGED.notify_waiters();
  }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct HeartbeatSnapshot {
  pub last_seen:     Option<Instant>,
  pub load1:         f32,
  pub load5:         f32,
  pub load15:        f32,
  pub cpu_psi_avg10: f32,
  pub mem_psi_avg10: f32,
  pub io_psi_avg10:  f32,
}

/// Cheap clone of the metadata for the scheduler; does not hold the
/// channel sender.
#[derive(Debug, Clone)]
pub struct AgentSnapshot {
  pub machine_id:         Uuid,
  pub name:               String,
  pub systems:            Vec<String>,
  pub supported_features: Vec<String>,
  pub mandatory_features: Vec<String>,
  pub speed_factor:       f32,
  pub cpu_count:          u32,
  pub max_jobs:           u32,
  pub current_jobs:       u32,
  pub ephemeral:          bool,
  pub effects:            bool,
  pub auth_kind:          circus_common::models::AuthKind,
  pub oidc_repository:    Option<String>,
  pub oidc_subject:       Option<String>,
  pub heartbeat:          HeartbeatSnapshot,
}

impl AgentSnapshot {
  #[must_use]
  pub fn supports_features(&self, required_features: &[String]) -> bool {
    required_features
      .iter()
      .all(|feature| self.supported_features.contains(feature))
      && self
        .mandatory_features
        .iter()
        .all(|feature| required_features.contains(feature))
  }

  #[must_use]
  pub fn contended_surplus(
    &self,
    required_features: &[String],
    demand: &HashSet<String>,
  ) -> usize {
    self
      .supported_features
      .iter()
      .filter(|feature| {
        demand.contains(*feature) && !required_features.contains(*feature)
      })
      .count()
  }

  #[must_use]
  pub fn requires_trusted_ref(&self) -> bool {
    self.auth_kind == circus_common::models::AuthKind::Oidc
  }
}

pub struct AgentPool {
  inner:       RwLock<HashMap<Uuid, Arc<AgentMeta>>>,
  /// Machines whose registration is between its checks and its insert.
  registering: parking_lot::Mutex<HashSet<Uuid>>,
  adoptions:   mpsc::UnboundedSender<Adoption>,
  adopted:     parking_lot::Mutex<Option<mpsc::UnboundedReceiver<Adoption>>>,
}

impl Default for AgentPool {
  fn default() -> Self {
    let (adoptions, adopted) = mpsc::unbounded_channel();
    Self {
      inner: RwLock::default(),
      registering: parking_lot::Mutex::default(),
      adoptions,
      adopted: parking_lot::Mutex::new(Some(adopted)),
    }
  }
}

/// A build a reconnecting agent still runs from before the runner restarted,
/// handed from the RPC thread to the worker pool to see through.
pub struct Adoption {
  pub build_id: Uuid,
  pub meta:     Arc<AgentMeta>,
  pub slot:     SlotGuard,
  /// `false` when the database no longer holds the build as running on this
  /// agent, so the RPC side aborts it.
  pub reply:    tokio::sync::oneshot::Sender<bool>,
}

// Hand-rolled to avoid requiring Debug on AgentMeta's mpsc sender.
// Renders only the count and known machine_ids.
impl std::fmt::Debug for AgentPool {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    // `reserve` takes `registering` before `inner`, so take them in that order.
    let registering = self.registering.lock().len();
    let g = self.inner.read();
    f.debug_struct("AgentPool")
      .field("len", &g.len())
      .field("machine_ids", &g.keys().collect::<Vec<_>>())
      .field("registering", &registering)
      .finish_non_exhaustive()
  }
}

/// Backwards-compatibility alias: `AgentHandle` was the original name
/// when the pool held the capability directly. The metadata struct now
/// fills the same role from the scheduler's point of view.
pub type AgentHandle = AgentMeta;

#[derive(Debug, PartialEq, Eq)]
pub enum ReserveError {
  /// A live session holds this machine ID under another identity.
  IdentityTaken,
  /// Another registration for this machine ID has not finished.
  InProgress,
}

/// Holds a machine ID from the identity check until its session is live, so
/// a concurrent registration cannot commit session metadata in between.
/// Dropping it without [`Reservation::insert`] releases the machine ID.
pub struct Reservation<'pool> {
  pool:       &'pool AgentPool,
  machine_id: Uuid,
}

impl Reservation<'_> {
  /// Publish the session, returning the live one it replaced.
  #[must_use]
  pub fn insert(self, meta: Arc<AgentMeta>) -> Option<Arc<AgentMeta>> {
    let previous = self.pool.inner.write().insert(self.machine_id, meta);
    AGENT_CAPACITY_CHANGED.notify_waiters();
    previous
  }
}

impl Drop for Reservation<'_> {
  fn drop(&mut self) {
    self.pool.registering.lock().remove(&self.machine_id);
  }
}

impl AgentPool {
  #[must_use]
  pub fn new() -> Arc<Self> {
    Arc::new(Self::default())
  }

  /// Queue a reattached build for the worker pool.
  ///
  /// # Errors
  ///
  /// Hands the adoption back once the worker pool stopped listening, during
  /// shutdown.
  pub fn adopt(&self, adoption: Adoption) -> Result<(), Adoption> {
    self.adoptions.send(adoption).map_err(|e| e.0)
  }

  /// The worker pool's end of [`Self::adopt`]. `None` after the first call.
  pub fn take_adoptions(&self) -> Option<mpsc::UnboundedReceiver<Adoption>> {
    self.adopted.lock().take()
  }

  /// Reserve `machine_id` for a registration authenticated as the given
  /// identity. A live session may only be replaced by the same identity.
  ///
  /// # Errors
  ///
  /// Returns [`ReserveError`] when another identity holds the machine ID or
  /// another registration for it is still running.
  pub fn reserve(
    &self,
    machine_id: Uuid,
    auth_kind: circus_common::models::AuthKind,
    repository: Option<&str>,
    subject: Option<&str>,
  ) -> Result<Reservation<'_>, ReserveError> {
    let mut registering = self.registering.lock();

    if registering.contains(&machine_id) {
      return Err(ReserveError::InProgress);
    }
    if self
      .inner
      .read()
      .get(&machine_id)
      .is_some_and(|live| !live.same_identity(auth_kind, repository, subject))
    {
      return Err(ReserveError::IdentityTaken);
    }

    registering.insert(machine_id);
    drop(registering);
    Ok(Reservation {
      pool: self,
      machine_id,
    })
  }

  pub fn remove(&self, machine_id: &Uuid) -> Option<Arc<AgentMeta>> {
    self.inner.write().remove(machine_id)
  }

  pub fn remove_if_connection(
    &self,
    machine_id: &Uuid,
    connection_id: Uuid,
  ) -> Option<Arc<AgentMeta>> {
    let mut guard = self.inner.write();
    if guard
      .get(machine_id)
      .is_some_and(|meta| meta.connection_id == connection_id)
    {
      guard.remove(machine_id)
    } else {
      None
    }
  }

  #[must_use]
  pub fn get(&self, machine_id: &Uuid) -> Option<Arc<AgentMeta>> {
    self.inner.read().get(machine_id).map(Arc::clone)
  }

  /// Agents that advertise the given system and have a free slot. Used
  /// by the scheduler; ordering and PSI gating are applied by the caller.
  #[must_use]
  pub fn candidates_for(
    &self,
    system: &str,
  ) -> Vec<(Arc<AgentMeta>, AgentSnapshot)> {
    let candidates: Vec<Arc<AgentMeta>> = {
      let guard = self.inner.read();
      guard
        .values()
        .filter(|m| {
          builds_system(&m.systems, system)
            && m.current_jobs.load(Ordering::Relaxed) < m.max_jobs
        })
        .map(Arc::clone)
        .collect()
    };
    candidates
      .into_iter()
      .map(|m| {
        let cur = m.current_jobs.load(Ordering::Relaxed);
        let snap = m.snapshot(cur);
        (m, snap)
      })
      .collect()
  }

  #[must_use]
  pub fn snapshot_all(&self) -> Vec<AgentSnapshot> {
    self
      .inner
      .read()
      .values()
      .map(|m| m.snapshot(m.current_jobs.load(Ordering::Relaxed)))
      .collect()
  }

  #[must_use]
  pub fn active_build_ids(&self) -> Vec<Uuid> {
    self
      .inner
      .read()
      .values()
      .flat_map(|meta| {
        meta
          .active_builds
          .read()
          .iter()
          .copied()
          .collect::<Vec<_>>()
      })
      .collect()
  }

  /// Free build slots across connected agents. The scheduler uses this as the
  /// per-cycle cap when fetching pending builds.
  #[must_use]
  pub fn total_free_slots(&self) -> u32 {
    self
      .inner
      .read()
      .values()
      .map(|m| {
        m.max_jobs
          .saturating_sub(m.current_jobs.load(Ordering::Relaxed))
      })
      .fold(0u32, u32::saturating_add)
  }

  /// Whether any connected agent advertises `system`, regardless of current
  /// load.
  #[must_use]
  pub fn serves_system(&self, system: &str) -> bool {
    self
      .inner
      .read()
      .values()
      .any(|m| builds_system(&m.systems, system))
  }

  /// Total advertised build slots across connected agents.
  #[must_use]
  pub fn total_slots(&self) -> u32 {
    self
      .inner
      .read()
      .values()
      .map(|m| m.max_jobs)
      .fold(0u32, u32::saturating_add)
  }

  #[must_use]
  pub fn len(&self) -> usize {
    self.inner.read().len()
  }

  #[must_use]
  pub fn is_empty(&self) -> bool {
    self.inner.read().is_empty()
  }
}

#[cfg(test)]
pub mod tests {
  use super::*;

  /// Register `meta` the way the RPC server does, through a reservation.
  fn publish(
    pool: &AgentPool,
    meta: Arc<AgentMeta>,
  ) -> Result<Option<Arc<AgentMeta>>, ReserveError> {
    let reservation = pool.reserve(
      meta.machine_id,
      meta.auth_kind,
      meta.oidc_repository.as_deref(),
      meta.oidc_subject.as_deref(),
    )?;
    Ok(reservation.insert(meta))
  }

  #[must_use]
  pub fn meta_with(
    machine_id: Uuid,
    connection_id: Uuid,
    max_jobs: u32,
  ) -> Arc<AgentMeta> {
    let (tx, _rx) = mpsc::unbounded_channel();
    Arc::new(AgentMeta::new(
      machine_id,
      connection_id,
      format!("agent-{machine_id}"),
      "host".into(),
      vec!["x86_64-linux".into()],
      Vec::new(),
      Vec::new(),
      1.0,
      1,
      max_jobs,
      false,
      false,
      circus_common::models::AuthKind::Token,
      None,
      None,
      tx,
      CancellationToken::new(),
    ))
  }

  fn meta(machine_id: Uuid, connection_id: Uuid) -> Arc<AgentMeta> {
    meta_with(machine_id, connection_id, 1)
  }

  #[test]
  fn try_acquire_slot_respects_max_jobs() {
    let m = meta_with(Uuid::new_v4(), Uuid::new_v4(), 3);
    let g1 = m.try_acquire_slot();
    let g2 = m.try_acquire_slot();
    let g3 = m.try_acquire_slot();
    assert!(g1.is_some() && g2.is_some() && g3.is_some());
    assert!(m.try_acquire_slot().is_none(), "must not exceed max_jobs");
    drop(g1);
    let g4 = m.try_acquire_slot();
    assert!(g4.is_some(), "dropping a guard frees exactly one slot");
    assert!(m.try_acquire_slot().is_none());
  }

  #[test]
  fn try_acquire_slot_no_oversubscribe_under_contention() {
    let m = meta_with(Uuid::new_v4(), Uuid::new_v4(), 4);
    let succeeded = std::sync::atomic::AtomicU32::new(0);

    // Every thread holds its reservation until all have tried, so the count
    // reflects the true concurrent maximum rather than churn.
    let barrier = std::sync::Barrier::new(32);
    std::thread::scope(|s| {
      for _ in 0..32 {
        s.spawn(|| {
          let guard = m.try_acquire_slot();
          if guard.is_some() {
            succeeded.fetch_add(1, Ordering::Relaxed);
          }
          barrier.wait();
        });
      }
    });
    assert_eq!(succeeded.load(Ordering::Relaxed), 4);
    assert_eq!(m.current_jobs.load(Ordering::Relaxed), 0);
  }

  #[test]
  fn total_free_slots_sums_across_agents() {
    let pool = AgentPool::default();
    let a = meta_with(Uuid::new_v4(), Uuid::new_v4(), 4);
    let b = meta_with(Uuid::new_v4(), Uuid::new_v4(), 2);
    assert!(publish(&pool, Arc::clone(&a)).is_ok());
    assert!(publish(&pool, Arc::clone(&b)).is_ok());
    assert_eq!(pool.total_free_slots(), 6);
    let ga = a.try_acquire_slot();
    let gb = b.try_acquire_slot();
    assert!(ga.is_some() && gb.is_some());
    assert_eq!(pool.total_free_slots(), 4);
  }

  #[test]
  fn a_machine_registers_once_at_a_time() {
    let pool = AgentPool::default();
    let machine_id = Uuid::new_v4();
    let kind = circus_common::models::AuthKind::Token;

    let first = pool.reserve(machine_id, kind, None, None);
    assert!(first.is_ok());
    assert!(matches!(
      pool.reserve(machine_id, kind, None, None),
      Err(ReserveError::InProgress)
    ));

    drop(first);
    assert!(pool.reserve(machine_id, kind, None, None).is_ok());
  }

  #[test]
  fn active_build_ids_snapshot_tracks_connection_tasks() {
    let pool = AgentPool::default();
    let agent = meta(Uuid::new_v4(), Uuid::new_v4());
    let build_id = Uuid::new_v4();
    agent.active_builds.write().insert(build_id);
    assert!(publish(&pool, agent).is_ok());

    assert_eq!(pool.active_build_ids(), vec![build_id]);
  }

  #[test]
  fn stale_connection_cannot_remove_replacement() {
    let pool = AgentPool::default();
    let machine_id = Uuid::new_v4();
    let old_connection = Uuid::new_v4();
    let new_connection = Uuid::new_v4();

    assert!(matches!(
      publish(&pool, meta(machine_id, old_connection)),
      Ok(None)
    ));
    assert!(matches!(
      publish(&pool, meta(machine_id, new_connection)),
      Ok(Some(_))
    ));

    assert!(
      pool
        .remove_if_connection(&machine_id, old_connection)
        .is_none()
    );
    assert_eq!(
      pool.get(&machine_id).map(|m| m.connection_id),
      Some(new_connection)
    );
    assert!(
      pool
        .remove_if_connection(&machine_id, new_connection)
        .is_some()
    );
    assert!(pool.get(&machine_id).is_none());
  }
}
