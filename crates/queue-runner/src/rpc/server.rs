//! capnp-rpc TCP server. Accept loop, bootstrap capability, register
//! handler, and the per-connection dispatch pump.
//!
//! Threading: this entire module runs inside a `tokio::task::LocalSet`
//! pinned to one thread. Capnp-rpc capabilities are `Rc`-backed and
//! `!Send`, so the connection task is the only place they exist. The
//! scheduler (on the multi-threaded runtime) hands off work via
//! `mpsc::UnboundedSender<DispatchCommand>` channels held in
//! [`super::pool::AgentMeta`].

use std::{
  cell::RefCell,
  collections::{BTreeSet, HashMap, HashSet},
  net::{IpAddr, SocketAddr},
  path::{Path, PathBuf},
  rc::Rc,
  sync::{Arc, Weak},
  time::Duration,
};

use capnp::capability::Promise;
use capnp_rpc::{RpcSystem, rpc_twoparty_capnp, twoparty};
use circus_common::{BuildStatus, PgPool, models::AuthKind, repo};
use circus_config::{
  NixStoreVerify,
  RpcAgentToken,
  RpcConfig,
  RpcEvaluatorToken,
  RpcJoinToken,
  TokenHash,
};
use circus_logs::ErrorChain;
use circus_nix::{base32::decode_sha256, daemon::DaemonProcess};
use circus_proto::{
  PROTO_VERSION,
  agent_session,
  build_assignment,
  builder,
  drv_sink,
  evaluator_session,
  limits,
  log_sink,
  output_sink,
  result_sink,
  runner,
};
use misstep::ResultExt as _;
use sha2::{Digest as _, Sha256};
use socket2::{SockRef, TcpKeepalive};
use subtle::ConstantTimeEq as _;
use tokio::{
  net::TcpListener,
  sync::{Semaphore, mpsc, oneshot},
};
use tokio_rustls::TlsAcceptor;
use tokio_util::{
  compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _},
  sync::CancellationToken,
};
use uuid::Uuid;
use x509_cert::{
  Certificate,
  der::{
    Decode,
    Tag,
    TagNumber,
    Tagged,
    asn1::{AnyRef, Ia5StringRef, PrintableStringRef, Utf8StringRef},
    oid::db::{rfc4519::CN, rfc5280::ID_CE_SUBJECT_ALT_NAME},
  },
};

use super::{
  AgentPool,
  import_sandbox::ImportSandbox,
  import_store::{self, OutputGraph},
  log_sink::LogSinkImpl,
  output_sink::OutputSinkImpl,
  pool::{
    Adoption,
    AgentMeta,
    AgentUpload,
    DispatchCommand,
    DispatchResult,
    EffectContext,
    ReserveError,
    SlotGuard,
  },
  result_sink::{BuildOutcomeKind, ResultSinkImpl},
  session::SessionImpl,
  upload_verify::UploadedNar,
};
use crate::{nix_store::NixStoreCache, rpc::pool::MAX_AGENT_MAX_JOBS};

/// How long past `build_timeout` an agent has to return its outputs.
const OUTPUT_RETURN_GRACE: Duration = Duration::from_mins(10);

/// Connections that have not registered by then are closed.
const REGISTER_DEADLINE: Duration = Duration::from_secs(30);

/// A connection's share of `max_connections_per_ip`, released on drop.
struct PeerSlot {
  counts: Rc<RefCell<HashMap<IpAddr, usize>>>,
  ip:     IpAddr,
}

impl PeerSlot {
  fn acquire(
    counts: &Rc<RefCell<HashMap<IpAddr, usize>>>,
    addr: IpAddr,
    limit: usize,
  ) -> Option<Self> {
    // A single IPv6 host usually owns a whole /64.
    let ip = match addr.to_canonical() {
      IpAddr::V6(v6) => {
        IpAddr::V6((u128::from(v6) & !u128::from(u64::MAX)).into())
      },
      v4 @ IpAddr::V4(_) => v4,
    };
    let mut map = counts.borrow_mut();
    let count = map.entry(ip).or_default();
    if *count >= limit {
      return None;
    }
    *count += 1;
    Some(Self {
      counts: Rc::clone(counts),
      ip,
    })
  }
}

impl Drop for PeerSlot {
  fn drop(&mut self) {
    let mut map = self.counts.borrow_mut();
    if let Some(count) = map.get_mut(&self.ip) {
      *count -= 1;
      if *count == 0 {
        map.remove(&self.ip);
      }
    }
  }
}

#[derive(Clone)]
pub struct ServerConfig {
  pub bind:               SocketAddr,
  import_dir:             PathBuf,
  /// Why streamed imports are unavailable when detection failed.
  import_sandbox:         Result<Arc<ImportSandbox>, String>,
  /// Bearer credentials bound to a machine ID and agent name.
  pub auth_tokens:        Vec<RpcAgentToken>,
  /// Shared tokens that mint a machine ID and session token on
  /// [`runner::Server::join`].
  pub join_tokens:        Vec<RpcJoinToken>,
  /// Bearer credentials for remote evaluators uploading derivation closures.
  pub evaluator_tokens:   Vec<RpcEvaluatorToken>,
  pub max_connections:    usize,
  pub max_conns_per_ip:   usize,
  /// Optional TLS. `None` means plain TCP.
  pub tls:                Option<TlsState>,
  /// Optional S3 presigner. `None` disables the presigned-upload path;
  /// agents that request a presigned URL get a per-entry error in the
  /// response.
  pub presigner:          Option<Arc<super::s3::Presigner>>,
  /// How long presigned PUT URLs are valid for. Defaults to one hour.
  pub presign_expiry:     std::time::Duration,
  /// Wire compression advertised to agents for the presigned-upload path.
  /// Must match `CacheUploadConfig::compression` so the S3 key suffix and
  /// the narinfo `Compression:` field agree. Defaults to `"zstd"`.
  pub upload_compression: String,
  /// Path to the Ed25519 signing key (Nix format
  /// `<key-name>:<base64-secret>`). When set, narinfo records are signed
  /// before persistence so cache fetchers see a trust-rooted entry.
  pub signing_key_file:   Option<std::path::PathBuf>,
  /// Cache forwarded to agents so they can substitute drv closures.
  pub cache_substituter:  Option<String>,
  /// Key forwarded to agents so they can substitute drv closures.
  pub cache_public_key:   Option<String>,
  /// Public Circus HTTP API base URL exposed to effects.
  pub api_base_url:       String,
  /// OIDC verifier. `None` disables the OIDC auth path.
  pub oidc:               Option<Arc<super::oidc::OidcVerifier>>,
  uploads:                Arc<parking_lot::Mutex<HashMap<Uuid, BuildUploads>>>,
  nix_store:              Option<Arc<NixStoreCache>>,
  /// Mints `GitToken` secrets for effects that request one.
  pub github_app:         Option<Arc<circus_common::github_app::GithubApp>>,
  drv_upload:             Option<Arc<super::drv_upload::DrvUploadContext>>,
  /// `build_id` -> (`outputToken`, sink) for builds streaming outputs back.
  output_sinks:
    Arc<parking_lot::Mutex<HashMap<Uuid, (String, OutputSinkImpl)>>>,
}

/// Uploads for one assigned build. Verified narinfos are published only once
/// the build reports success.
struct BuildUploads {
  machine_id: Uuid,
  drv_path:   String,
  is_fod:     bool,
  outputs:    HashSet<String>,
  referable:  Arc<BTreeSet<String>>,
  sources:    BTreeSet<String>,
  discarded:  BTreeSet<String>,
  expected:   HashMap<String, ExpectedUpload>,
  verified:   Vec<VerifiedNarInfo>,
}

struct StoreUpload {
  store_path: String,
  nar_hash:   String,
  nar_size:   u64,
  references: Vec<String>,
  ca:         Option<String>,
}

struct StoreUploadGraph {
  outputs:   HashSet<String>,
  sources:   BTreeSet<String>,
  referable: Arc<BTreeSet<String>>,
  is_fod:    bool,
}

enum Admit {
  Sign,
  AlreadyPresent,
}

enum Refusal {
  /// The agent asked for something this build may not upload.
  Denied(String),
  /// A store could not be reached, which fails the whole request.
  Unavailable(String),
}

impl StoreUploadGraph {
  /// Decide whether to sign `upload`, skip it (`present` on the cache store),
  /// or reject it. Sources must match the runner's local store, and admitted
  /// outputs are rooted before they are uploaded.
  async fn admit(
    &self,
    upload: &StoreUpload,
    present: &HashSet<String>,
    cache: &NixStoreCache,
    pool: &PgPool,
    local: &mut Option<DaemonProcess>,
  ) -> Result<Admit, Refusal> {
    self.check(upload).map_err(Refusal::Denied)?;
    if self.outputs.contains(&upload.store_path) {
      cache
        .root(pool, &upload.store_path)
        .await
        .map_err(|e| Refusal::Unavailable(format!("root the output: {e:#}")))?;
      return Ok(Admit::Sign);
    }
    if !self.sources.contains(&upload.store_path) {
      return if present.contains(&upload.store_path) {
        Ok(Admit::AlreadyPresent)
      } else {
        Err(Refusal::Denied(
          "not an output or source of this build's derivation".into(),
        ))
      };
    }

    let daemon = match local {
      Some(daemon) => daemon,
      None => {
        local.insert(DaemonProcess::local().await.map_err(|e| {
          Refusal::Unavailable(format!(
            "connect to the runner's store: {}",
            ErrorChain(&e)
          ))
        })?)
      },
    };
    let ours = match daemon.query_path_info(&upload.store_path).await {
      Ok(Some(info)) => info,
      Ok(None) => {
        return Err(Refusal::Denied(
          "source is not in the runner's store".into(),
        ));
      },
      Err(e) => {
        *local = None;
        return Err(Refusal::Unavailable(format!(
          "query the runner's store: {}",
          ErrorChain(&e)
        )));
      },
    };
    let references = upload.references.iter().collect::<BTreeSet<_>>();
    if ours.nar_hash != upload.nar_hash
      || ours.nar_size != upload.nar_size
      || ours.references.iter().collect::<BTreeSet<_>>() != references
    {
      return Err(Refusal::Denied(
        "source differs from the runner's copy".into(),
      ));
    }
    Ok(Admit::Sign)
  }

  /// Checks that need no store.
  fn check(&self, upload: &StoreUpload) -> Result<(), String> {
    validate_store_path(&upload.store_path).map_err(|e| e.to_string())?;
    if upload
      .nar_hash
      .strip_prefix("sha256:")
      .is_none_or(|hash| decode_sha256(hash).is_err())
    {
      return Err("nar_hash must be sha256 in Nix base32".into());
    }
    for reference in &upload.references {
      validate_store_path(reference).map_err(|e| e.to_string())?;
    }
    if let Some(ca) = &upload.ca
      && (ca.len() > limits::MAX_HASH_LEN
        || !ca.bytes().all(|byte| byte.is_ascii_graphic()))
    {
      return Err("ca is malformed".into());
    }

    if self.outputs.contains(&upload.store_path) {
      if let Some(reference) = upload
        .references
        .iter()
        .find(|path| !self.referable.contains(*path))
      {
        return Err(format!("reference {reference} is not in the build graph"));
      }
      if upload.ca.is_some() && !self.is_fod {
        return Err("ca is only accepted for fixed-output derivations".into());
      }
    }
    Ok(())
  }
}

struct VerifiedNarInfo {
  store_path:  String,
  nar:         UploadedNar,
  compression: String,
  url:         String,
  references:  Vec<String>,
  sig:         Option<String>,
  ca:          Option<String>,
}

#[derive(Debug, Clone)]
struct ExpectedUpload {
  nar_hash:    String,
  nar_size:    u64,
  compression: String,
  nar_path:    String,
}

#[derive(Debug, Clone, Copy)]
struct RegisteredAgent {
  machine_id:    Uuid,
  connection_id: Uuid,
}

#[derive(Clone)]
pub struct TlsState {
  pub acceptor: TlsAcceptor,
  /// If true, the registering agent's `name` must equal the CN extracted
  /// from the verified client certificate. Only meaningful when
  /// `RpcTlsConfig.client_ca_file` was set (mTLS).
  pub pin_cn:   bool,
}

impl ServerConfig {
  /// Build a `ServerConfig` from the user-facing `RpcConfig`. TLS material
  /// is loaded here; failure prevents the listener from starting.
  ///
  /// # Errors
  ///
  /// Returns the underlying error if TLS files are missing or invalid.
  pub fn from_user(cfg: &RpcConfig, work_dir: &Path) -> misstep::Result<Self> {
    let bind = cfg
      .bind
      .parse::<SocketAddr>()
      .with_context(|| format!("parse bind {}", cfg.bind))?;
    let tls = match &cfg.tls {
      None => None,
      Some(tcfg) => {
        Some(TlsState {
          acceptor: super::tls::build_acceptor(tcfg)?,
          pin_cn:   tcfg.pin_cn,
        })
      },
    };
    // Runners whose agents all upload to S3 never stream outputs back.
    let import_sandbox =
      ImportSandbox::detect().map(Arc::new).map_err(|error| {
        tracing::error!("streamed output imports are disabled: {error:#}");
        format!("{error:#}")
      });
    let import_dir = work_dir.join("imports");
    import_store::sweep_stale(&import_dir);
    if cfg.cache_public_key.is_some() && cfg.cache_substituter.is_none() {
      tracing::warn!(
        "[queue_runner.rpc] cache_public_key is set without \
         cache_substituter, this has no effect"
      );
    }

    let oidc = match &cfg.oidc {
      None => None,
      Some(o) => Some(Arc::new(super::oidc::OidcVerifier::new(o)?)),
    };

    Ok(Self {
      bind,
      import_dir,
      import_sandbox,
      auth_tokens: cfg.auth_tokens.clone(),
      join_tokens: cfg.join_tokens.clone(),
      evaluator_tokens: cfg.evaluator_tokens.clone(),
      max_connections: cfg.max_connections,
      max_conns_per_ip: cfg.max_connections_per_ip,
      tls,
      presigner: None,
      presign_expiry: std::time::Duration::from_secs(cfg.presign_expiry_secs),
      upload_compression: "zstd".to_owned(),
      signing_key_file: None,
      cache_substituter: cfg.cache_substituter.clone(),
      cache_public_key: cfg.cache_public_key.clone(),
      api_base_url: cfg.api_base_url.clone().unwrap_or_default(),
      oidc,
      uploads: Arc::new(parking_lot::Mutex::new(HashMap::new())),
      nix_store: None,
      github_app: None,
      drv_upload: None,
      output_sinks: Arc::new(parking_lot::Mutex::new(HashMap::new())),
    })
  }

  #[must_use]
  pub fn with_github_app(
    mut self,
    app: Option<Arc<circus_common::github_app::GithubApp>>,
  ) -> Self {
    self.github_app = app;
    self
  }

  /// Attach the runner's narinfo signing key. When set, the runner
  /// signs every persisted narinfo (matches the SSH-path behaviour
  /// where signing is done by `nix store sign` after copy).
  #[must_use]
  pub fn with_signing_key(
    mut self,
    key_file: Option<std::path::PathBuf>,
  ) -> Self {
    self.signing_key_file = key_file;
    self
  }

  /// Attach an S3 presigner derived from the runner's
  /// `[cache_upload]` config. Returns `Self` unchanged when the cache
  /// config does not point at an S3 bucket.
  #[must_use]
  pub fn with_presigner_from(
    mut self,
    cache_cfg: &circus_config::CacheUploadConfig,
  ) -> Self {
    if let Some(uri) = &cache_cfg.store_uri
      && let Some(s3_cfg) = &cache_cfg.s3
      && let Some(p) = super::s3::Presigner::from_config(uri, s3_cfg)
    {
      self.presigner = Some(Arc::new(p));
      self.upload_compression.clone_from(&cache_cfg.compression);
    }
    self
  }

  #[must_use]
  pub fn with_nix_store(mut self, cache: Option<Arc<NixStoreCache>>) -> Self {
    self.nix_store = cache;
    self
  }

  #[must_use]
  pub fn with_drv_upload(
    mut self,
    ctx: Arc<super::drv_upload::DrvUploadContext>,
  ) -> Self {
    self.drv_upload = Some(ctx);
    self
  }

  fn forget_uploads_for(&self, build_id: Uuid) {
    self.uploads.lock().remove(&build_id);
    self.output_sinks.lock().remove(&build_id);
  }
}

/// Run the accept loop on the current `LocalSet`. The caller is
/// responsible for spawning the runtime + `LocalSet`.
///
/// # Errors
///
/// Returns the underlying error if the listener cannot be bound.
#[expect(clippy::future_not_send, reason = "LocalSet accept loop")]
pub async fn serve(
  cfg: ServerConfig,
  pool: Arc<AgentPool>,
  db_pool: PgPool,
) -> misstep::Result<()> {
  let listener = TcpListener::bind(cfg.bind)
    .await
    .with_context(|| format!("bind {}", cfg.bind))?;
  tracing::info!(addr = %cfg.bind, tls = cfg.tls.is_some(), "circus-rpc listening");

  if cfg.presigner.is_some() && cfg.signing_key_file.is_none() {
    tracing::warn!(
      "[queue_runner] presigned uploads are enabled without [signing] \
       key_file; uploaded NARs are persisted unsigned and the cache will \
       never serve them"
    );
  }

  let cfg = Arc::new(cfg);
  let connection_permits = Arc::new(Semaphore::new(cfg.max_connections));
  let peer_counts = Rc::new(RefCell::new(HashMap::new()));
  #[expect(clippy::infinite_loop, reason = "intentional accept loop")]
  loop {
    let (socket, peer) = match listener.accept().await {
      Ok(p) => p,
      Err(e) => {
        tracing::warn!("accept error: {e}");
        continue;
      },
    };
    let Some(peer_slot) =
      PeerSlot::acquire(&peer_counts, peer.ip(), cfg.max_conns_per_ip)
    else {
      tracing::warn!(
        ?peer,
        "rpc connection rejected: too many from this address"
      );
      continue;
    };
    let pool = Arc::clone(&pool);
    let db_pool = db_pool.clone();
    let cfg = Arc::clone(&cfg);
    let permits = Arc::clone(&connection_permits);
    tokio::task::spawn_local(async move {
      let _peer_slot = peer_slot;
      let Ok(_permit) = permits.try_acquire_owned() else {
        tracing::warn!(
          ?peer,
          "rpc connection rejected: max_connections reached"
        );
        return;
      };
      match serve_one(socket, peer, cfg, pool, db_pool).await {
        Err(SessionEnd::Registered(e)) => {
          tracing::warn!(?peer, "rpc session ended: {e}");
        },
        Err(SessionEnd::Unregistered(e)) => {
          tracing::debug!(?peer, "rpc session ended before register: {e}");
        },
        Ok(()) => {},
      }
    });
  }
}

enum SessionEnd {
  Registered(misstep::Report),
  Unregistered(misstep::Report),
}

#[expect(clippy::future_not_send, reason = "capnp future")]
async fn serve_one(
  socket: tokio::net::TcpStream,
  peer: SocketAddr,
  cfg: Arc<ServerConfig>,
  pool: Arc<AgentPool>,
  db_pool: PgPool,
) -> Result<(), SessionEnd> {
  let _ = socket.set_nodelay(true);
  tracing::info!(?peer, "incoming rpc connection");

  // The kernel default waits two hours before the first probe.
  let keepalive = TcpKeepalive::new()
    .with_time(Duration::from_secs(60))
    .with_interval(Duration::from_secs(10))
    .with_retries(3);

  if let Err(e) = SockRef::from(&socket).set_tcp_keepalive(&keepalive) {
    tracing::warn!(?peer, "failed to enable tcp keepalive: {e}");
  }

  let registered_machine: Arc<parking_lot::Mutex<Option<RegisteredAgent>>> =
    Arc::new(parking_lot::Mutex::new(None));
  let closed = CancellationToken::new();
  let sink_opened = CancellationToken::new();

  tokio::task::spawn_local({
    let slot = Arc::downgrade(&registered_machine);
    let deadline_closed = closed.clone();
    let sink_opened = sink_opened.clone();
    async move {
      tokio::select! {
        () = tokio::time::sleep(REGISTER_DEADLINE) => {},
        () = deadline_closed.cancelled() => return,
        () = sink_opened.cancelled() => return,
      }
      // Both may be ready at once, and select! picks either.
      let unregistered = !sink_opened.is_cancelled()
        && slot
          .upgrade()
          .is_some_and(|machine| machine.lock().is_none());
      if unregistered {
        tracing::debug!(?peer, "closing rpc connection that never registered");
        deadline_closed.cancel();
      }
    }
  });

  let rpc_result = run_rpc(
    socket,
    Arc::clone(&cfg),
    Arc::clone(&pool),
    db_pool.clone(),
    Arc::clone(&registered_machine),
    closed.clone(),
    sink_opened.clone(),
  )
  .await;
  closed.cancel();

  let registered = *registered_machine.lock();
  if let Some(registered) = registered {
    let machine_id = registered.machine_id;
    if pool
      .remove_if_connection(&machine_id, registered.connection_id)
      .is_some()
    {
      if let Err(e) =
        repo::builder_sessions::mark_disconnected(&db_pool, machine_id).await
      {
        tracing::warn!(%machine_id, "failed to mark disconnected: {e}");
      }
      tracing::info!(%machine_id, "agent connection closed");
    } else {
      tracing::debug!(
        %machine_id,
        connection_id = %registered.connection_id,
        "stale agent connection closed after replacement"
      );
    }
  }
  rpc_result.map_err(|e| {
    if registered.is_some() || sink_opened.is_cancelled() {
      SessionEnd::Registered(e)
    } else {
      SessionEnd::Unregistered(e)
    }
  })
}

#[expect(clippy::future_not_send, reason = "capnp future")]
async fn run_rpc(
  socket: tokio::net::TcpStream,
  cfg: Arc<ServerConfig>,
  pool: Arc<AgentPool>,
  db_pool: PgPool,
  registered_machine: Arc<parking_lot::Mutex<Option<RegisteredAgent>>>,
  closed: CancellationToken,
  sink_opened: CancellationToken,
) -> misstep::Result<()> {
  if let Some(tls) = cfg.tls.as_ref() {
    let stream = tokio::select! {
      stream = tls.acceptor.clone().accept(socket) => stream?,
      () = closed.cancelled() => return Ok(()),
    };
    let peer_cert = extract_peer_cert_identity(&stream);
    let (rh, wh) = tokio::io::split(stream);
    let network = twoparty::VatNetwork::new(
      rh.compat(),
      wh.compat_write(),
      rpc_twoparty_capnp::Side::Server,
      capnp::message::ReaderOptions::default(),
    );
    let runner_impl = RunnerImpl {
      cfg: Arc::clone(&cfg),
      pool,
      db_pool,
      registered_machine,
      peer_cert,
      closed: closed.clone(),
      sink_opened,
    };
    let runner_cap: runner::Client = capnp_rpc::new_client(runner_impl);
    let rpc = RpcSystem::new(Box::new(network), Some(runner_cap.client));
    tokio::select! {
      result = rpc => result?,
      () = closed.cancelled() => {},
    }
  } else {
    let (read_half, write_half) = socket.into_split();
    let network = twoparty::VatNetwork::new(
      read_half.compat(),
      write_half.compat_write(),
      rpc_twoparty_capnp::Side::Server,
      capnp::message::ReaderOptions::default(),
    );
    let runner_impl = RunnerImpl {
      cfg: Arc::clone(&cfg),
      pool,
      db_pool,
      registered_machine,
      peer_cert: PeerCertIdentity::default(),
      closed: closed.clone(),
      sink_opened,
    };
    let runner_cap: runner::Client = capnp_rpc::new_client(runner_impl);
    let rpc = RpcSystem::new(Box::new(network), Some(runner_cap.client));
    tokio::select! {
      result = rpc => result?,
      () = closed.cancelled() => {},
    }
  }
  Ok(())
}

#[derive(Clone, Default)]
struct PeerCertIdentity {
  presented: bool,
  name:      Option<String>,
}

/// Extract the pinning name from the peer's verified client certificate.
///
/// rustls gives us the DER-encoded certificate chain, and we only need the
/// leaf name. Prefer DNS SANs and fall back to the Subject CN.
fn extract_peer_cert_identity(
  stream: &tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
) -> PeerCertIdentity {
  let (_, server_conn) = stream.get_ref();
  let Some(peer) = server_conn.peer_certificates().and_then(|c| c.first())
  else {
    return PeerCertIdentity::default();
  };
  PeerCertIdentity {
    presented: true,
    name:      parse_cert_name(peer.as_ref()),
  }
}

/// The first SAN DNS name, else the subject CN.
fn parse_cert_name(der: &[u8]) -> Option<String> {
  let certificate = Certificate::from_der(der).ok()?;
  let tbs = certificate.tbs_certificate();

  // x509-cert's GeneralName fails the whole SAN on an x400Address or a
  // non-ASCII rfc822Name, so match the dNSName tag on raw entries.
  let dns_tag = Tag::ContextSpecific {
    constructed: false,
    number:      TagNumber(2),
  };
  let dns = tbs
    .extensions()
    .into_iter()
    .flatten()
    .filter(|ext| ext.extn_id == ID_CE_SUBJECT_ALT_NAME)
    .filter_map(|ext| {
      Vec::<AnyRef<'_>>::from_der(ext.extn_value.as_bytes()).ok()
    })
    .flatten()
    .find(|name| name.tag() == dns_tag)
    .and_then(|name| std::str::from_utf8(name.value()).ok().map(str::to_owned));
  if dns.is_some() {
    return dns;
  }

  tbs
    .subject()
    .iter()
    .filter(|attr| attr.oid == CN)
    .find_map(|attr| {
      let value = &attr.value;
      Utf8StringRef::try_from(value)
        .map(|text| text.as_str().to_owned())
        .or_else(|_| {
          PrintableStringRef::try_from(value)
            .map(|text| text.as_str().to_owned())
        })
        .or_else(|_| {
          Ia5StringRef::try_from(value).map(|text| text.as_str().to_owned())
        })
        .ok()
    })
}

struct RunnerImpl {
  cfg:                Arc<ServerConfig>,
  pool:               Arc<AgentPool>,
  db_pool:            PgPool,
  registered_machine: Arc<parking_lot::Mutex<Option<RegisteredAgent>>>,
  /// Client certificate identity, if one was presented.
  peer_cert:          PeerCertIdentity,
  closed:             CancellationToken,
  /// Upload connections never register, so a sink exempts them from the
  /// deadline.
  sink_opened:        CancellationToken,
}

impl RunnerImpl {
  /// A slot left by a replaced connection does not count, so only the
  /// connection that owns the live session can act for its machine.
  fn live_session(
    &self,
    machine_id: Uuid,
  ) -> Result<Arc<AgentMeta>, capnp::Error> {
    let registered = *self.registered_machine.lock();
    let Some(registered) =
      registered.filter(|registered| registered.machine_id == machine_id)
    else {
      return Err(capnp::Error::failed(
        "machine_id does not match registered session".into(),
      ));
    };

    self
      .pool
      .get(&machine_id)
      .filter(|meta| meta.connection_id == registered.connection_id)
      .ok_or_else(|| {
        capnp::Error::failed("registered agent is not in the live pool".into())
      })
  }
}

#[allow(refining_impl_trait_internal, refining_impl_trait_reachable)]
impl runner::Server for RunnerImpl {
  fn register(
    self: capnp::capability::Rc<Self>,
    params: runner::RegisterParams,
    mut results: runner::RegisterResults,
  ) -> Promise<(), capnp::Error> {
    let cfg = Arc::clone(&self.cfg);
    let pool = Arc::clone(&self.pool);
    let db_pool = self.db_pool.clone();
    let registered_slot = Arc::clone(&self.registered_machine);
    let peer_cert = self.peer_cert.clone();
    let closed = self.closed.clone();
    Promise::from_future(async move {
      let pr = params.get()?;
      let info = pr.get_info()?;
      let builder_cap: builder::Client = pr.get_builder()?;
      let inflight = read_bounded_text_list(
        info.get_inflight()?,
        "agent.inflight",
        MAX_AGENT_MAX_JOBS,
        36,
      )?
      .iter()
      .map(|id| parse_uuid_param(id, "agent.inflight"))
      .collect::<Result<Vec<Uuid>, _>>()?;

      let machine_id_str = info.get_machine_id()?.to_str()?;
      let claimed =
        if machine_id_str.is_empty() {
          None
        } else {
          Some(Uuid::parse_str(machine_id_str).map_err(|e| {
            capnp::Error::failed(format!("bad machine_id: {e}"))
          })?)
        };
      let name = info.get_name()?.to_str()?.to_owned();
      let hostname = info.get_hostname()?.to_str()?.to_owned();
      validate_text_len("agent.name", &name, 1, limits::MAX_AGENT_NAME_LEN)?;
      validate_text_len(
        "agent.hostname",
        &hostname,
        1,
        limits::MAX_HOSTNAME_LEN,
      )?;

      let proto = info.get_proto_version()?.to_str()?;
      if proto != PROTO_VERSION {
        return Err(capnp::Error::failed(format!(
          "proto mismatch: agent={proto} runner={PROTO_VERSION}"
        )));
      }
      let token = info.get_auth_token()?.to_str()?;
      validate_text_len(
        "agent.auth_token",
        token,
        1,
        limits::MAX_AUTH_TOKEN_LEN,
      )?;
      // Bearer token first (cheap, constant-time); fall through to OIDC so a
      // JWT presented in the same field is verified against the issuer's JWKS.
      let credential = matching_token(&cfg.auth_tokens, token, |credential| {
        &credential.token_hash
      });
      let configured = credential.is_some()
        || cfg.auth_tokens.iter().any(|credential| {
          claimed == Some(credential.machine_id) || credential.name == name
        });
      let session = if configured {
        None
      } else {
        repo::builder_sessions::get_by_session_hash(
          &db_pool,
          &Sha256::digest(token.as_bytes()).into(),
        )
        .await
        .map_err(|error| {
          tracing::warn!(%name, "session lookup failed: {error}");
          capnp::Error::failed("auth failed".into())
        })?
      };
      if let Some(session) = &session
        && !cfg
          .join_tokens
          .iter()
          .any(|join| session.join_token.as_deref() == Some(join.name.as_str()))
      {
        tracing::warn!(%name, join_token = ?session.join_token, "session's join token is no longer configured");
        return Err(capnp::Error::failed(
          "the join token this session came from was removed".into(),
        ));
      }
      if (credential.is_some() || session.is_some()) && info.get_ephemeral() {
        tracing::warn!(%name, "ephemeral agent presented a bearer token");
        return Err(capnp::Error::failed(
          "ephemeral agents must authenticate with OIDC, since a bearer token \
           is bound to one machine ID"
            .into(),
        ));
      }

      let bound = credential
        .map(|credential| (credential.machine_id, credential.name.as_str()))
        .or_else(|| {
          session
            .as_ref()
            .map(|session| (session.machine_id, session.name.as_str()))
        })
        .filter(|&(id, bound_name)| claimed == Some(id) && bound_name == name)
        .map(|(id, _)| id);
      let (auth_kind, oidc_identity, machine_id) = if let Some(machine_id) =
        bound
      {
        let kind = if session.is_some() {
          AuthKind::Session
        } else {
          AuthKind::Token
        };
        (kind, None, machine_id)
      } else if let Some(session) = &session {
        tracing::warn!(?claimed, %name, "session belongs to another agent");
        return Err(capnp::Error::failed(format!(
          "this session belongs to agent {} ({})",
          session.name, session.machine_id
        )));
      } else if configured {
        tracing::warn!(?claimed, %name, "credentials do not match the agent identity");
        return Err(capnp::Error::failed("auth failed".into()));
      } else if let Some(verifier) = cfg.oidc.as_ref() {
        match verifier.verify(token).await {
          Ok(id) => {
            if claimed.is_some() {
              return Err(capnp::Error::failed(
                "OIDC agents take their machine ID from the runner".into(),
              ));
            }

            tracing::info!(name = %name, repository = %id.repository, subject = %id.subject, "agent authenticated via OIDC");
            (AuthKind::Oidc, Some(id), Uuid::new_v4())
          },
          Err(e) => {
            tracing::warn!(name = %name, "OIDC auth failed: {e}");
            return Err(capnp::Error::failed("auth failed".into()));
          },
        }
      } else {
        tracing::warn!(name = %name, "bad auth token from agent");
        return Err(capnp::Error::failed("auth failed".into()));
      };

      check_pinned_name(&cfg, &peer_cert, &name)?;

      let systems = read_bounded_text_list(
        info.get_systems()?,
        "systems",
        limits::MAX_SYSTEMS,
        limits::MAX_FEATURE_LEN,
      )?;
      let supported = read_bounded_text_list(
        info.get_supported_features()?,
        "supported_features",
        limits::MAX_FEATURES,
        limits::MAX_FEATURE_LEN,
      )?;
      let mandatory = read_bounded_text_list(
        info.get_mandatory_features()?,
        "mandatory_features",
        limits::MAX_FEATURES,
        limits::MAX_FEATURE_LEN,
      )?;
      let speed = info.get_speed_factor();
      let cpu = info.get_cpu_count();
      let maxj = info.get_max_jobs();

      // An OIDC identity is always ephemeral.
      let ephemeral = info.get_ephemeral() || auth_kind == AuthKind::Oidc;
      let requested_effects = info.get_effects();
      let effects = effect_capability_enabled(
        requested_effects,
        ephemeral,
        cfg.cache_substituter.as_deref(),
        cfg.cache_public_key.as_deref(),
      );
      if requested_effects && !effects {
        tracing::warn!(
          name = %name,
          ephemeral,
          cache_substituter = configured_nonempty(
            cfg.cache_substituter.as_deref()
          ),
          cache_public_key = configured_nonempty(
            cfg.cache_public_key.as_deref()
          ),
          "Ignoring advertised Effects capability because prerequisites are \
           missing"
        );
      }
      validate_agent_capacity(&systems, speed, cpu, maxj)?;

      // Held until the session is live, so no other registration for this
      // machine can commit its session row in between.
      let reservation = pool
        .reserve(
          machine_id,
          auth_kind,
          oidc_identity.as_ref().map(|id| id.repository.as_str()),
          oidc_identity.as_ref().map(|id| id.subject.as_str()),
        )
        .map_err(|error| {
          tracing::warn!(%machine_id, %name, ?error, "agent registration rejected");
          match error {
            ReserveError::IdentityTaken => {
              capnp::Error::failed("auth failed".into())
            },
            ReserveError::InProgress => capnp::Error::failed(
              "another registration for this machine is in progress".into(),
            ),
          }
        })?;

      let connection_id = Uuid::new_v4();
      {
        let mut slot = registered_slot.lock();
        if slot.is_some() {
          return Err(capnp::Error::failed(
            "connection is already registered".into(),
          ));
        }
        *slot = Some(RegisteredAgent {
          machine_id,
          connection_id,
        });
      }

      if let Err(e) = repo::builder_sessions::register(
        &db_pool,
        repo::builder_sessions::RegisterSession {
          machine_id,
          name: &name,
          hostname: &hostname,
          systems: &systems,
          supported_features: &supported,
          mandatory_features: &mandatory,
          speed_factor: speed,
          cpu_count: cpu as i32,
          max_jobs: maxj as i32,
          proto_version: PROTO_VERSION,
          ephemeral,
          auth_kind: auth_kind.as_str(),
        },
      )
      .await
      {
        *registered_slot.lock() = None;
        tracing::warn!("upsert builder_session: {e}");
        return Err(capnp::Error::failed(format!(
          "builder session upsert failed: {e}"
        )));
      }

      let (tx, rx) = mpsc::unbounded_channel::<DispatchCommand>();
      let meta = Arc::new(AgentMeta::new(
        machine_id,
        connection_id,
        name.clone(),
        hostname,
        systems,
        supported,
        mandatory,
        speed,
        cpu,
        maxj,
        ephemeral,
        effects,
        auth_kind,
        oidc_identity.as_ref().map(|id| id.repository.clone()),
        oidc_identity.as_ref().map(|id| id.subject.clone()),
        tx,
        closed,
      ));
      // Taken before the pool lists the agent, so fresh dispatch cannot claim
      // the slots of builds it is still running.
      let reclaimed = inflight
        .into_iter()
        .map(|build_id| (build_id, meta.try_acquire_slot()))
        .collect::<Vec<(Uuid, Option<SlotGuard>)>>();
      if let Some(previous) = reservation.insert(Arc::clone(&meta)) {
        tracing::warn!(
          name = %name,
          %machine_id,
          old_connection_id = %previous.connection_id,
          %connection_id,
          "agent registration replaced an existing live connection"
        );
        // The old connection may be half-open and never close on its own.
        previous.closed.cancel();
      }
      tracing::info!(name = %name, ?machine_id, "agent registered");

      if !reclaimed.is_empty() {
        tokio::task::spawn_local(reclaim_inflight(
          builder_cap.clone(),
          Arc::clone(&meta),
          Arc::clone(&pool),
          reclaimed,
        ));
      }
      tokio::task::spawn_local(run_dispatch_pump(
        builder_cap,
        Arc::downgrade(&meta),
        Arc::clone(&cfg),
        db_pool.clone(),
        rx,
      ));

      let session_impl = SessionImpl {
        machine_id,
        pool: Arc::clone(&pool),
        db_pool: db_pool.clone(),
      };
      let session_cap: agent_session::Client =
        capnp_rpc::new_client(session_impl);
      let mut result = results.get();
      result.set_session(session_cap);
      result.set_machine_id(machine_id.to_string().as_str());
      Ok(())
    })
  }

  fn join(
    self: capnp::capability::Rc<Self>,
    params: runner::JoinParams,
    mut results: runner::JoinResults,
  ) -> Promise<(), capnp::Error> {
    let cfg = Arc::clone(&self.cfg);
    let pool = Arc::clone(&self.pool);
    let db_pool = self.db_pool.clone();
    let peer_cert = self.peer_cert.clone();
    Promise::from_future(async move {
      let info = params.get()?.get_info()?;
      let name = info.get_name()?.to_str()?.to_owned();
      let hostname = info.get_hostname()?.to_str()?.to_owned();
      validate_text_len("agent.name", &name, 1, limits::MAX_AGENT_NAME_LEN)?;
      validate_text_len(
        "agent.hostname",
        &hostname,
        1,
        limits::MAX_HOSTNAME_LEN,
      )?;

      let proto = info.get_proto_version()?.to_str()?;
      if proto != PROTO_VERSION {
        return Err(capnp::Error::failed(format!(
          "proto mismatch: agent={proto} runner={PROTO_VERSION}"
        )));
      }

      let token = info.get_join_token()?.to_str()?;
      validate_text_len(
        "agent.join_token",
        token,
        1,
        limits::MAX_AUTH_TOKEN_LEN,
      )?;
      let Some(join_token) =
        matching_token(&cfg.join_tokens, token, |join| &join.token_hash)
      else {
        tracing::warn!(
          %name,
          token_len = token.len(),
          configured_join_tokens = cfg.join_tokens.len(),
          "join token hash mismatch; no configured join_tokens entry matches"
        );
        return Err(capnp::Error::failed("auth failed".into()));
      };

      if cfg
        .auth_tokens
        .iter()
        .any(|credential| credential.name == name)
      {
        tracing::warn!(%name, "join requested a name bound to auth_tokens");
        return Err(capnp::Error::failed(format!(
          "agent name {name} is in use"
        )));
      }
      check_pinned_name(&cfg, &peer_cert, &name)?;

      let mut secret = [0u8; 32];
      getrandom::fill(&mut secret).map_err(|error| {
        capnp::Error::failed(format!(
          "session token generation failed: {error}"
        ))
      })?;
      let session_token = data_encoding::HEXLOWER.encode(&secret);
      let machine_id = Uuid::new_v4();

      repo::builder_sessions::join(
        &db_pool,
        repo::builder_sessions::Join {
          machine_id,
          name: &name,
          hostname: &hostname,
          proto_version: PROTO_VERSION,
          join_token: &join_token.name,
          session_token_hash: &Sha256::digest(session_token.as_bytes()).into(),
        },
        |holder| pool.get(&holder).is_some(),
        |holder| {
          cfg
            .auth_tokens
            .iter()
            .any(|credential| credential.machine_id == holder)
        },
      )
      .await
      .map_err(|error| {
        tracing::warn!(%name, join_token = %join_token.name, "join rejected: {error}");
        match error {
          circus_common::CiError::Conflict(message) => {
            capnp::Error::failed(message)
          },
          _ => capnp::Error::failed("join failed".into()),
        }
      })?;
      tracing::info!(%name, join_token = %join_token.name, %machine_id, "agent joined");

      let mut r = results.get();
      r.set_machine_id(machine_id.to_string());
      r.set_session_token(&session_token);
      Ok(())
    })
  }

  fn version(
    self: capnp::capability::Rc<Self>,
    _params: runner::VersionParams,
    mut results: runner::VersionResults,
  ) -> Promise<(), capnp::Error> {
    let mut r = results.get();
    r.set_proto(PROTO_VERSION);
    r.set_server(circus_common::version::long());
    Promise::ok(())
  }

  fn request_presigned_urls(
    self: capnp::capability::Rc<Self>,
    params: runner::RequestPresignedUrlsParams,
    mut results: runner::RequestPresignedUrlsResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let pr = params.get()?;
      let machine_id =
        parse_uuid_param(pr.get_machine_id()?.to_str()?, "machine_id")?;
      let build_id =
        parse_uuid_param(pr.get_build_id()?.to_str()?, "build_id")?;
      let req_list = pr.get_request()?;
      if req_list.len() > limits::MAX_PRESIGNED_URL_REQUESTS {
        return Err(capnp::Error::failed(format!(
          "too many presigned URL requests: {} > {}",
          req_list.len(),
          limits::MAX_PRESIGNED_URL_REQUESTS
        )));
      }
      let presigner = self.cfg.presigner.clone();
      let expiry = self.cfg.presign_expiry;
      let compression = self.cfg.upload_compression.clone();
      validate_upload_compression(&compression)?;

      self.live_session(machine_id)?;
      let mut uploads = self.cfg.uploads.lock();
      let Some(build) = uploads
        .get_mut(&build_id)
        .filter(|build| build.machine_id == machine_id)
      else {
        return Err(capnp::Error::failed(
          "build_id has no presigned uploads for this agent".into(),
        ));
      };

      let mut out = results.get().init_responses(req_list.len());
      for (i, req) in req_list.iter().enumerate() {
        let store_path = req.get_store_path()?.to_str()?.to_owned();
        let nar_hash = req.get_nar_hash()?.to_str()?.to_owned();
        let nar_size = req.get_nar_size();
        let mut slot = out.reborrow().get(i as u32);
        slot.set_store_path(store_path.as_str());
        slot.set_compression(compression.as_str());
        if let Err(e) = validate_store_path(&store_path)
          .and_then(|()| validate_hash_text("nar_hash", &nar_hash))
        {
          let msg = e.to_string();
          slot.set_error_message(msg.as_str());
          continue;
        }
        // Only the build drv outputs may be uploaded, else an agent could sign
        // a narinfo for an arbitrary input-addressed path.
        if !build.outputs.contains(&store_path) {
          slot.set_error_message(
            "store path is not an output of this build's derivation",
          );
          continue;
        }
        let Some(p) = presigner.as_ref() else {
          slot.set_error_message("runner has no S3 presigner configured");
          continue;
        };
        // An agent-chosen key could overwrite another path's NAR.
        let ext = compression_ext(&compression);
        let key = format!("nar/{}.{ext}", Uuid::new_v4().simple());
        let url = p.presign_put(&key, expiry);
        slot.set_nar_url(url.as_str());
        slot.set_nar_path(key.as_str());
        build.expected.insert(store_path, ExpectedUpload {
          nar_hash,
          nar_size,
          compression: compression.clone(),
          nar_path: key,
        });
      }
      drop(uploads);
      Ok(())
    })
  }

  fn notify_upload_complete(
    self: capnp::capability::Rc<Self>,
    params: runner::NotifyUploadCompleteParams,
    _results: runner::NotifyUploadCompleteResults,
  ) -> Promise<(), capnp::Error> {
    let self_cfg = Arc::clone(&self.cfg);
    Promise::from_future(async move {
      let pr = params.get()?;
      let machine_id =
        parse_uuid_param(pr.get_machine_id()?.to_str()?, "machine_id")?;
      let build_id =
        parse_uuid_param(pr.get_build_id()?.to_str()?, "build_id")?;
      let info = pr.get_nar_info()?;
      let store_path = info.get_store_path()?.to_str()?.to_owned();
      let nar_hash = info.get_nar_hash()?.to_str()?.to_owned();
      let nar_size = info.get_nar_size();
      let file_hash = info.get_file_hash()?.to_str()?.to_owned();
      let file_size = info.get_file_size();
      let compression = info.get_compression()?.to_str()?.to_owned();
      let url = info.get_url()?.to_str()?.to_owned();
      let references: Vec<String> = info
        .get_references()?
        .iter()
        .map(|t| -> Result<String, capnp::Error> {
          Ok(t?.to_str()?.to_owned())
        })
        .collect::<Result<_, _>>()?;
      let ca = {
        let s = info.get_ca()?.to_str()?;
        (!s.is_empty()).then(|| s.to_owned())
      };
      validate_store_path(&store_path)?;
      validate_hash_text("nar_hash", &nar_hash)?;
      if !file_hash.is_empty() {
        validate_hash_text("file_hash", &file_hash)?;
      }
      validate_upload_compression(&compression)?;
      for reference in &references {
        validate_store_path(reference)?;
      }
      if let Some(ca) = &ca {
        validate_text_len("ca", ca, 1, limits::MAX_HASH_LEN)?;
        if !ca.bytes().all(|byte| byte.is_ascii_graphic()) {
          return Err(capnp::Error::failed("ca contains invalid bytes".into()));
        }
      }

      self.live_session(machine_id)?;
      let (expected, referable, undeclared_rejected) = {
        let uploads = self_cfg.uploads.lock();
        let Some(build) = uploads
          .get(&build_id)
          .filter(|build| build.machine_id == machine_id)
        else {
          return Err(capnp::Error::failed(
            "build_id has no presigned uploads for this agent".into(),
          ));
        };
        let Some(expected) = build.expected.get(&store_path).cloned() else {
          return Err(capnp::Error::failed(
            "upload was not presigned for this session/build/path".into(),
          ));
        };
        if ca.is_some() && !build.is_fod {
          return Err(capnp::Error::failed(
            "ca is only accepted for fixed-output derivations".into(),
          ));
        }
        let referable = Arc::clone(&build.referable);
        let undeclared_rejected = !build.discarded.contains(&store_path);
        drop(uploads);
        (expected, referable, undeclared_rejected)
      };
      if expected.nar_hash != nar_hash
        || expected.nar_size != nar_size
        || expected.compression != compression
        || expected.nar_path != url
      {
        return Err(capnp::Error::failed(
          "narinfo does not match presigned upload".into(),
        ));
      }
      let Some(presigner) = self_cfg.presigner.as_ref() else {
        return Err(capnp::Error::failed(
          "runner has no S3 presigner configured".into(),
        ));
      };
      let get_url =
        presigner.presign_get(&expected.nar_path, self_cfg.presign_expiry);
      let verified = tokio::spawn(super::upload_verify::verify(
        get_url,
        super::upload_verify::VerifyRequest {
          compression: compression.clone(),
          nar_hash: nar_hash.clone(),
          nar_size,
          file_hash: (!file_hash.is_empty()).then(|| file_hash.clone()),
          file_size: (file_size > 0).then_some(file_size),
          references: references.clone(),
          referable,
          undeclared_rejected,
        },
      ))
      .await
      .map_err(|e| capnp::Error::failed(format!("upload verification panicked: {e}")))?
      .map_err(|e| {
        tracing::warn!(%machine_id, %build_id, %store_path, "uploaded NAR verification failed: {e}");
        capnp::Error::failed(format!("uploaded NAR verification failed: {e}"))
      })?;

      tracing::info!(
        %machine_id,
        %build_id,
        %store_path,
        nar_size = verified.nar_size as i64,
        file_size = verified.file_size as i64,
        %compression,
        "verified uploaded NAR"
      );

      // Sign over the canonical Nix fingerprint (store path, nar hash, nar
      // size, refs) with the nar hash in sha256 base32. Never persist an
      // agent signature, only a runner-minted one is servable.
      let sig = if let Some(key_file) = &self_cfg.signing_key_file {
        match sign_fingerprint(
          key_file,
          &store_path,
          &verified.nar_hash,
          verified.nar_size as i64,
          &references,
        )
        .await
        {
          Ok(sig) => Some(sig),
          Err(e) => {
            tracing::warn!(%store_path, "narinfo signing failed: {e}");
            None
          },
        }
      } else {
        None
      };

      let mut uploads = self_cfg.uploads.lock();
      let Some(build) = uploads
        .get_mut(&build_id)
        .filter(|build| build.machine_id == machine_id)
      else {
        return Err(capnp::Error::failed(
          "build finished before its upload was verified".into(),
        ));
      };
      if build.expected.remove(&store_path).is_none() {
        return Err(capnp::Error::failed("upload was already verified".into()));
      }
      build.verified.push(VerifiedNarInfo {
        store_path,
        nar: verified,
        compression,
        url,
        references,
        sig,
        ca,
      });
      drop(uploads);
      Ok(())
    })
  }

  fn sign_store_uploads(
    self: capnp::capability::Rc<Self>,
    params: runner::SignStoreUploadsParams,
    mut results: runner::SignStoreUploadsResults,
  ) -> Promise<(), capnp::Error> {
    let self_cfg = Arc::clone(&self.cfg);
    let db_pool = self.db_pool.clone();
    Promise::from_future(async move {
      let pr = params.get()?;
      let machine_id =
        parse_uuid_param(pr.get_machine_id()?.to_str()?, "machine_id")?;
      let build_id =
        parse_uuid_param(pr.get_build_id()?.to_str()?, "build_id")?;
      let list = pr.get_paths()?;
      if list.len() > limits::MAX_STORE_UPLOAD_PATHS {
        return Err(capnp::Error::failed(format!(
          "too many store upload paths: {} > {}",
          list.len(),
          limits::MAX_STORE_UPLOAD_PATHS
        )));
      }
      let mut requests = Vec::with_capacity(list.len() as usize);
      for entry in list {
        let ca = entry.get_ca()?.to_str()?;
        requests.push(StoreUpload {
          store_path: entry.get_store_path()?.to_str()?.to_owned(),
          nar_hash:   entry.get_nar_hash()?.to_str()?.to_owned(),
          nar_size:   entry.get_nar_size(),
          references: read_bounded_text_list(
            entry.get_references()?,
            "references",
            limits::MAX_CLOSURE_PATHS,
            limits::MAX_STORE_PATH_LEN,
          )?,
          ca:         (!ca.is_empty()).then(|| ca.to_owned()),
        });
      }
      let Some(cache) = self_cfg.nix_store.clone() else {
        return Err(capnp::Error::failed(
          "runner has no Nix store cache configured".into(),
        ));
      };

      self.live_session(machine_id)?;
      let graph = self_cfg
        .uploads
        .lock()
        .get(&build_id)
        .filter(|build| build.machine_id == machine_id)
        .map(|build| {
          StoreUploadGraph {
            outputs:   build.outputs.clone(),
            sources:   build.sources.clone(),
            referable: Arc::clone(&build.referable),
            is_fod:    build.is_fod,
          }
        })
        .ok_or_else(|| {
          capnp::Error::failed(
            "build_id has no store uploads for this agent".into(),
          )
        })?;

      // Paths already in the cache store need no signature. One query
      // covers them, and failing it fails the request.
      let candidates = requests
        .iter()
        .map(|request| &request.store_path)
        .filter(|path| {
          !graph.outputs.contains(*path)
            && !graph.sources.contains(*path)
            && graph.referable.contains(*path)
        })
        .cloned()
        .collect::<Vec<_>>();
      let present = if candidates.is_empty() {
        HashSet::new()
      } else {
        cache
          .valid_paths(&candidates)
          .await
          .map_err(|e| capnp::Error::failed(format!("{e:#}")))?
          .into_iter()
          .collect()
      };

      let mut local = None;
      let mut verdicts = Vec::with_capacity(requests.len());
      for request in &requests {
        let verdict = match graph
          .admit(request, &present, &cache, &db_pool, &mut local)
          .await
        {
          Ok(Admit::Sign) => {
            Ok(Some(cache.ingest_signature(
              &request.store_path,
              &request.nar_hash,
              request.nar_size,
              &request.references,
            )))
          },
          Ok(Admit::AlreadyPresent) => Ok(None),
          Err(Refusal::Denied(error)) => {
            tracing::warn!(%machine_id, %build_id, store_path = %request.store_path, "refused to sign a store upload: {error}");
            Err(error)
          },
          Err(Refusal::Unavailable(error)) => {
            return Err(capnp::Error::failed(error));
          },
        };
        verdicts.push(verdict);
      }

      let mut out = results.get().init_signatures(verdicts.len() as u32);
      for (i, (request, verdict)) in requests.iter().zip(&verdicts).enumerate()
      {
        let mut slot = out.reborrow().get(i as u32);
        slot.set_store_path(request.store_path.as_str());
        match verdict {
          Ok(Some(signature)) => slot.set_signature(signature.as_str()),
          Ok(None) => {},
          Err(error) => slot.set_error_message(error.as_str()),
        }
      }
      Ok(())
    })
  }

  fn fetch_drv_closure(
    self: capnp::capability::Rc<Self>,
    params: runner::FetchDrvClosureParams,
    _results: runner::FetchDrvClosureResults,
  ) -> Promise<(), capnp::Error> {
    let db_pool = self.db_pool.clone();
    Promise::from_future(async move {
      let pr = params.get()?;
      let machine_id =
        parse_uuid_param(pr.get_machine_id()?.to_str()?, "machine_id")?;
      let build_id =
        parse_uuid_param(pr.get_build_id()?.to_str()?, "build_id")?;
      let sink = pr.get_sink()?;

      let meta = self.live_session(machine_id)?;
      // Scoped to the assigned build, else any authenticated agent could
      // read arbitrary paths out of the runner's store.
      if !meta.active_builds.read().contains(&build_id) {
        return Err(capnp::Error::failed(
          "build_id is not active for this agent".into(),
        ));
      }
      let build = circus_common::repo::builds::get(&db_pool, build_id)
        .await
        .map_err(|e| {
          capnp::Error::failed(format!("cannot load build {build_id}: {e}"))
        })?;

      export_drv_closure(&build.drv_path, sink).await.map_err(|e| {
        tracing::warn!(%machine_id, %build_id, "drv closure export failed: {e}");
        capnp::Error::failed(format!("drv closure export failed: {e}"))
      })
    })
  }

  fn open_output_sink(
    self: capnp::capability::Rc<Self>,
    params: runner::OpenOutputSinkParams,
    mut results: runner::OpenOutputSinkResults,
  ) -> Promise<(), capnp::Error> {
    let output_sinks = Arc::clone(&self.cfg.output_sinks);
    let sink_opened = self.sink_opened.clone();
    Promise::from_future(async move {
      let pr = params.get()?;
      let build_id =
        parse_uuid_param(pr.get_build_id()?.to_str()?, "build_id")?;
      let token = pr.get_token()?.to_str()?;

      let sink = match output_sinks.lock().get(&build_id) {
        Some((expected, sink))
          if bool::from(expected.as_bytes().ct_eq(token.as_bytes())) =>
        {
          sink.clone()
        },
        _ => {
          return Err(capnp::Error::failed(
            "no output sink for this build and token".into(),
          ));
        },
      };
      sink_opened.cancel();
      results
        .get()
        .set_sink(capnp_rpc::new_client::<output_sink::Client, _>(sink));
      Ok(())
    })
  }

  fn open_drv_upload(
    self: capnp::capability::Rc<Self>,
    params: runner::OpenDrvUploadParams,
    mut results: runner::OpenDrvUploadResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let auth = params.get()?.get_auth()?;
      let proto = auth.get_proto_version()?.to_str()?;
      if proto != PROTO_VERSION {
        return Err(capnp::Error::failed(format!(
          "proto mismatch: evaluator={proto} runner={PROTO_VERSION}"
        )));
      }
      let name = auth.get_name()?.to_str()?.to_owned();
      let token = auth.get_auth_token()?.to_str()?;
      validate_text_len(
        "evaluator.name",
        &name,
        1,
        limits::MAX_EVALUATOR_NAME_LEN,
      )?;
      validate_text_len(
        "evaluator.auth_token",
        token,
        1,
        limits::MAX_AUTH_TOKEN_LEN,
      )?;

      let cred =
        matching_token(&self.cfg.evaluator_tokens, token, |e| &e.token_hash)
          .filter(|e| e.name == name)
          .ok_or_else(|| {
            tracing::warn!(%name, "evaluator drv-upload auth failed");
            capnp::Error::failed("auth failed".into())
          })?;
      check_pinned_name(&self.cfg, &self.peer_cert, &cred.name)?;
      let ctx = self.cfg.drv_upload.as_ref().ok_or_else(|| {
        capnp::Error::failed("derivation upload not enabled on runner".into())
      })?;

      self.sink_opened.cancel();
      let mut res = results.get();
      res.set_session(capnp_rpc::new_client::<evaluator_session::Client, _>(
        super::drv_upload::EvaluatorSessionImpl::new(
          cred.name.clone(),
          Arc::clone(ctx),
          self.closed.clone(),
        ),
      ));
      if let Some(sub) = self.cfg.cache_substituter.as_deref() {
        res.set_cache_substituter(sub);
      }
      tracing::info!(evaluator = %cred.name, "evaluator drv-upload session opened");
      Ok(())
    })
  }
}

/// Stream `nix-store --export` of a derivation's closure into an agent's sink.
#[expect(clippy::future_not_send, reason = "capnp future")]
async fn export_drv_closure(
  drv_path: &str,
  sink: drv_sink::Client,
) -> misstep::Result<()> {
  let closure = crate::dispatch::drv_requisites(drv_path).await?;
  if closure.is_empty() {
    return Err(misstep::report!(
      "derivation {drv_path} has an empty closure"
    ));
  }

  let chunks = argv_chunks(&closure);
  let export_res: misstep::Result<()> = async {
    for (idx, paths) in chunks.iter().enumerate() {
      export_paths(paths, idx + 1 < chunks.len(), &sink).await?;
    }
    Ok(())
  }
  .await;

  // Always close so the agent reaps its import child, even on a short read.
  let close_res = sink.close_request().send().promise.await;
  export_res?;
  close_res?;
  Ok(())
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
#[expect(clippy::future_not_send, reason = "capnp future")]
async fn export_paths(
  paths: &[String],
  strip_trailer: bool,
  sink: &drv_sink::Client,
) -> misstep::Result<()> {
  use tokio::io::AsyncReadExt as _;

  const TRAILER: [u8; 8] = [0; 8];

  let mut child = tokio::process::Command::new("nix-store")
    .arg("--export")
    .args(paths)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    .kill_on_drop(true)
    .spawn()?;
  let mut stdout = child
    .stdout
    .take()
    .ok_or_else(|| misstep::report!("export stdout missing"))?;

  let mut buf = vec![0u8; 1024 * 1024];
  let mut held = 0;
  loop {
    let n = stdout
      .read(&mut buf[held..])
      .await
      .map_err(|e| misstep::report!("read nix-store --export: {e}"))?;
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
      let mut req = sink.write_request();
      req.get().set_chunk(&buf[..send]);
      req
        .send()
        .promise
        .await
        .map_err(|e| misstep::report!("stream drv closure: {e}"))?;
    }
    buf.copy_within(send..len, 0);
    held = len - send;
  }
  if strip_trailer && buf[..held] != TRAILER {
    return Err(misstep::report!(
      "nix-store --export stream lacks its end marker"
    ));
  }

  let status = child.wait().await?;
  if !status.success() {
    return Err(misstep::report!("nix-store --export exited with {status}"));
  }
  Ok(())
}

/// Sign a narinfo fingerprint with the on-disk Nix signing key, returning
/// `<key-name>:<base64 signature>`.
async fn sign_fingerprint(
  key_file: &std::path::Path,
  store_path: &str,
  nar_hash: &str,
  nar_size: i64,
  references: &[String],
) -> misstep::Result<String> {
  let key = circus_common::narinfo_signing::read_signing_key(key_file).await?;
  Ok(circus_common::narinfo_signing::sign_narinfo(
    &key, store_path, nar_hash, nar_size, references,
  ))
}

/// Map a compression algorithm name to the conventional NAR file extension.
///
/// Nix uses `nar/<hash>.nar.<ext>` in its binary cache layout. The
/// extension is purely cosmetic for Nix clients (they use the narinfo
/// `Compression:` field), but operators and S3 tooling rely on it being
/// accurate.
fn compression_ext(compression: &str) -> &'static str {
  match compression {
    "zstd" => "nar.zst",
    "xz" => "nar.xz",
    "gzip" | "gz" => "nar.gz",
    "bzip2" | "bz2" => "nar.bz2",
    _ => "nar",
  }
}

/// Hands the worker pool each build a reconnecting agent still runs, and aborts
/// the ones it does not take back.
#[expect(clippy::future_not_send, reason = "capnp future")]
async fn reclaim_inflight(
  builder_cap: builder::Client,
  meta: Arc<AgentMeta>,
  pool: Arc<AgentPool>,
  reclaimed: Vec<(Uuid, Option<SlotGuard>)>,
) {
  let mut rejected = Vec::new();
  let mut pending = Vec::new();
  for (build_id, slot) in reclaimed {
    let Some(slot) = slot else {
      rejected.push(build_id);
      continue;
    };
    let (reply, accepted) = oneshot::channel();
    let adoption = Adoption {
      build_id,
      meta: Arc::clone(&meta),
      slot,
      reply,
    };
    match pool.adopt(adoption) {
      Ok(()) => pending.push((build_id, accepted)),
      Err(_) => rejected.push(build_id),
    }
  }
  for (build_id, accepted) in pending {
    if !accepted.await.unwrap_or(false) {
      rejected.push(build_id);
    }
  }

  for build_id in rejected {
    tracing::info!(%build_id, agent = %meta.name, "aborting a build no runner holds");
    let mut req = builder_cap.abort_request();
    req.get().set_build_id(build_id.to_string().as_str());
    if let Err(e) = req.send().promise.await {
      tracing::debug!(%build_id, "abort of an unclaimed build failed: {e}");
    }
  }
}

/// The meta is [`Weak`] so that removing the agent drops the sender for `rx`.
#[expect(clippy::future_not_send, reason = "capnp future")]
async fn run_dispatch_pump(
  builder_cap: builder::Client,
  meta: Weak<AgentMeta>,
  cfg: Arc<ServerConfig>,
  db_pool: PgPool,
  mut rx: mpsc::UnboundedReceiver<DispatchCommand>,
) {
  while let Some(mut cmd) = rx.recv().await {
    let Some(meta) = meta.upgrade() else {
      break;
    };
    let machine_id = meta.machine_id;
    let pool = db_pool.clone();
    let cfg = Arc::clone(&cfg);
    let builder_cap = builder_cap.clone();
    let meta_for_task = Arc::clone(&meta);

    tokio::task::spawn_local(async move {
      let outcome = dispatch_one(
        &builder_cap,
        &mut cmd,
        &pool,
        &cfg,
        machine_id,
        &meta_for_task,
      )
      .await;
      let build_id = cmd.build_id;
      let _ = cmd.completion.send(outcome);
      drop(cmd.reservation);
      tracing::debug!(%machine_id, %build_id, "dispatch finished");
    });
  }
}

#[expect(clippy::future_not_send, reason = "capnp future")]
async fn dispatch_one(
  builder_cap: &builder::Client,
  cmd: &mut DispatchCommand,
  pool: &PgPool,
  cfg: &ServerConfig,
  machine_id: Uuid,
  meta: &AgentMeta,
) -> DispatchResult {
  meta.active_builds.write().insert(cmd.build_id);
  let task_token = if cmd.effect.is_some() {
    match repo::effect_task_tokens::issue(pool, cmd.build_id, cmd.attempt).await
    {
      Ok(token) => token,
      Err(e) => {
        let out = DispatchResult::Failed(format!(
          "could not issue the effect task token: {e}"
        ));
        if reconcile_effect_result(pool, cmd, machine_id, &out, false).await {
          meta.active_builds.write().remove(&cmd.build_id);
        }
        cfg.forget_uploads_for(cmd.build_id);
        return out;
      },
    }
  } else {
    String::new()
  };
  let git_token = match effect_git_token(pool, cfg, cmd).await {
    Ok(token) => token,
    Err(e) => {
      let out = DispatchResult::Failed(format!(
        "could not mint the effect's GitToken: {e}"
      ));
      if reconcile_effect_result(pool, cmd, machine_id, &out, false).await {
        meta.active_builds.write().remove(&cmd.build_id);
      }
      cfg.forget_uploads_for(cmd.build_id);
      return out;
    },
  };
  let (done_tx, mut done_rx) = oneshot::channel::<BuildOutcomeKind>();
  let log_sink_impl = LogSinkImpl::new(cmd.log_path.clone(), cmd.max_log_size);
  let log_cap: log_sink::Client = capnp_rpc::new_client(log_sink_impl);
  let result_sink_impl = ResultSinkImpl {
    pool: pool.clone(),
    machine_id,
    done: Arc::new(tokio::sync::Mutex::new(Some(done_tx))),
  };
  let result_cap: result_sink::Client = capnp_rpc::new_client(result_sink_impl);

  // Give the agent a sink to stream its output closure into so the runner can
  // serve this build locally.
  let output_token = Uuid::new_v4().simple().to_string();
  let output_sink = if cmd.effect.is_some() {
    None
  } else if matches!(cmd.upload, AgentUpload::StreamBack) {
    let prepared = match &cfg.import_sandbox {
      Ok(sandbox) => {
        OutputSinkImpl::new(
          Arc::clone(sandbox),
          &cfg.import_dir,
          cmd.build_id.to_string(),
          cmd.drv_path.clone(),
          cmd.is_fod,
        )
        .await
      },
      Err(reason) => {
        Err(misstep::report!(
          "isolated imports are unavailable: {reason}"
        ))
      },
    };
    let sink = match prepared {
      Ok(sink) => sink,
      Err(error) => {
        meta.active_builds.write().remove(&cmd.build_id);
        return DispatchResult::InfraFailed(format!(
          "prepare output import: {error:#}"
        ));
      },
    };
    cfg
      .output_sinks
      .lock()
      .insert(cmd.build_id, (output_token.clone(), sink.clone()));
    Some(sink)
  } else {
    let graph = match OutputGraph::query(
      "nix-store",
      &cmd.drv_path,
      &meta.closed,
    )
    .await
    {
      Ok(graph) => graph,
      Err(error) => {
        meta.active_builds.write().remove(&cmd.build_id);
        return DispatchResult::InfraFailed(format!(
          "prepare output uploads: {error:#}"
        ));
      },
    };
    let discarded =
      match circus_nix::derivation::discarded_reference_outputs(&cmd.drv_path)
        .await
      {
        Ok(discarded) => discarded,
        Err(error) => {
          meta.active_builds.write().remove(&cmd.build_id);
          return DispatchResult::InfraFailed(format!(
            "prepare output uploads: {error}"
          ));
        },
      };
    let OutputGraph {
      outputs,
      mut allowed,
      sources,
    } = graph;
    allowed.extend(sources.iter().cloned());
    cfg.uploads.lock().insert(cmd.build_id, BuildUploads {
      machine_id,
      drv_path: cmd.drv_path.clone(),
      is_fod: cmd.is_fod,
      outputs: outputs.into_iter().collect(),
      referable: Arc::new(allowed),
      sources,
      discarded,
      expected: HashMap::new(),
      verified: Vec::new(),
    });
    None
  };

  let sent = if cmd.adopt {
    let mut req = builder_cap.reattach_request();
    {
      let mut p = req.get();
      p.set_build_id(cmd.build_id.to_string().as_str());
      p.set_log(log_cap);
      p.set_result(result_cap);
      if let Some(sink) = &output_sink {
        p.set_output(capnp_rpc::new_client(sink.clone()));
        p.set_output_token(output_token.as_str());
      }
    }
    req.send().promise.await.map(drop)
  } else {
    let mut req = builder_cap.assign_request();
    {
      let mut p = req.get();
      {
        let mut job = p.reborrow().init_job();
        let build_id_str = cmd.build_id.to_string();
        job.set_build_id(build_id_str.as_str());
        job.set_drv_path(cmd.drv_path.as_str());
        // Where the agent substitutes the drv closure from.
        if let Some(url) = cfg.cache_substituter.as_deref() {
          job.set_cache_substituter(url);
        }
        if let Some(key) = cfg.cache_public_key.as_deref() {
          job.set_cache_public_key(key);
        }
        if output_sink.is_some() {
          job.set_output_token(output_token.as_str());
        }
        job.set_max_log_size(cmd.max_log_size);
        job.set_max_silent_time(cmd.max_silent_time);
        job.set_build_timeout(cmd.build_timeout);
        let mut args = job
          .reborrow()
          .init_extra_nix_args(cmd.extra_args.len() as u32);
        for (i, a) in cmd.extra_args.iter().enumerate() {
          args.set(i as u32, a.as_str());
        }
        match &cmd.upload {
          AgentUpload::StreamBack => {},
          AgentUpload::Presigned {
            compression,
            fail_build_on_upload_error,
          } => {
            let mut opts = job.reborrow().init_presigned_upload();
            opts.set_upload_debug_info(false);
            opts.set_compression(compression.as_str());
            opts.set_compression_level(0);
            opts.set_fail_build_on_upload_error(*fail_build_on_upload_error);
          },
          AgentUpload::NixStore {
            store_uri,
            fail_build_on_upload_error,
            max_retries,
          } => {
            let mut opts = job.reborrow().init_nix_store_upload();
            opts.set_store_uri(store_uri.as_str());
            opts.set_fail_build_on_upload_error(*fail_build_on_upload_error);
            opts.set_max_retries(*max_retries);
          },
        }
        if let Some(effect) = cmd.effect.as_ref() {
          set_effect_options(
            &mut job,
            effect,
            &cfg.api_base_url,
            &task_token,
            &git_token,
          );
        }
      }
      p.set_log(log_cap);
      p.set_result(result_cap);
      if let Some(sink) = &output_sink {
        p.set_output(capnp_rpc::new_client(sink.clone()));
      }
    }
    req.send().promise.await.map(drop)
  };

  if let Err(e) = sent {
    tracing::warn!(build_id = %cmd.build_id, "assign call failed: {e}");
    if let Some(sink) = &output_sink {
      sink.discard().await;
    }
    if quarantine_ambiguous_effect(pool, cmd, machine_id).await {
      meta.active_builds.write().remove(&cmd.build_id);
    }
    cfg.forget_uploads_for(cmd.build_id);
    return if e.kind == capnp::ErrorKind::Disconnected {
      DispatchResult::Disconnected
    } else {
      DispatchResult::Refused(e.to_string())
    };
  }

  // The agent enforces build_timeout, this bounds the whole assignment.
  let deadline = async {
    if cmd.build_timeout == 0 {
      std::future::pending::<()>().await;
    }
    tokio::time::sleep(
      Duration::from_secs(u64::from(cmd.build_timeout)) + OUTPUT_RETURN_GRACE,
    )
    .await;
  };

  let (outcome, abort_requested) = tokio::select! {
    outcome = &mut done_rx => (outcome.ok(), false),
    () = meta.closed.cancelled() => {
      tracing::warn!(build_id = %cmd.build_id, %machine_id, "agent connection closed before the build reported");
      (None, false)
    },
    _ = &mut cmd.abort => {
      tracing::info!(
        build_id = %cmd.build_id,
        "requesting agent abort after scheduler cancellation"
      );
      if let Err(e) = request_agent_abort(builder_cap, cmd.build_id).await {
        tracing::warn!(
          build_id = %cmd.build_id,
          "agent abort call failed: {e}"
        );
        if let Some(sink) = &output_sink {
          sink.discard().await;
        }
        if quarantine_ambiguous_effect(pool, cmd, machine_id).await {
          meta.active_builds.write().remove(&cmd.build_id);
        }
        cfg.forget_uploads_for(cmd.build_id);
        return DispatchResult::Disconnected;
      }

      let outcome = tokio::select! {
        outcome = done_rx => outcome.ok(),
        () = meta.closed.cancelled() => None,
      };
      (outcome, true)
    },
    () = deadline => {
      tracing::warn!(build_id = %cmd.build_id, %machine_id, "agent did not report before the assignment deadline");
      (Some(BuildOutcomeKind::TimedOut), false)
    },
  };

  let out = match outcome {
    Some(BuildOutcomeKind::Success { error_message }) => {
      match &output_sink {
        Some(sink) => {
          match sink.promote().await {
            Ok(()) => DispatchResult::Succeeded { error_message },
            Err(error) => {
              DispatchResult::Failed(format!(
                "output import rejected: {error:#}"
              ))
            },
          }
        },
        None => publish_uploads(pool, cfg, cmd, error_message).await,
      }
    },
    Some(BuildOutcomeKind::TimedOut) => DispatchResult::TimedOut,
    Some(BuildOutcomeKind::Aborted) => DispatchResult::Aborted,
    Some(BuildOutcomeKind::OomKilled { error_message }) => {
      DispatchResult::OomKilled(error_message.unwrap_or_default())
    },
    Some(BuildOutcomeKind::Failure { error_message }) => {
      DispatchResult::Failed(error_message.unwrap_or_default())
    },
    Some(BuildOutcomeKind::InfraFailure { error_message }) => {
      DispatchResult::InfraFailed(error_message.unwrap_or_default())
    },
    Some(BuildOutcomeKind::TransientFailure { error_message }) => {
      DispatchResult::TransientFailed(error_message.unwrap_or_default())
    },
    None => DispatchResult::Disconnected,
  };
  if let Some(sink) = &output_sink {
    sink.discard().await;
  }
  let may_release_active =
    reconcile_effect_result(pool, cmd, machine_id, &out, abort_requested).await;
  if may_release_active {
    meta.active_builds.write().remove(&cmd.build_id);
  }
  cfg.forget_uploads_for(cmd.build_id);
  out
}

async fn publish_uploads(
  pool: &PgPool,
  cfg: &ServerConfig,
  cmd: &DispatchCommand,
  error_message: Option<String>,
) -> DispatchResult {
  let Some(build) = cfg.uploads.lock().remove(&cmd.build_id) else {
    return DispatchResult::Succeeded { error_message };
  };
  let published = match &cmd.upload {
    AgentUpload::NixStore { .. } => {
      match cfg.nix_store.as_deref() {
        Some(cache) => {
          publish_store_uploads(pool, cache, cmd.build_id, &build)
            .await
            .map_err(|error| format!("{error:#}"))
        },
        None => Err("the runner has no Nix store cache configured".into()),
      }
    },
    AgentUpload::Presigned { .. } | AgentUpload::StreamBack => {
      publish_presigned(pool, cmd.build_id, &build)
        .await
        .map_err(|error| error.to_string())
    },
  };

  let Err(error) = published else {
    return DispatchResult::Succeeded { error_message };
  };
  let message = format!("publish uploaded narinfos: {error}");
  if cmd.upload.fail_build_on_upload_error() {
    return DispatchResult::Failed(message);
  }
  tracing::warn!(build_id = %cmd.build_id, "{message}");
  let error_message = match error_message {
    Some(existing) if !existing.is_empty() => format!("{existing}\n{message}"),
    _ => message,
  };
  DispatchResult::Succeeded {
    error_message: Some(error_message),
  }
}

async fn publish_presigned(
  pool: &PgPool,
  build_id: Uuid,
  build: &BuildUploads,
) -> circus_common::Result<()> {
  if build.verified.is_empty() {
    return Ok(());
  }
  let project_id = repo::builds::project_id_for_build(pool, build_id).await?;
  let infos = build.verified.iter().map(|info| {
    repo::narinfo_cache::UpsertNarInfo {
      store_path: &info.store_path,
      nar_hash: &info.nar.nar_hash,
      nar_size: info.nar.nar_size as i64,
      file_hash: Some(&info.nar.file_hash),
      file_size: (info.compression != "none")
        .then_some(info.nar.file_size as i64),
      compression: &info.compression,
      url: &info.url,
      deriver: Some(&build.drv_path),
      references: &info.references,
      sig: info.sig.as_deref(),
      ca: info.ca.as_deref(),
      build_id: Some(build_id),
      project_id,
      storage: repo::narinfo_cache::NarStorage::S3,
    }
  });
  repo::narinfo_cache::upsert_all(pool, infos).await
}

/// Every output must be in the cache store as the runner signed it for
/// upload, or as the runner published it before. The ingest signature on the
/// stored path is the claim, so this also holds for a build adopted after a
/// runner restart.
async fn publish_store_uploads(
  pool: &PgPool,
  cache: &NixStoreCache,
  build_id: Uuid,
  build: &BuildUploads,
) -> misstep::Result<()> {
  let mut outputs = build.outputs.iter().cloned().collect::<Vec<_>>();
  outputs.sort();
  let mut endorsed = BTreeSet::new();
  for output in &outputs {
    let info = cache.path_info(output).await?.ok_or_else(|| {
      misstep::report!("{output} never reached the cache store")
    })?;
    if cache.published_signature(output, &info).is_some() {
      continue;
    }
    if !cache.ingest_signed(output, &info) {
      misstep::bail!("{output} in the cache store was never signed for upload");
    }
    if cache.verify == NixStoreVerify::Nar {
      let nar = cache.nar(output).await?;
      tokio::spawn(super::upload_verify::verify_reader(
        Box::pin(nar),
        super::upload_verify::VerifyRequest {
          compression:         "none".to_owned(),
          nar_hash:            info.nar_hash.clone(),
          nar_size:            info.nar_size,
          file_hash:           None,
          file_size:           None,
          references:          info.references.clone(),
          referable:           Arc::clone(&build.referable),
          undeclared_rejected: !build.discarded.contains(output),
        },
      ))
      .await
      .context("NAR verification panicked")?
      .with_context(|| format!("verify {output}"))?;
    }
    endorsed.insert(output.clone());
  }

  cache
    .publish(
      pool,
      build_id,
      Some(&build.drv_path),
      &outputs,
      |path, info| {
        endorsed.contains(path)
          || (build.sources.contains(path)
            && (info.ca.is_some() || cache.ingest_signed(path, info)))
      },
    )
    .await?;
  Ok(())
}

async fn reconcile_effect_result(
  pool: &PgPool,
  cmd: &DispatchCommand,
  machine_id: Uuid,
  outcome: &DispatchResult,
  abort_requested: bool,
) -> bool {
  if cmd.effect.is_none() {
    return true;
  }

  if matches!(outcome, DispatchResult::Disconnected) {
    return quarantine_ambiguous_effect(pool, cmd, machine_id).await;
  }

  if matches!(outcome, DispatchResult::Aborted) {
    return match repo::builds::acknowledge_effect_stopped(
      pool,
      cmd.build_id,
      machine_id,
      cmd.attempt,
    )
    .await
    {
      Ok(true) => true,
      Ok(false) => {
        match repo::builds::record_assigned_effect_outcome(
          pool,
          cmd.build_id,
          machine_id,
          cmd.attempt,
          BuildStatus::Aborted,
          Some("effect aborted"),
        )
        .await
        {
          Ok(true) => true,
          Ok(false) => {
            effect_state_allows_connection_release(
              pool,
              cmd.build_id,
              machine_id,
              cmd.attempt,
            )
            .await
          },
          Err(e) => {
            tracing::error!(
              build_id = %cmd.build_id,
              "failed to persist unexpected Effect abort outcome: {e}"
            );
            quarantine_ambiguous_effect(pool, cmd, machine_id).await
          },
        }
      },
      Err(e) => {
        tracing::error!(
          build_id = %cmd.build_id,
          "failed to persist cancelled effect acknowledgement: {e}; \
           quarantining"
        );
        quarantine_ambiguous_effect(pool, cmd, machine_id).await
      },
    };
  }

  let Some((status, error_message)) = known_effect_outcome(outcome) else {
    return true;
  };
  if abort_requested {
    tracing::warn!(
      build_id = %cmd.build_id,
      actual_status = status.as_db_str(),
      "Effect returned a terminal result after its abort was requested"
    );
  }
  match repo::builds::record_assigned_effect_outcome(
    pool,
    cmd.build_id,
    machine_id,
    cmd.attempt,
    status,
    error_message,
  )
  .await
  {
    Ok(true) if abort_requested => {
      match repo::builds::release_terminal_effect_attempt(
        pool,
        cmd.build_id,
        cmd.attempt,
      )
      .await
      {
        Ok(true) => true,
        Ok(false) => {
          tracing::error!(
            build_id = %cmd.build_id,
            attempt = cmd.attempt,
            "Effect result was persisted after cancellation, but its worker \
             barrier was not released"
          );
          false
        },
        Err(e) => {
          tracing::error!(
            build_id = %cmd.build_id,
            attempt = cmd.attempt,
            "failed to release cancelled worker's terminal Effect barrier: \
             {e}"
          );
          false
        },
      }
    },
    Ok(true) => true,
    Ok(false) => {
      effect_state_allows_connection_release(
        pool,
        cmd.build_id,
        machine_id,
        cmd.attempt,
      )
      .await
    },
    Err(e) => {
      tracing::error!(
        build_id = %cmd.build_id,
        "failed to persist Effect result after cancellation: {e}; retaining \
         agent-active barrier"
      );
      quarantine_ambiguous_effect(pool, cmd, machine_id).await
    },
  }
}

async fn effect_state_allows_connection_release(
  pool: &PgPool,
  build_id: Uuid,
  machine_id: Uuid,
  attempt: i32,
) -> bool {
  match repo::builds::get(pool, build_id).await {
    Ok(build)
      if build.agent_machine_id != Some(machine_id)
        || build.retry_count != attempt =>
    {
      true
    },
    Ok(build)
      if build.status.is_terminal()
        && !matches!(
          build.status,
          BuildStatus::Cancelled | BuildStatus::Running | BuildStatus::Pending
        ) =>
    {
      true
    },
    Ok(build) => {
      tracing::error!(
        %build_id,
        status = build.status.as_db_str(),
        agent_machine_id = ?build.agent_machine_id,
        "Effect connection no longer owns an updateable assignment; retaining \
         agent-active barrier"
      );
      false
    },
    Err(e) => {
      tracing::error!(
        %build_id,
        "failed to inspect Effect assignment after no-op update: {e}; \
         retaining agent-active barrier"
      );
      false
    },
  }
}

fn known_effect_outcome(
  outcome: &DispatchResult,
) -> Option<(BuildStatus, Option<&str>)> {
  match outcome {
    DispatchResult::Succeeded { error_message } => {
      Some((BuildStatus::Succeeded, error_message.as_deref()))
    },
    DispatchResult::Failed(error_message)
    | DispatchResult::InfraFailed(error_message)
    | DispatchResult::TransientFailed(error_message) => {
      Some((BuildStatus::Failed, Some(error_message)))
    },
    DispatchResult::TimedOut => {
      Some((BuildStatus::Timeout, Some("effect timed out")))
    },
    DispatchResult::OomKilled(error_message) => {
      Some((BuildStatus::OomKilled, Some(error_message)))
    },
    DispatchResult::Aborted
    | DispatchResult::Disconnected
    | DispatchResult::Refused(_) => None,
  }
}

async fn quarantine_ambiguous_effect(
  pool: &PgPool,
  cmd: &DispatchCommand,
  machine_id: Uuid,
) -> bool {
  if cmd.effect.is_none() {
    return true;
  }
  match repo::builds::quarantine_effect(
    pool,
    cmd.build_id,
    machine_id,
    cmd.attempt,
    circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR,
  )
  .await
  {
    Ok(true) => true,
    Ok(false) => {
      if effect_state_allows_connection_release(
        pool,
        cmd.build_id,
        machine_id,
        cmd.attempt,
      )
      .await
      {
        tracing::info!(
          build_id = %cmd.build_id,
          "Ignoring late Effect disconnect after ownership was released"
        );
        true
      } else {
        tracing::error!(
          build_id = %cmd.build_id,
          "could not quarantine ambiguous effect state; retaining \
           agent-active barrier"
        );
        false
      }
    },
    Err(e) => {
      tracing::error!(
        build_id = %cmd.build_id,
        "failed to quarantine ambiguous effect: {e}; retaining agent-active barrier"
      );
      false
    },
  }
}

#[expect(clippy::future_not_send, reason = "capnp future")]
async fn request_agent_abort(
  builder_cap: &builder::Client,
  build_id: Uuid,
) -> Result<(), capnp::Error> {
  let mut abort = builder_cap.abort_request();
  let build_id = build_id.to_string();
  abort.get().set_build_id(build_id.as_str());
  abort.send().promise.await?;
  Ok(())
}

/// An empty token when the effect did not ask for one.
async fn effect_git_token(
  pool: &PgPool,
  cfg: &ServerConfig,
  cmd: &DispatchCommand,
) -> misstep::Result<String> {
  let Some(effect) = cmd.effect.as_ref() else {
    return Ok(String::new());
  };
  if !repo::effect_git_token_requests::requested(pool, cmd.build_id).await? {
    return Ok(String::new());
  }
  if !effect.project_path.starts_with("github/") {
    misstep::bail!("GitToken is only minted for GitHub repositories");
  }
  let app = cfg.github_app.as_ref().ok_or_else(|| {
    misstep::report!("queue_runner.github_app is not configured")
  })?;
  app
    .repository_token(
      &effect.owner,
      &effect.repo,
      app.effect_repositories(&effect.owner, &effect.repo),
      circus_common::github_app::TokenPermission::Contents,
    )
    .await
}

fn set_effect_options(
  job: &mut build_assignment::Builder<'_>,
  effect: &EffectContext,
  api_base_url: &str,
  task_token: &str,
  git_token: &str,
) {
  let mut opts = job.reborrow().init_effect();
  opts.set_project_id(effect.project_id.as_str());
  opts.set_project_path(effect.project_path.as_str());
  opts.set_api_base_url(api_base_url);
  opts.set_owner(effect.owner.as_str());
  opts.set_repo(effect.repo.as_str());
  opts.set_branch(effect.branch.as_str());
  opts.set_tag(effect.tag.as_str());
  opts.set_is_default_branch(effect.is_default_branch);
  opts.set_task_token(task_token);
  opts.set_git_token(git_token);
}

fn parse_uuid_param(value: &str, name: &str) -> Result<Uuid, capnp::Error> {
  Uuid::parse_str(value)
    .map_err(|e| capnp::Error::failed(format!("bad {name}: {e}")))
}

pub(crate) fn read_bounded_text_list(
  list: capnp::text_list::Reader<'_>,
  field: &str,
  max_items: u32,
  max_item_len: usize,
) -> Result<Vec<String>, capnp::Error> {
  if list.len() > max_items {
    return Err(capnp::Error::failed(format!(
      "{field} has too many entries: {} > {max_items}",
      list.len()
    )));
  }
  list
    .iter()
    .enumerate()
    .map(|(idx, t)| -> Result<String, capnp::Error> {
      let value = t?.to_str()?.to_owned();
      let item_field = format!("{field}[{idx}]");
      validate_text_len(&item_field, &value, 1, max_item_len)?;
      Ok(value)
    })
    .collect()
}

fn validate_agent_capacity(
  systems: &[String],
  speed: f32,
  cpu: u32,
  max_jobs: u32,
) -> Result<(), capnp::Error> {
  if systems.is_empty() {
    return Err(capnp::Error::failed(
      "agent must advertise at least one system".into(),
    ));
  }
  if !speed.is_finite() || speed <= 0.0 {
    return Err(capnp::Error::failed(format!(
      "agent speed_factor must be finite and positive, got {speed}"
    )));
  }
  if cpu == 0 || i32::try_from(cpu).is_err() {
    return Err(capnp::Error::failed(format!(
      "agent cpu_count must be between 1 and {}, got {cpu}",
      i32::MAX
    )));
  }
  if max_jobs == 0 {
    return Err(capnp::Error::failed(
      "agent max_jobs must be greater than 0".into(),
    ));
  }
  if max_jobs > MAX_AGENT_MAX_JOBS {
    return Err(capnp::Error::failed(format!(
      "agent max_jobs {max_jobs} exceeds cap {MAX_AGENT_MAX_JOBS}",
    )));
  }
  Ok(())
}

fn configured_nonempty(value: Option<&str>) -> bool {
  value.is_some_and(|value| !value.trim().is_empty())
}

#[must_use]
fn effect_capability_enabled(
  requested: bool,
  ephemeral: bool,
  cache_substituter: Option<&str>,
  cache_public_key: Option<&str>,
) -> bool {
  requested
    && !ephemeral
    && configured_nonempty(cache_substituter)
    && configured_nonempty(cache_public_key)
}

fn validate_text_len(
  field: &str,
  value: &str,
  min: usize,
  max: usize,
) -> Result<(), capnp::Error> {
  let len = value.len();
  if len < min || len > max || value.chars().any(char::is_control) {
    return Err(capnp::Error::failed(format!(
      "{field} length/control validation failed: len={len}, expected \
       {min}..={max}"
    )));
  }
  Ok(())
}

fn validate_store_path(path: &str) -> Result<(), capnp::Error> {
  validate_text_len("store_path", path, 1, limits::MAX_STORE_PATH_LEN)?;
  if path == "/nix/store/"
    || !circus_nix::StorePath::is_valid(path, "/nix/store")
  {
    return Err(capnp::Error::failed(format!("invalid store path: {path}")));
  }
  Ok(())
}

fn validate_hash_text(field: &str, hash: &str) -> Result<(), capnp::Error> {
  validate_text_len(field, hash, 1, limits::MAX_HASH_LEN)
}

fn validate_upload_compression(compression: &str) -> Result<(), capnp::Error> {
  match compression {
    "zstd" | "xz" | "gzip" | "none" => Ok(()),
    other => {
      Err(capnp::Error::failed(format!(
        "unsupported upload compression: {other}"
      )))
    },
  }
}

/// Compares against every entry so timing does not reveal which one matched.
fn matching_token<'cfg, T>(
  allowed: &'cfg [T],
  token: &str,
  hash: fn(&T) -> &TokenHash,
) -> Option<&'cfg T> {
  let digest = Sha256::digest(token.as_bytes());
  let mut matched = None;
  for entry in allowed {
    if bool::from(hash(entry).as_bytes().ct_eq(&digest[..])) {
      matched = Some(entry);
    }
  }
  matched
}

/// With [`TlsState::pin_cn`], a presented client certificate must name the
/// agent.
fn check_pinned_name(
  cfg: &ServerConfig,
  peer_cert: &PeerCertIdentity,
  name: &str,
) -> Result<(), capnp::Error> {
  if !cfg.tls.as_ref().is_some_and(|tls| tls.pin_cn) || !peer_cert.presented {
    return Ok(());
  }

  match peer_cert.name.as_deref() {
    Some(cert_name) if cert_name == name => Ok(()),
    Some(cert_name) => {
      tracing::warn!(%name, cert_name, "cert name does not match agent name");
      Err(capnp::Error::failed("cert/name mismatch".into()))
    },
    None => {
      tracing::warn!(%name, "client cert has no name to pin");
      Err(capnp::Error::failed(
        "client cert has no pinned name".into(),
      ))
    },
  }
}

#[cfg(test)]
mod tests {
  use std::{cell::RefCell, rc::Rc};

  use super::*;
  use crate::rpc::pool::tests::meta_with;

  struct RecordingBuilder {
    aborted: Rc<RefCell<Vec<String>>>,
  }

  #[allow(refining_impl_trait_internal)]
  impl builder::Server for RecordingBuilder {
    fn assign(
      self: capnp::capability::Rc<Self>,
      _params: builder::AssignParams,
      _results: builder::AssignResults,
    ) -> Promise<(), capnp::Error> {
      Promise::ok(())
    }

    fn abort(
      self: capnp::capability::Rc<Self>,
      params: builder::AbortParams,
      _results: builder::AbortResults,
    ) -> Promise<(), capnp::Error> {
      let aborted = Rc::clone(&self.aborted);
      Promise::from_future(async move {
        let build_id = params.get()?.get_build_id()?.to_str()?.to_owned();
        aborted.borrow_mut().push(build_id);
        Ok(())
      })
    }

    fn shutdown(
      self: capnp::capability::Rc<Self>,
      _params: builder::ShutdownParams,
      _results: builder::ShutdownResults,
    ) -> Promise<(), capnp::Error> {
      Promise::ok(())
    }
  }

  #[test]
  fn matching_token_finds_the_matching_entry() {
    let token = "correct horse battery staple";
    let credential = RpcAgentToken {
      machine_id: Uuid::new_v4(),
      name:       "agent-01".to_owned(),
      token_hash: <[u8; 32]>::from(Sha256::digest(token.as_bytes())).into(),
    };
    let allowed = [credential];
    let hash: fn(&RpcAgentToken) -> &TokenHash =
      |credential| &credential.token_hash;
    assert!(matching_token(&allowed, token, hash).is_some());
    assert!(matching_token(&allowed, "other", hash).is_none());
  }

  /// Records the builds the runner aborts.
  struct Aborts(std::rc::Rc<std::cell::RefCell<Vec<Uuid>>>);

  #[allow(refining_impl_trait_internal)]
  impl builder::Server for Aborts {
    fn abort(
      self: capnp::capability::Rc<Self>,
      params: builder::AbortParams,
      _results: builder::AbortResults,
    ) -> Promise<(), capnp::Error> {
      Promise::from_future(async move {
        let id = params.get()?.get_build_id()?.to_str()?;
        let id = Uuid::parse_str(id)
          .map_err(|e| capnp::Error::failed(e.to_string()))?;
        self.0.borrow_mut().push(id);
        Ok(())
      })
    }
  }

  #[tokio::test(flavor = "current_thread")]
  #[expect(clippy::unwrap_used, reason = "a broken handoff fails the test")]
  async fn reclaim_aborts_only_builds_the_runner_refuses() {
    let meta = meta_with(Uuid::new_v4(), Uuid::new_v4(), 2);
    let agents = AgentPool::new();
    let mut adoptions = agents.take_adoptions().unwrap();
    let aborted = std::rc::Rc::default();
    let builder_cap: builder::Client =
      capnp_rpc::new_client(Aborts(std::rc::Rc::clone(&aborted)));

    // Two slots for three builds, so the last one has none.
    let (kept, refused, unslotted) =
      (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let reclaimed = [kept, refused, unslotted]
      .into_iter()
      .map(|build_id| (build_id, meta.try_acquire_slot()))
      .collect::<Vec<(Uuid, Option<SlotGuard>)>>();

    let worker = async {
      let mut held = Vec::new();
      for _ in 0..2 {
        let Adoption {
          build_id,
          slot,
          reply,
          ..
        } = adoptions.recv().await.unwrap();
        reply.send(build_id == kept).unwrap();
        if build_id == kept {
          held.push(slot);
        }
      }
      held
    };
    let ((), held) = tokio::join!(
      reclaim_inflight(builder_cap, Arc::clone(&meta), agents, reclaimed),
      worker
    );

    assert_eq!(*aborted.borrow(), [unslotted, refused]);
    let freed = meta.try_acquire_slot();
    assert!(freed.is_some(), "a refused adoption releases its slot");
    assert!(meta.try_acquire_slot().is_none());
    drop(held);
  }

  #[test]
  fn effects_capability_requires_persistent_agent_and_complete_cache_trust() {
    assert!(effect_capability_enabled(
      true,
      false,
      Some("https://cache.example"),
      Some("cache.example-1:key"),
    ));
    assert!(!effect_capability_enabled(
      false,
      false,
      Some("https://cache.example"),
      Some("cache.example-1:key"),
    ));
    assert!(!effect_capability_enabled(
      true,
      true,
      Some("https://cache.example"),
      Some("cache.example-1:key"),
    ));
    assert!(!effect_capability_enabled(
      true,
      false,
      Some("  "),
      Some("cache.example-1:key"),
    ));
    assert!(!effect_capability_enabled(
      true,
      false,
      Some("https://cache.example"),
      Some(""),
    ));
  }

  #[test]
  fn success_after_abort_request_is_a_known_terminal_outcome() {
    let result = DispatchResult::Succeeded {
      error_message: Some("completed before abort".into()),
    };
    let (status, message) =
      known_effect_outcome(&result).expect("success has a terminal outcome");
    assert_eq!(status, BuildStatus::Succeeded);
    assert_eq!(message, Some("completed before abort"));
    assert!(known_effect_outcome(&DispatchResult::Aborted).is_none());
  }

  #[tokio::test(flavor = "current_thread")]
  async fn cancellation_sends_builder_abort_for_the_assigned_build() {
    let aborted = Rc::new(RefCell::new(Vec::new()));
    let client: builder::Client = capnp_rpc::new_client(RecordingBuilder {
      aborted: Rc::clone(&aborted),
    });
    let build_id = Uuid::new_v4();

    request_agent_abort(&client, build_id)
      .await
      .expect("abort call succeeds");

    assert_eq!(aborted.borrow().as_slice(), &[build_id.to_string()]);
  }

  #[test]
  fn validate_store_path_rejects_prefix_only_and_traversal() {
    assert!(validate_store_path("/nix/store/abc123-package").is_ok());
    assert!(validate_store_path("/nix/store/").is_err());
    assert!(validate_store_path("/nix/store/abc..def").is_err());
    assert!(validate_store_path("/tmp/not-store").is_err());
  }
  #[test]
  fn effect_assignment_serializes_the_full_runtime_context() {
    let effect = crate::rpc::pool::EffectContext {
      project_id:        "42c80f70-58a9-44a1-b622-202d738f40af".into(),
      project_path:      "github/acme/infra".into(),
      owner:             "acme".into(),
      repo:              "infra".into(),
      branch:            "main".into(),
      tag:               String::new(),
      is_default_branch: true,
    };
    let mut message = capnp::message::Builder::new_default();
    {
      let mut job = message.init_root::<build_assignment::Builder<'_>>();
      set_effect_options(
        &mut job,
        &effect,
        "https://ci.example.org",
        "token",
        "",
      );
    }

    let job = message
      .get_root_as_reader::<build_assignment::Reader<'_>>()
      .expect("read assignment");
    assert!(job.has_effect());
    let opts = job.get_effect().expect("read effect options");
    assert_eq!(
      opts.get_project_id().expect("project id"),
      effect.project_id
    );
    assert_eq!(
      opts.get_project_path().expect("project path"),
      effect.project_path
    );
    assert_eq!(
      opts.get_api_base_url().expect("API base URL"),
      "https://ci.example.org"
    );
    assert_eq!(opts.get_owner().expect("owner"), effect.owner);
    assert_eq!(opts.get_repo().expect("repo"), effect.repo);
    assert_eq!(opts.get_branch().expect("branch"), effect.branch);
    assert_eq!(opts.get_tag().expect("tag"), effect.tag);
    assert!(opts.get_is_default_branch());
  }

  #[tokio::test(flavor = "current_thread")]
  #[expect(clippy::unwrap_used, reason = "Fine in tests")]
  async fn open_drv_upload_isolates_evaluator_tokens_and_cancels_deadline() {
    tokio::task::LocalSet::new()
      .run_until(async {
        let tmp = tempfile::tempdir().unwrap();
        let (eval_token, agent_token) = ("evaluator-secret", "agent-secret");
        let hash =
          |s: &str| <[u8; 32]>::from(Sha256::digest(s.as_bytes())).into();
        let rpc_cfg = RpcConfig {
          bind:                   "127.0.0.1:0".to_owned(),
          auth_tokens:            vec![RpcAgentToken {
            machine_id: Uuid::new_v4(),
            name:       "agent-1".to_owned(),
            token_hash: hash(agent_token),
          }],
          join_tokens:            Vec::new(),
          evaluator_tokens:       vec![RpcEvaluatorToken {
            name:       "eval-1".to_owned(),
            token_hash: hash(eval_token),
          }],
          max_connections:        16,
          max_connections_per_ip: 16,
          presign_expiry_secs:    3600,
          tls:                    None,
          allow_plaintext:        true,
          heartbeat_ttl_secs:     60,
          cache_substituter:      Some("https://cache.example.test".to_owned()),
          cache_public_key:       None,
          api_base_url:           None,
          oidc:                   None,
        };
        let ctx = Arc::new(crate::rpc::drv_upload::DrvUploadContext::new(
          Arc::new(crate::rpc::drv_upload::InflightDrvRoots::default()),
          tmp.path().join("roots"),
          tmp.path().join("store"),
        ));
        let server_cfg = Arc::new(
          ServerConfig::from_user(&rpc_cfg, tmp.path())
            .unwrap()
            .with_drv_upload(ctx),
        );
        let sink_opened = CancellationToken::new();
        let runner_cap: runner::Client = capnp_rpc::new_client(RunnerImpl {
          cfg:                server_cfg,
          pool:               AgentPool::new(),
          db_pool:            circus_common::db::build_pool(
            "postgres://localhost/unused",
            1,
          )
          .unwrap(),
          registered_machine: Arc::new(parking_lot::Mutex::new(None)),
          peer_cert:          PeerCertIdentity::default(),
          closed:             CancellationToken::new(),
          sink_opened:        sink_opened.clone(),
        });
        let open = |name: &str, token: &str, proto: &str| {
          let mut req = runner_cap.open_drv_upload_request();
          let mut auth = req.get().init_auth();
          auth.set_name(name);
          auth.set_auth_token(token);
          auth.set_proto_version(proto);
          req.send().promise
        };

        assert!(open("agent-1", agent_token, PROTO_VERSION).await.is_err());
        assert!(open("wrong-name", eval_token, PROTO_VERSION).await.is_err());
        assert!(open("eval-1", eval_token, "circus-proto/0").await.is_err());
        assert!(!sink_opened.is_cancelled());

        let resp = open("eval-1", eval_token, PROTO_VERSION).await.unwrap();
        assert_eq!(
          resp
            .get()
            .unwrap()
            .get_cache_substituter()
            .unwrap()
            .to_str()
            .unwrap(),
          "https://cache.example.test"
        );
        assert!(sink_opened.is_cancelled());
      })
      .await;
  }
}
