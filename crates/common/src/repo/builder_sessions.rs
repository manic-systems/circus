//! Read/list of persistent builder agent sessions.
//!
//! The runner upserts these rows directly from the capnp-rpc server
//! (no insert path here) because the schema is hot-path on every
//! register/heartbeat. This module is the read side: admin endpoints,
//! the dashboard, and metrics consume it.
//!
//! See `crates/migrations/migrations/0012_builder_sessions.sql`.

use circus_codegen::queries::builder_sessions as q;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
  db::{PgPool, from_pg_timestamp, is_unique_violation},
  error::{CiError, Result},
  models::AuthKind,
  pg_notify,
};

/// One row in `builder_sessions`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderSession {
  pub machine_id:           Uuid,
  pub name:                 String,
  pub hostname:             String,
  pub systems:              Vec<String>,
  pub supported_features:   Vec<String>,
  pub mandatory_features:   Vec<String>,
  pub speed_factor:         f32,
  pub cpu_count:            i32,
  pub max_jobs:             i32,
  pub proto_version:        String,
  pub last_seen:            Option<Timestamp>,
  pub current_jobs:         i32,
  pub load1:                Option<f32>,
  pub load5:                Option<f32>,
  pub load15:               Option<f32>,
  pub mem_total:            Option<i64>,
  pub mem_used:             Option<i64>,
  pub store_free:           Option<i64>,
  pub build_dir_free:       Option<i64>,
  pub cpu_psi_avg10:        Option<f32>,
  pub mem_psi_avg10:        Option<f32>,
  pub io_psi_avg10:         Option<f32>,
  pub connected:            bool,
  pub builds_succeeded:     i64,
  pub builds_failed:        i64,
  pub consecutive_failures: i32,
  pub disabled_until:       Option<Timestamp>,
  /// Single-session CI runner that never reconnects (see
  /// `prune_stale_ephemeral`).
  pub ephemeral:            bool,
  /// How the agent authenticated on register: `"token"`, `"session"`, or
  /// `"oidc"`.
  pub auth_kind:            String,
  /// Name of the join token a `"session"` agent registered through.
  pub join_token:           Option<String>,
  /// Set once the identity is revoked, which also frees its name.
  pub revoked_at:           Option<Timestamp>,
  pub created_at:           Timestamp,
  pub updated_at:           Timestamp,
}

impl From<q::BuilderSessionRow> for BuilderSession {
  fn from(r: q::BuilderSessionRow) -> Self {
    Self {
      machine_id:           r.machine_id,
      name:                 r.name,
      hostname:             r.hostname,
      systems:              r.systems,
      supported_features:   r.supported_features,
      mandatory_features:   r.mandatory_features,
      speed_factor:         r.speed_factor,
      cpu_count:            r.cpu_count,
      max_jobs:             r.max_jobs,
      proto_version:        r.proto_version,
      last_seen:            r.last_seen.map(from_pg_timestamp),
      current_jobs:         r.current_jobs,
      load1:                r.load1,
      load5:                r.load5,
      load15:               r.load15,
      mem_total:            r.mem_total,
      mem_used:             r.mem_used,
      store_free:           r.store_free,
      build_dir_free:       r.build_dir_free,
      cpu_psi_avg10:        r.cpu_psi_avg10,
      mem_psi_avg10:        r.mem_psi_avg10,
      io_psi_avg10:         r.io_psi_avg10,
      connected:            r.connected,
      builds_succeeded:     r.builds_succeeded,
      builds_failed:        r.builds_failed,
      consecutive_failures: r.consecutive_failures,
      disabled_until:       r.disabled_until.map(from_pg_timestamp),
      ephemeral:            r.ephemeral,
      auth_kind:            r.auth_kind,
      join_token:           r.join_token,
      revoked_at:           r.revoked_at.map(from_pg_timestamp),
      created_at:           from_pg_timestamp(r.created_at),
      updated_at:           from_pg_timestamp(r.updated_at),
    }
  }
}

/// All recorded agent sessions, newest activity first.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn list(pool: &PgPool) -> Result<Vec<BuilderSession>> {
  let client = pool.get().await?;
  let rows = q::list().bind(&client).all().await?;
  Ok(rows.into_iter().map(BuilderSession::from).collect())
}

/// Only the sessions that are currently connected (the in-memory
/// `AgentPool` would contain these). Useful for the dashboard's
/// "live agents" panel.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn list_connected(pool: &PgPool) -> Result<Vec<BuilderSession>> {
  let client = pool.get().await?;
  let rows = q::list_connected().bind(&client).all().await?;
  Ok(rows.into_iter().map(BuilderSession::from).collect())
}

/// One session by its stable `machine_id`.
///
/// # Errors
///
/// `CiError::NotFound` when no row matches, `CiError::Database` for
/// underlying database errors.
pub async fn get(pool: &PgPool, machine_id: Uuid) -> Result<BuilderSession> {
  let client = pool.get().await?;
  q::get()
    .bind(&client, &machine_id)
    .opt()
    .await?
    .map(BuilderSession::from)
    .ok_or_else(|| {
      CiError::NotFound(format!("Builder session {machine_id} not found"))
    })
}

/// The live session whose token hashes to `session_token_hash`.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn get_by_session_hash(
  pool: &PgPool,
  session_token_hash: &[u8; 32],
) -> Result<Option<BuilderSession>> {
  let client = pool.get().await?;
  Ok(
    q::get_by_session_hash()
      .bind(&client, &session_token_hash.as_slice())
      .opt()
      .await?
      .map(BuilderSession::from),
  )
}

/// An agent asking a join token for a fresh identity.
pub struct Join<'a> {
  pub machine_id:         Uuid,
  pub name:               &'a str,
  pub hostname:           &'a str,
  pub proto_version:      &'a str,
  pub join_token:         &'a str,
  pub session_token_hash: &'a [u8; 32],
}

/// Record a joined identity. An offline holder of the name is revoked when it
/// joined through the same token, or when it used a bearer token that
/// `is_configured` no longer lists, so agents moving off a removed token can
/// join under their old names.
///
/// # Errors
///
/// [`CiError::Conflict`] when another identity holds the name, otherwise the
/// underlying database error.
pub async fn join(
  pool: &PgPool,
  join: Join<'_>,
  is_connected: impl Fn(Uuid) -> bool,
  is_configured: impl Fn(Uuid) -> bool,
) -> Result<()> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;

  if let Some(holder) = q::active_by_name().bind(&tx, &join.name).opt().await? {
    let auth_kind = holder.auth_kind.parse::<AuthKind>().map_err(|error| {
      CiError::Internal(format!(
        "builder session {} has {error}",
        holder.machine_id
      ))
    })?;
    let replaceable = match auth_kind {
      AuthKind::Session => {
        holder.join_token.as_deref() == Some(join.join_token)
      },
      AuthKind::Token => !is_configured(holder.machine_id),
      AuthKind::Oidc => false,
    };
    if !replaceable || is_connected(holder.machine_id) {
      return Err(CiError::Conflict(format!(
        "agent name {} is in use",
        join.name
      )));
    }

    q::retire().bind(&tx, &holder.machine_id).await?;
  }

  q::create_joined()
    .bind(
      &tx,
      &join.machine_id,
      &join.name,
      &join.hostname,
      &join.proto_version,
      &join.session_token_hash.as_slice(),
      &join.join_token,
    )
    .await
    .map_err(|error| {
      if is_unique_violation(&error) {
        CiError::Conflict(format!("agent name {} is in use", join.name))
      } else {
        CiError::Database(error)
      }
    })?;
  tx.commit().await?;
  Ok(())
}

/// Revoke a joined identity so its session token stops working.
///
/// # Errors
///
/// [`CiError::NotFound`] for an unknown machine, [`CiError::Validation`] for an
/// identity owned by config or an OIDC issuer, otherwise the underlying
/// database error.
pub async fn revoke(pool: &PgPool, machine_id: Uuid) -> Result<()> {
  let client = pool.get().await?;
  if q::revoke().bind(&client, &machine_id).await? == 1 {
    return pg_notify::notify(pool, pg_notify::CHANNEL_AGENT_REVOKED).await;
  }

  let session = get(pool, machine_id).await?;
  if session.revoked_at.is_some() {
    return Err(CiError::Conflict(format!(
      "builder session {machine_id} is already revoked"
    )));
  }

  Err(CiError::Validation(format!(
    "builder session {machine_id} authenticates with {} credentials, which \
     only its configuration can revoke",
    session.auth_kind
  )))
}

/// The machines among `machine_ids` whose identity was revoked.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn revoked_among(
  pool: &PgPool,
  machine_ids: &[Uuid],
) -> Result<Vec<Uuid>> {
  let client = pool.get().await?;
  Ok(q::revoked_among().bind(&client, &machine_ids).all().await?)
}

/// How a reported build result counts against the agent that ran it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentOutcome {
  Succeeded,
  /// Nix, or preparing, importing, uploading, or post-processing, broke on the
  /// agent.
  AgentFailed,
  /// The derivation itself failed, timed out, was aborted, or hit OOM.
  BuildFailed,
}

/// Record a final outcome of a build dispatched to a connected agent.
/// Used by the runner's RPC `ResultSink` to keep per-agent counters in
/// sync with the in-memory `AgentPool`.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn record_outcome(
  pool: &PgPool,
  machine_id: Uuid,
  outcome: AgentOutcome,
) -> Result<()> {
  let client = pool.get().await?;
  match outcome {
    AgentOutcome::Succeeded => {
      q::record_outcome_succeeded()
        .bind(&client, &machine_id)
        .await?;
    },
    AgentOutcome::AgentFailed => {
      // Exponential backoff matches the SSH path:
      // 60 * 3^(min(consecutive_failures + 1, 4) - 1) seconds + jitter.
      q::record_outcome_failed()
        .bind(&client, &machine_id)
        .await?;
    },
    AgentOutcome::BuildFailed => {
      q::record_build_failure().bind(&client, &machine_id).await?;
    },
  }
  Ok(())
}

/// Whether a live agent should receive new work right now.
///
/// A failed agent is temporarily disabled through `disabled_until`; the
/// in-memory pool tracks connectivity, while this row tracks failure backoff.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn is_schedulable(pool: &PgPool, machine_id: Uuid) -> Result<bool> {
  let client = pool.get().await?;
  let row = q::is_schedulable().bind(&client, &machine_id).opt().await?;
  Ok(row.is_some_and(|schedulable| schedulable))
}

/// Delete stale ephemeral sessions. A force-killed runner never flips
/// connected to false, so also reap connected rows whose `last_seen` is
/// older than `ttl_secs`. A null `last_seen` is kept, and persistent agents are
/// never touched.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn prune_stale_ephemeral(
  pool: &PgPool,
  ttl_secs: i64,
) -> Result<u64> {
  let client = pool.get().await?;
  let ttl = ttl_secs as f64;
  Ok(q::prune_stale_ephemeral().bind(&client, &ttl).await?)
}

/// Mark every row disconnected. Called on runner startup to clean up
/// after a crash where the `connected` flag did not get flipped.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn reset_all_connected(pool: &PgPool) -> Result<u64> {
  let client = pool.get().await?;
  Ok(q::reset_all_connected().bind(&client).await?)
}

/// Everything an agent reports at registration time.
pub struct RegisterSession<'a> {
  pub machine_id:         Uuid,
  pub name:               &'a str,
  pub hostname:           &'a str,
  pub systems:            &'a [String],
  pub supported_features: &'a [String],
  pub mandatory_features: &'a [String],
  pub speed_factor:       f32,
  pub cpu_count:          i32,
  pub max_jobs:           i32,
  pub proto_version:      &'a str,
  pub ephemeral:          bool,
  pub auth_kind:          &'a str,
}

/// Upsert an agent's session on register, marking it connected.
///
/// # Errors
///
/// Returns registration conflicts or the underlying database error.
pub async fn register(
  pool: &PgPool,
  session: RegisterSession<'_>,
) -> Result<()> {
  let client = pool.get().await?;

  let updated = q::register()
    .bind(
      &client,
      &session.machine_id,
      &session.name,
      &session.hostname,
      &session.systems,
      &session.supported_features,
      &session.mandatory_features,
      &session.speed_factor,
      &session.cpu_count,
      &session.max_jobs,
      &session.proto_version,
      &session.ephemeral,
      &session.auth_kind,
    )
    .await
    .map_err(|error| {
      if is_unique_violation(&error) {
        CiError::Conflict(format!(
          "agent name {} is held by another agent",
          session.name
        ))
      } else {
        CiError::Database(error)
      }
    })?;

  if updated == 0 {
    return Err(CiError::Validation(
      "Agent identity belongs to a different authentication kind".to_owned(),
    ));
  }

  Ok(())
}

/// Flip an agent's session to disconnected when its RPC connection drops.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn mark_disconnected(pool: &PgPool, machine_id: Uuid) -> Result<()> {
  let client = pool.get().await?;
  q::mark_disconnected().bind(&client, &machine_id).await?;
  Ok(())
}

/// Refresh a session's liveness timestamp when work is dispatched to it.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn touch(pool: &PgPool, machine_id: Uuid) -> Result<()> {
  let client = pool.get().await?;
  q::touch().bind(&client, &machine_id).await?;
  Ok(())
}

/// The metrics an agent reports on every heartbeat ping.
pub struct Heartbeat {
  pub machine_id:     Uuid,
  pub load1:          f32,
  pub load5:          f32,
  pub load15:         f32,
  pub cpu_psi_avg10:  f32,
  pub mem_psi_avg10:  f32,
  pub io_psi_avg10:   f32,
  pub current_jobs:   i32,
  pub mem_total:      i64,
  pub mem_used:       i64,
  pub store_free:     i64,
  pub build_dir_free: i64,
}

/// Persist an agent's heartbeat metrics and bump its liveness timestamps.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn heartbeat(pool: &PgPool, hb: Heartbeat) -> Result<()> {
  let client = pool.get().await?;
  q::heartbeat()
    .bind(
      &client,
      &hb.load1,
      &hb.load5,
      &hb.load15,
      &hb.cpu_psi_avg10,
      &hb.mem_psi_avg10,
      &hb.io_psi_avg10,
      &hb.current_jobs,
      &hb.mem_total,
      &hb.mem_used,
      &hb.store_free,
      &hb.build_dir_free,
      &hb.machine_id,
    )
    .await?;
  Ok(())
}
