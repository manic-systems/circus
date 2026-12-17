use std::{
  collections::{BTreeMap, BTreeSet, HashMap},
  path::{Path, PathBuf},
  sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
  },
  time::Duration,
};

use circus_common::{
  PgPool,
  alerts::AlertManager,
  gc_roots::GcRoots,
  log_storage::LogStorage,
  models::{
    Build,
    BuildKind,
    BuildStatus,
    CreateBuildProduct,
    Project,
    metric_names,
    metric_units,
  },
  narinfo_signing::{read_signing_key, sign_narinfo},
  repo,
};
use circus_config::{
  AlertConfig,
  CacheBackend,
  CacheConfig,
  CacheUploadConfig,
  GcConfig,
  HotConfig,
  LogConfig,
  NotificationsConfig,
  S3CacheConfig,
  SigningConfig,
};
use dashmap::{DashMap, mapref::entry::Entry};
use data_encoding::HEXLOWER_PERMISSIVE;
use tokio::{
  fs,
  process::Command,
  sync::{OwnedSemaphorePermit, RwLock, Semaphore},
  time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
  builder::{self as build_runner, BuildResult},
  caps::RunnerCaps,
  closure,
  context::BuildContext,
  dispatch,
  features,
  helpers::{
    auto_promote_channels_for_build,
    get_project_for_build,
    is_interval_rebuild,
  },
  nix_store::NixStoreCache,
  rpc::{
    AgentPool,
    pool::{Adoption, AgentMeta, AgentUpload, SlotGuard},
  },
};

#[derive(Debug, Clone)]
pub(crate) struct ClosurePathInfo {
  pub(crate) store_path: String,
  pub(crate) nar_hash:   String,
  pub(crate) nar_size:   i64,
  pub(crate) references: Vec<String>,
  pub(crate) deriver:    Option<String>,
  pub(crate) ca:         Option<String>,
}

pub type ActiveBuilds = Arc<DashMap<Uuid, CancellationToken>>;

/// Builds whose task shutdown can drop without losing work: those still
/// waiting for a venue, and those an agent runs, which the next runner
/// reattaches.
pub type ParkedBuilds = Arc<DashMap<Uuid, ()>>;

/// Holds a build in [`ParkedBuilds`] while it waits.
struct Parked<'a> {
  parked:   &'a DashMap<Uuid, ()>,
  build_id: Uuid,
}

impl<'a> Parked<'a> {
  fn new(parked: &'a DashMap<Uuid, ()>, build_id: Uuid) -> Self {
    parked.insert(build_id, ());
    Self { parked, build_id }
  }
}

impl Drop for Parked<'_> {
  fn drop(&mut self) {
    self.parked.remove(&self.build_id);
  }
}

pub struct WorkerPool {
  semaphore:           Arc<Semaphore>,
  upload_semaphore:    Arc<Semaphore>,
  worker_count:        usize,
  pool:                PgPool,
  #[expect(clippy::rc_buffer, reason = "shared config across tasks")]
  work_dir:            Arc<PathBuf>,
  #[expect(clippy::rc_buffer, reason = "shared config across tasks")]
  nix_store_dir:       Arc<PathBuf>,
  hot_config:          Arc<RwLock<HotConfig>>,
  log_config:          Arc<LogConfig>,
  gc_config:           Arc<GcConfig>,
  signing_config:      Arc<SigningConfig>,
  cache_config:        Arc<CacheConfig>,
  cache_upload_config: Arc<CacheUploadConfig>,
  nix_store:           Option<Arc<NixStoreCache>>,
  alert_manager:       Arc<Option<AlertManager>>,
  agent_pool:          Arc<AgentPool>,
  runner_caps:         Arc<RunnerCaps>,
  heartbeat_ttl:       Duration,
  drain_token:         CancellationToken,
  active_builds:       ActiveBuilds,
  parked_builds:       ParkedBuilds,
  /// Held shared by an adoption's ownership check and exclusively by the
  /// orphan reset, so a reset never requeues a build adopted after its
  /// snapshot of [`Self::active_builds`].
  orphan_gate:         tokio::sync::RwLock<()>,
  /// Longest jobset `build_timeout` dispatched so far, in seconds.
  longest_timeout:     Arc<AtomicU64>,
}

impl WorkerPool {
  #[expect(
    clippy::too_many_arguments,
    reason = "constructor wires long-lived runner dependencies once at startup"
  )]
  #[must_use]
  pub fn new(
    db_pool: PgPool,
    workers: usize,
    work_dir: PathBuf,
    nix_store_dir: PathBuf,
    hot_config: Arc<RwLock<HotConfig>>,
    log_config: LogConfig,
    gc_config: GcConfig,
    signing_config: SigningConfig,
    cache_config: CacheConfig,
    cache_upload_config: CacheUploadConfig,
    nix_store: Option<Arc<NixStoreCache>>,
    alert_config: Option<AlertConfig>,
    agent_pool: Arc<AgentPool>,
    runner_caps: Arc<RunnerCaps>,
    heartbeat_ttl: Duration,
  ) -> Self {
    let alert_manager = alert_config.map(AlertManager::new);
    let upload_concurrency = cache_upload_config.upload_concurrency.max(1);
    Self {
      semaphore: Arc::new(Semaphore::new(workers)),
      upload_semaphore: Arc::new(Semaphore::new(upload_concurrency)),
      worker_count: workers,
      pool: db_pool,
      work_dir: Arc::new(work_dir),
      nix_store_dir: Arc::new(nix_store_dir),
      hot_config,
      log_config: Arc::new(log_config),
      gc_config: Arc::new(gc_config),
      signing_config: Arc::new(signing_config),
      cache_config: Arc::new(cache_config),
      cache_upload_config: Arc::new(cache_upload_config),
      nix_store,
      alert_manager: Arc::new(alert_manager),
      agent_pool,
      runner_caps,
      heartbeat_ttl,
      drain_token: CancellationToken::new(),
      active_builds: Arc::new(DashMap::new()),
      parked_builds: Arc::new(DashMap::new()),
      orphan_gate: tokio::sync::RwLock::new(()),
      longest_timeout: Arc::new(AtomicU64::new(0)),
    }
  }

  /// Signal all workers to stop accepting new builds. In-flight builds will
  /// finish.
  pub fn drain(&self) {
    self.drain_token.cancel();
  }

  /// Wait until every active build is parked, so only work the next runner
  /// can pick up again is left behind.
  pub async fn wait_for_drain(&self) {
    let build_timeout = self
      .hot_config
      .read()
      .await
      .build_timeout
      .as_secs()
      .max(self.longest_timeout.load(Ordering::Relaxed));
    let _ = timeout(Duration::from_secs(build_timeout + 60), async {
      while self.active_builds.len() > self.parked_builds.len() {
        sleep(Duration::from_millis(100)).await;
      }
    })
    .await;
  }

  #[must_use]
  pub const fn worker_count(&self) -> usize {
    self.worker_count
  }

  #[must_use]
  pub const fn agent_pool(&self) -> &Arc<AgentPool> {
    &self.agent_pool
  }

  #[must_use]
  pub const fn runner_caps(&self) -> &Arc<RunnerCaps> {
    &self.runner_caps
  }

  #[must_use]
  pub const fn active_builds(&self) -> &ActiveBuilds {
    &self.active_builds
  }

  pub const fn orphan_gate(&self) -> &tokio::sync::RwLock<()> {
    &self.orphan_gate
  }

  #[must_use]
  pub fn nix_store(&self) -> Option<&NixStoreCache> {
    self.nix_store.as_deref()
  }

  /// Publish signed narinfo rows for the complete closure of `output_paths`.
  ///
  /// # Errors
  ///
  /// Returns an error when Nix cannot inspect the closure, the signing key
  /// cannot be read, or a narinfo row cannot be persisted.
  pub async fn persist_closure_narinfos(
    &self,
    build_id: Uuid,
    output_paths: &[String],
    project_id: Option<Uuid>,
  ) -> misstep::Result<()> {
    if let Some(cache) = self.nix_store() {
      publish_existing(&self.pool, cache, build_id, output_paths).await;
      return Ok(());
    }
    persist_closure_narinfos(
      &self.pool,
      build_id,
      output_paths,
      &self.signing_config,
      project_id,
    )
    .await
  }

  #[tracing::instrument(skip(self, build), fields(build_id = %build.id, job = %build.job_name))]
  pub fn dispatch(&self, build: Build) {
    if self.drain_token.is_cancelled() {
      tracing::info!(build_id = %build.id, "Drain in progress, not dispatching");
      return;
    }

    // A claim's NOTIFY refetches pending rows before it commits, so the same
    // build lands here twice.
    let cancel_token = match self.active_builds.entry(build.id) {
      Entry::Occupied(_) => {
        tracing::debug!(build_id = %build.id, "Build already dispatched, skipping duplicate");
        return;
      },
      Entry::Vacant(entry) => entry.insert(CancellationToken::new()).clone(),
    };
    self.spawn(build, cancel_token, None);
  }

  /// Take back a build an agent kept running through a runner restart, if the
  /// database still holds it as running there.
  pub fn adopt(self: &Arc<Self>, adoption: Adoption) {
    let Adoption {
      build_id,
      meta,
      slot,
      reply,
    } = adoption;
    let this = Arc::clone(self);
    tokio::spawn(async move {
      let gate = this.orphan_gate.read().await;
      let cancel_token = match this.active_builds.entry(build_id) {
        Entry::Occupied(_) => {
          let _ = reply.send(false);
          return;
        },
        Entry::Vacant(entry) => entry.insert(CancellationToken::new()).clone(),
      };
      let build =
        repo::builds::get(&this.pool, build_id)
          .await
          .ok()
          .filter(|b| {
            b.status == BuildStatus::Running
              && b.agent_machine_id == Some(meta.machine_id)
              && !this.drain_token.is_cancelled()
          });
      let Some(build) = build else {
        this.active_builds.remove(&build_id);
        let _ = reply.send(false);
        return;
      };
      drop(gate);
      let _ = reply.send(true);
      tracing::info!(%build_id, agent = %meta.name, "reattached a build that outlived the runner");
      this.spawn(build, cancel_token, Some((meta, slot)));
    });
  }

  fn spawn(
    &self,
    build: Build,
    cancel_token: CancellationToken,
    adopted: Option<(Arc<AgentMeta>, SlotGuard)>,
  ) {
    let semaphore = Arc::clone(&self.semaphore);
    let upload_semaphore = Arc::clone(&self.upload_semaphore);
    let pool = self.pool.clone();
    let pool_for_cancel = self.pool.clone();
    let pool_for_recovery = self.pool.clone();
    let work_dir = Arc::clone(&self.work_dir);
    let nix_store_dir = Arc::clone(&self.nix_store_dir);
    let hot_config = Arc::clone(&self.hot_config);
    let log_config = Arc::clone(&self.log_config);
    let gc_config = Arc::clone(&self.gc_config);
    let signing_config = Arc::clone(&self.signing_config);
    let cache_config = Arc::clone(&self.cache_config);
    let cache_upload_config = Arc::clone(&self.cache_upload_config);
    let nix_store = self.nix_store.clone();
    let alert_manager = Arc::clone(&self.alert_manager);
    let agent_pool = Arc::clone(&self.agent_pool);
    let runner_caps = Arc::clone(&self.runner_caps);
    let heartbeat_ttl = self.heartbeat_ttl;
    let active_builds = Arc::clone(&self.active_builds);
    let parked_builds = Arc::clone(&self.parked_builds);
    let draining = self.drain_token.clone();
    let longest_timeout = Arc::clone(&self.longest_timeout);
    let build_id = build.id;
    let build_kind = build.kind;
    let build_attempt = build.retry_count;
    let agent_handoff = dispatch::AgentHandoff::default();
    let agent_handoff_for_cancel = agent_handoff.clone();
    let agent_handoff_for_recovery = agent_handoff.clone();

    tokio::spawn(async move {
      let result = async {
        // Computed here so slow dry-runs on a cold queue don't serialize the
        // scheduler loop.
        let build = features::ensure_effective_features(
          &pool,
          nix_store.as_deref(),
          build,
        )
        .await;

        let (
          global_timeout,
          max_silent_time,
          notifications_config,
          notification_secret_key,
          scheduling_strategy,
          psi_threshold,
          extra_nix_args,
        ) = {
          let hot = hot_config.read().await;
          (
            hot.build_timeout,
            hot.max_silent_time,
            hot.notifications_config.clone(),
            hot.notification_secret_key.clone(),
            hot.scheduling_strategy.clone(),
            hot.psi_threshold,
            Arc::new(hot.extra_nix_build_args.clone()),
          )
        };

        let timeout = match repo::builds::jobset_build_timeout(&pool, build.id)
          .await
        {
          Ok(Some(secs)) => {
            let seconds = u64::from(secs.unsigned_abs());
            longest_timeout.fetch_max(seconds, Ordering::Relaxed);
            Duration::from_secs(seconds)
          },
          Ok(None) => global_timeout,
          Err(e) => {
            tracing::error!(build_id = %build.id, "Failed to load the jobset build timeout: {e}");
            return;
          },
        };

        let ctx = BuildContext {
          pool,
          work_dir,
          nix_store_dir,
          timeout,
          max_silent_time,
          log_config,
          gc_config,
          notifications_config,
          notification_secret_key,
          signing_config,
          cache_config,
          cache_upload_config,
          nix_store,
          alert_manager,
          upload_semaphore,
          worker_semaphore: semaphore,
          scheduling_strategy,
          psi_threshold,
          extra_nix_args,
          agent_pool,
          runner_caps,
          heartbeat_ttl,
          draining,
          parked_builds,
        };

        if let Err(e) = run_build(ctx, &build, adopted, &agent_handoff).await {
          tracing::error!(build_id = %build.id, "Build dispatch failed: {e}");
          recover_unhanded_effect(
            &pool_for_recovery,
            &agent_handoff_for_recovery,
            build.kind,
            build.id,
            build.retry_count,
          )
          .await;
        }
      };

      tokio::select! {
        () = result => {}
        () = cancel_token.cancelled() => {
          tracing::info!(build_id = %build_id, "Build cancelled, aborting");
          recover_unhanded_effect(
            &pool_for_cancel,
            &agent_handoff_for_cancel,
            build_kind,
            build_id,
            build_attempt,
          )
          .await;
        }
      }

      active_builds.remove(&build_id);
    });
  }
}

async fn recover_unhanded_effect(
  pool: &PgPool,
  handoff: &dispatch::AgentHandoff,
  kind: BuildKind,
  build_id: Uuid,
  attempt: i32,
) {
  let handed_off = handoff.is_handed_off();
  if kind.is_effect() && handed_off {
    match repo::builds::release_terminal_effect_attempt(pool, build_id, attempt)
      .await
    {
      Ok(true) => {
        tracing::warn!(
          %build_id,
          attempt,
          "Released terminal Effect barrier after its worker future ended"
        );
      },
      Ok(false) => {},
      Err(e) => {
        tracing::error!(
          %build_id,
          attempt,
          "Failed to release terminal Effect worker barrier: {e}"
        );
      },
    }
    return;
  }

  if !should_release_unhanded_effect(kind, handed_off) {
    return;
  }

  match repo::builds::requeue(pool, build_id).await {
    Ok(Some(_)) => {
      tracing::info!(
        %build_id,
        "Requeued Effect whose assignment was never handed to an agent"
      );
      return;
    },
    Ok(None) => {},
    Err(e) => {
      tracing::error!(
        %build_id,
        "Failed to requeue pre-handoff Effect: {e}"
      );
      return;
    },
  }

  match repo::builds::release_unhanded_effect(pool, build_id).await {
    Ok(true) => {
      tracing::info!(
        %build_id,
        "Released cancelled Effect before agent handoff"
      );
    },
    Ok(false) => {},
    Err(e) => {
      tracing::error!(
        %build_id,
        "Failed to release cancelled pre-handoff Effect: {e}"
      );
    },
  }
}

const fn should_release_unhanded_effect(
  kind: BuildKind,
  handed_off: bool,
) -> bool {
  kind.is_effect() && !handed_off
}

/// Query nix path-info for narHash and narSize of an output path.
async fn get_path_info(output_path: &str) -> Option<(String, i64)> {
  let output = Command::new("nix")
    .args(["path-info", "--json", output_path])
    .output()
    .await
    .ok()?;

  if !output.status.success() {
    return None;
  }

  let stdout = String::from_utf8_lossy(&output.stdout);
  let parsed: serde_json::Value = serde_json::from_str(&stdout).ok()?;

  let entry = first_path_info_entry(&parsed)?;
  let nar_hash = canonical_nix_sha256_hash(entry.get("narHash")?.as_str()?)?;
  let nar_size = entry.get("narSize")?.as_i64()?;

  Some((nar_hash, nar_size))
}

pub(crate) async fn get_recursive_path_infos_with_nix(
  nix: &Path,
  output_paths: &[String],
) -> misstep::Result<Vec<ClosurePathInfo>> {
  if output_paths.is_empty() {
    return Ok(Vec::new());
  }

  let output = Command::new(nix)
    .args(["path-info", "--json", "--recursive"])
    .args(output_paths)
    .output()
    .await
    .map_err(|error| {
      misstep::report!(
        "failed to run nix path-info for cache publication: {error}"
      )
    })?;

  if !output.status.success() {
    return Err(misstep::report!(
      "nix path-info --recursive failed while recording cache closure: {}",
      String::from_utf8_lossy(&output.stderr).trim()
    ));
  }

  let parsed: serde_json::Value = serde_json::from_slice(&output.stdout)
    .map_err(|error| {
      misstep::report!(
        "invalid nix path-info JSON while recording cache closure: {error}"
      )
    })?;
  let infos = parse_recursive_path_infos(&parsed)?;
  let published_paths = infos
    .iter()
    .map(|info| info.store_path.as_str())
    .collect::<BTreeSet<_>>();
  let missing = output_paths
    .iter()
    .filter(|path| !published_paths.contains(path.as_str()))
    .collect::<Vec<_>>();
  if !missing.is_empty() {
    return Err(misstep::report!(
      "nix path-info omitted cache closure root(s): {}",
      missing
        .into_iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ")
    ));
  }
  Ok(infos)
}

fn normalize_store_path(path: &str) -> String {
  if path.starts_with("/nix/store/") {
    path.to_owned()
  } else {
    format!("/nix/store/{path}")
  }
}

fn parse_effect_input_bindings(
  json: &[u8],
  drv_path: &str,
) -> misstep::Result<BTreeMap<String, Vec<String>>> {
  let parsed: serde_json::Value =
    serde_json::from_slice(json).map_err(|error| {
      misstep::report!(
        "invalid Effect derivation JSON while preparing its cache: {error}"
      )
    })?;
  let root = parsed.as_object().ok_or_else(|| {
    misstep::report!(
      "Effect derivation JSON must be an object while preparing its cache"
    )
  })?;
  let derivations = root
    .get("derivations")
    .and_then(serde_json::Value::as_object)
    .unwrap_or(root);
  let normalized_drv_path = normalize_store_path(drv_path);
  let derivation = derivations
    .iter()
    .find(|(path, _)| normalize_store_path(path) == normalized_drv_path)
    .map(|(_, value)| value)
    .or_else(|| {
      (derivations.len() == 1)
        .then(|| derivations.values().next())
        .flatten()
    })
    .ok_or_else(|| {
      misstep::report!(
        "Nix omitted assigned Effect derivation {normalized_drv_path}"
      )
    })?;

  let mut by_output = BTreeMap::<String, BTreeSet<String>>::new();
  let legacy_inputs = derivation
    .get("inputDrvs")
    .and_then(serde_json::Value::as_object);
  let modern_inputs = derivation
    .get("inputs")
    .and_then(|inputs| inputs.get("drvs"))
    .and_then(serde_json::Value::as_object);
  for inputs in [legacy_inputs, modern_inputs].into_iter().flatten() {
    for (input_drv, request) in inputs {
      let requested_outputs = request
        .as_array()
        .or_else(|| {
          request.get("outputs").and_then(serde_json::Value::as_array)
        })
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
      for output in requested_outputs {
        by_output
          .entry(output.to_owned())
          .or_default()
          .insert(normalize_store_path(input_drv));
      }
    }
  }

  Ok(
    by_output
      .into_iter()
      .map(|(output, drvs)| (output, drvs.into_iter().collect()))
      .collect(),
  )
}

async fn effect_cache_roots(drv_path: &str) -> misstep::Result<Vec<String>> {
  let output = Command::new("nix")
    .args([
      "--extra-experimental-features",
      "nix-command",
      "derivation",
      "show",
      drv_path,
    ])
    .kill_on_drop(true)
    .output()
    .await
    .map_err(|error| {
      misstep::report!(
        "failed to inspect Effect derivation before agent handoff: {error}"
      )
    })?;
  if !output.status.success() {
    return Err(misstep::report!(
      "failed to inspect Effect derivation before agent handoff: {}",
      String::from_utf8_lossy(&output.stderr).trim()
    ));
  }

  let bindings = parse_effect_input_bindings(&output.stdout, drv_path)?;
  let mut roots = BTreeSet::from([normalize_store_path(drv_path)]);
  for (output_name, input_drvs) in bindings {
    for chunk in input_drvs.chunks(128) {
      let output = Command::new("nix-store")
        .args(["--query", "--binding", &output_name])
        .args(chunk)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| {
          misstep::report!(
            "failed to resolve Effect input output '{output_name}': {error}"
          )
        })?;
      if !output.status.success() {
        return Err(misstep::report!(
          "failed to resolve Effect input output '{output_name}': {}",
          String::from_utf8_lossy(&output.stderr).trim()
        ));
      }
      let paths = String::from_utf8(output.stdout).map_err(|error| {
        misstep::report!("Effect input output paths were not UTF-8: {error}")
      })?;
      for path in paths.lines().filter(|path| !path.is_empty()) {
        if !path.starts_with("/nix/store/") {
          return Err(misstep::report!(
            "Effect input output '{output_name}' resolved outside the Nix \
             store: {path}"
          ));
        }
        roots.insert(path.to_owned());
      }
    }
  }
  Ok(roots.into_iter().collect())
}

fn parse_recursive_path_infos(
  parsed: &serde_json::Value,
) -> misstep::Result<Vec<ClosurePathInfo>> {
  match parsed {
    serde_json::Value::Array(entries) => {
      entries
        .iter()
        .map(|entry| parse_closure_path_info(None, entry))
        .collect()
    },
    serde_json::Value::Object(entries) => {
      entries
        .iter()
        .map(|(path, entry)| parse_closure_path_info(Some(path), entry))
        .collect()
    },
    _ => {
      Err(misstep::report!(
        "nix path-info JSON must be an array or object"
      ))
    },
  }
}

fn parse_closure_path_info(
  path_key: Option<&str>,
  entry: &serde_json::Value,
) -> misstep::Result<ClosurePathInfo> {
  let store_path = entry
    .get("path")
    .and_then(serde_json::Value::as_str)
    .or(path_key)
    .ok_or_else(|| misstep::report!("nix path-info entry has no store path"))?
    .to_string();
  let raw_nar_hash = entry
    .get("narHash")
    .and_then(serde_json::Value::as_str)
    .ok_or_else(|| {
    misstep::report!("nix path-info entry for {store_path} has no narHash")
  })?;
  let nar_hash = canonical_nix_sha256_hash(raw_nar_hash).ok_or_else(|| {
    misstep::report!(
      "nix path-info entry for {store_path} has unsupported narHash \
       {raw_nar_hash}"
    )
  })?;
  let nar_size = entry
    .get("narSize")
    .and_then(serde_json::Value::as_i64)
    .ok_or_else(|| {
      misstep::report!("nix path-info entry for {store_path} has no narSize")
    })?;
  let references = match entry.get("references") {
    None => Vec::new(),
    Some(serde_json::Value::Array(references)) => {
      references
        .iter()
        .map(|reference| {
          reference.as_str().map(ToOwned::to_owned).ok_or_else(|| {
            misstep::report!(
              "nix path-info entry for {store_path} has a non-string reference"
            )
          })
        })
        .collect::<misstep::Result<Vec<_>>>()?
    },
    Some(_) => {
      return Err(misstep::report!(
        "nix path-info entry for {store_path} has non-array references"
      ));
    },
  };
  let deriver = entry
    .get("deriver")
    .and_then(serde_json::Value::as_str)
    .filter(|value| !value.is_empty())
    .map(ToOwned::to_owned);
  let ca = entry
    .get("ca")
    .and_then(serde_json::Value::as_str)
    .filter(|value| !value.is_empty())
    .map(ToOwned::to_owned);

  Ok(ClosurePathInfo {
    store_path,
    nar_hash,
    nar_size,
    references,
    deriver,
    ca,
  })
}

fn first_path_info_entry(
  parsed: &serde_json::Value,
) -> Option<&serde_json::Value> {
  if let Some(arr) = parsed.as_array() {
    arr.first()
  } else {
    parsed.as_object()?.values().next()
  }
}

fn store_hash_part(store_path: &str) -> Option<&str> {
  let name = store_path.rsplit('/').next()?;
  let (hash, _) = name.split_once('-')?;
  circus_nix::NixHash::is_valid(hash).then_some(hash)
}

fn nar_hash_key_segment(nar_hash: &str) -> Option<&str> {
  nar_hash
    .strip_prefix("sha256:")
    .filter(|hash| !hash.is_empty())
}

fn canonical_nix_sha256_hash(text: &str) -> Option<String> {
  if let Some(sri) = text.strip_prefix("sha256-") {
    let mut padded = sri.to_owned();
    while padded.len() % 4 != 0 {
      padded.push('=');
    }
    let bytes = {
      use data_encoding::BASE64;
      BASE64.decode(padded.as_bytes()).ok()?
    };
    return canonical_sha256_bytes(&bytes);
  }

  let rest = text.strip_prefix("sha256:")?;
  if rest.len() == 52 && rest.bytes().all(circus_nix::base32::is_base32_byte) {
    return Some(text.to_owned());
  }
  if rest.len() == 64 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
    let bytes = HEXLOWER_PERMISSIVE.decode(rest.as_bytes()).ok()?;
    return canonical_sha256_bytes(&bytes);
  }
  None
}

fn canonical_sha256_bytes(bytes: &[u8]) -> Option<String> {
  if bytes.len() != 32 {
    return None;
  }
  Some(format!(
    "sha256:{}",
    circus_nix::base32::encode_sha256(bytes)
  ))
}

fn nar_url_for_path(info: &ClosurePathInfo) -> Option<String> {
  let output_hash = store_hash_part(&info.store_path)?;
  let nar_hash = nar_hash_key_segment(&info.nar_hash)?;
  Some(format!("nar/{nar_hash}.nar?hash={output_hash}"))
}

async fn persist_closure_narinfos(
  pool: &PgPool,
  build_id: Uuid,
  output_paths: &[String],
  signing_config: &SigningConfig,
  project_id: Option<Uuid>,
) -> misstep::Result<()> {
  if !signing_config.enabled
    || signing_config
      .key_file
      .as_ref()
      .is_none_or(|key_file| !key_file.exists())
  {
    return Ok(());
  }
  persist_closure_narinfos_with_nix(
    Path::new("nix"),
    pool,
    build_id,
    output_paths,
    signing_config,
    project_id,
  )
  .await
}

async fn persist_closure_narinfos_with_nix(
  nix: &Path,
  pool: &PgPool,
  build_id: Uuid,
  output_paths: &[String],
  signing_config: &SigningConfig,
  project_id: Option<Uuid>,
) -> misstep::Result<()> {
  let key_file = signing_config
    .key_file
    .as_ref()
    .filter(|key_file| signing_config.enabled && key_file.exists())
    .ok_or_else(|| {
      misstep::report!(
        "cache closure publication requires an enabled, existing signing key"
      )
    })?;
  let signing_key = read_signing_key(key_file).await.map_err(|error| {
    misstep::report!(
      "failed to read closure narinfo signing key {}: {error}",
      key_file.display()
    )
  })?;

  let infos = get_recursive_path_infos_with_nix(nix, output_paths).await?;

  for info in infos {
    let url = nar_url_for_path(&info).ok_or_else(|| {
      misstep::report!(
        "cannot derive cache URL for closure path {} with hash {}",
        info.store_path,
        info.nar_hash
      )
    })?;

    let sig = sign_narinfo(
      &signing_key,
      &info.store_path,
      &info.nar_hash,
      info.nar_size,
      &info.references,
    );

    repo::narinfo_cache::upsert(pool, repo::narinfo_cache::UpsertNarInfo {
      store_path: &info.store_path,
      nar_hash: &info.nar_hash,
      nar_size: info.nar_size,
      file_hash: None,
      file_size: None,
      compression: "none",
      url: &url,
      deriver: info.deriver.as_deref(),
      references: &info.references,
      sig: Some(&sig),
      ca: info.ca.as_deref(),
      build_id: Some(build_id),
      project_id,
      storage: repo::narinfo_cache::NarStorage::Local,
    })
    .await
    .map_err(|error| {
      misstep::report!(
        "failed to persist closure narinfo for {}: {error}",
        info.store_path
      )
    })?;
  }
  Ok(())
}

fn nix_args_for_build(
  base_args: &[String],
  interval_rebuild: bool,
  cache_args: Vec<String>,
) -> Vec<String> {
  let mut args = cache_args;
  args.extend_from_slice(base_args);
  if interval_rebuild && !args.iter().any(|arg| arg == "--rebuild") {
    args.push("--rebuild".to_string());
  }
  args
}

fn cache_args_for_build(
  config: &CacheConfig,
  project: Option<&Project>,
) -> Vec<String> {
  let (cache_url, upstreams): (Option<String>, Vec<(&str, Option<&str>)>) =
    if let Some(project) = project
      && project.cache_enabled
    {
      (
        circus_config::project_cache_url(
          config.cache_url.as_deref(),
          &project.name,
          project.cache_url.as_deref(),
        ),
        project
          .cache_upstreams
          .0
          .iter()
          .map(|upstream| {
            (upstream.url.as_str(), upstream.public_key.as_deref())
          })
          .collect(),
      )
    } else if config.enabled {
      (
        config.cache_url.clone(),
        config
          .upstreams
          .iter()
          .map(|upstream| {
            (upstream.url.as_str(), upstream.public_key.as_deref())
          })
          .collect(),
      )
    } else {
      (None, Vec::new())
    };

  let mut substituters = Vec::new();
  if let Some(cache_url) = cache_url.as_deref() {
    substituters.push(cache_url);
  }
  substituters.extend(upstreams.iter().map(|(url, _)| *url));

  let public_keys = upstreams
    .iter()
    .filter_map(|(_, key)| *key)
    .collect::<Vec<_>>();

  let mut args = Vec::new();
  if !substituters.is_empty() {
    args.push("--option".to_string());
    args.push("extra-substituters".to_string());
    args.push(substituters.join(" "));
  }
  if !public_keys.is_empty() {
    args.push("--option".to_string());
    args.push("extra-trusted-public-keys".to_string());
    args.push(public_keys.join(" "));
  }
  args
}

async fn dispatch_build_finished_notification(
  pool: &PgPool,
  build: &Build,
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) {
  if let Some((project, commit_hash)) = get_project_for_build(pool, build).await
  {
    circus_notification::dispatch_build_finished(
      Some(pool),
      build,
      &project,
      &commit_hash,
      notifications_config,
      notification_secret_key,
    )
    .await;
  }
}

/// Sign nix store outputs using the configured signing key.
async fn sign_outputs(
  output_paths: &[String],
  signing_config: &SigningConfig,
) -> bool {
  let key_file = match &signing_config.key_file {
    Some(kf) if signing_config.enabled && kf.exists() => kf,
    Some(kf) => {
      tracing::info!(
        enabled = signing_config.enabled,
        key_file = %kf.display(),
        key_exists = kf.exists(),
        "Signing skipped: enabled=false or key_file missing"
      );
      return false;
    },
    None => {
      tracing::info!(
        enabled = signing_config.enabled,
        "Signing skipped: no key_file configured"
      );
      return false;
    },
  };

  let mut any_failed = false;
  for output_path in output_paths {
    let result = Command::new("nix")
      .args([
        "store",
        "sign",
        "--key-file",
        &key_file.to_string_lossy(),
        output_path,
      ])
      .output()
      .await;

    match result {
      Ok(o) if o.status.success() => {
        tracing::info!(output = output_path, "Signed store path");
      },
      Ok(o) => {
        let stderr = String::from_utf8_lossy(&o.stderr);
        tracing::warn!(output = output_path, "Failed to sign: {stderr}");
        any_failed = true;
      },
      Err(e) => {
        tracing::warn!(
          output = output_path,
          "Failed to run nix store sign: {e}"
        );
        any_failed = true;
      },
    }
  }
  // "Signed" only if every path succeeded. A partial signing leaves cache
  // consumers unable to verify some outputs; surfacing that to the caller
  // lets it skip cache upload rather than push half-signed paths.
  !any_failed
}

/// Push output paths to an external binary cache via `nix copy`. Returns
/// the list of paths that exhausted their retry budget. An empty Vec
/// means every path made it.
async fn push_to_cache(
  output_paths: &[String],
  store_uri: &str,
  s3_config: Option<&S3CacheConfig>,
  secret_key: Option<&Path>,
  semaphore: Arc<Semaphore>,
  max_retries: u32,
) -> Vec<String> {
  let mut full_store_uri = if store_uri.starts_with("s3://") {
    build_s3_store_uri(store_uri, s3_config)
  } else {
    store_uri.to_string()
  };
  // `nix copy` uploads the whole closure but `sign_outputs` only signs the
  // outputs, so dependencies would land in the cache unsigned.
  if let Some(key) = secret_key {
    let separator = if full_store_uri.contains('?') {
      '&'
    } else {
      '?'
    };
    full_store_uri = format!(
      "{full_store_uri}{separator}secret-key={}",
      urlencoding::encode(&key.to_string_lossy())
    );
  }

  let mut failed = Vec::new();
  for path in output_paths {
    let _permit = semaphore.acquire().await;
    let mut success = false;
    for attempt in 0..=max_retries {
      let result = Command::new("nix")
        .args(["copy", "--to", &full_store_uri, path])
        .kill_on_drop(true)
        .output()
        .await;
      match result {
        Ok(o) if o.status.success() => {
          tracing::debug!(
            output = path,
            store = store_uri,
            "Pushed to binary cache"
          );
          success = true;
          break;
        },
        Ok(o) => {
          let stderr = String::from_utf8_lossy(&o.stderr);
          if attempt < max_retries {
            tracing::warn!(
              output = path,
              attempt = attempt + 1,
              max_retries,
              "Push to cache failed, retrying: {stderr}"
            );
            sleep(Duration::from_secs(2u64.pow(attempt))).await;
          } else {
            tracing::error!(
              output = path,
              "Failed to push to cache after {max_retries} retries: {stderr}"
            );
          }
        },
        Err(e) => {
          if attempt < max_retries {
            tracing::warn!(
              output = path,
              attempt = attempt + 1,
              "nix copy error, retrying: {e}"
            );
            sleep(Duration::from_secs(2u64.pow(attempt))).await;
          } else {
            tracing::error!(output = path, "nix copy permanently failed: {e}");
          }
        },
      }
    }
    if !success {
      failed.push(path.clone());
    }
  }
  failed
}

/// Build S3 store URI with configuration options.
/// Nix S3 URIs support query parameters for configuration:
/// <s3://bucket?region=us-east-1&endpoint=https://minio.example.com>
fn build_s3_store_uri(
  base_uri: &str,
  config: Option<&S3CacheConfig>,
) -> String {
  let Some(cfg) = config else {
    return base_uri.to_string();
  };
  let base_uri = circus_s3::s3_store_uri_with_prefix(base_uri, Some(cfg));

  let mut params: Vec<(&str, &str)> = Vec::new();

  if let Some(region) = &cfg.region {
    params.push(("region", region));
  }

  if let Some(endpoint) = &cfg.endpoint_url {
    params.push(("endpoint", endpoint));
  }

  if cfg.use_path_style {
    params.push(("use-path-style", "true"));
  }

  if params.is_empty() {
    return base_uri;
  }

  let query = params
    .iter()
    .map(|(k, v)| {
      format!("{}={}", urlencoding::encode(k), urlencoding::encode(v))
    })
    .collect::<Vec<_>>()
    .join("&");

  format!("{base_uri}?{query}")
}

/// Publish what this runner built and copied into the cache store itself.
async fn publish_local(
  pool: &PgPool,
  cache: &NixStoreCache,
  build_id: Uuid,
  drv_path: &str,
  outputs: &[String],
) -> misstep::Result<()> {
  cache
    .publish(pool, build_id, Some(drv_path), outputs, |path, info| {
      outputs.iter().any(|output| output == path)
        || (info.ca.is_some() && info.signatures.is_empty())
    })
    .await
    .map(drop)
}

/// Publish outputs already in the cache store. Content-addressed outputs are
/// signed if needed, while other paths must already carry a valid signature.
async fn publish_existing(
  pool: &PgPool,
  cache: &NixStoreCache,
  build_id: Uuid,
  outputs: &[String],
) {
  let published = cache
    .publish(pool, build_id, None, outputs, |path, info| {
      info.ca.is_some() && outputs.iter().any(|output| output == path)
    })
    .await;
  if let Err(error) = published {
    tracing::warn!(%build_id, "Failed to publish cached outputs: {error:#}");
  }
}

fn agent_upload(config: &CacheUploadConfig) -> AgentUpload {
  if !config.enabled {
    return AgentUpload::StreamBack;
  }
  match config.backend() {
    Some(CacheBackend::S3 {
      store_uri,
      s3: Some(s3),
    }) if circus_s3::Presigner::from_config(store_uri, s3).is_some() => {
      AgentUpload::Presigned {
        compression:                config.compression.clone(),
        fail_build_on_upload_error: config.fail_build_on_upload_error,
      }
    },
    Some(CacheBackend::NixStore { store_uri, .. }) => {
      AgentUpload::NixStore {
        store_uri:                  store_uri.to_owned(),
        fail_build_on_upload_error: config.fail_build_on_upload_error,
        max_retries:                config.upload_max_retries,
      }
    },
    Some(CacheBackend::S3 { .. } | CacheBackend::Copy { .. }) | None => {
      AgentUpload::StreamBack
    },
  }
}

const fn should_retry_failed_execution(
  kind: BuildKind,
  retry_count: i32,
  max_retries: i32,
) -> bool {
  !kind.is_effect() && retry_count < max_retries
}

const fn should_cache_failed_execution(kind: BuildKind) -> bool {
  !kind.is_effect()
}

const fn should_process_success_outputs(kind: BuildKind) -> bool {
  !kind.is_effect()
}

const fn persisted_success_outputs(
  kind: BuildKind,
  output_paths: &[String],
) -> &[String] {
  if should_process_success_outputs(kind) {
    output_paths
  } else {
    &[]
  }
}
#[expect(clippy::ref_option, reason = "used as fn parameter pattern")]
async fn collect_metrics_and_alert(
  pool: &PgPool,
  build: &Build,
  output_paths: &[String],
  alert_manager: &Option<AlertManager>,
) {
  if let (Some(started), Some(completed)) =
    (build.started_at, build.completed_at)
  {
    let duration = completed.duration_since(started);
    let duration_secs = duration.as_secs_f64();

    if let Err(e) = repo::build_metrics::upsert(
      pool,
      build.id,
      metric_names::BUILD_DURATION_SECONDS,
      duration_secs,
      metric_units::SECONDS,
    )
    .await
    {
      tracing::warn!("Failed to save build duration metric: {}", e);
    }
  }

  for path in output_paths {
    if let Ok(meta) = fs::metadata(path).await {
      let size = meta.len();
      if let Err(e) = repo::build_metrics::upsert(
        pool,
        build.id,
        metric_names::OUTPUT_SIZE_BYTES,
        size as f64,
        metric_units::BYTES,
      )
      .await
      {
        tracing::warn!("Failed to save output size metric: {}", e);
        continue;
      }
      break;
    }
  }

  let Some(manager) = alert_manager else {
    return;
  };

  if manager.is_enabled()
    && let Ok(evaluation) =
      repo::evaluations::get(pool, build.evaluation_id).await
    && let Ok(jobset) = repo::jobsets::get(pool, evaluation.jobset_id).await
  {
    manager
      .check_and_alert(pool, Some(jobset.project_id), Some(jobset.id))
      .await;
  }
}

/// Runs a local `nix build` under a worker permit. `Ok(None)` means the
/// runner host cannot take the build (wrong system/features); the caller
/// requeues it.
#[expect(
  clippy::too_many_arguments,
  reason = "on-runner execution needs the full local build context"
)]
async fn run_on_runner(
  permit: OwnedSemaphorePermit,
  build: &Build,
  drv_path: &str,
  work_dir: &Path,
  timeout: Duration,
  live_log_path: &Path,
  extra_nix_args: &[String],
  runner_caps: &RunnerCaps,
) -> circus_common::error::Result<Option<BuildResult>> {
  let _permit = permit;
  if !dispatch::non_agent_execution_allowed(build.kind) {
    tracing::error!(
      build_id = %build.id,
      "refusing to execute an effect through the SSH/local runner path"
    );
    return Ok(None);
  }
  if !runner_caps.supports(build.system.as_deref(), build.scheduling_features())
  {
    tracing::warn!(
      build_id = %build.id,
      system = ?build.system,
      features = ?build.scheduling_features(),
      "the runner host lacks the required system/features; requeueing"
    );
    return Ok(None);
  }
  build_runner::run_nix_build(
    drv_path,
    work_dir,
    timeout,
    Some(live_log_path),
    extra_nix_args,
  )
  .await
  .map(Some)
}

#[tracing::instrument(
  skip(ctx, build, adopted, agent_handoff),
  fields(build_id = %build.id, job = %build.job_name)
)]
#[expect(
  clippy::significant_drop_tightening,
  reason = "the venue is moved into the match that runs the build"
)]
async fn run_build(
  ctx: BuildContext,
  build: &Build,
  adopted: Option<(Arc<AgentMeta>, SlotGuard)>,
  agent_handoff: &dispatch::AgentHandoff,
) -> misstep::Result<()> {
  let adopting = adopted.is_some();
  let venue = if let Some((meta, slot)) = adopted {
    dispatch::ExecutionReservation::Agent {
      snap: Box::new(meta.current_snapshot()),
      meta,
      slot,
      effect_context: None,
    }
  } else {
    // Reserve capacity before claiming the build so `running` means execution
    // can start immediately.
    let parked = Parked::new(&ctx.parked_builds, build.id);
    let venue =
      dispatch::reserve_venue(&ctx, build, build.system.as_deref()).await;
    drop(parked);
    // Unparked first, so a drain starting after this check waits for the build.
    let Some(venue) = venue.filter(|_| !ctx.draining.is_cancelled()) else {
      return Ok(());
    };
    venue
  };

  let BuildContext {
    pool,
    work_dir,
    nix_store_dir,
    timeout,
    max_silent_time,
    log_config,
    gc_config,
    notifications_config,
    notification_secret_key,
    signing_config,
    cache_config,
    cache_upload_config,
    nix_store,
    alert_manager,
    upload_semaphore,
    worker_semaphore,
    extra_nix_args,
    runner_caps,
    draining,
    parked_builds,
    ..
  } = ctx;
  let nix_store = nix_store.as_deref();
  let pool = &pool;
  let work_dir = work_dir.as_path();
  let nix_store_dir = nix_store_dir.as_path();
  let log_config = log_config.as_ref();
  let gc_config = gc_config.as_ref();
  let notifications_config = &notifications_config;
  let signing_config = signing_config.as_ref();
  let cache_config = cache_config.as_ref();
  let cache_upload_config = cache_upload_config.as_ref();
  let alert_manager = alert_manager.as_ref();

  let machine_id = match &venue {
    dispatch::ExecutionReservation::Agent { meta, .. } => meta.machine_id,
    dispatch::ExecutionReservation::Runner(_) => Uuid::nil(),
  };
  let claimed_build = if adopting {
    build.clone()
  } else if let Some(claimed) =
    repo::builds::start_with_agent(pool, build.id, machine_id).await?
  {
    claimed
  } else {
    tracing::debug!(build_id = %build.id, "Build already claimed, skipping");
    return Ok(());
  };

  // Normalize drv_path to an absolute store path: rows inserted manually or
  // via migration may have bare filenames. Without the leading slash nix
  // resolves the path relative to work_dir and fails.
  let normalized_drv_path;
  let drv_path: &str = if build.drv_path.starts_with('/') {
    &build.drv_path
  } else {
    tracing::warn!(
      drv_path = %build.drv_path,
      "drv_path missing store prefix, normalizing"
    );
    normalized_drv_path =
      format!("{}/{}", nix_store_dir.display(), build.drv_path);
    &normalized_drv_path
  };

  // Agents fetch the derivation from this store, so without it every agent
  // fails the build and the retry hides why.
  if matches!(fs::try_exists(drv_path).await, Ok(false)) {
    let msg = format!(
      "{drv_path} is no longer in the store. Restart the evaluation to \
       instantiate it again."
    );
    tracing::warn!(build_id = %build.id, "{msg}");
    let Some(aborted) = repo::builds::complete(
      pool,
      build.id,
      BuildStatus::Aborted,
      None,
      None,
      Some(&msg),
    )
    .await?
    else {
      return Ok(());
    };
    dispatch_build_finished_notification(
      pool,
      &aborted,
      notifications_config,
      notification_secret_key.as_deref(),
    )
    .await;
    return Ok(());
  }

  let project_context = get_project_for_build(pool, &claimed_build).await;
  let interval_rebuild = is_interval_rebuild(pool, build).await;
  let build_extra_nix_args = nix_args_for_build(
    &extra_nix_args,
    interval_rebuild,
    cache_args_for_build(
      cache_config,
      project_context.as_ref().map(|(p, _)| p),
    ),
  );

  if build.kind.is_effect() {
    // Ordinary output signing never includes derivation files or Effect inputs.
    let effect_roots = effect_cache_roots(drv_path).await?;
    match (nix_store, cache_upload_config.backend()) {
      (Some(cache), Some(CacheBackend::NixStore { config, .. })) => {
        // Inputs agents built are already in the cache store and absent here,
        // where nix would try to substitute them.
        let mut local = Vec::new();
        for root in &effect_roots {
          if matches!(fs::try_exists(root).await, Ok(true)) {
            local.push(root.clone());
          }
        }
        let failed = push_to_cache(
          &local,
          &config.admin_store_uri,
          None,
          None,
          Arc::clone(&upload_semaphore),
          cache_upload_config.upload_max_retries,
        )
        .await;
        if !failed.is_empty() {
          return Err(misstep::report!(
            "copying Effect inputs to the cache store failed: {}",
            failed.join(" ")
          ));
        }
        cache
          .publish(pool, build.id, None, &effect_roots, |_, _| true)
          .await?;
      },
      _ => {
        persist_closure_narinfos_with_nix(
          Path::new("nix"),
          pool,
          build.id,
          &effect_roots,
          signing_config,
          project_context.as_ref().map(|(project, _)| project.id),
        )
        .await?;
      },
    }
  }

  // Dispatch build started notification
  // If the project lookup fails, leave the at-most-once marker untouched.
  if let Some((project, commit_hash)) = project_context.as_ref() {
    match repo::builds::mark_started_notified(pool, build.id).await {
      Ok(true) => {
        circus_notification::dispatch_build_started(
          pool,
          &claimed_build,
          project,
          commit_hash,
          notifications_config,
          notification_secret_key.as_deref(),
        )
        .await;
      },
      Ok(false) => {},
      Err(e) => {
        tracing::warn!(
          build_id = %build.id,
          "failed to mark started_notified: {e}"
        );
      },
    }
  }

  tracing::info!(build_id = %build.id, job = %build.job_name, "Starting build");

  // Set up live log path
  let live_log_path =
    log_config.log_dir.join(format!("{}.active.log", build.id));
  let _ = fs::create_dir_all(&log_config.log_dir).await;
  // A reattached build keeps the log its agent sent before the restart, and
  // a fresh one starts over the log of a requeued attempt.
  if !adopting {
    let _ = fs::remove_file(&live_log_path).await;
  }

  let result = match venue {
    dispatch::ExecutionReservation::Agent {
      meta,
      snap,
      slot,
      effect_context,
    } => {
      let opts = dispatch::AgentDispatch {
        draining: &draining,
        timeout,
        max_silent_time,
        extra_nix_args: &build_extra_nix_args,
        upload: agent_upload(cache_upload_config),
      };
      let parked = Parked::new(&parked_builds, build.id);
      let agent_result = dispatch::run_on_agent(
        &meta,
        &snap,
        slot,
        effect_context,
        pool,
        build,
        drv_path,
        &live_log_path,
        &opts,
        adopting,
        agent_handoff,
      )
      .await;
      drop(parked);
      match agent_result {
        dispatch::AgentRunOutcome::Completed(result) => Ok(Some(result)),
        // The agent keeps building, and the next runner reattaches it.
        dispatch::AgentRunOutcome::VenueLost if draining.is_cancelled() => {
          return Ok(());
        },
        dispatch::AgentRunOutcome::VenueLost
          if dispatch::non_agent_execution_allowed(build.kind)
            && let Ok(permit) =
              Arc::clone(&worker_semaphore).try_acquire_owned() =>
        {
          run_on_runner(
            permit,
            build,
            drv_path,
            work_dir,
            timeout,
            &live_log_path,
            &build_extra_nix_args,
            &runner_caps,
          )
          .await
        },
        dispatch::AgentRunOutcome::VenueLost => Ok(None),
        dispatch::AgentRunOutcome::EffectQuarantined => return Ok(()),
      }
    },
    dispatch::ExecutionReservation::Runner(permit) => {
      run_on_runner(
        permit,
        build,
        drv_path,
        work_dir,
        timeout,
        &live_log_path,
        &build_extra_nix_args,
        &runner_caps,
      )
      .await
    },
  };

  // No venue executed the build, so hand it back to the queue. Only remove
  // the live log when requeuing succeeds, as cancelled or completed builds may
  // still need it.
  let result = match result {
    Ok(Some(r)) => Ok(r),
    Ok(None) => {
      match repo::builds::requeue(pool, build.id).await {
        Ok(Some(_)) => {
          let _ = fs::remove_file(&live_log_path).await;
        },
        Ok(None) => {
          tracing::debug!(
            build_id = %build.id,
            "build no longer running at requeue (cancelled or completed elsewhere)"
          );
          recover_unhanded_effect(
            pool,
            agent_handoff,
            build.kind,
            build.id,
            build.retry_count,
          )
          .await;
        },
        Err(e) => {
          tracing::warn!(build_id = %build.id, "Failed to requeue after venue loss: {e}");
        },
      }
      return Ok(());
    },
    Err(e) => Err(e),
  };

  // Initialize log storage
  let log_storage =
    LogStorage::new(log_config.log_dir.clone(), log_config.compress).ok();

  let effect_completion = if build.kind.is_effect() {
    let Some(machine_id) = claimed_build.agent_machine_id else {
      tracing::error!(
        build_id = %build.id,
        "Effect worker has no persisted agent assignment"
      );
      return Ok(());
    };
    let persisted = repo::builds::get(pool, build.id).await?;
    if persisted.agent_machine_id != Some(machine_id)
      || persisted.retry_count != claimed_build.retry_count
      || !persisted.status.is_terminal()
      || persisted.status == BuildStatus::Cancelled
    {
      tracing::warn!(
        build_id = %build.id,
        expected_machine_id = %machine_id,
        expected_attempt = claimed_build.retry_count,
        actual_machine_id = ?persisted.agent_machine_id,
        actual_attempt = persisted.retry_count,
        actual_status = persisted.status.as_db_str(),
        "Skipping stale Effect worker finalization"
      );
      return Ok(());
    }
    Some((machine_id, persisted.status))
  } else {
    None
  };

  match result {
    Ok(build_result) => {
      let log_path = if let Some(storage) = &log_storage {
        let result = if live_log_path.exists() {
          storage.finalize_log(&build.id).await
        } else {
          storage
            .write_log(&build.id, &build_result.stdout, &build_result.stderr)
            .await
        };
        match result {
          Ok(path) => Some(path.to_string_lossy().into_owned()),
          Err(e) => {
            tracing::warn!(build_id = %build.id, "Failed to store build log: {e}");
            None
          },
        }
      } else {
        None
      };

      if let Some((machine_id, authoritative_status)) = effect_completion {
        if !repo::builds::finalize_assigned_effect_attempt(
          pool,
          build.id,
          machine_id,
          claimed_build.retry_count,
          authoritative_status,
          log_path.as_deref(),
          None,
        )
        .await?
        {
          tracing::warn!(
            build_id = %build.id,
            machine_id = %machine_id,
            attempt = claimed_build.retry_count,
            status = authoritative_status.as_db_str(),
            "Effect attempt changed during worker finalization; ignoring stale \
             result"
          );
          return Ok(());
        }
        tracing::info!(
          build_id = %build.id,
          status = authoritative_status.as_db_str(),
          "Effect worker finalization completed"
        );
      } else if build_result.success {
        let output_paths =
          persisted_success_outputs(build.kind, &build_result.output_paths);
        // An agent copied the outputs into the cache store, not this one.
        let remote_store =
          nix_store.filter(|_| build_result.cache_upload_handled);
        // Build a reverse lookup map: path -> output_name
        // The outputs JSON is a HashMap<String, String> where keys are output
        // names and values are store paths. We need to match paths to
        // names correctly.
        let path_to_name: HashMap<String, String> = build
          .outputs
          .as_ref()
          .and_then(|v| v.as_object())
          .map(|obj| {
            obj
              .iter()
              .filter_map(|(name, path)| {
                path.as_str().map(|p| (p.to_string(), name.clone()))
              })
              .collect()
          })
          .unwrap_or_default();

        // Store build outputs in normalized table
        for (i, output_path) in output_paths.iter().enumerate() {
          let output_name =
            path_to_name.get(output_path).cloned().unwrap_or_else(|| {
              if i == 0 {
                "out".to_string()
              } else {
                format!("out{i}")
              }
            });

          if let Err(e) = repo::build_outputs::create(
            pool,
            build.id,
            &output_name,
            Some(output_path),
          )
          .await
          {
            tracing::warn!(
              build_id = %build.id,
              output_name = %output_name,
              "Failed to store build output: {e}"
            );
          }
        }

        // Register GC roots and create build products for each output
        for (i, output_path) in output_paths.iter().enumerate() {
          let output_name =
            path_to_name.get(output_path).cloned().unwrap_or_else(|| {
              if i == 0 {
                build.job_name.clone()
              } else {
                format!("{}-{i}", build.job_name)
              }
            });

          // Register GC root
          let mut gc_root_path = None;
          if remote_store.is_none()
            && let Ok(gc_roots) = GcRoots::new(
              gc_config.gc_roots_dir.clone(),
              nix_store_dir.to_path_buf(),
              gc_config.enabled,
            )
          {
            let gc_id = if i == 0 {
              build.id
            } else {
              uuid::Uuid::new_v4()
            };
            match gc_roots.register(&gc_id, output_path) {
              Ok(Some(link_path)) => {
                gc_root_path = Some(link_path.to_string_lossy().to_string());
              },
              Ok(None) => {},
              Err(e) => {
                tracing::warn!(build_id = %build.id, "Failed to register GC root: {e}");
              },
            }
          }

          // Get metadata from nix path-info
          let path_info = match remote_store {
            Some(cache) => {
              cache
                .path_info(output_path)
                .await
                .ok()
                .flatten()
                .map(|info| (info.nar_hash, info.nar_size as i64))
            },
            None => get_path_info(output_path).await,
          };
          let (sha256_hash, file_size) = match path_info {
            Some((hash, size)) => (Some(hash), Some(size)),
            None => (None, None),
          };

          let product =
            repo::build_products::create(pool, CreateBuildProduct {
              build_id: build.id,
              name: output_name,
              path: output_path.clone(),
              sha256_hash,
              file_size,
              content_type: None,
              is_directory: true,
            })
            .await?;

          // Update the build product with GC root path if registered
          if gc_root_path.is_some() {
            repo::build_products::set_gc_root_path(
              pool,
              product.id,
              gc_root_path.as_deref(),
            )
            .await?;
          }
        }

        // Sign outputs at build time
        let signed = if !should_process_success_outputs(build.kind) {
          false
        } else if remote_store.is_some() {
          repo::narinfo_cache::list_existing(pool, output_paths)
            .await
            .is_ok_and(|published| published.len() == output_paths.len())
        } else {
          sign_outputs(output_paths, signing_config).await
        };
        if signed
          && let Err(e) = repo::builds::mark_signed(pool, build.id).await
        {
          tracing::warn!(build_id = %build.id, "Failed to mark build as signed: {e}");
        }

        // Outputs an agent uploaded straight to S3 never reach this store.
        if should_process_success_outputs(build.kind)
          && (!build_result.cache_upload_handled || remote_store.is_some())
        {
          closure::record(pool, remote_store, build.id, output_paths).await;
        }

        if should_process_success_outputs(build.kind)
          && !build_result.cache_upload_handled
          && nix_store.is_none()
          && let Err(error) = persist_closure_narinfos(
            pool,
            build.id,
            output_paths,
            signing_config,
            project_context.as_ref().map(|(project, _)| project.id),
          )
          .await
        {
          tracing::warn!(
            build_id = %build.id,
            "failed to publish output closure narinfos: {error}"
          );
        }

        // Push to external binary cache if configured
        let upload_failed_paths = if should_process_success_outputs(build.kind)
          && cache_upload_config.enabled
          && !build_result.cache_upload_handled
          && let Some(backend) = cache_upload_config.backend()
        {
          let signing_key = signing_config
            .key_file
            .as_deref()
            .filter(|_| signing_config.enabled);
          let (store_uri, signing_key) = match backend {
            CacheBackend::NixStore { config, .. } => {
              (config.admin_store_uri.as_str(), None)
            },
            CacheBackend::S3 { store_uri, .. }
            | CacheBackend::Copy { store_uri } => (store_uri, signing_key),
          };
          // Rooted first, so a collection on the store host cannot take an
          // output between its copy and its root.
          let rooted = async {
            if let Some(cache) = nix_store {
              for output in output_paths {
                cache.root(pool, output).await?;
              }
            }
            Ok::<_, misstep::Report>(())
          }
          .await;
          let mut failed = match rooted {
            Ok(()) => {
              push_to_cache(
                output_paths,
                store_uri,
                cache_upload_config.s3.as_ref(),
                signing_key,
                Arc::clone(&upload_semaphore),
                cache_upload_config.upload_max_retries,
              )
              .await
            },
            Err(error) => {
              tracing::warn!(build_id = %build.id, "Failed to root outputs on the cache store: {error:#}");
              output_paths.to_vec()
            },
          };
          if failed.is_empty()
            && let Some(cache) = nix_store
            && let Err(error) =
              publish_local(pool, cache, build.id, drv_path, output_paths).await
          {
            tracing::warn!(build_id = %build.id, "Failed to publish to the cache store: {error:#}");
            failed = output_paths.to_vec();
          }
          failed
        } else {
          Vec::new()
        };

        if !upload_failed_paths.is_empty()
          && cache_upload_config.fail_build_on_upload_error
        {
          let msg = format!(
            "Cache upload failed for {} path(s): {}",
            upload_failed_paths.len(),
            upload_failed_paths.join(", "),
          );
          tracing::error!(build_id = %build.id, "{msg}");
          let Some(updated_build) = repo::builds::complete(
            pool,
            build.id,
            BuildStatus::Failed,
            log_path.as_deref(),
            None,
            Some(&msg),
          )
          .await?
          else {
            return Ok(());
          };
          dispatch_build_finished_notification(
            pool,
            &updated_build,
            notifications_config,
            notification_secret_key.as_deref(),
          )
          .await;
          return Ok(());
        }

        let primary_output = output_paths.first().map(String::as_str);

        if repo::builds::complete(
          pool,
          build.id,
          BuildStatus::Succeeded,
          log_path.as_deref(),
          primary_output,
          None,
        )
        .await?
        .is_none()
        {
          return Ok(());
        }

        if should_process_success_outputs(build.kind) {
          collect_metrics_and_alert(pool, build, output_paths, alert_manager)
            .await;
        }

        tracing::info!(build_id = %build.id, "Build completed successfully");
      } else {
        // Check if we should retry
        if build_result.transient
          && should_retry_failed_execution(
            build.kind,
            build.retry_count,
            build.max_retries,
          )
        {
          tracing::info!(
              build_id = %build.id,
              retry = build.retry_count + 1,
              max = build.max_retries,
              "Build failed on the machine, scheduling retry"
          );
          if !repo::builds::retry(pool, build.id).await? {
            return Ok(());
          }
          if let Err(e) = fs::remove_file(&live_log_path).await {
            tracing::debug!(build_id = %build.id, "Failed to remove retry live log: {e}");
          }
          return Ok(());
        }

        let failure_status = build_result
          .exit_code
          .map_or(BuildStatus::Failed, BuildStatus::from_exit_code);
        if repo::builds::complete(
          pool,
          build.id,
          failure_status,
          log_path.as_deref(),
          None,
          Some(&build_result.stderr),
        )
        .await?
        .is_none()
        {
          return Ok(());
        }

        if !build_result.transient
          && should_cache_failed_execution(build.kind)
          && let Err(e) = repo::failed_paths_cache::insert(
            pool,
            &build.drv_path,
            failure_status,
            build.id,
          )
          .await
        {
          tracing::warn!(
            build_id = %build.id,
            "Failed to cache failed path: {e}"
          );
        }

        tracing::warn!(build_id = %build.id, "Build failed: {:?}", failure_status);
      }
    },
    Err(e) => {
      let msg = e.to_string();

      let log_path = if let Some(storage) = &log_storage {
        match storage.write_log(&build.id, "", &msg).await {
          Ok(path) => Some(path.to_string_lossy().into_owned()),
          Err(e) => {
            tracing::warn!(build_id = %build.id, "Failed to write error log: {e}");
            None
          },
        }
      } else {
        None
      };
      if let Err(e) = fs::remove_file(&live_log_path).await {
        tracing::debug!(build_id = %build.id, "Failed to remove failed live log: {e}");
      }

      if build.kind.is_effect() {
        tracing::error!(
          build_id = %build.id,
          "Effect worker failed after agent handoff; connection-owned state \
           left authoritative: {msg}"
        );
        return Ok(());
      }
      if repo::builds::complete(
        pool,
        build.id,
        BuildStatus::Failed,
        log_path.as_deref(),
        None,
        Some(&msg),
      )
      .await?
      .is_none()
      {
        return Ok(());
      }
      tracing::error!(build_id = %build.id, "Build error: {msg}");
    },
  }

  // Dispatch notifications after build completion
  let updated_build = repo::builds::get(pool, build.id).await?;
  if updated_build.status.is_finished() {
    if !updated_build.kind.is_effect() {
      dispatch_build_finished_notification(
        pool,
        &updated_build,
        notifications_config,
        notification_secret_key.as_deref(),
      )
      .await;
    }

    auto_promote_channels_for_build(pool, &updated_build).await;
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use circus_common::models::{
    BinaryCacheUpstream,
    BinaryCacheUpstreams,
    BuildKind,
  };
  use circus_config::{CacheUploadConfig, S3CacheConfig};
  use data_encoding::HEXLOWER;

  use super::*;

  #[test]
  fn effects_never_retry_failed_execution_automatically() {
    assert!(should_retry_failed_execution(BuildKind::Build, 0, 1));
    assert!(!should_retry_failed_execution(BuildKind::Build, 1, 1));
    assert!(!should_retry_failed_execution(BuildKind::Effect, 0, 3));
  }

  #[test]
  fn effect_failures_never_enter_the_failed_paths_cache() {
    assert!(should_cache_failed_execution(BuildKind::Build));
    assert!(!should_cache_failed_execution(BuildKind::Effect));
  }

  #[test]
  fn effect_success_never_persists_signs_or_uploads_outputs() {
    let paths = vec!["/nix/store/example-output".to_owned()];
    assert_eq!(
      persisted_success_outputs(BuildKind::Build, &paths),
      paths.as_slice()
    );
    assert_eq!(
      persisted_success_outputs(BuildKind::Effect, &paths),
      Vec::<String>::new()
    );
    assert!(should_process_success_outputs(BuildKind::Build));
    assert!(!should_process_success_outputs(BuildKind::Effect));
  }

  #[test]
  fn cancelled_effect_is_released_only_before_agent_handoff() {
    assert!(should_release_unhanded_effect(BuildKind::Effect, false));
    assert!(!should_release_unhanded_effect(BuildKind::Effect, true));
    assert!(!should_release_unhanded_effect(BuildKind::Build, false));
  }

  #[test]
  fn effect_cache_uses_only_selected_input_outputs() {
    let drv_path = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-effect.drv";
    let parsed = serde_json::json!({
      "derivations": {
        drv_path: {
          "inputs": {
            "drvs": {
              "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-dependency.drv": {
                "outputs": ["out", "dev"]
              }
            }
          },
          "inputDrvs": {
            "/nix/store/cccccccccccccccccccccccccccccccc-legacy.drv": [
              "bin"
            ]
          }
        }
      },
      "version": 3
    });

    let bindings =
      parse_effect_input_bindings(parsed.to_string().as_bytes(), drv_path)
        .expect("parse Effect inputs");

    assert_eq!(
      bindings,
      BTreeMap::from([
        ("bin".to_owned(), vec![
          "/nix/store/cccccccccccccccccccccccccccccccc-legacy.drv".to_owned()
        ]),
        ("dev".to_owned(), vec![
          "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-dependency.drv"
            .to_owned()
        ]),
        ("out".to_owned(), vec![
          "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-dependency.drv"
            .to_owned()
        ]),
      ])
    );
  }

  #[test]
  fn test_canonical_nix_sha256_hash_accepts_common_formats() {
    let bytes = [7u8; 32];
    let nix32 = circus_nix::base32::encode_sha256(&bytes);
    let expected = format!("sha256:{nix32}");

    assert_eq!(
      canonical_nix_sha256_hash(&format!("sha256:{nix32}")).as_deref(),
      Some(expected.as_str())
    );
    assert_eq!(
      canonical_nix_sha256_hash(&format!("sha256:{}", HEXLOWER.encode(&bytes)))
        .as_deref(),
      Some(expected.as_str())
    );
    assert_eq!(
      canonical_nix_sha256_hash(&format!("sha256-{}", {
        use data_encoding::BASE64;
        BASE64.encode(&bytes)
      }))
      .as_deref(),
      Some(expected.as_str())
    );
  }

  #[test]
  fn test_parse_recursive_path_infos_canonicalizes_sri_nar_hashes() {
    let bytes = [11u8; 32];
    let sri_hash = {
      use data_encoding::BASE64;
      format!("sha256-{}", BASE64.encode(&bytes))
    };
    let expected_hash =
      format!("sha256:{}", circus_nix::base32::encode_sha256(&bytes));
    let parsed = serde_json::json!({
      "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-linux-6.18.33-valve2": {
        "narHash": sri_hash,
        "narSize": 1234,
        "references": [
          "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-glibc"
        ],
        "deriver": "/nix/store/cccccccccccccccccccccccccccccccc-linux.drv",
        "ca": null
      }
    });

    let infos = parse_recursive_path_infos(&parsed).expect("path infos");

    assert_eq!(infos.len(), 1);
    assert_eq!(
      infos[0].store_path,
      "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-linux-6.18.33-valve2"
    );
    assert_eq!(infos[0].nar_hash, expected_hash);
  }

  #[test]
  fn test_parse_recursive_path_infos_rejects_unsupported_hashes() {
    let parsed = serde_json::json!({
      "/nix/store/dddddddddddddddddddddddddddddddd-bad-hash": {
        "narHash": "md5:0123456789abcdef0123456789abcdef",
        "narSize": 99,
        "references": []
      }
    });

    let error =
      parse_recursive_path_infos(&parsed).expect_err("unsupported hash");

    assert!(error.to_string().contains("unsupported narHash"));
  }

  #[tokio::test]
  async fn test_persist_closure_narinfos_records_dependency_closure() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
      return;
    };

    circus_migrations::run_migrations(&url)
      .await
      .expect("migration failed");
    let pool = circus_common::build_pool(&url, 5).expect("failed to connect");

    let project = repo::projects::create(&pool, circus_common::CreateProject {
      name:            format!("closure-cache-{}", Uuid::new_v4().simple()),
      description:     None,
      repository_url:  "https://github.com/test/closure-cache".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
    })
    .await
    .expect("create project");
    let jobset = repo::jobsets::create(&pool, circus_common::CreateJobset {
      project_id:        project.id,
      name:              "main".to_string(),
      nix_expression:    "packages".to_string(),
      enabled:           None,
      flake_mode:        None,
      check_interval:    None,
      trigger_mode:      None,
      branch:            None,
      branch_pattern:    None,
      tag_pattern:       None,
      scheduling_shares: None,
      state:             None,
      keep_nr:           None,
      systems:           None,
      only_build_latest: None,
      path_filters:      None,
      build_timeout:     None,
    })
    .await
    .expect("create jobset");
    let evaluation =
      repo::evaluations::create(&pool, circus_common::CreateEvaluation {
        jobset_id:      jobset.id,
        commit_hash:    Uuid::new_v4().simple().to_string(),
        pr_number:      None,
        pr_head_branch: None,
        pr_base_branch: None,
        pr_action:      None,
      })
      .await
      .expect("create evaluation");
    let build = repo::builds::create(&pool, circus_common::CreateBuild {
      evaluation_id: evaluation.id,
      job_name: "closure-cache-job".to_string(),
      drv_path: format!(
        "/nix/store/{}-closure-cache-job.drv",
        "33333333333333333333333333333333"
      ),
      system: Some("x86_64-linux".to_string()),
      outputs: None,
      is_aggregate: None,
      constituents: None,
      is_fod: None,
      fod_hash: None,
      ..Default::default()
    })
    .await
    .expect("create build");

    let temp_dir = std::env::temp_dir()
      .join(format!("circus-closure-cache-{}", Uuid::new_v4().simple()));
    tokio::fs::create_dir_all(&temp_dir)
      .await
      .expect("create temp dir");
    let key_file = temp_dir.join("signing.key");
    let fake_nix = temp_dir.join("nix");

    let signing_key = "circus-test-1:\
                       OlzHrxDxaOpPjkL5uNXF77Xq4VRiz6Zy0LqlK6GCNqRX90gxFy2HSr/\
                       hxqdpc2VMU2UIlDOAEBv842MCsbPfgQ==";
    tokio::fs::write(&key_file, signing_key)
      .await
      .expect("write signing key");

    let output_store_hash = "11111111111111111111111111111111";
    let dep_store_hash = "22222222222222222222222222222222";
    let output_path = format!("/nix/store/{output_store_hash}-output");
    let dep_path = format!("/nix/store/{dep_store_hash}-dependency");
    let output_nar_bytes = [21u8; 32];
    let dep_nar_bytes = [22u8; 32];
    let output_sri = {
      use data_encoding::BASE64;
      format!("sha256-{}", BASE64.encode(&output_nar_bytes))
    };
    let dep_sri = {
      use data_encoding::BASE64;
      format!("sha256-{}", BASE64.encode(&dep_nar_bytes))
    };
    let output_nar_hash = format!(
      "sha256:{}",
      circus_nix::base32::encode_sha256(&output_nar_bytes)
    );
    let dep_nar_hash = format!(
      "sha256:{}",
      circus_nix::base32::encode_sha256(&dep_nar_bytes)
    );
    let path_info = serde_json::json!({
      output_path.clone(): {
        "narHash": output_sri,
        "narSize": 123,
        "references": [dep_path.clone()],
        "deriver": "/nix/store/44444444444444444444444444444444-output.drv",
        "ca": null
      },
      dep_path.clone(): {
        "narHash": dep_sri,
        "narSize": 45,
        "references": [],
        "deriver": serde_json::Value::Null,
        "ca": null
      }
    });
    tokio::fs::write(
      &fake_nix,
      format!("#!/bin/sh\ncat <<'JSON'\n{path_info}\nJSON\n"),
    )
    .await
    .expect("write fake nix");
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;

      let mut permissions = std::fs::metadata(&fake_nix)
        .expect("stat fake nix")
        .permissions();
      permissions.set_mode(0o755);
      std::fs::set_permissions(&fake_nix, permissions).expect("chmod fake nix");
    }

    persist_closure_narinfos_with_nix(
      &fake_nix,
      &pool,
      build.id,
      std::slice::from_ref(&output_path),
      &SigningConfig {
        enabled:    true,
        key_file:   Some(key_file),
        public_key: None,
      },
      Some(project.id),
    )
    .await
    .expect("persist closure narinfos");

    let output_row = repo::narinfo_cache::get(&pool, &output_path)
      .await
      .expect("output narinfo row");
    let dep_row = repo::narinfo_cache::get(&pool, &dep_path)
      .await
      .expect("dependency narinfo row");

    assert_eq!(output_row.build_id, Some(build.id));
    assert_eq!(output_row.project_id, Some(project.id));
    assert_eq!(output_row.nar_hash, output_nar_hash);
    assert_eq!(
      output_row.url,
      format!(
        "nar/{}.nar?hash={output_store_hash}",
        output_nar_hash
          .strip_prefix("sha256:")
          .expect("test nar hash should use sha256 prefix")
      )
    );
    assert_eq!(output_row.references, vec![dep_path.clone()]);
    assert!(output_row.sig.as_deref().is_some_and(|sig| {
      sig.starts_with("circus-test-1:") && sig.len() > "circus-test-1:".len()
    }));

    assert_eq!(dep_row.build_id, Some(build.id));
    assert_eq!(dep_row.project_id, Some(project.id));
    assert_eq!(dep_row.nar_hash, dep_nar_hash);
    assert_eq!(dep_row.references, Vec::<String>::new());
    assert!(dep_row.sig.as_deref().is_some_and(|sig| {
      sig.starts_with("circus-test-1:") && sig.len() > "circus-test-1:".len()
    }));

    let _ = repo::projects::delete(&pool, project.id).await;
    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
  }

  #[test]
  fn test_cache_args_use_project_cache_and_upstreams() {
    let cache_config = CacheConfig {
      enabled: true,
      cache_url: Some("https://ci.example.org/nix-cache/".to_string()),
      upstreams: vec![circus_config::BinaryCacheUpstream {
        url:        "https://global-cache.example.org/".to_string(),
        public_key: Some("global-1:key".to_string()),
      }],
      ..Default::default()
    };
    let project = Project {
      id:                     Uuid::new_v4(),
      name:                   "project-a".to_string(),
      description:            None,
      repository_url:         "https://example.org/project-a.git".to_string(),
      cache_enabled:          true,
      cache_url:              Some(
        "https://ci.example.org/projects/project-a/nix-cache/".to_string(),
      ),
      cache_upstreams:        BinaryCacheUpstreams(vec![BinaryCacheUpstream {
        url:        "https://cache.nixos.org/".to_string(),
        public_key: Some("cache.nixos.org-1:key".to_string()),
      }]),
      managed_declaratively:  false,
      allow_runtime_mutation: None,
      created_at:             jiff::Timestamp::now(),
      updated_at:             jiff::Timestamp::now(),
    };

    let args = cache_args_for_build(&cache_config, Some(&project));

    assert_eq!(
      args,
      vec![
        "--option",
        "extra-substituters",
        "https://ci.example.org/projects/project-a/nix-cache/ https://cache.nixos.org/",
        "--option",
        "extra-trusted-public-keys",
        "cache.nixos.org-1:key",
      ]
    );
  }

  #[test]
  fn test_cache_args_derive_project_cache_when_global_cache_disabled() {
    let cache_config = CacheConfig {
      enabled: false,
      cache_url: Some("https://ci.example.org/nix-cache/".to_string()),
      ..Default::default()
    };
    let project = Project {
      id:                     Uuid::new_v4(),
      name:                   "project-a".to_string(),
      description:            None,
      repository_url:         "https://example.org/project-a.git".to_string(),
      cache_enabled:          true,
      cache_url:              None,
      cache_upstreams:        BinaryCacheUpstreams::default(),
      managed_declaratively:  false,
      allow_runtime_mutation: None,
      created_at:             jiff::Timestamp::now(),
      updated_at:             jiff::Timestamp::now(),
    };

    let args = cache_args_for_build(&cache_config, Some(&project));

    assert_eq!(args, vec![
      "--option",
      "extra-substituters",
      "https://ci.example.org/projects/project-a/nix-cache/",
    ]);
  }

  #[test]
  fn test_cache_args_fall_back_to_global_cache_when_project_cache_disabled() {
    let cache_config = CacheConfig {
      enabled: true,
      cache_url: Some("https://ci.example.org/nix-cache/".to_string()),
      upstreams: vec![circus_config::BinaryCacheUpstream {
        url:        "https://global-cache.example.org/".to_string(),
        public_key: Some("global-1:key".to_string()),
      }],
      ..Default::default()
    };
    let project = Project {
      id:                     Uuid::new_v4(),
      name:                   "project-a".to_string(),
      description:            None,
      repository_url:         "https://example.org/project-a.git".to_string(),
      cache_enabled:          false,
      cache_url:              Some(
        "https://ci.example.org/projects/project-a/nix-cache/".to_string(),
      ),
      cache_upstreams:        BinaryCacheUpstreams(vec![BinaryCacheUpstream {
        url:        "https://cache.nixos.org/".to_string(),
        public_key: Some("cache.nixos.org-1:key".to_string()),
      }]),
      managed_declaratively:  false,
      allow_runtime_mutation: None,
      created_at:             jiff::Timestamp::now(),
      updated_at:             jiff::Timestamp::now(),
    };

    let args = cache_args_for_build(&cache_config, Some(&project));

    assert_eq!(args, vec![
      "--option",
      "extra-substituters",
      "https://ci.example.org/nix-cache/ https://global-cache.example.org/",
      "--option",
      "extra-trusted-public-keys",
      "global-1:key",
    ]);
  }

  #[test]
  fn test_build_s3_store_uri_no_config() {
    let result = build_s3_store_uri("s3://my-bucket", None);
    assert_eq!(result, "s3://my-bucket");
  }

  #[test]
  fn test_build_s3_store_uri_empty_config() {
    let cfg = S3CacheConfig::default();
    let result = build_s3_store_uri("s3://my-bucket", Some(&cfg));
    assert_eq!(result, "s3://my-bucket");
  }

  #[test]
  fn test_build_s3_store_uri_with_region() {
    let cfg = S3CacheConfig {
      region: Some("us-east-1".to_string()),
      ..Default::default()
    };
    let result = build_s3_store_uri("s3://my-bucket", Some(&cfg));
    assert_eq!(result, "s3://my-bucket?region=us-east-1");
  }

  #[test]
  fn test_build_s3_store_uri_with_prefix() {
    let cfg = S3CacheConfig {
      prefix: Some("nix-cache".to_string()),
      ..Default::default()
    };
    let result = build_s3_store_uri("s3://my-bucket/root", Some(&cfg));
    assert_eq!(result, "s3://my-bucket/root/nix-cache");
  }

  #[test]
  fn test_presigned_s3_upload_requires_explicit_credentials() {
    let missing_credentials = CacheUploadConfig {
      enabled: true,
      store_uri: Some("s3://my-bucket".to_string()),
      s3: Some(S3CacheConfig::default()),
      ..Default::default()
    };
    assert!(matches!(
      agent_upload(&missing_credentials),
      AgentUpload::StreamBack
    ));

    let ready = CacheUploadConfig {
      enabled: true,
      store_uri: Some("s3://my-bucket".to_string()),
      s3: Some(S3CacheConfig {
        access_key_id: Some("AKIA".to_string()),
        secret_access_key: Some("secret".to_string()),
        ..Default::default()
      }),
      ..Default::default()
    };
    assert!(matches!(
      agent_upload(&ready),
      AgentUpload::Presigned { .. }
    ));
  }

  #[test]
  fn test_build_s3_store_uri_with_endpoint_and_path_style() {
    let cfg = S3CacheConfig {
      endpoint_url: Some("https://minio.example.com".to_string()),
      use_path_style: true,
      ..Default::default()
    };
    let result = build_s3_store_uri("s3://my-bucket", Some(&cfg));
    assert!(result.starts_with("s3://my-bucket?"));
    assert!(result.contains("endpoint=https%3A%2F%2Fminio.example.com"));
    assert!(result.contains("use-path-style=true"));
  }

  #[test]
  fn test_build_s3_store_uri_all_params() {
    let cfg = S3CacheConfig {
      region: Some("eu-west-1".to_string()),
      endpoint_url: Some("https://s3.example.com".to_string()),
      use_path_style: true,
      ..Default::default()
    };
    let result = build_s3_store_uri("s3://cache-bucket", Some(&cfg));
    assert!(result.starts_with("s3://cache-bucket?"));
    assert!(result.contains("region=eu-west-1"));
    assert!(result.contains("endpoint=https%3A%2F%2Fs3.example.com"));
    assert!(result.contains("use-path-style=true"));
    // Verify params are joined with &
    assert_eq!(result.matches('&').count(), 2);
  }

  #[test]
  fn test_nix_args_for_interval_rebuild_adds_rebuild() {
    let args =
      nix_args_for_build(&["--print-build-logs".to_string()], true, Vec::new());
    assert_eq!(args, vec!["--print-build-logs", "--rebuild"]);
  }

  #[test]
  fn test_nix_args_for_interval_rebuild_does_not_duplicate() {
    let args = nix_args_for_build(&["--rebuild".to_string()], true, Vec::new());
    assert_eq!(args, vec!["--rebuild"]);
  }

  #[test]
  fn test_nix_args_for_source_build_keeps_base_args() {
    let args = nix_args_for_build(
      &["--print-build-logs".to_string()],
      false,
      Vec::new(),
    );
    assert_eq!(args, vec!["--print-build-logs"]);
  }
}
