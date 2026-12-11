//! Small views shared by every Topcoat page.

use circus_common::models::{ClockFormat, TimePreferences};
use jiff::{Timestamp, tz::TimeZone};
use serde::{
  Serialize,
  de::{DeserializeOwned, IntoDeserializer, value::Error as ValueError},
};
use topcoat::{
  Result,
  context::{Cx, memoize, try_context},
  runtime::{expr, signal},
  view::{View, component, view},
};

use super::layout::signed_in;
use crate::{operator::format_elapsed, state::AppState};

/// A result code from a redirect's query, ignoring codes a stale link carries.
pub fn result_code<T: DeserializeOwned>(code: Option<&str>) -> Option<T> {
  code.and_then(|code| {
    T::deserialize(IntoDeserializer::<ValueError>::into_deserializer(code)).ok()
  })
}

/// The signed-in viewer's time preferences, loaded once per request.
#[memoize]
async fn time_preferences(cx: &Cx) -> TimePreferences {
  // View tests render pages through a bare router with no app state.
  let Some(state) = try_context::<AppState>(cx) else {
    return TimePreferences::default();
  };
  let Some(user) = signed_in(cx).await.1 else {
    return TimePreferences::default();
  };

  circus_common::repo::user_preferences::time(&state.pool, user.id)
  .await
  .unwrap_or_else(|e| {
    tracing::warn!(user_id = %user.id, "failed to load time preferences: {e}");
    TimePreferences::default()
  })
}

/// `Intl.DateTimeFormat` options. Values interpolated into `raw!` arrive as
/// runtime wrapper objects, which are always truthy, so the options cross as
/// one JSON string.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocaleFormat<'tz> {
  #[serde(skip_serializing_if = "Option::is_none")]
  time_zone:      Option<&'tz str>,
  #[serde(skip_serializing_if = "Option::is_none")]
  hour12:         Option<bool>,
  #[serde(skip_serializing_if = "Option::is_none")]
  time_zone_name: Option<&'static str>,
}

/// The server renders the viewer's chosen zone, or UTC, until the runtime
/// loads. Text expressions skip their first browser run, so the browser's
/// formatting goes through an `<output>`'s bound `value`. `zone` names the
/// timezone where the exact moment matters.
#[component]
pub async fn local_time(
  cx: &Cx,
  at: Timestamp,
  zone: bool,
) -> Result<impl View> {
  let preferences = time_preferences(cx).await;
  let tz = preferences.time_zone.clone().unwrap_or(TimeZone::UTC);
  let browser = signal(cx, || true);
  let millis = at.as_millisecond();
  let zoned = at.to_zoned_datetime(tz.clone());
  let this_year = zoned.year() == Timestamp::now().to_zoned_datetime(tz).year();
  let clock = match preferences.clock {
    ClockFormat::Hour24 => "%H:%M",
    ClockFormat::Auto | ClockFormat::Hour12 => "%-I:%M %p",
  };
  let year = if this_year { "" } else { " %Y," };
  let server = zoned
    .strftime(&format!("%b %-d,{year} {clock} %Z"))
    .to_string();
  let full_server = zoned.strftime("%A, %B %-d, %Y at %H:%M:%S %Z").to_string();
  let time_zone = preferences.time_zone.as_ref().and_then(TimeZone::iana_name);
  let hour12 = match preferences.clock {
    ClockFormat::Auto => None,
    ClockFormat::Hour12 => Some(true),
    ClockFormat::Hour24 => Some(false),
  };
  // Browsers only name zones their language knows, so Tokyo shows as GMT+9
  // in en-US. The tz database abbreviation goes on as text instead.
  let suffix = match (zone, time_zone) {
    (true, Some(_)) => format!(" {}", zoned.strftime("%Z")),
    _ => String::new(),
  };
  let format = serde_json::to_string(&LocaleFormat {
    time_zone,
    hour12,
    time_zone_name: (zone && time_zone.is_none()).then_some("short"),
  })
  .expect("locale options serialize");
  let full_format = serde_json::to_string(&LocaleFormat {
    time_zone,
    hour12,
    time_zone_name: None,
  })
  .expect("locale options serialize");
  let local = expr!({
    let _bound = browser.get();
    raw!(
      "(() => { const at = new Date(Number(${millis})); const opts = {month: \
       'short', day: 'numeric', hour: 'numeric', minute: '2-digit', \
       ...JSON.parse(String(${format}))}; const year = (d) => \
       Number(d.toLocaleString('en-US', {year: 'numeric', timeZone: \
       opts.timeZone})); if (year(at) !== year(new Date())) opts.year = \
       'numeric'; return at.toLocaleString(undefined, opts) + \
       String(${suffix}); })()",
      server.clone()
    )
  });
  let full = expr!({
    let _bound = browser.get();
    raw!(
      "new Date(Number(${millis})).toLocaleString(undefined, {dateStyle: \
       'full', timeStyle: 'long', ...JSON.parse(String(${full_format}))})",
      full_server.clone()
    )
  });

  Ok(view! {
    <time datetime=(at.to_string()) :title=(full)><output :value=(local)>(server)</output></time>
  })
}

#[component]
pub async fn confirm_button(
  cx: &Cx,
  prompt: &str,
  class: &str,
  label: &str,
) -> Result<impl View> {
  Ok(view! {
    <button
      type="submit"
      class=(class)
      data-confirm=(prompt)
      onclick="return confirm(this.dataset.confirm)"
    >
      (label)
    </button>
  })
}

#[component]
pub async fn copy_button(cx: &Cx, text: &str) -> Result<impl View> {
  Ok(view! {
    <button
      type="button"
      class="btn btn-small btn-ghost"
      data-copy=(text)
      onclick="navigator.clipboard.writeText(this.dataset.copy)"
    >
      "Copy"
    </button>
  })
}

/// How long a running build has left against its usual duration.
pub fn eta_text(until: i64) -> String {
  let left = until - Timestamp::now().as_second();

  if left > 0 {
    format!("~{} left", format_elapsed(left))
  } else {
    "over usual time".to_owned()
  }
}
