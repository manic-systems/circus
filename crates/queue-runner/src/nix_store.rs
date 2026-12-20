//! Trusted admin interface to a Nix store cache. Queries and root updates
//! share one daemon session, while GC and NAR reads open their own.

use std::{
  collections::{BTreeSet, HashMap, HashSet, VecDeque},
  path::{Path, PathBuf},
  time::Duration,
};

use circus_common::{
  PgPool,
  narinfo_signing::{read_signing_key, sign_narinfo},
  repo::{self, narinfo_cache::NarStorage},
};
use circus_config::{NixStoreCacheConfig, NixStoreVerify};
use circus_nix::daemon::{
  DaemonError,
  DaemonProcess,
  NarStream,
  PathInfo,
  SshStore,
};
use hallmark::{
  narinfo::Signature,
  sign::{PublicKey, SecretKey},
};
use medium::{GcResult, Trust};
use misstep::{ResultExt as _, bail, report};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

use crate::worker::ClosurePathInfo;

/// A root link pointed here holds nothing, and its slot can be reused.
const EVICTED: &str =
  "/nix/store/00000000000000000000000000000000-circus-evicted";

/// Bounds one query or root update on the shared session. GC and NAR reads
/// run on their own sessions, which ssh keepalives bound instead.
const OP_TIMEOUT: Duration = Duration::from_secs(60);

pub struct NixStoreCache {
  admin:         SshStore,
  daemon:        Mutex<Option<DaemonProcess>>,
  /// Serializes slot claims with reconciliation, which would otherwise see
  /// a slot claimed between its database and store halves.
  roots:         Mutex<()>,
  public_url:    Url,
  gc_roots_dir:  PathBuf,
  ingest_key:    SecretKey,
  ingest_public: PublicKey,
  signing_key:   SecretKey,
  public_key:    PublicKey,
  pub verify:    NixStoreVerify,
}

/// One path's narinfo as the runner publishes it.
pub struct Published {
  pub store_path: String,
  pub info:       PathInfo,
  pub sig:        String,
}

impl NixStoreCache {
  /// # Errors
  ///
  /// Returns an error if the admin store URI is malformed or a key is missing
  /// or cannot be read.
  pub async fn new(
    config: &NixStoreCacheConfig,
    signing_key_file: &Path,
  ) -> misstep::Result<Self> {
    let Some(ingest_key_file) = &config.ingest_key_file else {
      bail!("[cache_upload.nix_store] requires ingest_key_file");
    };
    let signing_key = read_signing_key(signing_key_file).await?;
    let ingest_key = read_signing_key(ingest_key_file).await?;
    let ingest_public = ingest_key.public_key();
    Ok(Self {
      admin: config
        .admin_store_uri
        .parse::<SshStore>()
        .context("parse cache_upload.nix_store.admin_store_uri")?,
      daemon: Mutex::new(None),
      roots: Mutex::new(()),
      public_url: config.public_url.clone(),
      gc_roots_dir: config.gc_roots_dir.clone(),
      ingest_key,
      ingest_public,
      public_key: signing_key.public_key(),
      signing_key,
      verify: config.verify,
    })
  }

  /// Where clients fetch the NAR a row with this `url` names.
  #[must_use]
  pub fn nar_url(&self, url: &str) -> String {
    format!("{}/{url}", self.public_url.as_str().trim_end_matches('/'))
  }

  /// Sign for upload. The store accepts this signature, clients do not.
  #[must_use]
  pub fn ingest_signature(
    &self,
    store_path: &str,
    nar_hash: &str,
    nar_size: u64,
    references: &[String],
  ) -> String {
    sign_narinfo(
      &self.ingest_key,
      store_path,
      nar_hash,
      nar_size as i64,
      references,
    )
  }

  fn public_signature(&self, store_path: &str, info: &PathInfo) -> String {
    sign_narinfo(
      &self.signing_key,
      store_path,
      &info.nar_hash,
      info.nar_size as i64,
      &info.references,
    )
  }

  /// A signature of ours on `info`, meaning the runner published it before.
  #[must_use]
  pub fn published_signature(
    &self,
    store_path: &str,
    info: &PathInfo,
  ) -> Option<String> {
    signature_by(&self.public_key, store_path, info)
  }

  /// Whether the store holds `info` as the runner signed it for upload.
  #[must_use]
  pub fn ingest_signed(&self, store_path: &str, info: &PathInfo) -> bool {
    signature_by(&self.ingest_public, store_path, info).is_some()
  }

  /// Run `op` on the shared session. Nix closes the connection after an
  /// error raised before work starts, so the session is kept only when `op`
  /// succeeds. A cancelled or timed out `op` drops it too.
  async fn with_daemon<T>(
    &self,
    action: &str,
    op: impl AsyncFnOnce(&mut DaemonProcess) -> Result<T, DaemonError>,
  ) -> misstep::Result<T> {
    let mut slot = self.daemon.lock().await;
    let cached = slot
      .take()
      .and_then(|mut daemon| daemon.is_open().then_some(daemon));
    let mut daemon = match cached {
      Some(daemon) => daemon,
      None => self.connect().await?,
    };
    let result = tokio::time::timeout(OP_TIMEOUT, op(&mut daemon))
      .await
      .unwrap_or(Err(DaemonError::Timeout("query")));
    let error = match result {
      Ok(value) => {
        *slot = Some(daemon);
        return Ok(value);
      },
      Err(error) => error,
    };
    drop(slot);
    Err(daemon.explain(error).await)
      .with_context(|| format!("{action} on the cache store"))
      .erase()
  }

  async fn connect(&self) -> misstep::Result<DaemonProcess> {
    let daemon = DaemonProcess::ssh(&self.admin)
      .await
      .with_context(|| format!("connect to {}", self.admin.host()))?;
    if daemon.trust() != Some(Trust::Trusted) {
      bail!(
        "{} does not trust the admin store user, add it to trusted-users",
        self.admin.host()
      );
    }
    Ok(daemon)
  }

  /// `None` when `path` is not valid in the store.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached.
  pub async fn path_info(
    &self,
    path: &str,
  ) -> misstep::Result<Option<PathInfo>> {
    self
      .with_daemon("query path info", async |daemon| {
        daemon.query_path_info(path).await
      })
      .await
  }

  /// The valid subset of `paths`.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached.
  pub async fn valid_paths(
    &self,
    paths: &[String],
  ) -> misstep::Result<Vec<String>> {
    self
      .with_daemon("query valid paths", async |daemon| {
        daemon.query_valid_paths(paths).await
      })
      .await
  }

  /// Every path in the closure of `paths`, which must all be valid.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached or a path is missing.
  pub async fn closure(
    &self,
    paths: &[String],
  ) -> misstep::Result<Vec<(String, PathInfo)>> {
    let mut seen = paths.iter().cloned().collect::<BTreeSet<_>>();
    let mut queue = paths.iter().cloned().collect::<VecDeque<_>>();
    let mut closure = Vec::new();
    while let Some(path) = queue.pop_front() {
      let info = self
        .path_info(&path)
        .await?
        .ok_or_else(|| report!("{path} is not in the cache store"))?;
      for reference in &info.references {
        if seen.insert(reference.clone()) {
          queue.push_back(reference.clone());
        }
      }
      closure.push((path, info));
    }
    Ok(closure)
  }

  /// Closure metadata formatted for size and diff tracking.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached or a path is missing.
  pub(crate) async fn closure_infos(
    &self,
    paths: &[String],
  ) -> misstep::Result<Vec<ClosurePathInfo>> {
    Ok(
      self
        .closure(paths)
        .await?
        .into_iter()
        .map(|(store_path, info)| {
          ClosurePathInfo {
            store_path,
            nar_hash: info.nar_hash,
            nar_size: info.nar_size as i64,
            references: info.references,
            deriver: info.deriver,
            ca: info.ca,
          }
        })
        .collect(),
    )
  }

  fn root_link(&self, slot: i32) -> misstep::Result<String> {
    let link = self.gc_roots_dir.join(format!("slot-{slot}"));
    link
      .to_str()
      .map(ToOwned::to_owned)
      .ok_or_else(|| report!("{} is not UTF-8", link.display()))
  }

  async fn point_root(&self, path: &str, link: &str) -> misstep::Result<()> {
    self
      .with_daemon("add a GC root", async |daemon| {
        daemon.add_perm_root(path, link).await
      })
      .await
      .map(drop)
  }

  /// Keep `path` alive on the store host, valid or not yet.
  ///
  /// # Errors
  ///
  /// Returns an error if no slot can be claimed or the store refuses the
  /// root.
  pub async fn root(&self, pool: &PgPool, path: &str) -> misstep::Result<()> {
    let _roots = self.roots.lock().await;
    let slot = repo::nix_store_roots::claim(pool, path).await?;
    self.point_root(path, &self.root_link(slot)?).await
  }

  /// Drop the roots of `paths`, returning how many were dropped.
  ///
  /// # Errors
  ///
  /// Returns an error if the store or the database cannot be reached.
  pub async fn unroot(
    &self,
    pool: &PgPool,
    paths: &[String],
  ) -> misstep::Result<usize> {
    let _roots = self.roots.lock().await;
    let mut released = 0;
    for (slot, path) in repo::nix_store_roots::list_for(pool, paths).await? {
      released += usize::from(self.release(pool, slot, &path).await?);
    }
    Ok(released)
  }

  /// Free `slot` if it still holds `path`. The slot is freed before its link
  /// is evicted, so a crash in between leaves the path rooted until
  /// reconciliation, never another path unrooted.
  async fn release(
    &self,
    pool: &PgPool,
    slot: i32,
    path: &str,
  ) -> misstep::Result<bool> {
    if !repo::nix_store_roots::release(pool, slot, path).await? {
      return Ok(false);
    }
    self.point_root(EVICTED, &self.root_link(slot)?).await?;
    Ok(true)
  }

  /// Bring the store's roots in line with the slot table. Slots claimed
  /// before `cutoff` for an upload never published are freed, links that
  /// disagree with their slot are repointed, and valid paths whose link went
  /// missing are rooted again. Returns how many roots were dropped.
  ///
  /// # Errors
  ///
  /// Returns an error if the store or the database cannot be reached.
  pub async fn reconcile(
    &self,
    pool: &PgPool,
    cutoff: jiff::Timestamp,
  ) -> misstep::Result<usize> {
    let _roots = self.roots.lock().await;
    let mut dropped = 0;
    for (slot, path) in
      repo::nix_store_roots::list_orphaned(pool, cutoff).await?
    {
      dropped += usize::from(self.release(pool, slot, &path).await?);
    }

    let slots = repo::nix_store_roots::list(pool)
      .await?
      .into_iter()
      .collect::<HashMap<_, _>>();
    let mut held = HashSet::new();
    for (link, target) in self.roots().await? {
      if Path::new(&link).parent() != Some(&self.gc_roots_dir) {
        continue;
      }
      let Some(slot) = link
        .rsplit('/')
        .next()
        .and_then(|name| name.strip_prefix("slot-"))
        .and_then(|slot| slot.parse::<i32>().ok())
      else {
        continue;
      };
      let expected = slots.get(&slot).and_then(Option::as_deref);
      if expected == Some(target.as_str()) {
        held.insert(slot);
        continue;
      }
      self
        .point_root(expected.unwrap_or(EVICTED), &self.root_link(slot)?)
        .await?;
      if expected.is_some() {
        held.insert(slot);
      } else {
        dropped += 1;
      }
    }

    let unheld = slots
      .iter()
      .filter(|(slot, _)| !held.contains(*slot))
      .filter_map(|(slot, path)| Some((*slot, path.clone()?)))
      .collect::<Vec<_>>();
    let paths = unheld
      .iter()
      .map(|(_, path)| path.clone())
      .collect::<Vec<_>>();
    let valid = self
      .valid_paths(&paths)
      .await?
      .into_iter()
      .collect::<HashSet<_>>();
    for (slot, path) in unheld.iter().filter(|(_, path)| valid.contains(path)) {
      tracing::warn!(slot, %path, "rooting a cache store path that lost its root");
      self.point_root(path, &self.root_link(*slot)?).await?;
    }
    Ok(dropped)
  }

  /// Every valid root on the store host, as `(link, path)`.
  async fn roots(&self) -> misstep::Result<Vec<(String, String)>> {
    self
      .with_daemon("list GC roots", async |daemon| daemon.find_roots().await)
      .await
  }

  /// Run garbage collection on a dedicated connection so it does not block
  /// concurrent queries and root updates.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached or refuses to collect.
  pub async fn collect_garbage(&self) -> misstep::Result<GcResult> {
    // AddPermRoot also adds a temp root, which pins the path until the
    // session that rooted it ends, so the shared session goes first.
    let cached = self.daemon.lock().await.take();
    if let Some(cached) = cached {
      tokio::time::timeout(OP_TIMEOUT, cached.close())
        .await
        .unwrap_or(Err(DaemonError::Timeout("close")))
        .context("close the shared cache store session")
        .erase()?;
    }

    let mut daemon = self.connect().await?;
    match daemon.collect_garbage().await {
      Ok(collected) => Ok(collected),
      Err(error) => {
        Err(daemon.explain(error).await)
          .context("collect garbage on the cache store")
          .erase()
      },
    }
  }

  async fn add_signature(
    &self,
    path: &str,
    signature: &str,
  ) -> misstep::Result<()> {
    self
      .with_daemon("add a signature", async |daemon| {
        daemon.add_signatures(path, &[signature.to_owned()]).await
      })
      .await
  }

  /// Stream the NAR for `path` over a dedicated connection.
  ///
  /// # Errors
  ///
  /// Returns an error if the store cannot be reached.
  pub async fn nar(&self, path: &str) -> misstep::Result<NarStream> {
    let daemon = self.connect().await?;
    Ok(daemon.into_nar(path))
  }

  /// Root `outputs` and publish narinfos for their closure. `endorse` picks
  /// the paths the runner vouches for and signs now, and any other path is
  /// published only if it already carries the runner's signature.
  ///
  /// # Errors
  ///
  /// Returns an error if an output is missing from the store, or the store
  /// or database cannot be reached. Nothing is published then.
  pub async fn publish(
    &self,
    pool: &PgPool,
    build_id: Uuid,
    deriver: Option<&str>,
    outputs: &[String],
    endorse: impl Fn(&str, &PathInfo) -> bool,
  ) -> misstep::Result<Vec<Published>> {
    for output in outputs {
      self.root(pool, output).await?;
    }
    let mut published = Vec::new();
    for (store_path, info) in self.closure(outputs).await? {
      let sig = if endorse(&store_path, &info) {
        let sig = self.public_signature(&store_path, &info);
        self.add_signature(&store_path, &sig).await?;
        sig
      } else if let Some(sig) = self.published_signature(&store_path, &info) {
        sig
      } else {
        continue;
      };
      published.push(Published {
        store_path,
        info,
        sig,
      });
    }

    let project_id = repo::builds::project_id_for_build(pool, build_id).await?;
    let urls = published
      .iter()
      .map(|entry| nar_url(&entry.store_path, &entry.info.nar_hash))
      .collect::<misstep::Result<Vec<_>>>()?;
    let rows = published
      .iter()
      .zip(&urls)
      .map(|(entry, url)| {
        repo::narinfo_cache::UpsertNarInfo {
          store_path: &entry.store_path,
          nar_hash: &entry.info.nar_hash,
          nar_size: entry.info.nar_size as i64,
          file_hash: None,
          file_size: None,
          compression: "none",
          url,
          deriver: if outputs.contains(&entry.store_path) {
            deriver.or(entry.info.deriver.as_deref())
          } else {
            entry.info.deriver.as_deref()
          },
          references: &entry.info.references,
          sig: Some(&entry.sig),
          ca: entry.info.ca.as_deref(),
          build_id: Some(build_id),
          project_id,
          storage: NarStorage::NixStore,
        }
      })
      .collect::<Vec<_>>();
    repo::narinfo_cache::upsert_all(pool, rows).await?;
    Ok(published)
  }
}

/// Harmonia NAR path (`nar/<nix32 nar hash>.nar?hash=<path hash>`).
fn nar_url(store_path: &str, nar_hash: &str) -> misstep::Result<String> {
  let path_hash = store_path
    .strip_prefix("/nix/store/")
    .and_then(|name| name.split_once('-'))
    .map(|(hash, _)| hash)
    .ok_or_else(|| report!("{store_path} is not a store path"))?;
  let nar_hash = nar_hash
    .strip_prefix("sha256:")
    .ok_or_else(|| report!("{store_path} has no sha256 nar hash"))?;
  Ok(format!("nar/{nar_hash}.nar?hash={path_hash}"))
}

/// The signature on `info` that `key` made over its narinfo fingerprint.
fn signature_by(
  key: &PublicKey,
  store_path: &str,
  info: &PathInfo,
) -> Option<String> {
  let mut references = info.references.clone();
  references.sort();
  let fingerprint = format!(
    "1;{store_path};{};{};{}",
    info.nar_hash,
    info.nar_size,
    references.join(",")
  );
  info
    .signatures
    .iter()
    .find(|text| {
      text.parse::<Signature>().is_ok_and(|signature| {
        key.verify(&fingerprint, std::slice::from_ref(&signature))
      })
    })
    .cloned()
}
