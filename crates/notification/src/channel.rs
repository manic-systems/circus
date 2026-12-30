//! Typed, per-project notification channels.
//!
//! A [`NotificationChannel`] is a fully-resolved, ready-to-deliver channel: its
//! secrets are decrypted and its URLs validated. The same type is used on the
//! immediate-delivery path and the retry-queue path, so behavior is identical
//! regardless of whether the retry queue is enabled.
//!
//! Secrets live with the type that owns them:
//! [`NotificationChannel::from_stored`] decrypts when loading from the
//! database, and [`NotificationChannel::to_stored`] re-encrypts when persisting
//! (DB row or queue payload). The plaintext secret only ever exists in memory.

use std::{
  collections::BTreeMap,
  fmt::{Debug, Formatter, Result as FmtResult},
  path::{Path, PathBuf},
};

use circus_common::{
  crypto::{decrypt_secret, encrypt_secret},
  error::{CiError, Result as CiResult},
  models::NotificationType,
  validate::{
    validate_http_url,
    validate_https_webhook_url,
    validate_webhook_url,
  },
};
use circus_config::EmailConfig;
use circus_http::guard::is_internal_host;
use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::BuildEvent;

mod delivery;
mod gerrit;
mod github_checks;

pub use gerrit::{
  GerritAccount,
  GerritChange,
  GerritChangeKind,
  GerritChangeStatus,
  GerritLabel,
  GerritMessage,
  GerritRevision,
  GerritVote,
  PullRequestHead,
};
pub use github_checks::{CheckConclusion, CheckState, GithubCheck};

/// HTTP header carrying the HMAC-SHA256 signature of a webhook body.
const SIGNATURE_HEADER: &str = "X-Circus-Signature";
const BREWERY_EXTERNAL_ID: &str = "{external_id}";
/// Header names a caller may not override via custom `headers`.
const RESERVED_HEADERS: &[&str] = &["content-type", SIGNATURE_HEADER];

/// Generic outbound HTTPS webhook with optional HMAC signing and headers.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct WebhookChannel {
  pub url:             String,
  /// HMAC-SHA256 signing key. Plaintext in memory, encrypted at rest.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub secret:          Option<String>,
  /// Path to a file containing `secret` (declarative configs only).
  #[serde(default, skip_serializing)]
  pub secret_file:     Option<PathBuf>,
  /// Extra static headers (e.g. `Authorization`). Values are encrypted at
  /// rest.
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub headers:         BTreeMap<String, String>,
  #[serde(default)]
  pub on_failure_only: bool,
}

impl Debug for WebhookChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("WebhookChannel")
      .field("url", &self.url)
      .field("secret", &self.secret.as_ref().map(|_| "[REDACTED]"))
      .field("secret_file", &self.secret_file)
      .field("headers", &format!("{} header(s)", self.headers.len()))
      .field("on_failure_only", &self.on_failure_only)
      .finish()
  }
}

/// GitHub commit-status channel. The repo is derived from the project URL.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GithubStatusChannel {
  #[serde(default, skip_serializing_if = "String::is_empty")]
  pub token:                       String,
  #[serde(default, skip_serializing)]
  pub token_file:                  Option<PathBuf>,
  /// GitHub App ID with `checks: write` on the project's repository.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub github_app_id:               Option<u64>,
  /// GitHub App PEM private key. Plaintext in memory, encrypted at rest.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub github_app_private_key:      Option<String>,
  #[serde(default, skip_serializing)]
  pub github_app_private_key_file: Option<PathBuf>,
}

/// Gitea/Forgejo commit-status channel.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GiteaStatusChannel {
  pub base_url:   String,
  #[serde(default)]
  pub token:      String,
  #[serde(default, skip_serializing)]
  pub token_file: Option<PathBuf>,
}

/// GitLab commit-status channel.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct GitlabStatusChannel {
  pub base_url:   String,
  #[serde(default)]
  pub token:      String,
  #[serde(default, skip_serializing)]
  pub token_file: Option<PathBuf>,
}

/// Slack incoming-webhook channel.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SlackChannel {
  #[serde(default)]
  pub webhook_url:      String,
  #[serde(default, skip_serializing)]
  pub webhook_url_file: Option<PathBuf>,
  #[serde(default)]
  pub on_failure_only:  bool,
}

/// Discord incoming-webhook channel.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct DiscordChannel {
  #[serde(default)]
  pub webhook_url:      String,
  #[serde(default, skip_serializing)]
  pub webhook_url_file: Option<PathBuf>,
  #[serde(default)]
  pub on_failure_only:  bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct BreweryCheckChannel {
  pub callback_url: String,
  #[serde(default)]
  pub secret:       String,
  #[serde(default, skip_serializing)]
  pub secret_file:  Option<PathBuf>,
}

impl BreweryCheckChannel {
  pub(crate) fn key(&self) -> CiResult<Vec<u8>> {
    BASE64URL_NOPAD
      .decode(self.secret.trim().as_bytes())
      .map_err(|e| {
        CiError::Validation(format!(
          "brewery_check secret is not unpadded base64url: {e}"
        ))
      })
  }
}

impl Debug for BreweryCheckChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("BreweryCheckChannel")
      .field("callback_url", &self.callback_url)
      .field("secret", &"[REDACTED]")
      .field("secret_file", &self.secret_file)
      .finish()
  }
}

/// Gerrit Verified voter. Posts one review per patchset after all of its
/// evaluations finish, and its account answers the webhook's trust checks.
#[derive(Clone, Serialize, Deserialize)]
pub struct GerritReviewChannel {
  /// Gerrit web URL, e.g. `https://review.example.org`.
  pub base_url:                    String,
  /// Gerrit project whose changes this circus project gates.
  pub project:                     String,
  pub username:                    String,
  /// Gerrit HTTP password. Plaintext in memory, encrypted at rest.
  #[serde(default)]
  pub http_password:               String,
  #[serde(default, skip_serializing)]
  pub http_password_file:          Option<PathBuf>,
  /// Group whose members' changes run, and whose Code-Review +1 lets other
  /// changes run.
  pub trusted_group:               String,
  /// Base URL of this circus instance, for the evaluation link.
  pub circus_url:                  String,
  /// GitHub App with commit status write access, installed on the
  /// repositories the GitHub plugin imports pull requests from. With it and
  /// `github_app_private_key`, those changes get commit statuses on the pull
  /// request's head.
  #[serde(default)]
  pub github_app_id:               Option<u64>,
  /// The app's PEM private key. Plaintext in memory, encrypted at rest.
  #[serde(default)]
  pub github_app_private_key:      Option<String>,
  #[serde(default, skip_serializing)]
  pub github_app_private_key_file: Option<PathBuf>,
}

impl Debug for GerritReviewChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("GerritReviewChannel")
      .field("base_url", &self.base_url)
      .field("project", &self.project)
      .field("username", &self.username)
      .field("http_password", &"[REDACTED]")
      .field("http_password_file", &self.http_password_file)
      .field("trusted_group", &self.trusted_group)
      .field("circus_url", &self.circus_url)
      .field("github_app_id", &self.github_app_id)
      .field(
        "github_app_private_key",
        &self.github_app_private_key.as_ref().map(|_| "[REDACTED]"),
      )
      .field(
        "github_app_private_key_file",
        &self.github_app_private_key_file,
      )
      .finish()
  }
}

/// A resolved notification channel for a project.
#[derive(Debug, Clone)]
pub enum NotificationChannel {
  Webhook(WebhookChannel),
  GithubStatus(GithubStatusChannel),
  GiteaStatus(GiteaStatusChannel),
  GitlabStatus(GitlabStatusChannel),
  Slack(SlackChannel),
  Email(EmailConfig),
  BreweryCheck(BreweryCheckChannel),
  Discord(DiscordChannel),
  GerritReview(GerritReviewChannel),
}

impl Debug for GithubStatusChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("GithubStatusChannel")
      .field("token", &(!self.token.is_empty()).then_some("[REDACTED]"))
      .field("token_file", &self.token_file)
      .field("github_app_id", &self.github_app_id)
      .field(
        "github_app_private_key",
        &self.github_app_private_key.as_ref().map(|_| "[REDACTED]"),
      )
      .field(
        "github_app_private_key_file",
        &self.github_app_private_key_file,
      )
      .finish()
  }
}

impl Debug for GiteaStatusChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("GiteaStatusChannel")
      .field("base_url", &self.base_url)
      .field("token", &"[REDACTED]")
      .field("token_file", &self.token_file)
      .finish()
  }
}

impl Debug for GitlabStatusChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("GitlabStatusChannel")
      .field("base_url", &self.base_url)
      .field("token", &"[REDACTED]")
      .field("token_file", &self.token_file)
      .finish()
  }
}

impl Debug for SlackChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("SlackChannel")
      .field("webhook_url", &"[REDACTED]")
      .field("webhook_url_file", &self.webhook_url_file)
      .field("on_failure_only", &self.on_failure_only)
      .finish()
  }
}

impl Debug for DiscordChannel {
  fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
    f.debug_struct("DiscordChannel")
      .field("webhook_url", &"[REDACTED]")
      .field("webhook_url_file", &self.webhook_url_file)
      .field("on_failure_only", &self.on_failure_only)
      .finish()
  }
}

/// Who configured a channel. Project channels, declarative ones included,
/// cannot reach internal addresses.
#[derive(
  Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
  Instance,
  #[default]
  Project,
}

/// Delivery behavior shared by every channel kind. Implemented per concrete
/// channel struct; [`NotificationChannel`] dispatches by value (no `dyn`).
trait Notifier {
  /// Whether this channel should fire for the given event (honors
  /// `on_failure_only`). Commit-status channels always fire so the status
  /// reflects the build's current state.
  fn applies_to(&self, event: &BuildEvent) -> bool;

  /// Deliver the notification. Returns a human-readable error on failure so the
  /// retry queue can record `last_error`.
  async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String>;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SecretFiles {
  Resolve,
  Reject,
  Ignore,
}

trait StoredChannel: Clone + Serialize + DeserializeOwned {
  fn validate_stored(&self, _origin: Origin) -> CiResult<()> {
    Ok(())
  }

  fn resolve_secret_files(&mut self, secret_files: SecretFiles)
  -> CiResult<()>;

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()>;

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()>;
}

fn read_secret_file(path: &Path) -> CiResult<String> {
  let content = std::fs::read_to_string(path).map_err(|e| {
    CiError::Config(format!("notification secret file {}: {e}", path.display()))
  })?;
  let trimmed = content.trim();
  if trimmed.is_empty() {
    return Err(CiError::Config(format!(
      "notification secret file {} is empty",
      path.display()
    )));
  }
  Ok(trimmed.to_owned())
}

fn resolve_required_secret(
  field: &str,
  value: &mut String,
  file: &mut Option<PathBuf>,
  secret_files: SecretFiles,
) -> CiResult<()> {
  let Some(path) = file.take() else {
    if value.trim().is_empty() {
      return Err(CiError::Validation(format!("missing {field}")));
    }
    return Ok(());
  };
  match secret_files {
    SecretFiles::Resolve => {
      if !value.is_empty() {
        return Err(CiError::Config(format!(
          "cannot set both {field} and {field}_file"
        )));
      }
      *value = read_secret_file(&path)?;
      Ok(())
    },
    SecretFiles::Reject => {
      Err(CiError::Validation(format!(
        "{field}_file is only allowed in declarative config"
      )))
    },
    SecretFiles::Ignore => {
      if value.trim().is_empty() {
        return Err(CiError::Validation(format!("missing {field}")));
      }
      Ok(())
    },
  }
}

fn resolve_optional_secret(
  field: &str,
  value: &mut Option<String>,
  file: &mut Option<PathBuf>,
  secret_files: SecretFiles,
) -> CiResult<()> {
  let Some(path) = file.take() else {
    return Ok(());
  };
  match secret_files {
    SecretFiles::Resolve => {
      if value.is_some() {
        return Err(CiError::Config(format!(
          "cannot set both {field} and {field}_file"
        )));
      }
      *value = Some(read_secret_file(&path)?);
      Ok(())
    },
    SecretFiles::Reject => {
      Err(CiError::Validation(format!(
        "{field}_file is only allowed in declarative config"
      )))
    },
    SecretFiles::Ignore => Ok(()),
  }
}

fn parse_channel<T: StoredChannel>(
  notification_type: NotificationType,
  config: &serde_json::Value,
  key: Option<&str>,
  origin: Origin,
  secret_files: SecretFiles,
) -> CiResult<T> {
  let mut channel: T = serde_json::from_value(config.clone()).map_err(|e| {
    CiError::Validation(format!(
      "invalid {notification_type} notification config: {e}"
    ))
  })?;
  channel.resolve_secret_files(secret_files)?;
  channel.decrypt_secrets(key)?;
  channel.validate_stored(origin)?;
  Ok(channel)
}

fn to_stored_value<T: StoredChannel>(
  channel: &T,
  key: Option<&str>,
) -> CiResult<serde_json::Value> {
  let mut channel = channel.clone();
  channel.encrypt_secrets(key)?;
  serde_json::to_value(channel).map_err(|e| {
    CiError::Validation(format!("failed to serialize notification config: {e}"))
  })
}

impl NotificationChannel {
  /// The stored `notification_type` discriminant for this channel.
  #[must_use]
  pub const fn notification_type(&self) -> NotificationType {
    match self {
      Self::Webhook(_) => NotificationType::Webhook,
      Self::GithubStatus(_) => NotificationType::GithubStatus,
      Self::GiteaStatus(_) => NotificationType::GiteaStatus,
      Self::GitlabStatus(_) => NotificationType::GitlabStatus,
      Self::Slack(_) => NotificationType::Slack,
      Self::Email(_) => NotificationType::Email,
      Self::BreweryCheck(_) => NotificationType::BreweryCheck,
      Self::Discord(_) => NotificationType::Discord,
      Self::GerritReview(_) => NotificationType::GerritReview,
    }
  }

  /// True for commit-status channels (`github`/`gitea`/`gitlab`/`brewery`),
  /// which are the only channels dispatched on build-created and
  /// build-started transitions.
  #[must_use]
  pub const fn is_commit_status(&self) -> bool {
    matches!(
      self,
      Self::GithubStatus(_)
        | Self::GiteaStatus(_)
        | Self::GitlabStatus(_)
        | Self::BreweryCheck(_)
    )
  }

  /// Whether this channel should fire for the given event.
  #[must_use]
  pub fn applies_to(&self, event: &BuildEvent) -> bool {
    match self {
      Self::Webhook(c) => c.applies_to(event),
      Self::GithubStatus(c) => c.applies_to(event),
      Self::GiteaStatus(c) => c.applies_to(event),
      Self::GitlabStatus(c) => c.applies_to(event),
      Self::Slack(c) => c.applies_to(event),
      Self::Email(c) => c.applies_to(event),
      Self::BreweryCheck(c) => c.applies_to(event),
      Self::Discord(c) => c.applies_to(event),
      Self::GerritReview(c) => c.applies_to(event),
    }
  }

  /// Deliver this channel's notification for the event.
  ///
  /// # Errors
  ///
  /// Returns a human-readable error string when delivery fails.
  pub async fn deliver(
    &self,
    event: &BuildEvent,
    origin: Origin,
  ) -> Result<(), String> {
    match self {
      Self::Webhook(c) => c.deliver(event, origin).await,
      Self::GithubStatus(c) => c.deliver(event, origin).await,
      Self::GiteaStatus(c) => c.deliver(event, origin).await,
      Self::GitlabStatus(c) => c.deliver(event, origin).await,
      Self::Slack(c) => c.deliver(event, origin).await,
      Self::Email(c) => c.deliver(event, origin).await,
      Self::BreweryCheck(c) => c.deliver(event, origin).await,
      Self::Discord(c) => c.deliver(event, origin).await,
      Self::GerritReview(c) => c.deliver(event, origin).await,
    }
  }

  fn parse(
    notification_type: NotificationType,
    config: &serde_json::Value,
    key: Option<&str>,
    origin: Origin,
    secret_files: SecretFiles,
  ) -> CiResult<Self> {
    match notification_type {
      NotificationType::Webhook => {
        Ok(Self::Webhook(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::GithubStatus => {
        Ok(Self::GithubStatus(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::GiteaStatus | NotificationType::ForgejoStatus => {
        Ok(Self::GiteaStatus(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::GitlabStatus => {
        Ok(Self::GitlabStatus(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::Slack => {
        Ok(Self::Slack(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::Email => {
        Ok(Self::Email(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::BreweryCheck => {
        Ok(Self::BreweryCheck(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::Discord => {
        Ok(Self::Discord(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
      NotificationType::GerritReview => {
        Ok(Self::GerritReview(parse_channel(
          notification_type,
          config,
          key,
          origin,
          secret_files,
        )?))
      },
    }
  }

  /// Parse a channel from a stored config blob, decrypting any secret fields
  /// and validating URLs.
  ///
  /// # Errors
  ///
  /// Returns an error if the type is unknown, the config shape is invalid, a
  /// URL fails the SSRF/HTTPS guard, or decryption fails.
  pub fn from_stored(
    notification_type: NotificationType,
    config: &serde_json::Value,
    key: Option<&str>,
    origin: Origin,
  ) -> CiResult<Self> {
    Self::parse(notification_type, config, key, origin, SecretFiles::Ignore)
  }

  /// Serialize this channel into its stored form, encrypting secret fields.
  /// Returns the `notification_type` discriminant and the encrypted config.
  ///
  /// # Errors
  ///
  /// Returns an error if encryption or serialization fails.
  pub fn to_stored(
    &self,
    key: Option<&str>,
  ) -> CiResult<(NotificationType, serde_json::Value)> {
    let value = match self {
      Self::Webhook(c) => to_stored_value(c, key)?,
      Self::GithubStatus(c) => to_stored_value(c, key)?,
      Self::GiteaStatus(c) => to_stored_value(c, key)?,
      Self::GitlabStatus(c) => to_stored_value(c, key)?,
      Self::Slack(c) => to_stored_value(c, key)?,
      Self::Email(c) => to_stored_value(c, key)?,
      Self::BreweryCheck(c) => to_stored_value(c, key)?,
      Self::Discord(c) => to_stored_value(c, key)?,
      Self::GerritReview(c) => to_stored_value(c, key)?,
    };
    Ok((self.notification_type(), value))
  }

  /// Encrypt the secret fields of a stored config blob in place, validating it
  /// in the process. Used by dashboard/API write paths before persisting an
  /// admin-provided plaintext config.
  ///
  /// # Errors
  ///
  /// Returns an error if the config is invalid, sets a `*_file` field, or
  /// encryption fails.
  pub fn encrypt_into_stored(
    notification_type: NotificationType,
    config: &serde_json::Value,
    key: Option<&str>,
    origin: Origin,
  ) -> CiResult<serde_json::Value> {
    // Round-trip through the typed channel: parse validates and treats
    // already-encrypted values as plaintext (decrypt is a no-op without the
    // v1: prefix), then to_stored encrypts. Idempotent on re-sync.
    let channel =
      Self::parse(notification_type, config, key, origin, SecretFiles::Reject)?;
    Ok(channel.to_stored(key)?.1)
  }

  /// Like [`Self::encrypt_into_stored`], but also resolves `*_file` secret
  /// paths for declarative server configs.
  pub(crate) fn encrypt_declarative_into_stored(
    notification_type: NotificationType,
    config: &serde_json::Value,
    key: Option<&str>,
    origin: Origin,
  ) -> CiResult<serde_json::Value> {
    let channel = Self::parse(
      notification_type,
      config,
      key,
      origin,
      SecretFiles::Resolve,
    )?;
    Ok(channel.to_stored(key)?.1)
  }
}

impl StoredChannel for WebhookChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    validate_url(&self.url, origin, validate_https_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_optional_secret(
      "secret",
      &mut self.secret,
      &mut self.secret_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.secret = self
      .secret
      .take()
      .map(|s| encrypt_secret(&s, key))
      .transpose()?;
    self.headers = std::mem::take(&mut self.headers)
      .into_iter()
      .map(|(k, v)| encrypt_secret(&v, key).map(|v| (k, v)))
      .collect::<CiResult<_>>()?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.secret = self
      .secret
      .take()
      .map(|s| decrypt_secret(&s, key))
      .transpose()?;
    self.headers = std::mem::take(&mut self.headers)
      .into_iter()
      .map(|(k, v)| decrypt_secret(&v, key).map(|v| (k, v)))
      .collect::<CiResult<_>>()?;
    Ok(())
  }
}

impl StoredChannel for GithubStatusChannel {
  fn validate_stored(&self, _origin: Origin) -> CiResult<()> {
    let has_token = !self.token.trim().is_empty();
    let has_app_id = self.github_app_id.is_some();
    let has_app_key = self
      .github_app_private_key
      .as_deref()
      .is_some_and(|key| !key.trim().is_empty());

    if has_app_id != has_app_key {
      return Err(CiError::Validation(
        "github_status needs both github_app_id and github_app_private_key, \
         or neither"
          .to_owned(),
      ));
    }

    if !has_token && !has_app_id {
      return Err(CiError::Validation(
        "github_status needs either token or github_app_id and \
         github_app_private_key"
          .to_owned(),
      ));
    }

    if let Some(key) = self
      .github_app_private_key
      .as_deref()
      .filter(|key| !key.trim().is_empty())
    {
      circus_common::github_app::validate_private_key(key)
        .map_err(|e| CiError::Validation(format!("{e:#}")))?;
    }

    Ok(())
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    let mut token =
      (!self.token.is_empty()).then(|| std::mem::take(&mut self.token));
    resolve_optional_secret(
      "token",
      &mut token,
      &mut self.token_file,
      secret_files,
    )?;
    self.token = token.unwrap_or_default();

    resolve_optional_secret(
      "github_app_private_key",
      &mut self.github_app_private_key,
      &mut self.github_app_private_key_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    if !self.token.is_empty() {
      self.token = encrypt_secret(&self.token, key)?;
    }
    self.token_file = None;
    self.github_app_private_key = self
      .github_app_private_key
      .take()
      .map(|s| encrypt_secret(&s, key))
      .transpose()?;
    self.github_app_private_key_file = None;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    if !self.token.is_empty() {
      self.token = decrypt_secret(&self.token, key)?;
    }
    self.github_app_private_key = self
      .github_app_private_key
      .take()
      .map(|s| decrypt_secret(&s, key))
      .transpose()?;
    Ok(())
  }
}

impl StoredChannel for GiteaStatusChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    validate_url(&self.base_url, origin, validate_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "token",
      &mut self.token,
      &mut self.token_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.token = encrypt_secret(&self.token, key)?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.token = decrypt_secret(&self.token, key)?;
    Ok(())
  }
}

impl StoredChannel for GitlabStatusChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    validate_url(&self.base_url, origin, validate_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "token",
      &mut self.token,
      &mut self.token_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.token = encrypt_secret(&self.token, key)?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.token = decrypt_secret(&self.token, key)?;
    Ok(())
  }
}

impl StoredChannel for SlackChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    validate_url(&self.webhook_url, origin, validate_https_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "webhook_url",
      &mut self.webhook_url,
      &mut self.webhook_url_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.webhook_url = encrypt_secret(&self.webhook_url, key)?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.webhook_url = decrypt_secret(&self.webhook_url, key)?;
    Ok(())
  }
}

impl StoredChannel for EmailConfig {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    if origin == Origin::Project && is_internal_host(&self.smtp_host) {
      return Err(CiError::Validation(format!(
        "SMTP host {} is internal, list it in [outbound].allow_internal to \
         allow it",
        self.smtp_host
      )));
    }

    Ok(())
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_optional_secret(
      "smtp_password",
      &mut self.smtp_password,
      &mut self.smtp_password_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.smtp_password = self
      .smtp_password
      .take()
      .map(|s| encrypt_secret(&s, key))
      .transpose()?;
    self.smtp_password_file = None;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.smtp_password = self
      .smtp_password
      .take()
      .map(|s| decrypt_secret(&s, key))
      .transpose()?;
    Ok(())
  }
}

impl StoredChannel for BreweryCheckChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    if !self.callback_url.contains(BREWERY_EXTERNAL_ID) {
      return Err(CiError::Validation(format!(
        "brewery_check callback_url needs a {BREWERY_EXTERNAL_ID} placeholder"
      )));
    }

    self.key()?;
    let url = self.callback_url.replace(BREWERY_EXTERNAL_ID, "run");
    validate_url(&url, origin, validate_https_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "secret",
      &mut self.secret,
      &mut self.secret_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.secret = encrypt_secret(&self.secret, key)?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.secret = decrypt_secret(&self.secret, key)?;
    Ok(())
  }
}

impl StoredChannel for DiscordChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    validate_url(&self.webhook_url, origin, validate_https_webhook_url)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "webhook_url",
      &mut self.webhook_url,
      &mut self.webhook_url_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.webhook_url = encrypt_secret(&self.webhook_url, key)?;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.webhook_url = decrypt_secret(&self.webhook_url, key)?;
    Ok(())
  }
}

impl StoredChannel for GerritReviewChannel {
  fn validate_stored(&self, origin: Origin) -> CiResult<()> {
    let required = [
      ("project", &self.project),
      ("username", &self.username),
      ("http_password", &self.http_password),
      ("trusted_group", &self.trusted_group),
    ];
    if let Some((field, _)) =
      required.iter().find(|(_, value)| value.trim().is_empty())
    {
      return Err(CiError::Validation(format!(
        "gerrit_review notification needs a non-empty {field}"
      )));
    }

    if self.github_app_id.is_some() != self.github_app_private_key.is_some() {
      return Err(CiError::Validation(
        "gerrit_review needs both github_app_id and github_app_private_key, \
         or neither"
          .to_owned(),
      ));
    }

    validate_url(&self.base_url, origin, validate_https_webhook_url)?;
    validate_http_url(&self.circus_url).map_err(CiError::Validation)
  }

  fn resolve_secret_files(
    &mut self,
    secret_files: SecretFiles,
  ) -> CiResult<()> {
    resolve_required_secret(
      "http_password",
      &mut self.http_password,
      &mut self.http_password_file,
      secret_files,
    )?;
    resolve_optional_secret(
      "github_app_private_key",
      &mut self.github_app_private_key,
      &mut self.github_app_private_key_file,
      secret_files,
    )
  }

  fn encrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.http_password = encrypt_secret(&self.http_password, key)?;
    self.github_app_private_key = self
      .github_app_private_key
      .take()
      .map(|s| encrypt_secret(&s, key))
      .transpose()?;
    self.github_app_private_key_file = None;
    Ok(())
  }

  fn decrypt_secrets(&mut self, key: Option<&str>) -> CiResult<()> {
    self.http_password = decrypt_secret(&self.http_password, key)?;
    self.github_app_private_key = self
      .github_app_private_key
      .take()
      .map(|s| decrypt_secret(&s, key))
      .transpose()?;
    Ok(())
  }
}

fn validate_url(
  url: &str,
  origin: Origin,
  project_guard: fn(&str) -> Result<(), String>,
) -> CiResult<()> {
  match origin {
    Origin::Instance => validate_http_url(url),
    Origin::Project => project_guard(url),
  }
  .map_err(CiError::Validation)
}

/// Compute the `sha256=<hex>` HMAC signature of a webhook body.
fn sign_body(key: &[u8], body: &[u8]) -> Result<String, String> {
  use hmac::{Hmac, KeyInit, Mac};
  use sha2::Sha256;

  let mut mac = Hmac::<Sha256>::new_from_slice(key)
    .map_err(|e| format!("Invalid webhook signing key: {e}"))?;
  mac.update(body);
  Ok(format!(
    "sha256={}",
    HEXLOWER.encode(&mac.finalize().into_bytes())
  ))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, clippy::panic, reason = "fine in tests")]
mod tests {
  use super::*;

  const KEY: Option<&str> = Some("test-encryption-key");

  fn nt(s: &str) -> NotificationType {
    s.parse().unwrap()
  }

  #[test]
  fn webhook_round_trips_secrets_through_storage() {
    let config = serde_json::json!({
      "url": "https://hooks.example.com/ci",
      "secret": "super-secret",
      "headers": { "Authorization": "Bearer token123" },
      "on_failure_only": true,
    });

    // Encrypt for storage: url stays plaintext, secret/header values become
    // ciphertext.
    let stored = NotificationChannel::encrypt_into_stored(
      nt("webhook"),
      &config,
      KEY,
      Origin::Project,
    )
    .unwrap();
    assert_eq!(stored["url"], "https://hooks.example.com/ci");
    assert_ne!(stored["secret"], "super-secret");
    assert!(stored["secret"].as_str().unwrap().starts_with("v1:"));
    assert!(
      stored["headers"]["Authorization"]
        .as_str()
        .unwrap()
        .starts_with("v1:")
    );

    // Load back: secrets are decrypted to their original plaintext.
    let channel = NotificationChannel::from_stored(
      nt("webhook"),
      &stored,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let NotificationChannel::Webhook(webhook) = channel else {
      panic!("expected webhook channel");
    };
    assert_eq!(webhook.secret.as_deref(), Some("super-secret"));
    assert_eq!(
      webhook.headers.get("Authorization").map(String::as_str),
      Some("Bearer token123")
    );
    assert!(webhook.on_failure_only);
  }

  #[test]
  fn encrypt_into_stored_is_idempotent() {
    // Re-syncing an already-encrypted config (declarative bootstrap re-run)
    // must not double-encrypt.
    let config = serde_json::json!({ "token": "ghp_abc" });
    let once = NotificationChannel::encrypt_into_stored(
      nt("github_status"),
      &config,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let twice = NotificationChannel::encrypt_into_stored(
      nt("github_status"),
      &once,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let channel = NotificationChannel::from_stored(
      nt("github_status"),
      &twice,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let NotificationChannel::GithubStatus(gh) = channel else {
      panic!("expected github status channel");
    };
    assert_eq!(gh.token, "ghp_abc");
  }

  #[test]
  fn slack_round_trips_webhook_url_through_storage() {
    let config = serde_json::json!({
      "webhook_url": "https://hooks.slack.com/services/T/B/secret",
      "on_failure_only": true,
    });

    let stored = NotificationChannel::encrypt_into_stored(
      nt("slack"),
      &config,
      KEY,
      Origin::Project,
    )
    .unwrap();
    assert_ne!(
      stored["webhook_url"],
      "https://hooks.slack.com/services/T/B/secret"
    );
    assert!(stored["webhook_url"].as_str().unwrap().starts_with("v1:"));

    let channel = NotificationChannel::from_stored(
      nt("slack"),
      &stored,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let NotificationChannel::Slack(slack) = channel else {
      panic!("expected slack channel");
    };
    assert_eq!(
      slack.webhook_url,
      "https://hooks.slack.com/services/T/B/secret"
    );
    assert!(slack.on_failure_only);
  }

  #[test]
  fn webhook_rejects_plaintext_http() {
    let config = serde_json::json!({ "url": "http://hooks.example.com/ci" });
    let err = NotificationChannel::from_stored(
      nt("webhook"),
      &config,
      KEY,
      Origin::Project,
    )
    .unwrap_err();
    assert!(err.to_string().contains("https"), "got: {err}");
  }

  #[test]
  fn webhook_rejects_internal_host() {
    let config = serde_json::json!({ "url": "https://169.254.169.254/latest" });
    assert!(
      NotificationChannel::from_stored(
        nt("webhook"),
        &config,
        KEY,
        Origin::Project
      )
      .is_err()
    );
  }

  #[test]
  fn slack_rejects_internal_host() {
    let config =
      serde_json::json!({ "webhook_url": "https://localhost/services/x" });
    assert!(
      NotificationChannel::from_stored(
        nt("slack"),
        &config,
        KEY,
        Origin::Project
      )
      .is_err()
    );
  }

  #[test]
  fn unknown_type_is_rejected() {
    assert!("carrier_pigeon".parse::<NotificationType>().is_err());
  }

  #[test]
  fn signature_is_deterministic_and_key_sensitive() {
    let body = br#"{"build":"abc"}"#;
    let a = sign_body(b"secret", body).unwrap();
    let b = sign_body(b"secret", body).unwrap();
    let c = sign_body(b"other", body).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert!(a.starts_with("sha256="));
    // sha256 hex digest is 64 characters.
    assert_eq!(a.len(), "sha256=".len() + 64);
  }

  #[test]
  fn on_failure_only_filters_successful_builds() {
    use circus_common::models::BuildStatus;

    let event = BuildEvent {
      build_id:      uuid::Uuid::nil(),
      build_url:     None,
      status:        BuildStatus::Succeeded,
      job_name:      "job".into(),
      drv_path:      "/nix/store/x.drv".into(),
      build_output:  None,
      project_name:  "proj".into(),
      project_url:   "https://github.com/o/r".into(),
      commit_hash:   "abc".into(),
      attempt:       0,
      started_at:    None,
      completed_at:  None,
      system:        None,
      error_message: None,
      log_path:      None,
    };
    let only_slack_failures = NotificationChannel::Slack(SlackChannel {
      webhook_url: "https://hooks.slack.com/x".into(),
      on_failure_only: true,
      ..Default::default()
    });
    assert!(!only_slack_failures.applies_to(&event));

    let always_slack = NotificationChannel::Slack(SlackChannel {
      webhook_url: "https://hooks.slack.com/x".into(),
      on_failure_only: false,
      ..Default::default()
    });
    assert!(always_slack.applies_to(&event));

    let only_discord_failures = NotificationChannel::Discord(DiscordChannel {
      webhook_url: "https://discord.com/api/webhooks/x".into(),
      on_failure_only: true,
      ..Default::default()
    });
    assert!(!only_discord_failures.applies_to(&event));

    let always_discord = NotificationChannel::Discord(DiscordChannel {
      webhook_url: "https://discord.com/api/webhooks/x".into(),
      on_failure_only: false,
      ..Default::default()
    });
    assert!(always_discord.applies_to(&event));
  }

  #[test]
  fn discord_round_trips_webhook_url_through_storage() {
    let config = serde_json::json!({
      "webhook_url": "https://discord.com/api/webhooks/notreal/thisdoesnotexist",
      "on_failure_only": true,
    });

    let stored = NotificationChannel::encrypt_into_stored(
      nt("discord"),
      &config,
      KEY,
      Origin::Project,
    )
    .unwrap();
    assert_ne!(
      stored["webhook_url"],
      "https://discord.com/api/webhooks/notreal/thisdoesnotexist"
    );
    assert!(stored["webhook_url"].as_str().unwrap().starts_with("v1:"));

    let channel = NotificationChannel::from_stored(
      nt("discord"),
      &stored,
      KEY,
      Origin::Project,
    )
    .unwrap();
    let NotificationChannel::Discord(discord) = channel else {
      panic!("expected discord channel");
    };
    assert_eq!(
      discord.webhook_url,
      "https://discord.com/api/webhooks/notreal/thisdoesnotexist"
    );
    assert!(discord.on_failure_only);
  }

  #[test]
  fn email_to_stored_strips_smtp_password_file_and_round_trips() {
    let channel = NotificationChannel::Email(EmailConfig {
      smtp_host:          "smtp.example.com".into(),
      smtp_port:          587,
      smtp_user:          Some("ci".into()),
      smtp_password:      Some("smtp-secret".into()),
      smtp_password_file: Some(PathBuf::from("/nonexistent/smtp-password")),
      from_address:       "ci@example.com".into(),
      to_addresses:       vec!["dev@example.com".into()],
      tls:                true,
      on_failure_only:    false,
    });

    let (kind, stored) = channel.to_stored(KEY).unwrap();
    assert_eq!(kind, NotificationType::Email);
    assert!(stored["smtp_password_file"].is_null());
    assert!(stored["smtp_password"].as_str().unwrap().starts_with("v1:"));

    let loaded = NotificationChannel::from_stored(
      NotificationType::Email,
      &stored,
      KEY,
      Origin::Instance,
    )
    .unwrap();
    let NotificationChannel::Email(email) = loaded else {
      panic!("expected email channel");
    };
    assert_eq!(email.smtp_password.as_deref(), Some("smtp-secret"));
    assert!(email.smtp_password_file.is_none());
  }

  #[test]
  fn email_from_stored_ignores_existing_queued_smtp_password_file() {
    let encrypted = encrypt_secret("smtp-secret", KEY).unwrap();
    let legacy_queued = serde_json::json!({
      "smtp_host": "smtp.example.com",
      "smtp_port": 587,
      "smtp_user": "ci",
      "smtp_password": encrypted,
      "smtp_password_file": "/nonexistent/smtp-password",
      "from_address": "ci@example.com",
      "to_addresses": ["dev@example.com"],
      "tls": true,
      "on_failure_only": false,
    });

    let loaded = NotificationChannel::from_stored(
      NotificationType::Email,
      &legacy_queued,
      KEY,
      Origin::Instance,
    )
    .unwrap();
    let NotificationChannel::Email(email) = loaded else {
      panic!("expected email channel");
    };
    assert_eq!(email.smtp_password.as_deref(), Some("smtp-secret"));
    assert!(email.smtp_password_file.is_none());

    assert!(
      NotificationChannel::encrypt_into_stored(
        NotificationType::Email,
        &legacy_queued,
        KEY,
        Origin::Project,
      )
      .is_err()
    );
  }

  #[test]
  fn github_status_app_round_trips_and_validates_credentials() {
    let pem = concat!(
      "-----BEGIN PRIVATE KEY-----\n",
      "MIIEuwIBADANBgkqhkiG9w0BAQEFAASCBKUwggShAgEAAoIBAQC2McRwK1SVC2F/\n",
      "N6ujWBaF7nihaabcfe6F5pXW+Xjj6U4Fm1QMBwBkPuHdUt5sE+0wcbDg9dcNJzg1\n",
      "P+FqdOG5Fz6RZ+UYJ146ORl63PVoJWm3nAGAIIMnuAL6Wms1MVJqGtyFkHRv+k7/\n",
      "yUAIhZJ/46gQuNkShG10u1IVJsFKsaT9UydkCMQnGbbqErBTLRUYlybVZImTLjJG\n",
      "W8TRj4amUQV1Ch4ApsRV6KVeErqDRdj/e3kFTqh4xVua9M5poXNEEo+S1FBqRW/O\n",
      "NiKN2Gmveg0xFc6p3a4Dl1y/XT0tPahdyQs3YMrwBULuM7ISLk+zz6ETl2ikNyFN\n",
      "AUjI2ZP7AgMBAAECgf9VaWyPDfD1NgtPGjB+zMmE2oDl95QBJiA7LiyjXbpw2bFk\n",
      "pGX/zM2YzjqnTR2Vhl7vxDqHJzqi+im04W1r6ANMvqaMGkdj/btemmmD5Jqe9AnS\n",
      "DSsvcbW4vLCos+O3bxlZSH9MQFRcigl7gLDSqhAOFCaeCP/xMBY7ZbDiHkItaI02\n",
      "rY4GG5kvfZeC74N3hZPZE6p2V3IFqZFot4av6L3JqwVNSlXF91PSvRqS+4iqqFKE\n",
      "CHVc0V/3rcl6MKtgh/MTn4MuvWWpyXLpu9wVsl4q8zdoNO/huEYcT7zMZWRnMSjS\n",
      "f3yB/TolU0sbgoATbCxnkl6OjdXZeyRgn9AiUQkCgYEA2/O6HyvRQHOLyddgLoLp\n",
      "rv7SWb0X8ZBLr/HiH0kuefpnsC+5XNE6txnlQzjNHsdE5elq5gi5crITVJ6/bx7Z\n",
      "L7HRu5yBvyu5aMLHirLfwokPk9nJhB4/SLzRhoN0A2qPPA69cBoEFGQPRpGslgyu\n",
      "TdoD55I2noKu0BDgbImoJtUCgYEA1A3i4FOr4I/tQK+e1Em3r5J4rVBQCHXQTJ9o\n",
      "UmsuFCwiFXSpKBeZmU1VypGeoG+g+9ikNgV+KfKFyMrTiLc6U+/iK5Pjt9UmMjRW\n",
      "ygO8N36AxvaiKTGuDDgDvHze1gwQp2EYxSN8kGABtI//8J9N7kD0l+0ihRFitRTP\n",
      "FWOT148CgYEAjtx8bFiifjFOf1gjwbIIJECg0eavEZh+gJYkH9wBkvqgtGAbDn1b\n",
      "nKf2MDZJjI8zYf29EBJkmWmugozlnEA2IvNlXW0nHMtCjxfMUXsjORCbDJYtfGHF\n",
      "CvKRSMRC6yEgTYrpYlGTisb+4QAnUAKGiExtstBWJ5iMANqlWfoDPM0CgYB9rcU7\n",
      "YxvJOkRJRE0EULSXUF5JigIFIZ5U611vC6sBta51vPDMnEAixd0E9A1p1P86hIm+\n",
      "or7FqcF04hFBRCdDvDb10O7z81ZyBucxT8lrsoQsZ9xwQct/3msIeZGwlvH/4eJG\n",
      "ZOPcxan9FCOCv0f233SX3qnI6CbyX+TkLmJfLQKBgBCHZMktCse2gBFmq58COhvw\n",
      "l6YKRmejuEFIy7p7RxwhAaBx5iGPx/GAPvHGZ6aBhrp9tdB8gJVNb/k3IomKAGHO\n",
      "+ZBuyT/+dNnrzpe4DuSHabLAV68tzhLpX7S6REQ7fVvUyLVvsGUnGP+FsN2RAJj9\n",
      "JuwPanj6Dt6wLJxgvRdS\n",
      "-----END PRIVATE KEY-----",
    );
    let stored = NotificationChannel::encrypt_into_stored(
      nt("github_status"),
      &serde_json::json!({ "github_app_id": 42, "github_app_private_key": pem }),
      KEY,
      Origin::Project,
    )
    .unwrap();
    assert!(stored.get("token").is_none());
    assert!(
      stored["github_app_private_key"]
        .as_str()
        .unwrap()
        .starts_with("v1:")
    );

    let NotificationChannel::GithubStatus(gh) =
      NotificationChannel::from_stored(
        nt("github_status"),
        &stored,
        KEY,
        Origin::Project,
      )
      .unwrap()
    else {
      panic!("expected github status channel");
    };
    assert_eq!(gh.token, "");
    assert_eq!(gh.github_app_id, Some(42));
    assert_eq!(gh.github_app_private_key.as_deref(), Some(pem));

    for invalid in [
      serde_json::json!({}),
      serde_json::json!({ "github_app_id": 42 }),
      serde_json::json!({ "github_app_private_key": pem }),
      serde_json::json!({ "token": "ghp_pat", "github_app_id": 42 }),
      serde_json::json!({ "github_app_id": 42, "github_app_private_key": "not-a-pem" }),
    ] {
      assert!(
        NotificationChannel::encrypt_into_stored(
          nt("github_status"),
          &invalid,
          KEY,
          Origin::Project,
        )
        .is_err(),
        "expected {invalid} to be rejected"
      );
    }
  }
}
