//! Ported from `src/features/mcp/tool/units.ts`
//! Durations and sizes as the tools write them for the model: `59 m 12 s`, `12 d 3 h`, `1.2 KB`.

pub use crate::connection::overview::size_text;
use datardo_shared::js::js_number_text;

const UNITS: [(f64, &str); 4] = [(86_400.0, "d"), (3600.0, "h"), (60.0, "m"), (1.0, "s")];

/// A duration in seconds with its two largest units: `59 m 12 s`, `12 d 3 h`, `2 h`, `3 s`; `0 s` for none.
#[must_use]
pub fn short_duration(seconds: f64) -> String {
    let mut left = seconds.floor().max(0.0);
    let mut parts: Vec<String> = vec![];
    for (size, unit) in UNITS {
        let count = (left / size).floor();
        left -= count * size;
        if count > 0.0 || !parts.is_empty() {
            parts.push(if count > 0.0 { format!("{} {unit}", js_number_text(count)) } else { String::new() });
        }
    }
    let shown: Vec<&str> = parts.iter().take(2).map(String::as_str).filter(|part| !part.is_empty()).collect();
    if shown.is_empty() { "0 s".to_owned() } else { shown.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_two_largest_units() {
        assert_eq!(short_duration(3552.0), "59 m 12 s");
        assert_eq!(short_duration(12.0 * 86_400.0 + 3.0 * 3600.0 + 5.0), "12 d 3 h");
        assert_eq!(short_duration(7200.0), "2 h");
        assert_eq!(short_duration(3.9), "3 s");
        assert_eq!(short_duration(-5.0), "0 s");
        assert_eq!(short_duration(f64::NAN), "0 s");
    }
}
