//! Ported from `src/features/key/parse-duration.ts`
//! Feature: key.parse-duration. Reads the duration typed in **Set expiry** and in **New key** as a whole number of
//! seconds.

use super::text::duration;
use crate::js_like::{is_whole_number_text, number_of_text};
use datardo_shared::json::serialize_js_number;
use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};

/// A duration read: a whole number of seconds, 1 or more; or the error to show under the field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Duration {
    /// A whole number of seconds.
    Seconds {
        /// The seconds.
        #[serde(serialize_with = "serialize_js_number")]
        seconds: f64,
    },
    /// The error to show.
    Error {
        /// Its message.
        message: String,
    },
}

fn error() -> Duration {
    Duration::Error { message: duration::ERROR.to_owned() }
}

/// The seconds of a unit: `s`, `m` or `min`, `h`, `d`, `w`.
fn unit_seconds(unit: &str) -> f64 {
    match unit {
        "s" => 1.0,
        "m" | "min" => 60.0,
        "h" => 3600.0,
        "d" => 86_400.0,
        "w" => 604_800.0,
        _ => 0.0,
    }
}

/// `Number.isSafeInteger`.
fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}

fn checked(total: f64) -> Duration {
    if total >= 1.0 && is_safe_integer(total) { Duration::Seconds { seconds: total } } else { error() }
}

/// The parts of a text made only of a whole number and a unit, again and again: `1h30m`; `None` when it is not.
fn parts_of(compact: &str) -> Option<Vec<(&str, &str)>> {
    let mut parts = Vec::new();
    let mut rest = compact;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let (number, after) = rest.split_at(digits);
        let unit_length = if after.starts_with("min") {
            3
        } else if after.starts_with(['s', 'm', 'h', 'd', 'w']) {
            1
        } else {
            return None;
        };
        let (unit, next) = after.split_at(unit_length);
        parts.push((number, unit));
        rest = next;
    }
    (!parts.is_empty()).then_some(parts)
}

/// Feature: key.parse-duration — a whole number alone is seconds; otherwise parts of a whole number and a unit (`s`,
/// `m` or `min`, `h`, `d`, `w`), added. Spaces are ignored, letters read in either case; anything else is the error.
#[must_use]
pub fn seconds(typed: &str) -> Duration {
    let compact: String = typed.chars().filter(|character| !is_js_space(*character)).collect::<String>().to_lowercase();
    if is_whole_number_text(&compact, false) {
        return checked(number_of_text(&compact));
    }
    let Some(parts) = parts_of(&compact) else {
        return error();
    };
    let total = parts.into_iter().map(|(number, unit)| number_of_text(number) * unit_seconds(unit)).sum();
    checked(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod key_parse_duration {
        use super::*;

        #[test]
        fn reads_as_seconds() {
            let cases = [
                ("90", 90.0),
                ("90s", 90.0),
                ("15m", 900.0),
                ("15 min", 900.0),
                ("2h", 7200.0),
                ("1h 30m", 5400.0),
                ("7d", 604_800.0),
                ("1w2d", 777_600.0),
                (" 2h ", 7200.0),
            ];
            for (typed, expected) in cases {
                assert_eq!(seconds(typed), Duration::Seconds { seconds: expected }, "{typed}");
            }
        }

        #[test]
        fn refuses() {
            for typed in ["0", "-5", "1.5h", "h", "soon", "", "0s"] {
                assert_eq!(seconds(typed), error(), "{typed}");
            }
            assert_eq!(
                serde_json::to_value(error()).unwrap_or_default(),
                serde_json::json!({ "kind": "error", "message": "Enter a duration, for example 90, 15m, 2h or 7d." })
            );
        }

        #[test]
        fn reads_2h_as_7_200() {
            assert_eq!(seconds("2H"), Duration::Seconds { seconds: 7200.0 });
            assert_eq!(
                serde_json::to_value(seconds("2H")).unwrap_or_default(),
                serde_json::json!({ "kind": "seconds", "seconds": 7200 })
            );
        }
    }
}
