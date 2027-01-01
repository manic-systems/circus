use std::collections::HashSet;

use circus_nix::daemon::SshStore;
use circus_types::validation::{
  validate_binary_cache_upstream,
  validate_cache_url,
};
use misstep::{self, ResultExt, bail};
use url::{Host, Url};

use crate::{
  CacheBackend,
  CacheGcConfig,
  CacheUploadConfig,
  Config,
  DatabaseConfig,
  EvaluatorSystems,
  NixStoreCacheConfig,
  RemoteCacheConfig,
  SigningConfig,
};

/// Leaves at least 15 characters of the 32-character username limit for the
/// part derived from OIDC claims.
const MAX_OIDC_PROVIDER_NAME_LEN: usize = 16;
const MIN_EVALUATOR_MEMORY_LIMIT_MB: u64 = 256;

impl RemoteCacheConfig {
  /// Checked only by `circus-remote-cache`, so a mistake here never stops
  /// the other services sharing the file.
  ///
  /// # Errors
  ///
  /// Returns an error when an instance or listener is unusable.
  pub fn validate(&self) -> misstep::Result<()> {
    if self.listeners.is_empty() {
      bail!("remote_cache.listeners is empty, nothing to serve");
    }
    if self.instances.is_empty() {
      bail!("remote_cache.instances needs at least one instance");
    }
    let mut names = std::collections::HashSet::new();
    for instance in &self.instances {
      if matches!(instance.name.as_str(), "" | "." | "..")
        || instance.name.contains(['/', '\\', '\0'])
      {
        bail!(
          "remote_cache instance name {:?} must be a single path component",
          instance.name
        );
      }
      if !names.insert(instance.name.as_str()) {
        bail!("remote_cache instance {:?} is listed twice", instance.name);
      }
      if instance.cas_max_bytes == 0 || instance.ac_max_bytes == 0 {
        bail!(
          "remote_cache instance {:?} needs non-zero byte budgets",
          instance.name
        );
      }
    }
    for listener in &self.listeners {
      if let Some(unknown) = listener
        .instances
        .iter()
        .find(|name| !names.contains(name.as_str()))
      {
        bail!(
          "remote_cache listener {} names unknown instance {unknown:?}",
          listener.bind
        );
      }
    }
    Ok(())
  }
}

impl CacheGcConfig {
  fn validate(&self, upload: &CacheUploadConfig) -> misstep::Result<()> {
    self.validate_policy()?;
    if self.is_enabled() {
      Self::validate_storage(upload)?;
    }
    Ok(())
  }

  fn validate_policy(&self) -> misstep::Result<()> {
    if self.max_size_bytes.is_some_and(|bytes| bytes <= 0) {
      bail!("cache.gc.max_size_bytes must be greater than 0");
    }
    if self.target_size_bytes.is_some_and(|bytes| bytes <= 0) {
      bail!("cache.gc.target_size_bytes must be greater than 0");
    }
    if self
      .max_age_days
      .is_some_and(|days| !(1..=36_500).contains(&days))
    {
      bail!("cache.gc.max_age_days must be between 1 and 36500");
    }
    if let Some(target) = self.target_size_bytes {
      let Some(maximum) = self.max_size_bytes else {
        bail!("cache.gc.target_size_bytes requires cache.gc.max_size_bytes");
      };
      if target >= maximum {
        bail!(
          "cache.gc.target_size_bytes must be less than \
           cache.gc.max_size_bytes"
        );
      }
    }
    if !self.is_enabled() {
      return Ok(());
    }
    if self.cleanup_interval == 0 {
      bail!("cache.gc.cleanup_interval must be greater than 0");
    }
    Ok(())
  }

  fn validate_storage(upload: &CacheUploadConfig) -> misstep::Result<()> {
    let s3 = match upload.backend() {
      Some(CacheBackend::NixStore { .. }) => return Ok(()),
      Some(CacheBackend::S3 { s3, .. }) => s3,
      Some(CacheBackend::Copy { .. }) | None => {
        bail!(
          "cache.gc requires an S3 cache_upload.store_uri or \
           [cache_upload.nix_store]"
        );
      },
    };
    let Some(s3) = s3 else {
      bail!("cache.gc requires cache_upload.s3 credentials");
    };
    if s3.access_key_id.is_none()
      || (s3.secret_access_key.is_none() && s3.secret_access_key_file.is_none())
    {
      bail!(
        "cache.gc requires cache_upload.s3.access_key_id and a secret access \
         key"
      );
    }
    Ok(())
  }
}

impl CacheUploadConfig {
  fn validate(&self, signing: &SigningConfig) -> misstep::Result<()> {
    if !matches!(self.compression.as_str(), "zstd" | "xz" | "gzip" | "none") {
      bail!(
        "cache_upload.compression must be one of zstd, xz, gzip, none; got {}",
        self.compression
      );
    }
    if self.enabled && self.store_uri.is_none() {
      bail!("cache_upload.enabled requires cache_upload.store_uri");
    }
    match self.backend() {
      Some(CacheBackend::NixStore { store_uri, config }) => {
        Self::validate_nix_store(store_uri, config, self.s3.is_some(), signing)
      },
      None if self.nix_store.is_some() => {
        bail!("[cache_upload.nix_store] requires cache_upload.store_uri")
      },
      Some(CacheBackend::Copy { .. }) if self.s3.is_some() => {
        bail!("[cache_upload.s3] requires an s3:// cache_upload.store_uri")
      },
      Some(CacheBackend::S3 { .. } | CacheBackend::Copy { .. }) | None => {
        Ok(())
      },
    }
  }

  fn validate_nix_store(
    store_uri: &str,
    config: &NixStoreCacheConfig,
    has_s3: bool,
    signing: &SigningConfig,
  ) -> misstep::Result<()> {
    if has_s3 {
      bail!("[cache_upload.s3] and [cache_upload.nix_store] are exclusive");
    }
    let agents = store_uri
      .parse::<SshStore>()
      .context("cache_upload.store_uri must be an ssh-ng:// store")?;
    let admin = config.admin_store_uri.parse::<SshStore>().context(
      "cache_upload.nix_store.admin_store_uri must be an ssh-ng:// store",
    )?;
    if admin.same_login(&agents) {
      bail!(
        "cache_upload.nix_store.admin_store_uri must log in as another user \
         than cache_upload.store_uri, agents must not connect as the trusted \
         user"
      );
    }
    if !matches!(config.public_url.scheme(), "http" | "https") {
      bail!("cache_upload.nix_store.public_url must be an http(s) URL");
    }
    if !config.gc_roots_dir.is_absolute() {
      bail!("cache_upload.nix_store.gc_roots_dir must be absolute");
    }
    if !signing.enabled {
      bail!(
        "[cache_upload.nix_store] requires signing.enabled, it publishes only \
         runner-signed narinfos"
      );
    }
    Ok(())
  }
}

fn validate_css_variable_name(name: &str) -> misstep::Result<()> {
  let name = name.trim_start_matches("--");
  if name.is_empty()
    || !name
      .chars()
      .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
  {
    bail!(
      "ui.css_variables keys must use letters, numbers, '-', or '_': {name}"
    );
  }
  Ok(())
}

fn validate_shared(result: Result<(), String>) -> misstep::Result<()> {
  result.map_err(misstep::Report::msg)
}

impl DatabaseConfig {
  /// Validate database configuration.
  ///
  /// # Errors
  ///
  /// Returns error if configuration is invalid.
  pub fn validate(&self) -> misstep::Result<()> {
    if self.url.is_empty() {
      bail!("Database URL cannot be empty");
    }

    if !self.url.starts_with("postgresql://")
      && !self.url.starts_with("postgres://")
    {
      bail!("Database URL must start with postgresql:// or postgres://");
    }

    if self.max_connections == 0 {
      bail!("Max database connections must be greater than 0");
    }

    Ok(())
  }
}

impl Config {
  fn validate_global_cache(&self) -> misstep::Result<()> {
    if let Some(url) = self.cache.cache_url.as_deref() {
      validate_shared(validate_cache_url(url, "cache.cache_url"))?;
    }
    for (idx, upstream) in self.cache.upstreams.iter().enumerate() {
      validate_shared(validate_binary_cache_upstream(
        upstream,
        &format!("cache.upstreams[{idx}]"),
      ))?;
    }
    self.cache.gc.validate(&self.cache_upload)
  }

  fn validate_project_caches(&self) -> misstep::Result<()> {
    for (project_idx, project) in self.declarative.projects.iter().enumerate() {
      if let Some(url) = project.cache_url.as_deref() {
        validate_shared(validate_cache_url(
          url,
          &format!("declarative.projects[{project_idx}].cache_url"),
        ))?;
      }
      for (upstream_idx, upstream) in project.cache_upstreams.iter().enumerate()
      {
        validate_shared(validate_binary_cache_upstream(
          upstream,
          &format!(
            "declarative.projects[{project_idx}].\
             cache_upstreams[{upstream_idx}]"
          ),
        ))?;
      }
    }
    Ok(())
  }

  /// Validate all configuration sections.
  ///
  /// # Errors
  ///
  /// Returns error if any configuration section is invalid.
  pub fn validate(&self) -> misstep::Result<()> {
    // Validate database URL
    if self.database.url.is_empty() {
      bail!("Database URL cannot be empty");
    }

    if !self.database.url.starts_with("postgresql://")
      && !self.database.url.starts_with("postgres://")
    {
      bail!("Database URL must start with postgresql:// or postgres://");
    }

    // Validate connection pool settings
    if self.database.max_connections == 0 {
      bail!("Max database connections must be greater than 0");
    }

    // Validate server settings
    if self.server.port == 0 {
      bail!("Server port must be greater than 0");
    }

    if self.ui.brand_name.trim().is_empty() {
      bail!("ui.brand_name cannot be empty");
    }

    for (name, value) in &self.ui.css_variables {
      validate_css_variable_name(name)?;
      if value.trim().is_empty() {
        bail!("ui.css_variables.{name} cannot be empty");
      }
    }

    // Validate evaluator settings
    if self.evaluator.poll_interval == 0 {
      bail!("Evaluator poll interval must be greater than 0");
    }
    if self
      .evaluator
      .memory_limit_mb
      .is_some_and(|limit| limit < MIN_EVALUATOR_MEMORY_LIMIT_MB)
    {
      bail!(
        "Evaluator memory limit must be at least \
         {MIN_EVALUATOR_MEMORY_LIMIT_MB} MiB"
      );
    }
    if self.evaluator.memory_limit_mb.is_some_and(|limit| {
      usize::try_from(limit).is_err()
        || limit.checked_mul(1024 * 1024).is_none()
    }) {
      bail!("Evaluator memory limit is too large for this platform");
    }
    match &self.evaluator.systems {
      Some(EvaluatorSystems::Keyword(word)) if word != "auto" => {
        bail!(
          "Evaluator systems must be a list of systems or the string \
           \"auto\", got {word:?}"
        );
      },
      Some(EvaluatorSystems::List(list))
        if list.is_empty() || list.iter().any(|s| s.trim().is_empty()) =>
      {
        bail!("Evaluator systems list must contain non-empty system names");
      },
      _ => {},
    }
    if let Some(name) = self.evaluator.name.as_deref() {
      validate_identifier("evaluator.name", name)?;
    }
    if let Some(dir) = self.evaluator.gc_roots_dir.as_deref() {
      use std::path::Component;
      let valid = !dir.components().any(|c| matches!(c, Component::ParentDir))
        && dir.strip_prefix("/nix/var/nix/gcroots").is_ok_and(|rel| {
          let parts = rel
            .components()
            .filter(|c| !matches!(c, Component::CurDir))
            .collect::<Vec<_>>();
          !parts.is_empty()
            && !matches!(parts.as_slice(), [Component::Normal(s)] if *s == "per-user")
        });
      if !valid {
        bail!(
          "evaluator.gc_roots_dir must be a dedicated subdirectory under \
           /nix/var/nix/gcroots"
        );
      }
    }
    if let Some(substituters) = self.evaluator.substituters.as_deref() {
      for (idx, raw) in substituters.iter().enumerate() {
        let parsed = Url::parse(raw).with_context(|| {
          format!("evaluator.substituters[{idx}] is invalid")
        })?;
        if !matches!(parsed.scheme(), "http" | "https")
          || parsed.host_str().is_none()
        {
          bail!(
            "evaluator.substituters[{idx}] must be an http:// or https:// URL \
             with a host"
          );
        }
      }
    }
    if let Some(runner) = self.evaluator.runner.as_ref() {
      let (_host, _port, want_tls) = crate::parse_rpc_endpoint(&runner.url)
        .context("evaluator.runner.url")?;
      if runner
        .token
        .as_deref()
        .is_some_and(|token| token.trim().is_empty())
      {
        bail!("evaluator.runner.token must be non-empty");
      }
      if runner.token.is_none() && runner.token_file.is_none() {
        bail!("evaluator.runner requires token or token_file");
      }
      if let Some(tls) = runner.tls.as_ref()
        && tls.cert_file.is_some() != tls.key_file.is_some()
      {
        bail!(
          "evaluator.runner.tls requires both cert_file and key_file together"
        );
      }
      if !want_tls && runner.tls.is_none() {
        if !runner.allow_plaintext {
          bail!(
            "evaluator.runner requires circus+tls:// or evaluator.runner.tls \
             when sending a bearer token. Set \
             evaluator.runner.allow_plaintext = true on a trusted network."
          );
        }
        tracing::warn!(
          "evaluator.runner sends bearer tokens over plain TCP \
           (allow_plaintext = true)"
        );
      }
    }

    self.validate_global_cache()?;
    self.validate_project_caches()?;

    // Validate queue runner settings
    if let Some(t) = self.queue_runner.psi_threshold
      && !(0.0..=100.0).contains(&t)
    {
      bail!("queue_runner.psi_threshold must be in [0.0, 100.0], got {t}");
    }
    if let Some(rpc) = self.queue_runner.rpc.as_ref() {
      if rpc.max_connections == 0 {
        bail!("queue_runner.rpc.max_connections must be greater than 0");
      }
      if rpc.max_connections_per_ip == 0 {
        bail!("queue_runner.rpc.max_connections_per_ip must be greater than 0");
      }
      if rpc.heartbeat_ttl_secs == 0 {
        bail!("queue_runner.rpc.heartbeat_ttl_secs must be greater than 0");
      }
      if rpc.presign_expiry_secs == 0 {
        bail!("queue_runner.rpc.presign_expiry_secs must be greater than 0");
      }
      if let Some(api_base_url) = rpc.api_base_url.as_deref()
        && (api_base_url.len() > 2048
          || !url::Url::parse(api_base_url).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https") && url.host().is_some()
          }))
      {
        bail!(
          "queue_runner.rpc.api_base_url must be a non-empty http or https URL"
        );
      }
      if rpc
        .cache_substituter
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
      {
        bail!("queue_runner.rpc.cache_substituter cannot be empty");
      }
      if rpc
        .cache_public_key
        .as_deref()
        .is_some_and(|value| value.trim().is_empty())
      {
        bail!("queue_runner.rpc.cache_public_key cannot be empty");
      }

      let mut machine_ids = HashSet::new();
      let mut names = HashSet::new();
      let mut token_hashes = HashSet::new();

      for credential in &rpc.auth_tokens {
        if credential.name.trim().is_empty()
          || credential.name.chars().any(char::is_control)
        {
          bail!(
            "queue_runner.rpc.auth_tokens requires a nonempty agent name \
             without control characters"
          );
        }

        if !machine_ids.insert(credential.machine_id) {
          bail!("queue_runner.rpc.auth_tokens repeats a machine ID");
        }

        if !names.insert(&credential.name) {
          bail!("queue_runner.rpc.auth_tokens repeats an agent name");
        }

        if !token_hashes.insert(credential.token_hash) {
          bail!("queue_runner.rpc.auth_tokens reuses a token across agents");
        }
      }

      let mut join_names = HashSet::new();
      for join in &rpc.join_tokens {
        if join.name.trim().is_empty()
          || join.name.chars().any(char::is_control)
        {
          bail!(
            "queue_runner.rpc.join_tokens requires a nonempty name without \
             control characters"
          );
        }

        if !join_names.insert(&join.name) {
          bail!("queue_runner.rpc.join_tokens repeats a name");
        }

        if !token_hashes.insert(join.token_hash) {
          bail!(
            "queue_runner.rpc.join_tokens reuses a token from another join \
             token or auth_tokens entry"
          );
        }
      }

      let mut evaluator_names = HashSet::new();
      for eval in &rpc.evaluator_tokens {
        validate_identifier(
          "queue_runner.rpc.evaluator_tokens.name",
          &eval.name,
        )?;
        if !evaluator_names.insert(&eval.name) {
          bail!("queue_runner.rpc.evaluator_tokens repeats a name");
        }
        if !token_hashes.insert(eval.token_hash) {
          bail!(
            "queue_runner.rpc.evaluator_tokens reuses a token from another \
             credential entry"
          );
        }
      }

      if let Some(oidc) = rpc.oidc.as_ref() {
        if !oidc.issuer.starts_with("https://") {
          bail!("queue_runner.rpc.oidc.issuer must be an https URL");
        }
        if oidc.audiences.is_empty() {
          bail!(
            "queue_runner.rpc.oidc.audiences must list at least one audience"
          );
        }
        if oidc.allowed_repositories.is_empty() {
          bail!(
            "queue_runner.rpc.oidc.allowed_repositories must list at least \
             one repository"
          );
        }
        // An empty prefix matches every subject.
        for (field, values) in [
          ("audiences", &oidc.audiences),
          ("allowed_repositories", &oidc.allowed_repositories),
          ("allowed_subjects", &oidc.allowed_subjects),
          ("allowed_subject_prefixes", &oidc.allowed_subject_prefixes),
          ("allowed_workflow_refs", &oidc.allowed_workflow_refs),
          ("allowed_refs", &oidc.allowed_refs),
        ] {
          if values.iter().any(|value| value.trim().is_empty()) {
            bail!("queue_runner.rpc.oidc.{field} entries cannot be empty");
          }
        }
      }
      if rpc.tls.as_ref().is_some_and(|tls| {
        tls.require_client_cert && tls.client_ca_file.is_none()
      }) {
        bail!("queue_runner.rpc.tls.require_client_cert needs client_ca_file");
      }
      if rpc.tls.is_none()
        && (rpc.oidc.is_some()
          || !rpc.auth_tokens.is_empty()
          || !rpc.join_tokens.is_empty()
          || !rpc.evaluator_tokens.is_empty())
      {
        if !rpc.allow_plaintext {
          bail!(
            "queue_runner.rpc.tls is required when auth_tokens, join_tokens, \
             evaluator_tokens, or oidc are set. Set \
             queue_runner.rpc.allow_plaintext = true to accept credentials \
             over plain TCP on a trusted network."
          );
        }
        tracing::warn!(
          "queue_runner.rpc accepts credentials over plain TCP \
           (allow_plaintext = true)"
        );
      }
    }
    for (idx, pool) in self.queue_runner.ephemeral_pools.iter().enumerate() {
      if self
        .queue_runner
        .rpc
        .as_ref()
        .is_none_or(|rpc| rpc.oidc.is_none())
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}] requires queue_runner.rpc.oidc"
        );
      }
      let gha = &pool.github_actions;
      if pool.name.trim().is_empty() {
        bail!("queue_runner.ephemeral_pools[{idx}].name cannot be empty");
      }
      if pool.allowed_build_repositories.is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].allowed_build_repositories \
           must list at least one repository"
        );
      }
      for (repo_idx, repo) in pool.allowed_build_repositories.iter().enumerate()
      {
        if repo.split_once('/').is_none() {
          bail!(
            "queue_runner.ephemeral_pools[{idx}].\
             allowed_build_repositories[{repo_idx}] must be owner/repo"
          );
        }
      }
      if gha.workflow_repository.split_once('/').is_none() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.\
           workflow_repository must be owner/repo"
        );
      }
      if gha.workflow.trim().is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.workflow cannot \
           be empty"
        );
      }
      if gha.ref_name.trim().is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.ref_name cannot \
           be empty"
        );
      }
      if gha.token.is_none() && gha.token_file.is_none() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions requires token \
           or token_file"
        );
      }
      if gha.runner_url.trim().is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.runner_url \
           cannot be empty"
        );
      }
      if !gha.runner_url.starts_with("circus+tls://") {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.runner_url must \
           use circus+tls://. The dispatched agent sends its OIDC token over \
           the internet and must not use plaintext."
        );
      }
      if gha.oidc_audience.trim().is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.oidc_audience \
           cannot be empty"
        );
      }
      if gha.agent_binary_url.trim().is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.\
           agent_binary_url cannot be empty"
        );
      }
      if let Some(rpc) = self.queue_runner.rpc.as_ref()
        && let Some(oidc) = rpc.oidc.as_ref()
        && !oidc.audiences.iter().any(|aud| aud == &gha.oidc_audience)
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.oidc_audience \
           must be listed in queue_runner.rpc.oidc.audiences"
        );
      }
      if let Some(rpc) = self.queue_runner.rpc.as_ref()
        && let Some(oidc) = rpc.oidc.as_ref()
        && !oidc
          .allowed_repositories
          .iter()
          .any(|repo| repo == &gha.workflow_repository)
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].github_actions.\
           workflow_repository must be listed in \
           queue_runner.rpc.oidc.allowed_repositories"
        );
      }
      if let Some(rpc) = self.queue_runner.rpc.as_ref()
        && let Some(oidc) = rpc.oidc.as_ref()
        && oidc.allowed_subjects.is_empty()
        && oidc.allowed_subject_prefixes.is_empty()
        && oidc.allowed_workflow_refs.is_empty()
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}] requires at least one OIDC \
           subject or workflow_ref restriction"
        );
      }
      if self
        .queue_runner
        .rpc
        .as_ref()
        .and_then(|rpc| rpc.cache_substituter.as_ref())
        .is_none()
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}] requires \
           queue_runner.rpc.cache_substituter so fresh CI agents can realise \
           assigned derivations"
        );
      }
      if self
        .queue_runner
        .rpc
        .as_ref()
        .and_then(|rpc| rpc.cache_public_key.as_ref())
        .is_none()
      {
        bail!(
          "queue_runner.ephemeral_pools[{idx}] requires \
           queue_runner.rpc.cache_public_key for the derivation substituter"
        );
      }
      if pool.systems.is_empty() {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].systems must list at least one \
           system"
        );
      }
      if pool.max_jobs == 0 {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].max_jobs must be greater than 0"
        );
      }
      if !pool.speed_factor.is_finite() || pool.speed_factor <= 0.0 {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].speed_factor must be finite \
           and greater than 0"
        );
      }
      if pool.max_inflight == 0 {
        bail!(
          "queue_runner.ephemeral_pools[{idx}].max_inflight must be greater \
           than 0"
        );
      }
      if pool.inflight_ttl_secs == 0 || pool.poll_interval_secs == 0 {
        bail!(
          "queue_runner.ephemeral_pools[{idx}] inflight_ttl_secs and \
           poll_interval_secs must be greater than 0"
        );
      }
    }
    self.cache_upload.validate(&self.signing)?;

    // Validate LDAP settings
    if let Some(ldap) = self.server.ldap.as_ref() {
      if ldap.url.is_empty() {
        bail!("server.ldap.url cannot be empty");
      }
      if ldap.base_dn.is_empty() {
        bail!("server.ldap.base_dn cannot be empty");
      }
      if ldap.bind_dn_template.is_empty() {
        bail!("server.ldap.bind_dn_template cannot be empty");
      }
      if !ldap.bind_dn_template.contains("{username}") {
        bail!(
          "server.ldap.bind_dn_template must contain the literal \
           '{{username}}' placeholder"
        );
      }
    }

    // Validate GC config
    if self.gc.enabled && self.gc.gc_roots_dir.as_os_str().is_empty() {
      bail!("GC roots directory cannot be empty when GC is enabled");
    }

    // Validate log config
    if self.logs.log_dir.as_os_str().is_empty() {
      bail!("Log directory cannot be empty");
    }

    if !self.server.password_login
      && self.oauth.github.is_none()
      && self.oauth.oidc.is_empty()
      && !self.server.ldap.as_ref().is_some_and(|ldap| ldap.enabled)
    {
      bail!(
        "server.password_login = false needs oauth.github, an oauth.oidc \
         provider, or server.ldap, or nobody can sign in"
      );
    }

    // OAuth: when GitHub OAuth is configured, a client secret must be
    // available (inline or via file).
    if let Some(ref github) = self.oauth.github
      && github.client_secret.is_empty()
      && github.client_secret_file.is_none()
    {
      bail!("oauth.github requires client_secret or client_secret_file");
    }

    let https_or_loopback = |url: &Url| {
      let loopback = match url.host() {
        Some(Host::Domain(host)) => host == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
      };
      url.scheme() == "https" || (url.scheme() == "http" && loopback)
    };

    for (name, provider) in &self.oauth.oidc {
      if !(1..=MAX_OIDC_PROVIDER_NAME_LEN).contains(&name.len())
        || !name.bytes().all(|byte| {
          byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
        })
      {
        bail!(
          "OIDC provider names must be 1-{MAX_OIDC_PROVIDER_NAME_LEN} \
           lowercase letters, digits, or hyphens"
        );
      }

      let issuer = Url::parse(&provider.issuer_url)
        .with_context(|| format!("oauth.oidc.{name}.issuer_url is invalid"))?;

      if !https_or_loopback(&issuer) {
        bail!("oauth.oidc.{name}.issuer_url requires HTTPS or loopback HTTP");
      }

      let redirect = Url::parse(&provider.redirect_uri).with_context(|| {
        format!("oauth.oidc.{name}.redirect_uri is invalid")
      })?;

      if !https_or_loopback(&redirect) {
        bail!("oauth.oidc.{name}.redirect_uri requires HTTPS or loopback HTTP");
      }

      if let Some(uri) = &provider.post_logout_redirect_uri {
        let uri = Url::parse(uri).with_context(|| {
          format!("oauth.oidc.{name}.post_logout_redirect_uri is invalid")
        })?;

        if !https_or_loopback(&uri) {
          bail!(
            "oauth.oidc.{name}.post_logout_redirect_uri requires HTTPS or \
             loopback HTTP"
          );
        }
      }

      if provider
        .session_max_age
        .is_some_and(|secs| secs == 0 || secs > 365 * 24 * 60 * 60)
      {
        bail!(
          "oauth.oidc.{name}.session_max_age must be between 1 second and a \
           year"
        );
      }

      if redirect.path() != format!("/api/v1/auth/oidc/{name}/callback") {
        bail!(
          "oauth.oidc.{name}.redirect_uri must point to \
           /api/v1/auth/oidc/{name}/callback"
        );
      }

      if provider.client_id.is_empty() {
        bail!("oauth.oidc.{name}.client_id cannot be empty");
      }
    }

    if let Some(ref slack) = self.notifications.slack
      && slack.webhook_url.is_empty()
      && slack.webhook_url_file.is_none()
    {
      bail!("notifications.slack requires webhook_url or webhook_url_file");
    }

    if let Some(ref discord) = self.notifications.discord
      && discord.webhook_url.is_empty()
      && discord.webhook_url_file.is_none()
    {
      bail!("notifications.discord requires webhook_url or webhook_url_file");
    }

    let has_github_app_key = self
      .notifications
      .github_app_private_key
      .as_deref()
      .is_some_and(|key| !key.trim().is_empty())
      || self.notifications.github_app_private_key_file.is_some();
    if self.notifications.github_app_id.is_some() != has_github_app_key {
      bail!(
        "notifications requires both github_app_id and github_app_private_key \
         (or github_app_private_key_file)"
      );
    }

    Ok(())
  }
}

fn validate_identifier(field: &str, name: &str) -> misstep::Result<()> {
  let trimmed = name.trim();
  if trimmed.is_empty()
    || name != trimmed
    || name.len() > 128
    || name.chars().any(char::is_control)
    || name.contains('/')
    || name.contains('\\')
    || matches!(name, "." | "..")
  {
    bail!(
      "{field} must be a non-empty identifier (<= 128 bytes) without \
       leading/trailing whitespace, path separators, or control characters"
    );
  }
  Ok(())
}
