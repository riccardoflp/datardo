//! Ported from `src/features/history/time/time-text.ts`
//! Times as the document history and the Watch changes page write them: a date and time in the user's time zone, given
//! as minutes east of UTC so that the text depends on nothing but its arguments, a time of day to the millisecond, an
//! ISO time for a tooltip, and a duration in the unit that reads best.

use crate::javascript::{DateParts, date_parts, iso_string, math_round, to_fixed};
use datardo_shared::feature::Failure;
use datardo_shared::text_units::js_number_text;

fn two(value: u32) -> String {
    format!("{value:02}")
}

/// The date shifted into the time zone, read with the UTC getters; `None` for an invalid date.
fn shifted(milliseconds: f64, offset_minutes: f64) -> Option<DateParts> {
    date_parts(milliseconds + offset_minutes * 60_000.0)
}

/// A date and time in the time zone `offset_minutes` east of UTC, to the second: `2026-11-18 14:05:09`.
#[must_use]
pub fn local_date_time(milliseconds: f64, offset_minutes: f64) -> String {
    let Some(date) = shifted(milliseconds, offset_minutes) else {
        return "NaN-NaN-NaN NaN:NaN:NaN".to_owned();
    };
    let day = format!("{}-{}-{}", date.year, two(date.month), two(date.day));
    format!("{day} {}:{}:{}", two(date.hours), two(date.minutes), two(date.seconds))
}

/// A time of day in the time zone `offset_minutes` east of UTC, to the millisecond: `14:05:09.042`.
#[must_use]
pub fn local_clock(milliseconds: f64, offset_minutes: f64) -> String {
    let Some(date) = shifted(milliseconds, offset_minutes) else {
        return "NaN:NaN:NaN.NaN".to_owned();
    };
    format!("{}:{}:{}.{:03}", two(date.hours), two(date.minutes), two(date.seconds), date.milliseconds)
}

/// The time in ISO 8601, in UTC: `2026-11-18T13:05:09.042Z`.
///
/// # Errors
///
/// An invalid date, where `toISOString` throws.
pub fn iso_time(milliseconds: f64) -> Result<String, Failure> {
    iso_string(milliseconds).ok_or_else(|| Failure::new("Invalid time value"))
}

/// A duration in seconds: `45 s` under two minutes, `45 min` under an hour, `3.2 h` under three days, `12.0 days`.
#[must_use]
pub fn duration_text(seconds: f64) -> String {
    let whole = if seconds.is_nan() { f64::NAN } else { seconds.max(0.0) };
    if whole < 120.0 {
        return format!("{} s", js_number_text(math_round(whole)));
    }
    if whole < 3600.0 {
        return format!("{} min", js_number_text(math_round(whole / 60.0)));
    }
    if whole < 3.0 * 86_400.0 {
        return format!("{} h", to_fixed(whole / 3600.0, 1));
    }
    format!("{} days", to_fixed(whole / 86_400.0, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_dates_clocks_and_durations() {
        let time = 1_763_471_109_042.0;
        assert_eq!(local_date_time(time, 60.0), "2025-11-18 14:05:09");
        assert_eq!(local_clock(time, 60.0), "14:05:09.042");
        assert_eq!(iso_time(time).ok().as_deref(), Some("2025-11-18T13:05:09.042Z"));
        assert_eq!(duration_text(45.4), "45 s");
        assert_eq!(duration_text(-3.0), "0 s");
        assert_eq!(duration_text(45.0 * 60.0), "45 min");
        assert_eq!(duration_text(3.2 * 3600.0), "3.2 h");
        assert_eq!(duration_text(12.0 * 86_400.0), "12.0 days");
    }
}
