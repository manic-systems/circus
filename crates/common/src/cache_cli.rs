use std::{
  io::{self, Write},
  path::PathBuf,
  pin::Pin,
  sync::{
    Arc,
    Mutex,
    atomic::{AtomicU64, Ordering},
  },
  task::{Context, Poll},
  time::Duration,
};

use async_compression::{
  Level,
  tokio::bufread::{GzipEncoder, XzEncoder, ZstdEncoder},
};
use circus_config::Config;
use circus_http::RequestExt;
use circus_s3::Presigner;
use data_encoding::HEXLOWER;
use futures::{Stream, StreamExt};
use hallmark::sign::SecretKey;
use misstep::{ResultExt as _, bail, report};
use pound::Parse;
use sha2::{Digest as _, Sha256};
use tokio::{
  io::{AsyncRead, AsyncSeekExt, AsyncWriteExt as _, ReadBuf},
  sync::mpsc,
};
use tokio_util::{bytes, io::ReaderStream};

use crate::{Database, PgPool, narinfo_signing, repo};

const CHUNK_SIZE: usize = 64 * 1024;
const CHANNEL_DEPTH: usize = 8;

struct PathMetadata {
  nar_hash:   String,
  nar_size:   u64,
  references: Vec<String>,
  deriver:    Option<String>,
  ca:         Option<String>,
}

struct ChannelWriter {
  tx:  mpsc::Sender<io::Result<Vec<u8>>>,
  buf: Vec<u8>,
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
impl ChannelWriter {
  fn send(&mut self) -> io::Result<()> {
    let chunk =
      std::mem::replace(&mut self.buf, Vec::with_capacity(CHUNK_SIZE));
    self.tx.blocking_send(Ok(chunk)).map_err(|_| {
      io::Error::new(io::ErrorKind::BrokenPipe, "NAR consumer went away")
    })
  }
}

/// `AsyncRead` adapter that updates a SHA-256 hasher and a byte counter
/// on every successful read. No buffering; data flows straight through.
struct HashingReader {
  inner:   Pin<Box<dyn AsyncRead + Send>>,
  hasher:  Arc<Mutex<Sha256>>,
  counter: Arc<AtomicU64>,
}

impl AsyncRead for HashingReader {
  fn poll_read(
    mut self: Pin<&mut Self>,
    cx: &mut Context<'_>,
    buf: &mut ReadBuf<'_>,
  ) -> Poll<std::io::Result<()>> {
    let prev = buf.filled().len();
    let result = self.inner.as_mut().poll_read(cx, buf);
    if matches!(&result, Poll::Ready(Ok(()))) {
      let new = &buf.filled()[prev..];

      if !new.is_empty() {
        match self.hasher.lock() {
          Ok(mut guard) => guard.update(new),
          Err(_) => {
            return Poll::Ready(Err(io::Error::other("hasher lock poisoned")));
          },
        }
        self.counter.fetch_add(new.len() as u64, Ordering::AcqRel);
      }
    }
    result
  }
}

/// Cache migration commands for circusctl
#[derive(Debug, Parse)]
#[pound(name = "circusctl cache")]
pub enum Commands {
  /// Migrate cache entries between providers (local nix store,
  /// S3 compatible object storage)
  Migrate {
    /// Path to the Circus config file.
    #[pound(long)]
    config:  Option<PathBuf>,
    /// Report what would be copied without writing anything.
    #[pound(long)]
    dry_run: bool,
    /// Only migrate the first N entries.
    #[pound(long)]
    limit:   Option<u64>,
  },
}
#[expect(
  clippy::print_stdout,
  reason = "CLI output is the primary user-facing interface"
)]
pub async fn run_command(command: Commands) -> misstep::Result<()> {
  match command {
    Commands::Migrate {
      config,
      dry_run,
      limit,
    } => {
      let cfg = Config::load(config.as_deref())?;
      let db = Database::new(cfg.database).await?;
      let limit =
        limit.map_or(i64::MAX, |m| i64::try_from(m).unwrap_or(i64::MAX));
      let candidates =
        repo::narinfo_cache::list_migration_candidates(db.pool(), limit)
          .await?;

      if dry_run {
        println!("{} candidates", candidates.len());
        return Ok(());
      }

      let store_uri =
        cfg.cache_upload.store_uri.as_deref().ok_or_else(|| {
          misstep::report!("cache_upload.store_uri is not set")
        })?;
      let s3 = cfg
        .cache_upload
        .s3
        .as_ref()
        .ok_or_else(|| misstep::report!("cache_upload.s3 is not set"))?;
      let Some(presigner) = circus_s3::Presigner::from_config(store_uri, s3)
      else {
        misstep::bail!("cache_upload S3 credentials are incomplete");
      };
      let upload_compression = cfg.cache_upload.compression;
      let circus_client = circus_http::transfer().build()?;
      let signing_key = match &cfg.signing.key_file {
        Some(path) if cfg.signing.enabled => {
          Some(narinfo_signing::read_signing_key(path).await?)
        },
        _ => None,
      };

      for candidate in &candidates {
        migrate_one(
          candidate,
          &presigner,
          &upload_compression,
          &circus_client,
          db.pool(),
          signing_key.as_ref(),
        )
        .await?;
      }
      Ok(())
    },
  }
}

async fn migrate_one(
  candidate: &str,
  presigner: &Presigner,
  upload_compression: &str,
  circus_client: &reqwest::Client,
  db_pool: &PgPool,
  signing_key: Option<&SecretKey>,
) -> misstep::Result<()> {
  let meta = query_path_info(candidate).await?;
  let spooled = spool_compressed_nar(candidate, upload_compression).await?;
  let key = nar_object_key(candidate, &meta)?;
  let file_hash = spooled.file_hash.clone();
  let file_size = spooled.file_size;
  upload_spool(presigner, circus_client, &key, spooled).await?;

  register_migrated_narinfo(
    db_pool,
    candidate,
    &meta,
    &key,
    upload_compression,
    &file_hash,
    file_size,
    signing_key,
  )
  .await?;

  Ok(())
}

struct Spool {
  file:      tokio::fs::File,
  file_hash: String,
  file_size: u64,
}

async fn spool_compressed_nar(
  candidate: &str,
  compression: &str,
) -> misstep::Result<Spool> {
  let chunks = stream_nar(PathBuf::from(candidate))
    .map(|chunk| chunk.map(bytes::Bytes::from));
  let raw = tokio_util::io::StreamReader::new(chunks);
  let buffered = tokio::io::BufReader::new(raw);
  let encoded: Pin<Box<dyn AsyncRead + Send>> = match compression {
    "zstd" => Box::pin(ZstdEncoder::with_quality(buffered, Level::Precise(19))),
    "xz" => Box::pin(XzEncoder::with_quality(buffered, Level::Precise(6))),
    "gzip" => Box::pin(GzipEncoder::with_quality(buffered, Level::Default)),
    "none" | "" => Box::pin(buffered),
    other => bail!("unsupported compression: {other}"),
  };
  let hasher = Arc::new(Mutex::new(Sha256::new()));
  let counter = Arc::new(AtomicU64::new(0));
  let mut reader = HashingReader {
    inner:   encoded,
    hasher:  Arc::clone(&hasher),
    counter: Arc::clone(&counter),
  };
  let mut file = tokio::fs::File::from_std(
    tempfile::tempfile().context("create upload spool file")?,
  );
  tokio::io::copy(&mut reader, &mut file)
    .await
    .with_context(|| format!("spool NAR for {candidate}"))?;
  file.flush().await.context("flush upload spool file")?;
  drop(reader);

  let final_hash = {
    let inner = Arc::try_unwrap(hasher)
      .map_err(|_| misstep::report!("hasher Arc still has live readers"))?
      .into_inner()
      .map_err(|_| misstep::report!("hasher lock poisoned"))?;
    inner.finalize()
  };
  let file_hash = format!("sha256:{}", HEXLOWER.encode(&final_hash));
  let file_size = counter.load(Ordering::Acquire);
  Ok(Spool {
    file,
    file_hash,
    file_size,
  })
}

fn nar_object_key(
  candidate: &str,
  meta: &PathMetadata,
) -> misstep::Result<String> {
  let hash_segment = meta
    .nar_hash
    .strip_prefix("sha256:")
    .ok_or_else(|| misstep::report!("nar_hash missing sha256: prefix"))?;

  let output_hash = candidate
    .rsplit('/')
    .next()
    .and_then(|n| n.split_once('-'))
    .map(|(h, _)| h)
    .ok_or_else(|| misstep::report!("no output hash in {candidate}"))?;

  Ok(format!("nar/{hash_segment}.nar?hash={output_hash}"))
}

async fn upload_spool(
  presigner: &Presigner,
  client: &reqwest::Client,
  key: &str,
  mut spooled: Spool,
) -> misstep::Result<()> {
  spooled
    .file
    .seek(io::SeekFrom::Start(0))
    .await
    .context("rewind upload spool file")?;

  let stream = ReaderStream::with_capacity(spooled.file, 64 * 1024);
  let body = reqwest::Body::wrap_stream(stream);
  let url = presigner.presign_put(&key, Duration::from_secs(3600));

  client
    .put(&url)
    .header(reqwest::header::CONTENT_LENGTH, spooled.file_size)
    .body(body)
    .send_checked()
    .await?;

  Ok(())
}

async fn register_migrated_narinfo(
  pool: &PgPool,
  candidate: &str,
  meta: &PathMetadata,
  key: &str,
  upload_compression: &str,
  file_hash: &str,
  file_size: u64,
  signing_key: Option<&SecretKey>,
) -> misstep::Result<()> {
  let nar_size = i64::try_from(meta.nar_size)
    .map_err(|_| misstep::report!("nar_size overflows i64"))?;
  let stored_size = i64::try_from(file_size)
    .map_err(|_| misstep::report!("file_size overflows i64"))?;

  let sig = signing_key.map(|key| {
    narinfo_signing::sign_narinfo(
      key,
      candidate,
      &meta.nar_hash,
      i64::try_from(meta.nar_size).unwrap_or(i64::MAX),
      &meta.references,
    )
  });
  repo::narinfo_cache::upsert(pool, repo::narinfo_cache::UpsertNarInfo {
    store_path: candidate,
    nar_hash: &meta.nar_hash,
    nar_size,
    file_hash: Some(&file_hash),
    file_size: Some(stored_size),
    compression: upload_compression,
    url: &key,
    deriver: meta.deriver.as_deref(),
    references: &meta.references,
    sig: sig.as_deref(),
    ca: meta.ca.as_deref(),
    build_id: None,
    project_id: None,
    storage: repo::narinfo_cache::NarStorage::S3,
  })
  .await?;
  Ok(())
}

fn stream_nar(
  path: PathBuf,
) -> impl Stream<Item = io::Result<Vec<u8>>> + Send + 'static {
  let (tx, mut rx) = mpsc::channel(CHANNEL_DEPTH);
  tokio::task::spawn_blocking(move || {
    let mut writer = ChannelWriter {
      tx,
      buf: Vec::with_capacity(CHUNK_SIZE),
    };
    let result =
      hallmark::nar::dump(&mut writer, &path).and_then(|()| writer.flush());
    if let Err(error) = result {
      let _ = writer.tx.blocking_send(Err(error));
    }
  });
  futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

async fn query_path_info(store_path: &str) -> misstep::Result<PathMetadata> {
  let out = tokio::process::Command::new("nix")
    .args(["path-info", "--json", store_path])
    .output()
    .await
    .context("nix path-info")?;
  if !out.status.success() {
    bail!("nix path-info exited with {}", out.status);
  }
  let v: serde_json::Value =
    serde_json::from_slice(&out.stdout).context("parse path-info json")?;

  // Nix 2.x emits `{path: {narHash, narSize, ...}}` for one path and a
  // top-level array for closure queries. Normalise to one object.
  let obj = match &v {
    serde_json::Value::Object(o) => {
      o.values()
        .next()
        .and_then(|v| v.as_object())
        .ok_or_else(|| report!("empty path-info object"))?
    },
    serde_json::Value::Array(arr) => {
      arr
        .first()
        .and_then(|v| v.as_object())
        .ok_or_else(|| report!("empty path-info array"))?
    },
    _ => bail!("unexpected path-info shape"),
  };

  let nar_hash = obj
    .get("narHash")
    .and_then(|v| v.as_str())
    .ok_or_else(|| report!("missing narHash"))?
    .to_owned();

  let nar_size = obj
    .get("narSize")
    .and_then(serde_json::Value::as_u64)
    .unwrap_or(0);

  let references = obj
    .get("references")
    .and_then(|v| v.as_array())
    .map_or_default(|arr| {
      arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
    });
  let deriver = obj
    .get("deriver")
    .and_then(|v| v.as_str())
    .map(str::to_owned);
  let ca = obj.get("ca").and_then(|v| v.as_str()).map(str::to_owned);

  Ok(PathMetadata {
    nar_hash,
    nar_size,
    references,
    deriver,
    ca,
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn nar_object_key_uses_nar_hash_segment_and_output_hash() {
    let meta = PathMetadata {
      nar_hash:   "sha256:abc123".to_string(),
      nar_size:   42,
      references: Vec::new(),
      deriver:    None,
      ca:         None,
    };
    assert_eq!(
      nar_object_key("/nix/store/xyz789-hello-1.0", &meta)
        .expect("valid object key"),
      "nar/abc123.nar?hash=xyz789"
    );
  }
  async fn collect_streamed_nar(path: PathBuf) -> io::Result<Vec<u8>> {
    let mut stream = std::pin::pin!(stream_nar(path));
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
      out.extend_from_slice(&chunk?);
    }
    Ok(out)
  }

  fn dump_fixture(path: &std::path::Path) -> Vec<u8> {
    let mut out = Vec::new();
    hallmark::nar::dump(&mut out, path).expect("dump fixture");
    out
  }

  #[tokio::test]
  async fn stream_nar_matches_hallmark_dump() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("sub")).expect("mkdir");
    std::fs::write(root.join("hello.txt"), b"Hello World!").expect("write");

    let big: Vec<u8> = (0..(3 * CHUNK_SIZE + 5)).map(|i| i as u8).collect();
    std::fs::write(root.join("sub/big"), &big).expect("write");

    let streamed = collect_streamed_nar(root.clone())
      .await
      .expect("stream NAR");
    assert_eq!(streamed, dump_fixture(&root));
    hallmark::nar::validate(&mut streamed.as_slice()).expect("valid NAR");
  }

  #[tokio::test]
  async fn stream_nar_surfaces_dump_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing");
    assert!(collect_streamed_nar(missing).await.is_err());
  }
}
