//! Ported from `src/features/key/format-expiry.ts`
//! Feature: key.format-expiry. Writes when a key expires as the user reads it: how long is left, and the date in the
//! local time zone.
//!
//! The core reads no time zone (it is pure): the date is written in the time zone whose offset from UTC is given, in
//! milliseconds, at the time written (`+3_600_000` in Paris in winter), as the TypeScript's `Date` read it from the
//! system.

use super::text::expiry;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// When a key expires, as written: the time left, and the date (empty for a persistent key).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExpiryText {
    /// The time left.
    pub left: String,
    /// The date.
    pub date: String,
}

const SECOND: f64 = 1000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;

/// Two units, the second left out when it is zero: `5 min 12 s`, `2 h`.
fn two_units(first: f64, first_unit: &str, next: f64, next_unit: &str) -> String {
    if next == 0.0 {
        format!("{} {first_unit}", js_number_text(first))
    } else {
        format!("{} {first_unit} {} {next_unit}", js_number_text(first), js_number_text(next))
    }
}

/// The remainder of a division as JavaScript's `%` gives it: with the sign of the dividend.
fn remainder(value: f64, by: f64) -> f64 {
    value % by
}

/// The time left, cut and never rounded: `< 1 s`, `42 s`, `5 min 12 s`, `2 h 5 min`, `3 d 4 h`.
#[must_use]
pub fn time_left_text(left: f64) -> String {
    if left <= 0.0 {
        return expiry::EXPIRED.to_owned();
    }
    if left < SECOND {
        return expiry::LESS_THAN_A_SECOND.to_owned();
    }
    if left < MINUTE {
        return format!("{} s", js_number_text((left / SECOND).floor()));
    }
    if left < HOUR {
        return two_units((left / MINUTE).floor(), "min", (remainder(left, MINUTE) / SECOND).floor(), "s");
    }
    if left < DAY {
        return two_units((left / HOUR).floor(), "h", (remainder(left, HOUR) / MINUTE).floor(), "min");
    }
    two_units((left / DAY).floor(), "d", (remainder(left, DAY) / HOUR).floor(), "h")
}

/// Two digits at least: `05`.
fn two(value: i64) -> String {
    format!("{value:02}")
}

/// The year, month and day of a count of days since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// A date in the time zone of `offset` (milliseconds from UTC), to the second: `2026-11-18 14:05:09`.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn local_date_text(at: f64, offset: f64) -> String {
    let local = (at + offset).floor() as i64;
    let days = local.div_euclid(86_400_000);
    let of_day = local.rem_euclid(86_400_000) / 1000;
    let (year, month, day) = civil_from_days(days);
    format!("{year}-{}-{} {}:{}:{}", two(month), two(day), two(of_day / 3600), two(of_day / 60 % 60), two(of_day % 60))
}

/// Feature: key.format-expiry — the time left and the date of an expiry in milliseconds since 1970, or **Persistent**
/// and no date for a key without one.
#[must_use]
pub fn expiry_text(expires_at: Option<f64>, now: f64, offset: f64) -> ExpiryText {
    match expires_at {
        None => ExpiryText { left: expiry::PERSISTENT.to_owned(), date: String::new() },
        Some(expires_at) => {
            ExpiryText { left: time_left_text(expires_at - now), date: local_date_text(expires_at, offset) }
        }
    }
}

/// The expiry as the inspector island joins it: *in 2 h 5 min · 2026-11-18 14:05:09*, or **Persistent**.
#[must_use]
pub fn joined_expiry_text(expires_at: Option<f64>, now: f64, offset: f64) -> String {
    let written = expiry_text(expires_at, now, offset);
    match expires_at {
        None => written.left,
        Some(expires_at) if expires_at <= now => format!("{} · {}", written.left, written.date),
        Some(_) => expiry::joined(&written.left, &written.date),
    }
}

/// The expiry as the table's cell shows it: the time left, or `—` for a persistent key.
#[must_use]
pub fn expiry_cell_text(expires_at: Option<f64>, now: f64) -> String {
    match expires_at {
        None => expiry::NONE.to_owned(),
        Some(expires_at) => time_left_text(expires_at - now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-18 12:00:00, in UTC: the tests write dates in UTC (offset 0).
    const NOW: f64 = 1_795_003_200_000.0;

    mod key_format_expiry {
        use super::*;

        #[test]
        fn writes_a_key_without_expiry_as_persistent_and_in_the_table() {
            assert_eq!(expiry_text(None, NOW, 0.0).left, "Persistent");
            assert_eq!(expiry_cell_text(None, NOW), "—");
        }

        #[test]
        fn gives_ms_left_the_texts() {
            let cases = [
                (0.0, "expired", "2026-11-18 12:00:00"),
                (999.0, "< 1 s", "2026-11-18 12:00:00"),
                (42_900.0, "42 s", "2026-11-18 12:00:42"),
                (312_000.0, "5 min 12 s", "2026-11-18 12:05:12"),
                (300_000.0, "5 min", "2026-11-18 12:05:00"),
                (7_509_000.0, "2 h 5 min", "2026-11-18 14:05:09"),
                (7_200_000.0, "2 h", "2026-11-18 14:00:00"),
                (273_600_000.0, "3 d 4 h", "2026-11-21 16:00:00"),
            ];
            for (left, left_text, date) in cases {
                assert_eq!(
                    expiry_text(Some(NOW + left), NOW, 0.0),
                    ExpiryText { left: left_text.to_owned(), date: date.to_owned() }
                );
            }
        }

        #[test]
        fn joins_them_for_the_inspector_island() {
            assert_eq!(joined_expiry_text(Some(NOW + 7_509_000.0), NOW, 0.0), "in 2 h 5 min · 2026-11-18 14:05:09");
        }

        #[test]
        fn gives_3_599_999_ms_59_min_59_s_not_1_h() {
            assert_eq!(expiry_text(Some(NOW + 3_599_999.0), NOW, 0.0).left, "59 min 59 s");
        }

        #[test]
        fn writes_the_date_in_the_time_zone_given() {
            assert_eq!(local_date_text(NOW, 3_600_000.0), "2026-11-18 13:00:00");
            assert_eq!(local_date_text(0.0, -1.0), "1969-12-31 23:59:59");
        }
    }
}
