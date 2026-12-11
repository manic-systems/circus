//! Per-user dashboard preferences.

use circus_codegen::queries::user_preferences as q;
use jiff::tz::TimeZone;
use uuid::Uuid;

use crate::{
  db::PgPool,
  error::{CiError, Result},
  models::{ClockFormat, TimePreferences},
};

/// The user's time display preferences, or the defaults when unset.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn time(pool: &PgPool, user_id: Uuid) -> Result<TimePreferences> {
  let client = pool.get().await?;
  let Some(row) = q::get_time().bind(&client, &user_id).opt().await? else {
    return Ok(TimePreferences::default());
  };

  let clock = row
    .clock
    .parse::<ClockFormat>()
    .map_err(CiError::Internal)?;
  // A zone dropped from the tz database falls back to the browser's.
  let time_zone = row.time_zone.and_then(|name| {
    TimeZone::get(&name)
      .inspect_err(|e| tracing::warn!(%user_id, name, "unknown time zone: {e}"))
      .ok()
  });

  Ok(TimePreferences { time_zone, clock })
}

/// Save the user's time display preferences.
///
/// # Errors
///
/// Returns error if the database query fails.
pub async fn set_time(
  pool: &PgPool,
  user_id: Uuid,
  preferences: &TimePreferences,
) -> Result<()> {
  let client = pool.get().await?;
  let time_zone = preferences.time_zone.as_ref().and_then(TimeZone::iana_name);
  q::set_time()
    .bind(
      &client,
      &user_id,
      &time_zone,
      &preferences.clock.as_db_str(),
    )
    .await?;
  Ok(())
}
