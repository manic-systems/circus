//! Integration tests for repository CRUD operations.
//! Requires `TEST_DATABASE_URL` to be set to a `PostgreSQL` connection string.
#![expect(
  clippy::unwrap_used,
  clippy::expect_used,
  clippy::print_stdout,
  reason = "Fine in tests"
)]

use std::{
  collections::{BTreeMap, HashSet},
  path::PathBuf,
  time::Duration,
};

use circus_common::{
  ForgeType,
  GlobalRole,
  InputType,
  NotificationType,
  ProjectRole,
  models::*,
  repo,
};
use circus_config::{
  DeclarativeChannel,
  DeclarativeConfig,
  DeclarativeJobsetInput,
  DeclarativeNotification,
  DeclarativeProjectMember,
  DeclarativeWebhook,
};
use uuid::Uuid;

static REPO_TEST_LOCK: tokio::sync::Mutex<()> =
  tokio::sync::Mutex::const_new(());

struct TestPool {
  pool:   circus_common::PgPool,
  _guard: tokio::sync::MutexGuard<'static, ()>,
}

impl std::ops::Deref for TestPool {
  type Target = circus_common::PgPool;

  fn deref(&self) -> &Self::Target {
    &self.pool
  }
}

async fn get_pool() -> Option<TestPool> {
  get_pool_with_size(5).await
}

async fn get_pool_with_size(max_size: usize) -> Option<TestPool> {
  let guard = REPO_TEST_LOCK.lock().await;
  let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
    println!("Skipping repo test: TEST_DATABASE_URL not set");
    return None;
  };
  let url = per_process_database_url(&url)?;

  // Run migrations
  circus_migrations::run_migrations(&url).await.ok()?;

  Some(TestPool {
    pool:   circus_common::db::build_pool(&url, max_size).ok()?,
    _guard: guard,
  })
}

fn per_process_database_url(url: &str) -> Option<String> {
  let mut parsed = url::Url::parse(url).ok()?;
  let dbname = parsed.path().trim_start_matches('/').to_owned();
  parsed.set_path(&format!("/{dbname}_p{}", std::process::id()));
  Some(parsed.to_string())
}

/// Helper: create a project with a unique name.
async fn create_test_project(
  pool: &circus_common::PgPool,
  prefix: &str,
) -> Project {
  repo::projects::create(pool, CreateProject {
    name:            format!("{prefix}-{}", uuid::Uuid::new_v4()),
    description:     Some("Test project".to_string()),
    repository_url:  "https://github.com/test/repo".to_string(),
    cache_enabled:   true,
    cache_url:       None,
    cache_upstreams: BinaryCacheUpstreams::default(),
  })
  .await
  .expect("create project")
}

/// Helper: create a jobset for a project.
async fn create_test_jobset(
  pool: &circus_common::PgPool,
  project_id: uuid::Uuid,
) -> Jobset {
  repo::jobsets::create(pool, CreateJobset {
    project_id,
    name: format!("default-{}", uuid::Uuid::new_v4()),
    nix_expression: "packages".to_string(),
    enabled: Some(true),
    flake_mode: None,
    check_interval: None,
    trigger_mode: None,
    branch: None,
    branch_pattern: None,
    tag_pattern: None,
    scheduling_shares: None,
    state: None,
    keep_nr: None,
    systems: None,
    only_build_latest: None,
    path_filters: None,
    build_timeout: None,
  })
  .await
  .expect("create jobset")
}

async fn enable_latest_only(
  pool: &circus_common::PgPool,
  jobset_id: uuid::Uuid,
) -> Jobset {
  repo::jobsets::update(pool, jobset_id, UpdateJobset {
    only_build_latest: Some(true),
    path_filters: None,
    ..Default::default()
  })
  .await
  .expect("enable latest-only")
}

/// Helper: create an evaluation for a jobset.
async fn create_test_eval(
  pool: &circus_common::PgPool,
  jobset_id: uuid::Uuid,
) -> Evaluation {
  repo::evaluations::create(pool, CreateEvaluation {
    jobset_id,
    commit_hash: format!("abc123{}", uuid::Uuid::new_v4().simple()),
    pr_number: None,
    pr_head_branch: None,
    pr_base_branch: None,
    pr_action: None,
  })
  .await
  .expect("create evaluation")
}

async fn enqueue_test_source(
  pool: &circus_common::PgPool,
  jobset_id: uuid::Uuid,
  source_scope: &str,
) -> Evaluation {
  repo::evaluations::enqueue_source(
    pool,
    source_evaluation(jobset_id),
    source_scope,
    repo::evaluations::SourceOrder::Unchecked,
  )
  .await
  .expect("enqueue source evaluation")
}

fn source_evaluation(jobset_id: uuid::Uuid) -> CreateEvaluation {
  CreateEvaluation {
    jobset_id,
    commit_hash: format!("source{}", uuid::Uuid::new_v4().simple()),
    pr_number: None,
    pr_head_branch: None,
    pr_base_branch: None,
    pr_action: None,
  }
}

/// Helper: create a build for an evaluation.
async fn create_test_build(
  pool: &circus_common::PgPool,
  eval_id: uuid::Uuid,
  job_name: &str,
  drv_path: &str,
  system: Option<&str>,
) -> Build {
  repo::builds::create(pool, CreateBuild {
    evaluation_id: eval_id,
    job_name: job_name.to_string(),
    drv_path: drv_path.to_string(),
    system: system.map(std::string::ToString::to_string),
    ..Default::default()
  })
  .await
  .expect("create build")
}

async fn create_test_effect(
  pool: &circus_common::PgPool,
  eval_id: uuid::Uuid,
  job_name: &str,
) -> Build {
  repo::builds::create(pool, CreateBuild {
    evaluation_id: eval_id,
    job_name: job_name.to_owned(),
    drv_path: format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple()),
    system: Some("x86_64-linux".to_owned()),
    kind: BuildKind::Effect,
    ..Default::default()
  })
  .await
  .expect("create effect")
}

async fn create_test_agent(pool: &circus_common::PgPool) -> Uuid {
  let machine_id = Uuid::new_v4();
  let name = format!("effect-agent-{machine_id}");
  let systems = vec!["x86_64-linux".to_owned()];
  repo::builder_sessions::register(
    pool,
    repo::builder_sessions::RegisterSession {
      machine_id,
      name: &name,
      hostname: "effect-agent.test",
      systems: &systems,
      supported_features: &[],
      mandatory_features: &[],
      speed_factor: 1.0,
      cpu_count: 1,
      max_jobs: 1,
      proto_version: "test",
      ephemeral: false,
      auth_kind: "token",
    },
  )
  .await
  .expect("register test effect agent");
  machine_id
}

/// `list_pending` as seen by a runner host that builds `x86_64-linux`.
async fn list_pending_x86(
  pool: &circus_common::PgPool,
  limit: i64,
  schedulable_capacity: i32,
) -> Vec<Build> {
  let systems = ["x86_64-linux".to_owned()];
  let venue = repo::builds::BuildVenue {
    systems:            &systems,
    supported_features: &[],
    mandatory_features: &[],
    runs_systemless:    true,
  };
  repo::builds::list_pending(pool, &[venue], None, limit, schedulable_capacity)
    .await
    .expect("list pending")
}

#[tokio::test]
async fn composite_operations_work_with_one_pool_connection() {
  let Some(pool) = get_pool_with_size(1).await else {
    return;
  };

  let (project_id, user_id, oauth_user_id) =
    tokio::time::timeout(Duration::from_secs(10), async {
      let project = create_test_project(&pool, "single-connection").await;
      let jobset = create_test_jobset(&pool, project.id).await;
      let evaluation = create_test_eval(&pool, jobset.id).await;

      repo::jobset_inputs::sync_for_jobset(&pool, jobset.id, &[
        DeclarativeJobsetInput {
          name:       "message".to_string(),
          input_type: InputType::String,
          value:      "hello".to_string(),
          revision:   None,
        },
      ])
      .await?;

      repo::channels::sync_for_project(
        &pool,
        project.id,
        &[DeclarativeChannel {
          name:        "latest".to_string(),
          jobset_name: jobset.name.clone(),
        }],
        |name| (name == jobset.name).then_some(jobset.id),
      )
      .await?;

      repo::notification_configs::sync_for_project(&pool, project.id, &[
        DeclarativeNotification {
          notification_type: NotificationType::Email,
          config:            serde_json::json!({}),
          enabled:           true,
        },
      ])
      .await?;

      repo::webhook_configs::sync_for_project(
        &pool,
        project.id,
        &[DeclarativeWebhook {
          forge_type:  ForgeType::Github,
          secret:      None,
          secret_file: None,
          enabled:     true,
        }],
        |_| None,
        None,
      )
      .await?;

      let username =
        format!("single-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
      let user = repo::users::create(
        &pool,
        &CreateUser {
          username:  username.clone(),
          email:     format!("{username}@example.com"),
          full_name: None,
          password:  "Secure_password_123".to_string(),
          role:      Some(GlobalRole::ReadOnly),
        },
        None,
      )
      .await?;
      repo::project_members::sync_for_project(
        &pool,
        project.id,
        &[DeclarativeProjectMember {
          username: username.clone(),
          role:     ProjectRole::Member,
        }],
        |candidate| (candidate == username).then_some(user.id),
      )
      .await?;

      let provider_id =
        uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
      let oauth = repo::users::upsert_oauth_user(
        &pool,
        "oauth",
        Some(&format!("oauth-{provider_id}@example.com")),
        UserType::Github,
        &provider_id,
        None,
      )
      .await?;
      let updated_oauth = repo::users::upsert_oauth_user(
        &pool,
        "oauth",
        Some(&format!("updated-oauth-{provider_id}@example.com")),
        UserType::Github,
        &provider_id,
        None,
      )
      .await?;
      assert_eq!(updated_oauth.id, oauth.id);

      let completed = create_test_build(
        &pool,
        evaluation.id,
        "completed",
        &format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple()),
        None,
      )
      .await;
      repo::builds::complete(
        &pool,
        completed.id,
        BuildStatus::Succeeded,
        None,
        None,
        None,
      )
      .await?;
      repo::evaluations::update_status(
        &pool,
        evaluation.id,
        EvaluationStatus::Completed,
        None,
      )
      .await?;
      let _pending_effect =
        create_test_effect(&pool, evaluation.id, "deploy").await;
      repo::channels::auto_promote_if_complete(&pool, jobset.id, evaluation.id)
        .await?;

      let channels =
        repo::channels::list_for_project(&pool, project.id).await?;
      assert_eq!(channels[0].current_evaluation_id, Some(evaluation.id));

      repo::builds::restart(&pool, completed.id).await?;

      Ok::<_, circus_common::CiError>((project.id, user.id, oauth.id))
    })
    .await
    .expect("composite operation deadlocked")
    .expect("composite operation failed");

  repo::projects::delete(&pool, project_id)
    .await
    .expect("delete project");
  repo::users::delete(&pool, user_id)
    .await
    .expect("delete user");
  repo::users::delete(&pool, oauth_user_id)
    .await
    .expect("delete OAuth user");
}

#[tokio::test]
async fn runtime_enum_values_are_accepted_by_database_constraints() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "runtime-enums").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let evaluation = create_test_eval(&pool, jobset.id).await;
  let build = create_test_build(
    &pool,
    evaluation.id,
    "oom",
    &format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple()),
    None,
  )
  .await;

  let build = repo::builds::complete(
    &pool,
    build.id,
    BuildStatus::OomKilled,
    None,
    None,
    Some("out of memory"),
  )
  .await
  .expect("persist OOM status")
  .expect("build is pending or running");
  assert_eq!(build.status, BuildStatus::OomKilled);

  for notification_type in
    [NotificationType::ForgejoStatus, NotificationType::Slack]
  {
    let task = repo::notification_tasks::create(
      &pool,
      notification_type,
      serde_json::json!({}),
      1,
    )
    .await
    .expect("persist notification task");
    assert_eq!(task.notification_type, notification_type);
  }

  repo::projects::delete(&pool, project.id)
    .await
    .expect("delete project");
}

// CRUD and lifecycle tests

#[tokio::test]
async fn test_project_crud() {
  let Some(pool) = get_pool().await else {
    return;
  };

  // Create
  let project = create_test_project(&pool, "crud").await;
  assert_ne!(project.name, "");
  assert_eq!(project.description.as_deref(), Some("Test project"));

  // Get
  let fetched = repo::projects::get(&pool, project.id)
    .await
    .expect("get project");
  assert_eq!(fetched.name, project.name);

  // Get by name
  let by_name = repo::projects::get_by_name(&pool, &project.name)
    .await
    .expect("get by name");
  assert_eq!(by_name.id, project.id);

  // Update
  let updated = repo::projects::update(&pool, project.id, UpdateProject {
    name:            None,
    description:     Some("Updated description".to_string()),
    repository_url:  None,
    cache_enabled:   None,
    cache_url:       None,
    cache_upstreams: None,
  })
  .await
  .expect("update project");
  assert_eq!(updated.description.as_deref(), Some("Updated description"));

  // List
  let projects = repo::projects::list(&pool, 100, 0)
    .await
    .expect("list projects");
  assert!(projects.iter().any(|p| p.id == project.id));

  // Delete
  repo::projects::delete(&pool, project.id)
    .await
    .expect("delete project");

  // Verify deleted
  let result = repo::projects::get(&pool, project.id).await;
  assert!(result.is_err());
}

#[tokio::test]
async fn test_project_unique_constraint() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let name = format!("unique-test-{}", uuid::Uuid::new_v4());

  let _project = repo::projects::create(&pool, CreateProject {
    name:            name.clone(),
    description:     None,
    repository_url:  "https://github.com/test/repo".to_string(),
    cache_enabled:   true,
    cache_url:       None,
    cache_upstreams: BinaryCacheUpstreams::default(),
  })
  .await
  .expect("create first project");

  // Creating with same name should fail with Conflict
  let result = repo::projects::create(&pool, CreateProject {
    name,
    description: None,
    repository_url: "https://github.com/test/repo2".to_string(),
    cache_enabled: true,
    cache_url: None,
    cache_upstreams: BinaryCacheUpstreams::default(),
  })
  .await;

  assert!(matches!(result, Err(circus_common::CiError::Conflict(_))));
}

#[tokio::test]
async fn test_jobset_crud() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "jobset").await;

  // Create jobset
  let jobset = repo::jobsets::create(&pool, CreateJobset {
    project_id:        project.id,
    name:              "default".to_string(),
    nix_expression:    "packages".to_string(),
    enabled:           Some(true),
    flake_mode:        None,
    check_interval:    None,
    trigger_mode:      None,
    branch:            None,
    branch_pattern:    None,
    tag_pattern:       None,
    scheduling_shares: None,
    state:             None,
    keep_nr:           None,
    systems:           None,
    only_build_latest: None,
    path_filters:      Some(vec!["packages/**".to_string()]),
    build_timeout:     None,
  })
  .await
  .expect("create jobset");

  assert_eq!(jobset.name, "default");
  assert!(jobset.enabled);
  assert_eq!(jobset.path_filters, ["packages/**"]);

  // Get
  let fetched = repo::jobsets::get(&pool, jobset.id)
    .await
    .expect("get jobset");
  assert_eq!(fetched.project_id, project.id);

  // List for project
  let jobsets = repo::jobsets::list_for_project(&pool, project.id, 100, 0)
    .await
    .expect("list jobsets");
  assert_eq!(jobsets.len(), 1);

  // Update
  let updated = repo::jobsets::update(&pool, jobset.id, UpdateJobset {
    name:              None,
    nix_expression:    Some("checks".to_string()),
    enabled:           Some(false),
    flake_mode:        None,
    check_interval:    None,
    trigger_mode:      None,
    branch:            None,
    branch_pattern:    None,
    tag_pattern:       None,
    scheduling_shares: None,
    state:             None,
    keep_nr:           None,
    systems:           None,
    only_build_latest: None,
    path_filters:      None,
    build_timeout:     None,
  })
  .await
  .expect("update jobset");
  assert_eq!(updated.nix_expression, "checks");
  assert!(!updated.enabled);
  assert_eq!(updated.path_filters, ["packages/**"]);

  // Delete
  repo::jobsets::delete(&pool, jobset.id)
    .await
    .expect("delete jobset");

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_interval_evaluations_can_repeat_commit() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "interval-eval").await;
  let jobset = repo::jobsets::create(&pool, CreateJobset {
    project_id:        project.id,
    name:              "interval".to_string(),
    nix_expression:    "packages".to_string(),
    enabled:           Some(true),
    flake_mode:        None,
    check_interval:    Some(60),
    trigger_mode:      Some(JobsetTriggerMode::Interval),
    branch:            None,
    branch_pattern:    None,
    tag_pattern:       None,
    scheduling_shares: None,
    state:             None,
    keep_nr:           None,
    systems:           None,
    only_build_latest: None,
    path_filters:      None,
    build_timeout:     None,
  })
  .await
  .expect("create interval jobset");

  let commit_hash = format!("abc123{}", uuid::Uuid::new_v4().simple());
  let first = repo::evaluations::create_interval(
    &pool,
    CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    commit_hash.clone(),
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    },
    "eval-test",
    90.0,
  )
  .await
  .expect("create first interval evaluation");
  let second = repo::evaluations::create_interval(
    &pool,
    CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    commit_hash.clone(),
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    },
    "eval-test",
    90.0,
  )
  .await
  .expect("create second interval evaluation");

  assert_ne!(first.id, second.id);
  assert_eq!(first.trigger_kind, EvaluationTriggerKind::Interval);
  assert_eq!(second.trigger_kind, EvaluationTriggerKind::Interval);
  assert_eq!(first.status, EvaluationStatus::Running);
  assert_eq!(second.status, EvaluationStatus::Running);

  let source_commit = commit_hash.clone();
  let source_result = repo::evaluations::create(&pool, CreateEvaluation {
    jobset_id:      jobset.id,
    commit_hash:    source_commit.clone(),
    pr_number:      None,
    pr_head_branch: None,
    pr_base_branch: None,
    pr_action:      None,
  })
  .await;
  assert!(source_result.is_ok());

  let manual_duplicate =
    repo::evaluations::create_manual(&pool, CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    source_commit,
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    })
    .await;
  assert!(matches!(
    manual_duplicate,
    Err(circus_common::CiError::Conflict(_))
  ));
}

#[tokio::test]
async fn test_source_evaluations_keep_every_revision_by_default() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "keep-source-revisions").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let old = enqueue_test_source(&pool, jobset.id, "tags").await;
  let new = enqueue_test_source(&pool, jobset.id, "tags").await;

  assert_eq!(
    repo::evaluations::get(&pool, old.id).await.unwrap().status,
    EvaluationStatus::Pending
  );
  assert_eq!(new.status, EvaluationStatus::Pending);
  assert_eq!(
    new.source_base_commit.as_deref(),
    Some(old.commit_hash.as_str())
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_discarding_filtered_evaluation_preserves_source_head() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "discard-filtered-evaluation").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let skipped = repo::evaluations::create_running_source_change(
    &pool,
    source_evaluation(jobset.id),
    "branch:main",
    "eval-test",
    90.0,
  )
  .await
  .expect("create source evaluation");
  let claim_token = skipped.claim_token.expect("claim token");

  assert!(
    repo::evaluations::discard_filtered_running(&pool, skipped.id, claim_token)
      .await
      .expect("discard filtered evaluation")
  );
  assert!(repo::evaluations::get(&pool, skipped.id).await.is_err());

  let next = enqueue_test_source(&pool, jobset.id, "branch:main").await;
  assert_eq!(
    next.source_base_commit.as_deref(),
    Some(skipped.commit_hash.as_str())
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_latest_only_cancels_active_work_but_keeps_successes() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "latest-source-revision").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  enable_latest_only(&pool, jobset.id).await;
  let old = enqueue_test_source(&pool, jobset.id, "tags").await;
  repo::evaluations::update_status(
    &pool,
    old.id,
    EvaluationStatus::Running,
    None,
  )
  .await
  .expect("start old evaluation");
  let cancelled_build = create_test_build(
    &pool,
    old.id,
    "pending",
    &format!("/nix/store/{}-pending.drv", uuid::Uuid::new_v4().simple()),
    None,
  )
  .await;
  let successful_build = create_test_build(
    &pool,
    old.id,
    "succeeded",
    &format!("/nix/store/{}-succeeded.drv", uuid::Uuid::new_v4().simple()),
    None,
  )
  .await;
  repo::builds::complete(
    &pool,
    successful_build.id,
    BuildStatus::Succeeded,
    None,
    Some("/nix/store/succeeded"),
    None,
  )
  .await
  .expect("complete successful build");

  let replacement = enqueue_test_source(&pool, jobset.id, "tags").await;

  let old = repo::evaluations::get(&pool, old.id).await.unwrap();
  assert_eq!(old.status, EvaluationStatus::Cancelled);
  assert_eq!(old.superseded_by, Some(replacement.id));
  assert_eq!(
    repo::builds::get(&pool, cancelled_build.id)
      .await
      .unwrap()
      .status,
    BuildStatus::Cancelled
  );
  assert_eq!(
    repo::builds::get(&pool, successful_build.id)
      .await
      .unwrap()
      .status,
    BuildStatus::Succeeded
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_latest_only_is_scoped_and_protects_manual_evaluations() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "latest-source-scope").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  enable_latest_only(&pool, jobset.id).await;
  let legacy = create_test_eval(&pool, jobset.id).await;
  let main = enqueue_test_source(&pool, jobset.id, "branch:main").await;
  let release = enqueue_test_source(&pool, jobset.id, "branch:release").await;
  let manual = repo::evaluations::create_manual(&pool, CreateEvaluation {
    jobset_id:      jobset.id,
    commit_hash:    format!("manual{}", uuid::Uuid::new_v4().simple()),
    pr_number:      None,
    pr_head_branch: None,
    pr_base_branch: None,
    pr_action:      None,
  })
  .await
  .expect("enqueue manual evaluation");

  enqueue_test_source(&pool, jobset.id, "branch:main").await;

  assert_eq!(
    repo::evaluations::get(&pool, main.id).await.unwrap().status,
    EvaluationStatus::Cancelled
  );
  assert_eq!(
    repo::evaluations::get(&pool, release.id)
      .await
      .unwrap()
      .status,
    EvaluationStatus::Pending
  );
  assert_eq!(
    repo::evaluations::get(&pool, manual.id)
      .await
      .unwrap()
      .status,
    EvaluationStatus::Pending
  );
  assert_eq!(
    repo::evaluations::get(&pool, legacy.id)
      .await
      .unwrap()
      .status,
    EvaluationStatus::Pending
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_latest_only_rejects_out_of_order_source_updates() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "ordered-source-update").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let current = enqueue_test_source(&pool, jobset.id, "branch:main").await;
  enable_latest_only(&pool, jobset.id).await;

  let stale = repo::evaluations::enqueue_source(
    &pool,
    source_evaluation(jobset.id),
    "branch:main",
    repo::evaluations::SourceOrder::After("older-than-current"),
  )
  .await;

  assert!(matches!(stale, Err(circus_common::CiError::Conflict(_))));
  assert_eq!(
    repo::evaluations::get(&pool, current.id)
      .await
      .unwrap()
      .status,
    EvaluationStatus::Pending
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_hidden_evaluations_are_filtered_from_default_lists() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "hidden-eval").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  repo::evaluations::set_hidden(&pool, eval.id, true)
    .await
    .expect("hide evaluation");

  let visible =
    repo::evaluations::list_filtered(&pool, Some(jobset.id), None, 10, 0)
      .await
      .expect("list visible evaluations");
  assert!(!visible.iter().any(|e| e.id == eval.id));

  let with_hidden = repo::evaluations::list_filtered_with_visibility(
    &pool,
    Some(jobset.id),
    None,
    None,
    10,
    0,
    true,
  )
  .await
  .expect("list evaluations including hidden");
  assert!(with_hidden.iter().any(|e| e.id == eval.id && e.hidden));

  assert!(
    repo::evaluations::get_visible(&pool, eval.id, false)
      .await
      .is_err()
  );
  assert!(
    repo::evaluations::get_visible(&pool, eval.id, true)
      .await
      .is_ok()
  );

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_evaluation_and_build_lifecycle() {
  let Some(pool) = get_pool().await else {
    return;
  };

  // Set up project and jobset
  let project = create_test_project(&pool, "eval").await;
  let jobset = create_test_jobset(&pool, project.id).await;

  // Create evaluation
  let eval = repo::evaluations::create(&pool, CreateEvaluation {
    jobset_id:      jobset.id,
    commit_hash:    "abc123def456".to_string(),
    pr_number:      None,
    pr_head_branch: None,
    pr_base_branch: None,
    pr_action:      None,
  })
  .await
  .expect("create evaluation");

  assert_eq!(eval.commit_hash, "abc123def456");

  // Update status
  let updated = repo::evaluations::update_status(
    &pool,
    eval.id,
    EvaluationStatus::Running,
    None,
  )
  .await
  .expect("update evaluation status");
  assert!(matches!(updated.status, EvaluationStatus::Running));

  // get_latest only reports completed evaluations
  let completed = repo::evaluations::update_status(
    &pool,
    eval.id,
    EvaluationStatus::Completed,
    None,
  )
  .await
  .expect("complete evaluation");
  assert!(matches!(completed.status, EvaluationStatus::Completed));

  let latest = repo::evaluations::get_latest(&pool, jobset.id)
    .await
    .expect("get latest");
  assert!(latest.is_some());
  assert_eq!(latest.unwrap().id, eval.id);

  // Create build
  let build = create_test_build(
    &pool,
    eval.id,
    "hello",
    "/nix/store/abc.drv",
    Some("x86_64-linux"),
  )
  .await;
  assert_eq!(build.job_name, "hello");
  assert_eq!(build.system.as_deref(), Some("x86_64-linux"));

  // List pending
  let pending = list_pending_x86(&pool, 10, 4).await;
  assert!(pending.iter().any(|b| b.id == build.id));

  // Start build
  let started = repo::builds::start(&pool, build.id)
    .await
    .expect("start build");
  assert!(started.is_some());

  // Second start should return None (already claimed)
  let second = repo::builds::start(&pool, build.id)
    .await
    .expect("second start");
  assert!(second.is_none());

  // Complete build
  let completed = repo::builds::complete(
    &pool,
    build.id,
    BuildStatus::Succeeded,
    None,
    Some("/nix/store/output"),
    None,
  )
  .await
  .expect("complete build")
  .expect("build is pending or running");
  assert!(matches!(completed.status, BuildStatus::Succeeded));

  // Create build product
  let product = repo::build_products::create(&pool, CreateBuildProduct {
    build_id:     build.id,
    name:         "hello".to_string(),
    path:         "/nix/store/output".to_string(),
    sha256_hash:  Some("sha256-abc".to_string()),
    file_size:    Some(1024),
    content_type: None,
    is_directory: true,
  })
  .await
  .expect("create build product");
  assert_eq!(product.file_size, Some(1024));

  // List build products
  let products = repo::build_products::list_for_build(&pool, build.id)
    .await
    .expect("list products");
  assert_eq!(products.len(), 1);

  // Test filtered list
  let filtered = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    None,
    None,
    None,
    50,
    0,
  )
  .await
  .expect("list filtered");
  assert!(filtered.iter().any(|b| b.id == build.id));

  // Get stats
  let stats = repo::builds::get_stats(&pool).await.expect("get stats");
  assert!(stats.total_builds.unwrap_or(0) > 0);

  // List recent
  let recent = repo::builds::list_recent(&pool, 10)
    .await
    .expect("list recent");
  assert!(!recent.is_empty());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_successful_build_retention_keeps_usable_outputs_per_job() {
  let Some(pool) = get_pool().await else {
    assert!(
      std::env::var_os("TEST_DATABASE_URL").is_none(),
      "test database setup failed"
    );
    return;
  };

  let project = create_test_project(&pool, "gc-success").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  repo::jobsets::update(&pool, jobset.id, UpdateJobset {
    branch_pattern: Some("*".into()),
    ..Default::default()
  })
  .await
  .unwrap();

  let main = "branch:main";
  let x86 = "x86_64-linux";
  let mut rooted_paths = Vec::new();
  for (name, job, ref_scope, system) in [
    ("old", "compile", main, x86),
    ("latest", "compile", main, x86),
    ("partial", "compile", main, x86),
    ("failed", "compile", main, x86),
    ("arm", "compile", main, "aarch64-linux"),
    ("topic", "compile", "branch:topic", x86),
    ("test", "test", main, x86),
    ("tag", "compile", "tag:v1", x86),
    ("dep", "drv:dep", main, x86),
    ("pr", "compile", "pr:1", x86),
  ] {
    let eval = if name == "pr" {
      repo::evaluations::create(&pool, CreateEvaluation {
        pr_number: Some(1),
        ..source_evaluation(jobset.id)
      })
      .await
      .unwrap()
    } else {
      enqueue_test_source(&pool, jobset.id, ref_scope).await
    };
    let build = create_test_build(
      &pool,
      eval.id,
      job,
      "/nix/store/test.drv",
      Some(system),
    )
    .await;
    let status = if name == "failed" {
      BuildStatus::Failed
    } else {
      BuildStatus::Succeeded
    };
    let path = format!("/nix/store/{name}");
    let outputs = [Some(name), (name == "partial").then_some("missing")];
    for output in outputs.into_iter().flatten() {
      let output_path = format!("/nix/store/{output}");
      let product = repo::build_products::create(&pool, CreateBuildProduct {
        build_id:     build.id,
        name:         output.into(),
        path:         output_path.clone(),
        sha256_hash:  None,
        file_size:    None,
        content_type: None,
        is_directory: true,
      })
      .await
      .unwrap();
      repo::build_products::set_gc_root_path(
        &pool,
        product.id,
        Some(&format!("/roots/{output}")),
      )
      .await
      .unwrap();
      if output != "missing" {
        rooted_paths.push(output_path);
      }
    }
    repo::builds::complete(&pool, build.id, status, None, Some(&path), None)
      .await
      .unwrap()
      .unwrap();
  }

  let roots = repo::builds::successful_build_roots(
    &pool,
    1,
    &BTreeMap::new(),
    &rooted_paths,
  )
  .await
  .unwrap();
  let mut expected = ["latest", "arm", "topic", "test"]
    .into_iter()
    .map(|name| PathBuf::from(format!("/nix/store/{name}")))
    .collect::<HashSet<_>>();
  assert_eq!(roots.keep_outputs, expected);
  assert_eq!(roots.expire_roots.len(), 1);
  assert_eq!(
    roots.expire_roots[&PathBuf::from("/roots/old")],
    PathBuf::from("/nix/store/old")
  );

  let override_limits = BTreeMap::from([(project.name.clone(), 2)]);
  let roots = repo::builds::successful_build_roots(
    &pool,
    0,
    &override_limits,
    &rooted_paths,
  )
  .await
  .unwrap();
  expected.insert(PathBuf::from("/nix/store/old"));
  assert_eq!(roots.keep_outputs, expected);
  assert!(roots.expire_roots.is_empty());

  let opt_out = BTreeMap::from([(project.name, 0)]);
  let roots =
    repo::builds::successful_build_roots(&pool, 1, &opt_out, &rooted_paths)
      .await
      .unwrap();
  assert!(roots.keep_outputs.is_empty());
  assert!(roots.expire_roots.is_empty());

  repo::projects::delete(&pool, project.id).await.unwrap();
}

#[tokio::test]
async fn test_restarting_one_shot_evaluation_resets_its_attempt() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "restart-one-shot").await;
  let jobset = repo::jobsets::create(&pool, CreateJobset {
    project_id:        project.id,
    name:              format!("one-shot-{}", uuid::Uuid::new_v4()),
    nix_expression:    "packages".to_string(),
    enabled:           Some(true),
    flake_mode:        None,
    check_interval:    None,
    trigger_mode:      None,
    branch:            None,
    branch_pattern:    None,
    tag_pattern:       None,
    scheduling_shares: None,
    state:             Some(JobsetState::OneShot),
    keep_nr:           None,
    systems:           None,
    only_build_latest: None,
    path_filters:      None,
    build_timeout:     None,
  })
  .await
  .expect("create one-shot jobset");
  let eval = create_test_eval(&pool, jobset.id).await;
  repo::evaluations::update_status(
    &pool,
    eval.id,
    EvaluationStatus::Failed,
    Some("failed"),
  )
  .await
  .expect("fail evaluation");
  let client = pool.get().await.expect("get backdating client");
  client
    .execute(
      "UPDATE evaluations SET evaluation_time = NOW() - INTERVAL '1 hour' \
       WHERE id = $1",
      &[&eval.id],
    )
    .await
    .expect("backdate evaluation");
  repo::jobsets::mark_one_shot_complete(&pool, jobset.id)
    .await
    .expect("complete one-shot");

  let restarted = repo::evaluations::restart(&pool, eval.id)
    .await
    .expect("restart evaluation")
    .expect("failed evaluation can restart");
  let restarted_jobset = repo::jobsets::get(&pool, jobset.id)
    .await
    .expect("get restarted jobset");

  assert_eq!(restarted.status, EvaluationStatus::Pending);
  assert_eq!(restarted.trigger_kind, EvaluationTriggerKind::Manual);
  assert!(restarted.source_scope.is_none());
  assert!(restarted.evaluation_time > eval.evaluation_time);
  assert!(restarted_jobset.enabled);
  assert_eq!(restarted_jobset.state, JobsetState::OneShot);
}

#[tokio::test]
async fn test_restart_rejects_a_manually_disabled_jobset() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "restart-disabled").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  repo::evaluations::update_status(
    &pool,
    eval.id,
    EvaluationStatus::Failed,
    Some("failed"),
  )
  .await
  .expect("fail evaluation");
  let client = pool.get().await.expect("get disabling client");
  client
    .execute("UPDATE jobsets SET enabled = false WHERE id = $1", &[
      &jobset.id,
    ])
    .await
    .expect("disable jobset");

  assert!(
    repo::evaluations::restart(&pool, eval.id)
      .await
      .expect("attempt restart")
      .is_none()
  );
  assert_eq!(
    repo::evaluations::get(&pool, eval.id)
      .await
      .expect("get failed evaluation")
      .status,
    EvaluationStatus::Failed
  );
}

#[tokio::test]
async fn test_cancellation_cannot_interleave_build_persistence() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "cancel-persistence").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let claimed =
    repo::evaluations::try_claim(&pool, eval.id, "eval-test", 90.0, false)
      .await
      .expect("start evaluation")
      .expect("claimed evaluation");
  let claim_token = claimed.claim_token.expect("claim token");

  let mut tx_client = pool.get().await.expect("get result client");
  let tx = tx_client
    .transaction()
    .await
    .expect("begin result transaction");
  assert!(
    repo::evaluations::lock_running(&tx, eval.id, claim_token)
      .await
      .expect("lock evaluation")
  );
  let cancel_pool = pool.clone();
  let mut cancel = tokio::spawn(async move {
    repo::evaluations::cancel(&cancel_pool, eval.id).await
  });
  assert!(
    tokio::time::timeout(std::time::Duration::from_millis(25), &mut cancel)
      .await
      .is_err(),
    "cancellation must wait for the result transaction"
  );
  repo::builds::create_in_transaction(&tx, CreateBuild {
    evaluation_id: eval.id,
    job_name: "build".to_string(),
    drv_path: format!("/nix/store/{}.drv", uuid::Uuid::new_v4()),
    ..Default::default()
  })
  .await
  .expect("persist build");
  assert!(
    repo::evaluations::finish_running_in_transaction(
      &tx,
      eval.id,
      claim_token,
      EvaluationStatus::Completed,
      None,
    )
    .await
    .expect("finish evaluation")
  );
  tx.commit().await.expect("commit result transaction");

  assert!(
    cancel
      .await
      .expect("join cancellation")
      .expect("cancel evaluation")
      .is_none()
  );
  assert_eq!(
    repo::builds::count_filtered(&pool, Some(eval.id), None, None, None, None)
      .await
      .expect("count persisted builds"),
    1
  );
  assert_eq!(
    repo::evaluations::get(&pool, eval.id)
      .await
      .expect("get completed evaluation")
      .status,
    EvaluationStatus::Completed
  );

  let cancelled = create_test_eval(&pool, jobset.id).await;
  let cancelled_claimed =
    repo::evaluations::try_claim(&pool, cancelled.id, "eval-test", 90.0, false)
      .await
      .expect("start cancelled evaluation")
      .expect("claimed cancelled evaluation");
  let cancelled_token = cancelled_claimed.claim_token.expect("claim token");
  assert!(
    repo::evaluations::cancel(&pool, cancelled.id)
      .await
      .expect("cancel before persistence")
      .is_some()
  );
  let mut cancelled_client = pool.get().await.expect("get cancelled client");
  let cancelled_tx = cancelled_client
    .transaction()
    .await
    .expect("begin cancelled transaction");
  assert!(
    !repo::evaluations::lock_running(
      &cancelled_tx,
      cancelled.id,
      cancelled_token
    )
    .await
    .expect("check cancelled evaluation")
  );
  assert_eq!(
    repo::builds::count_filtered(
      &pool,
      Some(cancelled.id),
      None,
      None,
      None,
      None,
    )
    .await
    .expect("count cancelled builds"),
    0
  );

  // Otherwise, this pending build leaks into sibling tests' `list_pending`
  // assertions.
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_start_blocks_duplicate_running_drv_path() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "duplicate-drv").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let first =
    create_test_build(&pool, eval.id, "first", &drv, Some("x86_64-linux"))
      .await;
  let second =
    create_test_build(&pool, eval.id, "second", &drv, Some("x86_64-linux"))
      .await;

  let claimed_first = repo::builds::start(&pool, first.id)
    .await
    .expect("start first build");
  assert!(claimed_first.is_some());

  let pending = list_pending_x86(&pool, 10, 4).await;
  assert!(!pending.iter().any(|build| build.id == second.id));

  let claimed_second = repo::builds::start(&pool, second.id)
    .await
    .expect("start second build");
  assert!(claimed_second.is_none());

  let second = repo::builds::get(&pool, second.id)
    .await
    .expect("reload second build");
  assert!(matches!(second.status, BuildStatus::Pending));

  repo::builds::complete(
    &pool,
    first.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .expect("complete first build");

  let claimed_second = repo::builds::start(&pool, second.id)
    .await
    .expect("start second build after first completed");
  assert!(claimed_second.is_some());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_effect_start_serializes_across_project_evaluations() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-serialization").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval_a = create_test_eval(&pool, jobset.id).await;
  let eval_b = create_test_eval(&pool, jobset.id).await;
  let effect_a = create_test_effect(&pool, eval_a.id, "effect-a").await;
  let effect_b = create_test_effect(&pool, eval_b.id, "effect-b").await;

  let (started_a, started_b) = tokio::join!(
    repo::builds::start(&pool, effect_a.id),
    repo::builds::start(&pool, effect_b.id),
  );
  let started_a = started_a.expect("start effect a");
  let started_b = started_b.expect("start effect b");
  assert_ne!(started_a.is_some(), started_b.is_some());

  let (running_eval, waiting_eval, waiting_effect, running_effect) =
    if started_a.is_some() {
      (eval_a.id, eval_b.id, effect_b.id, effect_a.id)
    } else {
      (eval_b.id, eval_a.id, effect_a.id, effect_b.id)
    };
  assert!(
    repo::builds::project_has_running_effect(&pool, project.id, waiting_eval,)
      .await
      .expect("check cross-evaluation effect")
  );
  assert!(
    !repo::builds::project_has_running_effect(&pool, project.id, running_eval,)
      .await
      .expect("check same-evaluation effect")
  );
  assert!(
    repo::builds::start(&pool, waiting_effect)
      .await
      .expect("retry waiting effect")
      .is_none()
  );

  let same_eval =
    create_test_effect(&pool, running_eval, "same-evaluation-effect").await;
  assert!(
    repo::builds::start(&pool, same_eval.id)
      .await
      .expect("start same-evaluation effect")
      .is_some()
  );

  let running_machine_id = create_test_agent(&pool).await;
  repo::builds::set_agent(&pool, running_effect, running_machine_id)
    .await
    .expect("record running effect agent");
  let running_attempt = repo::builds::get(&pool, running_effect)
    .await
    .expect("load running effect attempt")
    .retry_count;
  repo::builds::cancel(&pool, running_effect)
    .await
    .expect("cancel running effect");
  assert!(
    repo::builds::restart(&pool, running_effect).await.is_err(),
    "cancelled effect must not restart before the agent acknowledges it \
     stopped"
  );
  assert!(
    repo::builds::project_has_active_effect_among(
      &pool,
      project.id,
      waiting_eval,
      &[running_effect],
    )
    .await
    .expect("cancelled agent-active effect remains a barrier")
  );
  assert!(
    !repo::builds::project_has_active_effect_among(
      &pool,
      project.id,
      running_eval,
      &[running_effect],
    )
    .await
    .expect("same-evaluation active effect remains concurrent")
  );
  let outcome_unknown = circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR;
  assert!(
    repo::builds::quarantine_effect(
      &pool,
      running_effect,
      running_machine_id,
      running_attempt,
      outcome_unknown,
    )
    .await
    .expect("restore cancelled effect to quarantine")
  );
  let quarantined = repo::builds::get(&pool, running_effect)
    .await
    .expect("reload quarantined effect");
  assert_eq!(quarantined.status, BuildStatus::Running);
  assert_eq!(quarantined.error_message.as_deref(), Some(outcome_unknown));
  assert!(
    repo::builds::project_has_running_effect(&pool, project.id, waiting_eval,)
      .await
      .expect("quarantined effect blocks the newer evaluation")
  );
  repo::builds::cancel(&pool, running_effect)
    .await
    .expect("cancel quarantined effect");
  assert!(
    repo::builds::restart(&pool, running_effect).await.is_err(),
    "an outcome-unknown effect must not bypass the generic restart guard"
  );
  let released = repo::builds::force_release_effect(&pool, running_effect)
    .await
    .expect("explicitly release outcome-unknown effect");
  assert_eq!(released.status, BuildStatus::Cancelled);
  assert_eq!(released.agent_machine_id, None);
  assert_eq!(released.error_message.as_deref(), Some(outcome_unknown));
  assert!(
    !repo::builds::quarantine_effect(
      &pool,
      running_effect,
      running_machine_id,
      running_attempt,
      outcome_unknown,
    )
    .await
    .expect("late disconnect must not resurrect force-released effect")
  );
  let still_released = repo::builds::get(&pool, running_effect)
    .await
    .expect("reload force-released effect");
  assert_eq!(still_released.status, BuildStatus::Cancelled);
  assert_eq!(still_released.agent_machine_id, None);
  let restarted = repo::builds::restart(&pool, running_effect)
    .await
    .expect("restart after explicit force release");
  assert_eq!(restarted.status, BuildStatus::Pending);
  let new_attempt =
    repo::builds::start_with_agent(&pool, running_effect, running_machine_id)
      .await
      .expect("start a new attempt on the same agent")
      .expect("claim restarted effect");
  assert!(new_attempt.retry_count > running_attempt);
  assert!(
    !repo::builds::quarantine_effect(
      &pool,
      running_effect,
      running_machine_id,
      running_attempt,
      outcome_unknown,
    )
    .await
    .expect("late old-attempt disconnect is ignored")
  );
  let new_attempt = repo::builds::get(&pool, running_effect)
    .await
    .expect("reload new effect attempt");
  assert_eq!(new_attempt.status, BuildStatus::Running);
  assert!(new_attempt.error_message.is_none());
  assert_eq!(new_attempt.agent_machine_id, Some(running_machine_id));

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_effect_restart_waits_for_agent_stop_acknowledgement() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-restart-ack").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let next_eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;
  let machine_id = create_test_agent(&pool).await;
  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start effect")
    .expect("claim effect");
  assert_eq!(claimed.agent_machine_id, Some(machine_id));
  repo::builds::cancel(&pool, effect.id)
    .await
    .expect("cancel effect");

  assert!(repo::builds::restart(&pool, effect.id).await.is_err());
  assert!(
    repo::builds::force_release_effect(&pool, effect.id)
      .await
      .is_err(),
    "ordinary cancellation must not qualify for the dangerous force release"
  );
  assert!(
    repo::builds::project_has_running_effect(&pool, project.id, next_eval.id)
      .await
      .expect("cancelled assigned effect remains a project barrier")
  );
  assert!(
    repo::builds::acknowledge_effect_stopped(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
    )
    .await
    .expect("acknowledge stopped effect")
  );
  assert!(
    !repo::builds::project_has_running_effect(&pool, project.id, next_eval.id)
      .await
      .expect("acknowledged effect releases project barrier")
  );
  let restarted = repo::builds::restart(&pool, effect.id)
    .await
    .expect("restart after acknowledgement");
  assert_eq!(restarted.status, BuildStatus::Pending);

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_effect_success_racing_cancellation_persists_actual_outcome() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-cancel-result-race").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;
  let machine_id = create_test_agent(&pool).await;
  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start effect")
    .expect("claim effect");
  repo::builds::cancel(&pool, effect.id)
    .await
    .expect("scheduler cancellation");

  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      Some("agent completed before abort"),
    )
    .await
    .expect("persist actual agent outcome")
  );
  let completed = repo::builds::get(&pool, effect.id)
    .await
    .expect("reload effect");
  assert_eq!(completed.status, BuildStatus::Succeeded);
  assert_eq!(completed.agent_machine_id, Some(machine_id));
  assert_eq!(
    completed.error_message.as_deref(),
    Some("agent completed before abort")
  );
  assert!(
    repo::builds::release_terminal_effect_attempt(
      &pool,
      effect.id,
      claimed.retry_count,
    )
    .await
    .expect("release cancelled worker's terminal barrier")
  );
  assert_eq!(
    repo::builds::restart(&pool, effect.id)
      .await
      .expect("restart after cancellation/result reconciliation")
      .status,
    BuildStatus::Pending
  );

  let result_first =
    create_test_effect(&pool, eval.id, "result-before-cancel").await;
  let second_machine = create_test_agent(&pool).await;
  let second_claim =
    repo::builds::start_with_agent(&pool, result_first.id, second_machine)
      .await
      .expect("start second effect")
      .expect("claim second effect");
  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      result_first.id,
      second_machine,
      second_claim.retry_count,
      BuildStatus::Succeeded,
      None,
    )
    .await
    .expect("persist result before cancellation")
  );
  assert!(
    repo::builds::cancel(&pool, result_first.id).await.is_err(),
    "late cancellation must not replace a connection-owned terminal result"
  );
  let result_first = repo::builds::get(&pool, result_first.id)
    .await
    .expect("reload second effect");
  assert_eq!(result_first.status, BuildStatus::Succeeded);
  assert_eq!(result_first.agent_machine_id, Some(second_machine));

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_effect_worker_finalization_cannot_overwrite_a_new_attempt() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-finalize-cas").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;
  let machine_id = create_test_agent(&pool).await;
  let first = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start first attempt")
    .expect("claim first attempt");

  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      first.retry_count,
      BuildStatus::Timeout,
      Some("effect timed out"),
    )
    .await
    .expect("record authoritative timeout")
  );
  assert!(
    repo::builds::restart(&pool, effect.id).await.is_err(),
    "restart must wait until the old worker finishes its logs and steps"
  );
  assert!(
    !repo::builds::finalize_assigned_effect_attempt(
      &pool,
      effect.id,
      machine_id,
      first.retry_count,
      BuildStatus::Failed,
      Some("/wrong-attempt.log"),
      None,
    )
    .await
    .expect("reject mismatched status"),
    "worker metadata must match the connection-owned status"
  );
  assert!(
    repo::builds::finalize_assigned_effect_attempt(
      &pool,
      effect.id,
      machine_id,
      first.retry_count,
      BuildStatus::Timeout,
      Some("/first-attempt.log"),
      None,
    )
    .await
    .expect("finalize exact attempt")
  );

  let restarted = repo::builds::restart(&pool, effect.id)
    .await
    .expect("restart after worker finalization");
  let second = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start second attempt")
    .expect("claim second attempt");
  assert!(second.retry_count > first.retry_count);
  assert!(
    !repo::builds::finalize_assigned_effect_attempt(
      &pool,
      effect.id,
      machine_id,
      first.retry_count,
      BuildStatus::Timeout,
      Some("/late-old-worker.log"),
      None,
    )
    .await
    .expect("ignore late first-attempt finalizer")
  );
  let still_running = repo::builds::get(&pool, effect.id)
    .await
    .expect("reload second attempt");
  assert_eq!(still_running.status, BuildStatus::Running);
  assert_eq!(still_running.retry_count, restarted.retry_count);
  assert!(still_running.log_path.is_none());

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_runner_restart_releases_known_terminal_effect_finalization() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-terminal-orphan").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;
  let machine_id = create_test_agent(&pool).await;
  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start effect")
    .expect("claim effect");
  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      None,
    )
    .await
    .expect("record known result")
  );

  assert!(repo::builds::restart(&pool, effect.id).await.is_err());
  assert_eq!(
    repo::builds::release_orphaned_terminal_effects(&pool)
      .await
      .expect("release terminal worker barrier"),
    1
  );
  let restarted = repo::builds::restart(&pool, effect.id)
    .await
    .expect("known terminal effect is safe to restart");
  assert_eq!(restarted.status, BuildStatus::Pending);

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_cancel_before_agent_handoff_releases_persisted_assignment() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-pre-handoff-cancel").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;
  repo::builds::start_with_agent(
    &pool,
    effect.id,
    create_test_agent(&pool).await,
  )
  .await
  .expect("persist assignment before handoff")
  .expect("claim effect");
  repo::builds::cancel(&pool, effect.id)
    .await
    .expect("cancel before connection handoff");

  assert!(
    repo::builds::restart(&pool, effect.id).await.is_err(),
    "assignment remains guarded before cleanup"
  );
  assert!(
    repo::builds::release_unhanded_effect(&pool, effect.id)
      .await
      .expect("release pre-handoff assignment")
  );
  let restarted = repo::builds::restart(&pool, effect.id)
    .await
    .expect("restart after safe pre-handoff release");
  assert_eq!(restarted.status, BuildStatus::Pending);

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_not_found_errors() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let fake_id = uuid::Uuid::new_v4();

  assert!(matches!(
    repo::projects::get(&pool, fake_id).await,
    Err(circus_common::CiError::NotFound(_))
  ));

  assert!(matches!(
    repo::jobsets::get(&pool, fake_id).await,
    Err(circus_common::CiError::NotFound(_))
  ));

  assert!(matches!(
    repo::evaluations::get(&pool, fake_id).await,
    Err(circus_common::CiError::NotFound(_))
  ));

  assert!(matches!(
    repo::builds::get(&pool, fake_id).await,
    Err(circus_common::CiError::NotFound(_))
  ));
}

// Batch operations and edge cases

#[tokio::test]
async fn test_batch_get_completed_by_drv_paths() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "batch-drv").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let drv1 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv2 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv_missing = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let b1 =
    create_test_build(&pool, eval.id, "pkg1", &drv1, Some("x86_64-linux"))
      .await;
  let b2 =
    create_test_build(&pool, eval.id, "pkg2", &drv2, Some("x86_64-linux"))
      .await;

  // Start and complete both
  repo::builds::start(&pool, b1.id).await.unwrap();
  repo::builds::complete(
    &pool,
    b1.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .unwrap();
  repo::builds::start(&pool, b2.id).await.unwrap();
  repo::builds::complete(
    &pool,
    b2.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .unwrap();

  // Batch query
  let results = repo::builds::get_completed_by_drv_paths(&pool, &[
    drv1.clone(),
    drv2.clone(),
    drv_missing.clone(),
  ])
  .await
  .expect("batch get");

  assert!(results.contains_key(&drv1));
  assert!(results.contains_key(&drv2));
  assert!(!results.contains_key(&drv_missing));
  assert_eq!(results.len(), 2);

  // Empty input
  let empty = repo::builds::get_completed_by_drv_paths(&pool, &[])
    .await
    .expect("empty batch");
  assert!(empty.is_empty());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_batch_check_deps_for_builds() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "batch-deps").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  // Create dep (will be completed) and dependent (pending)
  let dep_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let main_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let standalone_drv =
    format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let dep_build =
    create_test_build(&pool, eval.id, "dep", &dep_drv, None).await;
  let main_build =
    create_test_build(&pool, eval.id, "main", &main_drv, None).await;
  let standalone =
    create_test_build(&pool, eval.id, "standalone", &standalone_drv, None)
      .await;

  // Create dependency: main depends on dep
  repo::build_dependencies::create(&pool, main_build.id, dep_build.id)
    .await
    .expect("create dep");

  // Before dep is completed, main should have incomplete deps
  let results = repo::build_dependencies::check_deps_for_builds(&pool, &[
    main_build.id,
    standalone.id,
  ])
  .await
  .expect("batch check deps");

  assert!(!results[&main_build.id]); // dep not completed
  assert!(results[&standalone.id]); // no deps

  // Now complete the dep
  repo::builds::start(&pool, dep_build.id).await.unwrap();
  repo::builds::complete(
    &pool,
    dep_build.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .unwrap();

  // Recheck
  let results = repo::build_dependencies::check_deps_for_builds(&pool, &[
    main_build.id,
    standalone.id,
  ])
  .await
  .expect("batch check deps after complete");

  assert!(results[&main_build.id]); // dep now completed
  assert!(results[&standalone.id]);

  // Empty input
  let empty = repo::build_dependencies::check_deps_for_builds(&pool, &[])
    .await
    .expect("empty check");
  assert!(empty.is_empty());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_failed_dependencies() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "failed-deps").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let mk_drv = || format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let main_build =
    create_test_build(&pool, eval.id, "main", &mk_drv(), None).await;
  let dep_pending =
    create_test_build(&pool, eval.id, "dep-pending", &mk_drv(), None).await;
  let dep_failed =
    create_test_build(&pool, eval.id, "dep-failed", &mk_drv(), None).await;
  let dep_succeeded =
    create_test_build(&pool, eval.id, "dep-succeeded", &mk_drv(), None).await;

  for dep in [dep_pending.id, dep_failed.id, dep_succeeded.id] {
    repo::build_dependencies::create(&pool, main_build.id, dep)
      .await
      .expect("create dep edge");
  }

  repo::builds::start(&pool, dep_failed.id)
    .await
    .expect("start");
  repo::builds::complete(
    &pool,
    dep_failed.id,
    BuildStatus::Failed,
    None,
    None,
    None,
  )
  .await
  .expect("complete failed dep");
  repo::builds::start(&pool, dep_succeeded.id)
    .await
    .expect("start");
  repo::builds::complete(
    &pool,
    dep_succeeded.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .expect("complete succeeded dep");

  let failed =
    repo::build_dependencies::list_failed_dependencies(&pool, main_build.id)
      .await
      .expect("list failed deps");
  assert_eq!(failed.len(), 1);
  assert_eq!(failed[0].id, dep_failed.id);

  assert!(
    repo::builds::complete_dependency_failed(&pool, dep_pending.id, "noop")
      .await
      .expect("refuse without a failed dep")
      .is_none()
  );
  let marked =
    repo::builds::complete_dependency_failed(&pool, main_build.id, "dep")
      .await
      .expect("mark dependency failed")
      .expect("main build has a failed dep");
  assert_eq!(marked.status, BuildStatus::DependencyFailed);
  assert!(marked.started_at.is_none());
  repo::builds::restart(&pool, main_build.id)
    .await
    .expect("restart for the sweep assertions below");

  let none =
    repo::build_dependencies::list_failed_dependencies(&pool, dep_pending.id)
      .await
      .expect("list failed deps of build without deps");
  assert!(none.is_empty());

  let stranded = repo::builds::list_pending_with_failed_deps(&pool)
    .await
    .expect("list pending with failed deps");
  assert!(stranded.iter().any(|b| b.id == main_build.id));
  assert!(stranded.iter().all(|b| b.id != dep_pending.id));

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_restart_resets_dependency_failed_dependents() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "restart-dep-failed").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let mk_drv = || format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let dep = create_test_build(&pool, eval.id, "dep", &mk_drv(), None).await;
  let mid = create_test_build(&pool, eval.id, "mid", &mk_drv(), None).await;
  let top = create_test_build(&pool, eval.id, "top", &mk_drv(), None).await;
  let sibling =
    create_test_build(&pool, eval.id, "sibling", &mk_drv(), None).await;

  repo::build_dependencies::create(&pool, mid.id, dep.id)
    .await
    .expect("mid dep edge");
  repo::build_dependencies::create(&pool, top.id, mid.id)
    .await
    .expect("top dep edge");
  repo::build_dependencies::create(&pool, sibling.id, dep.id)
    .await
    .expect("sibling dep edge");

  let finish = |id, status| {
    let pool = pool.clone();
    async move {
      repo::builds::start(&pool, id).await.expect("start");
      repo::builds::complete(&pool, id, status, None, None, None)
        .await
        .expect("complete");
    }
  };
  finish(dep.id, BuildStatus::Failed).await;
  finish(mid.id, BuildStatus::DependencyFailed).await;
  finish(top.id, BuildStatus::DependencyFailed).await;
  finish(sibling.id, BuildStatus::Succeeded).await;

  let restarted = repo::builds::restart(&pool, top.id)
    .await
    .expect("restart dependency_failed build");
  assert_eq!(restarted.status, BuildStatus::Pending);
  finish(top.id, BuildStatus::DependencyFailed).await;

  repo::builds::restart(&pool, dep.id)
    .await
    .expect("restart failed dep");
  let statuses = |ids: Vec<uuid::Uuid>| {
    let pool = pool.clone();
    async move {
      let mut out = Vec::new();
      for id in ids {
        out.push(repo::builds::get(&pool, id).await.expect("get").status);
      }
      out
    }
  };
  assert_eq!(
    statuses(vec![dep.id, mid.id, top.id, sibling.id]).await,
    vec![
      BuildStatus::Pending,
      BuildStatus::Pending,
      BuildStatus::Pending,
      BuildStatus::Succeeded,
    ]
  );

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_pending_prioritizes_dependency_ready_builds() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "ready-deps").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let parent_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let dependency_drv =
    format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let parent =
    create_test_build(&pool, eval.id, "parent", &parent_drv, None).await;
  let dependency =
    create_test_build(&pool, eval.id, "dependency", &dependency_drv, None)
      .await;
  repo::build_dependencies::create(&pool, parent.id, dependency.id)
    .await
    .expect("create dependency edge");
  let bumped = repo::builds::bump_priority(&pool, parent.id, 1)
    .await
    .expect("bump blocked parent priority");
  assert!(bumped.is_some());

  let pending = list_pending_x86(&pool, 1, 1).await;

  assert_eq!(pending.len(), 1);
  assert_eq!(pending[0].id, dependency.id);

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_pending_skips_builds_no_venue_can_serve() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "unserved-backlog").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  for index in 0..520 {
    let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
    let job = format!("riscv-{index}");
    create_test_build(&pool, eval.id, &job, &drv, Some("riscv64-linux")).await;
  }

  let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let native =
    create_test_build(&pool, eval.id, "native", &drv, Some("x86_64-linux"))
      .await;

  let pending = list_pending_x86(&pool, 512, 1).await;
  assert_eq!(
    pending.iter().map(|build| build.id).collect::<Vec<_>>(),
    vec![native.id]
  );

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_filtered_with_system_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "filter-sys").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let drv_x86 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv_arm = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  create_test_build(&pool, eval.id, "x86-pkg", &drv_x86, Some("x86_64-linux"))
    .await;
  create_test_build(&pool, eval.id, "arm-pkg", &drv_arm, Some("aarch64-linux"))
    .await;

  // Filter by x86_64-linux
  let x86_builds = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    Some("x86_64-linux"),
    None,
    None,
    50,
    0,
  )
  .await
  .expect("filter x86");
  assert!(
    x86_builds
      .iter()
      .all(|b| b.system.as_deref() == Some("x86_64-linux"))
  );
  assert!(!x86_builds.is_empty());

  // Filter by aarch64-linux
  let arm_builds = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    Some("aarch64-linux"),
    None,
    None,
    50,
    0,
  )
  .await
  .expect("filter arm");
  assert!(
    arm_builds
      .iter()
      .all(|b| b.system.as_deref() == Some("aarch64-linux"))
  );
  assert!(!arm_builds.is_empty());

  // Count
  let x86_count = repo::builds::count_filtered(
    &pool,
    Some(eval.id),
    None,
    Some("x86_64-linux"),
    None,
    None,
  )
  .await
  .expect("count x86");
  assert_eq!(x86_count, x86_builds.len() as i64);

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_filtered_with_job_name_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "filter-job").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let drv1 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv2 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv3 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  create_test_build(&pool, eval.id, "hello-world", &drv1, None).await;
  create_test_build(&pool, eval.id, "hello-lib", &drv2, None).await;
  create_test_build(&pool, eval.id, "goodbye", &drv3, None).await;

  // ILIKE filter should match both hello-world and hello-lib
  let hello_builds = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    None,
    Some("hello"),
    None,
    50,
    0,
  )
  .await
  .expect("filter hello");
  assert_eq!(hello_builds.len(), 2);
  assert!(hello_builds.iter().all(|b| b.job_name.contains("hello")));

  // "goodbye" should only match one
  let goodbye_builds = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    None,
    Some("goodbye"),
    None,
    50,
    0,
  )
  .await
  .expect("filter goodbye");
  assert_eq!(goodbye_builds.len(), 1);

  // Count matches
  let count = repo::builds::count_filtered(
    &pool,
    Some(eval.id),
    None,
    None,
    Some("hello"),
    None,
  )
  .await
  .expect("count hello");
  assert_eq!(count, 2);

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_list_filtered_with_kind_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "filter-kind").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  create_test_build(&pool, eval.id, "build", &drv, None).await;
  let effect = create_test_effect(&pool, eval.id, "effect").await;

  let effects = repo::builds::list_filtered(
    &pool,
    Some(eval.id),
    None,
    None,
    None,
    Some("effect"),
    50,
    0,
  )
  .await
  .expect("filter effects");
  assert_eq!(effects.len(), 1);
  assert_eq!(effects[0].id, effect.id);
  assert_eq!(effects[0].kind, BuildKind::Effect);
  assert!(
    !repo::builds::list_pending_in_scheduler_order_filtered(
      &pool,
      None,
      Some("effect"),
      50,
      0,
    )
    .await
    .expect("list build queue")
    .iter()
    .any(|build| build.id == effect.id)
  );
  assert!(
    !repo::builds::list_pending_for_systems(
      &pool,
      &["x86_64-linux".to_owned()],
    )
    .await
    .expect("list autoscaler demand")
    .iter()
    .any(|build| build.id == effect.id)
  );
  assert_eq!(
    repo::builds::count_filtered(
      &pool,
      Some(eval.id),
      None,
      None,
      None,
      Some("build"),
    )
    .await
    .expect("count builds"),
    1
  );

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_reset_orphaned() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "orphan").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  // Create and start a build, then set started_at far in the past to simulate
  // orphan
  let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let build =
    create_test_build(&pool, eval.id, "orphan-test", &drv, None).await;
  repo::builds::start(&pool, build.id).await.unwrap();

  // Set started_at to 2 hours ago to make it look orphaned
  let client = pool.get().await.unwrap();
  client
    .execute(
      "UPDATE builds SET started_at = NOW() - INTERVAL '2 hours' WHERE id = $1",
      &[&build.id],
    )
    .await
    .unwrap();

  // Reset orphaned with 1 hour threshold
  let reset_count = repo::builds::reset_orphaned(&pool, 3600)
    .await
    .expect("reset orphaned");
  assert!(reset_count >= 1);

  // Verify the build is back to pending
  let build = repo::builds::get(&pool, build.id).await.expect("get build");
  assert!(matches!(build.status, BuildStatus::Pending));
  assert!(build.started_at.is_none());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_reset_orphaned_preserves_quarantined_effects() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "orphan-effect").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "orphan-effect").await;
  let machine_id = create_test_agent(&pool).await;
  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start effect")
    .expect("claim effect");

  let client = pool.get().await.unwrap();
  client
    .execute(
      "UPDATE builds SET started_at = NOW() - INTERVAL '2 hours' WHERE id = $1",
      &[&effect.id],
    )
    .await
    .unwrap();
  drop(client);

  let message = circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR;
  assert!(
    repo::builds::quarantine_effect(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      message,
    )
    .await
    .expect("quarantine effect")
  );
  repo::builds::reset_orphaned(&pool, 3600)
    .await
    .expect("reset regular orphans");

  let effect = repo::builds::get(&pool, effect.id)
    .await
    .expect("reload quarantined effect");
  assert_eq!(effect.status, BuildStatus::Running);
  assert_eq!(effect.error_message.as_deref(), Some(message));
  assert!(effect.started_at.is_some());

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_runner_restart_quarantines_orphaned_effect_assignments() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-runner-restart").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let running = create_test_effect(&pool, eval.id, "running").await;
  let cancelled = create_test_effect(&pool, eval.id, "cancelled").await;
  let still_active = create_test_effect(&pool, eval.id, "active").await;

  for effect in [&running, &cancelled, &still_active] {
    repo::builds::start_with_agent(
      &pool,
      effect.id,
      create_test_agent(&pool).await,
    )
    .await
    .expect("start effect")
    .expect("claim effect");
  }
  repo::builds::cancel(&pool, cancelled.id)
    .await
    .expect("persist cancellation before simulated crash");

  let quarantined =
    repo::builds::quarantine_orphaned_effects(&pool, &[still_active.id])
      .await
      .expect("startup effect quarantine sweep");
  assert_eq!(quarantined, 2);

  for effect in [&running, &cancelled] {
    let effect = repo::builds::get(&pool, effect.id)
      .await
      .expect("reload orphaned effect");
    assert_eq!(
      effect.error_message.as_deref(),
      Some(circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR)
    );
    assert!(
      effect.agent_machine_id.is_some(),
      "quarantine must retain the persisted execution barrier"
    );
    let released = repo::builds::force_release_effect(&pool, effect.id)
      .await
      .expect("operator can recover a proven orphan");
    assert_eq!(released.status, BuildStatus::Cancelled);
    assert_eq!(released.agent_machine_id, None);
  }

  let active = repo::builds::get(&pool, still_active.id)
    .await
    .expect("reload live effect");
  assert!(active.error_message.is_none());
  assert_eq!(active.status, BuildStatus::Running);

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_reset_orphaned_excludes_active_builds() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "orphan-active").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let active_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let orphan_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let active =
    create_test_build(&pool, eval.id, "active", &active_drv, None).await;
  let orphan =
    create_test_build(&pool, eval.id, "orphan", &orphan_drv, None).await;

  repo::builds::start(&pool, active.id).await.unwrap();
  repo::builds::start(&pool, orphan.id).await.unwrap();

  let old_ids = vec![active.id, orphan.id];
  let client = pool.get().await.unwrap();
  client
    .execute(
      "UPDATE builds SET started_at = NOW() - INTERVAL '2 hours' WHERE id = \
       ANY($1)",
      &[&old_ids],
    )
    .await
    .unwrap();

  let reset_count =
    repo::builds::reset_orphaned_excluding(&pool, 3600, &[active.id], true)
      .await
      .expect("reset orphaned excluding active");
  assert!(reset_count >= 1);

  let active = repo::builds::get(&pool, active.id)
    .await
    .expect("reload active build");
  let orphan = repo::builds::get(&pool, orphan.id)
    .await
    .expect("reload orphan build");
  assert!(matches!(active.status, BuildStatus::Running));
  assert!(active.started_at.is_some());
  assert!(matches!(orphan.status, BuildStatus::Pending));
  assert!(orphan.started_at.is_none());

  let reset_count = repo::builds::reset_orphaned(&pool, 3600)
    .await
    .expect("reset remaining orphaned build");
  assert!(reset_count >= 1);

  let active = repo::builds::get(&pool, active.id)
    .await
    .expect("reload active build after full reset");
  assert!(matches!(active.status, BuildStatus::Pending));
  assert!(active.started_at.is_none());

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_reset_orphaned_keeps_agent_builds_for_reattach() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "orphan-agent").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let machine_id = uuid::Uuid::new_v4();
  repo::builder_sessions::register(
    &pool,
    repo::builder_sessions::RegisterSession {
      machine_id,
      name: "reattach-agent",
      hostname: "reattach-host",
      systems: &["x86_64-linux".to_owned()],
      supported_features: &[],
      mandatory_features: &[],
      speed_factor: 1.0,
      cpu_count: 1,
      max_jobs: 1,
      proto_version: "test",
      ephemeral: false,
      auth_kind: "token",
    },
  )
  .await
  .expect("register agent session");

  let agent_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let local_drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let on_agent =
    create_test_build(&pool, eval.id, "on-agent", &agent_drv, None).await;
  let local =
    create_test_build(&pool, eval.id, "local", &local_drv, None).await;
  repo::builds::start(&pool, on_agent.id).await.unwrap();
  repo::builds::start(&pool, local.id).await.unwrap();
  repo::builds::set_agent(&pool, on_agent.id, machine_id)
    .await
    .unwrap();

  let client = pool.get().await.unwrap();
  client
    .execute(
      "UPDATE builds SET started_at = NOW() - INTERVAL '2 hours' WHERE id = \
       ANY($1)",
      &[&vec![on_agent.id, local.id]],
    )
    .await
    .unwrap();

  repo::builds::reset_orphaned_excluding(&pool, 3600, &[], false)
    .await
    .expect("reset orphaned during the reattach grace");
  let status = async |id| repo::builds::get(&pool, id).await.unwrap().status;
  assert_eq!(status(on_agent.id).await, BuildStatus::Running);
  assert_eq!(status(local.id).await, BuildStatus::Pending);

  repo::builds::reset_orphaned_excluding(&pool, 3600, &[], true)
    .await
    .expect("reset orphaned after the grace");
  assert_eq!(status(on_agent.id).await, BuildStatus::Pending);

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
  let _ = client
    .execute("DELETE FROM builder_sessions WHERE machine_id = $1", &[
      &machine_id,
    ])
    .await;
}

#[tokio::test]
async fn test_build_cancel_cascade() {
  let Some(pool) = get_pool_with_size(1).await else {
    return;
  };

  let project = create_test_project(&pool, "cancel-cascade").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let drv1 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());
  let drv2 = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let parent = create_test_build(&pool, eval.id, "parent", &drv1, None).await;
  let child = create_test_build(&pool, eval.id, "child", &drv2, None).await;

  // child depends on parent
  repo::build_dependencies::create(&pool, child.id, parent.id)
    .await
    .expect("create dep");

  // Cancel parent should cascade to child
  let cancelled = tokio::time::timeout(
    Duration::from_secs(2),
    repo::builds::cancel_cascade(&pool, parent.id),
  )
  .await
  .expect("cancel cascade deadlocked")
  .expect("cancel cascade");

  assert!(!cancelled.is_empty());

  // Both should be cancelled
  let parent = repo::builds::get(&pool, parent.id).await.unwrap();
  let child = repo::builds::get(&pool, child.id).await.unwrap();
  assert!(matches!(parent.status, BuildStatus::Cancelled));
  assert!(matches!(child.status, BuildStatus::Cancelled));

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_dedup_by_drv_path() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "dedup").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let drv = format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple());

  let build = create_test_build(&pool, eval.id, "dedup-pkg", &drv, None).await;

  // Complete it
  repo::builds::start(&pool, build.id).await.unwrap();
  repo::builds::complete(
    &pool,
    build.id,
    BuildStatus::Succeeded,
    None,
    None,
    None,
  )
  .await
  .unwrap();

  // Check single dedup
  let existing = repo::builds::get_completed_by_drv_path(&pool, &drv)
    .await
    .expect("dedup check");
  assert!(existing.is_some());
  assert_eq!(existing.unwrap().id, build.id);

  // Check batch dedup
  let batch =
    repo::builds::get_completed_by_drv_paths(&pool, std::slice::from_ref(&drv))
      .await
      .expect("batch dedup");
  assert!(batch.contains_key(&drv));

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_completed_effects_are_never_reused_as_builds() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-dedup").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "publish").await;
  let machine_id = create_test_agent(&pool).await;

  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .unwrap()
    .expect("claim effect");
  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      None,
    )
    .await
    .expect("record Effect outcome")
  );
  assert!(
    repo::builds::finalize_assigned_effect_attempt(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      None,
      None,
    )
    .await
    .expect("finalize Effect metadata")
  );

  assert!(
    repo::builds::complete(
      &pool,
      effect.id,
      BuildStatus::Failed,
      None,
      None,
      Some("generic completion must not rewrite Effects"),
    )
    .await
    .expect("complete query")
    .is_none(),
    "the unguarded regular-build completion path must reject Effects"
  );
  let completed = repo::builds::get(&pool, effect.id)
    .await
    .expect("reload completed Effect");
  assert_eq!(completed.status, BuildStatus::Succeeded);
  assert_eq!(completed.agent_machine_id, Some(machine_id));

  assert!(
    repo::builds::get_completed_by_drv_path(&pool, &effect.drv_path)
      .await
      .expect("single dedup lookup")
      .is_none()
  );
  assert!(
    repo::builds::get_completed_by_drv_paths(
      &pool,
      std::slice::from_ref(&effect.drv_path),
    )
    .await
    .expect("batch dedup lookup")
    .is_empty()
  );

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_build_outputs_crud() {
  let Some(pool) = get_pool().await else {
    return;
  };

  // Create project, jobset, evaluation, build
  let project = create_test_project(&pool, "test-project").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let build =
    create_test_build(&pool, eval.id, "test-job", "/nix/store/test.drv", None)
      .await;

  // Create outputs
  let _out1 = repo::build_outputs::create(
    &pool,
    build.id,
    "out",
    Some("/nix/store/abc-result"),
  )
  .await
  .expect("create output 1");

  let _out2 = repo::build_outputs::create(
    &pool,
    build.id,
    "dev",
    Some("/nix/store/def-result-dev"),
  )
  .await
  .expect("create output 2");

  // List outputs for build
  let outputs = repo::build_outputs::list_for_build(&pool, build.id)
    .await
    .expect("list outputs");
  assert_eq!(outputs.len(), 2);
  assert_eq!(outputs[0].name, "dev"); // Alphabetical order
  assert_eq!(outputs[1].name, "out");

  // Find by path
  let found = repo::build_outputs::find_by_path(&pool, "/nix/store/abc-result")
    .await
    .expect("find by path");
  assert_eq!(found.len(), 1);
  assert_eq!(found[0].build, build.id);
  assert_eq!(found[0].name, "out");

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_build_outputs_cascade_delete() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "test-project").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let build =
    create_test_build(&pool, eval.id, "test-job", "/nix/store/test.drv", None)
      .await;

  repo::build_outputs::create(&pool, build.id, "out", Some("/nix/store/abc"))
    .await
    .expect("create output");

  // Delete build
  repo::builds::delete(&pool, build.id)
    .await
    .expect("delete build");

  // Verify outputs cascade deleted
  let outputs = repo::build_outputs::list_for_build(&pool, build.id)
    .await
    .expect("list outputs after delete");
  assert_eq!(outputs.len(), 0);

  // Cleanup
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_cache_gc_combines_age_and_size_rules_without_over_deleting() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let suffix = uuid::Uuid::new_v4().simple().to_string();
  let entries = [
    (format!("/nix/store/{suffix}-aged"), 40_i64, 100_i64, None),
    (format!("/nix/store/{suffix}-lru"), 60, 100, Some(20_i64)),
    (format!("/nix/store/{suffix}-middle"), 60, 10, None),
    (format!("/nix/store/{suffix}-newest"), 60, 1, None),
  ];

  for (store_path, bytes, created_days_ago, fetched_days_ago) in &entries {
    repo::narinfo_cache::upsert(&pool, repo::narinfo_cache::UpsertNarInfo {
      store_path,
      nar_hash: "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size: *bytes,
      file_hash: Some(
        "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
      ),
      file_size: Some(*bytes),
      compression: "zstd",
      url: &format!(
        "nar/{}.nar.zst",
        store_path.trim_start_matches("/nix/store/")
      ),
      deriver: None,
      references: &[],
      sig: None,
      ca: None,
      build_id: None,
      project_id: None,
      storage: repo::narinfo_cache::NarStorage::S3,
    })
    .await
    .expect("seed uploaded NAR");

    let client = pool.get().await.expect("get database client");
    client
      .execute(
        "UPDATE narinfo_cache SET created_at = NOW() - ($1::bigint * INTERVAL \
         '1 day'), last_fetched_at = CASE WHEN $2::bigint IS NULL THEN NULL \
         ELSE NOW() - ($2::bigint * INTERVAL '1 day') END WHERE store_path = \
         $3",
        &[created_days_ago, fetched_days_ago, store_path],
      )
      .await
      .expect("age uploaded NAR");
  }

  let cutoff =
    jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * 30);
  let age_candidates = repo::narinfo_cache::list_gc_candidates(
    &pool,
    repo::narinfo_cache::NarStorage::S3,
    Some(cutoff),
    None,
    None,
  )
  .await
  .expect("select age-based cache GC candidates");
  assert_eq!(
    age_candidates
      .iter()
      .map(|candidate| candidate.store_path.as_str())
      .collect::<Vec<_>>(),
    [entries[0].0.as_str()]
  );

  let candidates = repo::narinfo_cache::list_gc_candidates(
    &pool,
    repo::narinfo_cache::NarStorage::S3,
    Some(cutoff),
    Some(120),
    Some(60),
  )
  .await
  .expect("select cache GC candidates");
  assert_eq!(
    candidates
      .iter()
      .map(|candidate| candidate.store_path.as_str())
      .collect::<Vec<_>>(),
    [
      entries[0].0.as_str(),
      entries[1].0.as_str(),
      entries[2].0.as_str(),
    ]
  );

  let selected_paths = candidates
    .into_iter()
    .map(|candidate| candidate.store_path)
    .collect::<Vec<_>>();
  assert_eq!(
    repo::narinfo_cache::delete_gc_candidates(
      &pool,
      repo::narinfo_cache::NarStorage::S3,
      &selected_paths,
    )
    .await
    .expect("delete selected cache entries"),
    3
  );
  assert!(
    repo::narinfo_cache::list_gc_candidates(
      &pool,
      repo::narinfo_cache::NarStorage::S3,
      None,
      Some(120),
      Some(60),
    )
    .await
    .expect("recheck cache size policy")
    .is_empty()
  );

  let remaining = vec![entries[3].0.clone()];
  repo::narinfo_cache::delete_gc_candidates(
    &pool,
    repo::narinfo_cache::NarStorage::S3,
    &remaining,
  )
  .await
  .expect("clean up remaining cache entry");
}

#[tokio::test]
async fn test_declarative_projects_are_reconciled_authoritatively() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let suffix = uuid::Uuid::new_v4();
  let kept_name = format!("decl-kept-{suffix}");
  let removed_name = format!("decl-removed-{suffix}");
  let mutable_name = format!("decl-mutable-{suffix}");
  let unmanaged = create_test_project(&pool, "unmanaged").await;
  let initial: DeclarativeConfig = toml::from_str(&format!(
    r#"
      allow_runtime_mutation = true

      [[projects]]
      name = "{kept_name}"
      repository_url = "https://example.com/kept"
      allow_runtime_mutation = false

      [[projects.jobsets]]
      name = "keep"
      nix_expression = "packages"

      [[projects.jobsets]]
      name = "remove"
      nix_expression = "checks"

      [[projects]]
      name = "{removed_name}"
      repository_url = "https://example.com/removed"
      allow_runtime_mutation = false

      [[projects]]
      name = "{mutable_name}"
      repository_url = "https://example.com/mutable"
      allow_runtime_mutation = true

      [[projects.jobsets]]
      name = "declared"
      nix_expression = "packages"
    "#
  ))
  .expect("parse initial declarative config");

  circus_common::bootstrap::run(&pool, &initial, None)
    .await
    .expect("apply initial declarative config");
  let kept = repo::projects::get_by_name(&pool, &kept_name)
    .await
    .expect("get declarative project");
  assert!(kept.managed_declaratively);
  assert_eq!(
    repo::jobsets::list_for_project(&pool, kept.id, 10, 0)
      .await
      .expect("list initial jobsets")
      .len(),
    2
  );
  let mutable = repo::projects::get_by_name(&pool, &mutable_name)
    .await
    .expect("get mutable declarative project");
  assert_eq!(mutable.allow_runtime_mutation, Some(true));
  create_test_jobset(&pool, mutable.id).await;

  let updated: DeclarativeConfig = toml::from_str(&format!(
    r#"
      allow_runtime_mutation = true

      [[projects]]
      name = "{kept_name}"
      repository_url = "https://example.com/kept"
      allow_runtime_mutation = false

      [[projects.jobsets]]
      name = "keep"
      nix_expression = "packages"

      [[projects]]
      name = "{mutable_name}"
      repository_url = "https://example.com/mutable"
      allow_runtime_mutation = true

      [[projects.jobsets]]
      name = "declared"
      nix_expression = "packages"
    "#
  ))
  .expect("parse updated declarative config");
  circus_common::bootstrap::run(&pool, &updated, None)
    .await
    .expect("reconcile declarative config");

  assert!(
    repo::projects::get_by_name(&pool, &removed_name)
      .await
      .is_err()
  );
  assert!(repo::projects::get(&pool, unmanaged.id).await.is_ok());
  assert_eq!(
    repo::jobsets::list_for_project(&pool, kept.id, 10, 0)
      .await
      .expect("list reconciled jobsets")
      .iter()
      .map(|jobset| jobset.name.as_str())
      .collect::<Vec<_>>(),
    ["keep"]
  );
  assert_eq!(
    repo::jobsets::list_for_project(&pool, mutable.id, 10, 0)
      .await
      .expect("list mutable project jobsets")
      .len(),
    2
  );

  let mut omitted = updated.clone();
  omitted.allow_runtime_mutation = false;
  omitted.projects.retain(|project| project.name == kept_name);
  circus_common::bootstrap::run(&pool, &omitted, None)
    .await
    .expect("omit mutable declarative project");
  assert!(repo::projects::get(&pool, mutable.id).await.is_ok());

  repo::projects::delete(&pool, kept.id)
    .await
    .expect("delete declarative project");
  repo::projects::delete(&pool, unmanaged.id)
    .await
    .expect("delete unmanaged project");
  repo::projects::delete(&pool, mutable.id)
    .await
    .expect("delete mutable declarative project");
}

#[tokio::test]
async fn effect_completion_event_is_atomic_and_revision_guarded() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project = create_test_project(&pool, "effect-completion-event").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let effect = create_test_effect(&pool, eval.id, "deploy").await;
  let machine_id = create_test_agent(&pool).await;
  let claimed = repo::builds::start_with_agent(&pool, effect.id, machine_id)
    .await
    .expect("start effect")
    .expect("claim effect");

  assert!(
    repo::effect_completion_events::list_pending(&pool, 100)
      .await
      .expect("list before completion")
      .into_iter()
      .all(|event| event.build.id != effect.id)
  );
  assert!(
    repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      Some("agent result"),
    )
    .await
    .expect("record effect result")
  );

  let initial = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list completion events")
    .into_iter()
    .find(|event| event.build.id == effect.id)
    .expect("effect completion event");
  assert_eq!(initial.attempt, claimed.retry_count);
  assert_eq!(initial.revision, 1);
  assert_eq!(initial.build.status, BuildStatus::Succeeded);
  assert_eq!(initial.build.error_message.as_deref(), Some("agent result"));

  assert!(
    !repo::builds::record_assigned_effect_outcome(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Failed,
      Some("late duplicate"),
    )
    .await
    .expect("reject duplicate result")
  );
  assert!(
    repo::builds::finalize_assigned_effect_attempt(
      &pool,
      effect.id,
      machine_id,
      claimed.retry_count,
      BuildStatus::Succeeded,
      Some("/var/log/circus/effect.log"),
      None,
    )
    .await
    .expect("finalize effect metadata")
  );

  let finalized = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list finalized event")
    .into_iter()
    .find(|event| event.build.id == effect.id)
    .expect("finalized effect event");
  assert_eq!(finalized.revision, initial.revision);

  let client = pool.get().await.expect("get event refresh client");
  assert_eq!(
    client
      .execute(
        "UPDATE builds
         SET status = 'failed', error_message = 'refreshed terminal state'
         WHERE id = $1",
        &[&effect.id],
      )
      .await
      .expect("refresh terminal state"),
    1
  );
  drop(client);

  let refreshed = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list refreshed event")
    .into_iter()
    .find(|event| event.build.id == effect.id)
    .expect("refreshed effect event");
  assert_eq!(refreshed.revision, initial.revision + 1);
  assert_eq!(refreshed.build.status, BuildStatus::Failed);
  assert_eq!(
    refreshed.build.error_message.as_deref(),
    Some("refreshed terminal state")
  );
  assert!(
    !repo::effect_completion_events::ack(
      &pool,
      effect.id,
      initial.attempt,
      initial.revision,
    )
    .await
    .expect("reject stale event acknowledgement")
  );
  assert!(
    repo::effect_completion_events::ack(
      &pool,
      effect.id,
      refreshed.attempt,
      refreshed.revision,
    )
    .await
    .expect("acknowledge exact event revision")
  );

  let client = pool.get().await.expect("get post-ack refresh client");
  assert_eq!(
    client
      .execute(
        "UPDATE builds
         SET status = 'succeeded', error_message = 'post-ack terminal repair'
         WHERE id = $1",
        &[&effect.id],
      )
      .await
      .expect("refresh terminal state after acknowledgement"),
    1
  );
  drop(client);

  let reopened = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list reopened event")
    .into_iter()
    .find(|event| event.build.id == effect.id)
    .expect("post-ack repair must reopen completion event");
  assert_eq!(reopened.revision, refreshed.revision + 1);
  assert_eq!(reopened.build.status, BuildStatus::Succeeded);
  assert!(
    !repo::effect_completion_events::ack(
      &pool,
      effect.id,
      reopened.attempt,
      refreshed.revision,
    )
    .await
    .expect("reject superseded acknowledged revision")
  );
  assert!(
    repo::effect_completion_events::ack(
      &pool,
      effect.id,
      reopened.attempt,
      reopened.revision,
    )
    .await
    .expect("acknowledge reopened event revision")
  );
  assert!(
    repo::effect_completion_events::list_pending(&pool, 100)
      .await
      .expect("list after acknowledgement")
      .into_iter()
      .all(|event| event.build.id != effect.id)
  );

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn effect_completion_trigger_waits_for_execution_release() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project =
    create_test_project(&pool, "effect-completion-transitions").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;

  let pending = create_test_effect(&pool, eval.id, "pending-cancel").await;
  repo::builds::cancel(&pool, pending.id)
    .await
    .expect("cancel pending effect");

  let assigned = create_test_effect(&pool, eval.id, "assigned-cancel").await;
  let machine_id = create_test_agent(&pool).await;
  let assigned_attempt =
    repo::builds::start_with_agent(&pool, assigned.id, machine_id)
      .await
      .expect("start assigned effect")
      .expect("claim assigned effect")
      .retry_count;
  repo::builds::cancel(&pool, assigned.id)
    .await
    .expect("cancel assigned effect");

  let before_ack = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list events before acknowledgement");
  assert!(before_ack.iter().any(|event| event.build.id == pending.id));
  assert!(before_ack.iter().all(|event| event.build.id != assigned.id));

  assert!(
    repo::builds::acknowledge_effect_stopped(
      &pool,
      assigned.id,
      machine_id,
      assigned_attempt,
    )
    .await
    .expect("acknowledge assigned effect stopped")
  );

  let quarantined = create_test_effect(&pool, eval.id, "force-released").await;
  let quarantined_attempt =
    repo::builds::start_with_agent(&pool, quarantined.id, machine_id)
      .await
      .expect("start quarantined effect")
      .expect("claim quarantined effect")
      .retry_count;
  assert!(
    repo::builds::quarantine_effect(
      &pool,
      quarantined.id,
      machine_id,
      quarantined_attempt,
      circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR,
    )
    .await
    .expect("quarantine effect")
  );
  repo::builds::force_release_effect(&pool, quarantined.id)
    .await
    .expect("force release quarantined effect");

  let events = repo::effect_completion_events::list_pending(&pool, 100)
    .await
    .expect("list terminal effect events");
  for build_id in [pending.id, assigned.id, quarantined.id] {
    let event = events
      .iter()
      .find(|event| event.build.id == build_id)
      .expect("terminal transition must enqueue an event");
    assert_eq!(event.build.status, BuildStatus::Cancelled);
  }

  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_claim_unnotified_created_handles_top_level_and_adopted_deps() {
  use repo::builds;
  let Some(pool) = get_pool().await else { return };
  let project = create_test_project(&pool, "created-notify").await;
  let jobset = create_test_jobset(&pool, project.id).await;
  let eval = create_test_eval(&pool, jobset.id).await;
  let mk = |name: &str, agg: bool| {
    CreateBuild {
      evaluation_id: eval.id,
      job_name: name.to_owned(),
      drv_path: format!(
        "/nix/store/{}-{name}.drv",
        uuid::Uuid::new_v4().simple()
      ),
      system: Some("x86_64-linux".to_owned()),
      is_aggregate: Some(agg),
      ..Default::default()
    }
  };

  let top = builds::create(&pool, mk("app", false)).await.unwrap();
  let _agg = builds::create(&pool, mk("all", true)).await.unwrap();
  let dep_name = format!("{DEPENDENCY_JOB_PREFIX}lib");
  let dep = builds::create(&pool, mk(&dep_name, false)).await.unwrap();
  let cached = builds::create(&pool, mk("cached", false)).await.unwrap();
  builds::complete(&pool, cached.id, BuildStatus::Succeeded, None, None, None)
    .await
    .unwrap();

  let claimed = builds::claim_unnotified_created(&pool, 64).await.unwrap();
  assert_eq!(claimed.iter().map(|b| b.id).collect::<Vec<_>>(), vec![
    top.id
  ]);
  assert!(
    builds::claim_unnotified_created(&pool, 64)
      .await
      .unwrap()
      .is_empty()
  );

  builds::complete(&pool, dep.id, BuildStatus::Succeeded, None, None, None)
    .await
    .unwrap();
  let mut c = pool.get().await.unwrap();
  let tx = c.transaction().await.unwrap();
  builds::adopt_dependency_in_transaction(&tx, dep.id, &mk("lib", false))
    .await
    .unwrap();
  tx.commit().await.unwrap();

  let adopted = builds::claim_unnotified_created(&pool, 64).await.unwrap();
  assert_eq!(adopted.len(), 1);
  assert_eq!(
    (
      adopted[0].id,
      adopted[0].job_name.as_str(),
      adopted[0].status
    ),
    (dep.id, "lib", BuildStatus::Succeeded)
  );
  let _ = repo::projects::delete(&pool, project.id).await;
}

#[tokio::test]
async fn test_distributed_eval_leases_fencing_and_poll_claims() {
  use repo::{evaluations as ev, jobsets, projects};
  let Some(pool) = get_pool().await else { return };
  let p = create_test_project(&pool, "dist-eval").await;

  assert!(
    projects::try_claim_discovery(&pool, p.id, 60.0)
      .await
      .unwrap()
  );
  assert!(
    !projects::try_claim_discovery(&pool, p.id, 60.0)
      .await
      .unwrap()
  );

  let base = create_test_jobset(&pool, p.id).await;
  let js = jobsets::update(&pool, base.id, UpdateJobset {
    check_interval: Some(60),
    trigger_mode: Some(JobsetTriggerMode::Interval),
    path_filters: None,
    ..Default::default()
  })
  .await
  .unwrap();

  let (c1, c2) = tokio::join!(
    jobsets::try_claim_poll(&pool, js.id),
    jobsets::try_claim_poll(&pool, js.id),
  );
  assert_eq!(usize::from(c1.unwrap()) + usize::from(c2.unwrap()), 1);

  let id = create_test_eval(&pool, js.id).await.id;
  let c = pool.get().await.unwrap();
  c.execute(
    "UPDATE jobsets SET last_checked_at = NOW() - INTERVAL '1 hour' WHERE id \
     = $1",
    &[&js.id],
  )
  .await
  .unwrap();
  assert!(!jobsets::try_claim_poll(&pool, js.id).await.unwrap());

  let (a, b) = tokio::join!(
    ev::try_claim(&pool, id, "eval-a", 90.0, false),
    ev::try_claim(&pool, id, "eval-b", 90.0, false),
  );
  let winners = [a.unwrap(), b.unwrap()]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
  assert_eq!(winners.len(), 1);
  let t1 = winners[0].claim_token.unwrap();
  assert!(winners[0].claimed_by.is_some());

  let bad = uuid::Uuid::new_v4();
  assert!(!ev::renew_lease(&pool, id, bad, 90.0).await.unwrap());
  assert!(!ev::set_inputs_hash(&pool, id, bad, "bad").await.unwrap());
  assert!(!ev::set_commit_subject(&pool, id, bad, "bad").await.unwrap());
  assert!(
    !ev::set_progress(&pool, id, bad, Some(1), Some(2))
      .await
      .unwrap()
  );
  let stale_fin =
    ev::finish_running(&pool, id, bad, EvaluationStatus::Failed, Some("s"))
      .await
      .unwrap();
  assert!(stale_fin.is_none());
  assert!(!ev::discard_filtered_running(&pool, id, bad).await.unwrap());
  assert!(ev::renew_lease(&pool, id, t1, 90.0).await.unwrap());
  assert!(ev::set_inputs_hash(&pool, id, t1, "good").await.unwrap());

  c.execute(
    "UPDATE evaluations SET lease_expires_at = NOW() - INTERVAL '5 seconds' \
     WHERE id = $1",
    &[&id],
  )
  .await
  .unwrap();
  drop(c);
  let swept = ev::sweep_orphaned(&pool, 86400.0).await.unwrap();
  assert!(
    swept
      .iter()
      .any(|e| e.id == id && e.status == EvaluationStatus::Pending)
  );

  let t2 = ev::try_claim(&pool, id, "eval-c", 90.0, false)
    .await
    .unwrap()
    .unwrap()
    .claim_token
    .unwrap();
  assert_ne!(t1, t2);

  let mut c = pool.get().await.unwrap();
  let tx = c.transaction().await.unwrap();
  assert!(!ev::lock_running(&tx, id, t1).await.unwrap());
  assert!(ev::lock_running(&tx, id, t2).await.unwrap());
  assert!(
    ev::finish_running_in_transaction(
      &tx,
      id,
      t2,
      EvaluationStatus::Completed,
      None
    )
    .await
    .unwrap()
  );
  tx.commit().await.unwrap();

  let (e1, e2) = tokio::join!(
    ev::try_claim(&pool, id, "eval-a", 90.0, true),
    ev::try_claim(&pool, id, "eval-b", 90.0, true),
  );
  assert_eq!([e1.unwrap(), e2.unwrap()].into_iter().flatten().count(), 1);
  let _ = projects::delete(&pool, p.id).await;
}
