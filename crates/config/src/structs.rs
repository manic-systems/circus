use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use circus_logs::TracingConfig;
use circus_types::{
  BinaryCacheUpstream,
  ForgeType,
  GlobalRole,
  InputType,
  NotificationType,
  ProjectRole,
  net::AllowedHost,
};
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::queue::{BuilderSchedulingStrategy, QueueRunnerConfig};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
  pub database:      DatabaseConfig,
  pub server:        ServerConfig,
  #[serde(default)]
  pub ui:            UiConfig,
  pub evaluator:     EvaluatorConfig,
  pub queue_runner:  QueueRunnerConfig,
  pub gc:            GcConfig,
  pub logs:          LogConfig,
  pub notifications: NotificationsConfig,
  pub outbound:      OutboundConfig,
  pub cache:         CacheConfig,
  pub signing:       SigningConfig,
  #[serde(default)]
  pub cache_upload:  CacheUploadConfig,
  pub tracing:       TracingConfig,
  #[serde(default)]
  pub declarative:   DeclarativeConfig,
  #[serde(default)]
  pub oauth:         OAuthConfig,
  #[serde(default)]
  pub nix:           NixConfig,
  #[serde(default)]
  pub remote_cache:  RemoteCacheConfig,
}

/// A Bazel remote-execution API cache, action cache and CAS only, served by
/// `circus-remote-cache`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteCacheConfig {
  /// Holds a `cas/` and an `ac/` tree for every instance.
  pub root:         PathBuf,
  pub instances:    Vec<RemoteCacheInstance>,
  pub listeners:    Vec<RemoteCacheListener>,
  /// `host:port` serving Prometheus metrics at `/metrics` over plain HTTP.
  pub metrics_bind: Option<String>,
}

impl Default for RemoteCacheConfig {
  fn default() -> Self {
    Self {
      root:         PathBuf::from("/var/lib/circus/remote-cache"),
      instances:    Vec::new(),
      listeners:    Vec::new(),
      metrics_bind: None,
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCacheInstance {
  /// The REAPI `instance_name`, the URL path clients put after the port.
  pub name:          String,
  /// Least recently used blobs are evicted past this many bytes.
  #[serde(default = "default_remote_cas_max_bytes")]
  pub cas_max_bytes: u64,
  /// Least recently used action results are evicted past this many bytes.
  #[serde(default = "default_remote_ac_max_bytes")]
  pub ac_max_bytes:  u64,
}

const fn default_remote_cas_max_bytes() -> u64 {
  150 << 30
}

const fn default_remote_ac_max_bytes() -> u64 {
  4 << 30
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCacheListener {
  /// `host:port` to listen on. Without `tls` it speaks plain HTTP/2.
  pub bind:      String,
  /// Whether clients may upload. A read-only listener answers writes with
  /// `PERMISSION_DENIED`.
  #[serde(default)]
  pub writable:  bool,
  #[serde(default)]
  pub tls:       Option<RemoteCacheTls>,
  /// The instances this listener serves, every instance when empty.
  #[serde(default)]
  pub instances: Vec<String>,
}

/// TLS that requires a client certificate signed by `client_ca_file`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCacheTls {
  pub cert_file:      PathBuf,
  pub key_file:       PathBuf,
  #[serde(alias = "client_ca")]
  pub client_ca_file: PathBuf,
  /// PEM certificate revocation lists checked against client certificates,
  /// read at startup.
  #[serde(default)]
  pub crl_file:       Option<PathBuf>,
}

/// Outbound HTTP to URLs that projects configure.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutboundConfig {
  /// Internal hosts and ranges that repository and notification URLs may
  /// still reach.
  pub allow_internal: Vec<AllowedHost>,
}

/// Nix-specific settings, primarily for non-standard Nix installations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NixConfig {
  /// Path to the Nix store directory. Defaults to `/nix/store`.
  /// Override when Nix is installed with a relocated store (e.g. on macOS
  /// with a non-standard APFS volume or a multi-user install under a
  /// different prefix).
  pub store_dir: PathBuf,
}

impl Default for NixConfig {
  fn default() -> Self {
    Self {
      store_dir: PathBuf::from("/nix/store"),
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DatabaseConfig {
  pub url:             String,
  /// Path to a file containing the database URL. Read at startup; overrides
  /// `url` when set. Preferred for production deployments where the URL
  /// contains credentials.
  pub url_file:        Option<PathBuf>,
  pub max_connections: u32,
  pub connect_timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "ServerConfig mirrors independent TOML switches"
)]
#[serde(default)]
pub struct ServerConfig {
  pub host:                               String,
  pub port:                               u16,
  pub request_timeout:                    u64,
  pub max_body_size:                      usize,
  pub api_key:                            Option<String>,
  /// Path to a file containing the API key.
  pub api_key_file:                       Option<PathBuf>,
  pub allowed_origins:                    Vec<String>,
  pub cors_permissive:                    bool,
  pub rate_limit_rps:                     Option<u64>,
  pub rate_limit_burst:                   Option<u32>,
  /// Allowed URL schemes for repository URLs. Insecure schemes emit a warning
  /// on startup
  pub allowed_url_schemes:                Vec<String>,
  /// Force Secure flag on session cookies (enable when behind HTTPS reverse
  /// proxy)
  pub force_secure_cookies:               bool,
  /// Optional regex for email format validation.
  /// When unset (the default), only structural checks are applied: the address
  /// must be non-empty, at most 255 characters, and contain `@`. Set this to
  /// enforce a stricter pattern, e.g.:
  /// `'^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$'`
  pub email_validation_regex:             Option<String>,
  /// LDAP authentication configuration.
  pub ldap:                               Option<LdapConfig>,
  /// Accept username and password logins on the dashboard. Turning this off
  /// requires another way in, such as an OIDC provider.
  #[serde(default = "default_true")]
  pub password_login:                     bool,
  /// Dashboard page-level access policy.
  pub page_access:                        PageAccessConfig,
  /// Allow admins to read and replace the config file through the
  /// dashboard/API.
  pub config_editor_enabled:              bool,
  /// Require a valid API key/session for read-only `/api/v1` requests.
  #[serde(default = "default_true")]
  pub require_api_key_for_reads:          bool,
  /// Serve the generated `OpenAPI` document at `/api/v1/openapi.json`.
  #[serde(default = "default_true")]
  pub openapi_enabled:                    bool,
  /// Key used to encrypt webhook secrets before database storage.
  pub webhook_secret_encryption_key:      Option<String>,
  /// Path to a file containing the webhook secret encryption key.
  pub webhook_secret_encryption_key_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
  /// Mount any bundled UI route. Disable this for API-only/headless
  /// deployments.
  pub enabled:         bool,
  /// Mount server-rendered dashboard, login, and logout pages.
  pub dashboard:       bool,
  /// Serve bundled static UI assets.
  pub assets:          bool,
  /// Display name rendered in the dashboard sidebar and document title.
  pub brand_name:      String,
  /// Short subtitle rendered under the brand name.
  pub brand_subtitle:  String,
  /// Optional logo URL. Use `/static/custom/<file>` with `static_dir` for
  /// self-hosted logos.
  pub logo_url:        Option<String>,
  /// Optional favicon URL. Use `/static/custom/<file>` with `static_dir` for
  /// self-hosted favicons.
  pub favicon_url:     Option<String>,
  /// Optional CSS file served at `/static/custom.css` after bundled styles.
  pub custom_css:      Option<PathBuf>,
  /// Optional directory served below `/static/custom/`.
  pub static_dir:      Option<PathBuf>,
  /// CSS custom properties emitted at `/static/theme.css`.
  pub css_variables:   BTreeMap<String, String>,
  /// Channel types for split deployments where only workers hold credentials.
  pub global_channels: Vec<NotificationType>,
}

impl UiConfig {
  #[must_use]
  pub const fn dashboard_enabled(&self) -> bool {
    self.enabled && self.dashboard
  }

  #[must_use]
  pub const fn assets_enabled(&self) -> bool {
    self.enabled && self.assets
  }
}

#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum PageAccessLevel {
  /// Anyone can view the page.
  #[default]
  Public,
  /// A logged-in user or API key session is required.
  Authenticated,
  /// Only administrators can view the page.
  Admin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PageAccessConfig {
  pub home:         PageAccessLevel,
  pub projects:     PageAccessLevel,
  pub project:      PageAccessLevel,
  pub jobset:       PageAccessLevel,
  pub jobset_jobs:  PageAccessLevel,
  pub evaluations:  PageAccessLevel,
  pub evaluation:   PageAccessLevel,
  pub builds:       PageAccessLevel,
  pub build:        PageAccessLevel,
  pub queue:        PageAccessLevel,
  pub channels:     PageAccessLevel,
  pub channel:      PageAccessLevel,
  pub news:         PageAccessLevel,
  pub starred:      PageAccessLevel,
  pub metrics:      PageAccessLevel,
  pub caches:       PageAccessLevel,
  pub cache_detail: PageAccessLevel,
  pub cache_nars:   PageAccessLevel,
}

impl Default for PageAccessConfig {
  fn default() -> Self {
    Self {
      home:         PageAccessLevel::Public,
      projects:     PageAccessLevel::Authenticated,
      project:      PageAccessLevel::Authenticated,
      jobset:       PageAccessLevel::Authenticated,
      jobset_jobs:  PageAccessLevel::Authenticated,
      evaluations:  PageAccessLevel::Authenticated,
      evaluation:   PageAccessLevel::Authenticated,
      builds:       PageAccessLevel::Authenticated,
      build:        PageAccessLevel::Authenticated,
      queue:        PageAccessLevel::Admin,
      channels:     PageAccessLevel::Authenticated,
      channel:      PageAccessLevel::Authenticated,
      news:         PageAccessLevel::Authenticated,
      starred:      PageAccessLevel::Authenticated,
      metrics:      PageAccessLevel::Admin,
      caches:       PageAccessLevel::Admin,
      cache_detail: PageAccessLevel::Admin,
      cache_nars:   PageAccessLevel::Admin,
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "EvaluatorConfig mirrors independent TOML switches"
)]
#[serde(default)]
pub struct EvaluatorConfig {
  pub poll_interval:        u64,
  pub git_timeout:          u64,
  pub nix_timeout:          u64,
  /// Optional wall-clock limit for an entire evaluation. `None` disables it.
  pub max_eval_time:        Option<u64>,
  pub max_concurrent_evals: usize,
  pub work_dir:             PathBuf,
  pub restrict_eval:        bool,
  pub allow_ifd:            bool,
  /// Extra `allowed-uris` prefixes honored under `restrict_eval`, merged with
  /// the lock-derived set when `auto_allowed_uris` is on.
  pub allowed_uris:         Vec<String>,

  /// Derive `allowed-uris` from committed flake and Tack lock files.
  pub auto_allowed_uris: bool,

  /// Refuse a flake jobset that has no committed `flake.lock`.
  pub require_locked_flake: bool,

  /// Whether to abort on the first evaluation cycle error instead of logging
  /// and retrying.
  pub strict_errors: bool,

  /// Number of evix worker subprocesses spawned per evaluation. Each worker
  /// initializes a full Nix evaluator, so higher counts increase parallelism
  /// at the cost of memory. Reduce this on memory-constrained hosts.
  pub eval_workers: usize,

  /// Hard data-segment limit, in MiB, for each Nix evaluator subprocess
  /// (at least 256 MiB). Applies per evix worker and auxiliary `nix` process.
  /// Evix recycles workers at 75% of this value so they restart before
  /// hitting the hard cap. `None` disables the limit.
  pub memory_limit_mb: Option<u64>,

  /// Systems to keep when creating builds. A list keeps exactly those,
  /// `"auto"` keeps what connected agents advertise, and [`None`] keeps
  /// everything.
  pub systems: Option<EvaluatorSystems>,

  /// Identity recorded on claimed evaluations. Defaults to the host name.
  pub name: Option<String>,

  /// Directory under `/nix/var/nix/gcroots` for temporary derivation GC roots
  /// held while an evaluation is in progress.
  pub gc_roots_dir: Option<PathBuf>,

  /// Substituter URLs checked when skipping already-cached dependency builds.
  /// Defaults to the runner's `cache_substituter` merged with the local Nix
  /// substituters.
  pub substituters: Option<Vec<String>>,

  /// Remote runner RPC endpoint for uploading derivation closures before
  /// recording builds. Leave unset when sharing the runner's Nix store.
  pub runner: Option<EvaluatorRunnerConfig>,
}

/// Connection settings for uploading derivation closures to a remote runner.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EvaluatorRunnerConfig {
  /// Runner RPC endpoint (`circus+tls://host:port` or `circus://host:port`).
  pub url:             String,
  /// Bearer token matching an entry in `queue_runner.rpc.evaluator_tokens`.
  pub token:           Option<String>,
  /// File containing the bearer token. Used when `token` is unset.
  pub token_file:      Option<PathBuf>,
  /// Allow sending `token` over plain TCP (`circus://`) without TLS.
  pub allow_plaintext: bool,
  /// Optional TLS trust and mTLS client identity material.
  pub tls:             Option<crate::RpcClientTlsConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EvaluatorSystems {
  List(Vec<String>),
  /// Any bare string parses here, validation accepts only `"auto"`.
  Keyword(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GcConfig {
  pub gc_roots_dir:                   PathBuf,
  pub enabled:                        bool,
  pub max_age_days:                   u64,
  pub cleanup_interval:               u64,
  /// Successful builds to retain per branch job and system; zero is age-only.
  pub keep_successful_builds:         u32,
  /// Overrides keyed by project name, including zero to opt out.
  pub project_keep_successful_builds: BTreeMap<String, u32>,
}

impl GcConfig {
  #[must_use]
  pub fn retains_successful_builds(&self) -> bool {
    self.keep_successful_builds != 0
      || self
        .project_keep_successful_builds
        .values()
        .any(|&n| n != 0)
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LogConfig {
  pub log_dir:  PathBuf,
  pub compress: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct OAuthConfig {
  pub github: Option<GitHubOAuthConfig>,
  pub oidc:   BTreeMap<String, OidcProviderConfig>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct GitHubOAuthConfig {
  pub client_id:          String,
  #[serde(default)]
  pub client_secret:      String,
  /// Path to a file containing the OAuth client secret.
  pub client_secret_file: Option<PathBuf>,
  pub redirect_uri:       String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct OidcProviderConfig {
  pub display_name:             String,
  pub issuer_url:               String,
  pub client_id:                String,
  pub client_secret:            Option<String>,
  pub client_secret_file:       Option<PathBuf>,
  pub redirect_uri:             String,
  #[serde(default = "default_oidc_scopes")]
  pub scopes:                   Vec<String>,
  #[serde(default = "default_groups_claim")]
  pub groups_claim:             String,
  #[serde(default = "default_role")]
  pub default_role:             GlobalRole,
  #[serde(default)]
  pub allowed_groups:           Vec<String>,
  #[serde(default)]
  pub role_mappings:            Vec<OidcRoleMapping>,
  /// Seconds a session from this provider lasts, so role or group changes at
  /// the provider apply by the next sign-in. Defaults to seven days.
  pub session_max_age:          Option<u64>,
  /// Where the provider sends the browser after signing out there. Setting it
  /// makes circus logout end the provider session too, and it must be
  /// registered with the provider.
  pub post_logout_redirect_uri: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OidcRoleMapping {
  pub group: String,
  pub role:  GlobalRole,
}

fn default_oidc_scopes() -> Vec<String> {
  vec!["profile".into(), "email".into(), "groups".into()]
}

fn default_groups_claim() -> String {
  "groups".into()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
// Manual Default impl below so the default tree fed into `config-rs` matches
// the per-field `#[serde(default = ...)]` annotations. `#[derive(Default)]`
// would silently set `enable_retry_queue = false`, which is wrong.
pub struct NotificationsConfig {
  /// Public Circus URL used to link commit statuses to their build pages.
  pub public_url:                  Option<Url>,
  pub webhook_url:                 Option<String>,
  /// Path to a file containing the generic webhook URL.
  pub webhook_url_file:            Option<PathBuf>,
  pub github_token:                Option<String>,
  /// Path to a file containing the GitHub token.
  pub github_token_file:           Option<PathBuf>,
  /// GitHub App ID for minting check-run installation tokens.
  pub github_app_id:               Option<u64>,
  /// GitHub App PEM private key for check-run installation tokens.
  pub github_app_private_key:      Option<String>,
  /// Path to a file containing the GitHub App PEM private key.
  pub github_app_private_key_file: Option<PathBuf>,
  pub gitea_url:                   Option<String>,
  pub gitea_token:                 Option<String>,
  /// Path to a file containing the Gitea token.
  pub gitea_token_file:            Option<PathBuf>,
  pub gitlab_url:                  Option<String>,
  pub gitlab_token:                Option<String>,
  /// Path to a file containing the GitLab token.
  pub gitlab_token_file:           Option<PathBuf>,
  pub email:                       Option<EmailConfig>,
  pub alerts:                      Option<AlertConfig>,
  /// Slack incoming webhook notification.
  pub slack:                       Option<SlackNotificationConfig>,
  /// Discord incoming webhook notification.
  pub discord:                     Option<DiscordNotificationConfig>,
  /// Enable notification retry queue (persistent, with exponential backoff)
  #[serde(default = "default_true")]
  pub enable_retry_queue:          bool,
  /// Maximum retry attempts per notification (default 5)
  #[serde(default = "default_notification_max_attempts")]
  pub max_retry_attempts:          i32,
  /// Retention period for old completed/failed tasks in days (default 7)
  #[serde(default = "default_notification_retention_days")]
  pub retention_days:              i64,
  /// Polling interval for retry worker in seconds (default 5)
  #[serde(default = "default_notification_poll_interval")]
  pub retry_poll_interval:         u64,
}

impl Default for NotificationsConfig {
  fn default() -> Self {
    Self {
      public_url:                  None,
      webhook_url:                 None,
      webhook_url_file:            None,
      github_token:                None,
      github_token_file:           None,
      github_app_id:               None,
      github_app_private_key:      None,
      github_app_private_key_file: None,
      gitea_url:                   None,
      gitea_token:                 None,
      gitea_token_file:            None,
      gitlab_url:                  None,
      gitlab_token:                None,
      gitlab_token_file:           None,
      email:                       None,
      alerts:                      None,
      slack:                       None,
      discord:                     None,
      enable_retry_queue:          default_true(),
      max_retry_attempts:          default_notification_max_attempts(),
      retention_days:              default_notification_retention_days(),
      retry_poll_interval:         default_notification_poll_interval(),
    }
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertConfig {
  pub enabled:             bool,
  pub error_threshold:     f64,
  pub time_window_minutes: i64,
}

impl Default for AlertConfig {
  fn default() -> Self {
    Self {
      enabled:             false,
      error_threshold:     20.0,
      time_window_minutes: 60,
    }
  }
}

/// Slack incoming webhook notification configuration.
#[derive(Clone, Serialize, Deserialize)]
pub struct SlackNotificationConfig {
  #[serde(default)]
  pub webhook_url:      String,
  /// Path to a file containing the Slack webhook URL.
  pub webhook_url_file: Option<PathBuf>,
  /// Only send notifications for failed builds (default false).
  #[serde(default)]
  pub on_failure_only:  bool,
}

/// Discord incoming webhook notification configuration.
#[derive(Clone, Serialize, Deserialize)]
pub struct DiscordNotificationConfig {
  #[serde(default)]
  pub webhook_url:      String,
  /// Path to a file containing the Discord webhook URL.
  pub webhook_url_file: Option<PathBuf>,
  /// Only send notifications for failed builds (default false).
  #[serde(default)]
  pub on_failure_only:  bool,
}

/// LDAP authentication configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LdapConfig {
  /// LDAP server URL, e.g. `<ldap://host:389>` or `<ldaps://host:636>`.
  pub url:              String,
  /// Bind DN template with `{username}` placeholder.
  pub bind_dn_template: String,
  /// Base DN for user searches.
  pub base_dn:          String,
  /// Path to a custom CA certificate for TLS verification.
  pub tls_ca_cert:      Option<PathBuf>,
  /// Whether LDAP auth is enabled (default true).
  #[serde(default = "default_true")]
  pub enabled:          bool,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct EmailConfig {
  pub smtp_host:          String,
  pub smtp_port:          u16,
  pub smtp_user:          Option<String>,
  pub smtp_password:      Option<String>,
  /// Path to a file containing the SMTP password.
  pub smtp_password_file: Option<PathBuf>,
  pub from_address:       String,
  pub to_addresses:       Vec<String>,
  pub tls:                bool,
  pub on_failure_only:    bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheConfig {
  pub enabled:         bool,
  pub secret_key_file: Option<PathBuf>,
  /// Public URL of this binary cache (for channel manifest endpoints)
  pub cache_url:       Option<String>,
  #[serde(default)]
  pub upstreams:       Vec<BinaryCacheUpstream>,
  /// Retention and size-pressure policy for uploaded NAR objects.
  pub gc:              CacheGcConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheGcConfig {
  /// Start size-pressure cleanup above this many stored bytes.
  pub max_size_bytes:    Option<i64>,
  /// Continue cleanup until stored bytes are at or below this value.
  pub target_size_bytes: Option<i64>,
  /// Delete uploaded NARs not fetched within this many days.
  pub max_age_days:      Option<u32>,
  /// Seconds between automatic cache cleanup cycles.
  pub cleanup_interval:  u64,
}

impl CacheGcConfig {
  #[must_use]
  pub const fn is_enabled(&self) -> bool {
    self.max_size_bytes.is_some() || self.max_age_days.is_some()
  }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct SigningConfig {
  pub enabled:    bool,
  pub key_file:   Option<PathBuf>,
  /// Lets the server advertise the key without being able to read the secret.
  pub public_key: Option<String>,
}

/// Length of a full Nix secret key payload: 32-byte seed + 32-byte public key.
const SECRET_KEY_BYTES: usize = 64;

/// Pure transform of a `<name>:<base64(64 bytes)>` secret key into its
/// `<name>:<base64(32-byte public)>` counterpart.
#[must_use]
pub fn public_key_from_secret(secret: &str) -> Option<String> {
  let (name, b64) = secret.split_once(':')?;
  if name.is_empty() {
    return None;
  }
  let bytes = BASE64.decode(b64.trim().as_bytes()).ok()?;
  if bytes.len() != SECRET_KEY_BYTES {
    return None;
  }
  let public = BASE64.encode(&bytes[32..SECRET_KEY_BYTES]);
  Some(format!("{name}:{public}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheUploadConfig {
  pub enabled:                    bool,
  pub store_uri:                  Option<String>,
  /// S3-specific configuration (used when `store_uri` starts with s3://)
  pub s3:                         Option<S3CacheConfig>,
  /// Selects agent-direct uploads into the `ssh-ng://` store at
  /// `store_uri`, served over HTTP by harmonia.
  pub nix_store:                  Option<NixStoreCacheConfig>,
  /// Number of concurrent `nix copy` invocations for multi-output builds
  /// (default 4)
  #[serde(default = "default_upload_concurrency")]
  pub upload_concurrency:         usize,
  /// Maximum retry attempts per path before giving up (default 3)
  #[serde(default = "default_upload_retries")]
  pub upload_max_retries:         u32,
  /// If true, mark the build as failed when the cache upload exhausts its
  /// retry budget. If false (the default), log the error and let the build
  /// succeed; the operator can re-push out of band.
  #[serde(default)]
  pub fail_build_on_upload_error: bool,
  /// Wire compression for the agent's presigned-upload path. The agent
  /// streams the NAR through the chosen encoder before `PUTing` to S3, and
  /// the runner records this in the narinfo `Compression:` field.
  /// Accepted values: `zstd`, `xz`, `gzip`, `none`. Defaults to `zstd`.
  #[serde(default = "default_upload_compression")]
  pub compression:                String,
}

const fn default_upload_concurrency() -> usize {
  4
}

fn default_upload_compression() -> String {
  "zstd".to_owned()
}

const fn default_upload_retries() -> u32 {
  3
}

impl Default for CacheUploadConfig {
  fn default() -> Self {
    Self {
      enabled:                    false,
      store_uri:                  None,
      s3:                         None,
      nix_store:                  None,
      upload_concurrency:         default_upload_concurrency(),
      upload_max_retries:         default_upload_retries(),
      fail_build_on_upload_error: false,
      compression:                default_upload_compression(),
    }
  }
}

/// Where uploaded outputs live, classified once from the validated
/// `[cache_upload]` table.
#[derive(Debug, Clone, Copy)]
pub enum CacheBackend<'cfg> {
  /// An S3 bucket. Agents upload through presigned URLs when `s3` carries
  /// credentials, otherwise the runner runs `nix copy`.
  S3 {
    store_uri: &'cfg str,
    s3:        Option<&'cfg S3CacheConfig>,
  },
  /// A remote Nix store that agents copy into themselves.
  NixStore {
    store_uri: &'cfg str,
    config:    &'cfg NixStoreCacheConfig,
  },
  /// Any other store the runner pushes to with `nix copy`.
  Copy { store_uri: &'cfg str },
}

impl CacheUploadConfig {
  /// `None` without a `store_uri`. Valid only after [`Config::validate`].
  #[must_use]
  pub fn backend(&self) -> Option<CacheBackend<'_>> {
    let store_uri = self.store_uri.as_deref()?;
    if let Some(config) = &self.nix_store {
      return Some(CacheBackend::NixStore { store_uri, config });
    }
    if store_uri.starts_with("s3://") {
      return Some(CacheBackend::S3 {
        store_uri,
        s3: self.s3.as_ref(),
      });
    }
    Some(CacheBackend::Copy { store_uri })
  }
}

/// A remote Nix store, reached over `ssh-ng`, as the binary cache.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NixStoreCacheConfig {
  /// `ssh-ng://` store for the runner. Its user must be in the store
  /// host's `trusted-users`, unlike the agents' `store_uri` user.
  pub admin_store_uri: String,
  /// Base URL clients fetch NARs from, the harmonia serving that store.
  pub public_url:      Url,
  /// Absolute directory on the store host for the runner's GC roots,
  /// writable by the admin user.
  pub gc_roots_dir:    PathBuf,
  /// Secret key the store host trusts for agent uploads. Clients must never
  /// trust its public half. Only the queue runner reads it.
  pub ingest_key_file: Option<PathBuf>,
  #[serde(default)]
  pub verify:          NixStoreVerify,
}

/// How the runner checks an uploaded output before publishing it.
#[derive(
  Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum NixStoreVerify {
  /// Compare the store's path info with what was signed. Does not scan the
  /// NAR, so references the agent left out go unnoticed.
  #[default]
  Metadata,
  /// Also stream the NAR from the store and scan it for references.
  Nar,
}

/// S3-specific cache configuration.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct S3CacheConfig {
  /// AWS region (e.g., "us-east-1")
  pub region:                 Option<String>,
  /// Path prefix within the bucket (e.g., "nix-cache/"). Combined with any
  /// path already present in `cache_upload.store_uri`.
  pub prefix:                 Option<String>,
  /// AWS access key ID. Required for presigned agent uploads and server-side
  /// private S3 redirects; `nix copy` may still use ambient credentials.
  pub access_key_id:          Option<String>,
  /// AWS secret access key. Required when `access_key_id` is set.
  pub secret_access_key:      Option<String>,
  /// Path to a file containing the AWS secret access key.
  pub secret_access_key_file: Option<PathBuf>,
  /// Session token for temporary credentials (optional)
  pub session_token:          Option<String>,
  /// Path to a file containing the AWS session token.
  pub session_token_file:     Option<PathBuf>,
  /// Endpoint URL for S3-compatible services (e.g., `MinIO`)
  pub endpoint_url:           Option<String>,
  /// Whether to use path-style addressing (for `MinIO` compatibility)
  pub use_path_style:         bool,
}

/// These are upserted on server startup, enabling fully declarative operation.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DeclarativeConfig {
  /// Allow API and dashboard mutations of declaratively managed projects.
  pub allow_runtime_mutation: bool,
  pub projects:               Vec<DeclarativeProject>,
  pub api_keys:               Vec<DeclarativeApiKey>,
  pub users:                  Vec<DeclarativeUser>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeProject {
  pub name:                   String,
  pub repository_url:         String,
  pub description:            Option<String>,
  /// Override the global declarative runtime-mutation policy for this project.
  pub allow_runtime_mutation: Option<bool>,
  #[serde(default = "default_true")]
  pub cache_enabled:          bool,
  pub cache_url:              Option<String>,
  #[serde(default)]
  pub cache_upstreams:        Vec<BinaryCacheUpstream>,
  #[serde(default)]
  pub jobsets:                Vec<DeclarativeJobset>,
  /// Notification configurations for this project
  #[serde(default)]
  pub notifications:          Vec<DeclarativeNotification>,
  /// Webhook configurations for this project
  #[serde(default)]
  pub webhooks:               Vec<DeclarativeWebhook>,
  /// Release channels for this project
  #[serde(default)]
  pub channels:               Vec<DeclarativeChannel>,
  /// Project members with their roles
  #[serde(default)]
  pub members:                Vec<DeclarativeProjectMember>,
}

/// Declarative notification configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeNotification {
  /// Notification type: `github_status`, `email`, `gitlab_status`,
  /// `gitea_status`, `webhook`
  pub notification_type: NotificationType,
  /// Type-specific configuration (JSON object)
  pub config:            serde_json::Value,
  #[serde(default = "default_true")]
  pub enabled:           bool,
}

/// Declarative webhook configuration.
#[derive(Clone, Serialize, Deserialize)]
pub struct DeclarativeWebhook {
  /// Forge type: github, gitea, gitlab
  pub forge_type:  ForgeType,
  /// Webhook secret (inline, for dev/testing only)
  pub secret:      Option<String>,
  /// Path to a file containing the webhook secret (for production)
  pub secret_file: Option<String>,
  #[serde(default = "default_true")]
  pub enabled:     bool,
}

/// Declarative channel configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeChannel {
  pub name:        String,
  /// Name of the jobset this channel tracks (resolved during bootstrap)
  pub jobset_name: String,
}

/// Declarative project member configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeProjectMember {
  /// Username of the member (must exist in users)
  pub username: String,
  /// Role: member, maintainer, or admin
  #[serde(default = "default_member_role")]
  pub role:     ProjectRole,
}

const fn default_member_role() -> ProjectRole {
  ProjectRole::Member
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeJobset {
  pub name:              String,
  pub nix_expression:    String,
  #[serde(default = "default_true")]
  pub enabled:           bool,
  #[serde(default = "default_true")]
  pub flake_mode:        bool,
  #[serde(default = "default_check_interval")]
  pub check_interval:    i32,
  /// Trigger mode: `source_change` or `interval`.
  pub trigger_mode:      Option<String>,
  /// Jobset state: disabled, enabled, `one_shot`, or `one_at_a_time`
  pub state:             Option<String>,
  /// Git branch to track (defaults to repository default branch)
  pub branch:            Option<String>,
  /// Glob pattern for repository branches to evaluate, for example `*`.
  pub branch_pattern:    Option<String>,
  /// Glob pattern for repository tags to evaluate, for example `v*`.
  pub tag_pattern:       Option<String>,
  /// Scheduling priority shares (default 100, higher = more priority)
  #[serde(default = "default_scheduling_shares")]
  pub scheduling_shares: i32,
  /// Number of recent successful evaluations to retain (default 3)
  pub keep_nr:           Option<i32>,
  #[serde(default)]
  pub systems:           Option<Vec<String>>,
  /// Cancel older automated work when a newer revision enters the same stream.
  #[serde(default)]
  pub only_build_latest: bool,
  /// Git pathspecs; a source evaluation runs when any matching path changes.
  #[serde(default)]
  pub path_filters:      Vec<String>,
  /// Seconds before a build is killed, overriding
  /// `queue_runner.build_timeout`.
  pub build_timeout:     Option<i32>,
  /// Jobset inputs for parameterized evaluations
  #[serde(default)]
  pub inputs:            Vec<DeclarativeJobsetInput>,
}

/// Declarative jobset input for parameterized builds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeJobsetInput {
  pub name:       String,
  /// Input type: git, string, boolean, path, or build
  pub input_type: InputType,
  pub value:      String,
  /// Git revision (for git inputs)
  pub revision:   Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DeclarativeApiKey {
  pub name:     String,
  /// API key provided inline (for dev/testing only).
  pub key:      Option<String>,
  /// Path to a file containing the API key (for production use with secrets).
  pub key_file: Option<String>,
  #[serde(default = "default_role")]
  pub role:     GlobalRole,
}

/// Declarative user definition for configuration-driven user management.
#[derive(Clone, Serialize, Deserialize)]
pub struct DeclarativeUser {
  pub username:      String,
  pub email:         String,
  pub full_name:     Option<String>,
  /// Password provided inline (for dev/testing only).
  pub password:      Option<String>,
  /// Path to a file containing the password (for production use with secrets).
  pub password_file: Option<String>,
  #[serde(default = "default_user_role")]
  pub role:          GlobalRole,
  #[serde(default = "default_true")]
  pub enabled:       bool,
}

const fn default_user_role() -> GlobalRole {
  GlobalRole::ReadOnly
}

const fn default_true() -> bool {
  true
}

const fn default_check_interval() -> i32 {
  60
}

const fn default_scheduling_shares() -> i32 {
  100
}

const fn default_role() -> GlobalRole {
  GlobalRole::ReadOnly
}

const fn default_notification_max_attempts() -> i32 {
  5
}

const fn default_notification_retention_days() -> i64 {
  7
}

const fn default_notification_poll_interval() -> u64 {
  5
}

impl Default for DatabaseConfig {
  fn default() -> Self {
    Self {
      url:             "postgresql://circus:password@localhost/circus"
        .to_string(),
      url_file:        None,
      max_connections: 20,
      connect_timeout: 30,
    }
  }
}
impl Default for ServerConfig {
  fn default() -> Self {
    Self {
      host:                               "127.0.0.1".to_string(),
      port:                               3000,
      request_timeout:                    30,
      max_body_size:                      10 * 1024 * 1024, // 10MB
      api_key:                            None,
      api_key_file:                       None,
      allowed_origins:                    Vec::new(),
      cors_permissive:                    false,
      rate_limit_rps:                     None,
      rate_limit_burst:                   None,
      allowed_url_schemes:                vec![
        "https".into(),
        "git".into(),
        "ssh".into(),
      ],
      force_secure_cookies:               false,
      email_validation_regex:             None,
      ldap:                               None,
      password_login:                     true,
      page_access:                        PageAccessConfig::default(),
      config_editor_enabled:              false,
      require_api_key_for_reads:          true,
      openapi_enabled:                    true,
      webhook_secret_encryption_key:      None,
      webhook_secret_encryption_key_file: None,
    }
  }
}

impl Default for UiConfig {
  fn default() -> Self {
    Self {
      enabled:         true,
      dashboard:       true,
      assets:          true,
      brand_name:      "circus".to_string(),
      brand_subtitle:  "Nix CI".to_string(),
      logo_url:        None,
      favicon_url:     None,
      custom_css:      None,
      static_dir:      None,
      css_variables:   BTreeMap::new(),
      global_channels: Vec::new(),
    }
  }
}

impl Default for EvaluatorConfig {
  fn default() -> Self {
    Self {
      poll_interval:        60,
      git_timeout:          600,
      nix_timeout:          1800,
      max_eval_time:        None,
      max_concurrent_evals: 4,
      work_dir:             PathBuf::from("/tmp/circus-evaluator"),
      restrict_eval:        true,
      allow_ifd:            false,
      allowed_uris:         Vec::new(),
      auto_allowed_uris:    true,
      require_locked_flake: false,
      strict_errors:        false,
      eval_workers:         4,
      memory_limit_mb:      None,
      systems:              None,
      name:                 None,
      gc_roots_dir:         None,
      substituters:         None,
      runner:               None,
    }
  }
}

impl Default for GcConfig {
  fn default() -> Self {
    Self {
      gc_roots_dir:                   PathBuf::from(
        "/nix/var/nix/gcroots/per-user/circus/circus-roots",
      ),
      enabled:                        true,
      max_age_days:                   30,
      cleanup_interval:               3600,
      keep_successful_builds:         0,
      project_keep_successful_builds: BTreeMap::new(),
    }
  }
}

impl Default for LogConfig {
  fn default() -> Self {
    Self {
      log_dir:  PathBuf::from("/var/lib/circus/logs"),
      compress: false,
    }
  }
}

impl Default for CacheConfig {
  fn default() -> Self {
    Self {
      enabled:         true,
      secret_key_file: None,
      cache_url:       None,
      upstreams:       Vec::new(),
      gc:              CacheGcConfig::default(),
    }
  }
}

impl Default for CacheGcConfig {
  fn default() -> Self {
    Self {
      max_size_bytes:    None,
      target_size_bytes: None,
      max_age_days:      None,
      cleanup_interval:  3600,
    }
  }
}

/// Fields that can be updated at runtime via SIGHUP without a restart.
/// Fields that require restart (e.g. `workers`, database pool) are excluded.
#[derive(Debug, Clone)]
pub struct HotConfig {
  pub poll_interval:           Duration,
  pub build_timeout:           Duration,
  pub max_silent_time:         Duration,
  pub notifications_config:    NotificationsConfig,
  /// Key used to encrypt/decrypt notification secrets in the database and in
  /// retry-queue payloads. Mirrors `server.webhook_secret_encryption_key`.
  pub notification_secret_key: Option<String>,
  pub failed_paths_ttl:        u64,
  pub scheduling_strategy:     BuilderSchedulingStrategy,
  pub psi_threshold:           Option<f64>,
  pub extra_nix_build_args:    Vec<String>,
}

impl HotConfig {
  /// Construct a `HotConfig` snapshot from a loaded `Config`.
  #[must_use]
  pub fn from_config(config: &Config) -> Self {
    Self {
      poll_interval:           Duration::from_secs(
        config.queue_runner.poll_interval,
      ),
      build_timeout:           Duration::from_secs(
        config.queue_runner.build_timeout,
      ),
      max_silent_time:         Duration::from_secs(
        config.queue_runner.max_silent_time,
      ),
      notifications_config:    config.notifications.clone(),
      notification_secret_key: config
        .server
        .webhook_secret_encryption_key
        .clone(),
      failed_paths_ttl:        config.queue_runner.failed_paths_ttl,
      scheduling_strategy:     config.queue_runner.scheduling_strategy.clone(),
      psi_threshold:           config.queue_runner.psi_threshold,
      extra_nix_build_args:    config.queue_runner.extra_nix_build_args.clone(),
    }
  }
}

#[cfg(test)]
mod signing_tests {
  use super::*;

  #[test]
  fn derives_public_from_secret() {
    // 64 bytes: first 32 are the seed (0x00..), last 32 are the "public" half
    // (0x01..). The derived key must echo the second half only.
    let mut raw = vec![0u8; 32];
    raw.extend(std::iter::repeat_n(1u8, 32));
    let secret = format!("ci.example.org-1:{}", BASE64.encode(&raw));

    let public = public_key_from_secret(&secret).expect("valid secret key");
    let expected_b64 = BASE64.encode(&[1u8; 32]);
    assert_eq!(public, format!("ci.example.org-1:{expected_b64}"));
  }

  #[test]
  fn rejects_malformed() {
    assert!(public_key_from_secret("no-colon").is_none());
    assert!(public_key_from_secret(":onlybase64").is_none());
    assert!(public_key_from_secret("name:not-base64!!").is_none());
    // Wrong length (32 bytes, not 64).
    let short = format!("name:{}", BASE64.encode(&[0u8; 32]));
    assert!(public_key_from_secret(&short).is_none());
  }
}
