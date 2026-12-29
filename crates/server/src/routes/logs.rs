use std::{os::unix::fs::MetadataExt, path::PathBuf, time::Duration};

use async_compression::tokio::bufread::ZstdDecoder;
use axum::{
  Router,
  extract::{Path, State},
  http::{Extensions, StatusCode},
  response::{
    IntoResponse,
    Response,
    Sse,
    sse::{Event, KeepAlive},
  },
  routing::get,
};
use circus_common::{
  CiError,
  PgPool,
  log_storage::{LogStorage, read_log_file},
};
use futures::StreamExt;
use tokio::{
  fs::File,
  io::{AsyncBufRead, AsyncBufReadExt, BufReader},
  sync::mpsc::{Sender, error::SendError},
  time::sleep,
};
use uuid::Uuid;

use crate::{
  error::ApiError,
  permissions::{self, Permission},
  state::AppState,
};

async fn get_visible_build(
  state: &AppState,
  id: Uuid,
  extensions: &Extensions,
) -> Result<circus_common::Build, ApiError> {
  let build = circus_common::repo::builds::get(&state.pool, id).await?;
  circus_common::repo::evaluations::get_visible(
    &state.pool,
    build.evaluation_id,
    permissions::check(extensions, Permission::Admin),
  )
  .await?;
  Ok(build)
}

/// Resolve a build's canonical finalized log path, falling back to scanning
/// `log_dir` when `build.log_path` is unset.
pub(crate) async fn resolve_log_path(
  config: &circus_config::LogConfig,
  build: &circus_common::Build,
) -> std::io::Result<Option<PathBuf>> {
  let recorded = build
    .log_path
    .as_deref()
    .filter(|path| !path.is_empty())
    .map(PathBuf::from);

  let candidate = match recorded {
    Some(path) => Some(path),
    None => {
      LogStorage::new(config.log_dir.clone(), config.compress)?
        .find_log_path(&build.id)
        .await?
    },
  };

  let Some(path) = candidate else {
    return Ok(None);
  };

  Ok(crate::routes::canonical_log_file(&config.log_dir, &path).await)
}

pub(crate) fn active_log_path(
  config: &circus_config::LogConfig,
  build_id: Uuid,
) -> PathBuf {
  config.log_dir.join(format!("{build_id}.active.log"))
}

/// Whether `build` has either a finalized log or an active log on disk.
pub(crate) async fn has_log_file(
  config: &circus_config::LogConfig,
  build: &circus_common::Build,
) -> std::io::Result<bool> {
  if resolve_log_path(config, build).await?.is_some() {
    return Ok(true);
  }

  let active = active_log_path(config, build.id);
  Ok(
    crate::routes::canonical_log_file(&config.log_dir, &active)
      .await
      .is_some(),
  )
}

/// Tracks an open `<build-id>.active.log` by inode and yields complete lines
/// lossily without splitting multi-byte UTF-8 across partial writes.
pub(crate) struct ActiveLogFile {
  path:    PathBuf,
  reader:  BufReader<File>,
  dev_ino: (u64, u64),
  pending: Vec<u8>,
}

impl ActiveLogFile {
  pub(crate) async fn open(
    config: &circus_config::LogConfig,
    build_id: Uuid,
  ) -> Option<Self> {
    let path = active_log_path(config, build_id);
    let canonical =
      crate::routes::canonical_log_file(&config.log_dir, &path).await?;
    let file = File::open(&canonical).await.ok()?;
    let meta = file.metadata().await.ok()?;

    Some(Self {
      path,
      reader: BufReader::new(file),
      dev_ino: (meta.dev(), meta.ino()),
      pending: Vec::new(),
    })
  }

  pub(crate) async fn was_replaced(&self) -> bool {
    tokio::fs::metadata(&self.path)
      .await
      .is_ok_and(|meta| (meta.dev(), meta.ino()) != self.dev_ino)
  }

  pub(crate) async fn next_line(&mut self, flush_eof: bool) -> Option<String> {
    read_log_line(&mut self.reader, &mut self.pending, flush_eof).await
  }
}

pub(crate) async fn read_log_line(
  reader: &mut (impl AsyncBufRead + Unpin),
  pending: &mut Vec<u8>,
  flush_eof: bool,
) -> Option<String> {
  let mut chunk = Vec::new();

  loop {
    chunk.clear();

    match reader.read_until(b'\n', &mut chunk).await {
      Ok(0) | Err(_) => break,
      Ok(_) => {
        pending.extend_from_slice(&chunk);

        if chunk.ends_with(b"\n") {
          return Some(take_log_line(pending));
        }
      },
    }
  }

  (flush_eof && !pending.is_empty()).then(|| take_log_line(pending))
}

fn take_log_line(pending: &mut Vec<u8>) -> String {
  let line = String::from_utf8_lossy(pending)
    .trim_end_matches(['\r', '\n'])
    .to_owned();
  pending.clear();
  line
}

async fn get_build_log(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
  let build = get_visible_build(&state, id, &extensions).await?;

  let Some(path) = resolve_log_path(&state.config.logs, &build)
    .await
    .map_err(|e| ApiError(CiError::Io(e)))?
  else {
    return Ok(
      (StatusCode::NOT_FOUND, "No log available for this build")
        .into_response(),
    );
  };

  match read_log_file(&path).await {
    Ok(content) => {
      Ok(
        (
          StatusCode::OK,
          [("content-type", "text/plain; charset=utf-8")],
          content,
        )
          .into_response(),
      )
    },
    Err(e) => Err(ApiError(CiError::Io(e))),
  }
}

const STREAM_POLL: Duration = Duration::from_millis(250);

async fn stream_build_log(
  extensions: Extensions,
  State(state): State<AppState>,
  Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
  let build = get_visible_build(&state, id, &extensions).await?;

  if build.status.is_finished()
    && !has_log_file(&state.config.logs, &build)
      .await
      .map_err(|e| ApiError(CiError::Io(e)))?
  {
    return Ok(
      (StatusCode::NOT_FOUND, "No log available for this build")
        .into_response(),
    );
  }

  let (tx, mut rx) = tokio::sync::mpsc::channel(16);
  tokio::spawn(follow_log(
    tx,
    state.config.logs.clone(),
    state.pool.clone(),
    build,
  ));

  let stream = futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
    .map(Ok::<_, std::convert::Infallible>);
  Ok(
    Sse::new(stream)
      .keep_alive(KeepAlive::default())
      .into_response(),
  )
}

/// Streams log lines until the client disconnects, the build completes, or
/// the log cannot be read.
async fn follow_log(
  tx: Sender<Event>,
  config: circus_config::LogConfig,
  pool: PgPool,
  mut build: circus_common::Build,
) -> Result<(), SendError<Event>> {
  loop {
    if tx.is_closed() {
      return Ok(());
    }

    match resolve_log_path(&config, &build).await {
      Ok(Some(path)) => {
        return stream_finished_file(&tx, &path).await;
      },
      Ok(None) => {},
      Err(error) => {
        tracing::warn!(build_id = %build.id, %error, "Failed to locate build log");
        return send_error(&tx, "Failed to locate build log").await;
      },
    }

    if let Some(active) = ActiveLogFile::open(&config, build.id).await {
      return follow_active(&tx, active, &config, &pool, build.id).await;
    }

    if build.status.is_finished() {
      return send_error(&tx, "No log file available").await;
    }

    sleep(Duration::from_millis(500)).await;

    let Ok(refreshed) = circus_common::repo::builds::get(&pool, build.id).await
    else {
      return Ok(());
    };
    build = refreshed;
  }
}

async fn stream_finished_file(
  tx: &Sender<Event>,
  path: &std::path::Path,
) -> Result<(), SendError<Event>> {
  let Ok(file) = File::open(path).await else {
    return send_error(tx, "Failed to open log file").await;
  };

  let mut reader = BufReader::new(file);
  if path.extension().is_some_and(|ext| ext == "zst") {
    send_reader(tx, &mut BufReader::new(ZstdDecoder::new(reader))).await?;
  } else {
    send_reader(tx, &mut reader).await?;
  }

  send_done(tx).await
}

async fn send_reader(
  tx: &Sender<Event>,
  reader: &mut (impl AsyncBufRead + Unpin),
) -> Result<(), SendError<Event>> {
  let mut pending = Vec::new();

  while let Some(line) = read_log_line(reader, &mut pending, true).await {
    tx.send(Event::default().data(line)).await?;
  }

  Ok(())
}

async fn follow_active(
  tx: &Sender<Event>,
  mut active: ActiveLogFile,
  config: &circus_config::LogConfig,
  pool: &PgPool,
  build_id: Uuid,
) -> Result<(), SendError<Event>> {
  let mut empty_polls = 0u32;

  loop {
    let mut sent = false;

    while let Some(line) = active.next_line(false).await {
      tx.send(Event::default().data(line)).await?;
      sent = true;
    }

    if sent {
      empty_polls = 0;
      continue;
    }

    if tx.is_closed() {
      return Ok(());
    }

    if active.was_replaced().await
      && let Some(reopened) = ActiveLogFile::open(config, build_id).await
    {
      active = reopened;
      empty_polls = 0;
      continue;
    }

    empty_polls += 1;

    if empty_polls.is_multiple_of(4)
      && let Ok(build) = circus_common::repo::builds::get(pool, build_id).await
      && build.status.is_finished()
    {
      while let Some(line) = active.next_line(true).await {
        tx.send(Event::default().data(line)).await?;
      }
      return send_done(tx).await;
    }

    sleep(STREAM_POLL).await;
  }
}

async fn send_done(tx: &Sender<Event>) -> Result<(), SendError<Event>> {
  tx.send(Event::default().event("done").data("Build completed"))
    .await
}

async fn send_error(
  tx: &Sender<Event>,
  message: &str,
) -> Result<(), SendError<Event>> {
  tx.send(Event::default().event("error").data(message)).await
}

pub fn router() -> Router<AppState> {
  Router::new()
    .route("/builds/{id}/log", get(get_build_log))
    .route("/builds/{id}/log/stream", get(stream_build_log))
}
