//! Server-rendered dashboard. Originally one ~2000 line file; broken into
//! per-concern modules to keep maintenance focused:
//!
//! - [`shared`]: view models, formatters, badges, per-request auth helpers
//! - [`auth`]: login / logout
//! - [`pages`]: read-only viewing pages (home, projects, jobsets, ...)
//! - [`admin`]: admin-only pages and the forms that mutate server state (news,
//!   project notifications, users)
//!
//! The public surface is just [`router`].

use axum::{
  Router,
  extract::{Request, State},
  http::Method,
  middleware::{self, Next},
  response::{IntoResponse, Response},
  routing::{get_service, post, post_service},
};
use topcoat::{
  router::{Body, Router as TopcoatRouter, tower::TowerService},
  runtime::RUNTIME_HEADER,
};

use crate::state::AppState;

mod admin;
pub mod assets;
mod auth;
mod build_log;
mod charts;
mod components;
mod layout;
pub mod live;
mod pages;
mod shared;
pub(crate) mod views;

/// Sends dashboard page requests and runtime requests to Topcoat.
pub fn router(topcoat: TopcoatRouter) -> Router<AppState> {
  let live = TowerService::new(topcoat.clone());

  Router::new()
    .route("/queue", get_service(live.clone()))
    .route("/login", get_service(live.clone()).post(auth::login_action))
    .route("/logout", post(auth::logout_action))
    .route("/account", get_service(live.clone()))
    .route(
      "/account/link/{provider}",
      get_service(live.clone()).post(auth::account_link),
    )
    .route("/account/unlink/{provider}", post(auth::account_unlink))
    .route("/account/time", post(auth::account_time))
    .route("/", get_service(live.clone()))
    .route(
      "/projects",
      get_service(live.clone()).post(admin::project_create),
    )
    .route(
      "/projects/new",
      get_service(live.clone()).post_service(live.clone()),
    )
    .route("/projects/setup", post_service(live.clone()))
    .route("/project/{id}", get_service(live.clone()))
    .route("/project/{id}/jobsets", post_service(live.clone()))
    .route("/project/{id}/delete", post(admin::project_delete))
    .route(
      "/project/{id}/notifications",
      get_service(live.clone()).post(admin::notifications_create),
    )
    .route(
      "/project/{id}/notifications/{config_id}/delete",
      post(admin::notifications_delete),
    )
    .route("/jobset/{id}", get_service(live.clone()))
    .route("/jobset/{id}/jobs", get_service(live.clone()))
    .route("/jobset/{id}/delete", post(admin::jobset_delete))
    .route("/evaluations", get_service(live.clone()))
    .route("/evaluation/{id}", get_service(live.clone()))
    .route(
      "/evaluation/{id}/visibility",
      post(admin::evaluation_visibility),
    )
    .route("/evaluation/{id}/cancel", post(admin::evaluation_cancel))
    .route("/evaluation/{id}/restart", post(admin::evaluation_restart))
    .route("/builds", get_service(live.clone()))
    .route("/build/{id}", get_service(live.clone()))
    .route("/build/{id}/log", get_service(live.clone()))
    .route("/build/{id}/bump", post(admin::queue_bump))
    .route(
      "/channels",
      get_service(live.clone()).post(admin::channel_create),
    )
    .route("/channel/{id}/delete", post(admin::channel_delete))
    .route("/channel/{id}", get_service(live.clone()))
    .route("/news", get_service(live.clone()).post(admin::news_create))
    .route("/news/{id}/delete", post(admin::news_delete))
    .route("/admin", get_service(live.clone()))
    .route("/admin/api-keys", post_service(live.clone()))
    .route("/admin/api-keys/{id}/delete", post(admin::api_key_delete))
    .route(
      "/admin/agents/{machine_id}/revoke",
      post(admin::agent_revoke),
    )
    .route("/admin/config", post_service(live.clone()))
    .route(
      "/admin/notification-tasks/{id}/retry",
      post(admin::notification_task_retry),
    )
    .route("/admin/pinned-builds/{id}/unpin", post(admin::build_unpin))
    .route("/admin/failed-paths/clear", post(admin::failed_paths_clear))
    .route("/admin/store-gc", post(admin::store_gc))
    .route("/users", get_service(live.clone()).post(admin::user_create))
    .route("/users/{id}/enabled", post(admin::user_enabled))
    .route("/users/{id}/delete", post(admin::user_delete))
    .route("/users/{id}/unlink/{provider}", post(admin::user_unlink))
    .route("/starred", get_service(live.clone()))
    .route("/starred/{id}/delete", post(admin::starred_delete))
    .route("/metrics", get_service(live.clone()))
    .route("/caches", get_service(live.clone()))
    .route("/caches/{name}", get_service(live.clone()))
    .route("/caches/{name}/gc", post(admin::cache_gc))
    .route("/caches/{name}/nars", get_service(live.clone()))
    .route_service("/_topcoat/{*rest}", live)
    .layer(middleware::from_fn_with_state(topcoat, runtime_rerun))
}

async fn runtime_rerun(
  State(topcoat): State<TopcoatRouter>,
  request: Request,
  next: Next,
) -> Response {
  // Topcoat uses a POST at the page URL to render the page again.
  if request.method() == Method::POST
    && request
      .headers()
      .get(&RUNTIME_HEADER)
      .is_some_and(|value| value == "true")
  {
    return topcoat.handle(request.map(Body::new)).await.into_response();
  }

  next.run(request).await
}
