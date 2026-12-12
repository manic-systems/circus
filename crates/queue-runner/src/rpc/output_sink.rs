//! `OutputSink` stages streamed build outputs in an isolated temporary store.
//! Dispatch promotes them only after the agent reports success and cancels
//! the sink when the job finishes, even if the agent retains its capability.

use std::{
  collections::HashSet,
  path::Path,
  process::Stdio,
  sync::Arc,
  time::Duration,
};

use capnp::capability::Promise;
use circus_proto::{limits, output_sink};
use misstep::{bail, ensure, report};
use tokio::{
  fs::File,
  io::AsyncWriteExt as _,
  process::Command,
  sync::{Mutex, Semaphore},
  time::timeout,
};
use tokio_util::sync::CancellationToken;

use crate::{
  dispatch::{invalid_store_paths, try_read_drv_outputs},
  rpc::{
    import_sandbox::ImportSandbox,
    import_store::ImportStore,
    server::read_bounded_text_list,
  },
};

#[derive(Clone)]
pub struct OutputSinkImpl {
  inner: Arc<Inner>,
}

struct Inner {
  build_id: String,
  drv_path: String,
  is_fod:   bool,
  state:    Mutex<State>,
  cancel:   CancellationToken,
}

enum State {
  Receiving {
    store:   ImportStore,
    archive: File,
    total:   u64,
  },
  Closing,
  Ready {
    store: ImportStore,
    paths: Vec<String>,
  },
  Finished,
}

impl OutputSinkImpl {
  pub(crate) async fn new(
    sandbox: Arc<ImportSandbox>,
    import_dir: &Path,
    build_id: String,
    drv_path: String,
    is_fod: bool,
  ) -> misstep::Result<Self> {
    let cancel = CancellationToken::new();
    let store =
      ImportStore::new(sandbox, import_dir, &drv_path, cancel.clone()).await?;
    let archive = File::create(store.archive_path()).await?;
    Ok(Self {
      inner: Arc::new(Inner {
        build_id,
        drv_path,
        is_fod,
        state: Mutex::new(State::Receiving {
          store,
          archive,
          total: 0,
        }),
        cancel,
      }),
    })
  }

  pub(crate) async fn promote(&self) -> misstep::Result<()> {
    let previous =
      std::mem::replace(&mut *self.inner.state.lock().await, State::Finished);
    match previous {
      State::Ready { store, paths } => store.promote(&paths).await,
      State::Receiving {
        store, total: 0, ..
      } => store.ensure_outputs_present().await,
      State::Receiving { .. } | State::Closing | State::Finished => {
        self.inner.cancel.cancel();
        bail!("agent reported success without a validated output import")
      },
    }
  }

  pub(crate) async fn discard(&self) {
    self.inner.cancel.cancel();
    *self.inner.state.lock().await = State::Finished;
  }

  async fn write_chunk(&self, chunk: &[u8]) -> misstep::Result<()> {
    let mut state = self.inner.state.lock().await;
    let State::Receiving { archive, total, .. } = &mut *state else {
      bail!("output sink is closed");
    };
    let write = async {
      ensure!(
        chunk.len() <= limits::MAX_NAR_CHUNK_BYTES,
        "output chunk exceeds the size limit"
      );
      *total = total.saturating_add(chunk.len() as u64);
      ensure!(
        *total <= limits::MAX_IMPORT_TOTAL_BYTES,
        "output closure exceeds the size limit"
      );
      timeout(Duration::from_mins(1), archive.write_all(chunk))
        .await
        .map_err(|_| report!("writing the staged archive timed out"))??;
      Ok(())
    };
    let result = tokio::select! {
      result = write => result,
      () = self.inner.cancel.cancelled() => Err(report!("output import was cancelled")),
    };
    if result.is_err() {
      *state = State::Finished;
      drop(state);
      self.inner.cancel.cancel();
    }
    result
  }

  async fn close_import(&self) -> misstep::Result<()> {
    let (store, mut archive) = {
      let mut state = self.inner.state.lock().await;
      match std::mem::replace(&mut *state, State::Closing) {
        State::Receiving {
          store,
          archive,
          total,
        } if total > 0 => (store, archive),
        State::Receiving { .. } => {
          *state = State::Finished;
          drop(state);
          bail!("agent returned an empty output stream");
        },
        other => {
          *state = other;
          drop(state);
          bail!("output sink is closed");
        },
      }
    };
    let validated = async {
      timeout(Duration::from_mins(1), archive.flush())
        .await
        .map_err(|_| report!("flushing the staged archive timed out"))??;
      drop(archive);
      store.validate().await
    }
    .await;

    // `discard` cancels before locking, so check under the lock to serialize.
    let mut state = self.inner.state.lock().await;
    let (next, result) = match validated {
      _ if self.inner.cancel.is_cancelled() => {
        (State::Finished, Err(report!("output import was cancelled")))
      },
      Ok(paths) => (State::Ready { store, paths }, Ok(())),
      Err(error) => (State::Finished, Err(error)),
    };
    *state = next;
    drop(state);
    result
  }
}

/// Caps concurrent substitutions so a burst of finishing builds does not fan
/// out into one download per build at once.
static SUBSTITUTE_PERMITS: Semaphore = Semaphore::const_new(4);
const SUBSTITUTE_TIMEOUT: Duration = Duration::from_mins(5);
const SUBSTITUTE_QUEUE_TIMEOUT: Duration = Duration::from_secs(30);

/// Fetch what the runner's substituters have so the agent ships only the rest.
async fn substitute(inner: &Inner, missing: Vec<String>) -> Vec<String> {
  // A non-FOD build's own outputs exist only on the agent.
  let own_outputs = if inner.is_fod {
    HashSet::<String>::new()
  } else {
    match try_read_drv_outputs(&inner.drv_path).await {
      Ok(outputs) => outputs.into_iter().collect::<HashSet<String>>(),
      Err(e) => {
        tracing::warn!(build_id = %inner.build_id, error = %e, "query drv outputs");
        HashSet::<String>::new()
      },
    }
  };
  let candidates = missing
    .iter()
    .filter(|path| !own_outputs.contains(*path))
    .collect::<Vec<&String>>();
  if candidates.is_empty() {
    return missing;
  }

  let Ok(Ok(_permit)) = tokio::time::timeout(
    SUBSTITUTE_QUEUE_TIMEOUT,
    SUBSTITUTE_PERMITS.acquire(),
  )
  .await
  else {
    tracing::debug!(
      build_id = %inner.build_id,
      "substitution queue full, asking the agent for every missing path"
    );
    return missing;
  };
  let realise = realise(&inner.build_id, &candidates);
  if tokio::time::timeout(SUBSTITUTE_TIMEOUT, realise)
    .await
    .is_err()
  {
    tracing::warn!(
      build_id = %inner.build_id,
      "substitution timed out, asking the agent for the rest"
    );
  }

  match invalid_store_paths(&missing).await {
    Ok(still_missing) => still_missing,
    Err(e) => {
      tracing::warn!(
        build_id = %inner.build_id,
        error = %e,
        "validity recheck failed, asking for every missing path"
      );
      missing
    },
  }
}

async fn realise(build_id: &str, paths: &[&String]) {
  for batch in paths.chunks(1024) {
    let out = Command::new("nix-store")
      .args(["--realise", "--keep-going"])
      .args(batch)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .kill_on_drop(true)
      .output()
      .await;
    match out {
      Ok(out) if !out.status.success() => {
        // Expected for anything the agent built that no cache has.
        tracing::debug!(
          build_id,
          status = %out.status,
          stderr = %String::from_utf8_lossy(&out.stderr).trim(),
          "some output closure paths are not substitutable"
        );
      },
      Ok(_) => {},
      Err(e) => {
        tracing::warn!(build_id, error = %e, "spawn nix-store --realise");
        return;
      },
    }
  }
}

#[allow(refining_impl_trait_internal, refining_impl_trait_reachable)]
impl output_sink::Server for OutputSinkImpl {
  fn write(
    self: capnp::capability::Rc<Self>,
    params: output_sink::WriteParams,
    _results: output_sink::WriteResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      let parameters = params.get()?;
      let chunk = parameters.get_chunk()?;
      self
        .write_chunk(chunk)
        .await
        .map_err(|error| capnp::Error::failed(format!("{error:#}")))
    })
  }

  fn close(
    self: capnp::capability::Rc<Self>,
    _params: output_sink::CloseParams,
    _results: output_sink::CloseResults,
  ) -> Promise<(), capnp::Error> {
    Promise::from_future(async move {
      self
        .close_import()
        .await
        .map_err(|error| capnp::Error::failed(format!("{error:#}")))
    })
  }

  fn missing(
    self: capnp::capability::Rc<Self>,
    params: output_sink::MissingParams,
    mut results: output_sink::MissingResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      if inner.cancel.is_cancelled() {
        return Err(capnp::Error::failed("output sink is closed".into()));
      }
      let paths = read_bounded_text_list(
        params.get()?.get_paths()?,
        "paths",
        limits::MAX_CLOSURE_PATHS,
        limits::MAX_STORE_PATH_LEN,
      )?;
      let queried = paths.len();
      // Over-sending is harmless since import skips valid paths.
      let missing = match invalid_store_paths(&paths).await {
        Ok(missing) if missing.is_empty() => missing,
        Ok(missing) => substitute(&inner, missing).await,
        Err(e) => {
          tracing::warn!(
            build_id = %inner.build_id,
            error = %e,
            "validity check failed, asking for every queried path"
          );
          paths
        },
      };
      tracing::debug!(
        build_id = %inner.build_id,
        queried,
        missing = missing.len(),
        "output closure paths the runner lacks"
      );

      let mut out = results.get().init_missing(missing.len() as u32);
      for (idx, path) in missing.iter().enumerate() {
        out.set(idx as u32, path);
      }
      Ok(())
    })
  }
}
