//! Connect to the runner, register, and run the per-connection event loop.
//!
//! capnp-rpc on the agent side is two halves:
//!
//! 1. The agent calls `runner.register(info, builder)` once after connecting.
//!    The `builder` is a capability we host so the runner can push work into
//!    us. The `session` capability we get back is for outbound heartbeats.
//!
//! 2. Concurrent with that, we accept whatever `Builder.assign` calls the
//!    runner makes. Each `assign` spawns one `crate::build::run` task; the
//!    completion is reported via the `result` sink the runner passed in.

use std::{
  cell::OnceCell,
  collections::HashMap,
  fmt::Write,
  path::{Path, PathBuf},
  rc::Rc,
  sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
  },
  time::{Duration, Instant},
};

use capnp::capability::Promise;
use capnp_rpc::{RpcSystem, rpc_twoparty_capnp, twoparty};
use circus_proto::{
  PROTO_VERSION,
  agent_info,
  agent_session,
  builder,
  heartbeat,
  log_sink,
  output_sink,
  pressure_state,
  result_sink,
  runner,
};
use misstep::{ResultExt as _, bail, report};
use parking_lot::Mutex;
use tokio::net::TcpStream;
use tokio_util::{
  compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _},
  sync::CancellationToken,
  task::AbortOnDropHandle,
};
use uuid::Uuid;

use crate::{
  build,
  config::{Agent, EffectsConfig, EphemeralConfig, TlsConfig},
  effect,
  psi,
  sandbox::NixTool,
};

/// Open a connection and run it to completion.
///
/// Returns when the runner disconnects or the local builder side fails.
/// The caller (`main`) implements reconnect with backoff.
///
/// # Errors
///
/// Network or RPC errors. Connection-time errors (`connect`, `register`)
/// are bubbled; mid-stream errors land in tracing and end the function.
#[expect(
  clippy::future_not_send,
  reason = "capnp futures are not Send; agent uses a single-threaded runtime"
)]
pub async fn run_once(
  builds: &Arc<Builds>,
  cfg: &Agent,
  machine_id: Option<Uuid>,
) -> misstep::Result<()> {
  let mut rpc = builds.endpoint.dial().await?;

  let runner_cap: runner::Client =
    rpc.bootstrap(rpc_twoparty_capnp::Side::Server);
  let disconnector = rpc.get_disconnector();

  let lifecycle = builds.lifecycle.clone();
  if let Some(machine_id) = machine_id {
    builds.machine_id.get_or_init(|| machine_id.to_string());
  }
  let inflight = builds
    .running
    .lock()
    .iter()
    .filter(|(_, link)| !link.effect)
    .map(|(id, _)| *id)
    .collect::<Vec<_>>();
  let local_builder: builder::Client = capnp_rpc::new_client(BuilderImpl {
    inner:      Arc::clone(builds),
    runner_cap: runner_cap.clone(),
  });

  let mut rpc_join = tokio::task::spawn_local(async move {
    if let Err(e) = rpc.await {
      tracing::warn!("rpc system ended: {e}");
    }
  });

  verify_runner_version(&runner_cap).await?;
  let (session, assigned) =
    register(&runner_cap, cfg, machine_id, &inflight, local_builder).await?;
  if let Some(expected) = machine_id
    && expected != assigned
  {
    bail!("runner registered machine {assigned}, expected {expected}");
  }
  builds.machine_id.get_or_init(|| assigned.to_string());
  tracing::info!(machine_id = %assigned, "registered with runner");

  let mut heartbeat_join = spawn_heartbeat(
    session,
    Duration::from_secs(cfg.heartbeat_interval_secs.max(1)),
    cfg.work_dir.clone(),
  );

  // Ephemeral: a monitor drains and exits on the limits. Persistent: run until
  // the connection ends.
  if let (Some(eph), Some(lc)) = (cfg.ephemeral.as_ref(), lifecycle.as_ref()) {
    let quit = CancellationToken::new();
    let monitor = tokio::task::spawn_local(ephemeral_monitor(
      eph.clone(),
      Arc::clone(lc),
      quit.clone(),
    ));
    tokio::select! {
      _ = &mut rpc_join => {
        tracing::info!("connection ended before ephemeral limits");
      },
      _ = &mut heartbeat_join => {},
      () = quit.cancelled() => {
        drain_inflight().await;
      },
    }
    monitor.abort();
  } else {
    tokio::select! {
      _ = &mut rpc_join => {},
      _ = &mut heartbeat_join => {},
    }
  }

  heartbeat_join.abort();
  if !builds.stop_effects(EFFECT_STOP_GRACE).await {
    tracing::warn!("effects still running after the connection ended");
  }
  // A half-open socket never completes the graceful disconnect.
  let _ = tokio::time::timeout(DISCONNECT_GRACE, disconnector).await;
  rpc_join.abort();
  Ok(())
}

/// Trade the configured join token for a runner-issued machine ID and session
/// token.
///
/// # Errors
///
/// Network or RPC errors, or the runner refusing the join.
#[expect(
  clippy::future_not_send,
  reason = "capnp futures are not Send; agent uses a single-threaded runtime"
)]
pub async fn join(cfg: &Agent) -> misstep::Result<(Uuid, String)> {
  let endpoint = Endpoint::from_config(cfg)?;
  let mut rpc = endpoint.dial().await?;
  let runner_cap: runner::Client =
    rpc.bootstrap(rpc_twoparty_capnp::Side::Server);
  let disconnector = rpc.get_disconnector();
  let rpc_join = tokio::task::spawn_local(async move {
    if let Err(e) = rpc.await {
      tracing::warn!("rpc system ended: {e}");
    }
  });

  let joined = async {
    verify_runner_version(&runner_cap).await?;
    let mut req = runner_cap.join_request();
    {
      let mut info = req.get().init_info();
      info.set_hostname(read_hostname().as_str());
      info.set_name(cfg.name.as_str());
      info.set_proto_version(PROTO_VERSION);
      info.set_join_token(cfg.join_token.as_str());
    }
    let response = req.send().promise.await.map_err(|error| {
      if error.kind == capnp::ErrorKind::Unimplemented {
        report!("runner does not support join tokens")
      } else {
        report!("join: {error}")
      }
    })?;
    let payload = response.get().context("join response")?;
    let machine_id = Uuid::parse_str(payload.get_machine_id()?.to_str()?)
      .context("runner returned an invalid machine ID")?;
    let token = payload.get_session_token()?.to_str()?.to_owned();
    Ok::<_, misstep::Report>((machine_id, token))
  }
  .await;

  let _ = tokio::time::timeout(DISCONNECT_GRACE, disconnector).await;
  rpc_join.abort();
  joined
}

/// Wait for in-flight builds to finish before disconnecting (new work is
/// already refused). Bounded; anything still running when the grace expires is
/// recovered by the runner's orphan sweeper.
async fn drain_inflight() {
  const DRAIN_GRACE: Duration = Duration::from_mins(5);
  let deadline = Instant::now() + DRAIN_GRACE;
  let mut ticker = tokio::time::interval(Duration::from_secs(1));
  loop {
    let running = JOB_COUNTER.load(Ordering::Relaxed);
    if running == 0 {
      tracing::info!("ephemeral: drained; disconnecting");
      return;
    }
    if Instant::now() >= deadline {
      tracing::warn!(
        running,
        "ephemeral: drain grace expired with builds still running; \
         disconnecting anyway (runner will requeue)"
      );
      return;
    }
    ticker.tick().await;
  }
}

/// Where the runner listens, kept so uploads can open their own connections.
struct Endpoint {
  host: String,
  port: u16,
  tls:  Option<TlsConfig>,
}

impl Endpoint {
  fn from_config(cfg: &Agent) -> misstep::Result<Self> {
    let (host, port, want_tls) = parse_endpoint(&cfg.runner_url)?;
    let tls = (want_tls || cfg.tls.is_some())
      .then(|| cfg.tls.clone().unwrap_or_default());
    Ok(Self { host, port, tls })
  }

  async fn dial(&self) -> misstep::Result<RpcSystem<rpc_twoparty_capnp::Side>> {
    let Self { host, port, tls } = self;
    tracing::info!(host = %host, port, tls = tls.is_some(), "dialing runner");
    let socket = TcpStream::connect((host.as_str(), *port))
      .await
      .with_context(|| format!("connect to runner {host}:{port}"))?;
    let _ = socket.set_nodelay(true);

    // Both arms erase to the same `RpcSystem` through `Box<dyn>` and the
    // tokio-util compat adapters, so TLS is a runtime choice.
    let rpc = if let Some(tls) = tls {
      let connector = crate::tls::build_client_connector(tls)?;
      let server_name =
        rustls::pki_types::ServerName::try_from(host.clone())
          .map_err(|e| report!("invalid server name {host}: {e}"))?;
      let stream = connector.connect(server_name, socket).await?;
      let (rh, wh) = tokio::io::split(stream);
      let network = twoparty::VatNetwork::new(
        rh.compat(),
        wh.compat_write(),
        rpc_twoparty_capnp::Side::Client,
        capnp::message::ReaderOptions::default(),
      );
      RpcSystem::new(Box::new(network), None)
    } else {
      let (read_half, write_half) = socket.into_split();
      let network = twoparty::VatNetwork::new(
        read_half.compat(),
        write_half.compat_write(),
        rpc_twoparty_capnp::Side::Client,
        capnp::message::ReaderOptions::default(),
      );
      RpcSystem::new(Box::new(network), None)
    };
    Ok(rpc)
  }
}

fn parse_endpoint(url: &str) -> misstep::Result<(String, u16, bool)> {
  let has_scheme = url.contains("://");
  let normalized = if has_scheme {
    url.to_owned()
  } else {
    format!("circus://{url}")
  };
  let parsed = url::Url::parse(&normalized)
    .with_context(|| format!("invalid runner_url: {url}"))?;
  let scheme = parsed.scheme();
  let tls = matches!(scheme, "circus+tls");
  if !matches!(scheme, "circus" | "circus+tls") {
    bail!("unsupported runner_url scheme: {scheme}");
  }
  let host = parsed
    .host_str()
    .ok_or_else(|| report!("missing host in runner_url"))?
    .to_owned();
  let port = parsed
    .port()
    .ok_or_else(|| report!("missing port in runner_url"))?;
  Ok((host, port, tls))
}

pub(crate) fn validate_effect_transport(cfg: &Agent) -> misstep::Result<()> {
  validate_effect_transport_parts(
    &cfg.runner_url,
    cfg.effects.as_ref(),
    cfg.ephemeral.is_some(),
    cfg.tls.is_some(),
  )
}

fn validate_effect_transport_parts(
  runner_url: &str,
  effects: Option<&EffectsConfig>,
  ephemeral: bool,
  tls_configured: bool,
) -> misstep::Result<()> {
  let Some(effects) = effects.filter(|_| !ephemeral) else {
    return Ok(());
  };
  if effects.allow_insecure_transport {
    tracing::warn!(
      "UNSAFE: effects are enabled over unauthenticated plaintext RPC"
    );
    return Ok(());
  }
  let (_, _, tls) = parse_endpoint(runner_url)?;
  if !tls && !tls_configured {
    bail!(
      "effects require a circus+tls:// runner_url; allow_insecure_transport \
       is unsafe and only for isolated tests"
    );
  }
  Ok(())
}

async fn verify_runner_version(
  runner_cap: &runner::Client,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let response = runner_cap
    .version_request()
    .send()
    .promise
    .await
    .context("version")?;
  let payload = response.get().context("version response")?;
  let proto = payload.get_proto()?.to_str()?;
  if proto != PROTO_VERSION {
    bail!("proto mismatch: runner={proto} agent={PROTO_VERSION}");
  }
  Ok(())
}

async fn register(
  runner_cap: &runner::Client,
  cfg: &Agent,
  machine_id: Option<Uuid>,
  inflight: &[Uuid],
  local_builder: builder::Client,
) -> misstep::Result<(agent_session::Client, Uuid)> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut req = runner_cap.register_request();
  let mut params = req.get();
  fill_info(params.reborrow().init_info(), cfg, machine_id, inflight);
  params.set_builder(local_builder);
  let response = req.send().promise.await.context("register")?;
  let payload = response.get().context("register response")?;
  let reply = payload.get_machine_id()?.to_str()?;
  // Runners that predate minted IDs leave the result empty.
  let assigned = match machine_id {
    Some(sent) if reply.is_empty() => sent,
    _ => {
      Uuid::parse_str(reply).context("runner sent a malformed machine ID")?
    },
  };
  Ok((payload.get_session()?, assigned))
}

fn fill_info(
  mut info: agent_info::Builder<'_>,
  cfg: &Agent,
  machine_id: Option<Uuid>,
  inflight: &[Uuid],
) {
  let hostname = read_hostname();
  info.set_hostname(hostname.as_str());
  info.set_name(cfg.name.as_str());
  if let Some(machine_id) = machine_id {
    info.set_machine_id(machine_id.to_string().as_str());
  }
  info.set_speed_factor(cfg.speed_factor);
  info.set_cpu_count(num_cpus() as u32);
  info.set_max_jobs(cfg.max_jobs);
  info.set_proto_version(PROTO_VERSION);
  info.set_auth_token(cfg.auth_token.as_str());
  info.set_ephemeral(cfg.ephemeral.is_some());
  info.set_effects(
    persistent_effects_config(cfg.effects.clone(), cfg.ephemeral.is_some())
      .is_some(),
  );
  {
    let mut ids = info.reborrow().init_inflight(inflight.len() as u32);
    for (i, id) in inflight.iter().enumerate() {
      ids.set(i as u32, id.to_string().as_str());
    }
  }

  {
    let mut sys = info.reborrow().init_systems(cfg.systems.len() as u32);
    for (i, s) in cfg.systems.iter().enumerate() {
      sys.set(i as u32, s.as_str());
    }
  }
  {
    let mut feats = info
      .reborrow()
      .init_supported_features(cfg.supported_features.len() as u32);
    for (i, s) in cfg.supported_features.iter().enumerate() {
      feats.set(i as u32, s.as_str());
    }
  }
  {
    let mut feats = info
      .reborrow()
      .init_mandatory_features(cfg.mandatory_features.len() as u32);
    for (i, s) in cfg.mandatory_features.iter().enumerate() {
      feats.set(i as u32, s.as_str());
    }
  }
}

fn persistent_effects_config(
  effects: Option<EffectsConfig>,
  ephemeral: bool,
) -> Option<EffectsConfig> {
  if ephemeral { None } else { effects }
}

/// Best-effort hostname read.
fn read_hostname() -> String {
  sysinfo::System::host_name().unwrap_or_else(|_| "unknown".into())
}

fn num_cpus() -> usize {
  std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

/// Unanswered heartbeat intervals before the runner is presumed gone.
const HEARTBEAT_MISSES: u32 = 3;
const DISCONNECT_GRACE: Duration = Duration::from_secs(5);

/// Frees the job slot when a runner stops acking output chunks.
const OUTPUT_WRITE_TIMEOUT: Duration = Duration::from_mins(5);

fn spawn_heartbeat(
  session: agent_session::Client,
  interval: Duration,
  work_dir: PathBuf,
) -> tokio::task::JoinHandle<()> {
  tokio::task::spawn_local(async move {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
      ticker.tick().await;
      match tokio::time::timeout(
        interval.saturating_mul(HEARTBEAT_MISSES),
        send_heartbeat(&session, &work_dir),
      )
      .await
      {
        Ok(Ok(())) => {},
        Ok(Err(e)) => {
          tracing::warn!("heartbeat failed: {e}, dropping connection");
          break;
        },
        Err(_) => {
          tracing::warn!("heartbeat unanswered, dropping connection");
          break;
        },
      }
    }
  })
}

async fn send_heartbeat(
  session: &agent_session::Client,
  work_dir: &Path,
) -> Result<(), capnp::Error> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut req = session.heartbeat_request();
  let mut ping: heartbeat::Builder<'_> = req.get().init_ping();
  let load = read_loadavg();
  ping.set_load1(load.0);
  ping.set_load5(load.1);
  ping.set_load15(load.2);
  ping.set_current_jobs(JOB_COUNTER.load(Ordering::Relaxed));
  let mem = read_meminfo();
  ping.set_mem_total(mem.0);
  ping.set_mem_used(mem.1);
  ping.set_store_free(fs_available_bytes(Path::new("/nix/store")));
  ping.set_build_dir_free(fs_available_bytes(work_dir));

  let snap = psi::read();
  let mut p: pressure_state::Builder = ping.reborrow().init_pressure();
  p.set_cpu_avg10(snap.cpu_avg10);
  p.set_mem_avg10(snap.mem_avg10);
  p.set_io_avg10(snap.io_avg10);
  p.set_cpu_avg60(snap.cpu_avg60);
  p.set_mem_avg60(snap.mem_avg60);
  p.set_io_avg60(snap.io_avg60);

  req.send().promise.await?;
  Ok(())
}

fn read_loadavg() -> (f32, f32, f32) {
  let load = sysinfo::System::load_average().unwrap_or_default();
  (load.one as f32, load.five as f32, load.fifteen as f32)
}

fn read_meminfo() -> (u64, u64) {
  let Ok(mut system) = sysinfo::System::new() else {
    return (0, 0);
  };
  system.refresh_memory();
  let total = system.total_memory();
  (total, total.saturating_sub(system.available_memory()))
}

fn fs_available_bytes(path: &Path) -> u64 {
  nix::sys::statvfs::statvfs(path).map_or(0, |stat| {
    #[cfg(target_os = "macos")]
    {
      u64::from(stat.blocks_available()).saturating_mul(stat.fragment_size())
    }
    #[cfg(not(target_os = "macos"))]
    {
      stat.blocks_available().saturating_mul(stat.fragment_size())
    }
  })
}

/// Below this, a second TLS handshake costs more than sharing the session.
const OWN_CONNECTION_MIN_BYTES: u64 = 8 * 1024 * 1024;

/// Well under the runner's `MAX_CLOSURE_PATHS` bound per `missing` call.
const MISSING_QUERY_PATHS: usize = 8192;

/// Process-global counter for concurrent builds. Bumped on `assign`,
/// dropped on result. Exposed in heartbeats.
static JOB_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Shared lifecycle state for an ephemeral session; `None` for persistent
/// agents. The builder records activity, the monitor reads it.
struct Lifecycle {
  /// Builds that have reported a result this session.
  completed:   AtomicU32,
  /// Builds accepted this session, capped at `max_builds`.
  accepted:    AtomicU32,
  /// Exit after this many accepted builds. `None` = unbounded.
  max_builds:  Option<u32>,
  /// Set on exit so `assign` refuses further work while draining.
  draining:    AtomicBool,
  /// Last assign/completion time; seeded to connect time so an idle agent
  /// still hits the idle limit.
  last_active: Mutex<Instant>,
}

impl Lifecycle {
  fn new(max_builds: Option<u32>) -> Self {
    Self {
      completed: AtomicU32::new(0),
      accepted: AtomicU32::new(0),
      max_builds,
      draining: AtomicBool::new(false),
      last_active: Mutex::new(Instant::now()),
    }
  }

  fn touch(&self) {
    *self.last_active.lock() = Instant::now();
  }

  fn is_draining(&self) -> bool {
    self.draining.load(Ordering::Relaxed)
  }

  /// Reserve one build against `max_builds`, draining at the cap so the
  /// agent never accepts one past it.
  fn reserve_build(&self) -> bool {
    if self.is_draining() {
      return false;
    }
    let Some(max) = self.max_builds else {
      return true;
    };
    let prev = self.accepted.fetch_add(1, Ordering::AcqRel);
    if prev >= max {
      self.accepted.fetch_sub(1, Ordering::AcqRel);
      self.draining.store(true, Ordering::Relaxed);
      return false;
    }
    if prev + 1 >= max {
      self.draining.store(true, Ordering::Relaxed);
    }
    true
  }
}

/// Cancel `quit` once an exit condition is reached (max builds, lifetime, or
/// idle), setting `draining` first so no further work is accepted.
async fn ephemeral_monitor(
  eph: EphemeralConfig,
  lifecycle: Arc<Lifecycle>,
  quit: CancellationToken,
) {
  let start = Instant::now();
  let mut ticker = tokio::time::interval(Duration::from_secs(1));
  ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
  loop {
    ticker.tick().await;

    let lifetime_reached = eph
      .max_lifetime_secs
      .is_some_and(|max| start.elapsed() >= Duration::from_secs(max));
    let running = JOB_COUNTER.load(Ordering::Relaxed);

    if lifetime_reached {
      tracing::info!(
        running,
        "ephemeral: max_lifetime reached; draining and exiting"
      );
      break;
    }

    // The build-count and idle limits only apply once idle.
    if running > 0 {
      continue;
    }

    if eph
      .max_builds
      .is_some_and(|max| lifecycle.completed.load(Ordering::Relaxed) >= max)
    {
      tracing::info!("ephemeral: max_builds reached; exiting");
      break;
    }

    let idle = lifecycle.last_active.lock().elapsed();
    if idle >= Duration::from_secs(eph.max_idle_secs) {
      tracing::info!(
        idle_secs = idle.as_secs(),
        "ephemeral: idle limit reached; exiting"
      );
      break;
    }
  }

  lifecycle.draining.store(true, Ordering::Relaxed);
  quit.cancel();
}

/// The `Builder` capability we expose to the runner.
///
/// Each `assign` spawns a build task and reports the result via the
/// `ResultSink` the runner gave us. `abort(build_id)` signals the build's
/// [`CancellationToken`]; the build task selects on it and SIGTERMs the child
/// immediately.
struct BuilderImpl {
  inner:      Arc<Builds>,
  /// This connection's runner, for drv fetches and the sinks it binds.
  runner_cap: runner::Client,
}

/// Builds this agent runs, kept across connections so a restarted runner can
/// reattach them instead of the agent throwing their work away.
pub struct Builds {
  max_jobs:   u32,
  cores:      u32,
  /// Set before [`register`] when the agent knows its ID, otherwise once the
  /// runner returns the ID it minted.
  machine_id: OnceCell<String>,
  endpoint:   Endpoint,
  /// Inserted by `assign`, removed by the build task once its result reached
  /// a runner or the runner never reattached it.
  running:    Mutex<HashMap<Uuid, Rc<BuildLink>>>,
  /// Indicates whether the builder will use rootless, sandboxed Nix.
  rootless:   bool,
  /// Agent work directory, used for transient build state.
  work_dir:   PathBuf,
  /// Effects are refused unless this persistent agent opted in.
  effects:    Option<EffectsConfig>,
  /// Ephemeral session lifecycle; `None` for persistent agents.
  lifecycle:  Option<Arc<Lifecycle>>,
}

impl Builds {
  /// # Errors
  ///
  /// When `runner_url` does not parse.
  #[expect(
    clippy::arc_with_non_send_sync,
    reason = "Builds is intentionally !Send + !Sync; the agent runs on a \
              single-threaded tokio runtime so an Arc is never actually \
              shared across threads"
  )]
  pub fn new(cfg: &Agent) -> misstep::Result<Arc<Self>> {
    Ok(Arc::new(Self {
      max_jobs:   cfg.max_jobs,
      cores:      cfg.cores,
      machine_id: OnceCell::new(),
      endpoint:   Endpoint::from_config(cfg)?,
      running:    Mutex::new(HashMap::new()),
      rootless:   cfg.rootless,
      work_dir:   cfg.work_dir.clone(),
      effects:    persistent_effects_config(
        cfg.effects.clone(),
        cfg.ephemeral.is_some(),
      ),
      lifecycle:  cfg
        .ephemeral
        .as_ref()
        .map(|e| Arc::new(Lifecycle::new(e.max_builds))),
    }))
  }

  /// Effects never outlive the connection that assigned them, since the
  /// runner quarantines their outcome instead of reattaching them.
  #[expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  async fn stop_effects(&self, grace: Duration) -> bool {
    let effects = || {
      self
        .running
        .lock()
        .values()
        .filter(|link| link.effect)
        .map(Rc::clone)
        .collect::<Vec<Rc<BuildLink>>>()
    };
    for link in effects() {
      link.cancel.cancel();
    }
    let deadline = Instant::now() + grace;
    while !effects().is_empty() {
      let remaining = deadline.saturating_duration_since(Instant::now());
      if remaining.is_zero() {
        return false;
      }
      tokio::time::sleep(remaining.min(Duration::from_millis(25))).await;
    }
    true
  }
}

/// How long [`Builds::stop_effects`] waits for effects to exit.
const EFFECT_STOP_GRACE: Duration = Duration::from_secs(30);

/// How long a finished build holds its result for a runner to reattach it.
const REATTACH_WAIT: Duration = Duration::from_mins(15);

/// One build's runner-side sinks. A runner restart leaves them dangling until
/// the next runner's `reattach` binds new ones.
struct BuildLink {
  /// Effects run only while the connection that assigned them lives.
  effect:  bool,
  cancel:  CancellationToken,
  sinks:   Mutex<Sinks>,
  rebound: tokio::sync::Notify,
}

struct Sinks {
  /// Bumped on every reattach, so a failure on old sinks never unbinds new
  /// ones.
  generation: u64,
  binding:    Option<Binding>,
}

/// The runner holding a build and the sinks it reports to.
#[derive(Clone)]
struct Binding {
  runner: runner::Client,
  log:    log_sink::Client,
  result: result_sink::Client,
  /// The output sink and the `outputToken` that opens it.
  output: Option<(output_sink::Client, String)>,
}

impl BuildLink {
  fn bind(&self, binding: Binding) {
    let mut sinks = self.sinks.lock();
    *sinks = Sinks {
      generation: sinks.generation + 1,
      binding:    Some(binding),
    };
    drop(sinks);
    self.rebound.notify_waiters();
  }

  fn unbind(&self, generation: u64) {
    let mut sinks = self.sinks.lock();
    if sinks.generation == generation {
      sinks.binding = None;
    }
  }

  /// The current binding, waiting until `deadline` for a restarted runner to
  /// reattach the build. `None` once a runner aborted it while unbound.
  #[expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  async fn wait_bound(
    &self,
    deadline: tokio::time::Instant,
  ) -> Option<(u64, Binding)> {
    loop {
      let rebound = self.rebound.notified();
      tokio::pin!(rebound);
      rebound.as_mut().enable();

      {
        let sinks = self.sinks.lock();
        if let Some(binding) = &sinks.binding {
          return Some((sinks.generation, binding.clone()));
        }
      }
      tokio::select! {
        () = self.cancel.cancelled() => return None,
        woke = tokio::time::timeout_at(deadline, rebound) => woke.ok()?,
      }
    }
  }
}

/// The log sink a build writes to. It forwards to the runner's sink and drops
/// chunks while no runner holds the build, so a runner restart leaves a gap in
/// the log rather than killing the build.
struct RelayLog(Rc<BuildLink>);

impl RelayLog {
  fn upstream(&self) -> Option<(u64, log_sink::Client)> {
    let sinks = self.0.sinks.lock();
    let log = sinks.binding.as_ref()?.log.clone();
    Some((sinks.generation, log))
  }

  fn forward(
    &self,
    generation: u64,
    sent: Result<(), capnp::Error>,
  ) -> Result<(), capnp::Error> {
    match sent {
      Err(e) if e.kind == capnp::ErrorKind::Disconnected => {
        self.0.unbind(generation);
        Ok(())
      },
      other => other,
    }
  }
}

#[allow(refining_impl_trait_internal)]
impl log_sink::Server for RelayLog {
  fn write(
    self: capnp::capability::Rc<Self>,
    params: log_sink::WriteParams,
    _results: log_sink::WriteResults,
  ) -> Promise<(), capnp::Error> {
    let Some((generation, upstream)) = self.upstream() else {
      return Promise::ok(());
    };
    let chunk = match params
      .get()
      .and_then(log_sink::write_params::Reader::get_chunk)
    {
      Ok(chunk) => chunk.to_vec(),
      Err(e) => return Promise::err(e),
    };
    Promise::from_future(async move {
      let mut req = upstream.write_request();
      req.get().set_chunk(&chunk);
      let sent = req.send().promise.await.map(drop);
      self.forward(generation, sent)
    })
  }

  fn close(
    self: capnp::capability::Rc<Self>,
    _params: log_sink::CloseParams,
    _results: log_sink::CloseResults,
  ) -> Promise<(), capnp::Error> {
    let Some((generation, upstream)) = self.upstream() else {
      return Promise::ok(());
    };
    Promise::from_future(async move {
      let sent = upstream.close_request().send().promise.await.map(drop);
      self.forward(generation, sent)
    })
  }
}

#[allow(refining_impl_trait_internal)]
impl builder::Server for BuilderImpl {
  fn assign(
    self: capnp::capability::Rc<Self>,
    params: builder::AssignParams,
    _results: builder::AssignResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let pr = params.get()?;
      let job = pr.get_job()?;
      let build_id_str = job.get_build_id()?.to_str()?.to_owned();
      let build_id = Uuid::parse_str(&build_id_str)
        .map_err(|e| capnp::Error::failed(format!("bad build_id: {e}")))?;
      let drv_path = job.get_drv_path()?.to_str()?.to_owned();
      let cache_substituter = job.get_cache_substituter()?.to_str()?.to_owned();
      let cache_public_key = job.get_cache_public_key()?.to_str()?.to_owned();
      let output_token = job.get_output_token()?.to_str()?.to_owned();
      let max_log_size = job.get_max_log_size();
      let max_silent_time = job.get_max_silent_time();
      let build_timeout = job.get_build_timeout();
      let extra: Vec<String> = job
        .get_extra_nix_args()?
        .iter()
        .map(|s| -> Result<String, capnp::Error> {
          Ok(s?.to_str()?.to_owned())
        })
        .collect::<Result<_, _>>()?;
      let effect_context = if job.has_effect() {
        let effect = job.get_effect()?;
        Some(effect::EffectContext {
          project_id:        effect.get_project_id()?.to_str()?.to_owned(),
          project_path:      effect.get_project_path()?.to_str()?.to_owned(),
          api_base_url:      effect.get_api_base_url()?.to_str()?.to_owned(),
          owner:             effect.get_owner()?.to_str()?.to_owned(),
          repo:              effect.get_repo()?.to_str()?.to_owned(),
          branch:            effect.get_branch()?.to_str()?.to_owned(),
          tag:               effect.get_tag()?.to_str()?.to_owned(),
          is_default_branch: effect.get_is_default_branch(),
          task_token:        effect.get_task_token()?.to_str()?.to_owned(),
          git_token:         effect.get_git_token()?.to_str()?.to_owned(),
        })
      } else {
        None
      };
      // Optional presigned-upload opts. If the runner passes
      // PresignedUploadOpts, the agent does the binary-cache push
      // itself before reporting BuildResult.
      let presign_compression: Option<String> = {
        let opts = job.get_presigned_upload()?;
        if opts.has_compression() {
          let c = opts.get_compression()?.to_str()?;
          if c.is_empty() {
            None
          } else {
            Some(c.to_owned())
          }
        } else {
          None
        }
      };
      let mut fail_build_on_upload_error = job
        .get_presigned_upload()
        .is_ok_and(
          circus_proto::presigned_upload_opts::Reader::get_fail_build_on_upload_error,
        );
      let store_upload = if job.has_nix_store_upload() {
        let opts = job.get_nix_store_upload()?;
        fail_build_on_upload_error = opts.get_fail_build_on_upload_error();
        Some(crate::store_upload::StoreUpload {
          store_uri:   opts.get_store_uri()?.to_str()?.to_owned(),
          max_retries: opts.get_max_retries(),
        })
      } else {
        None
      };
      let log: log_sink::Client = pr.get_log()?;
      let result: result_sink::Client = pr.get_result()?;
      let output = if pr.has_output() {
        Some((pr.get_output()?, output_token))
      } else {
        None
      };

      let Some(machine_id) = inner.machine_id.get().cloned() else {
        return Err(capnp::Error::failed(
          "assignment arrived before registration finished".into(),
        ));
      };
      let runner_cap = self.runner_cap.clone();

      // Draining: refuse like the max-jobs case so the runner reschedules.
      if inner.lifecycle.as_ref().is_some_and(|l| l.is_draining()) {
        return Err(capnp::Error::failed(
          "agent draining; not accepting new builds".into(),
        ));
      }
      if effect_context.is_some() && inner.effects.is_none() {
        return Err(capnp::Error::failed(
          "agent is not configured to run effects".into(),
        ));
      }

      let link = Rc::new(BuildLink {
        effect:  effect_context.is_some(),
        cancel:  CancellationToken::new(),
        sinks:   Mutex::new(Sinks {
          generation: 0,
          binding:    Some(Binding {
            runner: runner_cap.clone(),
            log,
            result,
            output,
          }),
        }),
        rebound: tokio::sync::Notify::new(),
      });
      {
        let mut g = inner.running.lock();
        if g.len() as u32 >= inner.max_jobs {
          return Err(capnp::Error::failed(
            "agent at max_jobs; refusing assignment".into(),
          ));
        }
        if g.contains_key(&build_id) {
          return Err(capnp::Error::failed(format!(
            "build_id {build_id} is already running"
          )));
        }
        if let Some(l) = inner.lifecycle.as_ref()
          && !l.reserve_build()
        {
          return Err(capnp::Error::failed(
            "agent reached max_builds; draining".into(),
          ));
        }
        g.insert(build_id, Rc::clone(&link));
      }
      JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
      if let Some(lc) = &inner.lifecycle {
        lc.touch();
      }

      let inner_for_task = Arc::clone(&inner);
      tokio::task::spawn_local(async move {
        let is_effect = effect_context.is_some();
        let log = capnp_rpc::new_client(RelayLog(Rc::clone(&link)));
        let mut outcome = if let Some(context) = effect_context {
          match inner_for_task.effects.as_ref() {
            Some(config) => {
              effect::run(
                effect::RunOptions {
                  drv_path: &drv_path,
                  max_log_size,
                  max_silent_time: Duration::from_secs(max_silent_time.into()),
                  build_timeout: Duration::from_secs(build_timeout.into()),
                  cores: inner_for_task.cores,
                  closure_source: effect::ClosureSource::Cache {
                    substituter: cache_substituter,
                    public_key:  cache_public_key,
                  },
                  rootless: inner_for_task.rootless,
                  work_dir: &inner_for_task.work_dir,
                  config,
                  context,
                },
                log,
                link.cancel.clone(),
              )
              .await
            },
            None => Err(report!("agent is not configured to run effects")),
          }
        } else {
          build::run(
            build::BuildOptions {
              drv_path: &drv_path,
              max_log_size,
              max_silent_time: Duration::from_secs(max_silent_time.into()),
              build_timeout: Duration::from_secs(build_timeout.into()),
              cores: inner_for_task.cores,
              extra_args: extra,
              cache_substituter,
              cache_public_key,
              rootless: inner_for_task.rootless,
            },
            build::DrvFetch {
              runner_cap: &runner_cap,
              machine_id: &machine_id,
              build_id:   &build_id_str,
            },
            log,
            link.cancel.clone(),
          )
          .await
        };
        let deadline = tokio::time::Instant::now()
          + if is_effect {
            Duration::ZERO
          } else {
            REATTACH_WAIT
          };

        // Presigned upload (best-effort, mirrors Hydra). Only run when
        // the build succeeded and the runner asked for it. Failures land
        // in error_message but do not flip the BuildOutcome: the build
        // bytes are correct on this host even if the push failed.
        if let (Some(compression), Ok(ref mut local)) =
          (presign_compression, outcome.as_mut())
          && matches!(local.outcome, circus_proto::BuildOutcome::Success)
          && !local.outputs.is_empty()
          && let Some((_, binding)) = link.wait_bound(deadline).await
        {
          match crate::upload::upload_all(
            &binding.runner,
            &machine_id,
            &build_id_str,
            &compression,
            &local.outputs,
            inner_for_task.rootless,
            &inner_for_task.work_dir,
          )
          .await
          {
            Ok(stats) => {
              local.upload_time_ms = stats.elapsed_ms;
              if !stats.failures.is_empty() {
                let mut msg = String::from("upload failures: ");
                for (path, why) in &stats.failures {
                  let _ = write!(msg, "[{path} -> {why}] ");
                }
                if !local.error_message.is_empty() {
                  local.error_message.push('\n');
                }
                local.error_message.push_str(msg.trim_end());
                if fail_build_on_upload_error {
                  local.outcome = circus_proto::BuildOutcome::UploadFailure;
                  local.exit_code = 1;
                }
              }
              tracing::info!(
                %build_id,
                ok = stats.successes.len(),
                fail = stats.failures.len(),
                elapsed_ms = stats.elapsed_ms,
                "presigned upload finished"
              );
            },
            Err(e) => {
              tracing::warn!(%build_id, "presigned upload errored: {e}");
              if !local.error_message.is_empty() {
                local.error_message.push('\n');
              }
              let _ = write!(local.error_message, "upload: {e}");
              if fail_build_on_upload_error {
                local.outcome = circus_proto::BuildOutcome::UploadFailure;
                local.exit_code = 1;
              }
            },
          }
        }

        if let (Some(opts), Ok(local)) = (&store_upload, outcome.as_mut())
          && matches!(local.outcome, circus_proto::BuildOutcome::Success)
          && !local.outputs.is_empty()
          && let Some((_, binding)) = link.wait_bound(deadline).await
        {
          match crate::store_upload::upload(
            &binding.runner,
            &machine_id,
            &build_id_str,
            opts,
            &local.outputs,
            inner_for_task.rootless,
          )
          .await
          {
            Ok(elapsed_ms) => {
              local.upload_time_ms = elapsed_ms;
              tracing::info!(%build_id, elapsed_ms, "store upload finished");
            },
            Err(e) => {
              tracing::warn!(%build_id, "store upload failed: {e:#}");
              if !local.error_message.is_empty() {
                local.error_message.push('\n');
              }
              let _ = write!(local.error_message, "upload: {e:#}");
              if fail_build_on_upload_error {
                local.outcome = circus_proto::BuildOutcome::UploadFailure;
                local.exit_code = 1;
              }
            },
          }
        }

        // Best-effort, like the S3 upload above
        if let Ok(local) = outcome.as_ref()
          && matches!(local.outcome, circus_proto::BuildOutcome::Success)
          && !local.outputs.is_empty()
        {
          let paths = local
            .outputs
            .iter()
            .map(|o| o.path.clone())
            .collect::<Vec<String>>();
          while let Some((generation, binding)) =
            link.wait_bound(deadline).await
          {
            let Some((sink, output_token)) = &binding.output else {
              break;
            };
            match export_outputs_to_sink(
              sink,
              &inner_for_task.endpoint,
              &build_id_str,
              output_token,
              &paths,
              inner_for_task.rootless,
            )
            .await
            {
              Ok(()) => break,
              Err(e) if is_disconnected(&e) => {
                tracing::info!(%build_id, "runner gone mid output transfer; resending after a reattach");
                link.unbind(generation);
              },
              Err(e) => {
                tracing::warn!(
                  %build_id,
                  "output closure transfer to runner failed: {e}"
                );
                break;
              },
            }
          }
        }

        match &outcome {
          Ok(r) if matches!(r.outcome, circus_proto::BuildOutcome::Success) => {
            tracing::info!(
              %build_id,
              build_time_ms = r.build_time_ms,
              kind = if is_effect { "effect" } else { "build" },
              "job succeeded"
            );
          },
          Ok(r) => {
            tracing::warn!(
              %build_id,
              outcome = ?r.outcome,
              exit_code = r.exit_code,
              error = %r.error_message,
              kind = if is_effect { "effect" } else { "build" },
              "job failed"
            );
          },
          Err(e) => {
            tracing::error!(
              %build_id,
              kind = if is_effect { "effect" } else { "build" },
              "job run errored: {e:#}"
            );
          },
        }

        report_when_bound(&link, &outcome, build_id, deadline).await;
        JOB_COUNTER.fetch_sub(1, Ordering::Relaxed);
        inner_for_task.running.lock().remove(&build_id);
        if let Some(lc) = &inner_for_task.lifecycle {
          lc.completed.fetch_add(1, Ordering::Relaxed);
          lc.touch();
        }
      });
      Ok(())
    })
  }

  fn abort(
    self: capnp::capability::Rc<Self>,
    params: builder::AbortParams,
    _results: builder::AbortResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let pr = params.get()?;
      let id_str = pr.get_build_id()?.to_str()?;
      if let Ok(id) = Uuid::parse_str(id_str) {
        let value = inner.running.lock().get(&id).cloned();
        if let Some(link) = value {
          link.cancel.cancel();
          tracing::info!(%id, "aborting build per runner request");
        } else {
          tracing::warn!(%id, "abort for unknown build_id; ignoring");
        }
      }
      Ok(())
    })
  }

  fn shutdown(
    self: capnp::capability::Rc<Self>,
    params: builder::ShutdownParams,
    _results: builder::ShutdownResults,
  ) -> Promise<(), capnp::Error> {
    if let Ok(p) = params.get()
      && let Ok(reason) = p.get_reason()
      && let Ok(reason_str) = reason.to_str()
    {
      tracing::info!(reason = reason_str, "shutdown requested by runner");
    }
    // Cancel every in-flight build so they wrap up quickly. The
    // supervisor loop in `main` reconnects after the connection drops.
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      for link in inner.running.lock().values() {
        link.cancel.cancel();
      }
      Ok(())
    })
  }

  fn reattach(
    self: capnp::capability::Rc<Self>,
    params: builder::ReattachParams,
    _results: builder::ReattachResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let pr = params.get()?;
      let id_str = pr.get_build_id()?.to_str()?;
      let id = Uuid::parse_str(id_str)
        .map_err(|e| capnp::Error::failed(format!("bad build_id: {e}")))?;
      let Some(link) = inner
        .running
        .lock()
        .get(&id)
        .filter(|link| !link.effect)
        .cloned()
      else {
        return Err(capnp::Error::failed(format!(
          "build_id {id} is not running here"
        )));
      };
      let output = if pr.has_output() {
        Some((
          pr.get_output()?,
          pr.get_output_token()?.to_str()?.to_owned(),
        ))
      } else {
        None
      };
      link.bind(Binding {
        runner: self.runner_cap.clone(),
        log: pr.get_log()?,
        result: pr.get_result()?,
        output,
      });
      tracing::info!(%id, "build reattached to the runner");
      Ok(())
    })
  }
}

/// Reports `outcome` to whichever runner holds the build, waiting until
/// `deadline` for a restarted runner to reattach it.
#[expect(
  clippy::future_not_send,
  reason = "capnp futures are not Send; agent uses a single-threaded runtime"
)]
async fn report_when_bound(
  link: &BuildLink,
  outcome: &misstep::Result<build::LocalResult>,
  build_id: Uuid,
  deadline: tokio::time::Instant,
) {
  while let Some((generation, binding)) = link.wait_bound(deadline).await {
    match report_result(&binding.result, outcome).await {
      Ok(()) => return,
      Err(e) if e.kind == capnp::ErrorKind::Disconnected => {
        tracing::info!(%build_id, "runner gone; holding the result for a reattach");
        link.unbind(generation);
      },
      Err(e) => {
        tracing::warn!(%build_id, "result sink failed: {e}");
        return;
      },
    }
  }
  tracing::warn!(%build_id, "no runner holds the build; dropping its result");
}

fn is_disconnected(report: &misstep::Report) -> bool {
  report
    .downcast_ref::<capnp::Error>()
    .is_some_and(|e| e.kind == capnp::ErrorKind::Disconnected)
}

async fn report_result(
  sink: &result_sink::Client,
  outcome: &misstep::Result<build::LocalResult>,
) -> Result<(), capnp::Error> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut req = sink.report_request();
  let mut r = req.get().init_result();
  match outcome {
    Ok(local) => {
      r.set_outcome(local.outcome);
      r.set_exit_code(local.exit_code);
      r.set_build_time_ms(local.build_time_ms);
      r.set_upload_time_ms(local.upload_time_ms);
      r.set_error_message(local.error_message.as_str());
      let mut outs = r.reborrow().init_outputs(local.outputs.len() as u32);
      for (i, o) in local.outputs.iter().enumerate() {
        let mut slot = outs.reborrow().get(i as u32);
        slot.set_name(o.name.as_str());
        slot.set_path(o.path.as_str());
      }
    },
    Err(e) => {
      r.set_outcome(circus_proto::BuildOutcome::PreparingFailure);
      r.set_exit_code(-1);
      r.set_error_message(format!("{e:#}").as_str());
    },
  }
  req.send().promise.await?;
  Ok(())
}

/// Stream the closure of `output_paths` to the runner's `OutputSink`. A
/// successful return means the runner has validated its staged copy.
async fn export_outputs_to_sink(
  sink: &output_sink::Client,
  endpoint: &Endpoint,
  build_id: &str,
  token: &str,
  output_paths: &[String],
  rootless: bool,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  // Import needs references registered first, so ship the whole closure.
  let closure = query_requisites(output_paths, rootless).await?;
  if closure.is_empty() {
    return Ok(());
  }

  // An older runner answers Unimplemented and still wants everything.
  let wanted = match runner_missing_paths(sink, &closure).await {
    Ok(missing) => missing,
    Err(e) if e.kind == capnp::ErrorKind::Unimplemented => closure,
    Err(e) => return Err(report!("query runner for missing paths: {e}")),
  };
  if wanted.is_empty() {
    return Ok(());
  }

  let own_sink = if token.is_empty() {
    None
  } else {
    match nar_size(&wanted, rootless).await {
      Ok(size) if size >= OWN_CONNECTION_MIN_BYTES => {
        match open_own_sink(endpoint, build_id, token).await {
          Ok(own) => Some(own),
          Err(e) => {
            tracing::warn!(
              build_id,
              "own output connection failed, using the session: {e}"
            );
            None
          },
        }
      },
      Ok(_) => None,
      Err(e) => {
        tracing::warn!(build_id, "sizing output closure failed: {e}");
        None
      },
    }
  };
  let target = own_sink.as_ref().map_or(sink, |own| &own.sink);

  let chunks = argv_chunks(&wanted);
  let export_res: misstep::Result<()> = async {
    for (idx, paths) in chunks.iter().enumerate() {
      export_chunk(paths, idx + 1 < chunks.len(), target, rootless).await?;
    }
    Ok(())
  }
  .await;
  if let Some(own) = own_sink {
    own.disconnect().await;
  }

  // Always close so the runner reaps its import child, even on a short read.
  // The session sink shares that child, so this works if the own connection
  // died mid-stream.
  let close_res = sink.close_request().send().promise.await;
  match close_res {
    Err(e) if e.kind == capnp::ErrorKind::Disconnected => {
      Err(misstep::Report::new(e))
    },
    close_res => {
      export_res?;
      close_res
        .map_err(|e| report!("runner failed to import output closure: {e}"))?;
      Ok(())
    },
  }
}

/// Split `paths` into runs whose combined argv stays far below `ARG_MAX`,
/// keeping order so dependencies still come first.
fn argv_chunks(paths: &[String]) -> Vec<&[String]> {
  const MAX_ARGV_BYTES: usize = 512 * 1024;

  let mut chunks = Vec::new();
  let (mut start, mut bytes) = (0, 0);
  for (pos, path) in paths.iter().enumerate() {
    if pos > start && bytes + path.len() + 1 > MAX_ARGV_BYTES {
      chunks.push(&paths[start..pos]);
      (start, bytes) = (pos, 0);
    }
    bytes += path.len() + 1;
  }
  chunks.push(&paths[start..]);
  chunks
}

/// `strip_trailer` drops the export's end-of-stream marker so the next
/// export continues the same `nix-store --import` stream.
async fn export_chunk(
  paths: &[String],
  strip_trailer: bool,
  target: &output_sink::Client,
  rootless: bool,
) -> misstep::Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  use tokio::io::AsyncReadExt as _;

  const TRAILER: [u8; 8] = [0; 8];

  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixStore)?;
  cmd
    .arg("--export")
    .args(paths)
    .stdout(std::process::Stdio::piped())
    .kill_on_drop(true);
  let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  let mut child = cmd.spawn().context("spawn nix-store --export")?;
  let mut stdout = child
    .stdout
    .take()
    .ok_or_else(|| report!("export stdout missing"))?;

  let mut buf = vec![0u8; 1024 * 1024];
  let mut held = 0;
  loop {
    let n = stdout
      .read(&mut buf[held..])
      .await
      .map_err(|e| report!("read nix-store --export: {e}"))?;
    if n == 0 {
      break;
    }
    let len = held + n;
    let send = if strip_trailer {
      len.saturating_sub(TRAILER.len())
    } else {
      len
    };
    if send > 0 {
      let mut req = target.write_request();
      req.get().set_chunk(&buf[..send]);
      tokio::time::timeout(OUTPUT_WRITE_TIMEOUT, req.send().promise)
        .await
        .map_err(|_| report!("runner stopped acknowledging output chunks"))?
        .map_err(|e| report!("stream output closure: {e}"))?;
    }
    buf.copy_within(send..len, 0);
    held = len - send;
  }
  if strip_trailer && buf[..held] != TRAILER {
    bail!("nix-store --export stream lacks its end marker");
  }

  let status = child.wait().await?;
  if !status.success() {
    bail!("nix-store --export exited with {status}");
  }
  Ok(())
}

/// An `OutputSink` on a connection of its own, see `Runner.openOutputSink`.
struct OwnSink {
  sink:         output_sink::Client,
  disconnector: capnp_rpc::Disconnector<rpc_twoparty_capnp::Side>,
  rpc:          AbortOnDropHandle<()>,
}

impl OwnSink {
  async fn disconnect(self) {
    #![expect(
      clippy::future_not_send,
      reason = "capnp futures are not Send; agent uses a single-threaded \
                runtime"
    )]
    drop(self.sink);
    let _ = tokio::time::timeout(DISCONNECT_GRACE, self.disconnector).await;
    drop(self.rpc);
  }
}

async fn open_own_sink(
  endpoint: &Endpoint,
  build_id: &str,
  token: &str,
) -> misstep::Result<OwnSink> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut rpc = endpoint.dial().await?;
  let runner_cap: runner::Client =
    rpc.bootstrap(rpc_twoparty_capnp::Side::Server);
  let disconnector = rpc.get_disconnector();
  let rpc = AbortOnDropHandle::new(tokio::task::spawn_local(async move {
    if let Err(e) = rpc.await {
      tracing::debug!("output connection ended: {e}");
    }
  }));

  let mut req = runner_cap.open_output_sink_request();
  req.get().set_build_id(build_id);
  req.get().set_token(token);
  let sink = req.send().promise.await?.get()?.get_sink()?;
  Ok(OwnSink {
    sink,
    disconnector,
    rpc,
  })
}

async fn nar_size(paths: &[String], rootless: bool) -> misstep::Result<u64> {
  let mut total = 0;
  for chunk in argv_chunks(paths) {
    let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixStore)?;
    cmd
      .arg("--query")
      .arg("--size")
      .args(chunk)
      .stdout(std::process::Stdio::piped());
    let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
    let out = cmd.output().await.context("nix-store --query --size")?;
    if !out.status.success() {
      bail!("nix-store --query --size exited with {}", out.status);
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
      total += line
        .trim()
        .parse::<u64>()
        .with_context(|| format!("bad nar size {line:?}"))?;
    }
  }
  Ok(total)
}

async fn runner_missing_paths(
  sink: &output_sink::Client,
  closure: &[String],
) -> Result<Vec<String>, capnp::Error> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let mut missing = Vec::new();
  for chunk in closure.chunks(MISSING_QUERY_PATHS) {
    let mut req = sink.missing_request();
    let mut list = req.get().init_paths(chunk.len() as u32);
    for (idx, path) in chunk.iter().enumerate() {
      list.set(idx as u32, path);
    }
    let resp = req.send().promise.await?;
    for path in resp.get()?.get_missing()? {
      missing.push(path?.to_str()?.to_owned());
    }
  }
  Ok(missing)
}

async fn query_requisites(
  output_paths: &[String],
  rootless: bool,
) -> misstep::Result<Vec<String>> {
  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixStore)?;
  cmd
    .arg("--query")
    .arg("--requisites")
    .args(output_paths)
    .stdout(std::process::Stdio::piped());
  let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  let out = cmd
    .output()
    .await
    .context("nix-store --query --requisites")?;
  if !out.status.success() {
    bail!("nix-store --query --requisites exited with {}", out.status);
  }
  Ok(
    String::from_utf8_lossy(&out.stdout)
      .lines()
      .map(str::to_owned)
      .filter(|s| !s.is_empty())
      .collect(),
  )
}

#[cfg(test)]
mod tests {
  use std::{cell::Cell, collections::BTreeMap};

  use super::*;

  #[test]
  fn ephemeral_agents_cannot_enable_effects() {
    let effects = EffectsConfig {
      secrets_file:             PathBuf::from(
        "/run/secrets/circus-effects.json",
      ),
      allow_insecure_transport: false,
      mountables:               BTreeMap::new(),
    };
    assert!(persistent_effects_config(Some(effects.clone()), true).is_none());
    assert!(persistent_effects_config(Some(effects), false).is_some());
  }

  #[test]
  fn effects_require_tls_unless_the_unsafe_override_is_explicit() {
    let mut effects = EffectsConfig {
      secrets_file:             PathBuf::from("/run/secrets/effects.json"),
      allow_insecure_transport: false,
      mountables:               BTreeMap::new(),
    };
    let error = validate_effect_transport_parts(
      "circus://runner.invalid:5000",
      Some(&effects),
      false,
      false,
    )
    .expect_err("plaintext effects must fail")
    .to_string();
    assert!(error.contains("circus+tls://"));
    validate_effect_transport_parts(
      "circus+tls://runner.invalid:5000",
      Some(&effects),
      false,
      false,
    )
    .expect("TLS effects");
    validate_effect_transport_parts(
      "circus://runner.invalid:5000",
      Some(&effects),
      false,
      true,
    )
    .expect("TLS configuration upgrades the transport");

    effects.allow_insecure_transport = true;
    validate_effect_transport_parts(
      "circus://runner.invalid:5000",
      Some(&effects),
      false,
      false,
    )
    .expect("explicit isolated-test override");
  }

  struct Idle;
  impl runner::Server for Idle {}
  impl log_sink::Server for Idle {}

  /// Counts reports, or fails each one like a dead runner connection.
  struct Results {
    reports: Rc<Cell<u32>>,
    dead:    bool,
  }

  #[allow(refining_impl_trait_internal)]
  impl result_sink::Server for Results {
    fn report(
      self: capnp::capability::Rc<Self>,
      _params: result_sink::ReportParams,
      _results: result_sink::ReportResults,
    ) -> Promise<(), capnp::Error> {
      if self.dead {
        return Promise::err(capnp::Error::disconnected(
          "runner restarted".into(),
        ));
      }
      self.reports.set(self.reports.get() + 1);
      Promise::ok(())
    }
  }

  fn binding(results: Results) -> Binding {
    Binding {
      runner: capnp_rpc::new_client(Idle),
      log:    capnp_rpc::new_client(Idle),
      result: capnp_rpc::new_client(results),
      output: None,
    }
  }

  fn link(binding: Option<Binding>) -> BuildLink {
    BuildLink {
      effect:  false,
      cancel:  CancellationToken::new(),
      sinks:   Mutex::new(Sinks {
        generation: 0,
        binding,
      }),
      rebound: tokio::sync::Notify::new(),
    }
  }

  fn failed() -> misstep::Result<build::LocalResult> {
    Err(report!("build failed"))
  }

  #[tokio::test(flavor = "current_thread")]
  async fn result_waits_for_the_next_runner() {
    let reports = Rc::new(Cell::new(0));
    let link = link(Some(binding(Results {
      reports: Rc::clone(&reports),
      dead:    true,
    })));
    let outcome = failed();
    let deadline = tokio::time::Instant::now() + REATTACH_WAIT;

    let reattach = async {
      while link.sinks.lock().binding.is_some() {
        tokio::task::yield_now().await;
      }
      link.bind(binding(Results {
        reports: Rc::clone(&reports),
        dead:    false,
      }));
    };
    tokio::join!(
      report_when_bound(&link, &outcome, Uuid::new_v4(), deadline),
      reattach
    );
    assert_eq!(reports.get(), 1);
  }

  #[tokio::test(flavor = "current_thread")]
  async fn abort_ends_the_wait_for_a_runner() {
    let link = link(None);
    let outcome = failed();
    let deadline = tokio::time::Instant::now() + REATTACH_WAIT;

    let report = report_when_bound(&link, &outcome, Uuid::new_v4(), deadline);
    let abort = async {
      tokio::task::yield_now().await;
      link.cancel.cancel();
    };
    tokio::time::timeout(Duration::from_secs(5), async {
      tokio::join!(report, abort)
    })
    .await
    .expect("an aborted build must not hold its slot until the deadline");
  }
}
