use std::{future::pending, sync::Arc, time::Duration};

use circus_common::{
  PgPool,
  repo::{
    narinfo_cache::{self, NarStorage},
    nix_store_roots,
  },
};
use circus_config::{CacheBackend, CacheGcConfig, CacheUploadConfig};
use jiff::{SignedDuration, Timestamp};

use crate::nix_store::NixStoreCache;

/// How long an upload may stay rooted before it must be published.
const UNPUBLISHED_ROOT_GRACE: SignedDuration = SignedDuration::from_hours(24);

enum Storage {
  S3 {
    presigner: circus_s3::Presigner,
    client:    reqwest::Client,
  },
  NixStore(Arc<NixStoreCache>),
}

pub async fn run(
  config: CacheGcConfig,
  upload: CacheUploadConfig,
  nix_store: Option<Arc<NixStoreCache>>,
  pool: PgPool,
) {
  if !config.is_enabled() {
    return pending().await;
  }

  let storage = match (upload.backend(), nix_store) {
    (Some(CacheBackend::NixStore { .. }), Some(cache)) => {
      Storage::NixStore(cache)
    },
    (
      Some(CacheBackend::S3 {
        store_uri,
        s3: Some(s3),
      }),
      _,
    ) => {
      let Some(presigner) = circus_s3::Presigner::from_config(store_uri, s3)
      else {
        tracing::error!(
          "Cache GC is enabled but the S3 object store cannot be authenticated"
        );
        return pending().await;
      };
      let client = match circus_http::api().build() {
        Ok(client) => client,
        Err(error) => {
          tracing::error!(%error, "Failed to initialize the cache GC HTTP client");
          return pending().await;
        },
      };
      Storage::S3 { presigner, client }
    },
    _ => {
      tracing::error!("Cache GC is enabled but no cache storage is usable");
      return pending().await;
    },
  };

  #[expect(
    clippy::infinite_loop,
    reason = "intentional background cleanup loop"
  )]
  loop {
    tokio::time::sleep(Duration::from_secs(config.cleanup_interval)).await;
    let cycle = match &storage {
      Storage::S3 { presigner, client } => {
        run_s3_cycle(&config, presigner, client, &pool)
          .await
          .map_err(misstep::Report::from)
      },
      Storage::NixStore(cache) => {
        run_nix_store_cycle(&config, cache, &pool).await
      },
    };
    if let Err(error) = cycle {
      tracing::error!("Automatic cache cleanup failed: {error:#}");
    }
  }
}

fn candidate_cutoff(config: &CacheGcConfig) -> Option<Timestamp> {
  config.max_age_days.map(|days| {
    Timestamp::now() - SignedDuration::from_hours(24 * i64::from(days))
  })
}

async fn run_s3_cycle(
  config: &CacheGcConfig,
  presigner: &circus_s3::Presigner,
  client: &reqwest::Client,
  pool: &PgPool,
) -> circus_common::Result<()> {
  let candidates = narinfo_cache::list_gc_candidates(
    pool,
    NarStorage::S3,
    candidate_cutoff(config),
    config.max_size_bytes,
    config.target_size_bytes,
  )
  .await?;
  if candidates.is_empty() {
    return Ok(());
  }

  let deleted = delete_objects(client, presigner, candidates).await;
  let reclaimed = deleted.iter().fold(0_i64, |total, candidate| {
    total.saturating_add(candidate.bytes)
  });
  let store_paths = deleted
    .into_iter()
    .map(|candidate| candidate.store_path)
    .collect::<Vec<_>>();
  let metadata_rows =
    narinfo_cache::delete_gc_candidates(pool, NarStorage::S3, &store_paths)
      .await?;
  tracing::info!(
    objects = store_paths.len(),
    metadata_rows,
    reclaimed_bytes = reclaimed,
    "Automatic cache cleanup completed"
  );
  Ok(())
}

/// Unroot GC candidates, collect garbage, and delete narinfo rows only for
/// paths the store removed (still-referenced paths keep their rows).
async fn run_nix_store_cycle(
  config: &CacheGcConfig,
  cache: &NixStoreCache,
  pool: &PgPool,
) -> misstep::Result<()> {
  let candidates = narinfo_cache::list_gc_candidates(
    pool,
    NarStorage::NixStore,
    candidate_cutoff(config),
    config.max_size_bytes,
    config.target_size_bytes,
  )
  .await?
  .into_iter()
  .map(|candidate| candidate.store_path)
  .collect::<Vec<_>>();

  let mut unrooted = 0;
  for (slot, path) in nix_store_roots::list_for(pool, &candidates).await? {
    cache.unroot(pool, slot, &path).await?;
    unrooted += 1;
  }
  let reconciled = cache
    .reconcile(pool, Timestamp::now() - UNPUBLISHED_ROOT_GRACE)
    .await?;
  if candidates.is_empty() && unrooted + reconciled == 0 {
    return Ok(());
  }

  let collected = cache.collect_garbage().await?;
  let metadata_rows = narinfo_cache::delete_gc_candidates(
    pool,
    NarStorage::NixStore,
    &collected.paths,
  )
  .await?;
  tracing::info!(
    candidates = candidates.len(),
    unrooted,
    reconciled,
    deleted_paths = collected.paths.len(),
    metadata_rows,
    reclaimed_bytes = collected.bytes_freed,
    "Automatic cache cleanup completed"
  );
  Ok(())
}

async fn delete_objects(
  client: &reqwest::Client,
  presigner: &circus_s3::Presigner,
  candidates: Vec<narinfo_cache::CacheGcCandidate>,
) -> Vec<narinfo_cache::CacheGcCandidate> {
  let objects = candidates
    .into_iter()
    .map(|candidate| {
      let key = candidate.url.clone();
      (candidate, key)
    })
    .collect();

  presigner
    .delete_all(client, objects)
    .await
    .into_iter()
    .filter_map(|(candidate, result)| {
      let Err(error) = result else {
        return Some(candidate);
      };
      tracing::warn!(
        store_path = %candidate.store_path,
        error = %circus_logs::ErrorChain(&error),
        "Failed to delete cache object"
      );
      None
    })
    .collect()
}
