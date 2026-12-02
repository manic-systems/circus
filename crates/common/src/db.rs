pub use circus_codegen::client::GenericClient;
pub use circus_migrations::tls::connect_once;
use deadpool_postgres::Timeouts;
use misstep::ResultExt as _;
use tokio_postgres::NoTls;

pub type PgPool = deadpool_postgres::Pool;

pub type DbClient = deadpool_postgres::Client;

/// Generated queries bind to this like any plain client, so repos can offer
/// `*_in_transaction` variants.
pub type DbTransaction<'a> = deadpool_postgres::Transaction<'a>;

// FIXME: The PostgreSQL driver uses Jiff 0.2. Since rust-postgres hasn't had a
// new release in 6 months, there are two options. Both of them are ugly.
//
// 1. Downgrade to Jiff 0.2
// 2. This
//
// You can see which one I picked. Should be removed once the PSQL driver is
// updated.
pub(crate) fn from_pg_timestamp(
  timestamp: jiff_02::Timestamp,
) -> jiff::Timestamp {
  jiff::Timestamp::new(timestamp.as_second(), timestamp.subsec_nanosecond())
    .expect("Jiff 0.2 and 1 have the same timestamp range")
}

pub(crate) fn to_pg_timestamp(
  timestamp: jiff::Timestamp,
) -> jiff_02::Timestamp {
  jiff_02::Timestamp::new(timestamp.as_second(), timestamp.subsec_nanosecond())
    .expect("Jiff 0.2 and 1 have the same timestamp range")
}

/// Build a deadpool-postgres pool, honoring the URL's `sslmode`.
///
/// # Errors
///
/// Returns an error if the pool configuration is invalid.
pub fn build_pool(
  database_url: &str,
  max_size: usize,
) -> misstep::Result<PgPool> {
  build_pool_with_timeouts(database_url, max_size, Timeouts::default())
}

/// Build a pool with explicit acquire and connection-creation timeouts.
///
/// # Errors
///
/// Returns an error if the pool configuration is invalid.
pub fn build_pool_with_timeouts(
  database_url: &str,
  max_size: usize,
  timeouts: Timeouts,
) -> misstep::Result<PgPool> {
  use deadpool_postgres::{
    Config,
    ManagerConfig,
    PoolConfig,
    RecyclingMethod,
    Runtime,
  };

  let mut cfg = Config::new();
  let target = circus_migrations::tls::resolve(database_url)?;
  cfg.url = Some(target.url);
  cfg.manager = Some(ManagerConfig {
    recycling_method: RecyclingMethod::Fast,
  });
  cfg.pool = Some(PoolConfig {
    max_size,
    timeouts,
    ..Default::default()
  });

  let pool = target
    .tls
    .map_or_else(
      || cfg.create_pool(Some(Runtime::Tokio1), NoTls),
      |connector| cfg.create_pool(Some(Runtime::Tokio1), connector),
    )
    .context("building postgres connection pool")?;

  Ok(pool)
}

#[must_use]
pub fn is_unique_violation(err: &tokio_postgres::Error) -> bool {
  err.as_db_error().is_some_and(|db| {
    *db.code() == tokio_postgres::error::SqlState::UNIQUE_VIOLATION
  })
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "fine in tests")]
mod tests {
  use jiff::Timestamp;

  use super::{from_pg_timestamp, to_pg_timestamp};

  #[test]
  fn postgres_timestamp_conversion_preserves_range_and_precision() {
    for timestamp in [
      Timestamp::MIN,
      "1969-12-31T23:59:59.123456789Z".parse().unwrap(),
      "2026-01-01T00:00:00.123456789Z".parse().unwrap(),
      Timestamp::MAX,
    ] {
      assert_eq!(from_pg_timestamp(to_pg_timestamp(timestamp)), timestamp);
    }
  }
}
