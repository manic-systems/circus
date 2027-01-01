use std::{
  collections::HashSet,
  ffi::OsString,
  future::pending,
  path::{Path, PathBuf},
  sync::Arc,
  thread::Builder,
  time::{Duration, SystemTime},
};

use circus_common::{
  database::Database,
  gc_roots,
  log_storage::PARTIAL_LOG_PREFIX,
  models::AuthKind,
  repo,
};
use circus_config::{
  CacheBackend,
  CacheGcConfig,
  CacheUploadConfig,
  Config,
  EphemeralPoolConfig,
  GcConfig,
  HotConfig,
  RpcConfig,
  SigningConfig,
  public_key_from_secret,
};
use misstep::{ResultExt as _, report};
use pound::Parse;
use tokio::sync::{RwLock, oneshot};
use tokio_util::sync::CancellationToken;

use crate::{
  caps::RunnerCaps,
  gha::Autoscaler,
  nix_store::NixStoreCache,
  rpc,
  rpc::{AgentPool, server::ServerConfig as RpcServerConfig},
  runner_loop,
  worker::{ActiveBuilds, WorkerPool},
};

/// CI Queue Runner - Build dispatch and execution
#[derive(Parse)]
#[pound(name = "circus-queue-runner")]
struct Cli {
  /// Config file.
  #[pound(short, long, env = "CIRCUS_CONFIG_FILE", value_name = "FILE")]
  config: Option<PathBuf>,

  /// Local build workers. Overrides `[queue_runner].workers`.
  #[pound(short, long, min = 1)]
  workers: Option<usize>,
}

/// Run the Circus queue-runner CLI.
///
/// # Errors
///
/// Returns an error when configuration, database setup, or runner startup
/// fails.
pub fn run() -> misstep::Result<()> {
  run_from(std::env::args_os())
}

/// Run the Circus queue-runner CLI with explicit argv values.
///
/// # Errors
///
/// Returns an error when configuration, database setup, or runner startup
/// fails.
pub fn run_from<I, T>(args: I) -> misstep::Result<()>
where
  I: IntoIterator<Item = T>,
  T: Into<OsString> + Clone,
{
  misstep::install_panic_hook();
  circus_common::install_crypto_provider()?;

  let runtime = tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build()?;
  runtime.block_on(run_async(args))
}

async fn run_async<I, T>(args: I) -> misstep::Result<()>
where
  I: IntoIterator<Item = T>,
  T: Into<OsString> + Clone,
{
  let args = circus_config::cli_args(args)?;
  let cli = Cli::parse_from(args.iter().map(String::as_str));
  let config_path = cli.config.clone();

  let config = Config::load(cli.config.as_deref())?;
  circus_notification::validate_global_config(&config.notifications)?;
  circus_common::init_tracing(&config.tracing);
  circus_http::guard::allow_internal(&config.outbound.allow_internal)?;

  tracing::info!("Starting CI Queue Runner");

  let hot_config = Arc::new(RwLock::new(HotConfig::from_config(&config)));

  let log_config = config.logs;
  let gc_config = config.gc;
  let gc_config_for_loop = gc_config.clone();
  let signing_config = config.signing;
  if signing_config.enabled
    && let (Some(path), Some(expected)) =
      (&signing_config.key_file, &signing_config.public_key)
  {
    let secret = std::fs::read_to_string(path)
      .with_context(|| format!("read {}", path.display()))?;
    let derived = public_key_from_secret(secret.trim())
      .ok_or_else(|| report!("signing.key_file is not a Nix secret key"))?;
    if derived != *expected {
      return Err(report!(
        "signing.public_key does not match signing.key_file, which gives \
         {derived}"
      ));
    }
  }
  let signing_config_for_rpc = signing_config.clone();
  let cache_config = config.cache;
  let cache_gc_config = cache_config.gc.clone();
  let cache_upload_config = config.cache_upload;
  let cache_upload_for_rpc = cache_upload_config.clone();
  let cache_upload_for_gc = cache_upload_config.clone();
  let backend = cache_upload_config
    .enabled
    .then(|| cache_upload_config.backend())
    .flatten();
  let nix_store = match (backend, &signing_config.key_file) {
    (Some(CacheBackend::NixStore { config, .. }), Some(key_file)) => {
      Some(Arc::new(
        NixStoreCache::new(config, key_file)
          .await
          .context("set up the Nix store cache")?,
      ))
    },
    (Some(CacheBackend::NixStore { .. }), None) => {
      return Err(report!(
        "[cache_upload.nix_store] requires signing.key_file"
      ));
    },
    _ => None,
  };
  let qr_config = config.queue_runner;
  let ephemeral_pools = qr_config.ephemeral_pools.clone();
  let nix_store_dir = config.nix.store_dir;
  let store_dir_for_gc = nix_store_dir.clone();

  let workers = cli.workers.unwrap_or(qr_config.workers);
  let runner_caps = Arc::new(
    RunnerCaps::detect(
      workers > 0,
      qr_config.local_systems.clone(),
      qr_config.local_features.clone(),
    )
    .await,
  );
  tracing::info!(?runner_caps, "resolved local runner capabilities");
  let strict_errors = qr_config.strict_errors;
  let failed_paths_cache = qr_config.failed_paths_cache;
  let work_dir = qr_config.work_dir;
  let unsupported_timeout = qr_config.unsupported_timeout;
  let alert_config = config.notifications.alerts.clone();

  // Ensure the work directory exists
  tokio::fs::create_dir_all(&work_dir).await?;

  let database_url = config.database.url.clone();
  let db = Database::new(config.database).await?;

  // Clean up orphaned active logs from previous crashes
  cleanup_stale_logs(&log_config.log_dir, db.pool()).await;

  // Crash recovery for builder_sessions.connected: rows from any
  // previous runner instance are stale once we boot. The RPC accept
  // loop will flip each agent back to connected on register.
  match repo::builder_sessions::reset_all_connected(db.pool()).await {
    Ok(n) if n > 0 => {
      tracing::info!(reset = n, "cleared stale builder_sessions.connected");
    },
    Ok(_) => {},
    Err(e) => tracing::warn!("could not reset builder_sessions.connected: {e}"),
  }

  let signing_enabled = signing_config.enabled;
  let signing_key_file = signing_config.key_file.clone();

  // Agent pool must be constructed BEFORE the worker pool so the
  // scheduler can hand work to connected agents. The RPC server thread
  // is started further down; agents that register before the listener is
  // up simply reconnect via their supervisor loop.
  let agent_pool = AgentPool::new();
  let heartbeat_ttl = qr_config.rpc.as_ref().map_or_else(
    || Duration::from_mins(1),
    |c| Duration::from_secs(c.heartbeat_ttl_secs),
  );

  let worker_pool = Arc::new(WorkerPool::new(
    db.pool().clone(),
    workers,
    work_dir.clone(),
    nix_store_dir,
    Arc::clone(&hot_config),
    log_config,
    gc_config,
    signing_config,
    cache_config,
    cache_upload_config,
    nix_store.clone(),
    alert_config,
    Arc::clone(&agent_pool),
    runner_caps,
    heartbeat_ttl,
  ));

  {
    let hot = hot_config.read().await;
    let nc = &hot.notifications_config;
    tracing::info!(
        workers = workers,
        poll_interval = ?hot.poll_interval,
        build_timeout = ?hot.build_timeout,
        work_dir = %work_dir.display(),
        enable_retry_queue = nc.enable_retry_queue,
        notification_channels = ?circus_notification::global_channel_names(nc),
        signing_enabled = signing_enabled,
        signing_key_file = ?signing_key_file,
        signing_key_file_exists = signing_key_file.as_ref().is_some_and(|p| p.exists()),
        "Queue runner configured"
    );
  }

  let worker_pool_for_drain = Arc::clone(&worker_pool);

  if let Some(mut adoptions) = agent_pool.take_adoptions() {
    let worker_pool = Arc::clone(&worker_pool);
    tokio::spawn(async move {
      while let Some(adoption) = adoptions.recv().await {
        worker_pool.adopt(adoption);
      }
    });
  }

  let wakeup = Arc::new(tokio::sync::Notify::new());
  let listener_handle = circus_common::pg_notify::spawn_listener(
    &database_url,
    &[circus_common::pg_notify::CHANNEL_BUILDS_CHANGED],
    Arc::clone(&wakeup),
  );

  let active_builds = Arc::clone(worker_pool.active_builds());
  let drv_roots = drv_roots_dir(&gc_config_for_loop);
  let inflight_roots = Arc::new(rpc::drv_upload::InflightDrvRoots::default());

  // capnp-rpc lives in its own thread because its capabilities are
  // !Send; the rest of the queue-runner stays on the multi-threaded
  // runtime. The AgentPool (constructed above and shared with the
  // worker pool) bridges the boundary via per-agent channels.
  let github_app = qr_config
    .github_app
    .as_ref()
    .map(|app| circus_common::github_app::GithubApp::new(app).map(Arc::new))
    .transpose()?;
  let rpc_failure = if let Some(rpc_cfg) = qr_config.rpc.clone() {
    let drv_upload = Arc::new(rpc::drv_upload::DrvUploadContext::new(
      Arc::clone(&inflight_roots),
      drv_roots,
      store_dir_for_gc.clone(),
    ));
    Some(spawn_rpc_thread(
      rpc_cfg,
      work_dir,
      cache_upload_for_rpc,
      signing_config_for_rpc,
      nix_store.clone(),
      github_app,
      drv_upload,
      Arc::clone(&agent_pool),
      db.pool().clone(),
    )?)
  } else {
    tracing::info!(
      "[queue_runner.rpc] not set; agent path disabled, falling back to SSH \
       dispatch only"
    );
    None
  };
  let mut rpc_error = None;

  let gha_shutdown = CancellationToken::new();
  let gha_handles =
    start_autoscalers(ephemeral_pools, &gha_shutdown, db.pool(), &agent_pool);
  tokio::select! {
      result = runner_loop::run(db.pool().clone(), worker_pool, Arc::clone(&hot_config), wakeup, strict_errors, failed_paths_cache, unsupported_timeout) => {
          if let Err(e) = result {
              tracing::error!("Runner loop failed: {e}");
          }
      }
      () = gc_loops(gc_config_for_loop, store_dir_for_gc, inflight_roots, cache_gc_config, cache_upload_for_gc, nix_store, database_url.clone(), db.pool().clone()) => {}
      () = failed_paths_cleanup_loop(db.pool().clone(), Arc::clone(&hot_config), failed_paths_cache) => {}
      () = cancel_checker_loop(db.pool().clone(), active_builds) => {}
      () = notification_retry_loop(db.pool().clone(), Arc::clone(&hot_config)) => {}
      () = gerrit_verdict_loop(db.pool().clone(), Arc::clone(&hot_config)) => {}
      () = sighup_loop(Arc::clone(&hot_config), config_path) => {}
      () = heartbeat_loop(db.pool().clone(), qr_config.poll_interval) => {}
      () = revoked_agents_loop(&database_url, db.pool().clone(), Arc::clone(&agent_pool)) => {}
      error = rpc_thread_failure(rpc_failure) => {
          tracing::error!("Agent RPC listener died, exiting so systemd restarts the runner: {error}");
          rpc_error = Some(error);
      }
      () = shutdown_signal() => {
          tracing::info!("Shutdown signal received, draining in-flight builds...");
          gha_shutdown.cancel();
          worker_pool_for_drain.drain();
          worker_pool_for_drain.wait_for_drain().await;
          tracing::info!("All in-flight builds completed");
      }
  }

  for handle in gha_handles {
    handle.abort();
    let _ = handle.await;
  }

  listener_handle.abort();
  let _ = listener_handle.await;

  tracing::info!("Queue runner shutting down, closing database pool");
  db.close();

  rpc_error.map_or(Ok(()), Err)
}

/// Drops live connections whose joined identity an operator revoked.
async fn revoked_agents_loop(
  database_url: &str,
  pool: circus_common::PgPool,
  agents: Arc<AgentPool>,
) {
  let revoked = Arc::new(tokio::sync::Notify::new());
  circus_common::pg_notify::spawn_listener(
    database_url,
    &[circus_common::pg_notify::CHANNEL_AGENT_REVOKED],
    Arc::clone(&revoked),
  );

  #[expect(
    clippy::infinite_loop,
    reason = "intentional background listener loop"
  )]
  loop {
    revoked.notified().await;
    let joined = agents
      .snapshot_all()
      .into_iter()
      .filter(|agent| agent.auth_kind == AuthKind::Session)
      .map(|agent| agent.machine_id)
      .collect::<Vec<_>>();
    if joined.is_empty() {
      continue;
    }

    match repo::builder_sessions::revoked_among(&pool, &joined).await {
      Ok(machine_ids) => {
        for machine_id in machine_ids {
          if let Some(agent) = agents.get(&machine_id) {
            tracing::info!(name = %agent.name, %machine_id, "dropping revoked agent");
            agent.closed.cancel();
          }
        }
      },
      Err(error) => tracing::warn!("Failed to check revoked agents: {error}"),
    }
  }
}

async fn rpc_thread_failure(
  failure: Option<oneshot::Receiver<misstep::Report>>,
) -> misstep::Report {
  match failure {
    Some(receiver) => {
      receiver.await.unwrap_or_else(|_| {
        report!("agent RPC thread exited without reporting an error")
      })
    },
    None => pending().await,
  }
}

fn start_autoscalers(
  pools: Vec<EphemeralPoolConfig>,
  shutdown: &CancellationToken,
  pool: &circus_common::PgPool,
  agents: &Arc<AgentPool>,
) -> Vec<tokio::task::JoinHandle<()>> {
  if pools.is_empty() {
    tracing::info!("no ephemeral pools configured");
    return Vec::new();
  }

  pools
    .into_iter()
    .map(|pool_config| {
      let shutdown = shutdown.clone();
      let pool = pool.clone();
      let agents = Arc::clone(agents);
      let pool_name = pool_config.name.clone();
      tokio::spawn(async move {
        match Autoscaler::new(pool_config, pool, agents, shutdown).await {
          Ok(autoscaler) => autoscaler.run().await,
          Err(error) => {
            tracing::error!(
              %pool_name,
              %error,
              "GitHub Actions autoscaler disabled"
            );
          },
        }
      })
    })
    .collect()
}

#[expect(
  clippy::too_many_arguments,
  reason = "bundles independent GC loop configs"
)]
async fn gc_loops(
  roots: GcConfig,
  store_dir: PathBuf,
  inflight_roots: Arc<rpc::drv_upload::InflightDrvRoots>,
  cache: CacheGcConfig,
  upload: CacheUploadConfig,
  nix_store: Option<Arc<NixStoreCache>>,
  database_url: String,
  pool: circus_common::PgPool,
) {
  let drv_roots = drv_roots_dir(&roots);
  let max_age = Duration::from_secs(roots.max_age_days * 86400);
  tokio::join!(
    drv_roots_loop(
      pool.clone(),
      drv_roots.clone(),
      store_dir.clone(),
      max_age,
      Arc::clone(&inflight_roots),
    ),
    gc_loop(
      roots,
      drv_roots,
      store_dir,
      inflight_roots,
      database_url,
      pool.clone(),
    ),
    crate::cache_gc::run(cache, upload, nix_store, pool),
  );
}

const DRV_ROOTS_INTERVAL: Duration = Duration::from_mins(1);

/// Kept beside the output roots, whose age-based cleanup would otherwise
/// sweep them.
fn drv_roots_dir(gc: &GcConfig) -> PathBuf {
  gc.gc_roots_dir.with_file_name("circus-pending-drvs")
}

/// Root the derivations of pending and running builds, and of builds that
/// can still be restarted, so a GC before dispatch or restart cannot delete
/// them, whether or not circus GC is enabled.
async fn drv_roots_loop(
  pool: circus_common::PgPool,
  roots_dir: PathBuf,
  store_dir: PathBuf,
  max_age: Duration,
  inflight_roots: Arc<rpc::drv_upload::InflightDrvRoots>,
) {
  #![expect(clippy::infinite_loop, reason = "runs for the runner's lifetime")]
  let mut ticker = tokio::time::interval(DRV_ROOTS_INTERVAL);
  loop {
    ticker.tick().await;
    reconcile_drv_roots(
      &pool,
      &roots_dir,
      &store_dir,
      max_age,
      &inflight_roots,
    )
    .await;
  }
}

/// Serialized, so the minute loop cannot apply a stale snapshot over the
/// pre-GC pass and drop roots just before nix-collect-garbage.
async fn reconcile_drv_roots(
  pool: &circus_common::PgPool,
  roots_dir: &Path,
  store_dir: &Path,
  max_age: Duration,
  inflight_roots: &Arc<rpc::drv_upload::InflightDrvRoots>,
) {
  static RECONCILE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
  let _guard = RECONCILE.lock().await;
  // Snapshot time before the DB query so commits that release an in-flight pin
  // after this point remain protected across this pass.
  let query_started = std::time::Instant::now();
  let mut active =
    match repo::builds::list_rooted_drv_paths(pool, max_age).await {
      Ok(active) => active,
      Err(e) => {
        tracing::warn!("Failed to list pending derivations for GC roots: {e}");
        return;
      },
    };
  let inflight = Arc::clone(inflight_roots);
  let roots_dir = roots_dir.to_path_buf();
  let store_dir = store_dir.to_path_buf();
  let res = tokio::task::spawn_blocking(move || {
    inflight.reconcile_with(&roots_dir, &store_dir, query_started, &mut active)
  })
  .await;
  match res {
    Ok(Ok((added, removed))) if added + removed > 0 => {
      tracing::info!(added, removed, "Reconciled pending derivation GC roots");
    },
    Ok(Ok(_)) => {},
    Ok(Err(e)) => {
      tracing::warn!("Failed to reconcile pending derivation GC roots: {e}");
    },
    Err(e) => {
      tracing::warn!("Derivation GC root reconciliation task failed: {e}");
    },
  }
}

#[expect(clippy::too_many_arguments, reason = "RPC thread startup wiring")]
fn spawn_rpc_thread(
  cfg: RpcConfig,
  work_dir: PathBuf,
  cache_cfg: CacheUploadConfig,
  signing_cfg: SigningConfig,
  nix_store: Option<Arc<NixStoreCache>>,
  github_app: Option<Arc<circus_common::github_app::GithubApp>>,
  drv_upload: Arc<rpc::drv_upload::DrvUploadContext>,
  pool: Arc<AgentPool>,
  db_pool: circus_common::PgPool,
) -> misstep::Result<oneshot::Receiver<misstep::Report>> {
  let (failed_tx, failed_rx) = oneshot::channel();
  Builder::new()
    .name("circus-rpc".into())
    .spawn(move || {
      let error = match run_rpc_thread(
        &cfg,
        &work_dir,
        &cache_cfg,
        signing_cfg,
        nix_store,
        github_app,
        drv_upload,
        pool,
        db_pool,
      ) {
        Ok(()) => report!("agent RPC listener stopped accepting connections"),
        Err(error) => error,
      };
      let _ = failed_tx.send(error);
    })
    .context("spawn agent RPC thread")?;
  Ok(failed_rx)
}

#[expect(clippy::too_many_arguments, reason = "RPC thread startup wiring")]
fn run_rpc_thread(
  cfg: &RpcConfig,
  work_dir: &Path,
  cache_cfg: &CacheUploadConfig,
  signing_cfg: SigningConfig,
  nix_store: Option<Arc<NixStoreCache>>,
  github_app: Option<Arc<circus_common::github_app::GithubApp>>,
  drv_upload: Arc<rpc::drv_upload::DrvUploadContext>,
  pool: Arc<AgentPool>,
  db_pool: circus_common::PgPool,
) -> misstep::Result<()> {
  let rt = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()
    .context("build agent RPC runtime")?;
  let server_cfg = RpcServerConfig::from_user(cfg, work_dir)
    .context("agent RPC config")?
    .with_presigner_from(cache_cfg)
    .with_signing_key(
      signing_cfg
        .enabled
        .then_some(signing_cfg.key_file)
        .flatten(),
    )
    .with_nix_store(nix_store)
    .with_github_app(github_app)
    .with_drv_upload(drv_upload);
  let local = tokio::task::LocalSet::new();
  rt.block_on(local.run_until(rpc::serve(server_cfg, pool, db_pool)))
}

async fn cleanup_stale_logs(log_dir: &Path, pool: &circus_common::PgPool) {
  let Ok(mut entries) = tokio::fs::read_dir(log_dir).await else {
    return;
  };
  let mut stale = Vec::new();
  while let Ok(Some(entry)) = entries.next_entry().await {
    let name = entry.file_name().to_string_lossy().into_owned();
    if let Some(id) = name.strip_suffix(".active.log") {
      stale.push((uuid::Uuid::parse_str(id).ok(), entry.path()));
    } else if name.starts_with(PARTIAL_LOG_PREFIX) {
      stale.push((None, entry.path()));
    }
  }

  // An agent may still run the build and reattach it to this runner.
  let ids = stale
    .iter()
    .filter_map(|(id, _)| *id)
    .collect::<Vec<uuid::Uuid>>();
  let on_agent = match repo::builds::list_running_on_agent(pool, &ids).await {
    Ok(on_agent) => on_agent,
    Err(e) => {
      tracing::warn!(
        "listing builds still on agents failed, keeping logs: {e}"
      );
      return;
    },
  };
  for (id, path) in stale {
    if id.is_some_and(|id| on_agent.contains(&id)) {
      continue;
    }
    let _ = tokio::fs::remove_file(&path).await;
    tracing::info!("Removed stale log: {}", path.display());
  }
}

async fn gc_loop(
  gc_config: GcConfig,
  drv_roots: PathBuf,
  store_dir: PathBuf,
  inflight_roots: Arc<rpc::drv_upload::InflightDrvRoots>,
  database_url: String,
  pool: circus_common::PgPool,
) {
  if !gc_config.enabled {
    return pending().await;
  }
  let interval = Duration::from_secs(gc_config.cleanup_interval);
  let max_age = Duration::from_secs(gc_config.max_age_days * 86400);

  // Dashboard "Run GC now" requests arrive over PG NOTIFY and force a cycle.
  let manual_trigger = Arc::new(tokio::sync::Notify::new());
  circus_common::pg_notify::spawn_listener(
    &database_url,
    &[circus_common::pg_notify::CHANNEL_GC_REQUESTED],
    Arc::clone(&manual_trigger),
  );

  loop {
    let forced = tokio::select! {
      () = tokio::time::sleep(interval) => false,
      () = manual_trigger.notified() => {
        tracing::info!("Manual GC cycle requested from the dashboard");
        true
      },
    };

    // Collecting with an unknown pin set would delete pinned roots.
    let pinned_build_ids = match repo::builds::list_pinned_ids(&pool).await {
      Ok(ids) => ids,
      Err(e) => {
        tracing::warn!(
          "Skipping GC cycle, failed to fetch pinned build IDs: {e}"
        );
        continue;
      },
    };

    let (pinned_root_paths, mut protected_outputs) =
      match repo::build_products::list_pinned_for_gc(&pool).await {
        Ok(products) => {
          let root_paths = products
            .iter()
            .filter_map(|product| product.gc_root_path.as_deref())
            .map(PathBuf::from)
            .collect::<HashSet<PathBuf>>();
          let output_paths = products
            .iter()
            .map(|product| PathBuf::from(&product.path))
            .collect::<HashSet<PathBuf>>();
          (root_paths, output_paths)
        },
        Err(e) => {
          tracing::warn!(
            "Skipping GC cycle, failed to fetch pinned build products: {e}"
          );
          continue;
        },
      };

    let scan_started_at = SystemTime::now();
    let successful_roots = if gc_config.retains_successful_builds() {
      let rooted_paths = match gc_roots::rooted_output_paths(
        &gc_config.gc_roots_dir,
        &store_dir,
      ) {
        Ok(paths) => paths,
        Err(e) => {
          tracing::warn!(
            "Skipping GC cycle, failed to read rooted outputs: {e}"
          );
          continue;
        },
      };
      match repo::builds::successful_build_roots(
        &pool,
        gc_config.keep_successful_builds,
        &gc_config.project_keep_successful_builds,
        &rooted_paths,
      )
      .await
      {
        Ok(roots) => roots,
        Err(e) => {
          tracing::warn!(
            "Skipping GC cycle, failed to resolve successful build retention: \
             {e}"
          );
          continue;
        },
      }
    } else {
      repo::builds::SuccessfulBuildRoots::default()
    };

    protected_outputs.extend(successful_roots.keep_outputs);
    let removed_roots = match gc_roots::cleanup_old_roots(
      &gc_config.gc_roots_dir,
      max_age,
      &pinned_build_ids,
      &pinned_root_paths,
      &protected_outputs,
      &successful_roots.expire_roots,
      scan_started_at,
    ) {
      Ok(count) => {
        if count > 0 {
          tracing::info!(count, "Cleaned up old GC roots");
        }
        count
      },
      Err(e) => {
        tracing::error!("GC cleanup failed: {e}");
        0
      },
    };

    // A scheduled cycle only runs Nix GC when roots were removed.
    // A manual request always runs it.
    if removed_roots > 0 || forced {
      reconcile_drv_roots(
        &pool,
        &drv_roots,
        &store_dir,
        max_age,
        &inflight_roots,
      )
      .await;
      match tokio::process::Command::new("nix-collect-garbage")
        .output()
        .await
      {
        Ok(output) if output.status.success() => {
          tracing::info!("nix-collect-garbage completed");
        },
        Ok(output) => {
          let stderr = String::from_utf8_lossy(&output.stderr);
          tracing::warn!("nix-collect-garbage failed: {stderr}");
        },
        Err(e) => {
          tracing::warn!("Failed to run nix-collect-garbage: {e}");
        },
      }
    }
  }
}

async fn failed_paths_cleanup_loop(
  pool: circus_common::PgPool,
  hot_config: Arc<RwLock<HotConfig>>,
  enabled: bool,
) {
  if !enabled {
    return pending().await;
  }

  let interval = Duration::from_hours(1);
  #[expect(
    clippy::infinite_loop,
    reason = "intentional background cleanup loop"
  )]
  loop {
    tokio::time::sleep(interval).await;
    let ttl = hot_config.read().await.failed_paths_ttl;
    match circus_common::repo::failed_paths_cache::cleanup_expired(&pool, ttl)
      .await
    {
      Ok(count) if count > 0 => {
        tracing::info!(count, "Cleaned up expired failed paths cache entries");
      },
      Ok(_) => {},
      Err(e) => {
        tracing::error!("Failed paths cache cleanup failed: {e}");
      },
    }
  }
}

async fn cancel_checker_loop(
  pool: circus_common::PgPool,
  active_builds: ActiveBuilds,
) {
  let interval = Duration::from_secs(2);
  #[expect(
    clippy::infinite_loop,
    reason = "intentional background cancel check loop"
  )]
  loop {
    tokio::time::sleep(interval).await;

    let build_ids: Vec<uuid::Uuid> =
      active_builds.iter().map(|entry| *entry.key()).collect();

    if build_ids.is_empty() {
      continue;
    }

    match repo::builds::get_cancelled_among(&pool, &build_ids).await {
      Ok(cancelled_ids) => {
        for id in cancelled_ids {
          if let Some((_, token)) = active_builds.remove(&id) {
            tracing::info!(build_id = %id, "Triggering cancellation for running build");
            token.cancel();
          }
        }
      },
      Err(e) => {
        tracing::warn!("Failed to check for cancelled builds: {e}");
      },
    }
  }
}

/// Write a service heartbeat on every poll tick so the server's /health
/// endpoint can report queue-runner liveness.
async fn heartbeat_loop(
  pool: circus_common::PgPool,
  poll_interval_seconds: u64,
) {
  let interval = Duration::from_secs(poll_interval_seconds.max(1));
  // Emit one immediately so /health doesn't return "never reported" during
  // the first poll interval after startup.
  if let Err(e) = circus_common::service_heartbeat::record(
    &pool,
    circus_common::service_heartbeat::SERVICE_QUEUE_RUNNER,
    u32::try_from(poll_interval_seconds.min(u64::from(u32::MAX)))
      .unwrap_or(u32::MAX),
    Some(circus_common::version::long()),
  )
  .await
  {
    tracing::warn!("initial queue-runner heartbeat failed: {e}");
  }

  #[expect(
    clippy::infinite_loop,
    reason = "intentional background heartbeat loop"
  )]
  loop {
    tokio::time::sleep(interval).await;
    if let Err(e) = circus_common::service_heartbeat::record(
      &pool,
      circus_common::service_heartbeat::SERVICE_QUEUE_RUNNER,
      u32::try_from(poll_interval_seconds.min(u64::from(u32::MAX)))
        .unwrap_or(u32::MAX),
      Some(circus_common::version::long()),
    )
    .await
    {
      tracing::warn!("queue-runner heartbeat failed: {e}");
    }
  }
}

async fn sighup_loop(
  hot_config: Arc<RwLock<HotConfig>>,
  config_path: Option<PathBuf>,
) {
  #[expect(clippy::infinite_loop, reason = "intentional SIGHUP handler loop")]
  #[cfg(unix)]
  {
    use tokio::signal::unix::SignalKind;
    let mut sighup = match tokio::signal::unix::signal(SignalKind::hangup()) {
      Ok(s) => s,
      Err(e) => {
        tracing::warn!("Failed to install SIGHUP handler: {e}");
        return pending().await;
      },
    };
    loop {
      sighup.recv().await;
      tracing::info!("SIGHUP received, reloading configuration");
      match Config::load(config_path.as_deref()) {
        Ok(new_config) => {
          if let Err(e) = circus_notification::validate_global_config(
            &new_config.notifications,
          ) {
            tracing::error!("Failed to reload config on SIGHUP: {e:#}");
            continue;
          }
          let new_hot = HotConfig::from_config(&new_config);
          tracing::info!(
            poll_interval = ?new_hot.poll_interval,
            build_timeout = ?new_hot.build_timeout,
            "Hot config reloaded (workers and database settings require restart)"
          );
          *hot_config.write().await = new_hot;
        },
        Err(e) => {
          tracing::error!("Failed to reload config on SIGHUP: {e}");
        },
      }
    }
  }
  #[cfg(not(unix))]
  pending().await
}

const GERRIT_VERDICT_INTERVAL: Duration = Duration::from_secs(30);

async fn gerrit_verdict_loop(
  pool: circus_common::PgPool,
  hot_config: Arc<RwLock<HotConfig>>,
) {
  #![expect(clippy::infinite_loop, reason = "runs for the runner's lifetime")]
  let mut ticker = tokio::time::interval(GERRIT_VERDICT_INTERVAL);
  loop {
    ticker.tick().await;
    let secret_key = hot_config.read().await.notification_secret_key.clone();
    circus_notification::post_gerrit_verdicts(&pool, secret_key.as_deref())
      .await;
  }
}

async fn notification_retry_loop(
  pool: circus_common::PgPool,
  hot_config: Arc<RwLock<HotConfig>>,
) {
  let (enable_retry_queue, poll_interval, retention_days) = {
    let hot = hot_config.read().await;
    (
      hot.notifications_config.enable_retry_queue,
      Duration::from_secs(hot.notifications_config.retry_poll_interval),
      hot.notifications_config.retention_days,
    )
  };

  if !enable_retry_queue {
    return pending().await;
  }

  let cleanup_pool = pool.clone();
  tokio::spawn(async move {
    let cleanup_interval = Duration::from_hours(1);
    loop {
      tokio::time::sleep(cleanup_interval).await;
      match repo::notification_tasks::cleanup_old_tasks(
        &cleanup_pool,
        retention_days,
      )
      .await
      {
        Ok(count) if count > 0 => {
          tracing::info!(count, "Cleaned up old notification tasks");
        },
        Ok(_) => {},
        Err(e) => {
          tracing::error!("Notification task cleanup failed: {e}");
        },
      }
    }
  });

  #[expect(
    clippy::infinite_loop,
    reason = "intentional notification retry loop"
  )]
  loop {
    tokio::time::sleep(poll_interval).await;

    let tasks = match repo::notification_tasks::claim_pending(&pool, 10).await {
      Ok(t) => t,
      Err(e) => {
        tracing::warn!("Failed to claim pending notification tasks: {e}");
        continue;
      },
    };

    let secret_key = hot_config.read().await.notification_secret_key.clone();

    for task in tasks {
      match circus_notification::process_notification_task(
        &pool,
        &task,
        secret_key.as_deref(),
      )
      .await
      {
        Ok(()) => {
          if let Err(e) =
            repo::notification_tasks::mark_completed(&pool, task.id).await
          {
            tracing::error!(task_id = %task.id, "Failed to mark task as completed: {e}");
          } else {
            tracing::info!(
                task_id = %task.id,
                notification_type = %task.notification_type,
                attempts = task.attempts,
                "Notification task completed"
            );
          }
        },
        Err(err) => {
          if let Err(e) = repo::notification_tasks::mark_failed_and_retry(
            &pool, task.id, &err,
          )
          .await
          {
            tracing::error!(task_id = %task.id, "Failed to update task status: {e}");
          } else {
            let status_after = if task.attempts >= task.max_attempts {
              "failed permanently"
            } else {
              "scheduled for retry"
            };
            tracing::warn!(
                task_id = %task.id,
                notification_type = %task.notification_type,
                attempts = task.attempts,
                max_attempts = task.max_attempts,
                error = %err,
                status = status_after,
                "Notification task failed"
            );
          }
        },
      }
    }
  }
}

async fn shutdown_signal() {
  #[expect(
    clippy::expect_used,
    reason = "signal handler install failure indicates a broken runtime; \
              panicking is appropriate"
  )]
  let ctrl_c = async {
    tokio::signal::ctrl_c()
      .await
      .expect("failed to install Ctrl+C handler");
  };

  #[cfg(unix)]
  #[expect(
    clippy::expect_used,
    reason = "signal handler install failure indicates a broken runtime; \
              panicking is appropriate"
  )]
  let terminate = async {
    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
      .expect("failed to install SIGTERM handler")
      .recv()
      .await;
  };

  #[cfg(not(unix))]
  let terminate = pending::<()>();

  tokio::select! {
      () = ctrl_c => {},
      () = terminate => {},
  }
}
