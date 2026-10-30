//! The dashboard home, the build list, a build, and its log.

use std::{collections::HashMap, time::Duration};

use circus_common::models::{Build, BuildProduct, BuildStatus, NewsItem};
use topcoat::{
  Result,
  context::{Cx, context},
  router::{error::RouterErrorExt, page, path_param, query_params},
  runtime::{Signal, expr, shard, signal},
  view::{View, component, emit, live, view},
};
use uuid::Uuid;

use super::super::{
  build_log::{BuildLogParser, LogTail},
  components::{eta_text, local_time},
  layout::{document, shard_viewer, viewer},
  live::{BuildsChanged, Wake},
  pages::{
    dashboard_system_filters,
    derivation_name,
    elapsed_since,
    is_failed_status,
  },
  shared::{
    BrokeInView,
    BuildView,
    ClosureChangeView,
    ClosureView,
    DashboardPage,
    EvalView,
    PackageChangeView,
    PackageChangesView,
    Pagination,
    ProjectSummaryView,
    QueueSystemView,
    WorkerSummaryView,
    build_view,
    build_view_with_context,
    eval_view,
    format_bytes,
    format_exact_bytes,
  },
};
use crate::{operator, state::AppState};

path_param!(id: Uuid else not_found);

#[query_params(error = bad_request)]
struct HomeQuery {
  q:      Option<String>,
  status: Option<String>,
}

#[page("/")]
async fn home_page(cx: &Cx) -> Result<impl View> {
  let viewer = viewer(cx, DashboardPage::Home).await?;
  let state = context::<AppState>(cx);
  let query = query_params::<HomeQuery>(cx)?;
  let search = query.q.clone().unwrap_or_default();
  let status = query.status.clone().unwrap_or_default();
  let include_hidden = viewer.is_admin;
  let overview = operator::overview(state, include_hidden)
    .await
    .map_err(|error| error.0)?;
  let recent_evals: Vec<EvalView> =
    circus_common::repo::evaluations::list_filtered_with_visibility(
      &state.pool,
      None,
      None,
      None,
      5,
      0,
      include_hidden,
    )
    .await
    .unwrap_or_default()
    .iter()
    .map(eval_view)
    .collect();
  let announcements = circus_common::repo::news::list(&state.pool, 3, 0)
    .await
    .unwrap_or_default();

  Ok(view! {
    document(title: "Dashboard", viewer: &viewer, topbar: false,
      <header class="page-header operator-header">
        <div>
          <div class="dashboard-title-row">
            <h1>"Dashboard"</h1>
          </div>
          <p class="page-subtitle">"Evaluations, builds, agents, and project health."</p>
        </div>
        <div class="operator-header-actions">
          if viewer.auth_name.is_empty() {
            <a class="btn btn-secondary" href="/login">"Login"</a>
          } else {
            <a class="auth-user" href="/account">(viewer.auth_name.clone())</a>
            <form method="POST" action="/logout">
              <button class="btn-ghost" type="submit">"Logout"</button>
            </form>
          }
        </div>
        <form class="operator-toolbar" method="get" action="/builds">
          <input
            class="dashboard-search"
            type="search"
            name="job_name"
            placeholder="Filter builds by job name"
            aria-label="Filter builds by job name"
          >
          <select class="dashboard-system" name="system" aria-label="Filter builds by system">
            <option value="">"All systems"</option>
            for system in dashboard_system_filters(&overview) {
              <option value=(system.clone())>(system)</option>
            }
          </select>
          <button class="btn btn-small btn-secondary" type="submit">"View builds"</button>
        </form>
      </header>
      announcement_lines(items: announcements)
      live_totals()
      <section class="dashboard-grid" aria-label="Build farm overview">
        <div class="operator-primary">
          projects_panel(
            projects: overview.projects.iter().map(ProjectSummaryView::from).collect(),
            is_admin: viewer.is_admin,
          )
          recent_builds_panel(search: search, status: status)
          agents_panel(
            workers: overview.workers.iter().map(WorkerSummaryView::from).collect(),
            show_names: !viewer.auth_name.is_empty(),
          )
        </div>
        <aside class="operator-sidebar" aria-label="Build farm inspector">
          queue_panel(
            queue: overview.queue_by_system.iter().map(QueueSystemView::from).collect(),
          )
          recent_evals_panel(evals: recent_evals)
        </aside>
      </section>
    )
  })
}

#[component]
async fn announcement_lines(
  cx: &Cx,
  items: Vec<NewsItem>,
) -> Result<impl View> {
  Ok(view! {
    if !items.is_empty() {
      <div class="announcements" role="status">
        for item in items {
          <div class="announcement-line">
            <span><strong>(item.title)</strong> ": " (item.content)</span>
            <button
              type="button"
              class="btn-ghost announcement-close"
              aria-label="Dismiss announcement"
              onclick="this.parentElement.remove()"
            >
              "×"
            </button>
          </div>
        }
      </div>
    }
  })
}

#[derive(Clone, Copy)]
struct Totals {
  total:     i64,
  succeeded: i64,
  failed:    i64,
  running:   i64,
  pending:   i64,
}

const fn share(part: i64, whole: i64) -> i64 {
  if whole > 0 { part * 100 / whole } else { 0 }
}

#[component]
async fn metric_strip(cx: &Cx, totals: Totals) -> Result<impl View> {
  let finished = totals.total - totals.running - totals.pending;
  let success_rate = if finished > 0 {
    format!("{}%", totals.succeeded * 100 / finished)
  } else {
    "-".to_owned()
  };

  Ok(view! {
    <section class="metric-strip" aria-label="Build farm metrics">
      <a class="metric-cell" href="/builds">
        <span>"Total builds"</span>
        <strong>(totals.total)</strong>
        <small>"all tracked builds"</small>
      </a>
      <a class="metric-cell metric-success" href="/builds?status=succeeded">
        <span>"Succeeded"</span>
        <strong>(totals.succeeded)</strong>
        <small>(share(totals.succeeded, totals.total)) "% of all builds"</small>
      </a>
      <a class="metric-cell metric-failed" href="/builds?status=failed">
        <span>"Failed"</span>
        <strong>(totals.failed)</strong>
        <small>(share(totals.failed, totals.total)) "% of all builds"</small>
      </a>
      <a class="metric-cell metric-running" href="/builds?status=running">
        <span>"Running"</span>
        <strong>(totals.running)</strong>
        <small>"currently running"</small>
      </a>
      <a class="metric-cell" href="/queue">
        <span>"Queued"</span>
        <strong>(totals.pending)</strong>
        <small>"pending now"</small>
      </a>
      <a class="metric-cell metric-success" href="/builds?status=succeeded">
        <span>"Success rate"</span>
        <strong>(success_rate)</strong>
        <small>"completed / finished"</small>
      </a>
    </section>
  })
}

#[component]
async fn projects_panel(
  cx: &Cx,
  projects: Vec<ProjectSummaryView>,
  is_admin: bool,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel projects-panel">
      <div class="panel-header">
        <h2>"Projects"</h2>
        <span class="panel-actions">
          <a href="/projects">"all projects"</a>
          if is_admin {
            <a href="/projects/new">"new project"</a>
          }
        </span>
      </div>
      if projects.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">"No projects yet"</div>
          if is_admin {
            <div class="empty-hint">
              <a href="/projects/new">"Create a project"</a>
              " to get started."
            </div>
          }
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table class="data-table dense-table">
            <thead>
              <tr>
                <th>"Project"</th>
                <th class="numeric" style="width:5rem">"Jobsets"</th>
                <th>"Last eval"</th>
                <th>"Eval status"</th>
                <th class="numeric" style="width:6rem">"Failing jobs"</th>
                <th class="numeric" style="width:5rem">"Queued"</th>
                <th>"Systems"</th>
                <th>"Updated"</th>
              </tr>
            </thead>
            <tbody>
              for project in projects {
                <tr>
                  <td class="truncate" title=(project.name.clone())>
                    <a href=(format!("/project/{}", project.id))>(project.name)</a>
                  </td>
                  <td class="numeric">(project.jobset_count)</td>
                  <td class="mono nowrap">(project.last_eval_time)</td>
                  <td>
                    <span class=(format!("status status-{}", project.last_eval_class))>
                      (project.last_eval_status)
                    </span>
                  </td>
                  <td class="numeric">
                    <a href="/builds?status=failed">(project.failing_jobs)</a>
                  </td>
                  <td class="numeric">
                    <a href="/queue">(project.queued_jobs)</a>
                  </td>
                  <td class="mono truncate" title=(project.systems.clone())>(project.systems)</td>
                  <td class="mono nowrap">(project.updated_at)</td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
    </section>
  })
}

/// The home page's build counts, reloaded whenever a build changes.
#[shard]
async fn live_totals(cx: &Cx) -> Result<impl View> {
  shard_viewer(cx, DashboardPage::Home).await?;
  let state = context::<AppState>(cx);
  let load = async || {
    let stats = circus_common::repo::builds::get_stats(&state.pool).await?;
    Ok::<_, circus_common::error::CiError>(Totals {
      total:     stats.total_builds.unwrap_or(0),
      succeeded: stats.completed_builds.unwrap_or(0),
      failed:    stats.failed_builds.unwrap_or(0),
      running:   stats.running_builds.unwrap_or(0),
      pending:   stats.pending_builds.unwrap_or(0),
    })
  };
  let mut changed = BuildsChanged::subscribe(cx);
  let mut totals = load().await?;

  Ok(live! {
    loop {
      let token = emit! { metric_strip(totals: totals) }?;

      if changed.next(cx, DashboardPage::Home, false).await?.is_none() {
        break Ok(token);
      }

      match load().await {
        Ok(fresh) => totals = fresh,
        Err(error) => tracing::warn!("Failed to reload build totals: {error}"),
      }
    }
  })
}

#[component]
async fn recent_builds_panel(
  cx: &Cx,
  search: String,
  status: String,
) -> Result<impl View> {
  let options = [
    ("", "All status"),
    ("failed", "Failed"),
    ("succeeded", "Succeeded"),
    ("running", "Running"),
    ("pending", "Queued"),
  ];

  Ok(view! {
    <section class="panel panel-recent">
      <div class="panel-header">
        <h2>"Builds"</h2>
        <a href="/builds">"all builds"</a>
      </div>
      <form class="filter-bar" method="get" action="/">
        <input
          type="search"
          name="q"
          value=(search.clone())
          aria-label="Filter recent builds"
          placeholder="filter project, job, system"
        >
        <select name="status" aria-label="Filter recent builds by status">
          for (value, label) in options {
            <option value=(value) selected=(status == value)>(label)</option>
          }
        </select>
        <button class="btn btn-small btn-secondary" type="submit">"Filter"</button>
      </form>
      recent_builds_table(search: search, status: status.clone())
    </section>
  })
}

/// Recent builds matching the home filter, reloaded whenever a build changes.
#[shard]
async fn recent_builds_table(
  cx: &Cx,
  search: String,
  status: String,
) -> Result<impl View> {
  shard_viewer(cx, DashboardPage::Home).await?;
  let state = context::<AppState>(cx);
  let needle = search.trim().to_lowercase();
  let mut changed = BuildsChanged::subscribe(cx);
  let mut recent = operator::recent_builds(state)
    .await
    .map_err(|error| error.0)?;

  Ok(live! {
    loop {
      let builds: Vec<BuildView> = recent
        .iter()
        .map(BuildView::from)
        .filter(|build| status.is_empty() || build.status_class == status)
        .filter(|build| {
          needle.is_empty()
            || [&build.project_name, &build.job_name, &build.system]
              .iter()
              .any(|field| field.to_lowercase().contains(&needle))
        })
        .collect();
      let token = emit! {
      if builds.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">"No builds yet"</div>
          <div class="empty-hint">"Builds appear once an evaluation produces jobs."</div>
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table class="data-table dense-table">
            <thead>
              <tr>
                <th>"Build"</th>
                <th>"Project"</th>
                <th>"Job"</th>
                <th>"System"</th>
                <th>"Status"</th>
                <th>"Duration"</th>
                <th>"Created"</th>
                <th>"Log"</th>
              </tr>
            </thead>
            <tbody>
              #[key(build.id.as_u128())]
              for build in builds {
                <tr>
                  build_id_cell(id: build.id, id_short: build.id_short)
                  <td class="truncate" title=(build.project_name.clone())>
                    entity_link(kind: "project", id: build.project_id, name: build.project_name)
                  </td>
                  <td class="mono truncate" title=(build.job_name.clone())>(derivation_name(&build.job_name))</td>
                  <td class="mono nowrap">(build.system)</td>
                  <td>
                    <span class=(format!("status status-{}", build.status_class))>(build.status_text)</span>
                  </td>
                  <td class="mono">(build.duration)</td>
                  <td class="nowrap">local_time(at: build.created_at, zone: false)</td>
                  log_cell(
                    id: build.id,
                    has_log: build.has_log,
                    running: build.status_class == "running",
                  )
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
      }?;

      if changed.next(cx, DashboardPage::Home, false).await?.is_none() {
        break Ok(token);
      }

      match operator::recent_builds(state).await {
        Ok(fresh) => recent = fresh,
        Err(error) => tracing::warn!("Failed to reload recent builds: {}", error.0),
      }
    }
  })
}

#[component]
async fn agents_panel(
  cx: &Cx,
  workers: Vec<WorkerSummaryView>,
  show_names: bool,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel panel-agents">
      <div class="panel-header">
        <h2>"Agents"</h2>
        <a href="/admin#agents">"manage"</a>
      </div>
      if workers.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">"No agents"</div>
          <div class="empty-hint">"No agent sessions have checked in."</div>
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table class="data-table dense-table">
            <thead>
              <tr>
                <th>"Agent"</th>
                <th>"System"</th>
                <th>"Status"</th>
                <th>"Load"</th>
              </tr>
            </thead>
            <tbody>
              for (index, worker) in workers.into_iter().enumerate() {
                <tr>
                  <td class="truncate">
                    if show_names {
                      <strong title=(worker.name.clone())>(worker.name)</strong>
                    } else {
                      <strong>"Agent #" (index + 1)</strong>
                    }
                  </td>
                  <td class="mono nowrap">(worker.system)</td>
                  <td>
                    <span class=(format!("status status-{}", worker.status_class))>(worker.status_text)</span>
                  </td>
                  <td class="mono nowrap">(worker.current_jobs) "/" (worker.max_jobs)</td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
    </section>
  })
}

#[component]
async fn queue_panel(
  cx: &Cx,
  queue: Vec<QueueSystemView>,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel panel-queue">
      <div class="panel-header">
        <h2>"Queue"</h2>
        <a href="/queue">"queue"</a>
      </div>
      <h3>"Queued by system"</h3>
      if queue.is_empty() {
        <div class="section-empty">"No queued builds."</div>
      } else {
        <ul class="summary-list">
          for item in queue {
            <li>
              <a href=(format!("/builds?status=pending&system={}", item.system))>
                <span class="mono">(item.system)</span>
                <strong class="numeric">(item.count)</strong>
              </a>
            </li>
          }
        </ul>
      }
    </section>
  })
}

#[component]
async fn recent_evals_panel(
  cx: &Cx,
  evals: Vec<EvalView>,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel panel-recent-evals">
      <div class="panel-header">
        <h2>"Recent evaluations"</h2>
        <a href="/evaluations">"all"</a>
      </div>
      if evals.is_empty() {
        <div class="section-empty">"No recent evaluations."</div>
      } else {
        <ul class="summary-list">
          for eval in evals {
            <li>
              <a href=(format!("/evaluation/{}", eval.id))>
                <span class="mono">(eval.commit_short)</span>
                <span class=(format!("status status-{}", eval.status_class))>(eval.status_text)</span>
              </a>
            </li>
          }
        </ul>
      }
    </section>
  })
}

#[component]
async fn build_id_cell(
  cx: &Cx,
  id: Uuid,
  id_short: String,
) -> Result<impl View> {
  Ok(view! {
    <td class="mono">
      <a href=(format!("/build/{id}")) title=(id.to_string()) aria-label=(format!("Build {id}"))>
        "#" (id_short)
      </a>
    </td>
  })
}

/// A link to a project or jobset, or a dash when the build has lost it.
#[component]
async fn entity_link(
  cx: &Cx,
  kind: &str,
  id: Option<Uuid>,
  name: String,
) -> Result<impl View> {
  Ok(view! {
    match id {
      Some(id) => <a href=(format!("/{kind}/{id}"))>(name)</a>,
      None => "-",
    }
  })
}

#[component]
async fn log_cell(
  cx: &Cx,
  id: Uuid,
  has_log: bool,
  running: bool,
) -> Result<impl View> {
  Ok(view! {
    <td>
      if running {
        <a href=(format!("/build/{id}/log"))>"live"</a>
      } else if has_log {
        <a href=(format!("/build/{id}/log"))>"log"</a>
      } else {
        "-"
      }
    </td>
  })
}

#[query_params(error = bad_request)]
pub(in crate::routes::dashboard) struct BuildFilterParams {
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  status:   Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  system:   Option<String>,
  #[serde(
    default,
    deserialize_with = "crate::routes::serde_util::empty_string_as_none"
  )]
  job_name: Option<String>,
  limit:    Option<i64>,
  offset:   Option<i64>,
}

#[page("/builds")]
async fn builds_page(cx: &Cx) -> Result<impl View> {
  let viewer = viewer(cx, DashboardPage::Builds).await?;
  let params = query_params::<BuildFilterParams>(cx)?;
  let status = params.status.clone().unwrap_or_default();
  let system = params.system.clone().unwrap_or_default();
  let job = params.job_name.clone().unwrap_or_default();
  let statuses = [
    ("", "All"),
    ("pending", "Pending"),
    ("running", "Running"),
    ("succeeded", "Succeeded"),
    ("failed", "Failed"),
  ];

  Ok(view! {
    document(title: "Builds", viewer: &viewer,
      <h1>"Builds"</h1>
      <form method="get" action="/builds" class="filter-form">
        <label>
          "Status: "
          <select name="status">
            for (value, label) in statuses {
              <option value=(value) selected=(status == value)>(label)</option>
            }
          </select>
        </label>
        <label>
          "System: "
          <input type="text" name="system" value=(system.clone()) placeholder="e.g. x86_64-linux">
        </label>
        <label>
          "Job: "
          <input type="text" name="job_name" value=(job.clone()) placeholder="job name">
        </label>
        <button type="submit" class="btn btn-secondary">"Filter"</button>
      </form>
      builds_table(
        status: params.status.clone(),
        system: params.system.clone(),
        job_name: params.job_name.clone(),
        limit: params.limit,
        offset: params.offset,
      )
    )
  })
}

/// The filtered build list, reloaded whenever a build changes.
#[shard]
async fn builds_table(
  cx: &Cx,
  status: Option<String>,
  system: Option<String>,
  job_name: Option<String>,
  limit: Option<i64>,
  offset: Option<i64>,
) -> Result<impl View> {
  shard_viewer(cx, DashboardPage::Builds).await?;
  let state = context::<AppState>(cx);
  let limit = limit.unwrap_or(50).clamp(1, 200);
  let offset = offset.unwrap_or(0).max(0);
  let mut changed = BuildsChanged::subscribe(cx);

  Ok(live! {
    loop {
      let items = circus_common::repo::builds::list_filtered(
        &state.pool,
        None,
        status.as_deref(),
        system.as_deref(),
        job_name.as_deref(),
        Some("build"),
        limit,
        offset,
      )
      .await
      .unwrap_or_default();
      let total = circus_common::repo::builds::count_filtered(
        &state.pool,
        None,
        status.as_deref(),
        system.as_deref(),
        job_name.as_deref(),
        Some("build"),
      )
      .await
      .unwrap_or(0);
      let pagination = Pagination::new(total, offset, limit);

      let mut context_by_eval = HashMap::new();
      for item in &items {
        if context_by_eval.contains_key(&item.evaluation_id) {
          continue;
        }

        let Ok(eval) =
          circus_common::repo::evaluations::get(&state.pool, item.evaluation_id)
            .await
        else {
          continue;
        };
        let Ok(jobset) =
          circus_common::repo::jobsets::get(&state.pool, eval.jobset_id).await
        else {
          continue;
        };
        let Ok(project) =
          circus_common::repo::projects::get(&state.pool, jobset.project_id).await
        else {
          continue;
        };
        context_by_eval.insert(
          item.evaluation_id,
          (project.id, project.name, jobset.id, jobset.name),
        );
      }

      let rows: Vec<BuildView> = items
        .iter()
        .map(|item| {
          context_by_eval.get(&item.evaluation_id).map_or_else(
            || build_view(item),
            |(project_id, project_name, jobset_id, jobset_name)| {
              build_view_with_context(
                item,
                *project_id,
                project_name,
                *jobset_id,
                jobset_name,
              )
            },
          )
        })
        .collect();
      let page_href = |page_offset: i64| {
        let query: String = url::form_urlencoded::Serializer::new(String::new())
          .append_pair("offset", &page_offset.to_string())
          .append_pair("limit", &limit.to_string())
          .append_pair("status", status.as_deref().unwrap_or_default())
          .append_pair("system", system.as_deref().unwrap_or_default())
          .append_pair("job_name", job_name.as_deref().unwrap_or_default())
          .finish();
        format!("/builds?{query}")
      };
      let prev_href = page_href(pagination.prev_offset);
      let next_href = page_href(pagination.next_offset);
      let token = emit! {
      if rows.is_empty() {
        <div class="empty">
          <div class="empty-title">"No builds match filters"</div>
          <div class="empty-hint">"Try adjusting the filters above or wait for builds to be queued."</div>
        </div>
      } else {
        <div class="table-wrap">
          <table class="data-table dense-table">
            <thead>
              <tr>
                <th>"Build"</th>
                <th>"Project"</th>
                <th>"Jobset"</th>
                <th>"Job"</th>
                <th>"System"</th>
                <th>"Status"</th>
                <th>"Duration"</th>
                <th>"Created"</th>
                <th>"Log"</th>
              </tr>
            </thead>
            <tbody>
              #[key(build.id.as_u128())]
              for build in rows {
                <tr>
                  build_id_cell(id: build.id, id_short: build.id_short)
                  <td class="truncate" title=(build.project_name.clone())>
                    entity_link(kind: "project", id: build.project_id, name: build.project_name)
                  </td>
                  <td class="mono truncate">
                    entity_link(kind: "jobset", id: build.jobset_id, name: build.jobset_name)
                  </td>
                  <td class="mono truncate" title=(build.job_name.clone())>
                    <a href=(format!("/build/{}", build.id))>(derivation_name(&build.job_name))</a>
                  </td>
                  <td class="mono nowrap">(build.system)</td>
                  <td>
                    <span class=(format!("status status-{}", build.status_class))>(build.status_text)</span>
                  </td>
                  <td class="mono">(build.duration)</td>
                  <td class="nowrap">local_time(at: build.created_at, zone: false)</td>
                  log_cell(
                    id: build.id,
                    has_log: build.has_log,
                    running: build.status_class == "running",
                  )
                </tr>
              }
            </tbody>
          </table>
        </div>
        if pagination.total_pages > 1 {
          <nav class="pagination">
            if pagination.has_prev {
              <a href=(prev_href) class="btn btn-small btn-secondary">"« Previous"</a>
            }
            <span class="text-muted">"Page " (pagination.page) " of " (pagination.total_pages)</span>
            if pagination.has_next {
              <a href=(next_href) class="btn btn-small btn-secondary">"Next »"</a>
            }
          </nav>
        }
      }
      }?;

      if changed.next(cx, DashboardPage::Builds, false).await?.is_none() {
        break Ok(token);
      }
    }
  })
}

struct Lineage {
  eval_id:      Uuid,
  commit_short: String,
  jobset_id:    Uuid,
  jobset_name:  String,
  project_id:   Uuid,
  project_name: String,
}

async fn lineage(state: &AppState, evaluation_id: Uuid) -> Result<Lineage> {
  let eval = circus_common::repo::evaluations::get(&state.pool, evaluation_id)
    .await
    .ok()
    .ok_or_not_found()?;
  let jobset = circus_common::repo::jobsets::get(&state.pool, eval.jobset_id)
    .await
    .ok()
    .ok_or_not_found()?;
  let project =
    circus_common::repo::projects::get(&state.pool, jobset.project_id)
      .await
      .ok()
      .ok_or_not_found()?;

  Ok(Lineage {
    eval_id:      eval.id,
    commit_short: eval.commit_hash.chars().take(12).collect(),
    jobset_id:    jobset.id,
    jobset_name:  jobset.name,
    project_id:   project.id,
    project_name: project.name,
  })
}

#[page("/build/{id}")]
async fn build_page(cx: &Cx) -> Result<impl View> {
  let viewer = viewer(cx, DashboardPage::Build).await?;
  let state = context::<AppState>(cx);
  let id = *id(cx)?;
  let build = circus_common::repo::builds::get(&state.pool, id)
    .await
    .ok()
    .ok_or_not_found()?;
  let lineage = lineage(state, build.evaluation_id).await?;
  let products =
    circus_common::repo::build_products::list_for_build(&state.pool, id)
      .await
      .unwrap_or_default();
  let dependencies: Vec<BuildView> =
    circus_common::repo::build_dependencies::list_dependency_builds(
      &state.pool,
      id,
    )
    .await
    .unwrap_or_default()
    .iter()
    .map(build_view)
    .collect();
  let dependents: Vec<BuildView> =
    circus_common::repo::build_dependencies::list_dependent_builds(
      &state.pool,
      id,
    )
    .await
    .unwrap_or_default()
    .iter()
    .map(build_view)
    .collect();
  let package_changes = circus_common::repo::build_closure_diffs::get(
    &state.pool,
    id,
  )
  .await
  .unwrap_or_else(|error| {
    tracing::warn!(build_id = %id, "Failed to load the closure diff: {error}");
    None
  })
  .map(|diff| {
    PackageChangesView {
      against_build_id: diff.against_build_id,
      against_short:    diff.against_commit.chars().take(12).collect(),
      changes:          diff
        .changes
        .into_iter()
        .map(|change| {
          PackageChangeView {
            name: change.name,
            kind: change.kind.as_str(),
            old:  change.old.join(", "),
            new:  change.new.join(", "),
          }
        })
        .collect(),
    }
  });
  let build = build_view(&build);
  let title = format!("{} {}", build.kind_label, build.job_name);

  Ok(view! {
    document(title: &title, viewer: &viewer,
      <nav class="breadcrumbs">
        <a href="/projects">"Projects"</a>
        <span class="sep">"/"</span>
        <a href=(format!("/project/{}", lineage.project_id))>(lineage.project_name.clone())</a>
        <span class="sep">"/"</span>
        <a href=(format!("/project/{}#jobsets", lineage.project_id))>"Jobsets"</a>
        <span class="sep">"/"</span>
        <a href=(format!("/jobset/{}", lineage.jobset_id))>(lineage.jobset_name.clone())</a>
        <span class="sep">"/"</span>
        <a href=(format!("/evaluation/{}", lineage.eval_id))>(lineage.commit_short.clone())</a>
      </nav>
      <h1>(build.kind_label.clone()) ": " (build.job_name.clone())</h1>
      live_overview(id: id.to_string())
      <section class="panel build-detail-section">
        <div class="panel-header">
          <h2>"Reproduce This Build"</h2>
        </div>
        <div class="panel-body">
          <p class="text-muted">"To reproduce this build locally, run one of the following commands:"</p>
          <div class="code-block">
            <strong>"Using Nix (flakes):"</strong>
            <pre><code>"nix build " (build.drv_path.clone()) "^*"</code></pre>
          </div>
          <div class="code-block">
            <strong>"Using legacy nix-build:"</strong>
            <pre><code>"nix-build " (build.drv_path.clone())</code></pre>
          </div>
          <p class="text-muted">
            "Note: You may need to add this server as a substituter to avoid rebuilding dependencies."
          </p>
        </div>
      </section>
      <section class="panel build-detail-section">
        <div class="panel-header">
          <h2>"Dependencies"</h2>
        </div>
        if dependencies.is_empty() && dependents.is_empty() {
          <div class="empty compact-empty">
            <div class="empty-title">"No build dependency relationships recorded."</div>
          </div>
        } else {
          <div class="panel-body">
            <div class="split-grid">
              related_builds(title: "Required Builds", empty: "No dependencies.", builds: dependencies)
              related_builds(title: "Dependent Builds", empty: "No dependents.", builds: dependents)
            </div>
          </div>
        }
      </section>
      if let Some(diff) = package_changes {
        package_changes_panel(diff: diff)
      }
      products_panel(build_id: build.id, products: products)
    )
  })
}

#[component]
async fn package_changes_panel(
  cx: &Cx,
  diff: PackageChangesView,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel build-detail-section">
      <div class="panel-header">
        <h2>"Package Changes"</h2>
        <span>
          "since "
          <a href=(format!("/build/{}", diff.against_build_id))><code class="commit-ref">(diff.against_short)</code></a>
        </span>
      </div>
      if diff.changes.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">"Same package versions as the last success."</div>
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table class="dense-table">
            <colgroup>
              <col style="width:30%">
              <col style="width:14%">
              <col style="width:28%">
              <col style="width:28%">
            </colgroup>
            <thead>
              <tr>
                <th>"Package"</th>
                <th>"Change"</th>
                <th>"Before"</th>
                <th>"After"</th>
              </tr>
            </thead>
            <tbody>
              for change in diff.changes {
                <tr>
                  <td>(change.name)</td>
                  <td><span class=(format!("package-change package-{}", change.kind))>(change.kind)</span></td>
                  <td class="mono-trunc">(change.old)</td>
                  <td class="mono-trunc">(change.new)</td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
    </section>
  })
}

/// What the overview panel shows, reloaded whenever a build changes.
struct Overview {
  details:       BuildView,
  builder_label: String,
  broke_in:      Option<BrokeInView>,
  closure:       Option<ClosureView>,
  /// The usual duration, and when a running build should finish.
  expected:      Option<(String, Option<i64>)>,
}

async fn load_overview(state: &AppState, id: Uuid) -> Option<Overview> {
  let build = circus_common::repo::builds::get(&state.pool, id)
    .await
    .ok()?;
  let broke_in = if is_failed_status(build.status) {
    circus_common::repo::builds::broke_in(&state.pool, id)
      .await
      .unwrap_or_else(|error| {
        tracing::warn!(build_id = %id, "Failed to find where the job broke: {error}");
        None
      })
      .map(|found| {
        BrokeInView {
          build_id:              found.build_id,
          commit_short:          found.commit_hash.chars().take(12).collect(),
          commit_subject:        found.commit_subject.unwrap_or_default(),
          last_success_build_id: found.last_success_build_id,
          last_success_short:    found
            .last_success_commit
            .chars()
            .take(12)
            .collect(),
        }
      })
  } else {
    None
  };
  let builder_label = match build.agent_machine_id {
    Some(machine_id) => {
      circus_common::repo::builder_sessions::get(&state.pool, machine_id)
        .await
        .map_or_else(|_| "local".to_owned(), |session| session.name)
    },
    None => "local".to_owned(),
  };

  let history = circus_common::repo::builds::job_history(&state.pool, id, 20)
    .await
    .unwrap_or_else(|error| {
      tracing::warn!(build_id = %id, "Failed to load the job's history: {error}");
      Vec::new()
    });
  let closure = build.closure_size.map(|size| {
    let change = history
      .iter()
      .find_map(|past| {
        let past_size = past
          .closure_size
          .filter(|_| past.status == BuildStatus::Succeeded)?;
        Some((past, past_size))
      })
      .map(|(past, past_size)| {
        let delta = size - past_size;
        let (text, class) = match delta.signum() {
          1 => (format!("+{}", format_bytes(delta)), "grew"),
          -1 => (format!("-{}", format_bytes(-delta)), "shrank"),
          _ => ("unchanged".to_owned(), "same"),
        };
        ClosureChangeView {
          text,
          class,
          build_id: past.build_id,
          commit_short: past.commit_hash.chars().take(12).collect(),
        }
      });
    ClosureView {
      size: format_bytes(size),
      exact: format_exact_bytes(size),
      change,
    }
  });
  let expected_secs = if build.status.is_finished() {
    None
  } else {
    circus_common::repo::builds::expected_durations(&state.pool, &[id])
      .await
      .unwrap_or_else(|error| {
        tracing::warn!(build_id = %id, "Failed to estimate the build's duration: {error}");
        HashMap::new()
      })
      .remove(&id)
  };
  let expected = expected_secs.map(|secs| {
    let eta = build.started_at.map(|started| started.as_second() + secs);
    (operator::format_elapsed(secs), eta)
  });

  Some(Overview {
    details: build_view(&build),
    builder_label,
    broke_in,
    closure,
    expected,
  })
}

/// The overview panel, reloaded when the build changes and ticking while it
/// runs.
#[shard]
async fn live_overview(cx: &Cx, id: String) -> Result<impl View> {
  shard_viewer(cx, DashboardPage::Build).await?;
  let id = id.parse::<Uuid>().ok().ok_or_not_found()?;
  let state = context::<AppState>(cx);
  let mut changed = BuildsChanged::subscribe(cx);
  let mut overview = load_overview(state, id).await.ok_or_not_found()?;

  Ok(live! {
    loop {
      let running = overview.details.started_epoch.is_some()
        && overview.details.duration.is_empty();
      let token = emit! { build_overview(overview: &overview) }?;

      match changed.next(cx, DashboardPage::Build, running).await? {
        None => break Ok(token),
        Some(Wake::Changed(_)) => {
          if let Some(fresh) = load_overview(state, id).await {
            overview = fresh;
          }
        },
        Some(Wake::Tick) => {},
      }
    }
  })
}

#[component]
async fn build_overview(cx: &Cx, overview: &Overview) -> Result<impl View> {
  let Overview {
    details,
    builder_label,
    broke_in,
    closure,
    expected,
  } = overview;
  let signed = if details.signed { "Yes" } else { "No" };

  Ok(view! {
    <section class="panel build-detail-section">
      <div class="panel-header">
        <h2>"Overview"</h2>
      </div>
      <div class="panel-body">
        <div class="build-meta">
          meta_item(label: "Status",
            <span class=(format!("badge badge-{}", details.status_class))>(details.status_text.as_str())</span>
          )
          meta_item(label: "Kind", (details.kind_label.as_str()))
          meta_item(label: "System", (details.system.as_str()))
          meta_item(label: "Builder", (builder_label.as_str()))
          meta_item(label: "Created", local_time(at: details.created_at, zone: true))
          if let Some(at) = details.started_at {
            meta_item(label: "Started", local_time(at: at, zone: true))
          }
          if let Some(at) = details.completed_at {
            meta_item(label: "Completed", local_time(at: at, zone: true))
          }
          match (details.started_epoch, details.duration.is_empty()) {
            (Some(started), true) => meta_item(label: "Elapsed", (elapsed_since(started))),
            (Some(started), false) => meta_item(label: "Duration", (elapsed_since(started))),
            (None, false) => meta_item(label: "Duration", (details.duration.as_str())),
            (None, true) => {},
          }
          if let Some((usual, eta)) = expected {
            meta_item(label: "Usually takes",
              (usual.clone())
              if let Some(until) = eta {
                <span class="eta">(eta_text(*until))</span>
              }
            )
          }
          meta_item(label: "Priority", (details.priority))
          meta_item(label: "Signed", (signed))
          if details.is_aggregate {
            meta_item(label: "Aggregate", "Yes")
          }
          meta_item(label: "Derivation", <code>(details.drv_path.as_str())</code>)
          if !details.output_path.is_empty() {
            meta_item(label: "Output", <code>(details.output_path.as_str())</code>)
          }
          if let Some(closure) = closure {
            meta_item(label: "Closure size",
              <span title=(closure.exact.clone())>(closure.size.clone())</span>
              if let Some(change) = &closure.change {
                <span class="closure-change">
                  <span class=(format!("closure-{}", change.class))>(change.text.clone())</span>
                  " since "
                  <a href=(format!("/build/{}", change.build_id))><code class="commit-ref">(change.commit_short.clone())</code></a>
                </span>
              }
            )
          }
          if let Some(broke) = broke_in {
            <div class="build-meta-item build-meta-wide">
              <span class="build-meta-label">"Broke in"</span>
              <span class="build-meta-value">
                if broke.build_id == details.id {
                  "This evaluation"
                } else {
                  <a href=(format!("/build/{}", broke.build_id))><code class="commit-ref">(broke.commit_short.as_str())</code></a>
                }
                if !broke.commit_subject.is_empty() {
                  <span class="commit-message">(broke.commit_subject.as_str())</span>
                }
                <span class="broke-in-since">
                  "Last passed at "
                  <a href=(format!("/build/{}", broke.last_success_build_id))><code class="commit-ref">(broke.last_success_short.as_str())</code></a>
                </span>
              </span>
            </div>
          }
        </div>
        if !details.error_lines.is_empty() {
          <section class="build-error">
            <h2 class="section-title">"Errors"</h2>
            <ul class="error-log">
              for line in &details.error_lines {
                <li class=(format!("error-log-line error-log-{}", line.level))>(line.text.as_str())</li>
              }
            </ul>
          </section>
        } else if !details.error_message.is_empty() {
          <section class="build-error">
            <h2 class="section-title">"Errors"</h2>
            <pre class="error-log-raw">(details.error_message.as_str())</pre>
          </section>
        }
        if details.status_class == "running" {
          <p>
            <a class="btn btn-small btn-secondary" href=(format!("/build/{}/log", details.id))>"View live log"</a>
          </p>
        } else if details.has_log {
          <p>
            <a class="btn btn-small btn-secondary" href=(format!("/build/{}/log", details.id))>"View full log"</a>
          </p>
        }
      </div>
    </section>
  })
}

#[component]
async fn meta_item(
  cx: &Cx,
  label: &str,
  child: topcoat::view::Child<'_>,
) -> Result<impl View> {
  Ok(view! {
    <div class="build-meta-item">
      <span class="build-meta-label">(label)</span>
      <span class="build-meta-value">(child)</span>
    </div>
  })
}

#[component]
async fn related_builds(
  cx: &Cx,
  title: &str,
  empty: &str,
  builds: Vec<BuildView>,
) -> Result<impl View> {
  Ok(view! {
    <section>
      <h3 class="section-title">(title)</h3>
      if builds.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">(empty)</div>
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table>
            <thead>
              <tr>
                <th>"Job"</th>
                <th>"Status"</th>
                <th>"System"</th>
                <th>"Output"</th>
              </tr>
            </thead>
            <tbody>
              for dep in builds {
                <tr>
                  <td>
                    <a href=(format!("/build/{}", dep.id)) title=(dep.job_name.as_str())>
                      (derivation_name(&dep.job_name))
                    </a>
                  </td>
                  <td>
                    <span class=(format!("badge badge-{}", dep.status_class))>(dep.status_text)</span>
                  </td>
                  <td>(dep.system)</td>
                  <td>
                    if dep.output_path.is_empty() {
                      "-"
                    } else {
                      <code>(dep.output_path)</code>
                    }
                  </td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
    </section>
  })
}

#[component]
async fn products_panel(
  cx: &Cx,
  build_id: Uuid,
  products: Vec<BuildProduct>,
) -> Result<impl View> {
  Ok(view! {
    <section class="panel build-detail-section">
      <div class="panel-header">
        <h2>"Build Products"</h2>
      </div>
      if products.is_empty() {
        <div class="empty compact-empty">
          <div class="empty-title">"No products recorded."</div>
        </div>
      } else {
        <div class="table-wrap compact-table-wrap">
          <table>
            <thead>
              <tr>
                <th>"Name"</th>
                <th>"Path"</th>
                <th>"Type"</th>
                <th>"Size"</th>
                <th>"SHA-256"</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              for product in products {
                <tr>
                  <td>
                    (product.name) " "
                    if product.is_directory {
                      <span class="badge badge-pending">"dir"</span>
                    }
                  </td>
                  <td><code>(product.path)</code></td>
                  <td>(product.content_type.unwrap_or_else(|| "-".to_owned()))</td>
                  <td>
                    match product.file_size {
                      Some(size) => (format!("{size} B")),
                      None => "-",
                    }
                  </td>
                  <td>
                    match product.sha256_hash {
                      Some(hash) => <code class="hash-short">(hash)</code>,
                      None => "-",
                    }
                  </td>
                  <td>
                    <a
                      href=(format!("/api/v1/builds/{build_id}/products/{}/download", product.id))
                      class="btn btn-small btn-secondary"
                    >
                      "Download"
                    </a>
                  </td>
                </tr>
              }
            </tbody>
          </table>
        </div>
      }
    </section>
  })
}

const LOG_POLL: Duration = Duration::from_millis(250);

async fn load_visible_build(
  state: &AppState,
  id: Uuid,
  is_admin: bool,
) -> Option<Build> {
  let build = circus_common::repo::builds::get(&state.pool, id)
    .await
    .ok()?;

  circus_common::repo::evaluations::get_visible(
    &state.pool,
    build.evaluation_id,
    is_admin,
  )
  .await
  .ok()?;

  Some(build)
}

#[page("/build/{id}/log")]
async fn build_log_page(cx: &Cx) -> Result<impl View> {
  let viewer = viewer(cx, DashboardPage::Build).await?;
  let state = context::<AppState>(cx);
  let id = *id(cx)?;

  let build = load_visible_build(state, id, viewer.is_admin)
    .await
    .ok_or_not_found()?;

  if build.status.is_finished()
    && !crate::routes::logs::has_log_file(&state.config.logs, &build)
      .await
      .unwrap_or(false)
  {
    return Err(topcoat::router::error::not_found().into());
  }

  let lineage = lineage(state, build.evaluation_id).await?;
  let title = format!("Log {}", build.job_name);

  Ok(view! {
    document(title: &title, viewer: &viewer,
      <nav class="breadcrumbs">
        <a href="/projects">"Projects"</a>
        <span class="sep">"/"</span>
        <a href=(format!("/project/{}", lineage.project_id))>(lineage.project_name.clone())</a>
        <span class="sep">"/"</span>
        <a href=(format!("/jobset/{}", lineage.jobset_id))>(lineage.jobset_name.clone())</a>
        <span class="sep">"/"</span>
        <a href=(format!("/evaluation/{}", lineage.eval_id))>(lineage.commit_short.clone())</a>
        <span class="sep">"/"</span>
        <a href=(format!("/build/{}", build.id))>(build.job_name.clone())</a>
        <span class="sep">"/"</span>
        <span class="current">"Log"</span>
      </nav>
      live_build_log(id: id.to_string())
    )
  })
}

/// Streams a running build's log incrementally and renders a finished log once.
#[shard]
async fn live_build_log(cx: &Cx, id: String) -> Result<impl View> {
  let mut is_admin = shard_viewer(cx, DashboardPage::Build).await?.is_admin;
  let state = context::<AppState>(cx);
  let id = id.parse::<Uuid>().ok().ok_or_not_found()?;

  let mut build = load_visible_build(state, id, is_admin)
    .await
    .ok_or_not_found()?;
  let mut tail = LogTail::open(&state.config.logs, &build)
    .await
    .ok_or_not_found()?;
  let mut changed = BuildsChanged::subscribe(cx);
  let following = signal(cx, || true);

  Ok(live! {
    let mut ticks = 0u32;

    'live: loop {
      let live = !build.status.is_finished();
      let details = build_view(&build);

      let token = emit! {
        log_page(
          details: &details,
          parser: tail.parser(),
          live: live,
          following: following.clone(),
        )
      }?;

      if !live {
        break Ok(token);
      }

      loop {
        match changed
          .next_every(cx, DashboardPage::Build, Some(LOG_POLL))
          .await?
        {
          None => break 'live Ok(token),

          Some(Wake::Changed(viewer)) => {
            is_admin = viewer.is_admin;
            build = load_visible_build(state, id, is_admin)
              .await
              .ok_or_not_found()?;
            tail.sync(&build).await;
            break;
          },

          Some(Wake::Tick) => {
            ticks += 1;

            let refreshed = ticks.is_multiple_of(20);
            if refreshed {
              build = load_visible_build(state, id, is_admin)
                .await
                .ok_or_not_found()?;
            }

            let clock_tick = build.started_at.is_some()
              && (refreshed
                || (tail.parser().lines().is_empty()
                  && ticks.is_multiple_of(4)));

            if tail.sync(&build).await || clock_tick {
              break;
            }
          },
        }
      }
    }
  })
}

#[component]
async fn log_page(
  cx: &Cx,
  details: &BuildView,
  parser: &BuildLogParser,
  live: bool,
  following: Signal<bool>,
) -> Result<impl View> {
  let failed = details.status_class == "failed";
  let summary = parser.summary();
  let activities = parser.activities();
  let lines = parser.lines();
  let line_count = lines.len();

  let pressed = expr!({ if following.get() { "true" } else { "false" } });

  let scroll_tail = expr!({
    let on = following.get();
    let _count = line_count;

    if live {
      if on {
        raw!(
          "(() => { queueMicrotask(() => { const el = \
           document.querySelector('.log-lines'); if (el) el.scrollTop = \
           el.scrollHeight; }); return 'true'; })()",
          "true"
        )
      } else {
        "false"
      }
    } else {
      "false"
    }
  });

  Ok(view! {
    <section class="build-log-hero">
      <div class="build-log-title">
        <div class="build-log-kicker">"Build log"</div>
        <h1>(details.job_name.clone())</h1>
        <div class="build-log-meta">
          <span class=(format!("status status-{}", details.status_class))>(details.status_text.clone())</span>
          <span>(details.system.clone())</span>
          if let Some(started) = details.started_epoch.filter(|_| live) {
            <span>(elapsed_since(started))</span>
          } else if !details.duration.is_empty() {
            <span>(details.duration.clone())</span>
          }
          <a href=(format!("/build/{}", details.id))>"Build #" (details.id_short.clone())</a>
          if !live && details.has_log {
            <a href=(format!("/api/v1/builds/{}/log", details.id))>"Raw log"</a>
          }
        </div>
      </div>
      <div class="build-log-facts" aria-label="Build log summary">
        <div class="build-log-fact">
          <strong>(summary.visible_lines)</strong>
          <span>"lines"</span>
        </div>
        <div class="build-log-fact">
          <strong>(summary.activity_count)</strong>
          <span>"activities"</span>
        </div>
        <div class="build-log-fact build-log-fact-error">
          <strong>(summary.error_count)</strong>
          <span>"errors"</span>
        </div>
        <div class="build-log-fact build-log-fact-warn">
          <strong>(summary.warning_count)</strong>
          <span>"warnings"</span>
        </div>
      </div>
    </section>
    <div class="log-layout">
      <aside class="log-activities" aria-label="Build failure summary">
        <div class="log-pane-header">
          <h2>(if failed { "Failure" } else { "Activity" })</h2>
          <span>(summary.activity_count) " activities"</span>
        </div>
        if activities.is_empty() {
          <div class="empty compact-empty">
            <div class="empty-title">
              if live {
                "Waiting for Nix activities..."
              } else {
                "No Nix activity events."
              }
            </div>
          </div>
        } else {
          if failed {
            for activity in activities.iter().filter(|activity| activity.is_failed()) {
              <section class="failure-activity">
                <div class="failure-title">(activity.label.clone())</div>
                <div class="failure-meta">
                  <span>(activity.kind())</span>
                  if !activity.line_range.is_empty() {
                    <span>(activity.line_range.clone())</span>
                  }
                  if !activity.detail.is_empty() {
                    <span>(activity.detail.clone())</span>
                  }
                </div>
              </section>
            }
            <div class="activity-context-title">"Context"</div>
          }
          <ol class="activity-list">
            #[key(idx)]
            for (idx, activity) in activities.iter().enumerate().filter(|(_, activity)| !activity.is_failed()) {
              <li
                class=(format!("activity-item activity-{}", activity.status_class()))
                style=(format!("--activity-depth: {}", activity.depth))
              >
                <span class="activity-dot"></span>
                <div class="activity-body">
                  <span class="activity-label">(activity.label.clone())</span>
                  <div class="activity-meta">
                    <span>(activity.kind())</span>
                    <span>(activity.status())</span>
                    if !activity.detail.is_empty() {
                      <span>(activity.detail.clone())</span>
                    }
                  </div>
                </div>
              </li>
            }
          </ol>
        }
      </aside>
      <section class="log-stream" aria-label="Build log lines">
        <div class="log-pane-header">
          <div class="log-pane-title">
            <h2>"Log Stream"</h2>
            if live {
              <span class="live-indicator">
                <span class="live-dot" aria-hidden="true"></span>
                "Live"
              </span>
            }
          </div>
          <div class="log-pane-actions">
            if live {
              <button
                type="button"
                class="btn btn-small btn-secondary log-follow-btn"
                :aria-pressed=(pressed)
                @click=$(|_e| following.toggle())
              >
                "Follow"
              </button>
            } else {
              <span>"Nix output"</span>
            }
          </div>
        </div>
        if lines.is_empty() {
          <div class="empty compact-empty">
            <div class="empty-title">
              if live {
                <span class="spinner" aria-hidden="true"></span>
                "Waiting for build output..."
              } else {
                "No displayable log lines."
              }
            </div>
            if live {
              <div class="empty-hint">"Output streams here automatically as the build runs."</div>
            }
          </div>
        } else {
          <ol
            class="log-lines"
            :data-following=(scroll_tail)
            @scroll=$(|_e| {
              if live {
                let _yes = true;
                let _no = false;
                let at_bottom = raw!(
                  "((el) => el.scrollHeight - el.scrollTop - el.clientHeight <= 24 ? ${_yes} : ${_no})(${_e}.inner.currentTarget)",
                  true
                );
                following.set(at_bottom);
              }
            })
          >
            #[key(line.number)]
            for line in lines {
              if line.is_phase() {
                <li class="log-line log-line-phase">
                  <span class="log-line-number">(line.number)</span>
                  <span class="log-phase-label">(line.text.clone())</span>
                </li>
              } else {
                <li class=(format!("log-line log-line-{}", line.level_class()))>
                  <span class="log-line-number">(line.number)</span>
                  <span class="log-line-text">(line.text.clone())</span>
                </li>
              }
            }
          </ol>
        }
      </section>
    </div>
  })
}

#[cfg(test)]
mod tests {
  use super::BuildFilterParams;

  #[test]
  fn blank_filter_params_deserialize_to_none() {
    let params = serde_urlencoded::from_str::<BuildFilterParams>(
      "offset=50&limit=50&status=&system=&job_name=",
    )
    .expect("deserialize query");
    assert_eq!(params.status, None);
    assert_eq!(params.system, None);
    assert_eq!(params.job_name, None);
    assert_eq!(params.offset, Some(50));

    let kept = serde_urlencoded::from_str::<BuildFilterParams>("status=failed")
      .expect("deserialize query");
    assert_eq!(kept.status.as_deref(), Some("failed"));
  }
}
