//! Async streaming of NARs serialized by the synchronous
//! [`hallmark::nar::dump`].
//!
//! The dump runs on the blocking pool and hands fixed-size chunks to the
//! response body over a bounded channel, so a slow client applies
//! backpressure to the serializer instead of buffering the whole archive, and
//! a disconnected client aborts the dump on its next write.

use std::{
  io::{self, Write},
  path::PathBuf,
  sync::Arc,
};

use futures::Stream;
use tokio::sync::{Semaphore, mpsc};

/// Bytes accumulated before a chunk is handed to the response body.
const CHUNK_SIZE: usize = 64 * 1024;

/// Chunks the serializer may run ahead of the consumer.
const CHANNEL_DEPTH: usize = 8;

/// Cap on concurrent local NAR dumps so unauthenticated slow clients cannot
/// exhaust the blocking pool's threads.
const MAX_CONCURRENT_NAR_STREAMS: usize = 64;

static NAR_STREAM_SEMAPHORE: std::sync::LazyLock<Arc<Semaphore>> =
  std::sync::LazyLock::new(|| {
    Arc::new(Semaphore::const_new(MAX_CONCURRENT_NAR_STREAMS))
  });

type Chunk = io::Result<Vec<u8>>;

/// Try to stream the NAR serialization of `path`, returning `None` when the
/// concurrency cap is already saturated.
///
/// I/O failures while archiving surface as the stream's final item, so the
/// HTTP body ends with an error rather than a silently truncated NAR.
pub fn try_stream_nar(
  path: PathBuf,
) -> Option<impl Stream<Item = Chunk> + Send + 'static> {
  let permit = Arc::clone(&NAR_STREAM_SEMAPHORE).try_acquire_owned().ok()?;
  let (tx, mut rx) = mpsc::channel(CHANNEL_DEPTH);
  tokio::task::spawn_blocking(move || {
    let mut writer = ChannelWriter {
      tx,
      buf: Vec::with_capacity(CHUNK_SIZE),
    };
    let result =
      hallmark::nar::dump(&mut writer, &path).and_then(|()| writer.flush());
    if let Err(error) = result {
      // Fails only when the consumer is gone, leaving no one to tell.
      let _ = writer.tx.blocking_send(Err(error));
    }
    drop(permit);
  });
  Some(futures::stream::poll_fn(move |cx| rx.poll_recv(cx)))
}

struct ChannelWriter {
  tx:  mpsc::Sender<Chunk>,
  buf: Vec<u8>,
}

impl ChannelWriter {
  fn send(&mut self) -> io::Result<()> {
    let chunk =
      std::mem::replace(&mut self.buf, Vec::with_capacity(CHUNK_SIZE));
    self.tx.blocking_send(Ok(chunk)).map_err(|_| {
      io::Error::new(io::ErrorKind::BrokenPipe, "NAR consumer went away")
    })
  }
}

impl Write for ChannelWriter {
  fn write(&mut self, data: &[u8]) -> io::Result<usize> {
    self.buf.extend_from_slice(data);
    if self.buf.len() >= CHUNK_SIZE {
      self.send()?;
    }
    Ok(data.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    if self.buf.is_empty() {
      return Ok(());
    }
    self.send()
  }
}

#[cfg(test)]
mod tests {
  use std::os::unix::fs::{PermissionsExt as _, symlink};

  use futures::StreamExt as _;

  use super::*;

  async fn collect(path: PathBuf) -> io::Result<Vec<u8>> {
    let stream = try_stream_nar(path).expect("semaphore should have capacity");
    let mut stream = std::pin::pin!(stream);
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
      out.extend_from_slice(&chunk?);
    }
    Ok(out)
  }

  fn dump(path: &std::path::Path) -> Vec<u8> {
    let mut out = Vec::new();
    hallmark::nar::dump(&mut out, path).expect("dump fixture");
    out
  }

  #[tokio::test]
  async fn streams_the_same_bytes_as_dump() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("sub")).expect("mkdir");
    std::fs::write(root.join("hello.txt"), b"Hello world!").expect("write");
    // Larger than one chunk and not chunk-aligned, to cover the splitting
    // and the final short chunk.
    let big: Vec<u8> = (0..(3 * CHUNK_SIZE + 5)).map(|i| i as u8).collect();
    std::fs::write(root.join("sub/big"), &big).expect("write");
    let exe = root.join("sub/run");
    std::fs::write(&exe, b"#!/bin/sh\n").expect("write");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))
      .expect("chmod");
    symlink("hello.txt", root.join("link")).expect("symlink");

    let streamed = collect(root.clone()).await.expect("stream NAR");
    assert_eq!(streamed, dump(&root));
    hallmark::nar::validate(&mut streamed.as_slice()).expect("valid NAR");
  }

  #[tokio::test]
  async fn surfaces_dump_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing");
    assert!(collect(missing).await.is_err());
  }
}
