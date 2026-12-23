#[cfg(not(unix))] use std::future::pending;
use std::{ffi::OsString, net::SocketAddr, path::PathBuf, sync::Arc};

use circus_common::Database;
use circus_config::Config;
use misstep::ResultExt as _;
use pound::Parse;
use regex::Regex;
use tokio::net::TcpListener;

use crate::{
  auth_bootstrap,
  routes,
  routes::oidc::OidcProviders,
  signing,
  state::{AppState, NixStore},
};

/// CI Server - Web API and UI
#[derive(Parse)]
#[pound(name = "circus-server")]
struct Cli {
  /// Config file.
  #[pound(
    short,
    long,
    global,
    env = "CIRCUS_CONFIG_FILE",
    value_name = "FILE"
  )]
  config: Option<PathBuf>,

  /// Address to bind. Overrides `[server].host`.
  #[pound(short = 'H', long)]
  host: Option<String>,

  /// Port to bind. Overrides `[server].port`.
  #[pound(short, long)]
  port: Option<u16>,

  /// Run API/public routes only; do not mount bundled dashboard HTML or
  /// assets.
  #[pound(long, conflicts_with = ui)]
  headless: bool,

  /// Force mounting the bundled dashboard UI even if config disables it.
  #[pound(long)]
  ui: bool,

  /// Write the dashboard's browser assets into this directory and exit. The
  /// asset sources only exist where the binary was built.
  #[pound(long, value_name = "DIR", hidden, exclusive)]
  bundle_assets: Option<PathBuf>,

  #[pound(subcommand)]
  command: Option<Command>,
}

#[derive(Parse)]
enum Command {
  /// Create the first admin credentials directly in PostgreSQL.
  Bootstrap {
    #[pound(subcommand)]
    command: auth_bootstrap::Command,
  },
}

#[expect(
  clippy::expect_used,
  reason = "fatal if the runtime cannot deliver signals"
)]
async fn shutdown_signal() {
  let ctrl_c = async {
    tokio::signal::ctrl_c()
      .await
      .expect("failed to install Ctrl+C handler");
  };

  #[cfg(unix)]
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

  tracing::info!("Shutdown signal received");
}

/// Run the Circus server CLI.
///
/// # Errors
///
/// Returns an error when configuration, database setup, or serving fails.
pub fn run() -> misstep::Result<()> {
  run_from(std::env::args_os())
}

/// Run the Circus server CLI with explicit argv values.
///
/// # Errors
///
/// Returns an error when configuration, database setup, or serving fails.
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

  if let Some(dir) = cli.bundle_assets {
    let binary = std::fs::read(std::env::current_exe()?)?;
    routes::dashboard::assets::bundle(&binary, &dir)?;
    return Ok(());
  }

  let mut config = Config::load(cli.config.as_deref())?;
  circus_common::init_tracing(&config.tracing);

  if let Some(Command::Bootstrap { command }) = cli.command {
    return auth_bootstrap::run(&config, command).await;
  }

  circus_http::guard::allow_internal(&config.outbound.allow_internal)?;

  let host = cli.host.unwrap_or_else(|| config.server.host.clone());
  let port = cli.port.unwrap_or(config.server.port);
  if cli.headless {
    config.ui.enabled = false;
  } else if cli.ui {
    config.ui.enabled = true;
  }

  serve(config, &format!("{host}:{port}")).await
}

pub(crate) fn email_regex(config: &Config) -> misstep::Result<Option<Regex>> {
  config
    .server
    .email_validation_regex
    .as_deref()
    .map(|pattern| {
      Regex::new(pattern)
        .map_err(|e| misstep::report!("Invalid email_validation_regex: {e}"))
    })
    .transpose()
}

/// Serve `config` on `bind_addr` until a shutdown signal arrives.
///
/// # Errors
///
/// Returns an error when database setup, bootstrap, or serving fails.
pub async fn serve(config: Config, bind_addr: &str) -> misstep::Result<()> {
  circus_common::validate::warn_insecure_schemes(
    &config.server.allowed_url_schemes,
  );

  if config.cache.secret_key_file.is_some() {
    tracing::warn!(
      "[cache] secret_key_file no longer signs narinfos on the fly; configure \
       [signing] on the queue-runner so outputs are signed at build time"
    );
  }

  let db = Database::new(config.database.clone()).await?;

  // Bootstrap declarative projects, jobsets, and API keys from config.
  // Notification secrets are validated and encrypted here, before bootstrap
  // stores the config blobs verbatim, so circus-common needs no dependency on
  // circus-notification.
  let mut declarative = config.declarative.clone();
  circus_notification::encrypt_declarative_notifications(
    &mut declarative,
    config.server.webhook_secret_encryption_key.as_deref(),
  )?;
  circus_common::bootstrap::run(
    db.pool(),
    &declarative,
    config.server.webhook_secret_encryption_key.as_deref(),
  )
  .await?;

  // Per-process CSRF secret. Concatenating two v4 UUIDs gives 32 bytes of
  // entropy from the system CSPRNG with no extra dependency.
  let mut csrf_secret = [0u8; 32];
  csrf_secret[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
  csrf_secret[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());

  let email_regex = email_regex(&config)?.map(Arc::new);

  let nix_store = NixStore::new(config.nix.store_dir.clone())
    .map_err(misstep::Report::msg)?;

  // Fail fast on a signing config whose key cannot be used.
  let cache_public_key = match signing::signing_public_key(&config) {
    Some(key) => {
      Some(Arc::new(key.parse().map_err(|e| {
        misstep::report!(
          "signing yields an unusable public key: {}",
          circus_common::narinfo_signing::describe_key_error(&e)
        )
      })?))
    },
    None if config.signing.enabled && config.signing.key_file.is_some() => {
      return Err(misstep::report!(
        "signing is enabled but no public key could be derived from \
         signing.key_file"
      ));
    },
    None => None,
  };

  let state = AppState {
    pool: db.pool().clone(),
    nix_store,
    config: config.clone(),
    sessions: Arc::new(dashmap::DashMap::new()),
    narinfo_cache: AppState::new_narinfo_cache(),
    http_client: circus_http::api()
      .build()
      .context("building the HTTP client")?,
    csrf_secret: Arc::new(csrf_secret),
    email_regex,
    cache_traffic: Arc::new(dashmap::DashMap::new()),
    cache_public_key,
    oidc_providers: OidcProviders::default(),
  };

  // Start background session cleanup to prevent memory leaks
  state.spawn_session_cleanup();
  // Drain in-memory cache-serving counters into the cache_traffic table.
  state.spawn_cache_traffic_flush();

  let app = routes::router(state, &config).context(
    "loading dashboard assets, bundle them with --bundle-assets or set \
     ui.dashboard = false",
  )?;

  tracing::info!(
    mode = if config.ui.enabled {
      "full"
    } else {
      "headless"
    },
    "Starting CI Server on {}",
    bind_addr
  );

  let listener = TcpListener::bind(bind_addr).await?;
  let app = app.into_make_service_with_connect_info::<SocketAddr>();
  axum::serve(listener, app)
    .with_graceful_shutdown(shutdown_signal())
    .await?;

  tracing::info!("Server shutting down, closing database pool");
  db.close();

  Ok(())
}
