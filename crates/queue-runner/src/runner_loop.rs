use std::{sync::Arc, time::Duration};

use circus_common::{
  PgPool,
  error::Result as CiResult,
  models::{Build, BuildKind, BuildStatus, JobsetState, builds_system},
  repo::{self, builds::BuildVenue},
};
use circus_config::{HotConfig, NotificationsConfig};
use tokio::{
  sync::{Notify, RwLock},
  task::JoinSet,
};
use uuid::Uuid;

use crate::{
  closure,
  dispatch::{effect_ref_rejection, effect_repository_rejection},
  helpers::{
    auto_promote_channels_for_build,
    get_project_for_build,
    is_interval_rebuild,
  },
  worker::WorkerPool,
};

/// How long a restarted runner waits for agents to reconnect and reattach the
/// builds they kept running before it requeues them.
const AGENT_REATTACH_GRACE: Duration = Duration::from_mins(10);

/// Reset builds left in `running` from a crashed runner. Builds older
/// than 5 minutes in `running` are assumed orphaned.
async fn reset_orphaned_builds(
  pool: &PgPool,
  worker_pool: &WorkerPool,
  reset_agent_builds: bool,
) {
  // Builds claimed after this snapshot stay under the age threshold anyway,
  // and adoptions wait for the gate.
  let _gate = worker_pool.orphan_gate().write().await;
  let active_ids = worker_pool
    .active_builds()
    .iter()
    .map(|entry| *entry.key())
    .collect::<Vec<Uuid>>();

  match repo::builds::reset_orphaned_excluding(
    pool,
    300,
    &active_ids,
    reset_agent_builds,
  )
  .await
  {
    Ok(count) if count > 0 => {
      tracing::warn!(count, "Reset orphaned builds back to pending");
    },
    Ok(_) => {},
    Err(e) => {
      tracing::error!("Failed to reset orphaned builds: {e}");
    },
  }
}

/// Quarantine Effect assignments orphaned by an earlier runner process.
async fn quarantine_preexisting_effects(pool: &PgPool) {
  match repo::builds::release_orphaned_terminal_effects(pool).await {
    Ok(count) if count > 0 => {
      tracing::warn!(
        count,
        "Released terminal Effect worker barriers orphaned by a runner restart"
      );
    },
    Ok(_) => {},
    Err(e) => {
      tracing::error!("Failed to release terminal Effect barriers: {e}");
    },
  }

  match repo::builds::quarantine_orphaned_effects(pool, &[]).await {
    Ok(count) if count > 0 => {
      tracing::warn!(
        count,
        "Quarantined Effect assignments orphaned by a runner restart"
      );
    },
    Ok(_) => {},
    Err(e) => {
      tracing::error!("Failed to quarantine preexisting Effects: {e}");
    },
  }
}

/// How long a disconnected ephemeral session lingers before pruning.
const EPHEMERAL_SESSION_TTL_SECS: i64 = 3600;

/// Delete stale ephemeral (CI runner) sessions that ran and went away.
async fn prune_stale_ephemeral_sessions(pool: &PgPool) {
  match repo::builder_sessions::prune_stale_ephemeral(
    pool,
    EPHEMERAL_SESSION_TTL_SECS,
  )
  .await
  {
    Ok(count) if count > 0 => {
      tracing::info!(count, "Pruned stale ephemeral builder sessions");
    },
    Ok(_) => {},
    Err(e) => {
      tracing::error!("Failed to prune ephemeral builder sessions: {e}");
    },
  }
}

/// Query the expected output path for a derivation using `nix-store --query`.
///
/// # Returns
///
/// Returns the first output path, or `None` if the query fails.
async fn query_drv_output(drv_path: &str) -> Option<String> {
  let out = tokio::process::Command::new("nix-store")
    .args(["--query", "--outputs", drv_path])
    .output()
    .await
    .ok()?;
  if !out.status.success() {
    return None;
  }
  String::from_utf8(out.stdout)
    .ok()?
    .lines()
    .next()
    .map(|s| s.trim().to_string())
    .filter(|s| !s.is_empty())
}

const fn use_aggregate_shortcut(kind: BuildKind, is_aggregate: bool) -> bool {
  is_aggregate && !kind.is_effect()
}

const fn use_fod_shortcut(
  kind: BuildKind,
  is_fod: bool,
  interval_rebuild: bool,
) -> bool {
  is_fod && !interval_rebuild && !kind.is_effect()
}

fn effect_attempt_is_still_agent_active(
  kind: BuildKind,
  build_id: Uuid,
  active_build_ids: &[Uuid],
) -> bool {
  kind.is_effect() && active_build_ids.contains(&build_id)
}

/// Finish a build the scheduler settles without dispatching it, and send the
/// finished notification an agent's build would have sent.
async fn mark_build_done(
  pool: &PgPool,
  build_id: Uuid,
  status: BuildStatus,
  log_path: Option<&str>,
  output_path: Option<&str>,
  error_msg: Option<&str>,
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) -> CiResult<()> {
  let build = repo::builds::complete_pending(
    pool,
    build_id,
    status,
    log_path,
    output_path,
    error_msg,
  )
  .await?;
  auto_promote_channels_for_build(pool, &build).await;

  if !build.kind.is_effect()
    && let Some((project, commit_hash)) =
      get_project_for_build(pool, &build).await
  {
    circus_notification::dispatch_build_finished(
      Some(pool),
      &build,
      &project,
      &commit_hash,
      notifications_config,
      notification_secret_key,
    )
    .await;
  }
  Ok(())
}

/// Mark a build whose dependencies can never succeed as `dependency_failed`
/// and send its finished notification. `failed_deps` must be non-empty.
async fn mark_dependency_failed(
  pool: &PgPool,
  build: &Build,
  failed_deps: &[Build],
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) {
  let first = &failed_deps[0];
  let msg = if failed_deps.len() > 1 {
    format!(
      "dependency {} finished as {} and {} more dependencies failed",
      first.job_name,
      first.status.as_db_str(),
      failed_deps.len() - 1
    )
  } else {
    format!(
      "dependency {} finished as {}",
      first.job_name,
      first.status.as_db_str()
    )
  };

  tracing::info!(
      build_id = %build.id,
      job = %build.job_name,
      failed_deps = failed_deps.len(),
      "Marking build as dependency_failed"
  );
  let updated_build = match repo::builds::complete_dependency_failed(
    pool, build.id, &msg,
  )
  .await
  {
    Ok(Some(updated_build)) => updated_build,
    Ok(None) => {
      tracing::debug!(
        build_id = %build.id,
        "Dependency was restarted before the build could be marked \
         dependency_failed"
      );
      return;
    },
    Err(e) => {
      tracing::warn!(build_id = %build.id, "Failed to complete dependency-failed build: {e}");
      return;
    },
  };

  if !build.kind.is_effect()
    && let Some((project, commit_hash)) =
      get_project_for_build(pool, &updated_build).await
  {
    circus_notification::dispatch_build_finished(
      Some(pool),
      &updated_build,
      &project,
      &commit_hash,
      notifications_config,
      notification_secret_key,
    )
    .await;
  }
}

async fn reject_untrusted_effect(
  pool: &PgPool,
  build: &Build,
  status: BuildStatus,
  error_message: &str,
) {
  tracing::warn!(
    build_id = %build.id,
    evaluation_id = %build.evaluation_id,
    "{error_message}"
  );
  if let Err(e) = repo::builds::complete_pending(
    pool,
    build.id,
    status,
    None,
    None,
    Some(error_message),
  )
  .await
  {
    tracing::warn!(
      build_id = %build.id,
      "Failed to cancel untrusted effect: {e}"
    );
  }
}

/// Deliver terminal Effect notifications from the database-backed outbox.
async fn sweep_effect_completion_notifications(
  pool: &PgPool,
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) {
  let events =
    match repo::effect_completion_events::list_pending(pool, 64).await {
      Ok(events) => events,
      Err(e) => {
        tracing::error!("Failed to list Effect completion events: {e}");
        return;
      },
    };

  for event in events {
    let build = &event.build;
    let Some((project, commit_hash)) = get_project_for_build(pool, build).await
    else {
      tracing::warn!(
        build_id = %build.id,
        attempt = event.attempt,
        "Could not resolve project for durable Effect completion notification"
      );
      continue;
    };

    circus_notification::dispatch_build_finished(
      Some(pool),
      build,
      &project,
      &commit_hash,
      notifications_config,
      notification_secret_key,
    )
    .await;

    match repo::effect_completion_events::ack(
      pool,
      build.id,
      event.attempt,
      event.revision,
    )
    .await
    {
      Ok(true) => {},
      Ok(false) => {
        tracing::debug!(
          build_id = %build.id,
          attempt = event.attempt,
          revision = event.revision,
          "Effect completion event changed during delivery; leaving it for \
           reconciliation"
        );
      },
      Err(e) => {
        tracing::error!(
          build_id = %build.id,
          attempt = event.attempt,
          revision = event.revision,
          "Failed to acknowledge Effect completion event: {e}"
        );
      },
    }
  }
}

const CREATED_NOTIFICATIONS_BATCH: i64 = 64;
const MAX_CREATED_BATCHES_PER_TICK: usize = 4;

async fn dispatch_created_notifications(
  pool: &PgPool,
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) -> bool {
  let mut eval_projects = std::collections::HashMap::new();
  for _ in 0..MAX_CREATED_BATCHES_PER_TICK {
    let builds = match repo::builds::claim_unnotified_created(
      pool,
      CREATED_NOTIFICATIONS_BATCH,
    )
    .await
    {
      Ok(builds) => builds,
      Err(e) => {
        tracing::warn!("Failed to claim builds for created notifications: {e}");
        return false;
      },
    };
    let full = i64::try_from(builds.len()).unwrap_or(i64::MAX)
      >= CREATED_NOTIFICATIONS_BATCH;
    for build in builds {
      if let std::collections::hash_map::Entry::Vacant(e) =
        eval_projects.entry(build.evaluation_id)
      {
        e.insert(get_project_for_build(pool, &build).await);
      }
      let Some((project, commit_hash)) = eval_projects
        .get(&build.evaluation_id)
        .and_then(Option::as_ref)
      else {
        continue;
      };
      if build.status.is_finished() {
        circus_notification::dispatch_build_finished(
          Some(pool),
          &build,
          project,
          commit_hash,
          notifications_config,
          notification_secret_key,
        )
        .await;
      } else if notifications_config.enable_retry_queue {
        circus_notification::dispatch_build_created(
          pool,
          &build,
          project,
          commit_hash,
          notifications_config,
          notification_secret_key,
        )
        .await;
      }
    }
    if !full {
      return false;
    }
  }
  true
}

/// `list_pending` never returns a build with an unfinished dependency, so
/// without this sweep a failed dependency leaves its dependents queued
/// forever. Each cycle propagates the failure one graph level further.
async fn sweep_dependency_failed(
  pool: &PgPool,
  notifications_config: &NotificationsConfig,
  notification_secret_key: Option<&str>,
) {
  let stranded = match repo::builds::list_pending_with_failed_deps(pool).await {
    Ok(builds) => builds,
    Err(e) => {
      tracing::error!("Failed to list builds with failed dependencies: {e}");
      return;
    },
  };

  for build in stranded {
    match repo::build_dependencies::list_failed_dependencies(pool, build.id)
      .await
    {
      Ok(failed) if !failed.is_empty() => {
        mark_dependency_failed(
          pool,
          &build,
          &failed,
          notifications_config,
          notification_secret_key,
        )
        .await;
      },
      // The dependency was retried or restarted between the two queries
      Ok(_) => {},
      Err(e) => {
        tracing::error!(
            build_id = %build.id,
            "Failed to list failed dependencies: {e}"
        );
      },
    }
  }
}

async fn publish_succeeded_output_closure(
  pool: &PgPool,
  worker_pool: &WorkerPool,
  build_id: Uuid,
  output_paths: &[String],
) {
  if output_paths.is_empty() {
    return;
  }
  let project_id = match repo::builds::get(pool, build_id).await {
    Ok(build) => {
      if let Some((project, _)) = get_project_for_build(pool, &build).await {
        Some(project.id)
      } else {
        tracing::warn!(
          build_id = %build_id,
          "could not resolve project for closure narinfo publication"
        );
        None
      }
    },
    Err(e) => {
      tracing::warn!(
        build_id = %build_id,
        "failed to reload build for closure narinfo publication: {e}"
      );
      None
    },
  };
  if let Err(error) = worker_pool
    .persist_closure_narinfos(build_id, output_paths, project_id)
    .await
  {
    tracing::warn!(
      %build_id,
      "failed to publish reused output closure narinfos: {error}"
    );
  }
}

/// Collects the build's output paths from the first source that has any.
async fn completed_build_output_paths(
  pool: &PgPool,
  build: &Build,
) -> Vec<String> {
  let mut output_paths = match repo::build_outputs::list_for_build(
    pool, build.id,
  )
  .await
  {
    Ok(outputs) => {
      outputs
        .into_iter()
        .filter_map(|output| output.path)
        .collect::<Vec<_>>()
    },
    Err(e) => {
      tracing::warn!(
        build_id = %build.id,
        "failed to load completed build outputs for closure narinfo publication: {e}"
      );
      Vec::new()
    },
  };

  if output_paths.is_empty()
    && let Some(outputs) =
      build.outputs.as_ref().and_then(|value| value.as_object())
  {
    output_paths.extend(
      outputs
        .values()
        .filter_map(serde_json::Value::as_str)
        .map(ToOwned::to_owned),
    );
  }

  if output_paths.is_empty()
    && let Some(output_path) = &build.build_output_path
  {
    output_paths.push(output_path.clone());
  }

  output_paths.sort();
  output_paths.dedup();
  output_paths
}

fn spawn_succeeded_output_closure_publication(
  tasks: &mut JoinSet<()>,
  pool: &PgPool,
  worker_pool: &Arc<WorkerPool>,
  build_id: Uuid,
  output_paths: Vec<String>,
  measured_size: Option<i64>,
) {
  let pool = pool.clone();
  let worker_pool = Arc::clone(worker_pool);
  // Published off the scheduler loop, but tracked so a panic surfaces in
  // reap_closure_publications.
  tasks.spawn(async move {
    match measured_size {
      Some(size) => {
        if let Err(error) =
          repo::builds::set_closure_size(&pool, build_id, size).await
        {
          tracing::warn!(%build_id, "Failed to record closure size: {error}");
        }
      },
      None => {
        closure::record(
          &pool,
          worker_pool.nix_store(),
          build_id,
          &output_paths,
        )
        .await;
      },
    }

    publish_succeeded_output_closure(
      &pool,
      &worker_pool,
      build_id,
      &output_paths,
    )
    .await;
  });
}

fn reap_closure_publications(tasks: &mut JoinSet<()>) {
  while let Some(result) = tasks.try_join_next() {
    if let Err(e) = result {
      tracing::warn!("closure narinfo publication task failed: {e}");
    }
  }
}

/// Main queue runner loop. Polls for pending builds and dispatches them to
/// workers.
///
/// # Errors
///
/// Returns error if database operations fail and `strict_errors` is enabled.
pub async fn run(
  pool: PgPool,
  worker_pool: Arc<WorkerPool>,
  hot_config: Arc<RwLock<HotConfig>>,
  wakeup: Arc<Notify>,
  strict_errors: bool,
  failed_paths_cache: bool,
  unsupported_timeout: Option<Duration>,
) -> misstep::Result<()> {
  let started = tokio::time::Instant::now();
  let mut last_orphan_reset = started;
  let orphan_reset_interval = Duration::from_mins(1);
  let mut closure_publications: JoinSet<()> = JoinSet::new();
  quarantine_preexisting_effects(&pool).await;
  reset_orphaned_builds(&pool, &worker_pool, false).await;
  prune_stale_ephemeral_sessions(&pool).await;

  loop {
    reap_closure_publications(&mut closure_publications);
    if last_orphan_reset.elapsed() >= orphan_reset_interval {
      reset_orphaned_builds(
        &pool,
        &worker_pool,
        started.elapsed() >= AGENT_REATTACH_GRACE,
      )
      .await;
      prune_stale_ephemeral_sessions(&pool).await;
      last_orphan_reset = tokio::time::Instant::now();
    }

    let (
      poll_interval,
      notifications_config,
      notification_secret_key,
      _scheduling_strategy,
      _psi_threshold,
    ) = {
      let hot = hot_config.read().await;
      (
        hot.poll_interval,
        hot.notifications_config.clone(),
        hot.notification_secret_key.clone(),
        hot.scheduling_strategy.clone(),
        hot.psi_threshold,
      )
    };

    sweep_effect_completion_notifications(
      &pool,
      &notifications_config,
      notification_secret_key.as_deref(),
    )
    .await;

    if dispatch_created_notifications(
      &pool,
      &notifications_config,
      notification_secret_key.as_deref(),
    )
    .await
    {
      wakeup.notify_one();
    }
    sweep_dependency_failed(
      &pool,
      &notifications_config,
      notification_secret_key.as_deref(),
    )
    .await;

    let capacity = crate::dispatch::scheduler_capacity(
      worker_pool.agent_pool(),
      worker_pool.worker_count(),
    );
    // Cache `nix-store --query` results within a single cycle so we
    // don't shell out twice for the same FOD drv path across multiple
    // pending rows that share it.
    let mut fod_output_cache: std::collections::HashMap<
      String,
      Option<String>,
    > = std::collections::HashMap::new();
    let agents = worker_pool.agent_pool().snapshot_all();
    let venues = agents
      .iter()
      .map(|agent| {
        BuildVenue {
          systems:            &agent.systems,
          supported_features: &agent.supported_features,
          mandatory_features: &agent.mandatory_features,
          runs_systemless:    false,
        }
      })
      .chain(worker_pool.runner_caps().venue())
      .collect::<Vec<_>>();
    let unsupported_before =
      unsupported_timeout.map(|timeout| jiff::Timestamp::now() - timeout);

    match repo::builds::list_pending(
      &pool,
      &venues,
      unsupported_before,
      capacity.fetch_limit,
      capacity.schedulable_capacity,
    )
    .await
    {
      Ok(builds) => {
        if !builds.is_empty() {
          tracing::info!("Found {} pending builds", builds.len());
        }
        for build in builds {
          let interval_rebuild = is_interval_rebuild(&pool, &build).await;

          // Aggregate builds: check if all constituents are done
          if use_aggregate_shortcut(build.kind, build.is_aggregate) {
            match repo::build_dependencies::all_deps_completed(&pool, build.id)
              .await
            {
              Ok(true) => {
                // All constituents done, mark aggregate as completed
                tracing::info!(
                    build_id = %build.id,
                    job = %build.job_name,
                    "Aggregate build: all constituents completed"
                );
                if let Err(e) = mark_build_done(
                  &pool,
                  build.id,
                  BuildStatus::Succeeded,
                  None,
                  None,
                  None,
                  &notifications_config,
                  notification_secret_key.as_deref(),
                )
                .await
                {
                  tracing::warn!(build_id = %build.id, "Failed to complete aggregate build: {e}");
                }
                continue;
              },
              Ok(false) => {
                tracing::debug!(
                    build_id = %build.id,
                    "Aggregate build waiting for constituents"
                );
                continue;
              },
              Err(e) => {
                tracing::error!(
                    build_id = %build.id,
                    "Failed to check aggregate deps: {e}"
                );
                continue;
              },
            }
          }

          // Derivation deduplication: reuse result if same drv was already
          // built. Interval rebuilds explicitly bypass this so the queued run
          // reaches a builder instead of becoming an immediate cached success.
          if !interval_rebuild && !build.kind.is_effect() {
            match repo::builds::get_completed_by_drv_path(
              &pool,
              &build.drv_path,
            )
            .await
            {
              Ok(Some(existing)) if existing.id != build.id => {
                tracing::info!(
                    build_id = %build.id,
                    existing_id = %existing.id,
                    drv = %build.drv_path,
                    "Dedup: reusing result from existing build"
                );
                if let Err(e) = mark_build_done(
                  &pool,
                  build.id,
                  BuildStatus::Succeeded,
                  existing.log_path.as_deref(),
                  existing.build_output_path.as_deref(),
                  None,
                  &notifications_config,
                  notification_secret_key.as_deref(),
                )
                .await
                {
                  tracing::warn!(build_id = %build.id, "Failed to complete dedup build: {e}");
                } else {
                  let output_paths =
                    completed_build_output_paths(&pool, &existing).await;
                  spawn_succeeded_output_closure_publication(
                    &mut closure_publications,
                    &pool,
                    &worker_pool,
                    build.id,
                    output_paths,
                    existing.closure_size,
                  );
                }
                continue;
              },
              _ => {},
            }
          }

          // FOD store check: if the output already exists in the Nix store,
          // mark as succeeded without running the full build.
          let fod_output =
            if use_fod_shortcut(build.kind, build.is_fod, interval_rebuild) {
              if let Some(cached) = fod_output_cache.get(&build.drv_path) {
                cached.clone()
              } else {
                let v = query_drv_output(&build.drv_path).await;
                fod_output_cache.insert(build.drv_path.clone(), v.clone());
                v
              }
            } else {
              None
            };
          if use_fod_shortcut(build.kind, build.is_fod, interval_rebuild)
            && let Some(output_path) = fod_output
          {
            let valid = match worker_pool.nix_store() {
              Some(cache) => {
                cache
                  .valid_paths(std::slice::from_ref(&output_path))
                  .await
                  .is_ok_and(|valid| !valid.is_empty())
              },
              None => {
                tokio::process::Command::new("nix-store")
                  .args(["--check-validity", &output_path])
                  .status()
                  .await
                  .is_ok_and(|s| s.success())
              },
            };

            if valid {
              tracing::info!(
                  build_id = %build.id,
                  drv = %build.drv_path,
                  output = %output_path,
                  "FOD output already valid in store, skipping build"
              );
              if let Err(e) = mark_build_done(
                &pool,
                build.id,
                BuildStatus::Succeeded,
                None,
                Some(&output_path),
                None,
                &notifications_config,
                notification_secret_key.as_deref(),
              )
              .await
              {
                tracing::warn!(build_id = %build.id, "Failed to complete FOD build: {e}");
              } else {
                spawn_succeeded_output_closure_publication(
                  &mut closure_publications,
                  &pool,
                  &worker_pool,
                  build.id,
                  vec![output_path.clone()],
                  None,
                );
              }
              continue;
            }
          }

          // Failed paths cache: skip known-failing derivations
          if !interval_rebuild
            && !build.kind.is_effect()
            && failed_paths_cache
            && matches!(
              repo::failed_paths_cache::is_cached_failure(
                &pool,
                &build.drv_path,
              )
              .await,
              Ok(true)
            )
          {
            tracing::info!(
                build_id = %build.id, drv = %build.drv_path,
                "Cached failure: skipping known-failing derivation"
            );
            if let Err(e) = mark_build_done(
              &pool,
              build.id,
              BuildStatus::CachedFailure,
              None,
              None,
              Some("Build skipped: derivation is in failed paths cache"),
              &notifications_config,
              notification_secret_key.as_deref(),
            )
            .await
            {
              tracing::warn!(build_id = %build.id, "Failed to complete cached-failure build: {e}");
            }
            continue;
          }

          // Dependency-aware scheduling: skip if deps not met
          match repo::build_dependencies::all_deps_completed(&pool, build.id)
            .await
          {
            Ok(true) => {},
            Ok(false) => {
              tracing::debug!(
                  build_id = %build.id,
                  "Build waiting for dependencies"
              );
              continue;
            },
            Err(e) => {
              tracing::error!(
                  build_id = %build.id,
                  "Failed to check build deps: {e}"
              );
              continue;
            },
          }

          let eval =
            match repo::evaluations::get(&pool, build.evaluation_id).await {
              Ok(eval) => eval,
              Err(e) => {
                tracing::error!(
                    build_id = %build.id,
                    evaluation_id = %build.evaluation_id,
                    "Failed to get evaluation for scheduling: {e}"
                );
                continue;
              },
            };

          let jobset = match repo::jobsets::get(&pool, eval.jobset_id).await {
            Ok(jobset) => jobset,
            Err(e) => {
              tracing::error!(
                  build_id = %build.id,
                  jobset_id = %eval.jobset_id,
                  "Failed to get jobset for scheduling: {e}"
              );
              continue;
            },
          };

          if let Some((status, error_message)) =
            effect_ref_rejection(build.kind, &eval)
          {
            reject_untrusted_effect(&pool, &build, status, error_message).await;
            continue;
          }

          if build.kind.is_effect() {
            let project =
              match repo::projects::get(&pool, jobset.project_id).await {
                Ok(project) => project,
                Err(e) => {
                  tracing::error!(
                    build_id = %build.id,
                    project_id = %jobset.project_id,
                    "Failed to get effect project for scheduling: {e}"
                  );
                  continue;
                },
              };
            if let Some((status, error_message)) =
              effect_repository_rejection(build.kind, &project.repository_url)
            {
              reject_untrusted_effect(&pool, &build, status, error_message)
                .await;
              continue;
            }
          }

          if let Some(timeout) = unsupported_timeout {
            // Agents are system-keyed, but a system-less build can only run
            // on the runner host.
            let has_agent = build.system.as_ref().is_some_and(|system| {
              worker_pool.agent_pool().snapshot_all().iter().any(|agent| {
                builds_system(&agent.systems, system)
                  && agent.supports_features(build.scheduling_features())
                  && (!build.kind.is_effect()
                    || (agent.effects && !agent.ephemeral))
              })
            });
            let has_runner = !build.kind.is_effect()
              && worker_pool
                .runner_caps()
                .supports(build.system.as_deref(), build.scheduling_features());
            if !has_agent && !has_runner {
              let timeout_at = build.created_at + timeout;
              if jiff::Timestamp::now() > timeout_at {
                tracing::info!(
                  build_id = %build.id,
                  system = ?build.system,
                  timeout = ?timeout,
                  "Aborting build: no builder available for system/features"
                );

                if let Err(e) = mark_build_done(
                  &pool,
                  build.id,
                  BuildStatus::UnsupportedSystem,
                  None,
                  None,
                  Some("No builder available for system/features"),
                  &notifications_config,
                  notification_secret_key.as_deref(),
                )
                .await
                {
                  tracing::warn!(build_id = %build.id, "Failed to complete unsupported build: {e}");
                }

                continue;
              }
              continue;
            }
          }

          // One-at-a-time scheduling: check if jobset allows concurrent builds
          if jobset.state == JobsetState::OneAtATime {
            match repo::jobsets::has_running_builds(&pool, jobset.id).await {
              Ok(true) => {
                tracing::debug!(
                    build_id = %build.id,
                    jobset = %jobset.name,
                    "One-at-a-time: skipping, another build is running"
                );
                continue;
              },
              Ok(false) => {},
              Err(e) => {
                tracing::error!(
                    build_id = %build.id,
                    "Failed to check running builds: {e}"
                );
                continue;
              },
            }
          }

          // Effects serialize per project so deploys do not mutate external
          // state concurrently.
          if build.kind.is_effect() {
            let active_build_ids = worker_pool.agent_pool().active_build_ids();
            if effect_attempt_is_still_agent_active(
              build.kind,
              build.id,
              &active_build_ids,
            ) {
              tracing::debug!(
                build_id = %build.id,
                "Effect restart waiting for the prior agent attempt to stop"
              );
              continue;
            }
            match repo::builds::project_has_active_effect_among(
              &pool,
              jobset.project_id,
              build.evaluation_id,
              &active_build_ids,
            )
            .await
            {
              Ok(false) => {},
              Ok(true) => {
                tracing::debug!(
                  build_id = %build.id,
                  project_id = %jobset.project_id,
                  "Effect waiting for agent acknowledgement of an older effect"
                );
                continue;
              },
              Err(e) => {
                tracing::error!(
                  build_id = %build.id,
                  "Failed to check agent-active effects: {e}"
                );
                continue;
              },
            }

            match repo::builds::project_has_running_effect(
              &pool,
              jobset.project_id,
              build.evaluation_id,
            )
            .await
            {
              Ok(false) => {},
              Ok(true) => {
                tracing::debug!(
                    build_id = %build.id,
                    project_id = %jobset.project_id,
                    "Effect waiting for a running effect of the same project"
                );
                continue;
              },
              Err(e) => {
                tracing::error!(
                    build_id = %build.id,
                    "Failed to check running effects: {e}"
                );
                continue;
              },
            }
          }

          worker_pool.dispatch(build);
        }
      },
      Err(e) => {
        if strict_errors {
          return Err(misstep::report!("Failed to fetch pending builds: {e}"));
        }
        tracing::error!("Failed to fetch pending builds: {e}");
      },
    }
    // Wake on NOTIFY or fall back to regular poll interval
    let _ = tokio::time::timeout(poll_interval, wakeup.notified()).await;
  }
}

#[cfg(test)]
mod tests {
  use circus_common::models::BuildKind;
  use uuid::Uuid;

  use super::{
    effect_attempt_is_still_agent_active,
    use_aggregate_shortcut,
    use_fod_shortcut,
  };

  #[test]
  fn effects_bypass_aggregate_and_fod_success_shortcuts() {
    assert!(use_aggregate_shortcut(BuildKind::Build, true));
    assert!(!use_aggregate_shortcut(BuildKind::Effect, true));
    assert!(!use_aggregate_shortcut(BuildKind::Build, false));

    assert!(use_fod_shortcut(BuildKind::Build, true, false));
    assert!(!use_fod_shortcut(BuildKind::Effect, true, false));
    assert!(!use_fod_shortcut(BuildKind::Build, true, true));
    assert!(!use_fod_shortcut(BuildKind::Build, false, false));
  }

  #[test]
  fn an_immediate_effect_restart_waits_for_the_prior_agent_attempt() {
    let build_id = Uuid::new_v4();
    let sibling_id = Uuid::new_v4();
    assert!(effect_attempt_is_still_agent_active(
      BuildKind::Effect,
      build_id,
      &[build_id],
    ));
    assert!(!effect_attempt_is_still_agent_active(
      BuildKind::Effect,
      sibling_id,
      &[build_id],
    ));
    assert!(!effect_attempt_is_still_agent_active(
      BuildKind::Build,
      build_id,
      &[build_id],
    ));
  }
}
