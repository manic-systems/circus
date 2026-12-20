use std::{
  collections::{BTreeSet, HashSet},
  pin::Pin,
  sync::{
    Arc,
    LazyLock,
    atomic::{AtomicU64, Ordering},
  },
  task::{Context, Poll},
  time::Duration,
};

use async_compression::tokio::bufread::{GzipDecoder, XzDecoder, ZstdDecoder};
use circus_http::RequestExt as _;
use data_encoding::{BASE64, HEXLOWER, HEXLOWER_PERMISSIVE};
use futures::TryStreamExt as _;
use misstep::{ResultExt as _, bail, report};
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};
use tokio::io::{AsyncRead, BufReader, ReadBuf};
use tokio_util::io::{StreamReader, SyncIoBridge};

#[derive(Debug, Clone)]
pub struct UploadedNar {
  pub nar_hash:  String,
  pub nar_size:  u64,
  pub file_hash: String,
  pub file_size: u64,
}

#[derive(Debug, Clone)]
pub struct VerifyRequest {
  pub compression:         String,
  pub nar_hash:            String,
  pub nar_size:            u64,
  pub file_hash:           Option<String>,
  pub file_size:           Option<u64>,
  pub references:          Vec<String>,
  pub referable:           Arc<BTreeSet<String>>,
  /// False for outputs registered under `unsafeDiscardReferences`, whose NAR
  /// mentions paths Nix deliberately left out of its references.
  pub undeclared_rejected: bool,
}

static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
  circus_http::transfer()
    .read_timeout(Duration::from_mins(1))
    .build()
    .expect("build upload-verify HTTP client")
});

pub async fn verify(
  get_url: String,
  req: VerifyRequest,
) -> misstep::Result<UploadedNar> {
  let response = HTTP
    .get(&get_url)
    .send_checked()
    .await
    .context("fetch the uploaded NAR")?;
  let stream = response.bytes_stream();
  let stream = stream.map_err(std::io::Error::other);
  verify_reader(Box::pin(StreamReader::new(stream)), req).await
}

/// Check `raw`, the NAR file as stored, against `req`.
pub async fn verify_reader(
  raw: Pin<Box<dyn AsyncRead + Send>>,
  req: VerifyRequest,
) -> misstep::Result<UploadedNar> {
  if let Some(reference) = req
    .references
    .iter()
    .find(|path| !req.referable.contains(*path))
  {
    bail!("reference {reference} is not in the build graph");
  }
  let declared = req
    .references
    .iter()
    .map(|path| hash_part(path))
    .collect::<misstep::Result<HashSet<_>>>()?;

  let file_hasher = Arc::new(Mutex::new(Sha256::new()));
  let file_counter = Arc::new(AtomicU64::new(0));
  let hashed = HashingReader {
    inner:   raw,
    hasher:  Arc::clone(&file_hasher),
    counter: Arc::clone(&file_counter),
  };
  let buffered = BufReader::new(hashed);

  let reader: Pin<Box<dyn AsyncRead + Send>> = match req.compression.as_str() {
    "zstd" => Box::pin(ZstdDecoder::new(buffered)),
    "xz" => Box::pin(XzDecoder::new(buffered)),
    "gzip" | "gz" => Box::pin(GzipDecoder::new(buffered)),
    "none" | "" => Box::pin(buffered),
    other => bail!("unsupported upload compression: {other}"),
  };

  let tap = NarTap {
    inner:   reader,
    hasher:  Sha256::new(),
    size:    0,
    limit:   req.nar_size,
    scanner: RefScanner::new(&req.referable)?,
  };
  let tap = validate_nar(tap).await?;
  let NarTap {
    inner,
    hasher,
    size: nar_size,
    scanner,
    ..
  } = tap;
  drop(inner);
  let missing = encode_hashes(declared.difference(&scanner.found));
  if !missing.is_empty() {
    bail!("uploaded NAR does not mention its declared references: {missing}");
  }
  let undeclared = encode_hashes(scanner.found.difference(&declared));
  if req.undeclared_rejected && !undeclared.is_empty() {
    bail!("uploaded NAR references undeclared paths: {undeclared}");
  }

  let computed_nar = hasher.finalize();
  let computed_file = {
    let hasher = Arc::try_unwrap(file_hasher)
      .map_err(|_| report!("file hasher still has live readers"))?
      .into_inner();
    hasher.finalize()
  };
  let file_size = file_counter.load(Ordering::Acquire);
  let file_hash = format!("sha256:{}", HEXLOWER.encode(&computed_file));
  if let Some(expected_file_hash) = req.file_hash.as_deref()
    && !hash_matches(expected_file_hash, computed_file.as_slice())?
  {
    bail!(
      "uploaded file hash mismatch: reported {expected_file_hash}, computed \
       {file_hash}"
    );
  }
  if let Some(expected_file_size) = req.file_size
    && expected_file_size != file_size
  {
    bail!(
      "uploaded file size mismatch: reported {expected_file_size}, computed \
       {file_size}"
    );
  }
  if req.nar_size != nar_size {
    bail!(
      "uploaded NAR size mismatch: reported {}, computed {nar_size}",
      req.nar_size
    );
  }
  if !hash_matches(&req.nar_hash, computed_nar.as_slice())? {
    bail!(
      "uploaded NAR hash mismatch: reported {}, computed sha256:{}",
      req.nar_hash,
      HEXLOWER.encode(&computed_nar)
    );
  }

  // Store and sign in Nix sha256 base32, the form a client re-encodes the
  // nar hash to before verifying.
  let nar_hash = format!(
    "sha256:{}",
    circus_nix::base32::encode_sha256(&computed_nar)
  );

  Ok(UploadedNar {
    nar_hash,
    nar_size,
    file_hash,
    file_size,
  })
}

struct NarTap {
  inner:   Pin<Box<dyn AsyncRead + Send>>,
  hasher:  Sha256,
  size:    u64,
  limit:   u64,
  scanner: RefScanner,
}

/// Read buffer between the synchronous NAR parser and the async tap, so the
/// parser's many small token reads do not each cross the runtime bridge.
const VALIDATE_BUF_SIZE: usize = 64 * 1024;

/// Maximum directory nesting accepted from an untrusted upload. Kept well
/// below `hallmark::nar`'s own `MAX_DEPTH` so the recursive walk cannot blow
/// the blocking pool's stack before our check fires.
const MAX_NAR_DEPTH: usize = 512;

/// Visitor that bounds NAR nesting depth and rejects entry names Nix would
/// refuse, which `hallmark::nar::validate` in 1.2.0 still accepts.
struct UploadNarValidator {
  depth: usize,
}

impl hallmark::nar::Visitor for UploadNarValidator {
  fn enter_directory(&mut self) -> std::io::Result<()> {
    self.depth += 1;
    if self.depth > MAX_NAR_DEPTH {
      return Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "NAR nesting too deep",
      ));
    }
    Ok(())
  }

  fn leave_directory(&mut self) -> std::io::Result<()> {
    self.depth = self.depth.saturating_sub(1);
    Ok(())
  }

  fn visit_entry(&mut self, name: &[u8]) -> std::io::Result<()> {
    if name == b"." || name == b".." {
      return Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "invalid NAR entry name",
      ));
    }
    Ok(())
  }
}

/// Check that `tap` yields exactly one well-formed NAR and nothing after it,
/// draining it fully so its hash, size and reference scan cover every byte.
async fn validate_nar(tap: NarTap) -> misstep::Result<NarTap> {
  // `hallmark::nar` is synchronous, so walk the archive on the blocking pool,
  // pulling from the async reader through a bridge.
  let bridge = SyncIoBridge::new(tap);
  tokio::task::spawn_blocking(move || {
    let mut reader =
      std::io::BufReader::with_capacity(VALIDATE_BUF_SIZE, bridge);
    hallmark::nar::read(&mut reader, &mut UploadNarValidator { depth: 0 })
      .context("parse uploaded NAR")?;
    // Bytes still in the buffer were read past the root node; count them
    // along with whatever the source has left.
    let trailing = std::io::copy(&mut reader, &mut std::io::sink())
      .context("read uploaded NAR")?;
    if trailing != 0 {
      bail!("uploaded NAR has {trailing} bytes of trailing data");
    }
    Ok(reader.into_inner().into_inner())
  })
  .await
  .context("join uploaded NAR validation")?
}

impl AsyncRead for NarTap {
  fn poll_read(
    self: Pin<&mut Self>,
    cx: &mut Context<'_>,
    buf: &mut ReadBuf<'_>,
  ) -> Poll<std::io::Result<()>> {
    let this = self.get_mut();
    let prev = buf.filled().len();
    std::task::ready!(this.inner.as_mut().poll_read(cx, buf))?;
    let new = &buf.filled()[prev..];
    this.size = this.size.saturating_add(new.len() as u64);
    // Abort once the decompressed stream passes the declared size, bounding
    // a malicious or mismatched upload.
    if this.size > this.limit {
      return Poll::Ready(Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!(
          "uploaded NAR exceeds declared size {}: decompressed at least {} \
           bytes",
          this.limit, this.size
        ),
      )));
    }
    this.hasher.update(new);
    this.scanner.feed(new);
    Poll::Ready(Ok(()))
  }
}

const HASH_PART_LEN: usize = 32;

/// Mirrors Nix's reference scanner.
struct RefScanner {
  wanted: HashSet<[u8; HASH_PART_LEN]>,
  found:  HashSet<[u8; HASH_PART_LEN]>,
  tail:   Vec<u8>,
}

fn hash_part(path: &str) -> misstep::Result<[u8; HASH_PART_LEN]> {
  let name = path.rsplit('/').next().unwrap_or_default();
  name
    .as_bytes()
    .get(..HASH_PART_LEN)
    .filter(|hash| hash.iter().copied().all(is_nix32))
    .and_then(|hash| hash.try_into().ok())
    .ok_or_else(|| report!("{path} has no store path hash"))
}

fn encode_hashes<'hash>(
  hashes: impl Iterator<Item = &'hash [u8; HASH_PART_LEN]>,
) -> String {
  hashes
    .map(|hash| String::from_utf8_lossy(hash))
    .collect::<Vec<_>>()
    .join(", ")
}

impl RefScanner {
  fn new(candidates: &BTreeSet<String>) -> misstep::Result<Self> {
    let wanted = candidates
      .iter()
      .map(|path| hash_part(path))
      .collect::<misstep::Result<_>>()?;
    Ok(Self {
      wanted,
      found: HashSet::new(),
      tail: Vec::with_capacity(2 * HASH_PART_LEN),
    })
  }

  fn feed(&mut self, data: &[u8]) {
    if self.found.len() == self.wanted.len() {
      return;
    }
    // Windows that straddle the previous chunk live only in the seam.
    let mut seam = std::mem::take(&mut self.tail);
    seam.extend_from_slice(&data[..data.len().min(HASH_PART_LEN - 1)]);
    self.scan(&seam);
    self.scan(data);

    let keep = HASH_PART_LEN - 1;
    if data.len() >= keep {
      seam.clear();
      seam.extend_from_slice(&data[data.len() - keep..]);
    } else {
      seam.drain(..seam.len().saturating_sub(keep));
    }
    self.tail = seam;
  }

  fn scan(&mut self, data: &[u8]) {
    let mut start = 0;
    while let Some(window) = data.get(start..start + HASH_PART_LEN) {
      if let Some(bad) = window.iter().rposition(|byte| !is_nix32(*byte)) {
        start += bad + 1;
        continue;
      }
      if let Ok(hash) = <[u8; HASH_PART_LEN]>::try_from(window)
        && self.wanted.contains(&hash)
      {
        self.found.insert(hash);
      }
      start += 1;
    }
  }
}

const fn is_nix32(byte: u8) -> bool {
  matches!(byte, b'0'..=b'9' | b'a'..=b'd' | b'f'..=b'n' | b'p'..=b's' | b'v'..=b'z')
}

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
        self.hasher.lock().update(new);
        self.counter.fetch_add(new.len() as u64, Ordering::AcqRel);
      }
    }
    result
  }
}

fn hash_matches(text: &str, computed: &[u8]) -> misstep::Result<bool> {
  let expected = parse_sha256_hash(text)?;
  Ok(expected == computed)
}

fn parse_sha256_hash(text: &str) -> misstep::Result<Vec<u8>> {
  if let Some(sri) = text.strip_prefix("sha256-") {
    let mut padded = sri.to_owned();
    while padded.len() % 4 != 0 {
      padded.push('=');
    }
    let bytes = BASE64
      .decode(padded.as_bytes())
      .with_context(|| format!("decode SRI sha256 hash {text}"))?;
    if bytes.len() != 32 {
      bail!(
        "sha256 hash {text} decoded to {} bytes, expected 32",
        bytes.len()
      );
    }
    return Ok(bytes);
  }
  if let Some(hex) = text.strip_prefix("sha256:")
    && hex.len() == 64
    && hex.bytes().all(|b| b.is_ascii_hexdigit())
  {
    return HEXLOWER_PERMISSIVE
      .decode(hex.as_bytes())
      .context("decode sha256 hex hash")
      .erase();
  }
  if let Some(nix32) = text.strip_prefix("sha256:") {
    return circus_nix::base32::decode_sha256(nix32)
      .map_err(|e| report!("{e}"))
      .with_context(|| format!("decode Nix base32 sha256 hash {text}"));
  }
  bail!("unsupported sha256 hash format: {text}")
}

#[cfg(test)]
mod tests {
  use std::collections::BTreeSet;

  use data_encoding::{BASE64, HEXLOWER};
  use sha2::{Digest as _, Sha256};

  use super::{MAX_NAR_DEPTH, NarTap, RefScanner, hash_matches, validate_nar};

  const REFERENCE: &str = "/nix/store/7rjj0i6b2cvz01iw7hd1xk5f0r48rd8w-glibc";

  fn file_nar(contents: &[u8]) -> Vec<u8> {
    let mut nar = Vec::new();
    hallmark::nar::write_file_nar(&mut nar, contents).expect("write NAR");
    nar
  }

  fn tap(bytes: Vec<u8>, limit: u64) -> NarTap {
    let referable = BTreeSet::from([REFERENCE.to_owned()]);
    NarTap {
      inner: Box::pin(std::io::Cursor::new(bytes)),
      hasher: Sha256::new(),
      size: 0,
      limit,
      scanner: RefScanner::new(&referable).expect("valid referable set"),
    }
  }

  #[tokio::test]
  async fn validate_nar_drains_and_scans_the_whole_archive() {
    let nar = file_nar(format!("see {REFERENCE}/lib").as_bytes());
    let len = nar.len() as u64;
    let tap = validate_nar(tap(nar.clone(), len))
      .await
      .expect("well-formed NAR");
    assert_eq!(tap.size, len);
    assert_eq!(
      tap.hasher.finalize().as_slice(),
      Sha256::digest(&nar).as_slice()
    );
    assert_eq!(tap.scanner.found.len(), 1);
  }

  #[tokio::test]
  async fn validate_nar_rejects_trailing_bytes() {
    let mut nar = file_nar(b"hello");
    nar.extend_from_slice(b"junk");
    let len = nar.len() as u64;
    let error = validate_nar(tap(nar, len))
      .await
      .err()
      .expect("trailing data must be rejected");
    assert!(format!("{error:?}").contains("4 bytes of trailing data"));
  }

  #[tokio::test]
  async fn validate_nar_enforces_the_declared_size() {
    let nar = file_nar(b"hello");
    let len = nar.len() as u64;
    assert!(validate_nar(tap(nar, len - 1)).await.is_err());
  }

  #[tokio::test]
  async fn validate_nar_rejects_malformed_input() {
    let garbage = b"definitely not a NAR".to_vec();
    let len = garbage.len() as u64;
    assert!(validate_nar(tap(garbage, len)).await.is_err());
  }

  #[tokio::test]
  async fn validate_nar_rejects_dot_dot_entry_names() {
    use std::collections::BTreeMap;

    use hallmark::nar::Entry;

    for name in [b".".to_vec(), b"..".to_vec()] {
      let mut entries = BTreeMap::new();
      entries.insert(name, Entry::File {
        executable: false,
        contents:   Vec::new(),
      });
      let entry = Entry::Directory(entries);
      let mut nar = Vec::new();
      hallmark::nar::write_nar(&mut nar, &entry).expect("write NAR");
      let len = nar.len() as u64;
      let error = validate_nar(tap(nar, len))
        .await
        .err()
        .expect("dot entry must be rejected");
      assert!(
        format!("{error:?}").contains("invalid NAR entry name"),
        "unexpected error: {error:?}"
      );
    }
  }

  #[tokio::test]
  async fn validate_nar_rejects_excessive_nesting() {
    use std::collections::BTreeMap;

    use hallmark::nar::Entry;

    let mut entry = Entry::File {
      executable: false,
      contents:   Vec::new(),
    };
    for _ in 0..=MAX_NAR_DEPTH {
      let mut entries = BTreeMap::new();
      entries.insert(b"x".to_vec(), entry);
      entry = Entry::Directory(entries);
    }
    let mut nar = Vec::new();
    hallmark::nar::write_nar(&mut nar, &entry).expect("write NAR");
    let len = nar.len() as u64;
    let error = validate_nar(tap(nar, len))
      .await
      .err()
      .expect("excessive nesting must be rejected");
    assert!(
      format!("{error:?}").contains("NAR nesting too deep"),
      "unexpected error: {error:?}"
    );
  }

  #[test]
  fn hash_matches_sha256_hex() {
    let bytes = [7u8; 32];
    let text = format!("sha256:{}", HEXLOWER.encode(&bytes));
    assert!(hash_matches(&text, &bytes).expect("hex hash should parse"));
    assert!(!hash_matches(&text, &[8u8; 32]).expect("hex hash should parse"));
  }

  #[test]
  fn hash_matches_sri_base64() {
    let bytes = [0u8; 32];
    let text = format!("sha256-{}", BASE64.encode(&bytes));
    assert!(hash_matches(&text, &bytes).expect("SRI hash should parse"));
  }
}
