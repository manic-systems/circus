//! Integration tests for API endpoints.
//! Requires `TEST_DATABASE_URL` to be set.
#![expect(clippy::unwrap_used, clippy::print_stdout, reason = "Fine in tests")]

use axum::{
  body::Body,
  http::{Request, StatusCode},
};
use circus_common::models::BinaryCacheUpstreams;
use data_encoding::HEXLOWER;
use tower::ServiceExt;

const ADMIN_TOKEN: &str = "circus_test_admin";
const READ_TOKEN: &str = "circus_test_read";

async fn get_pool() -> Option<circus_common::PgPool> {
  static CRYPTO: std::sync::Once = std::sync::Once::new();
  CRYPTO.call_once(|| {
    circus_common::install_crypto_provider()
      .expect("install aws-lc-rs crypto provider");
  });

  let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
    println!("Skipping API test: TEST_DATABASE_URL not set");
    return None;
  };

  // Each test process gets its own database so suite runs cannot pollute
  // data-sensitive tests. nextest runs one process per test.
  let url = per_process_database_url(&url)?;
  circus_migrations::run_migrations(&url)
    .await
    .expect("test database migration failed");

  circus_common::db::build_pool(&url, 5).ok()
}

fn per_process_database_url(url: &str) -> Option<String> {
  let mut parsed = url::Url::parse(url).ok()?;
  let dbname = parsed.path().trim_start_matches('/').to_owned();
  parsed.set_path(&format!("/{dbname}_p{}", std::process::id()));
  Some(parsed.to_string())
}

fn build_app(pool: circus_common::PgPool) -> axum::Router {
  let config = circus_config::Config::default();
  let state = circus_server::state::AppState {
    pool,
    nix_store: circus_server::state::NixStore::new(
      config.nix.store_dir.clone(),
    )
    .unwrap(),
    config: config.clone(),
    sessions: std::sync::Arc::new(dashmap::DashMap::new()),
    narinfo_cache: circus_server::state::AppState::new_narinfo_cache(),
    http_client: reqwest::Client::new(),
    csrf_secret: std::sync::Arc::new([0u8; 32]),
    email_regex: None,
    cache_traffic: std::sync::Arc::new(dashmap::DashMap::new()),
    cache_public_key: None,
    oidc_providers: circus_server::routes::oidc::OidcProviders::default(),
  };
  circus_server::routes::router(state, &config).unwrap()
}

#[tokio::test]
async fn test_router_no_duplicate_routes() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let config = circus_config::Config::default();
  let state = circus_server::state::AppState {
    pool,
    nix_store: circus_server::state::NixStore::new(
      config.nix.store_dir.clone(),
    )
    .unwrap(),
    config: config.clone(),
    sessions: std::sync::Arc::new(dashmap::DashMap::new()),
    narinfo_cache: circus_server::state::AppState::new_narinfo_cache(),
    http_client: reqwest::Client::new(),
    csrf_secret: std::sync::Arc::new([0u8; 32]),
    email_regex: None,
    cache_traffic: std::sync::Arc::new(dashmap::DashMap::new()),
    cache_public_key: None,
    oidc_providers: circus_server::routes::oidc::OidcProviders::default(),
  };

  let _app = circus_server::routes::router(state, &config).unwrap();
}

fn build_app_with_config(
  pool: circus_common::PgPool,
  config: &circus_config::Config,
) -> axum::Router {
  let state = circus_server::state::AppState {
    pool,
    nix_store: circus_server::state::NixStore::new(
      config.nix.store_dir.clone(),
    )
    .unwrap(),
    config: config.clone(),
    sessions: std::sync::Arc::new(dashmap::DashMap::new()),
    narinfo_cache: circus_server::state::AppState::new_narinfo_cache(),
    http_client: reqwest::Client::new(),
    csrf_secret: std::sync::Arc::new([0u8; 32]),
    email_regex: None,
    cache_traffic: std::sync::Arc::new(dashmap::DashMap::new()),
    cache_public_key: None,
    oidc_providers: circus_server::routes::oidc::OidcProviders::default(),
  };
  circus_server::routes::router(state, config).unwrap()
}

fn build_app_public_reads(pool: circus_common::PgPool) -> axum::Router {
  let mut config = circus_config::Config::default();
  config.server.require_api_key_for_reads = false;
  build_app_with_config(pool, &config)
}

async fn ensure_api_key(
  pool: &circus_common::PgPool,
  token: &str,
  role: circus_common::roles::GlobalRole,
) {
  use sha2::Digest;

  let mut hasher = sha2::Sha256::new();
  hasher.update(token.as_bytes());
  let key_hash = HEXLOWER.encode(&hasher.finalize());
  let _ =
    circus_common::repo::api_keys::upsert(pool, token, &key_hash, role).await;
}

async fn build_app_with_admin_key(pool: circus_common::PgPool) -> axum::Router {
  ensure_api_key(&pool, ADMIN_TOKEN, circus_common::roles::GlobalRole::Admin)
    .await;
  build_app(pool)
}

/// A unique 32-char Nix base32 hash for cache tests. A raw uuid hex string is
/// only occasionally valid Nix base32 (the alphabet excludes `e`), which made
/// the cache serve tests flaky, so map that one invalid hex char.
fn unique_nix_hash() -> String {
  uuid::Uuid::new_v4().simple().to_string().replace('e', "z")
}

async fn create_test_project(pool: &circus_common::PgPool) -> uuid::Uuid {
  circus_common::repo::projects::create(pool, circus_common::CreateProject {
    name:            format!("security-test-{}", uuid::Uuid::new_v4()),
    repository_url:  "https://github.com/test/repo".to_string(),
    cache_enabled:   true,
    cache_url:       None,
    cache_upstreams: BinaryCacheUpstreams::default(),
    description:     None,
  })
  .await
  .unwrap()
  .id
}

async fn create_push_jobset(
  pool: &circus_common::PgPool,
  project_id: uuid::Uuid,
  name: &str,
  branch: Option<&str>,
  branch_pattern: Option<&str>,
  tag_pattern: Option<&str>,
) -> circus_common::Jobset {
  circus_common::repo::jobsets::create(pool, circus_common::CreateJobset {
    project_id,
    name: name.to_owned(),
    nix_expression: ".".to_owned(),
    enabled: Some(true),
    flake_mode: Some(true),
    check_interval: Some(300),
    trigger_mode: None,
    branch: branch.map(str::to_owned),
    branch_pattern: branch_pattern.map(str::to_owned),
    tag_pattern: tag_pattern.map(str::to_owned),
    scheduling_shares: None,
    state: None,
    keep_nr: None,
    systems: None,
    only_build_latest: None,
    path_filters: None,
    build_timeout: None,
  })
  .await
  .expect("create push jobset")
}

async fn create_test_agent(pool: &circus_common::PgPool) -> uuid::Uuid {
  let machine_id = uuid::Uuid::new_v4();
  let name = format!("api-effect-agent-{machine_id}");
  let systems = vec!["x86_64-linux".to_owned()];
  circus_common::repo::builder_sessions::register(
    pool,
    circus_common::repo::builder_sessions::RegisterSession {
      machine_id,
      name: &name,
      hostname: "api-effect-agent.test",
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
  .expect("register API test agent");
  machine_id
}

fn github_webhook_signature(secret: &str, body: &[u8]) -> String {
  use hmac::{Hmac, KeyInit, Mac};
  use sha2::Sha256;

  let mut mac =
    Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC key");
  mac.update(body);
  format!("sha256={}", HEXLOWER.encode(&mac.finalize().into_bytes()))
}

// API endpoint tests

#[tokio::test]
async fn force_releasing_an_outcome_unknown_effect_is_admin_and_explicit() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_id = create_test_project(&pool).await;
  let jobset = create_push_jobset(
    &pool,
    project_id,
    "force-release",
    Some("main"),
    None,
    None,
  )
  .await;
  let evaluation = circus_common::repo::evaluations::create(
    &pool,
    circus_common::CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    "a".repeat(40),
      pr_number:      None,
      pr_head_branch: Some("main".into()),
      pr_base_branch: Some("main".into()),
      pr_action:      None,
    },
  )
  .await
  .unwrap();
  let effect =
    circus_common::repo::builds::create(&pool, circus_common::CreateBuild {
      evaluation_id: evaluation.id,
      job_name: "deploy".into(),
      drv_path: format!("/nix/store/{}.drv", uuid::Uuid::new_v4().simple()),
      system: Some("x86_64-linux".into()),
      kind: circus_common::BuildKind::Effect,
      ..Default::default()
    })
    .await
    .unwrap();
  let machine_id = create_test_agent(&pool).await;
  let claimed =
    circus_common::repo::builds::start_with_agent(&pool, effect.id, machine_id)
      .await
      .unwrap()
      .expect("claim effect");
  circus_common::repo::builds::quarantine_effect(
    &pool,
    effect.id,
    machine_id,
    claimed.retry_count,
    circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR,
  )
  .await
  .unwrap();

  ensure_api_key(
    &pool,
    READ_TOKEN,
    circus_common::roles::GlobalRole::ReadOnly,
  )
  .await;
  ensure_api_key(&pool, ADMIN_TOKEN, circus_common::roles::GlobalRole::Admin)
    .await;
  let app = build_app(pool.clone());
  let uri = format!("/api/v1/builds/{}/force-release-effect", effect.id);

  let forbidden = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(&uri)
        .header("authorization", format!("Bearer {READ_TOKEN}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"acknowledge_outcome_unknown":true}"#))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

  let unacknowledged = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(&uri)
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"acknowledge_outcome_unknown":false}"#))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(unacknowledged.status(), StatusCode::BAD_REQUEST);

  let released = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(&uri)
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"acknowledge_outcome_unknown":true}"#))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(released.status(), StatusCode::OK);

  let released = circus_common::repo::builds::get(&pool, effect.id)
    .await
    .unwrap();
  assert_eq!(released.status, circus_common::BuildStatus::Cancelled);
  assert_eq!(released.agent_machine_id, None);
  assert_eq!(
    released.error_message.as_deref(),
    Some(circus_common::EFFECT_OUTCOME_UNKNOWN_ERROR)
  );
  assert!(
    circus_common::repo::builds::restart(&pool, effect.id)
      .await
      .is_ok()
  );

  circus_common::repo::projects::delete(&pool, project_id)
    .await
    .unwrap();
}

#[tokio::test]
async fn test_health_endpoint() {
  let Some(pool) = get_pool().await else {
    return;
  };

  for service in [
    circus_common::service_heartbeat::SERVICE_EVALUATOR,
    circus_common::service_heartbeat::SERVICE_QUEUE_RUNNER,
  ] {
    circus_common::service_heartbeat::record(&pool, service, 60, None)
      .await
      .expect("seed heartbeat");
  }

  let app = build_app(pool);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/health")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["status"], "ok");
  assert_eq!(json["database"], true);
}

#[tokio::test]
async fn test_headless_mode_keeps_api_and_health_but_disables_ui() {
  let Some(pool) = get_pool().await else {
    return;
  };

  for service in [
    circus_common::service_heartbeat::SERVICE_EVALUATOR,
    circus_common::service_heartbeat::SERVICE_QUEUE_RUNNER,
  ] {
    circus_common::service_heartbeat::record(&pool, service, 60, None)
      .await
      .expect("seed heartbeat");
  }

  let mut config = circus_config::Config::default();
  config.ui.enabled = false;
  config.server.require_api_key_for_reads = false;
  let app = build_app_with_config(pool, &config);

  let health = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/health")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(health.status(), StatusCode::OK);

  let overview = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/operator/overview")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(overview.status(), StatusCode::OK);

  let root = app
    .clone()
    .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(root.status(), StatusCode::NOT_FOUND);

  let css = app
    .oneshot(
      Request::builder()
        .uri("/static/style.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(css.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_full_mode_serves_ui_and_static_assets() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);
  let root = app
    .clone()
    .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(root.status(), StatusCode::OK);

  let css = app
    .oneshot(
      Request::builder()
        .uri("/static/style.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(css.status(), StatusCode::OK);
}

#[tokio::test]
async fn dashboard_shows_inherited_channels_until_overridden() {
  use circus_common::models::{CreateNotificationConfig, NotificationType};

  let Some(pool) = get_pool().await else {
    return;
  };
  ensure_api_key(&pool, ADMIN_TOKEN, circus_common::roles::GlobalRole::Admin)
    .await;
  let project_id = create_test_project(&pool).await;
  let mut config = circus_config::Config::default();
  config.ui.global_channels = vec![NotificationType::GiteaStatus];
  let app = build_app_with_config(pool.clone(), &config);
  let login = app
    .clone()
    .oneshot(
      Request::post("/login")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(format!("api_key={ADMIN_TOKEN}")))
        .unwrap(),
    )
    .await
    .unwrap();
  let cookie = login.headers()["set-cookie"]
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap();
  let page = || {
    async {
      let response = app
        .clone()
        .oneshot(
          Request::get(format!("/project/{project_id}/notifications"))
            .header("cookie", cookie)
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
      assert_eq!(response.status(), StatusCode::OK);
      let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
      String::from_utf8(body.to_vec()).unwrap()
    }
  };
  let html = page().await;
  assert!(html.contains("Inherited channels"));
  assert!(html.contains("<code>gitea_status</code>"));
  assert!(!html.contains("No notification configs yet."));
  assert!(!html.contains("/delete"));

  circus_common::repo::notification_configs::create(&pool, CreateNotificationConfig {
    project_id,
    notification_type: NotificationType::ForgejoStatus,
    config: serde_json::json!({"base_url": "https://codeberg.org", "token": "private-test-token"}),
  }).await.unwrap();
  let html = page().await;
  assert!(!html.contains("Inherited channels"));
  assert!(html.contains("Project channels"));
  assert!(!html.contains("private-test-token"));
}

#[tokio::test]
async fn test_topcoat_page_reruns_preserve_dashboard_post_routes() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);
  for path in ["/", "/login"] {
    let response = app
      .clone()
      .oneshot(
        Request::builder()
          .method("POST")
          .uri(path)
          .header("x-topcoat-runtime", "true")
          .header("content-type", "application/json")
          .body(Body::from("{}"))
          .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "rerun {path}");
  }

  let login_form = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/login")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(login_form.status(), StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn test_ui_dashboard_can_be_disabled_independently() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.ui.dashboard = false;
  let app = build_app_with_config(pool, &config);

  let root = app
    .clone()
    .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(root.status(), StatusCode::NOT_FOUND);

  let css = app
    .oneshot(
      Request::builder()
        .uri("/static/style.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(css.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_ui_assets_can_be_disabled_independently() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.ui.assets = false;
  let app = build_app_with_config(pool, &config);

  let root = app
    .clone()
    .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
    .await
    .unwrap();
  assert_eq!(root.status(), StatusCode::OK);

  let css = app
    .oneshot(
      Request::builder()
        .uri("/static/style.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(css.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_ui_theme_css_serves_configured_variables() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config
    .ui
    .css_variables
    .insert("accent".to_string(), "#2563eb".to_string());
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/static/theme.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let css = String::from_utf8(body.to_vec()).unwrap();
  assert!(css.contains("--accent: #2563eb;"));
}

#[tokio::test]
async fn test_ui_custom_css_file_is_served() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let css_path = std::env::temp_dir()
    .join(format!("circus-custom-{}.css", uuid::Uuid::new_v4()));
  std::fs::write(&css_path, ":root { --accent: #be123c; }\n").unwrap();

  let mut config = circus_config::Config::default();
  config.ui.custom_css = Some(css_path.clone());
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/static/custom.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let css = String::from_utf8(body.to_vec()).unwrap();
  assert!(css.contains("--accent: #be123c"));
  let _ = std::fs::remove_file(css_path);
}

#[tokio::test]
async fn test_ui_custom_static_directory_is_served() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let static_dir = std::env::temp_dir()
    .join(format!("circus-static-{}", uuid::Uuid::new_v4()));
  std::fs::create_dir(&static_dir).unwrap();
  std::fs::write(static_dir.join("logo.svg"), "<svg></svg>\n").unwrap();

  let mut config = circus_config::Config::default();
  config.ui.static_dir = Some(static_dir.clone());
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/static/custom/logo.svg")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let svg = String::from_utf8(body.to_vec()).unwrap();
  assert!(svg.contains("<svg>"));
  let _ = std::fs::remove_dir_all(static_dir);
}

#[tokio::test]
async fn test_ui_branding_renders_in_dashboard_shell() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.ui.brand_name = "Acme CI".to_string();
  config.ui.brand_subtitle = "Nix build farm".to_string();
  config.ui.logo_url = Some("/static/custom/logo.svg".to_string());
  config.ui.favicon_url = Some("/static/custom/favicon.svg".to_string());
  config.ui.custom_css = Some(std::env::temp_dir().join("circus-brand.css"));
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/login")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let html = String::from_utf8(body.to_vec()).unwrap();
  assert!(html.contains("Acme CI"));
  assert!(html.contains("Nix build farm"));
  assert!(html.contains("/static/custom/logo.svg"));
  assert!(html.contains("/static/custom/favicon.svg"));
  assert!(html.contains("/static/theme.css"));
  assert!(html.contains("/static/custom.css"));
}

#[tokio::test]
async fn test_project_endpoints() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;

  // Create project
  let create_body = serde_json::json!({
      "name": format!("api-test-{}", uuid::Uuid::new_v4()),
      "repository_url": "https://github.com/test/repo",
      "description": "Test project"
  });

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&create_body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let project: serde_json::Value = serde_json::from_slice(&body).unwrap();
  let project_id = project["id"].as_str().unwrap();

  // Get project
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/projects/{project_id}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  // List projects
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/projects")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  // Get non-existent project -> 404
  let fake_id = uuid::Uuid::new_v4();
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/projects/{fake_id}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // Delete project
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/projects/{project_id}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_builds_endpoints() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  // Stats endpoint
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds/stats")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  // Recent endpoint
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds/recent")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
}

// Error response structure

#[tokio::test]
async fn test_error_response_includes_error_code() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;
  let fake_id = uuid::Uuid::new_v4();

  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/projects/{fake_id}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

  assert_eq!(json["error_code"], "NOT_FOUND");
  assert!(json["error"].as_str().is_some());
}

#[tokio::test]
async fn test_cache_invalid_hash_returns_404() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  let app = build_app_with_config(pool, &config);

  // Too short
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/tooshort.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // Contains uppercase
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEF.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // Contains special chars
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/abcdefghijklmnop!@#$%^&*()abcde.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // SQL injection attempt
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/'%20OR%201=1;%20DROP%20TABLE%20builds;--.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // Valid hash format but no matching product -> 404 (not error)
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/abcdefghijklmnopqrstuvwxyz012345.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_cache_serves_only_signed_persisted_narinfo() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let hash = unique_nix_hash();
  let store_path = format!("/nix/store/{hash}-cache-test");
  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size:    1,
      file_hash:   None,
      file_size:   None,
      compression: "none",
      url:         &format!("nar/{hash}.nar"),
      deriver:     None,
      references:  &[],
      sig:         None,
      ca:          None,
      build_id:    None,
      project_id:  None,
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  let app = build_app_with_config(pool.clone(), &config);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/nix-cache/{hash}.narinfo"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size:    1,
      file_hash:   None,
      file_size:   None,
      compression: "none",
      url:         &format!("nar/{hash}.nar"),
      deriver:     None,
      references:  &[],
      sig:         Some("circus:test-signature"),
      ca:          None,
      build_id:    None,
      project_id:  None,
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let app = build_app_with_config(pool, &config);
  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/nix-cache/{hash}.narinfo"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_project_cache_serves_only_owned_persisted_narinfo() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_a_name = format!("cache-a-{}", uuid::Uuid::new_v4().simple());
  let project_a = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_a_name.clone(),
      repository_url:  "https://github.com/test/cache-a".to_string(),
      cache_enabled:   true,
      cache_url:       Some(format!(
        "https://ci.example.org/projects/{project_a_name}/nix-cache/"
      )),
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let project_b_name = format!("cache-b-{}", uuid::Uuid::new_v4().simple());
  circus_common::repo::projects::create(&pool, circus_common::CreateProject {
    name:            project_b_name.clone(),
    repository_url:  "https://github.com/test/cache-b".to_string(),
    cache_enabled:   true,
    cache_url:       None,
    cache_upstreams: BinaryCacheUpstreams::default(),
    description:     None,
  })
  .await
  .unwrap();

  let hash = unique_nix_hash();
  let store_path = format!("/nix/store/{hash}-project-cache-test");
  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size:    1,
      file_hash:   None,
      file_size:   None,
      compression: "none",
      url:         &format!("nar/{hash}.nar"),
      deriver:     None,
      references:  &[],
      sig:         Some("circus:test-signature"),
      ca:          None,
      build_id:    None,
      project_id:  Some(project_a.id),
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let config = circus_config::Config::default();
  let app = build_app_with_config(pool, &config);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!(
          "/projects/{project_a_name}/nix-cache/{hash}.narinfo"
        ))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);

  let response = app
    .oneshot(
      Request::builder()
        .uri(format!(
          "/projects/{project_b_name}/nix-cache/{hash}.narinfo"
        ))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_project_cache_keeps_shared_narinfo_for_each_owner() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_a_name = format!("shared-a-{}", uuid::Uuid::new_v4().simple());
  let project_a = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_a_name.clone(),
      repository_url:  "https://github.com/test/shared-a".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let project_b_name = format!("shared-b-{}", uuid::Uuid::new_v4().simple());
  let project_b = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_b_name.clone(),
      repository_url:  "https://github.com/test/shared-b".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();

  let hash = unique_nix_hash();
  let store_path = format!("/nix/store/{hash}-shared-cache-test");
  let references = Vec::new();
  for project_id in [project_a.id, project_b.id] {
    circus_common::repo::narinfo_cache::upsert(
      &pool,
      circus_common::repo::narinfo_cache::UpsertNarInfo {
        store_path:  &store_path,
        nar_hash:
          "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        nar_size:    1,
        file_hash:   None,
        file_size:   None,
        compression: "none",
        url:         &format!("nar/{hash}.nar"),
        deriver:     None,
        references:  &references,
        sig:         Some("circus:test-signature"),
        ca:          None,
        build_id:    None,
        project_id:  Some(project_id),
        storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
      },
    )
    .await
    .unwrap();
  }

  let config = circus_config::Config::default();
  let app = build_app_with_config(pool, &config);

  for project_name in [project_a_name, project_b_name] {
    let response = app
      .clone()
      .oneshot(
        Request::builder()
          .uri(format!("/projects/{project_name}/nix-cache/{hash}.narinfo"))
          .body(Body::empty())
          .unwrap(),
      )
      .await
      .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
  }
}

#[tokio::test]
async fn test_cache_narinfo_local_url_requires_local_store_path() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let temp_root = std::env::temp_dir().join(format!(
    "circus-cache-missing-store-{}",
    uuid::Uuid::new_v4().simple()
  ));
  let store_dir = temp_root.join("store");
  tokio::fs::create_dir_all(&store_dir).await.unwrap();

  let store_hash = unique_nix_hash();
  let nar_hash_bare = "0".repeat(52);
  let nar_hash = format!("sha256:{nar_hash_bare}");
  let store_path = store_dir.join(format!("{store_hash}-missing-cache-test"));
  let store_path = store_path.to_string_lossy().to_string();

  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:    &nar_hash,
      nar_size:    10,
      file_hash:   Some(&nar_hash),
      file_size:   Some(10),
      compression: "none",
      url:         &format!("nar/{nar_hash_bare}.nar?hash={store_hash}"),
      deriver:     None,
      references:  &[],
      sig:         Some("circus:test-signature"),
      ca:          None,
      build_id:    None,
      project_id:  None,
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  config.nix.store_dir = store_dir;
  let app = build_app_with_config(pool, &config);
  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/nix-cache/{store_hash}.narinfo"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::NOT_FOUND);
  let _ = tokio::fs::remove_dir_all(&temp_root).await;
}

#[tokio::test]
async fn test_cache_nar_invalid_hash_returns_404() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  let app = build_app_with_config(pool, &config);

  // Invalid hash in NAR endpoint
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/nar/INVALID_HASH.nar.zst")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  // Invalid hash in uncompressed NAR endpoint
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/nar/INVALID_HASH.nar")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_cache_nar_route_accepts_signed_persisted_narinfo_provenance() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let temp_root = std::env::temp_dir().join(format!(
    "circus-cache-store-{}",
    uuid::Uuid::new_v4().simple()
  ));
  let store_dir = temp_root.join("store");
  let db_dir = temp_root.join("var/nix/db");
  tokio::fs::create_dir_all(&store_dir).await.unwrap();
  tokio::fs::create_dir_all(&db_dir).await.unwrap();

  let store_hash = "0123456789abcdfghijklmnpqrsvwxyz";
  let nar_hash_bare = "0".repeat(52);
  let nar_hash = format!("sha256:{nar_hash_bare}");
  let store_path = store_dir.join(format!("{store_hash}-signed-cache-test"));
  tokio::fs::write(&store_path, b"cache test").await.unwrap();
  let store_path = store_path.to_string_lossy().to_string();

  let sqlite = tokio_rusqlite::Connection::open(db_dir.join("db.sqlite"))
    .await
    .unwrap();
  let db_store_path = store_path.clone();
  let db_nar_hash = nar_hash.clone();
  sqlite
    .call(move |conn| -> tokio_rusqlite::rusqlite::Result<()> {
      conn.execute_batch(
        "CREATE TABLE ValidPaths (
           id INTEGER PRIMARY KEY,
           path TEXT NOT NULL,
           hash TEXT NOT NULL,
           registrationTime INTEGER NOT NULL,
           deriver TEXT,
           narSize INTEGER,
           ultimate INTEGER,
           sigs TEXT,
           ca TEXT
         );
         CREATE TABLE Refs (
           referrer INTEGER NOT NULL,
           reference INTEGER NOT NULL
         );",
      )?;
      conn.execute(
        "INSERT INTO ValidPaths (id, path, hash, registrationTime, deriver, \
         narSize, ultimate, sigs, ca) VALUES (1, ?1, ?2, 1, NULL, 10, 0, \
         NULL, NULL)",
        tokio_rusqlite::params![db_store_path, db_nar_hash],
      )?;
      Ok(())
    })
    .await
    .unwrap();
  sqlite.close().await.unwrap();

  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:    &nar_hash,
      nar_size:    10,
      file_hash:   Some(&nar_hash),
      file_size:   Some(10),
      compression: "none",
      url:         &format!("nar/{nar_hash_bare}.nar?hash={store_hash}"),
      deriver:     None,
      references:  &[],
      sig:         Some("circus:test-signature"),
      ca:          None,
      build_id:    None,
      project_id:  None,
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  config.nix.store_dir = store_dir;
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri(format!(
          "/nix-cache/nar/{nar_hash_bare}.nar?hash={store_hash}"
        ))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let _ = tokio::fs::remove_dir_all(&temp_root).await;
}

#[tokio::test]
async fn test_cache_disabled_returns_404() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.cache.enabled = false;
  let app = build_app_with_config(pool, &config);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/nix-cache-info")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/nix-cache/abcdefghijklmnopqrstuvwxyz012345.narinfo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_search_rejects_long_query() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  // Query over 256 chars should return empty results
  let long_query = "a".repeat(300);
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/search?q={long_query}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["projects"], serde_json::json!([]));
  assert_eq!(json["builds"], serde_json::json!([]));
}

#[tokio::test]
async fn test_search_rejects_empty_query() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/search?q=")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["projects"], serde_json::json!([]));
  assert_eq!(json["builds"], serde_json::json!([]));
}

#[tokio::test]
async fn test_search_whitespace_only_query() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/search?q=%20%20%20")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["projects"], serde_json::json!([]));
}

#[tokio::test]
async fn test_builds_list_with_system_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  // Filter by system - should return 200 even with no results
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds?system=x86_64-linux")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert!(json["items"].is_array());
  assert!(json["total"].is_number());
}

#[tokio::test]
async fn test_builds_list_with_job_name_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds?job_name=hello")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert!(json["items"].is_array());
}

#[tokio::test]
async fn test_builds_list_combined_filters() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds?system=aarch64-linux&status=pending&job_name=foo")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_builds_list_with_kind_filter() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds?kind=effect")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert!(json["items"].is_array());
}

#[tokio::test]
async fn test_builds_list_rejects_invalid_kind() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_public_reads(pool);
  let response = app
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds?kind=deployment")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_cache_info_returns_correct_headers() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let mut config = circus_config::Config::default();
  config.cache.enabled = true;
  let app = build_app_with_config(pool, &config);

  for uri in ["/nix-cache", "/nix-cache/", "/nix-cache/nix-cache-info"] {
    let response = app
      .clone()
      .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
      .await
      .unwrap();

    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(
      response.headers().get("content-type").unwrap(),
      "text/plain"
    );

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
      .await
      .unwrap();
    let body_str = String::from_utf8(body.to_vec()).unwrap();
    assert!(body_str.contains("StoreDir: /nix/store"));
    assert!(body_str.contains("WantMassQuery: 1"));
    assert!(body_str.contains("Priority: 30"));
  }
}

#[tokio::test]
async fn test_channel_binary_cache_url_uses_active_project_cache_when_global_disabled()
 {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_name = format!("project-cache-{}", uuid::Uuid::new_v4().simple());
  let channel_name = format!("channel-cache-{}", uuid::Uuid::new_v4().simple());
  let project = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_name.clone(),
      repository_url:  "https://github.com/test/project-cache".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let jobset =
    circus_common::repo::jobsets::create(&pool, circus_common::CreateJobset {
      project_id:        project.id,
      name:              "default".to_string(),
      nix_expression:    "packages".to_string(),
      enabled:           Some(true),
      flake_mode:        Some(true),
      check_interval:    Some(300),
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
    .unwrap();
  circus_common::repo::channels::create(&pool, circus_common::CreateChannel {
    project_id: project.id,
    name:       channel_name.clone(),
    jobset_id:  jobset.id,
  })
  .await
  .unwrap();

  let mut config = circus_config::Config::default();
  config.cache.enabled = false;
  config.cache.cache_url =
    Some("https://ci.example.org/nix-cache/".to_string());
  let app = build_app_with_config(pool, &config);

  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/channel/{channel_name}/binary-cache-url"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  assert_eq!(
    String::from_utf8(body.to_vec()).unwrap(),
    format!("https://ci.example.org/projects/{project_name}/nix-cache/")
  );
}

#[tokio::test]
async fn test_metrics_endpoint() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;

  let response = app
    .oneshot(
      Request::builder()
        .uri("/prometheus")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  assert!(
    response
      .headers()
      .get("content-type")
      .unwrap()
      .to_str()
      .unwrap()
      .contains("text/plain")
  );

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let body_str = String::from_utf8(body.to_vec()).unwrap();

  // Verify metric names are present
  assert!(body_str.contains("circus_builds_total"));
  assert!(body_str.contains("circus_projects_total"));
  assert!(body_str.contains("circus_evaluations_total"));

  // Verify Prometheus format: HELP/TYPE headers and label syntax
  assert!(
    body_str.contains("# HELP circus_builds_total"),
    "Missing HELP header for circus_builds_total"
  );
  assert!(
    body_str.contains("# TYPE circus_builds_total gauge"),
    "Missing TYPE header for circus_builds_total"
  );
  assert!(
    body_str.contains("circus_builds_total{status=\"succeeded\"}"),
    "Missing succeeded status label"
  );
  assert!(
    body_str.contains("circus_builds_total{status=\"failed\"}"),
    "Missing failed status label"
  );
  assert!(
    body_str.contains("circus_queue_depth"),
    "Missing queue depth metric"
  );
  assert!(
    body_str.contains("circus_builds_avg_duration_seconds"),
    "Missing avg duration metric"
  );

  // Verify each line with a metric value ends with a number (basic format
  // check)
  for line in body_str.lines() {
    if line.starts_with('#') || line.is_empty() {
      continue;
    }
    // Metric lines should have format: metric_name{labels} value
    // or: metric_name value
    let parts: Vec<&str> = line.rsplitn(2, ' ').collect();
    assert!(
      parts.len() == 2,
      "Malformed metric line (expected 'name value'): {line}"
    );
    assert!(
      parts[0].parse::<f64>().is_ok(),
      "Metric value is not a number: '{}' in line: {line}",
      parts[0]
    );
  }
}

#[tokio::test]
async fn test_get_nonexistent_build_returns_error_code() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;
  let fake_id = uuid::Uuid::new_v4();

  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/builds/{fake_id}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::NOT_FOUND);

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["error_code"], "NOT_FOUND");
  assert!(json["error"].as_str().unwrap().contains("not found"));
}

// Input validation

#[tokio::test]
async fn test_create_project_validation_rejects_invalid_name() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;

  // Name starting with dash
  let body = serde_json::json!({
      "name": "-bad-name",
      "repository_url": "https://github.com/test/repo"
  });

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["error_code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn test_create_project_validation_rejects_bad_url() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;

  let body = serde_json::json!({
      "name": "valid-name",
      "repository_url": "ftp://bad-protocol.com/repo"
  });

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["error_code"], "VALIDATION_ERROR");
}

#[tokio::test]
async fn test_create_project_validation_accepts_valid() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;

  let body = serde_json::json!({
      "name": format!("valid-project-{}", uuid::Uuid::new_v4()),
      "repository_url": "https://github.com/test/repo",
      "description": "A valid project"
  });

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
}

// Auth and error handling

#[tokio::test]
async fn test_project_create_with_auth() {
  use sha2::Digest;

  let Some(pool) = get_pool().await else {
    return;
  };

  // Create an admin API key
  let mut hasher = sha2::Sha256::new();
  hasher.update(b"circus_test_project_auth");
  let key_hash = HEXLOWER.encode(&hasher.finalize());
  let _ = circus_common::repo::api_keys::upsert(
    &pool,
    "test-auth",
    &key_hash,
    circus_common::roles::GlobalRole::Admin,
  )
  .await;

  let app = build_app(pool);

  let body = serde_json::json!({
      "name": "auth-test-project",
      "repository_url": "https://github.com/test/auth-test"
  });

  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .header("authorization", "Bearer circus_test_project_auth")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
  assert_eq!(json["name"], "auth-test-project");
  assert!(json["id"].as_str().is_some());
}

#[tokio::test]
async fn test_project_create_without_auth_rejected() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);

  let body = serde_json::json!({
      "name": "no-auth-project",
      "repository_url": "https://github.com/test/no-auth"
  });

  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_api_reads_require_auth_by_default() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);
  let response = app
    .oneshot(
      Request::builder()
        .uri("/api/v1/builds/recent")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_probe_requires_auth_and_rejects_bad_scheme() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app_with_admin_key(pool).await;
  let body = serde_json::json!({ "repository_url": "path:/etc/passwd" });

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects/probe")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects/probe")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_webhook_empty_secret_rejected() {
  let Some(pool) = get_pool().await else {
    return;
  };

  ensure_api_key(&pool, ADMIN_TOKEN, circus_common::roles::GlobalRole::Admin)
    .await;
  let project_id = create_test_project(&pool).await;
  let mut config = circus_config::Config::default();
  config.server.webhook_secret_encryption_key = Some("test-key".into());
  let app = build_app_with_config(pool, &config);

  let body = serde_json::json!({ "forge_type": "github", "secret": "" });
  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(format!("/api/v1/projects/{project_id}/webhooks"))
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_webhook_without_secret_is_not_configured() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_id = create_test_project(&pool).await;
  // repo::webhook_configs has no NULL-secret path on purpose, so seed the
  // misconfigured row directly.
  let client = pool.get().await.unwrap();
  client
    .execute(
      "INSERT INTO webhook_configs (project_id, forge_type, secret_hash) \
       VALUES ($1, 'github', NULL)",
      &[&project_id],
    )
    .await
    .unwrap();
  drop(client);

  let app = build_app(pool);
  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(format!("/api/v1/webhooks/{project_id}/github"))
        .header("x-github-event", "push")
        .body(Body::from(r#"{"ref":"refs/heads/main","after":"abc"}"#))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_failed_paths_cache_clear_is_admin_only_and_idempotent() {
  let Some(pool) = get_pool().await else {
    return;
  };

  ensure_api_key(&pool, ADMIN_TOKEN, circus_common::roles::GlobalRole::Admin)
    .await;
  ensure_api_key(
    &pool,
    READ_TOKEN,
    circus_common::roles::GlobalRole::ReadOnly,
  )
  .await;
  let project = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            format!("failed-cache-{}", uuid::Uuid::new_v4()),
      repository_url:  "https://github.com/test/failed-cache".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let jobset =
    circus_common::repo::jobsets::create(&pool, circus_common::CreateJobset {
      project_id:        project.id,
      name:              "default".to_string(),
      nix_expression:    "packages".to_string(),
      enabled:           Some(true),
      flake_mode:        Some(true),
      check_interval:    Some(300),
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
    .unwrap();
  let evaluation = circus_common::repo::evaluations::create(
    &pool,
    circus_common::CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    uuid::Uuid::new_v4().simple().to_string(),
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    },
  )
  .await
  .unwrap();
  let cached_drv =
    format!("/nix/store/{}-cached-failure.drv", unique_nix_hash());
  let cached_build =
    circus_common::repo::builds::create(&pool, circus_common::CreateBuild {
      evaluation_id: evaluation.id,
      job_name: "cached-failure".to_string(),
      drv_path: cached_drv.clone(),
      system: Some("x86_64-linux".to_string()),
      ..Default::default()
    })
    .await
    .unwrap();
  circus_common::repo::builds::complete(
    &pool,
    cached_build.id,
    circus_common::BuildStatus::CachedFailure,
    None,
    None,
    Some("cached failure"),
  )
  .await
  .unwrap();

  let client = pool.get().await.unwrap();
  client
    .execute(
      "INSERT INTO failed_paths_cache (drv_path, failure_status) VALUES ($1, \
       'failed'), ($2, 'timeout')",
      &[&cached_drv, &"/nix/store/failed-cache-two.drv"],
    )
    .await
    .unwrap();
  drop(client);

  let app = build_app(pool.clone());
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/admin/failed-paths-cache/clear")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["deleted"], 2);
  assert_eq!(json["restarted"], 1);
  let restarted = circus_common::repo::builds::get(&pool, cached_build.id)
    .await
    .unwrap();
  assert_eq!(restarted.status, circus_common::BuildStatus::Pending);

  let client = pool.get().await.unwrap();
  let remaining: i64 = client
    .query_one("SELECT COUNT(*) FROM failed_paths_cache", &[])
    .await
    .unwrap()
    .get(0);
  assert_eq!(remaining, 0);
  drop(client);
  circus_common::repo::builds::complete(
    &pool,
    cached_build.id,
    circus_common::BuildStatus::CachedFailure,
    None,
    None,
    Some("cached failure after prior clear"),
  )
  .await
  .unwrap();

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/admin/failed-paths-cache/clear")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["deleted"], 0);
  assert_eq!(json["restarted"], 1);
  let recovered = circus_common::repo::builds::get(&pool, cached_build.id)
    .await
    .unwrap();
  assert_eq!(recovered.status, circus_common::BuildStatus::Pending);

  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/admin/failed-paths-cache/clear")
        .header("authorization", format!("Bearer {READ_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::FORBIDDEN);

  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/admin/failed-paths-cache/clear")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_github_push_persists_branch_and_tag_ref_context() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_id = create_test_project(&pool).await;
  let fixed = create_push_jobset(
    &pool,
    project_id,
    "fixed-release",
    Some("release-2026"),
    None,
    None,
  )
  .await;
  let matched = create_push_jobset(
    &pool,
    project_id,
    "matched-release",
    Some("main"),
    Some("release-*"),
    None,
  )
  .await;
  let tagged = create_push_jobset(
    &pool,
    project_id,
    "release-tags",
    None,
    None,
    Some("v*"),
  )
  .await;

  let secret = "push-ref-context-secret";
  let encryption_key = "push-ref-context-encryption-key";
  circus_common::repo::webhook_configs::upsert(
    &pool,
    project_id,
    circus_common::ForgeType::Github,
    Some(secret),
    true,
    Some(encryption_key),
  )
  .await
  .expect("configure GitHub webhook");

  let mut config = circus_config::Config::default();
  config.server.webhook_secret_encryption_key = Some(encryption_key.into());
  let app = build_app_with_config(pool.clone(), &config);

  let branch_commit = "1111111111111111111111111111111111111111";
  let branch_body = serde_json::to_vec(&serde_json::json!({
    "ref": "refs/heads/release-2026",
    "after": branch_commit,
  }))
  .unwrap();
  let response = app
    .clone()
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(format!("/api/v1/webhooks/{project_id}/github"))
        .header("x-github-event", "push")
        .header(
          "x-hub-signature-256",
          github_webhook_signature(secret, &branch_body),
        )
        .body(Body::from(branch_body))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);

  for (jobset, expected_default_branch) in
    [(fixed, Some("release-2026")), (matched, Some("main"))]
  {
    let evaluation =
      circus_common::repo::evaluations::get_by_jobset_and_commit(
        &pool,
        jobset.id,
        branch_commit,
      )
      .await
      .expect("query branch evaluation")
      .expect("branch evaluation exists");
    assert_eq!(evaluation.pr_head_branch.as_deref(), Some("release-2026"));
    assert_eq!(
      evaluation.pr_base_branch.as_deref(),
      expected_default_branch
    );
    assert!(evaluation.pr_action.is_none());
    assert!(evaluation.pr_number.is_none());
  }

  let tag_commit = "2222222222222222222222222222222222222222";
  let tag_body = serde_json::to_vec(&serde_json::json!({
    "ref": "refs/tags/v2.0",
    "after": tag_commit,
  }))
  .unwrap();
  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri(format!("/api/v1/webhooks/{project_id}/github"))
        .header("x-github-event", "push")
        .header(
          "x-hub-signature-256",
          github_webhook_signature(secret, &tag_body),
        )
        .body(Body::from(tag_body))
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);

  let evaluation = circus_common::repo::evaluations::get_by_jobset_and_commit(
    &pool, tagged.id, tag_commit,
  )
  .await
  .expect("query tag evaluation")
  .expect("tag evaluation exists");
  assert!(evaluation.pr_head_branch.is_none());
  assert!(evaluation.pr_base_branch.is_none());
  assert_eq!(evaluation.pr_action.as_deref(), Some("tag:v2.0"));
  assert!(evaluation.pr_number.is_none());

  circus_common::repo::projects::delete(&pool, project_id)
    .await
    .expect("delete webhook test project");
}

#[tokio::test]
async fn test_admin_reads_require_admin() {
  let Some(pool) = get_pool().await else {
    return;
  };

  ensure_api_key(
    &pool,
    READ_TOKEN,
    circus_common::roles::GlobalRole::ReadOnly,
  )
  .await;
  let app = build_app(pool);
  let response = app
    .oneshot(
      Request::builder()
        .uri("/api/v1/admin/system")
        .header("authorization", format!("Bearer {READ_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_dashboard_build_log_requires_auth_by_default() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);
  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/build/{}/log", uuid::Uuid::new_v4()))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_setup_endpoint_creates_project_and_jobsets() {
  use sha2::Digest;

  let Some(pool) = get_pool().await else {
    return;
  };

  // Create an admin API key
  let mut hasher = sha2::Sha256::new();
  hasher.update(b"circus_test_setup_key");
  let key_hash = HEXLOWER.encode(&hasher.finalize());
  let _ = circus_common::repo::api_keys::upsert(
    &pool,
    "test-setup",
    &key_hash,
    circus_common::roles::GlobalRole::Admin,
  )
  .await;

  let app = build_app(pool.clone());

  let body = serde_json::json!({
      "repository_url": "https://github.com/test/setup-test",
      "name": "setup-test-project",
      "description": "Test project from setup endpoint",
      "jobsets": [
          {
              "name": "packages",
              "nix_expression": "packages",
              "description": "Packages"
          },
          {
              "name": "checks",
              "nix_expression": "checks",
              "description": "Checks"
          }
      ]
  });

  let response = app
    .oneshot(
      Request::builder()
        .method("POST")
        .uri("/api/v1/projects/setup")
        .header("content-type", "application/json")
        .header("authorization", "Bearer circus_test_setup_key")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();

  assert_eq!(json["project"]["name"], "setup-test-project");
  assert_eq!(json["jobsets"].as_array().unwrap().len(), 2);
  assert_eq!(json["jobsets"][0]["name"], "packages");
  assert_eq!(json["jobsets"][1]["name"], "checks");
}

#[tokio::test]
async fn test_security_headers_present() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/health")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(
    response
      .headers()
      .get("x-content-type-options")
      .map(|v| v.to_str().unwrap()),
    Some("nosniff")
  );
  assert_eq!(
    response
      .headers()
      .get("x-frame-options")
      .map(|v| v.to_str().unwrap()),
    Some("DENY")
  );
  assert_eq!(
    response
      .headers()
      .get("referrer-policy")
      .map(|v| v.to_str().unwrap()),
    Some("strict-origin-when-cross-origin")
  );
}

#[tokio::test]
async fn test_static_css_served() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let app = build_app(pool);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/static/style.css")
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  assert_eq!(
    response
      .headers()
      .get("content-type")
      .map(|v| v.to_str().unwrap()),
    Some("text/css")
  );

  let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let css = String::from_utf8_lossy(&body_bytes);
  assert!(css.contains("--accent"), "CSS should contain design tokens");
  assert!(
    css.contains("prefers-color-scheme: dark"),
    "CSS should have dark mode"
  );
}

/// Seed one narinfo row scoped to a project with explicit sizes and a known
/// package-name suffix so the admin cache surfaces can be asserted exactly.
async fn seed_project_narinfo(
  pool: &circus_common::PgPool,
  project_id: uuid::Uuid,
  hash: &str,
  package: &str,
  nar_size: i64,
  file_size: i64,
) {
  let store_path = format!("/nix/store/{hash}-{package}");
  circus_common::repo::narinfo_cache::upsert(
    pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path: &store_path,
      nar_hash: "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size,
      file_hash: None,
      file_size: Some(file_size),
      compression: "zstd",
      url: &format!("nar/{hash}.nar.zst"),
      deriver: None,
      references: &[],
      sig: Some("circus:test-signature"),
      ca: None,
      build_id: None,
      project_id: Some(project_id),
      storage: circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();
}

#[tokio::test]
async fn test_admin_cache_storage_summary() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let name = format!("cachesum-{}", uuid::Uuid::new_v4().simple());
  let project = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            name.clone(),
      repository_url:  "https://github.com/test/cachesum".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();

  let hash = unique_nix_hash();
  seed_project_narinfo(&pool, project.id, &hash, "summary-pkg", 200, 100).await;

  let app = build_app_with_admin_key(pool).await;
  let response = app
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/admin/caches/{name}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::OK);

  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["scope"], "project");
  assert_eq!(json["storage"]["nar_count"], 1);
  assert_eq!(json["storage"]["uncompressed_bytes"], 200);
  assert_eq!(json["storage"]["compressed_bytes"], 100);
}

#[tokio::test]
async fn test_admin_global_cache_includes_signed_local_build_products() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_name = format!("local-cache-{}", uuid::Uuid::new_v4().simple());
  let project = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_name,
      repository_url:  "https://github.com/test/local-cache".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let jobset =
    circus_common::repo::jobsets::create(&pool, circus_common::CreateJobset {
      project_id:        project.id,
      name:              "default".to_string(),
      nix_expression:    "packages".to_string(),
      enabled:           Some(true),
      flake_mode:        Some(true),
      check_interval:    Some(300),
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
    .unwrap();
  let evaluation = circus_common::repo::evaluations::create(
    &pool,
    circus_common::CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    uuid::Uuid::new_v4().simple().to_string(),
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    },
  )
  .await
  .unwrap();
  let hash = unique_nix_hash();
  let store_path = format!("/nix/store/{hash}-local-cache-pkg");
  let build =
    circus_common::repo::builds::create(&pool, circus_common::CreateBuild {
      evaluation_id: evaluation.id,
      job_name: "local-cache-pkg".to_string(),
      drv_path: format!("/nix/store/{hash}-local-cache-pkg.drv"),
      system: Some("x86_64-linux".to_string()),
      outputs: Some(serde_json::json!({ "out": store_path })),
      ..Default::default()
    })
    .await
    .unwrap();
  circus_common::repo::builds::complete(
    &pool,
    build.id,
    circus_common::BuildStatus::Succeeded,
    None,
    Some(&store_path),
    None,
  )
  .await
  .unwrap();
  circus_common::repo::builds::mark_signed(&pool, build.id)
    .await
    .unwrap();
  circus_common::repo::build_products::create(
    &pool,
    circus_common::CreateBuildProduct {
      build_id:     build.id,
      name:         "local-cache-pkg".to_string(),
      path:         store_path.clone(),
      sha256_hash:  Some(
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
          .to_string(),
      ),
      file_size:    Some(1234),
      content_type: None,
      is_directory: true,
    },
  )
  .await
  .unwrap();

  let app = build_app_with_admin_key(pool).await;
  let detail = app
    .clone()
    .oneshot(
      Request::builder()
        .uri("/api/v1/admin/caches/global")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(detail.status(), StatusCode::OK);
  let body = axum::body::to_bytes(detail.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert!(
    json["storage"]["nar_count"].as_i64().unwrap() >= 1,
    "{json}"
  );
  assert!(
    json["storage"]["uncompressed_bytes"].as_i64().unwrap() >= 1234,
    "{json}"
  );

  let nars = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/admin/caches/global/nars?hash={hash}"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(nars.status(), StatusCode::OK);
  let body = axum::body::to_bytes(nars.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["total"], 1);
  assert_eq!(json["items"][0]["store_path"], store_path);
  assert_eq!(json["items"][0]["package_name"], "local-cache-pkg");

  let series = app
    .oneshot(
      Request::builder()
        .uri("/api/v1/admin/caches/global/storage-timeseries?granularity=hours")
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(series.status(), StatusCode::OK);
  let body = axum::body::to_bytes(series.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  let bytes_added = json["bytes_added"]
    .as_array()
    .unwrap()
    .iter()
    .filter_map(serde_json::Value::as_i64)
    .sum::<i64>();
  assert!(bytes_added >= 1234, "{json}");
}

#[tokio::test]
async fn test_project_cache_includes_local_product_when_other_project_uploaded_same_path()
 {
  let Some(pool) = get_pool().await else {
    return;
  };

  let project_a_name =
    format!("uploaded-owner-{}", uuid::Uuid::new_v4().simple());
  let project_a = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_a_name,
      repository_url:  "https://github.com/test/uploaded-owner".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();
  let project_b_name = format!("local-owner-{}", uuid::Uuid::new_v4().simple());
  let project_b = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            project_b_name.clone(),
      repository_url:  "https://github.com/test/local-owner".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();

  let hash = unique_nix_hash();
  let store_path = format!("/nix/store/{hash}-shared-cache-pkg");
  circus_common::repo::narinfo_cache::upsert(
    &pool,
    circus_common::repo::narinfo_cache::UpsertNarInfo {
      store_path:  &store_path,
      nar_hash:
        "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      nar_size:    10,
      file_hash:   None,
      file_size:   Some(5),
      compression: "zstd",
      url:         &format!("nar/{hash}.nar.zst"),
      deriver:     None,
      references:  &[],
      sig:         Some("circus:test-signature"),
      ca:          None,
      build_id:    None,
      project_id:  Some(project_a.id),
      storage:     circus_common::repo::narinfo_cache::NarStorage::Local,
    },
  )
  .await
  .unwrap();

  let jobset =
    circus_common::repo::jobsets::create(&pool, circus_common::CreateJobset {
      project_id:        project_b.id,
      name:              "default".to_string(),
      nix_expression:    "packages".to_string(),
      enabled:           Some(true),
      flake_mode:        Some(true),
      check_interval:    Some(300),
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
    .unwrap();
  let evaluation = circus_common::repo::evaluations::create(
    &pool,
    circus_common::CreateEvaluation {
      jobset_id:      jobset.id,
      commit_hash:    uuid::Uuid::new_v4().simple().to_string(),
      pr_number:      None,
      pr_head_branch: None,
      pr_base_branch: None,
      pr_action:      None,
    },
  )
  .await
  .unwrap();
  let build =
    circus_common::repo::builds::create(&pool, circus_common::CreateBuild {
      evaluation_id: evaluation.id,
      job_name: "shared-cache-pkg".to_string(),
      drv_path: format!("/nix/store/{hash}-shared-cache-pkg.drv"),
      system: Some("x86_64-linux".to_string()),
      outputs: Some(serde_json::json!({ "out": store_path })),
      ..Default::default()
    })
    .await
    .unwrap();
  circus_common::repo::builds::complete(
    &pool,
    build.id,
    circus_common::BuildStatus::Succeeded,
    None,
    Some(&store_path),
    None,
  )
  .await
  .unwrap();
  circus_common::repo::builds::mark_signed(&pool, build.id)
    .await
    .unwrap();
  circus_common::repo::build_products::create(
    &pool,
    circus_common::CreateBuildProduct {
      build_id:     build.id,
      name:         "shared-cache-pkg".to_string(),
      path:         store_path.clone(),
      sha256_hash:  Some(
        "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
      ),
      file_size:    Some(1234),
      content_type: None,
      is_directory: true,
    },
  )
  .await
  .unwrap();

  let app = build_app_with_admin_key(pool).await;
  let response = app
    .oneshot(
      Request::builder()
        .uri(format!(
          "/api/v1/admin/caches/{project_b_name}/nars?hash={hash}"
        ))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);
  let body = axum::body::to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["total"], 1);
  assert_eq!(json["items"][0]["store_path"], store_path);
  assert_eq!(json["items"][0]["package_name"], "shared-cache-pkg");
}

#[tokio::test]
async fn test_admin_cache_nars_filter_by_hash_and_package() {
  let Some(pool) = get_pool().await else {
    return;
  };

  let name = format!("cachenars-{}", uuid::Uuid::new_v4().simple());
  let project = circus_common::repo::projects::create(
    &pool,
    circus_common::CreateProject {
      name:            name.clone(),
      repository_url:  "https://github.com/test/cachenars".to_string(),
      cache_enabled:   true,
      cache_url:       None,
      cache_upstreams: BinaryCacheUpstreams::default(),
      description:     None,
    },
  )
  .await
  .unwrap();

  // Two distinct hash prefixes and package names within this project's scope.
  let hash_foo = format!("aaaa{}", uuid::Uuid::new_v4().simple());
  let hash_bar = format!("bbbb{}", uuid::Uuid::new_v4().simple());
  seed_project_narinfo(&pool, project.id, &hash_foo, "foopkg", 10, 5).await;
  seed_project_narinfo(&pool, project.id, &hash_bar, "barpkg", 20, 7).await;

  let app = build_app_with_admin_key(pool).await;

  // Filter by package name: only the foo row matches.
  let by_pkg = app
    .clone()
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/admin/caches/{name}/nars?package=foopkg"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(by_pkg.status(), StatusCode::OK);
  let body = axum::body::to_bytes(by_pkg.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["total"], 1);
  assert_eq!(json["items"][0]["package_name"], "foopkg");

  // Filter by hash prefix: only the bar row matches.
  let by_hash = app
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/admin/caches/{name}/nars?hash=bbbb"))
        .header("authorization", format!("Bearer {ADMIN_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(by_hash.status(), StatusCode::OK);
  let body = axum::body::to_bytes(by_hash.into_body(), usize::MAX)
    .await
    .unwrap();
  let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
  assert_eq!(json["total"], 1);
  assert_eq!(json["items"][0]["package_name"], "barpkg");
}

#[tokio::test]
async fn test_admin_caches_forbidden_for_non_admin() {
  let Some(pool) = get_pool().await else {
    return;
  };

  ensure_api_key(
    &pool,
    READ_TOKEN,
    circus_common::roles::GlobalRole::ReadOnly,
  )
  .await;
  let app = build_app(pool);

  let response = app
    .oneshot(
      Request::builder()
        .uri("/api/v1/admin/caches")
        .header("authorization", format!("Bearer {READ_TOKEN}"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();
  assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn test_zstd_finalized_log_waits_for_terminal_status() {
  use std::time::Duration;

  use circus_common::{BuildStatus, log_storage::LogStorage, repo::builds};
  use circus_config::Config;
  use futures::StreamExt;
  use tempfile::tempdir;
  use tokio::time::timeout;
  use uuid::Uuid;

  let Some(pool) = get_pool().await else {
    return;
  };

  let project_id = create_test_project(&pool).await;
  let row = pool
    .get()
    .await
    .unwrap()
    .query_one(
      "WITH jobset AS (
         INSERT INTO jobsets (project_id, name, nix_expression)
         VALUES ($1, 'log-stream', 'packages')
         RETURNING id
       ), evaluation AS (
         INSERT INTO evaluations (jobset_id, commit_hash, status)
         SELECT id, 'log-stream', 'running' FROM jobset
         RETURNING id
       )
       INSERT INTO builds (evaluation_id, job_name, drv_path, status)
       SELECT id, 'log-stream', '/nix/store/log-stream.drv', 'running'
       FROM evaluation
       RETURNING id",
      &[&project_id],
    )
    .await
    .unwrap();

  let id: Uuid = row.get(0);

  let logs = tempdir().unwrap();
  let storage = LogStorage::new(logs.path().to_path_buf(), true).unwrap();
  let path = storage
    .write_log(&id, "completed compiler output", "")
    .await
    .unwrap();

  let mut config = Config::default();
  config.ui.enabled = false;
  config.server.require_api_key_for_reads = false;
  config.logs.log_dir = logs.path().to_path_buf();
  config.logs.compress = false;

  let response = build_app_with_config(pool.clone(), &config)
    .oneshot(
      Request::builder()
        .uri(format!("/api/v1/builds/{id}/log/stream"))
        .body(Body::empty())
        .unwrap(),
    )
    .await
    .unwrap();

  assert_eq!(response.status(), StatusCode::OK);

  let mut stream = response.into_body().into_data_stream();

  let mut next_event = async |secs| {
    let chunk = timeout(Duration::from_secs(secs), stream.next())
      .await
      .ok()?;
    Some(String::from_utf8(chunk.unwrap().unwrap().to_vec()).unwrap())
  };

  let first = next_event(5).await.unwrap();
  assert!(first.contains("data: completed compiler output"));
  // Cover at least one status poll, not just the initial output event.
  assert_eq!(next_event(4).await, None);

  assert!(builds::requeue(&pool, id).await.unwrap().is_some());
  assert_eq!(next_event(4).await, None);

  let completed = builds::complete(
    &pool,
    id,
    BuildStatus::Succeeded,
    path.to_str(),
    None,
    None,
  )
  .await
  .unwrap();

  assert!(completed.is_some());
  assert!(next_event(5).await.unwrap().contains("event: done"));
}
