//! Circus build agent CLI.
//!
//! Reads config, resolves the persistent machine ID, then loops on
//! `session::run_once` with backoff between connection attempts.

use std::{
  ffi::OsString,
  path::{Path, PathBuf},
  sync::Arc,
  time::Duration,
};

use circus_logs::init_tracing;
use misstep::{Result, ResultExt as _, bail, report};
use pound::Parse;
use uuid::Uuid;

use crate::{
  config::{Agent, AgentConfig, EphemeralConfig, TracingConfig},
  local_effect::{self, EffectRunArgs},
  sandbox,
  session,
};

/// Circus distributed build agent
#[derive(Parse)]
#[pound(name = "circus-agent")]
struct Cli {
  #[pound(subcommand)]
  command: Option<Command>,

  /// Config file. Defaults to /etc/circus-agent.toml when it exists.
  #[pound(short, long, env = "CIRCUS_AGENT_CONFIG", value_name = "FILE")]
  config: Option<PathBuf>,

  /// Run as a single-session, short-lived agent: generate a fresh machine ID,
  /// drain the queue, then exit instead of reconnecting. Enables ephemeral
  /// mode even if `[agent.ephemeral]` is absent (using defaults). Intended for
  /// CI runners such as GitHub Actions.
  #[pound(long)]
  ephemeral: bool,

  /// Agent name. Overrides `[agent].name`; required for config-free launches.
  #[pound(long)]
  name: Option<String>,

  /// Runner RPC endpoint. Overrides `[agent].runner_url`.
  #[pound(long, value_name = "URL")]
  runner_url: Option<String>,

  /// Nix systems this agent can build. Repeat it or separate with commas.
  #[pound(long = "system", delimiter = ',', value_name = "SYSTEM")]
  systems: Vec<String>,

  /// Nix system features this agent supports. Repeat it or separate with
  /// commas.
  #[pound(long = "supported-feature", delimiter = ',', value_name = "FEATURE")]
  supported_features: Vec<String>,

  /// Nix system features every build assigned to this agent must require.
  /// Repeat it or separate with commas.
  #[pound(long = "mandatory-feature", delimiter = ',', value_name = "FEATURE")]
  mandatory_features: Vec<String>,

  /// Maximum concurrent builds accepted by this agent.
  #[pound(long, min = 1)]
  max_jobs: Option<u32>,

  /// Per-build Nix cores setting. 0 keeps Nix's default.
  #[pound(long)]
  cores: Option<u32>,

  /// Scheduler speed factor advertised by this agent.
  #[pound(long, min = 0.0)]
  speed_factor: Option<f32>,

  /// Agent work directory.
  #[pound(long, value_name = "DIR")]
  work_dir: Option<PathBuf>,
}

#[derive(Parse)]
enum Command {
  /// Work with post-build Effects locally.
  Effect {
    #[pound(subcommand)]
    command: EffectCommand,
  },
}

#[derive(Parse)]
enum EffectCommand {
  /// Realise an effect's inputs and run it on this machine.
  Run {
    #[pound(flatten)]
    args: EffectRunArgs,
  },
}

/// Run the Circus agent CLI.
///
/// # Errors
///
/// Returns an error when helper dispatch, configuration, sandbox setup, or the
/// agent runtime fails.
pub fn run() -> Result<()> {
  run_from(std::env::args_os())
}

/// Run the Circus agent CLI with explicit argv values.
///
/// # Errors
///
/// Returns an error when helper dispatch, configuration, sandbox setup, or the
/// agent runtime fails.
#[expect(
  clippy::exit,
  reason = "the sandbox helper must return the wrapped process status"
)]
pub fn run_from<I, T>(args: I) -> Result<()>
where
  I: IntoIterator<Item = T>,
  T: Into<OsString>,
{
  misstep::install_panic_hook();

  let args = args.into_iter().map(Into::into).collect::<Vec<_>>();

  if let Some(code) = sandbox::maybe_run_helper(args.iter().cloned())? {
    std::process::exit(code);
  }

  // Use aws-lc-rs for TLS.
  rustls::crypto::aws_lc_rs::default_provider()
    .install_default()
    .map_err(|_| report!("a rustls CryptoProvider is already installed"))?;

  let args = circus_config::cli_args(args)?;
  let cli = Cli::parse_from(args.iter().map(String::as_str));
  if let Some(Command::Effect {
    command: EffectCommand::Run { args },
  }) = cli.command
  {
    init_tracing(&TracingConfig::default());
    let rt = tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()?;
    let local = tokio::task::LocalSet::new();
    let code = rt.block_on(local.run_until(local_effect::run(args)))?;
    std::process::exit(code);
  }
  let mut cfg = load_config(&cli)?;
  init_tracing(&cfg.tracing);

  // `--ephemeral` enables it without an `[agent.ephemeral]` table.
  if cli.ephemeral && cfg.agent.ephemeral.is_none() {
    cfg.agent.ephemeral = Some(EphemeralConfig::default());
  }
  let ephemeral = cfg.agent.ephemeral.is_some();
  if !ephemeral && let Some(effects) = &cfg.agent.effects {
    crate::effect::validate_runtime(effects, cfg.agent.rootless)?;
  }
  session::validate_effect_transport(&cfg.agent)?;
  tracing::info!(name = %cfg.agent.name, ephemeral, "circus-agent starting");
  let joining = !cfg.agent.join_token.is_empty();
  if joining && ephemeral {
    bail!("ephemeral agents authenticate with OIDC, not a join token");
  }

  std::fs::create_dir_all(&cfg.agent.work_dir).map_err(|e| {
    report!(
      "work_dir {} couldn't be created: {e}",
      cfg.agent.work_dir.display()
    )
  })?;

  let machine_id = if joining || ephemeral {
    None
  } else {
    Some(resolve_machine_id(&cfg)?)
  };

  // Uniquify the shared name so concurrent CI runs don't collide.
  if let Some(eph) = &cfg.agent.ephemeral
    && eph.unique_name
  {
    cfg.agent.name = unique_ephemeral_name(&cfg.agent.name, Uuid::new_v4());
  }

  if cfg.agent.rootless {
    if let Some(dir) = &cfg.agent.rootless_data_dir {
      // SAFETY: this is before the runtime starts
      unsafe { std::env::set_var(sandbox::DATA_DIR_ENV, dir) };
    }
    sandbox::preflight()?;

    let kvm_usable = || {
      std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
        .is_ok()
    };
    if cfg.agent.supported_features.iter().any(|f| f == "kvm") && !kvm_usable()
    {
      tracing::warn!("/dev/kvm is not read-write, dropping the kvm feature");
      cfg.agent.supported_features.retain(|f| f != "kvm");
    }
  }

  let rt = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()?;
  let local = tokio::task::LocalSet::new();

  rt.block_on(local.run_until(async move {
    let mut agent = cfg.agent;
    let machine_id = match machine_id {
      None if joining => Some(joined_identity(&mut agent).await?),
      machine_id => machine_id,
    };
    if let Some(machine_id) = machine_id {
      tracing::info!(%machine_id, name = %agent.name, "agent identity resolved");
    }
    run_supervisor(agent, machine_id).await
  }))
}

#[derive(serde::Deserialize, serde::Serialize)]
struct SessionFile {
  machine_id: Uuid,
  token:      String,
}

/// Read the joined identity, joining the runner first when there is none yet.
async fn joined_identity(cfg: &mut Agent) -> Result<Uuid> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let path = cfg.session_path();
  let session = match std::fs::read(&path) {
    Ok(bytes) => {
      serde_json::from_slice::<SessionFile>(&bytes).with_context(|| {
        format!("{} is unreadable, delete it to join again", path.display())
      })?
    },
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
      let backoff = Duration::from_secs(cfg.reconnect_delay_secs.max(1));
      let (machine_id, token) = loop {
        match session::join(cfg).await {
          Ok(joined) => break joined,
          Err(e) => tracing::warn!(error = %e, "join failed; retrying"),
        }
        tokio::time::sleep(backoff).await;
      };
      let session = SessionFile { machine_id, token };
      write_session(&path, &session)?;
      tracing::info!(%machine_id, path = %path.display(), "joined runner");
      session
    },
    Err(error) => {
      return Err(error)
        .with_context(|| format!("read {}", path.display()))
        .erase();
    },
  };

  cfg.auth_token = session.token;
  Ok(session.machine_id)
}

fn write_session(path: &Path, session: &SessionFile) -> Result<()> {
  let dir = path
    .parent()
    .filter(|dir| !dir.as_os_str().is_empty())
    .unwrap_or_else(|| Path::new("."));
  std::fs::create_dir_all(dir)
    .with_context(|| format!("create {}", dir.display()))?;
  let mut file = tempfile::NamedTempFile::new_in(dir)
    .with_context(|| format!("create a temporary file in {}", dir.display()))?;
  serde_json::to_writer(&mut file, session)?;
  file
    .persist(path)
    .with_context(|| format!("write {}", path.display()))?;
  Ok(())
}

fn load_config(cli: &Cli) -> Result<AgentConfig> {
  let mut cfg = match AgentConfig::load_if_available(cli.config.as_deref())? {
    Some(cfg) => cfg,
    None => inline_config(cli)?,
  };
  apply_cli_overrides(&mut cfg.agent, cli);
  cfg.agent.check_credentials()?;
  Ok(cfg)
}

fn inline_config(cli: &Cli) -> Result<AgentConfig> {
  let name = cli
    .name
    .clone()
    .ok_or_else(|| report!("--name is required without a config file"))?;
  let runner_url = cli
    .runner_url
    .clone()
    .ok_or_else(|| report!("--runner-url is required without a config file"))?;
  if cli.systems.is_empty() {
    bail!("at least one --system is required without a config file");
  }
  Ok(AgentConfig {
    agent:   Agent {
      name,
      runner_url,
      auth_token: std::env::var("CIRCUS_AGENT_TOKEN").unwrap_or_default(),
      join_token: std::env::var("CIRCUS_AGENT_JOIN_TOKEN").unwrap_or_default(),
      session_file: None,
      systems: cli.systems.clone(),
      supported_features: cli.supported_features.clone(),
      mandatory_features: cli.mandatory_features.clone(),
      max_jobs: cli.max_jobs.unwrap_or(1),
      cores: cli.cores.unwrap_or(0),
      speed_factor: cli.speed_factor.unwrap_or(1.0),
      reconnect_delay_secs: 5,
      heartbeat_interval_secs: 10,
      work_dir: cli
        .work_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("/tmp/circus-agent")),
      machine_id_file: None,
      tls: None,
      rootless: false,
      rootless_data_dir: None,
      effects: None,
      ephemeral: None,
    },
    tracing: TracingConfig::default(),
  })
}

fn apply_cli_overrides(agent: &mut Agent, cli: &Cli) {
  if let Some(name) = &cli.name {
    agent.name.clone_from(name);
  }
  if let Some(runner_url) = &cli.runner_url {
    agent.runner_url.clone_from(runner_url);
  }
  if !cli.systems.is_empty() {
    agent.systems.clone_from(&cli.systems);
  }
  if !cli.supported_features.is_empty() {
    agent.supported_features.clone_from(&cli.supported_features);
  }
  if !cli.mandatory_features.is_empty() {
    agent.mandatory_features.clone_from(&cli.mandatory_features);
  }
  if let Some(max_jobs) = cli.max_jobs {
    agent.max_jobs = max_jobs;
  }
  if let Some(cores) = cli.cores {
    agent.cores = cores;
  }
  if let Some(speed_factor) = cli.speed_factor {
    agent.speed_factor = speed_factor;
  }
  if let Some(work_dir) = &cli.work_dir {
    agent.work_dir.clone_from(work_dir);
  }
}

async fn run_supervisor(cfg: Agent, machine_id: Option<Uuid>) -> Result<()> {
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  // One session, then exit; the orphan sweeper recovers any in-flight build.
  let builds = session::Builds::new(&cfg)?;
  if cfg.ephemeral.is_some() {
    match session::run_once(&builds, &cfg, machine_id).await {
      Ok(()) => tracing::info!("ephemeral session ended; exiting"),
      Err(e) => {
        tracing::warn!(error = %e, "ephemeral session failed; exiting");
        return Err(e);
      },
    }
    return Ok(());
  }

  reconnect_forever(&builds, &cfg, machine_id).await
}

async fn reconnect_forever(
  builds: &Arc<session::Builds>,
  cfg: &Agent,
  machine_id: Option<Uuid>,
) -> Result<()> {
  #![expect(clippy::infinite_loop, reason = "intentional reconnect loop")]
  #![expect(
    clippy::future_not_send,
    reason = "capnp futures are not Send; agent uses a single-threaded runtime"
  )]
  let backoff = Duration::from_secs(cfg.reconnect_delay_secs.max(1));
  loop {
    match session::run_once(builds, cfg, machine_id).await {
      Ok(()) => {
        tracing::warn!("connection ended cleanly; reconnecting");
      },
      Err(e) => {
        tracing::warn!(error = %e, "connection failed; reconnecting");
      },
    }
    tokio::time::sleep(backoff).await;
  }
}

/// Resolve the machine ID: persistent agents read/init the ID file (identity
/// survives reconnects).
fn resolve_machine_id(cfg: &AgentConfig) -> Result<Uuid> {
  let path = cfg
    .agent
    .machine_id_file
    .clone()
    .unwrap_or_else(|| cfg.agent.work_dir.join("machine_id"));
  if let Ok(s) = std::fs::read_to_string(&path)
    && let Ok(id) = Uuid::parse_str(s.trim())
  {
    return Ok(id);
  }
  if let Some(parent) = path.parent() {
    let _ = std::fs::create_dir_all(parent);
  }
  let id = Uuid::new_v4();
  std::fs::write(&path, id.to_string())?;
  Ok(id)
}

/// Cluster-unique name for an ephemeral run: GitHub run identifiers (for
/// traceability) plus a random slice (for uniqueness).
fn unique_ephemeral_name(base: &str, nonce: Uuid) -> String {
  const MAX: usize = 128;

  let short = &nonce.simple().to_string()[..8];
  let suffix = match (
    std::env::var("GITHUB_RUN_ID").ok(),
    std::env::var("GITHUB_RUN_ATTEMPT").ok(),
  ) {
    (Some(run), Some(attempt)) => {
      format!("-gh{run}.{attempt}-{short}")
    },
    (Some(run), None) => format!("-gh{run}-{short}"),
    _ => format!("-{short}"),
  };
  let available = MAX.saturating_sub(suffix.len());
  let base = if base.len() > available {
    let mut end = available;
    while !base.is_char_boundary(end) {
      end -= 1;
    }
    &base[..end]
  } else {
    base
  };
  format!("{base}{suffix}")
}
