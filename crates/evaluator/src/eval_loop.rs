use std::{
  collections::{BTreeMap, HashMap, HashSet},
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  time::Duration,
};

use circus_common::{
  PgPool,
  error::{CiError, check_disk_space},
  gerrit::ChangeRef,
  models::{
    ActiveJobset,
    CreateEvaluation,
    CreateJobset,
    Evaluation,
    EvaluationStatus,
    EvaluationTriggerKind,
    JobsetInput,
    JobsetState,
    JobsetTriggerMode,
    Project,
  },
  repo,
};
use circus_config::{DeclarativeJobset, EvaluatorConfig};
use futures::stream::{FuturesUnordered, StreamExt};
use jiff::Timestamp;
use misstep::ResultExt;
use tokio::{
  sync::{Notify, mpsc, watch},
  time::Instant,
};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};
use tracing::info;
use uuid::Uuid;

use crate::{
  builds::{BuildStream, compute_inputs_hash},
  evaluation_state::{ExistingEvaluationClaim, claim_existing},
  git::BreweryPullRef,
  memory::MemoryLimit,
  nix::{EvalProgress, NixJob},
  schedule::When,
};

const BATCH_MIN_JOBS: usize = 256;
const BATCH_MAX_JOBS: usize = 4096;
const BATCH_WINDOW: Duration = Duration::from_secs(5);
const EVAL_LEASE_TTL: Duration = Duration::from_secs(90);
const EVAL_LEASE_RENEW_INTERVAL: Duration = Duration::from_secs(20);

fn resolve_evaluator_name(configured: Option<&str>) -> String {
  if let Some(name) = configured {
    return name.trim().to_owned();
  }
  std::fs::read_to_string("/proc/sys/kernel/hostname")
    .ok()
    .or_else(|| std::env::var("HOSTNAME").ok())
    .map(|name| name.trim().to_owned())
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| "evaluator".to_owned())
}

struct EvalLease {
  cancel: CancellationToken,
  _task:  AbortOnDropHandle<()>,
}

impl EvalLease {
  fn start(pool: PgPool, eval_id: Uuid, claim_token: Uuid) -> Self {
    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let task = AbortOnDropHandle::new(tokio::spawn(async move {
      let mut deadline = Instant::now() + EVAL_LEASE_TTL;
      loop {
        let next = (Instant::now() + EVAL_LEASE_RENEW_INTERVAL).min(deadline);
        tokio::select! {
          biased;
          () = task_cancel.cancelled() => return,
          () = tokio::time::sleep_until(next) => {},
        }
        let started = Instant::now();
        if started >= deadline {
          tracing::warn!(%eval_id, "Evaluation lease expired during database outage, stopping local work");
          task_cancel.cancel();
          return;
        }
        let renewed = tokio::select! {
          biased;
          () = task_cancel.cancelled() => return,
          res = tokio::time::timeout_at(
            deadline,
            repo::evaluations::renew_lease(
              &pool,
              eval_id,
              claim_token,
              EVAL_LEASE_TTL.as_secs_f64(),
            ),
          ) => res,
        };
        match renewed {
          Ok(Ok(true)) => deadline = started + EVAL_LEASE_TTL,
          Ok(Ok(false)) => {
            tracing::warn!(%eval_id, "Evaluation lease lost or cancelled, stopping local work");
            task_cancel.cancel();
            return;
          },
          Ok(Err(error)) => {
            tracing::warn!(%eval_id, "Failed to renew evaluation lease: {error}");
            if Instant::now() >= deadline {
              tracing::warn!(%eval_id, "Evaluation lease expired during database outage, stopping local work");
              task_cancel.cancel();
              return;
            }
          },
          Err(_) => {
            tracing::warn!(%eval_id, "Evaluation lease expired during database outage, stopping local work");
            task_cancel.cancel();
            return;
          },
        }
      }
    }));
    Self {
      cancel,
      _task: task,
    }
  }
}

impl Drop for EvalLease {
  fn drop(&mut self) {
    self.cancel.cancel();
  }
}

async fn with_eval_lease<T, F>(
  pool: &PgPool,
  eval_id: Uuid,
  claim_token: Option<Uuid>,
  body: impl FnOnce(Uuid, CancellationToken) -> F,
) -> misstep::Result<(T, bool)>
where
  F: std::future::Future<Output = misstep::Result<T>>,
{
  let claim_token = claim_token.ok_or_else(|| {
    misstep::report!("claimed evaluation {eval_id} missing claim_token")
  })?;
  let lease = EvalLease::start(pool.clone(), eval_id, claim_token);
  let result = body(claim_token, lease.cancel.clone()).await;
  let cancelled = lease.cancel.is_cancelled();
  if let Err(error) = &result
    && !cancelled
  {
    let msg = error.to_string();
    if let Err(e) = repo::evaluations::finish_running(
      pool,
      eval_id,
      claim_token,
      EvaluationStatus::Failed,
      Some(&msg),
    )
    .await
    {
      tracing::warn!(%eval_id, "Failed to record evaluation failure status: {e}");
    }
  }
  result.map(|value| (value, cancelled))
}

/// Main evaluator loop. Polls jobsets and runs nix evaluations.
///
/// # Errors
///
/// Returns error if scheduling fails and `strict_errors` is enabled.
pub async fn run(
  pool: PgPool,
  config: EvaluatorConfig,
  wakeup: Arc<Notify>,
) -> misstep::Result<()> {
  let evaluator_name = resolve_evaluator_name(config.name.as_deref());
  if let Some(root) = config.gc_roots_dir.as_deref() {
    crate::gc_roots::cleanup_stale(root, &evaluator_name);
  }
  let uploader = config
    .runner
    .as_ref()
    .map(|runner| {
      crate::drv_upload::DrvUploader::new(
        evaluator_name.clone(),
        runner.clone(),
      )
    })
    .transpose()?;
  let poll_interval = Duration::from_secs(config.poll_interval);
  let ctx = EvalContext {
    pool: &pool,
    config: &config,
    evaluator_name: &evaluator_name,
    uploader: uploader.as_ref(),
    poll_interval,
    nix_timeout: Duration::from_secs(config.nix_timeout),
    git_timeout: Duration::from_secs(config.git_timeout),
  };
  let mut in_flight = FuturesUnordered::new();
  let mut busy_projects = HashSet::new();
  let mut retry_after = HashMap::new();

  loop {
    let mut finished = Vec::new();
    let now = Instant::now();
    retry_after.retain(|_, deadline| *deadline > now);

    // Keep polling running groups while scheduling queries the database.
    let scheduled = {
      let scheduling = dispatch(&ctx, &mut busy_projects, &retry_after);
      tokio::pin!(scheduling);
      loop {
        tokio::select! {
          scheduled = &mut scheduling => break scheduled,
          Some(done) = in_flight.next() => finished.push(done),
        }
      }
    };

    match scheduled {
      Ok(groups) => {
        in_flight.extend(groups.into_iter().map(|group| run_group(ctx, group)));
      },
      Err(e) if config.strict_errors => return Err(e),
      Err(e) => tracing::error!("Evaluation scheduling failed: {e}"),
    }

    // Wake on NOTIFY, on finished work, or after the poll interval.
    if finished.is_empty() {
      tokio::select! {
        _ = tokio::time::timeout(poll_interval, wakeup.notified()) => {},
        Some(done) = in_flight.next() => finished.push(done),
      }
    }

    for (project, back_off) in finished {
      busy_projects.remove(&project);
      if back_off {
        retry_after.insert(project, Instant::now() + poll_interval);
      }
    }
  }
}

#[derive(Clone, Copy)]
struct EvalContext<'a> {
  pool:           &'a PgPool,
  config:         &'a EvaluatorConfig,
  evaluator_name: &'a str,
  uploader:       Option<&'a crate::drv_upload::DrvUploader>,
  poll_interval:  Duration,
  nix_timeout:    Duration,
  git_timeout:    Duration,
}

enum Work {
  Pending(Box<Evaluation>, ActiveJobset),
  Poll(ActiveJobset),
  Discover(Project),
}

impl Work {
  fn project_name(&self) -> &str {
    match self {
      Self::Pending(_, jobset) | Self::Poll(jobset) => &jobset.project_name,
      Self::Discover(project) => &project.name,
    }
  }
}

/// Grace period past the worst-case evaluation time before a running row is
/// considered orphaned.
const ORPHAN_SWEEP_SLACK_SECS: f64 = 300.0;

/// Requeue evaluations stranded in running state by an evaluator that died
/// after claiming them. No live evaluation can outlast the git plus nix
/// timeouts, so anything older is unowned. Also unwedges the duplicate-poll
/// skip that a stranded row otherwise holds forever.
async fn sweep_orphaned_evaluations(pool: &PgPool, worst_case: Duration) {
  let deadline_secs = worst_case.as_secs_f64() + ORPHAN_SWEEP_SLACK_SECS;
  match repo::evaluations::sweep_orphaned(pool, deadline_secs).await {
    Ok(swept) => {
      for eval in swept {
        tracing::warn!(
          eval_id = %eval.id,
          jobset_id = %eval.jobset_id,
          commit = %eval.commit_hash,
          status = eval.status.as_db_str(),
          "Recovered orphaned evaluation"
        );
      }
    },
    Err(e) => {
      tracing::warn!("Failed to sweep orphaned evaluations: {e}");
    },
  }
}

/// Pick due work for projects that have nothing in flight. Evaluations
/// already running keep going, so a slow one never holds up other projects.
async fn dispatch(
  ctx: &EvalContext<'_>,
  busy_projects: &mut HashSet<String>,
  retry_after: &HashMap<String, Instant>,
) -> misstep::Result<Vec<Vec<Work>>> {
  let pool = ctx.pool;
  sweep_orphaned_evaluations(pool, ctx.git_timeout + ctx.nix_timeout).await;

  let active = repo::jobsets::list_active(pool).await?;
  let active_by_id: HashMap<Uuid, ActiveJobset> =
    active.iter().cloned().map(|j| (j.id, j)).collect();

  fire_due_schedules(pool, &active_by_id).await;

  // Webhooks and /evaluations/trigger insert pending rows with a specific
  // commit_hash (push commit, PR head). Each one is evaluated at exactly
  // that commit, independent of jobset check_interval and the branch tip.
  let pending =
    repo::evaluations::list_pending(pool)
      .await
      .unwrap_or_else(|e| {
        tracing::warn!("Failed to list pending evaluations: {e}");
        Vec::new()
      });

  let mut pending_jobset_ids = HashSet::new();
  let mut work = Vec::new();

  for eval in pending {
    let Some(jobset) = active_by_id.get(&eval.jobset_id) else {
      continue;
    };

    if accepts_pending_evaluation(jobset.trigger_mode, eval.trigger_kind) {
      pending_jobset_ids.insert(eval.jobset_id);
      if !busy_projects.contains(&jobset.project_name) {
        work.push(Work::Pending(Box::new(eval), jobset.clone()));
      }
    } else {
      let msg = "jobset trigger_mode is interval; source/manual pending \
                 evaluations are disabled";
      let res = repo::evaluations::try_claim(
        pool,
        eval.id,
        ctx.evaluator_name,
        EVAL_LEASE_TTL.as_secs_f64(),
        false,
      )
      .await;
      match res {
        Ok(Some(claimed)) => {
          if let Some(tok) = claimed.claim_token
            && let Err(e) = repo::evaluations::finish_running(
              pool,
              claimed.id,
              tok,
              EvaluationStatus::Failed,
              Some(msg),
            )
            .await
          {
            tracing::warn!(eval_id = %eval.id, "Failed to reject pending evaluation: {e}");
          }
        },
        Ok(None) => {},
        Err(e) => {
          tracing::warn!(eval_id = %eval.id, "Failed to reject pending evaluation: {e}");
        },
      }
    }
  }

  // Then git polling for jobsets due by check_interval, excluding any with
  // pending push work (their work is already current).
  let now = Timestamp::now();
  let due = active
    .into_iter()
    .filter(|js| {
      !pending_jobset_ids.contains(&js.id)
        && !busy_projects.contains(&js.project_name)
        && !retry_after.contains_key(&js.project_name)
        && js.last_checked_at.is_none_or(|last| {
          now.duration_since(last).as_secs() >= i64::from(js.check_interval)
        })
    })
    .map(Work::Poll);
  work.extend(due);

  // Clone projects with no active jobsets to discover their in-repo config.
  // This handles the case where a project is declared in the server config
  // without any jobsets and relies solely on .circus.toml to define them.
  match repo::projects::list_without_active_jobsets(pool).await {
    Ok(projects) => {
      work.extend(
        projects
          .into_iter()
          .filter(|project| {
            !busy_projects.contains(&project.name)
              && !retry_after.contains_key(&project.name)
          })
          .map(Work::Discover),
      );
    },
    Err(e) => {
      tracing::warn!("Failed to list projects without active jobsets: {e}");
    },
  }

  let mut groups = Vec::new();
  for group in group_by_project(work, |item| item.project_name()) {
    if busy_projects.len() >= ctx.config.max_concurrent_evals {
      break;
    }
    busy_projects.insert(group[0].project_name().to_owned());
    groups.push(group);
  }

  Ok(groups)
}

/// Run one project's work in order, then return the project so it can be
/// scheduled again, and whether its polling and discovery should wait for
/// the next poll interval.
async fn run_group(ctx: EvalContext<'_>, group: Vec<Work>) -> (String, bool) {
  let project = group[0].project_name().to_owned();
  let mut back_off = false;
  for item in group {
    back_off |= Box::pin(run_work(&ctx, item)).await;
  }
  (project, back_off)
}

/// Returns true when the work failed or found nothing to do, so retrying it
/// on the next wakeup would repeat the same clone.
async fn run_work(ctx: &EvalContext<'_>, item: Work) -> bool {
  match item {
    Work::Pending(eval, jobset) => {
      if let Err(e) = evaluate_pending_eval(ctx, &eval, &jobset).await {
        tracing::error!(
          jobset_id = %jobset.id,
          jobset_name = %jobset.name,
          eval_id = %eval.id,
          commit = %eval.commit_hash,
          "Failed to process pending evaluation: {e}"
        );
        warn_on_disk_pressure(&e.to_string());
      }
      false
    },
    Work::Poll(jobset) => {
      match evaluate_jobset(ctx, &jobset).await {
        Ok(claimed) => !claimed,
        Err(e) => {
          tracing::error!(
            jobset_id = %jobset.id,
            jobset_name = %jobset.name,
            "Failed to evaluate jobset: {e}"
          );
          warn_on_disk_pressure(&e.to_string());
          true
        },
      }
    },
    Work::Discover(project) => {
      discover_project(ctx, &project).await;
      true
    },
  }
}

/// Jobsets of one project share the checkout under `work_dir`, so they
/// must not fetch or check out concurrently.
fn group_by_project<T>(
  items: Vec<T>,
  project_name: impl Fn(&T) -> &str,
) -> Vec<Vec<T>> {
  let mut groups: HashMap<String, Vec<T>> = HashMap::new();
  for item in items {
    groups
      .entry(project_name(&item).to_owned())
      .or_default()
      .push(item);
  }
  groups.into_values().collect()
}

const fn accepts_pending_evaluation(
  trigger_mode: JobsetTriggerMode,
  trigger_kind: EvaluationTriggerKind,
) -> bool {
  trigger_mode.accepts_source_triggers()
    || matches!(
      trigger_kind,
      EvaluationTriggerKind::Interval | EvaluationTriggerKind::Schedule
    )
}

/// Queue a pending `Schedule` evaluation for every due schedule of an active
/// jobset. The pending drain right after picks them up.
async fn fire_due_schedules(
  pool: &PgPool,
  active_by_id: &HashMap<Uuid, ActiveJobset>,
) {
  let due = match repo::jobset_schedules::list_due(pool).await {
    Ok(due) => due,
    Err(e) => {
      tracing::warn!("Failed to list due schedules: {e}");
      return;
    },
  };
  for schedule in due {
    let Some(jobset) = active_by_id.get(&schedule.jobset_id) else {
      continue;
    };
    let next = When::parse(
      &schedule.when_spec,
      &schedule_seed(schedule.jobset_id, &schedule.name),
    )
    .and_then(|when| when.next_after(Timestamp::now()));
    let next = match next {
      Ok(next) => next,
      Err(e) => {
        tracing::warn!(
          jobset = %jobset.name,
          schedule = %schedule.name,
          "Skipping schedule: {e}"
        );
        continue;
      },
    };
    match repo::jobset_schedules::mark_fired(pool, &schedule, next).await {
      Ok(true) => {},
      Ok(false) => continue,
      Err(e) => {
        tracing::warn!(schedule = %schedule.name, "Failed to fire schedule: {e}");
        continue;
      },
    }
    let created = repo::evaluations::create_scheduled(pool, CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    schedule.commit_hash.clone(),
      pr_number:      None,
      pr_head_branch: jobset.branch.clone(),
      pr_base_branch: jobset.branch.clone(),
      pr_action:      Some(format!("schedule:{}", schedule.name)),
    })
    .await;
    if let Err(e) = created {
      tracing::warn!(
        jobset = %jobset.name,
        schedule = %schedule.name,
        "Failed to queue scheduled evaluation: {e}"
      );
    }
  }
}

fn schedule_seed(jobset_id: Uuid, name: &str) -> String {
  format!("{jobset_id}/{name}")
}

/// Replace a jobset's schedules with the ones its default branch declares,
/// keeping the due time of every schedule whose `when` did not change.
async fn sync_schedules(
  pool: &PgPool,
  jobset: &ActiveJobset,
  commit_hash: &str,
  schedules: &BTreeMap<String, serde_json::Value>,
) -> circus_common::error::Result<()> {
  let existing = repo::jobset_schedules::list_for_jobset(pool, jobset.id)
    .await?
    .into_iter()
    .map(|schedule| (schedule.name.clone(), schedule))
    .collect::<HashMap<_, _>>();
  let now = Timestamp::now();
  let mut kept = Vec::new();
  for (name, when_spec) in schedules {
    let next_due_at = match existing.get(name) {
      Some(schedule) if schedule.when_spec == *when_spec => {
        schedule.next_due_at
      },
      _ => {
        match When::parse(when_spec, &schedule_seed(jobset.id, name))
          .and_then(|when| when.next_after(now))
        {
          Ok(next) => next,
          Err(e) => {
            tracing::warn!(
              jobset = %jobset.name,
              schedule = %name,
              "Ignoring herculesCI.onSchedule job: {e}"
            );
            continue;
          },
        }
      },
    };
    repo::jobset_schedules::upsert(
      pool,
      jobset.id,
      name,
      when_spec,
      commit_hash,
      next_due_at,
    )
    .await?;
    kept.push(name.as_str());
  }
  repo::jobset_schedules::delete_except(pool, jobset.id, &kept).await
}

fn normalize_attested_branch(branch: &str) -> &str {
  branch.strip_prefix("refs/heads/").unwrap_or(branch).trim()
}

fn evaluation_allows_declarative_sync(evaluation: &Evaluation) -> bool {
  if evaluation.pr_number.is_some()
    || evaluation.pr_action.is_some()
    || !matches!(
      evaluation.trigger_kind,
      EvaluationTriggerKind::SourceChange | EvaluationTriggerKind::Interval
    )
  {
    return false;
  }

  let Some(head) = evaluation
    .pr_head_branch
    .as_deref()
    .map(normalize_attested_branch)
  else {
    return false;
  };
  let Some(default_branch) = evaluation
    .pr_base_branch
    .as_deref()
    .map(normalize_attested_branch)
  else {
    return false;
  };

  !head.is_empty() && head == default_branch
}

fn warn_on_disk_pressure(msg: &str) {
  let lower = msg.to_lowercase();
  if lower.contains("no space left on device")
    || lower.contains("disk full")
    || lower.contains("enospc")
    || lower.contains("cannot create")
    || lower.contains("sqlite")
  {
    tracing::error!(
      "Evaluation failed due to disk space problems. Please free up space on \
       the server:\n- Run `nix-collect-garbage -d` to clean the Nix store\n- \
       Clear /tmp/circus-evaluator directory\n- Check build logs directory if \
       configured"
    );
  }
}

/// Process a single push-driven pending evaluation by checking out its
/// declared `commit_hash` (which may be a PR head not on any branch tip)
/// and running nix evaluation against it. Idempotent: skips silently if
/// another worker already claimed the row.
///
/// `last_checked_at` is intentionally not touched here. The push path
/// evaluates a specific commit; the branch-tip poll runs against
/// whatever the configured branch points at now. If the push commit was
/// the branch tip the next branch poll is absorbed by the eval-cache
/// check on the inputs hash; if it wasn't, the branch poll still needs
/// to fire on its own cadence.
async fn evaluate_pending_eval(
  ctx: &EvalContext<'_>,
  eval: &Evaluation,
  jobset: &ActiveJobset,
) -> misstep::Result<()> {
  let Some(claimed) = repo::evaluations::try_claim(
    ctx.pool,
    eval.id,
    ctx.evaluator_name,
    EVAL_LEASE_TTL.as_secs_f64(),
    false,
  )
  .await?
  else {
    tracing::debug!(eval_id = %eval.id, "Pending evaluation already claimed, skipping");
    return Ok(());
  };

  with_eval_lease(
    ctx.pool,
    claimed.id,
    claimed.claim_token,
    |claim_token, cancel| {
      async move {
        run_claimed_pending_eval(ctx, &claimed, claim_token, &cancel, jobset)
          .await
      }
    },
  )
  .await?;
  Ok(())
}

async fn run_claimed_pending_eval(
  ctx: &EvalContext<'_>,
  claimed: &Evaluation,
  claim_token: Uuid,
  lease_cancel: &CancellationToken,
  jobset: &ActiveJobset,
) -> misstep::Result<()> {
  let pool = ctx.pool;
  let config = ctx.config;
  let git_timeout = ctx.git_timeout;

  tracing::info!(
      jobset = %jobset.name,
      eval_id = %claimed.id,
      commit = %claimed.commit_hash,
      pr_number = ?claimed.pr_number,
      "Processing pending evaluation"
  );

  log_disk_space(&config.work_dir, &jobset.name);

  let url = jobset.repository_url.clone();
  let work_dir = config.work_dir.clone();
  let project_name = jobset.project_name.clone();
  let target_commit = claimed.commit_hash.clone();
  let pull = claimed
    .pr_head_branch
    .as_deref()
    .and_then(|branch| branch.parse::<BreweryPullRef>().ok());
  let change_ref = claimed
    .pr_head_branch
    .as_deref()
    .and_then(|branch| branch.parse::<ChangeRef>().ok());

  let interrupt = Arc::new(AtomicBool::new(false));
  let task_interrupt = Arc::clone(&interrupt);
  let mut handle = tokio::task::spawn_blocking(move || {
    crate::git::fetch_and_checkout_commit(
      &url,
      &work_dir,
      &project_name,
      &target_commit,
      pull.as_ref(),
      change_ref,
      &task_interrupt,
    )
  });
  let repo_path = tokio::select! {
    () = lease_cancel.cancelled() => {
      interrupt.store(true, Ordering::Relaxed);
      let _ = handle.await;
      tracing::info!(eval_id = %claimed.id, "Evaluation lease lost during checkout");
      return Ok(());
    },
    () = tokio::time::sleep(git_timeout) => {
      interrupt.store(true, Ordering::Relaxed);
      let _ = handle.await;
      return Err(misstep::report!("Git operation timed out after {git_timeout:?}"));
    },
    res = &mut handle => res??,
  };

  if lease_cancel.is_cancelled()
    || repo::evaluations::is_cancelled(pool, claimed.id).await?
  {
    tracing::info!(eval_id = %claimed.id, "Evaluation cancelled during checkout");
    return Ok(());
  }

  let inputs = repo::jobset_inputs::list_for_jobset(pool, jobset.id)
    .await
    .unwrap_or_default();
  let inputs_hash = compute_inputs_hash(&claimed.commit_hash, &inputs);

  if let Err(e) = repo::evaluations::set_inputs_hash(
    pool,
    claimed.id,
    claim_token,
    &inputs_hash,
  )
  .await
  {
    tracing::warn!(eval_id = %claimed.id, "Failed to set inputs hash: {e}");
  }

  if lease_cancel.is_cancelled() {
    return Ok(());
  }

  sync_repo_declarative_config_for_evaluation(
    pool,
    &repo_path,
    jobset.project_id,
    claimed,
  )
  .await;

  let evaluated = run_path_filtered_evaluation(
    ctx,
    jobset,
    claimed,
    claim_token,
    lease_cancel,
    &repo_path,
    &inputs,
  )
  .await?;

  if evaluated
    && !lease_cancel.is_cancelled()
    && jobset.state == JobsetState::OneShot
  {
    tracing::info!(
      jobset = %jobset.name,
      "One-shot evaluation complete, disabling jobset"
    );
    if let Err(e) = repo::jobsets::mark_one_shot_complete(pool, jobset.id).await
    {
      tracing::error!(
        jobset = %jobset.name,
        "Failed to mark one-shot complete: {e}"
      );
    }
  }

  Ok(())
}

fn log_disk_space(work_dir: &std::path::Path, jobset_name: &str) {
  match check_disk_space(work_dir) {
    Ok(info) => {
      if info.is_critical() {
        tracing::error!(
          jobset = jobset_name,
          "Less than 1GB disk space available. {}",
          info.summary()
        );
      } else if info.is_low() {
        tracing::warn!(
          jobset = jobset_name,
          "Less than 5GB disk space available. {}",
          info.summary()
        );
      }
    },
    Err(e) => {
      tracing::warn!(
        jobset = jobset_name,
        "Disk space check failed: {}. Proceeding anyway...",
        e
      );
    },
  }
}

async fn run_path_filtered_evaluation(
  ctx: &EvalContext<'_>,
  jobset: &ActiveJobset,
  eval: &Evaluation,
  claim_token: Uuid,
  lease_cancel: &CancellationToken,
  repo_path: &std::path::Path,
  inputs: &[JobsetInput],
) -> misstep::Result<bool> {
  record_commit_subject(ctx.pool, repo_path, eval, claim_token).await;

  if crate::path_filter::should_evaluate(repo_path, eval, jobset).await {
    return run_nix_and_record_builds(
      ctx,
      jobset,
      eval,
      claim_token,
      lease_cancel,
      repo_path,
      inputs,
    )
    .await;
  }

  if repo::evaluations::discard_filtered_running(ctx.pool, eval.id, claim_token)
    .await?
  {
    tracing::info!(
      eval_id = %eval.id,
      jobset = %jobset.name,
      filters = ?jobset.path_filters,
      "Skipping evaluation because no configured source paths changed"
    );
  }
  Ok(false)
}

async fn record_commit_subject(
  pool: &PgPool,
  repo_path: &std::path::Path,
  eval: &Evaluation,
  claim_token: Uuid,
) {
  let repo_path = repo_path.to_owned();
  let commit = eval.commit_hash.clone();
  let subject = match tokio::task::spawn_blocking(move || {
    crate::git::commit_subject(&repo_path, &commit)
  })
  .await
  {
    Ok(Ok(subject)) => subject,
    Ok(Err(error)) => {
      tracing::warn!(eval_id = %eval.id, "Failed to read commit subject: {error}");
      return;
    },
    Err(error) => {
      tracing::warn!(eval_id = %eval.id, "Commit subject task failed: {error}");
      return;
    },
  };

  if let Err(error) =
    repo::evaluations::set_commit_subject(pool, eval.id, claim_token, &subject)
      .await
  {
    tracing::warn!(eval_id = %eval.id, "Failed to set commit subject: {error}");
  }
}

/// Shared back-half: invoke nix, persist builds, and mark the eval row
/// Completed or Failed. Returns `true` only when the evaluation completed
/// while this evaluator still held the lease.
async fn run_nix_and_record_builds(
  ctx: &EvalContext<'_>,
  jobset: &ActiveJobset,
  eval: &Evaluation,
  claim_token: Uuid,
  lease_cancel: &CancellationToken,
  repo_path: &std::path::Path,
  inputs: &[JobsetInput],
) -> misstep::Result<bool> {
  let pool = ctx.pool;
  let config = ctx.config;
  let max_eval_time = config.max_eval_time.map(Duration::from_secs);
  let nix_timeout = max_eval_time.map_or(ctx.nix_timeout, |limit| {
    let elapsed =
      Duration::try_from(Timestamp::now().duration_since(eval.evaluation_time))
        .unwrap_or_default();
    limit.saturating_sub(elapsed).min(ctx.nix_timeout)
  });
  if max_eval_time.is_some_and(|_| nix_timeout.is_zero()) {
    repo::evaluations::finish_running(
      pool,
      eval.id,
      claim_token,
      EvaluationStatus::TimedOut,
      Some("Evaluation exceeded max_eval_time"),
    )
    .await?;
    return Ok(false);
  }

  let eval_roots = config
    .gc_roots_dir
    .as_deref()
    .map(|root| {
      crate::gc_roots::EvalRoots::create(root, ctx.evaluator_name, eval.id)
    })
    .transpose()
    .context("creating evaluation GC roots directory")?;
  let gc_roots_dir = eval_roots.as_ref().map(crate::gc_roots::EvalRoots::dir);

  let allowed_systems = circus_common::systems::restrict_to_jobset(
    circus_common::systems::resolve_allowed_systems(pool, config).await,
    jobset.systems.as_deref(),
  );
  let eval_stop = lease_cancel.child_token();
  let mut stream = BuildStream::open(
    pool,
    eval.id,
    claim_token,
    eval_stop.clone(),
    MemoryLimit::from(config),
    allowed_systems.as_ref(),
    config.substituters.as_deref(),
    ctx.uploader,
  )
  .await?;

  let helpers_done = eval_stop.child_token();
  let watcher = tokio::spawn(watch_evaluation_cancellation(
    pool.clone(),
    eval.id,
    eval_stop.clone(),
    helpers_done.clone(),
  ));
  let tag = eval
    .pr_action
    .as_deref()
    .and_then(|action| action.strip_prefix("tag:"));
  let git_ref = crate::nix::GitRef {
    branch: eval
      .pr_head_branch
      .as_deref()
      .filter(|_| tag.is_none())
      .map(normalize_attested_branch),
    tag,
    schedule: eval
      .pr_action
      .as_deref()
      .and_then(|action| action.strip_prefix("schedule:")),
  };
  let (progress_tx, progress_rx) = watch::channel(EvalProgress::default());
  let (jobs_tx, jobs_rx) = mpsc::unbounded_channel();
  let (result, (), (), streamed) = tokio::join!(
    async {
      let result = crate::nix::evaluate(
        repo_path,
        &jobset.repository_url,
        &eval.commit_hash,
        git_ref,
        &jobset.nix_expression,
        jobset.flake_mode,
        nix_timeout,
        config,
        inputs,
        &eval_stop,
        &progress_tx,
        &jobs_tx,
        None,
        gc_roots_dir,
      )
      .await;
      drop(jobs_tx);
      helpers_done.cancel();
      result
    },
    watch_branch_history(pool, jobset, eval, config, &eval_stop, &helpers_done),
    record_progress(pool, eval.id, claim_token, progress_rx, &helpers_done),
    stream_builds(&mut stream, jobs_rx, &eval_stop),
  );
  if let Err(error) = watcher.await {
    tracing::warn!(eval_id = %eval.id, "Evaluation cancellation watcher stopped: {error}");
  }

  if !streamed? {
    tracing::info!(eval_id = %eval.id, "Evaluation was cancelled");
    return Ok(false);
  }

  let mut completed = false;
  match result {
    Ok(eval_result) => {
      tracing::info!(
          jobset = %jobset.name,
          count = eval_result.job_count,
          errors = eval_result.error_count,
          "Evaluation discovered jobs"
      );

      if stream.complete().await?.is_none() {
        tracing::info!(eval_id = %eval.id, "Evaluation was cancelled");
        return Ok(false);
      }
      completed = true;

      if let Some(schedules) = &eval_result.schedules
        && evaluation_allows_declarative_sync(eval)
        && let Err(e) =
          sync_schedules(pool, jobset, &eval.commit_hash, schedules).await
      {
        tracing::warn!(jobset = %jobset.name, "Failed to sync schedules: {e}");
      }

      if let Err(error) =
        repo::channels::auto_promote_if_complete(pool, jobset.id, eval.id).await
      {
        tracing::warn!(eval_id = %eval.id, "Failed to auto-promote channels: {error}");
      }
    },
    Err(e) => {
      if lease_cancel.is_cancelled() {
        tracing::info!(eval_id = %eval.id, "Evaluation stopped after lease loss");
        return Ok(false);
      }
      let msg = e.to_string();
      tracing::error!(jobset = %jobset.name, "Evaluation failed: {msg}");
      let status = if max_eval_time.is_some_and(|limit| {
        Duration::try_from(
          Timestamp::now().duration_since(eval.evaluation_time),
        )
        .is_ok_and(|elapsed| elapsed >= limit)
      }) {
        EvaluationStatus::TimedOut
      } else {
        EvaluationStatus::Failed
      };
      repo::evaluations::finish_running(
        pool,
        eval.id,
        claim_token,
        status,
        Some(&msg),
      )
      .await?;
    },
  }

  drop(eval_roots);
  Ok(completed)
}

/// Feed discovered jobs to `stream` in batches until evaluation ends.
///
/// # Returns
///
/// `false` once the evaluation stopped running, after cancelling it.
async fn stream_builds(
  stream: &mut BuildStream<'_>,
  mut jobs: mpsc::UnboundedReceiver<NixJob>,
  cancel: &CancellationToken,
) -> misstep::Result<bool> {
  let mut open = true;
  while open {
    let mut batch = Vec::new();
    if jobs.recv_many(&mut batch, BATCH_MAX_JOBS).await == 0 {
      break;
    }

    let flush_at = Instant::now() + BATCH_WINDOW;
    while batch.len() < BATCH_MIN_JOBS {
      let room = BATCH_MAX_JOBS - batch.len();
      match tokio::time::timeout_at(flush_at, jobs.recv_many(&mut batch, room))
        .await
      {
        Ok(0) => {
          open = false;
          break;
        },
        Ok(_) => {},
        Err(_elapsed) => break,
      }
    }

    if cancel.is_cancelled() {
      return Ok(false);
    }

    match stream.insert(batch).await {
      Ok(Some(_)) => {},
      Ok(None) => {
        cancel.cancel();
        return Ok(false);
      },
      Err(error) => {
        cancel.cancel();
        return Err(error);
      },
    }
  }
  Ok(!cancel.is_cancelled())
}

async fn watch_evaluation_cancellation(
  pool: PgPool,
  evaluation_id: Uuid,
  eval_stop: CancellationToken,
  helpers_done: CancellationToken,
) {
  let mut interval = tokio::time::interval(Duration::from_millis(500));
  loop {
    tokio::select! {
      () = helpers_done.cancelled() => return,
      _ = interval.tick() => match repo::evaluations::is_cancelled(&pool, evaluation_id).await {
        Ok(true) => {
          eval_stop.cancel();
          return;
        },
        Ok(false) => {},
        Err(error) => tracing::warn!(%evaluation_id, "Failed to check evaluation cancellation: {error}"),
      },
    }
  }
}

/// evix reports every attribute, so the database sees at most one progress
/// write per interval.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(2);

async fn record_progress(
  pool: &PgPool,
  evaluation_id: Uuid,
  claim_token: Uuid,
  mut progress: watch::Receiver<EvalProgress>,
  cancel: &CancellationToken,
) {
  if let Err(error) = repo::evaluations::set_progress(
    pool,
    evaluation_id,
    claim_token,
    None,
    None,
  )
  .await
  {
    tracing::warn!(%evaluation_id, "Failed to clear evaluation progress: {error}");
  }

  loop {
    let finished = tokio::select! {
      () = tokio::time::sleep(PROGRESS_INTERVAL) => false,
      () = cancel.cancelled() => true,
    };

    if progress.has_changed().unwrap_or(false) {
      let EvalProgress { done, total } = *progress.borrow_and_update();
      if let Err(error) = repo::evaluations::set_progress(
        pool,
        evaluation_id,
        claim_token,
        i32::try_from(done).ok(),
        i32::try_from(total).ok(),
      )
      .await
      {
        tracing::warn!(%evaluation_id, "Failed to record evaluation progress: {error}");
      }
    }

    if finished {
      return;
    }
  }
}

const REWRITTEN_REASON: &str =
  "commit is no longer in the history of the tracked branch";

/// Cancel a branch evaluation once a force-push drops its commit from the
/// branch, polling at the jobset's own check cadence.
async fn watch_branch_history(
  pool: &PgPool,
  jobset: &ActiveJobset,
  eval: &Evaluation,
  config: &EvaluatorConfig,
  eval_stop: &CancellationToken,
  helpers_done: &CancellationToken,
) {
  let Some(branch) = eval
    .source_scope
    .as_deref()
    .and_then(|scope| scope.strip_prefix("branch:"))
  else {
    return;
  };
  let branch = (branch != "HEAD").then(|| branch.to_owned());
  let interval = Duration::from_secs(
    u64::try_from(jobset.check_interval)
      .unwrap_or_default()
      .max(config.poll_interval),
  );
  let git_timeout = Duration::from_secs(config.git_timeout);

  loop {
    tokio::select! {
      () = helpers_done.cancelled() => return,
      () = tokio::time::sleep(interval) => {},
    }

    let url = jobset.repository_url.clone();
    let work_dir = config.work_dir.clone();
    let project_name = jobset.project_name.clone();
    let branch = branch.clone();
    let commit = eval.commit_hash.clone();
    let interrupt = Arc::new(AtomicBool::new(false));
    let mut task = tokio::task::spawn_blocking({
      let interrupt = Arc::clone(&interrupt);
      move || {
        crate::git::source_contains_commit(
          &url,
          &work_dir,
          &project_name,
          branch.as_deref(),
          &commit,
          &interrupt,
        )
      }
    });
    let finished = tokio::select! {
      result = &mut task => Some(result),
      () = helpers_done.cancelled() => None,
      () = tokio::time::sleep(git_timeout) => None,
    };
    let Some(check) = finished else {
      // The next git operation on this project must not overlap the fetch.
      interrupt.store(true, Ordering::Relaxed);
      if let Err(error) = task.await {
        tracing::warn!(eval_id = %eval.id, "Branch history check panicked: {error}");
      }
      if helpers_done.is_cancelled() {
        return;
      }
      tracing::warn!(eval_id = %eval.id, "Branch history check timed out after {git_timeout:?}");
      continue;
    };

    match check {
      Ok(Ok(true)) => {},
      Ok(Ok(false)) => {
        tracing::info!(
          eval_id = %eval.id,
          commit = %eval.commit_hash,
          "Cancelling evaluation of a commit removed from its branch"
        );
        match repo::evaluations::cancel_with_builds(
          pool,
          eval.id,
          REWRITTEN_REASON,
        )
        .await
        {
          Ok(()) => {
            eval_stop.cancel();
            return;
          },
          Err(error) => {
            tracing::warn!(eval_id = %eval.id, "Failed to cancel rewritten evaluation: {error}");
          },
        }
      },
      Ok(Err(error)) => {
        tracing::warn!(eval_id = %eval.id, "Failed to check branch history: {error}");
      },
      Err(error) => {
        tracing::warn!(eval_id = %eval.id, "Branch history check panicked: {error}");
      },
    }
  }
}

/// Cancel unfinished work in `source_scope` whose commit a force-push removed
/// from the history of `tip`.
async fn cancel_rewritten_evaluations(
  pool: &PgPool,
  jobset_id: Uuid,
  source_scope: &str,
  repo_path: &std::path::Path,
  tip: &str,
) {
  let candidates = match repo::evaluations::list_unfinished_source(
    pool,
    jobset_id,
    source_scope,
  )
  .await
  {
    Ok(candidates) => candidates,
    Err(error) => {
      tracing::warn!(%jobset_id, "Failed to list unfinished evaluations: {error}");
      return;
    },
  };
  if candidates.is_empty() {
    return;
  }

  let repo_path = repo_path.to_path_buf();
  let tip = tip.to_owned();
  let rewritten = tokio::task::spawn_blocking(move || {
    candidates
      .into_iter()
      .filter(|eval| {
        match crate::git::history_contains(&repo_path, &tip, &eval.commit_hash)
        {
          Ok(contained) => !contained,
          Err(error) => {
            tracing::warn!(eval_id = %eval.id, "Failed to check branch history: {error}");
            false
          },
        }
      })
      .collect::<Vec<_>>()
  })
  .await;
  let rewritten = match rewritten {
    Ok(rewritten) => rewritten,
    Err(error) => {
      tracing::warn!(%jobset_id, "Branch history check panicked: {error}");
      return;
    },
  };

  for eval in rewritten {
    tracing::info!(
      eval_id = %eval.id,
      commit = %eval.commit_hash,
      "Cancelling work for a commit removed from its branch"
    );
    if let Err(error) =
      repo::evaluations::cancel_with_builds(pool, eval.id, REWRITTEN_REASON)
        .await
    {
      tracing::warn!(eval_id = %eval.id, "Failed to cancel rewritten evaluation: {error}");
    }
  }
}

fn start_interval_poll_keepalive(
  pool: &PgPool,
  jobset: &ActiveJobset,
) -> Option<AbortOnDropHandle<()>> {
  (jobset.trigger_mode == JobsetTriggerMode::Interval).then(|| {
    let (pool, jobset_id) = (pool.clone(), jobset.id);
    let check_ms = u64::try_from(jobset.check_interval)
      .unwrap_or(60)
      .saturating_mul(1000);
    let step = Duration::from_millis((check_ms / 2).max(500));
    AbortOnDropHandle::new(tokio::spawn(async move {
      let mut ticker = tokio::time::interval(step);
      ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
      ticker.tick().await;
      loop {
        ticker.tick().await;
        let _ = repo::jobsets::update_last_checked(&pool, jobset_id).await;
      }
    }))
  })
}

async fn evaluate_matching_refs(
  ctx: &EvalContext<'_>,
  jobset: &ActiveJobset,
) -> misstep::Result<()> {
  let pool = ctx.pool;
  let config = ctx.config;
  let git_timeout = ctx.git_timeout;
  let branch_pattern = jobset.branch_pattern.clone();
  let tag_pattern = jobset.tag_pattern.clone();
  let discover_url = jobset.repository_url.clone();
  let discover_work_dir = config.work_dir.clone();
  let discover_project_name = jobset.project_name.clone();
  let poll_keepalive = start_interval_poll_keepalive(pool, jobset);
  let refs_res = tokio::time::timeout(
    git_timeout,
    tokio::task::spawn_blocking(move || {
      crate::git::list_matching_refs(
        &discover_url,
        &discover_work_dir,
        &discover_project_name,
        branch_pattern.as_deref(),
        tag_pattern.as_deref(),
      )
    }),
  )
  .await;
  drop(poll_keepalive);
  let mut refs = refs_res.map_err(|_| {
    misstep::report!("Git operation timed out after {git_timeout:?}")
  })???;

  if jobset.only_build_latest {
    crate::git::retain_newest_tag(&mut refs);
  }

  tracing::info!(
    jobset = %jobset.name,
    refs = refs.len(),
    "Discovered matching repository refs"
  );

  for git_ref in refs {
    let create_eval = CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    git_ref.commit_hash.clone(),
      pr_number:      None,
      pr_head_branch: match git_ref.kind {
        crate::git::RefKind::Branch => Some(git_ref.name.clone()),
        crate::git::RefKind::Tag => None,
      },
      pr_base_branch: jobset.branch.clone(),
      pr_action:      match git_ref.kind {
        crate::git::RefKind::Branch => None,
        crate::git::RefKind::Tag => Some(format!("tag:{}", git_ref.name)),
      },
    };
    let source_scope = match git_ref.kind {
      crate::git::RefKind::Branch => format!("branch:{}", git_ref.name),
      crate::git::RefKind::Tag => "tags".to_string(),
    };
    if git_ref.kind == crate::git::RefKind::Branch {
      cancel_rewritten_evaluations(
        pool,
        jobset.id,
        &source_scope,
        &config.work_dir.join(&jobset.project_name),
        &git_ref.commit_hash,
      )
      .await;
    }

    match repo::evaluations::enqueue_source(
      pool,
      create_eval,
      &source_scope,
      repo::evaluations::SourceOrder::Unchecked,
    )
    .await
    {
      Ok(eval) => {
        evaluate_pending_eval(ctx, &eval, jobset).await?;
      },
      Err(CiError::Conflict(_)) => {
        tracing::debug!(
          jobset = %jobset.name,
          commit = %git_ref.commit_hash,
          "Evaluation already exists for matched ref"
        );
      },
      Err(e) => return Err(misstep::report!(e)),
    }
  }

  repo::jobsets::update_last_checked(pool, jobset.id).await?;
  Ok(())
}

fn single_ref_scope(jobset: &ActiveJobset) -> String {
  format!("branch:{}", jobset.branch.as_deref().unwrap_or("HEAD"))
}

async fn create_or_claim_evaluation(
  ctx: &EvalContext<'_>,
  jobset: &ActiveJobset,
  commit_hash: &str,
  create_eval: CreateEvaluation,
) -> misstep::Result<Option<Evaluation>> {
  let pool = ctx.pool;
  let lease_secs = EVAL_LEASE_TTL.as_secs_f64();
  let result = if jobset.trigger_mode == JobsetTriggerMode::Interval {
    repo::evaluations::create_interval(
      pool,
      create_eval,
      ctx.evaluator_name,
      lease_secs,
    )
    .await
  } else {
    repo::evaluations::create_running_source_change(
      pool,
      create_eval,
      &single_ref_scope(jobset),
      ctx.evaluator_name,
      lease_secs,
    )
    .await
  };

  match result {
    Ok(eval) => Ok(Some(eval)),
    Err(CiError::Conflict(_)) => {
      tracing::info!(
        jobset = %jobset.name,
        commit = commit_hash,
        "Evaluation already exists (conflict), fetching existing record"
      );
      let existing = repo::evaluations::get_by_jobset_and_commit(
        pool,
        jobset.id,
        commit_hash,
      )
      .await?
      .ok_or_else(|| {
        misstep::report!(
          "Evaluation conflict but not found: {}/{}",
          jobset.id,
          commit_hash
        )
      })?;

      match claim_existing(pool, existing, ctx.evaluator_name, lease_secs)
        .await?
      {
        ExistingEvaluationClaim::Claimed(eval) => Ok(Some(*eval)),
        ExistingEvaluationClaim::Completed { build_count } => {
          info!(
            "Evaluation already completed with {} builds, skipping nix \
             evaluation jobset={} commit={}",
            build_count, jobset.name, commit_hash
          );
          if let Err(e) =
            repo::jobsets::update_last_checked(pool, jobset.id).await
          {
            tracing::warn!(
              jobset = %jobset.name,
              "Failed to update last_checked_at: {e}"
            );
          }
          Ok(None)
        },
        ExistingEvaluationClaim::Running => {
          tracing::info!(
            jobset = %jobset.name,
            commit = commit_hash,
            "Evaluation is already running, skipping duplicate poll"
          );
          if let Err(e) =
            repo::jobsets::update_last_checked(pool, jobset.id).await
          {
            tracing::warn!(jobset = %jobset.name, "Failed to update last_checked_at: {e}");
          }
          Ok(None)
        },
        ExistingEvaluationClaim::Cancelled => {
          tracing::info!(
            jobset = %jobset.name,
            commit = commit_hash,
            "Evaluation was cancelled, skipping duplicate poll"
          );
          if let Err(e) =
            repo::jobsets::update_last_checked(pool, jobset.id).await
          {
            tracing::warn!(jobset = %jobset.name, "Failed to update last_checked_at: {e}");
          }
          Ok(None)
        },
      }
    },
    Err(e) => {
      Err(misstep::report!(e)).with_context(|| {
        format!("failed to create evaluation for jobset {}", jobset.name)
      })
    },
  }
}

async fn evaluate_single_ref(
  ctx: &EvalContext<'_>,
  jobset: &ActiveJobset,
) -> misstep::Result<()> {
  let pool = ctx.pool;
  let config = ctx.config;
  let git_timeout = ctx.git_timeout;
  let url = jobset.repository_url.clone();
  let work_dir = config.work_dir.clone();
  let project_name = jobset.project_name.clone();
  let branch = jobset.branch.clone();
  let poll_keepalive = start_interval_poll_keepalive(pool, jobset);
  let fetch_res = tokio::time::timeout(
    git_timeout,
    tokio::task::spawn_blocking(move || {
      crate::git::clone_or_fetch(
        &url,
        &work_dir,
        &project_name,
        branch.as_deref(),
      )
    }),
  )
  .await;
  drop(poll_keepalive);
  let (repo_path, commit_hash) = fetch_res.map_err(|_| {
    misstep::report!("Git operation timed out after {git_timeout:?}")
  })???;

  if jobset.trigger_mode != JobsetTriggerMode::Interval
    && !crate::git::pins_revision(&jobset.repository_url)
  {
    cancel_rewritten_evaluations(
      pool,
      jobset.id,
      &single_ref_scope(jobset),
      &repo_path,
      &commit_hash,
    )
    .await;
  }

  let inputs = repo::jobset_inputs::list_for_jobset(pool, jobset.id)
    .await
    .unwrap_or_default();
  let inputs_hash = compute_inputs_hash(&commit_hash, &inputs);

  if jobset.trigger_mode == JobsetTriggerMode::SourceChange
    && let Ok(Some(cached)) =
      repo::evaluations::get_by_inputs_hash(pool, jobset.id, &inputs_hash).await
  {
    tracing::debug!(
      jobset = %jobset.name,
      commit = %commit_hash,
      cached_eval = %cached.id,
      "Inputs unchanged (hash: {}), skipping evaluation",
      &inputs_hash[..16],
    );
    repo::jobsets::update_last_checked(pool, jobset.id).await?;
    return Ok(());
  }

  tracing::info!(
    jobset = %jobset.name,
    commit = %commit_hash,
    "Starting evaluation"
  );
  let Some(eval) =
    create_or_claim_evaluation(ctx, jobset, &commit_hash, CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    commit_hash.clone(),
      pr_number:      None,
      pr_head_branch: jobset.branch.clone(),
      pr_base_branch: jobset.branch.clone(),
      pr_action:      None,
    })
    .await?
  else {
    return Ok(());
  };

  let (evaluated, cancelled) = with_eval_lease(
    pool,
    eval.id,
    eval.claim_token,
    |claim_token, cancel| async move {
      if let Err(e) = repo::evaluations::set_inputs_hash(
        pool,
        eval.id,
        claim_token,
        &inputs_hash,
      )
      .await
      {
        tracing::warn!(eval_id = %eval.id, "Failed to set evaluation inputs hash: {e}");
      }
      if cancel.is_cancelled() {
        return Ok(false);
      }
      sync_repo_declarative_config_for_evaluation(
        pool,
        &repo_path,
        jobset.project_id,
        &eval,
      )
      .await;
      run_path_filtered_evaluation(
        ctx,
        jobset,
        &eval,
        claim_token,
        &cancel,
        &repo_path,
        &inputs,
      )
      .await
    },
  )
  .await?;

  if !cancelled
    && let Err(e) = repo::jobsets::update_last_checked(pool, jobset.id).await
  {
    tracing::warn!(jobset = %jobset.name, "Failed to update last_checked_at: {e}");
  }

  if evaluated && !cancelled && jobset.state == JobsetState::OneShot {
    tracing::info!(
      jobset = %jobset.name,
      "One-shot evaluation complete, disabling jobset"
    );
    if let Err(e) = repo::jobsets::mark_one_shot_complete(pool, jobset.id).await
    {
      tracing::error!(jobset = %jobset.name, "Failed to mark one-shot complete: {e}");
    }
  }

  Ok(())
}

async fn evaluate_jobset(
  ctx: &EvalContext<'_>,
  jobset: &circus_common::models::ActiveJobset,
) -> misstep::Result<bool> {
  if !repo::jobsets::try_claim_poll(ctx.pool, jobset.id).await? {
    tracing::debug!(
      jobset = %jobset.name,
      "Skipping poll because another evaluator claimed it or interval work is unfinished"
    );
    return Ok(false);
  }

  tracing::info!(
      jobset = %jobset.name,
      project = %jobset.project_name,
      "Starting evaluation cycle"
  );

  log_disk_space(&ctx.config.work_dir, &jobset.name);

  if jobset.branch_pattern.is_some() || jobset.tag_pattern.is_some() {
    Box::pin(evaluate_matching_refs(ctx, jobset)).await?;
  } else {
    Box::pin(evaluate_single_ref(ctx, jobset)).await?;
  }
  Ok(true)
}

#[derive(serde::Deserialize)]
struct RepoConfig {
  #[serde(default)]
  jobsets: Vec<DeclarativeJobset>,
}

fn read_repo_config(
  repo_path: &std::path::Path,
  url: &str,
) -> misstep::Result<Option<RepoConfig>> {
  let Some(content) = crate::git::read_repo_config(url, repo_path)? else {
    return Ok(None);
  };

  Ok(Some(toml::from_str(&content)?))
}

/// Synchronize jobsets declared in a repository-local Circus configuration.
async fn sync_repo_declarative_config(
  pool: &PgPool,
  repo_path: &std::path::Path,
  project_id: Uuid,
) {
  let project = match repo::projects::get(pool, project_id).await {
    Ok(project) => project,
    Err(error) => {
      tracing::warn!(%project_id, "Failed to determine project ownership: {error}");
      return;
    },
  };

  if project.managed_declaratively {
    return;
  }

  let config = match read_repo_config(repo_path, &project.repository_url) {
    Ok(Some(config)) => config,
    Ok(None) => return,
    Err(error) => {
      tracing::warn!(%project_id, "Failed to read approved repository configuration: {error}");
      return;
    },
  };

  for js in &config.jobsets {
    let parsed = js
      .state
      .as_deref()
      .map(str::parse::<JobsetState>)
      .transpose()
      .and_then(|state| {
        js.trigger_mode
          .as_deref()
          .map(str::parse::<JobsetTriggerMode>)
          .transpose()
          .map(|trigger_mode| (state, trigger_mode))
      });
    let (state, trigger_mode) = match parsed {
      Ok(parsed) => parsed,
      Err(error) => {
        tracing::warn!(jobset = %js.name, "Skipping repo config jobset: {error}");
        continue;
      },
    };

    let input = CreateJobset {
      project_id,
      name: js.name.clone(),
      nix_expression: js.nix_expression.clone(),
      enabled: Some(js.enabled),
      flake_mode: Some(js.flake_mode),
      check_interval: Some(js.check_interval),
      trigger_mode,
      branch: js.branch.clone(),
      branch_pattern: js.branch_pattern.clone(),
      tag_pattern: js.tag_pattern.clone(),
      scheduling_shares: Some(js.scheduling_shares),
      state,
      keep_nr: js.keep_nr,
      systems: js.systems.clone(),
      only_build_latest: Some(js.only_build_latest),
      path_filters: Some(js.path_filters.clone()),
      build_timeout: js.build_timeout,
    };

    match repo::jobsets::upsert(pool, input).await {
      Ok(jobset) => {
        if !js.inputs.is_empty()
          && let Err(e) =
            repo::jobset_inputs::sync_for_jobset(pool, jobset.id, &js.inputs)
              .await
        {
          tracing::warn!(
            jobset = %jobset.name,
            "Failed to sync inputs from repo config: {e}"
          );
        }
        tracing::debug!(
          jobset = %js.name,
          "Synced jobset from repo config"
        );
      },
      Err(e) => {
        tracing::warn!(
          jobset = %js.name,
          "Failed to upsert jobset from repo config: {e}"
        );
      },
    }
  }
}

async fn sync_repo_declarative_config_for_evaluation(
  pool: &PgPool,
  repo_path: &std::path::Path,
  project_id: Uuid,
  evaluation: &Evaluation,
) {
  if !evaluation_allows_declarative_sync(evaluation) {
    tracing::info!(
      evaluation_id = %evaluation.id,
      trigger_kind = ?evaluation.trigger_kind,
      pr_number = ?evaluation.pr_number,
      "Skipping in-repository config from an unattested evaluation"
    );
    return;
  }
  sync_repo_declarative_config(pool, repo_path, project_id).await;
}

/// Clone a project that has no active jobsets and look for a `.circus.toml`.
///
/// This handles the bootstrap case where a project is declared in the server
/// config without any jobsets, relying entirely on the in-repo config to define
/// them. Without this pass the repo would never be cloned and the in-repo
/// config would never be discovered.
async fn discover_project(ctx: &EvalContext<'_>, project: &Project) {
  let pool = ctx.pool;
  let config = ctx.config;
  let git_timeout = ctx.git_timeout;
  match repo::projects::try_claim_discovery(
    pool,
    project.id,
    ctx.poll_interval.as_secs_f64(),
  )
  .await
  {
    Ok(true) => {},
    Ok(false) => {
      tracing::debug!(
        project = %project.name,
        "Project discovery already claimed recently, skipping"
      );
      return;
    },
    Err(e) => {
      tracing::warn!(
        project = %project.name,
        "Failed to claim project discovery: {e}"
      );
      return;
    },
  }
  let url = project.repository_url.clone();
  let work_dir = config.work_dir.clone();
  let project_name = project.name.clone();

  let clone_result = tokio::time::timeout(
    git_timeout,
    tokio::task::spawn_blocking(move || {
      crate::git::clone_or_fetch(&url, &work_dir, &project_name, None)
    }),
  )
  .await;

  let repo_path = match clone_result {
    Ok(Ok(Ok((path, _commit)))) => path,
    Ok(Ok(Err(e))) => {
      tracing::warn!(
        project = %project.name,
        "Failed to clone for discovery: {e}"
      );
      return;
    },
    Ok(Err(e)) => {
      tracing::warn!(
        project = %project.name,
        "Spawn error during discovery clone: {e}"
      );
      return;
    },
    Err(_) => {
      tracing::warn!(
        project = %project.name,
        "Git clone timed out during discovery"
      );
      return;
    },
  };

  sync_repo_declarative_config(pool, &repo_path, project.id).await;
}

#[cfg(test)]
mod tests {
  use circus_common::models::{
    Evaluation,
    EvaluationStatus,
    EvaluationTriggerKind,
    JobsetTriggerMode,
  };
  use jiff::Timestamp;
  use uuid::Uuid;

  use super::{accepts_pending_evaluation, evaluation_allows_declarative_sync};
  use crate::git::{DiscoveredRef, RefKind, retain_newest_tag};

  fn evaluation(trigger_kind: EvaluationTriggerKind) -> Evaluation {
    Evaluation {
      id: Uuid::new_v4(),
      jobset_id: Uuid::new_v4(),
      commit_hash: "a".repeat(40),
      evaluation_time: Timestamp::now(),
      status: EvaluationStatus::Running,
      error_message: None,
      inputs_hash: None,
      trigger_kind,
      hidden: false,
      pr_number: None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action: None,
      source_scope: None,
      source_base_commit: None,
      superseded_by: None,
      started_at: None,
      finished_at: None,
      commit_subject: None,
      attrs_done: None,
      attrs_total: None,
      claim_token: None,
      claimed_by: None,
      lease_expires_at: None,
    }
  }

  #[test]
  fn interval_restarts_are_accepted_by_pending_queue() {
    assert!(accepts_pending_evaluation(
      JobsetTriggerMode::Interval,
      EvaluationTriggerKind::Interval,
    ));
    assert!(!accepts_pending_evaluation(
      JobsetTriggerMode::Interval,
      EvaluationTriggerKind::Manual,
    ));
  }

  #[test]
  fn latest_only_keeps_each_branch_and_the_newest_tag() {
    let mut refs = vec![
      DiscoveredRef {
        kind:        RefKind::Tag,
        name:        "v1".into(),
        commit_hash: "old".into(),
        ref_time:    1,
      },
      DiscoveredRef {
        kind:        RefKind::Branch,
        name:        "main".into(),
        commit_hash: "main".into(),
        ref_time:    1,
      },
      DiscoveredRef {
        kind:        RefKind::Tag,
        name:        "v2".into(),
        commit_hash: "new".into(),
        ref_time:    2,
      },
    ];

    retain_newest_tag(&mut refs);

    assert_eq!(refs.len(), 2);
    assert!(refs.iter().any(|git_ref| git_ref.name == "main"));
    assert!(refs.iter().any(|git_ref| git_ref.name == "v2"));
  }

  #[test]
  fn manual_and_pr_checkouts_cannot_mutate_declarative_ref_policy() {
    let mut manual = evaluation(EvaluationTriggerKind::Manual);
    manual.pr_head_branch = Some("main".into());
    manual.pr_base_branch = Some("main".into());
    assert!(!evaluation_allows_declarative_sync(&manual));

    let mut pr = evaluation(EvaluationTriggerKind::SourceChange);
    pr.pr_number = Some(42);
    pr.pr_head_branch = Some("attacker-controlled".into());
    pr.pr_base_branch = Some("main".into());
    assert!(!evaluation_allows_declarative_sync(&pr));

    let mut trusted_branch = evaluation(EvaluationTriggerKind::SourceChange);
    trusted_branch.pr_head_branch = Some("refs/heads/main".into());
    trusted_branch.pr_base_branch = Some("main".into());
    assert!(evaluation_allows_declarative_sync(&trusted_branch));

    let mut matched_branch = evaluation(EvaluationTriggerKind::SourceChange);
    matched_branch.pr_head_branch = Some("release-2026".into());
    matched_branch.pr_base_branch = Some("main".into());
    assert!(!evaluation_allows_declarative_sync(&matched_branch));

    let mut trusted_tag = evaluation(EvaluationTriggerKind::Interval);
    trusted_tag.pr_action = Some("tag:v1.2.3".into());
    assert!(!evaluation_allows_declarative_sync(&trusted_tag));

    assert!(!evaluation_allows_declarative_sync(&evaluation(
      EvaluationTriggerKind::SourceChange,
    )));
  }
}
