//! `DrvSink` pipes an assigned derivation's closure into `nix-store --import`
//! on the agent. The mirror of the runner's `OutputSink`, letting the agent
//! obtain what it was told to build over the authenticated RPC instead of a
//! reachable binary cache.

use std::{process::Stdio, sync::Arc};

use capnp::capability::Promise;
use circus_proto::{drv_sink, limits};
use tokio::{
  io::AsyncWriteExt as _,
  process::{Child, ChildStdin, ChildStdout},
  sync::{Mutex, mpsc},
};

use crate::{daemon::Connection, sandbox::NixTool};

pub struct DrvSinkImpl {
  inner: Arc<Inner>,
}

struct Inner {
  drv_path: String,
  rootless: bool,
  state:    Mutex<State>,
}

struct State {
  child:  Option<Child>,
  stdin:  Option<ChildStdin>,
  roots:  Option<TempRoots>,
  closed: bool,
  total:  u64,
}

/// Its temp roots live as long as the daemon connection.
struct TempRoots {
  conn:   Connection<ChildStdout, ChildStdin>,
  _child: Child,
}

impl TempRoots {
  async fn open(rootless: bool) -> misstep::Result<Self> {
    let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixDaemon)?;
    cmd.arg("--stdio");
    let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
    let mut child = cmd
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .kill_on_drop(true)
      .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take())
    else {
      return Err(misstep::report!("nix-daemon produced no stdio"));
    };
    let (log, _) = mpsc::channel(1);
    let conn = Connection::handshake(stdout, stdin, log).await?;
    Ok(Self {
      conn,
      _child: child,
    })
  }
}

#[expect(
  clippy::significant_drop_tightening,
  reason = "sink lock held across the daemon round trip"
)]
async fn add_temp_roots(
  inner: &Inner,
  paths: &[String],
) -> misstep::Result<()> {
  let mut state = inner.state.lock().await;
  let mut roots = match state.roots.take() {
    Some(roots) => roots,
    None => TempRoots::open(inner.rootless).await?,
  };
  roots.conn.add_temp_roots(paths).await?;
  state.roots = Some(roots);
  Ok(())
}

impl DrvSinkImpl {
  #[must_use]
  pub fn new(drv_path: String, rootless: bool) -> Self {
    Self {
      inner: Arc::new(Inner {
        drv_path,
        rootless,
        state: Mutex::new(State {
          child:  None,
          stdin:  None,
          roots:  None,
          closed: false,
          total:  0,
        }),
      }),
    }
  }
}

fn spawn_import(rootless: bool) -> misstep::Result<(Child, ChildStdin)> {
  let mut cmd = crate::sandbox::nix_command(rootless, NixTool::NixStore)?;
  cmd.arg("--import");
  let mut cmd = crate::sandbox::wrap_command(rootless, cmd)?;
  let mut child = cmd
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .kill_on_drop(true)
    .spawn()?;
  let stdin = child
    .stdin
    .take()
    .ok_or_else(|| misstep::report!("nix-store --import produced no stdin"))?;
  Ok((child, stdin))
}

#[allow(refining_impl_trait_internal, refining_impl_trait_reachable)]
impl drv_sink::Server for DrvSinkImpl {
  #[expect(
    clippy::significant_drop_tightening,
    reason = "import child lock held across the chunk write"
  )]
  fn write(
    self: capnp::capability::Rc<Self>,
    params: drv_sink::WriteParams,
    _results: drv_sink::WriteResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let pr = params.get()?;
      let chunk = pr.get_chunk()?.to_vec();
      if chunk.len() > limits::MAX_NAR_CHUNK_BYTES {
        return Err(capnp::Error::failed(format!(
          "drv chunk too large: {} > {}",
          chunk.len(),
          limits::MAX_NAR_CHUNK_BYTES
        )));
      }

      let mut state = inner.state.lock().await;
      if state.closed {
        return Err(capnp::Error::failed("drv sink is closed".into()));
      }
      state.total = state.total.saturating_add(chunk.len() as u64);
      if state.total > limits::MAX_IMPORT_TOTAL_BYTES {
        return Err(capnp::Error::failed(format!(
          "drv closure exceeds {} bytes for {}",
          limits::MAX_IMPORT_TOTAL_BYTES,
          inner.drv_path
        )));
      }
      if state.child.is_none() {
        let (child, stdin) = spawn_import(inner.rootless).map_err(|e| {
          capnp::Error::failed(format!("spawn nix-store --import: {e}"))
        })?;
        state.child = Some(child);
        state.stdin = Some(stdin);
      }
      if let Some(stdin) = state.stdin.as_mut() {
        stdin.write_all(&chunk).await.map_err(|e| {
          capnp::Error::failed(format!("write to nix-store --import: {e}"))
        })?;
      }
      Ok(())
    })
  }

  fn close(
    self: capnp::capability::Rc<Self>,
    _params: drv_sink::CloseParams,
    _results: drv_sink::CloseResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let (child, stdin, _roots) = {
        let mut state = inner.state.lock().await;
        state.closed = true;
        (state.child.take(), state.stdin.take(), state.roots.take())
      };
      // No chunk ever arrived
      let Some(mut child) = child else {
        return Ok(());
      };

      // Drop stdin to signal EOF so the import drains and exits.
      drop(stdin);
      let status = child.wait().await.map_err(|e| {
        capnp::Error::failed(format!("wait for nix-store --import: {e}"))
      })?;
      if !status.success() {
        return Err(capnp::Error::failed(format!(
          "nix-store --import failed for {} ({status})",
          inner.drv_path
        )));
      }
      Ok(())
    })
  }

  fn missing(
    self: capnp::capability::Rc<Self>,
    params: drv_sink::MissingParams,
    mut results: drv_sink::MissingResults,
  ) -> Promise<(), capnp::Error> {
    let inner = Arc::clone(&self.inner);
    Promise::from_future(async move {
      let paths =
        circus_transfer::read_store_paths(params.get()?.get_paths()?)?;
      // Rooted before the check so GC cannot take a path reported as present.
      let rooted = add_temp_roots(&inner, &paths).await;
      let invalid = match rooted {
        Ok(()) => {
          circus_transfer::invalid_paths(
            &paths,
            crate::sandbox::nix_store(inner.rootless),
          )
          .await
        },
        Err(e) => Err(e),
      };
      // Over-sending is harmless since import skips valid paths.
      let missing = match invalid {
        Ok(missing) => missing,
        Err(e) => {
          tracing::warn!(
            drv = %inner.drv_path,
            error = %e,
            "validity check failed, asking for every queried path"
          );
          paths
        },
      };

      let mut out = results.get().init_missing(missing.len() as u32);
      for (idx, path) in missing.iter().enumerate() {
        out.set(idx as u32, path);
      }
      Ok(())
    })
  }
}
