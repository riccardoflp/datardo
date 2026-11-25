//! Ported from `src/features/monitor/parts/units.ts`
//! How the Monitor page writes times, durations, sizes and rates: `850 ms`, `12.4 s`, `3m 20s`, `2h 5m`, `3d 4h`;
//! `1.5 MB`, `12 MB`, `840 B`; `3.1`, `41`. The units of time are Mongoster's (`src/webview/monitor.ts › fmtDuration`).
//!
//! The times of the day are written in the computer's time zone, which a pure function is given: `offset_minutes`
//! east of UTC, as the Pub/Sub page keeps it.

use super::ejson::civil_from_days;
use datardo_shared::text_units::{group_thousands, js_number_text};

/// A number rounded as JavaScript's `Math.round` rounds it: to the nearest whole number, a half up.
#[must_use]
pub fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// A number with `digits` decimals as JavaScript's `toFixed` writes it: the exact value rounded half up (`0.25` is
/// `0.3`, `0.35` is `0.3`), and `String(value)` from 1e21.
#[must_use]
pub fn js_to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    let exact = format!("{:.1100}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut kept: Vec<u8> = whole.bytes().chain(fraction.bytes().take(digits)).collect();
    if fraction.as_bytes().get(digits).is_some_and(|next| *next >= b'5') {
        let mut index = kept.len();
        loop {
            if index == 0 {
                kept.insert(0, b'1');
                break;
            }
            index -= 1;
            if let Some(digit) = kept.get_mut(index) {
                if *digit == b'9' {
                    *digit = b'0';
                } else {
                    *digit += 1;
                    break;
                }
            }
        }
    }
    let split = kept.len() - digits;
    let text = String::from_utf8_lossy(&kept).into_owned();
    let (whole, fraction) = text.split_at(split);
    let sign = if value < 0.0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") }
}

/// A span of seconds with its two largest units: `45 s`, `3m 20s`, `5h 12m`, `3d 4h`, `1d 0h`. Under a minute it is
/// whole seconds; a second unit of 0 is kept (`1h 0m`).
#[must_use]
pub fn span_text(seconds: f64) -> String {
    let whole = seconds.floor().max(0.0);
    let text = js_number_text;
    if whole < 60.0 {
        return format!("{} s", text(whole));
    }
    if whole < 3600.0 {
        return format!("{}m {}s", text((whole / 60.0).floor()), text(whole % 60.0));
    }
    if whole < 86_400.0 {
        return format!("{}h {}m", text((whole / 3600.0).floor()), text(((whole % 3600.0) / 60.0).floor()));
    }
    format!("{}d {}h", group_thousands((whole / 86_400.0).floor()), text(((whole % 86_400.0) / 3600.0).floor()))
}

/// A running time in microseconds: `850 ms` under a second, `12.4 s` under a minute, then [`span_text`].
#[must_use]
pub fn running_text(microseconds: f64) -> String {
    let milliseconds = microseconds / 1000.0;
    if milliseconds < 1000.0 {
        return format!("{} ms", js_number_text(js_round(milliseconds)));
    }
    let seconds = milliseconds / 1000.0;
    if seconds < 60.0 { format!("{} s", js_to_fixed(seconds, 1)) } else { span_text(seconds) }
}

const SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// A size in units of 1,024, with one decimal under 10: `1.5 MB`, `12 MB`, `840 B`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    let mut value = bytes.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit < SIZE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let shown = if unit > 0 && value < 10.0 { js_to_fixed(value, 1) } else { group_thousands(js_round(value)) };
    format!("{shown} {}", SIZE_UNITS.get(unit).unwrap_or(&"B"))
}

/// A rate: one decimal under 10, whole from 10 (`3.1`, `41`); none at all is `0`, as the tile writes `delete 0`.
#[must_use]
pub fn rate_text(rate: f64) -> String {
    if rate == 0.0 {
        return "0".to_owned();
    }
    if rate < 10.0 { js_to_fixed(rate, 1) } else { group_thousands(js_round(rate)) }
}

/// A count with a comma every three digits: `1,204`.
#[must_use]
pub fn count_text(value: f64) -> String {
    group_thousands(value)
}

/// One of two words by a count: `1 operation`, `12 operations`, with the count's separators.
#[must_use]
pub fn counted(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// The parts of an instant on the computer's clock: year, month (1 to 12), day, hours, minutes, seconds.
fn local_parts(milliseconds: f64, offset_minutes: f64) -> (i64, i64, i64, i64, i64, i64) {
    const DAY: i64 = 86_400_000;
    #[allow(clippy::cast_possible_truncation)]
    let shifted = (milliseconds + offset_minutes * 60_000.0).floor() as i64;
    let (days, in_day) = (shifted.div_euclid(DAY), shifted.rem_euclid(DAY));
    let (year, month, day) = civil_from_days(days);
    (year, month, day, in_day / 3_600_000, in_day / 60_000 % 60, in_day / 1000 % 60)
}

/// The time of the day of an instant, in the time zone `offset_minutes` east of UTC: `14:02:11`.
#[must_use]
pub fn clock_text(milliseconds: f64, offset_minutes: f64) -> String {
    let (_, _, _, hours, minutes, seconds) = local_parts(milliseconds, offset_minutes);
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

/// The date and time of an instant, in the time zone `offset_minutes` east of UTC: `17/11/2026, 14:02:11`.
#[must_use]
pub fn date_time_text(milliseconds: f64, offset_minutes: f64) -> String {
    let (year, month, day, ..) = local_parts(milliseconds, offset_minutes);
    format!("{day:02}/{month:02}/{year}, {}", clock_text(milliseconds, offset_minutes))
}

/// The date and time of an instant as the oplog window writes its start: `2026-11-12 08:14:02`.
#[must_use]
pub fn iso_day_time_text(milliseconds: f64, offset_minutes: f64) -> String {
    let (year, month, day, ..) = local_parts(milliseconds, offset_minutes);
    format!("{year}-{month:02}-{day:02} {}", clock_text(milliseconds, offset_minutes))
}

/// Whether two instants are on the same day, in the time zone `offset_minutes` east of UTC.
#[must_use]
pub fn is_same_day(one: f64, other: f64, offset_minutes: f64) -> bool {
    let (first_year, first_month, first_day, ..) = local_parts(one, offset_minutes);
    let (second_year, second_month, second_day, ..) = local_parts(other, offset_minutes);
    (first_year, first_month, first_day) == (second_year, second_month, second_day)
}

/// Whether a text holds another, whatever the case: how the filters of the page look.
#[must_use]
pub fn holds_without_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    mod monitor_stats {
        use super::*;

        #[test]
        #[allow(clippy::approx_constant)]
        fn writes_a_rate_under_10_with_one_decimal_and_from_10_whole() {
            assert_eq!(rate_text(3.14), "3.1");
            assert_eq!(rate_text(41.2), "41");
        }

        #[test]
        fn writes_1_572_864_bytes_as_1_5_mb_12_582_912_as_12_mb_and_840_as_840_b() {
            assert_eq!(size_text(1_572_864.0), "1.5 MB");
            assert_eq!(size_text(12_582_912.0), "12 MB");
            assert_eq!(size_text(840.0), "840 B");
        }
    }

    #[test]
    fn rounds_as_javascript_does() {
        assert_eq!(js_to_fixed(0.25, 1), "0.3");
        assert_eq!(js_to_fixed(0.35, 1), "0.3");
        assert_eq!(js_to_fixed(9.95, 1), "9.9");
        assert_eq!(js_to_fixed(9.96, 1), "10.0");
        assert_eq!(js_to_fixed(-1.25, 1), "-1.3");
        assert!((js_round(2.5) - 3.0).abs() < f64::EPSILON);
        assert!((js_round(-2.5) + 2.0).abs() < f64::EPSILON);
    }

    #[test]
    fn writes_spans_and_running_times() {
        assert_eq!(span_text(45.9), "45 s");
        assert_eq!(span_text(200.0), "3m 20s");
        assert_eq!(span_text(3600.0), "1h 0m");
        assert_eq!(span_text(273_600.0), "3d 4h");
        assert_eq!(running_text(850_000.0), "850 ms");
        assert_eq!(running_text(12_400_000.0), "12.4 s");
    }

    #[test]
    fn writes_times_in_the_given_time_zone() {
        let now = 1_794_924_000_000.0;
        assert_eq!(clock_text(now, 60.0), "15:00:00");
        assert_eq!(date_time_text(now, 0.0), "17/11/2026, 14:00:00");
        assert_eq!(iso_day_time_text(now, -900.0), "2026-11-16 23:00:00");
        assert!(!is_same_day(now, now + 36_000_000.0, 0.0));
    }
}
