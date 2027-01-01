use std::{
  collections::BTreeMap,
  fmt,
  path::PathBuf,
  str::FromStr,
  time::Duration,
};

use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueRunnerConfig {
  pub workers:       usize,
  pub poll_interval: u64,
  pub build_timeout: u64,
  pub work_dir:      PathBuf,

  /// Agent build silence timeout in seconds. `0` disables it.
  #[serde(default)]
  pub max_silent_time: u64,

  /// When true, abort on the first runner loop error instead of logging and
  /// retrying.
  #[serde(default)]
  pub strict_errors: bool,

  /// Cache failed derivation paths to skip known-failing builds.
  #[serde(default = "default_true")]
  pub failed_paths_cache: bool,

  /// TTL in seconds for failed paths cache entries (default 24h).
  #[serde(default = "default_failed_paths_ttl")]
  pub failed_paths_ttl: u64,

  /// Timeout after which builds for unsupported systems are aborted.
  /// None or 0 = disabled (Hydra maxUnsupportedTime compatibility).
  #[serde(default)]
  #[serde(
    with = "jiff::fmt::serde::unsigned_duration::friendly::compact::optional"
  )]
  pub unsupported_timeout: Option<Duration>,

  /// Builder selection strategy (default: `speed_factor_only`).
  #[serde(default)]
  pub scheduling_strategy: BuilderSchedulingStrategy,

  /// Skip build agents whose heartbeat PSI avg10 exceeds this threshold
  /// (0.0-100.0). `None` disables PSI checking.
  pub psi_threshold: Option<f64>,

  /// Extra arguments appended to every `nix build` invocation.
  #[serde(default)]
  pub extra_nix_build_args: Vec<String>,

  /// Systems the runner host itself may build.
  #[serde(default)]
  pub local_systems: Option<Vec<String>>,

  /// `system-features` of the runner host's nix.
  #[serde(default)]
  pub local_features: Option<Vec<String>>,

  /// Capnp-rpc endpoint for persistent build agents.
  #[serde(default)]
  pub rpc: Option<RpcConfig>,

  /// GitHub Actions-backed ephemeral `circus-agent` pools.
  #[serde(default)]
  pub ephemeral_pools: Vec<EphemeralPoolConfig>,

  /// GitHub App that mints `GitToken` secrets for effects.
  #[serde(default)]
  pub github_app: Option<GithubAppConfig>,
}

impl Default for QueueRunnerConfig {
  fn default() -> Self {
    Self {
      workers:              4,
      poll_interval:        5,
      build_timeout:        3600,
      max_silent_time:      0,
      work_dir:             PathBuf::from("/tmp/circus-queue-runner"),
      strict_errors:        false,
      failed_paths_cache:   true,
      failed_paths_ttl:     86400,
      unsupported_timeout:  None,
      scheduling_strategy:  BuilderSchedulingStrategy::SpeedFactorOnly,
      psi_threshold:        None,
      extra_nix_build_args: Vec::new(),
      local_systems:        None,
      local_features:       None,
      rpc:                  None,
      ephemeral_pools:      Vec::new(),
      github_app:           None,
    }
  }
}

/// A GitHub App installed on the repositories whose effects may push.
#[derive(Clone, Serialize, Deserialize)]
pub struct GithubAppConfig {
  pub app_id:              u64,
  /// PEM private key of the app.
  #[serde(default)]
  pub private_key:         Option<String>,
  /// File containing the PEM private key. Used when `private_key` is unset.
  #[serde(default)]
  pub private_key_file:    Option<PathBuf>,
  #[serde(default = "default_github_api_url")]
  pub api_url:             String,
  /// Repositories of the same owner that an `owner/repo` effect's `GitToken`
  /// also writes to.
  #[serde(default)]
  pub effect_repositories: BTreeMap<String, Vec<String>>,
}

fn default_github_api_url() -> String {
  "https://api.github.com".to_owned()
}

/// Runner-driven ephemeral builder pool. Each pool represents one class of
/// short-lived GitHub Actions agents with a single capability profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EphemeralPoolConfig {
  /// Stable pool name. Used as the base agent name and for autoscaler logs.
  pub name:                       String,
  /// Source repositories this pool is allowed to build for (`owner/repo`).
  pub allowed_build_repositories: Vec<String>,
  /// Nix systems advertised by each GitHub Actions agent.
  pub systems:                    Vec<String>,
  /// Features advertised by each GitHub Actions agent.
  pub supported_features:         Vec<String>,
  /// Mandatory features advertised by each GitHub Actions agent.
  pub mandatory_features:         Vec<String>,
  pub max_jobs:                   u32,
  pub cores:                      u32,
  pub speed_factor:               f32,
  pub max_inflight:               u32,
  pub inflight_ttl_secs:          u64,
  pub scale_up_cooldown_secs:     u64,
  pub poll_interval_secs:         u64,
  /// GitHub Actions launch settings for this pool.
  pub github_actions:             GithubActionsPoolConfig,
}

impl Default for EphemeralPoolConfig {
  fn default() -> Self {
    Self {
      name:                       "gha-x86_64-linux".to_owned(),
      allowed_build_repositories: Vec::new(),
      systems:                    vec!["x86_64-linux".to_owned()],
      supported_features:         Vec::new(),
      mandatory_features:         Vec::new(),
      max_jobs:                   1,
      cores:                      0,
      speed_factor:               1.0,
      max_inflight:               4,
      inflight_ttl_secs:          900,
      scale_up_cooldown_secs:     30,
      poll_interval_secs:         10,
      github_actions:             GithubActionsPoolConfig::default(),
    }
  }
}

/// GitHub Actions workflow dispatch settings for an ephemeral pool.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubActionsPoolConfig {
  /// GitHub repository slug (`owner/repo`) containing the builder workflow.
  pub workflow_repository: String,
  /// Workflow file name or numeric ID accepted by the workflow dispatch API.
  pub workflow:            String,
  /// Git ref where the workflow file lives.
  pub ref_name:            String,
  /// GitHub token with Actions write access for `repository`.
  pub token:               Option<String>,
  /// File containing the GitHub token. Used when `token` is unset.
  pub token_file:          Option<PathBuf>,
  /// Runner URL passed to `circus-agent`, e.g. `circus+tls://host:8443`.
  pub runner_url:          String,
  /// Audience requested for the GitHub OIDC token.
  pub oidc_audience:       String,
  /// Exact agent binary URL downloaded by the workflow.
  pub agent_binary_url:    String,
}

impl Default for GithubActionsPoolConfig {
  fn default() -> Self {
    Self {
      workflow_repository: String::new(),
      workflow:            "circus-builder.yml".to_owned(),
      ref_name:            "main".to_owned(),
      token:               None,
      token_file:          None,
      runner_url:          String::new(),
      oidc_audience:       "circus-agent".to_owned(),
      agent_binary_url:    String::new(),
    }
  }
}

/// Configuration for the capnp-rpc agent endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcConfig {
  /// Listen address, e.g. `"0.0.0.0:8443"` or `"[::]:8443"`.
  pub bind: String,

  /// Bearer credentials bound to a machine ID and agent name.
  #[serde(default)]
  pub auth_tokens: Vec<RpcAgentToken>,

  /// Shared tokens an agent trades for a runner-issued session token.
  #[serde(default)]
  pub join_tokens: Vec<RpcJoinToken>,

  /// Bearer credentials for remote evaluators uploading derivation closures.
  #[serde(default)]
  pub evaluator_tokens: Vec<RpcEvaluatorToken>,

  /// Hard cap on concurrent connections; serves as a flood guard.
  #[serde(default = "default_max_rpc_conns")]
  pub max_connections: usize,

  /// Cap on concurrent connections from one address. IPv6 counts per /64.
  #[serde(default = "default_max_rpc_conns_per_ip")]
  pub max_connections_per_ip: usize,

  /// Lifetime of every minted presigned PUT URL.
  #[serde(default = "default_presign_expiry_secs")]
  pub presign_expiry_secs: u64,

  /// Optional TLS material. Plain TCP when absent.
  #[serde(default)]
  pub tls: Option<RpcTlsConfig>,

  /// Allow registration credentials over plain TCP.
  #[serde(default)]
  pub allow_plaintext: bool,

  /// Heartbeat freshness window.
  #[serde(default = "default_heartbeat_ttl_secs")]
  pub heartbeat_ttl_secs: u64,

  /// Public Circus HTTP API base URL exposed to effect processes.
  #[serde(default)]
  pub api_base_url: Option<String>,

  /// Cache agents substitute drv closures from, forwarded to each agent.
  #[serde(default)]
  pub cache_substituter: Option<String>,

  /// Public key to trust for `cache_substituter`.
  #[serde(default)]
  pub cache_public_key: Option<String>,

  /// Accept short-lived OIDC JWTs in place of a bearer token.
  #[serde(default)]
  pub oidc: Option<RpcOidcConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpcAgentToken {
  pub machine_id: Uuid,
  pub name:       String,
  pub token_hash: TokenHash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpcJoinToken {
  /// Recorded on every agent that joins with this token.
  pub name:       String,
  pub token_hash: TokenHash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpcEvaluatorToken {
  /// Evaluator identity bound to this credential.
  pub name:       String,
  pub token_hash: TokenHash,
}

/// SHA-256 digest of an agent bearer token, written as hex in config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenHash([u8; 32]);

impl TokenHash {
  #[must_use]
  pub const fn as_bytes(&self) -> &[u8; 32] {
    &self.0
  }
}

impl From<[u8; 32]> for TokenHash {
  fn from(digest: [u8; 32]) -> Self {
    Self(digest)
  }
}

impl FromStr for TokenHash {
  type Err = String;

  fn from_str(hex: &str) -> Result<Self, Self::Err> {
    let decoded = HEXLOWER_PERMISSIVE
      .decode(hex.trim().as_bytes())
      .map_err(|error| format!("token_hash must be SHA-256 hex: {error}"))?;
    let digest = <[u8; 32]>::try_from(decoded).map_err(|decoded| {
      format!("token_hash must decode to 32 bytes, got {}", decoded.len())
    })?;
    Ok(Self(digest))
  }
}

impl fmt::Display for TokenHash {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(&HEXLOWER.encode(&self.0))
  }
}

impl Serialize for TokenHash {
  fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(self)
  }
}

impl<'de> Deserialize<'de> for TokenHash {
  fn deserialize<D: Deserializer<'de>>(
    deserializer: D,
  ) -> Result<Self, D::Error> {
    String::deserialize(deserializer)?
      .parse()
      .map_err(serde::de::Error::custom)
  }
}

/// OIDC trust settings for the capnp-rpc endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcOidcConfig {
  /// Expected `iss` claim.
  #[serde(default = "default_oidc_issuer")]
  pub issuer: String,

  /// JWKS endpoint override.
  #[serde(default)]
  pub jwks_url: Option<String>,

  /// Accepted `aud` claim values.
  #[serde(default)]
  pub audiences: Vec<String>,

  /// `owner/repo` slugs allowed to register.
  #[serde(default)]
  pub allowed_repositories: Vec<String>,

  /// Exact `sub` claim values allowed to register.
  #[serde(default)]
  pub allowed_subjects: Vec<String>,

  /// Accepted `sub` claim prefixes.
  #[serde(default)]
  pub allowed_subject_prefixes: Vec<String>,

  /// Exact GitHub `workflow_ref` claim values allowed to register.
  #[serde(default)]
  pub allowed_workflow_refs: Vec<String>,

  /// Exact GitHub `ref` claim values allowed to register.
  #[serde(default)]
  pub allowed_refs: Vec<String>,
}

fn default_oidc_issuer() -> String {
  "https://token.actions.githubusercontent.com".to_owned()
}

/// Server-side TLS material for the capnp-rpc endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcTlsConfig {
  pub cert_file:           PathBuf,
  pub key_file:            PathBuf,
  #[serde(default, alias = "client_ca")]
  pub client_ca_file:      Option<PathBuf>,
  /// Pin a presented client cert name to the registering agent name.
  #[serde(default = "default_true")]
  pub pin_cn:              bool,
  /// Require client certs when `client_ca_file` is set.
  #[serde(default)]
  pub require_client_cert: bool,
}

/// Client-side TLS material for connecting to the runner capnp-rpc endpoint.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RpcClientTlsConfig {
  #[serde(default)]
  pub ca_file:   Option<PathBuf>,
  #[serde(default)]
  pub cert_file: Option<PathBuf>,
  #[serde(default)]
  pub key_file:  Option<PathBuf>,
}

/// Parse a `circus://host:port` or `circus+tls://host:port` runner endpoint.
///
/// Returns `(host, port, tls)` with IPv6 brackets stripped so `host` can be
/// passed straight to `TcpStream::connect` and rustls `ServerName::try_from`.
///
/// # Errors
///
/// Returns an error when the scheme, host, port, or extra URL components are
/// invalid.
pub fn parse_rpc_endpoint(raw: &str) -> misstep::Result<(String, u16, bool)> {
  let parsed = url::Url::parse(raw)
    .map_err(|error| misstep::report!("invalid runner URL {raw:?}: {error}"))?;
  let tls = match parsed.scheme() {
    "circus" => false,
    "circus+tls" => true,
    scheme => {
      misstep::bail!(
        "unsupported runner URL scheme {scheme:?}; expected circus:// or \
         circus+tls://"
      );
    },
  };
  if !parsed.username().is_empty() || parsed.password().is_some() {
    misstep::bail!("runner URL must not include userinfo");
  }
  if (!parsed.path().is_empty() && parsed.path() != "/")
    || parsed.query().is_some()
    || parsed.fragment().is_some()
  {
    misstep::bail!("runner URL must not include a path, query, or fragment");
  }
  let host = match parsed.host() {
    Some(url::Host::Domain(domain)) if !domain.is_empty() => domain.to_owned(),
    Some(url::Host::Ipv4(addr)) => addr.to_string(),
    Some(url::Host::Ipv6(addr)) => addr.to_string(),
    _ => misstep::bail!("missing host in runner URL {raw:?}"),
  };
  let port = parsed
    .port()
    .ok_or_else(|| misstep::report!("missing port in runner URL {raw:?}"))?;
  Ok((host, port, tls))
}

const fn default_max_rpc_conns() -> usize {
  256
}

const fn default_max_rpc_conns_per_ip() -> usize {
  32
}

const fn default_heartbeat_ttl_secs() -> u64 {
  60
}

const fn default_presign_expiry_secs() -> u64 {
  3600
}

const fn default_true() -> bool {
  true
}

const fn default_failed_paths_ttl() -> u64 {
  86400
}

/// Builder scheduling strategy for `find_for_system()`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuilderSchedulingStrategy {
  /// Order by `speed_factor DESC` only (default, legacy behaviour).
  #[default]
  SpeedFactorOnly,
  /// Order by `cpu_cores * speed_factor DESC` (higher core x speed wins).
  CpuCoreCountWithSpeedFactor,
  /// Weighted by available slots: `(max_jobs - active) * speed_factor DESC`.
  Dynamic,
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::RpcTlsConfig;

  #[test]
  fn rpc_tls_accepts_client_ca_alias_and_new_name() {
    let legacy: RpcTlsConfig = toml::from_str(
      r#"
cert_file = "runner.crt"
key_file = "runner.key"
client_ca = "ca.crt"
"#,
    )
    .expect("legacy client_ca key");
    assert_eq!(legacy.client_ca_file.as_deref(), Some(Path::new("ca.crt")));

    let current: RpcTlsConfig = toml::from_str(
      r#"
cert_file = "runner.crt"
key_file = "runner.key"
client_ca_file = "ca.crt"
"#,
    )
    .expect("client_ca_file key");
    assert_eq!(current.client_ca_file.as_deref(), Some(Path::new("ca.crt")));
  }
}
