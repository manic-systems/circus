//! GC root slots on the cache's Nix store host. A path keeps one slot while
//! rooted, and a released slot is reused, so the host holds at most as many
//! root links as paths were ever rooted at once.

use circus_codegen::queries::nix_store_roots as q;
use jiff::Timestamp;

use crate::{
  db::{PgPool, to_pg_timestamp},
  error::{CiError, Result},
};

/// Attempts before giving up on a slot another runner keeps claiming first.
const CLAIM_ATTEMPTS: usize = 3;

/// The slot holding `store_path`, claiming a free or new one if it has none.
///
/// # Errors
///
/// Returns the underlying database error, or a conflict if concurrent claims
/// kept winning.
pub async fn claim(pool: &PgPool, store_path: &str) -> Result<i32> {
  let mut last_error = None;
  for _ in 0..CLAIM_ATTEMPTS {
    match try_claim(pool, store_path).await {
      Ok(slot) => return Ok(slot),
      Err(CiError::Database(error))
        if error.code()
          == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) =>
      {
        last_error = Some(error);
      },
      Err(error) => return Err(error),
    }
  }
  Err(CiError::Conflict(format!(
    "no root slot for {store_path}: {}",
    last_error.map_or_else(String::new, |error| error.to_string())
  )))
}

async fn try_claim(pool: &PgPool, store_path: &str) -> Result<i32> {
  let client = pool.get().await?;
  if let Some(slot) = q::find_slot().bind(&client, &store_path).opt().await? {
    return Ok(slot);
  }
  if let Some(slot) = q::claim_free_slot()
    .bind(&client, &store_path)
    .opt()
    .await?
  {
    return Ok(slot);
  }
  Ok(q::add_slot().bind(&client, &store_path).one().await?)
}

/// Free `slot` if it still holds `store_path`, returning whether it did.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn release(
  pool: &PgPool,
  slot: i32,
  store_path: &str,
) -> Result<bool> {
  let client = pool.get().await?;
  Ok(q::release_slot().bind(&client, &slot, &store_path).await? == 1)
}

/// Every slot, with the path it holds or `None` when free.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn list(pool: &PgPool) -> Result<Vec<(i32, Option<String>)>> {
  let client = pool.get().await?;
  Ok(
    q::list_slots()
      .bind(&client)
      .all()
      .await?
      .into_iter()
      .map(|row| (row.slot, row.store_path))
      .collect(),
  )
}

/// The slots holding any of `store_paths`.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn list_for(
  pool: &PgPool,
  store_paths: &[String],
) -> Result<Vec<(i32, String)>> {
  let client = pool.get().await?;
  Ok(
    q::list_slots_for()
      .bind(&client, &store_paths)
      .all()
      .await?
      .into_iter()
      .filter_map(|row| Some((row.slot, row.store_path?)))
      .collect(),
  )
}

/// Slots claimed before `cutoff` for a path that has no narinfo row.
///
/// # Errors
///
/// Returns the underlying database error.
pub async fn list_orphaned(
  pool: &PgPool,
  cutoff: Timestamp,
) -> Result<Vec<(i32, String)>> {
  let client = pool.get().await?;
  Ok(
    q::list_orphaned_slots()
      .bind(&client, &to_pg_timestamp(cutoff))
      .all()
      .await?
      .into_iter()
      .filter_map(|row| Some((row.slot, row.store_path?)))
      .collect(),
  )
}
