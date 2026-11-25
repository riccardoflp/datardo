//! Ported from `src/features/gridfs/size-text.ts`
//! Feature: gridfs.size-text — a size in words: the bytes divided by 1,024 while they are 1,024 or more, up to four
//! times (`B`, `KB`, `MB`, `GB`, `TB`); a whole number in bytes and from 10 up, one decimal under 10 in the other
//! units. Ported from Mongoster's `size`.

use crate::tree::count::js_to_fixed;
use crate::tree::types::js_round;
use datardo_shared::text_units::js_number_text;

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// Feature: gridfs.size-text — `717 KB`, `1.5 KB`, `512 B`, `2.1 GB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    // `Math.max(0, NaN)` is `NaN`, which `f64::max` would make 0.
    let mut value = if bytes.is_nan() { bytes } else { bytes.max(0.0) };
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let shown = if unit == 0 || value >= 10.0 { js_number_text(js_round(value)) } else { js_to_fixed(value, 1) };
    format!("{shown} {}", UNITS.get(unit).unwrap_or(&"B"))
}

#[cfg(test)]
mod tests {
    mod gridfs_size_text {
        use super::super::*;

        #[test]
        fn writes_bytes_as_their_text() {
            let cases = [
                (0.0, "0 B"),
                (512.0, "512 B"),
                (1023.0, "1023 B"),
                (1024.0, "1.0 KB"),
                (1536.0, "1.5 KB"),
                (10_199.0, "10.0 KB"),
                (10_240.0, "10 KB"),
                (261_120.0, "255 KB"),
                (734_003.0, "717 KB"),
                (4_194_304.0, "4.0 MB"),
                (2_254_857_830.0, "2.1 GB"),
            ];
            for (bytes, shown) in cases {
                assert_eq!(size_text(bytes), shown, "{bytes}");
            }
        }
    }
}
