//! Ported from `src/features/console/output.ts`
//! Feature: console.output
//!
//! The list of what was run in a console since it was opened or cleared, the oldest at the top: each command at the
//! prompt it was typed at, with its secret arguments `***`, the time it was sent and the time its reply took; then
//! its reply as the lines of `console.reply`, its refusal or its notes. Each item has a context menu. The output keeps
//! the last 500 commands, shows the first 1,000 elements of an array and the first 10,000 characters of a line, and
//! follows the newest reply unless the user scrolled up.

use super::text;
use super::types::OutputEntry;
use datardo_shared::js::{js_number_text, math_round, to_fixed};
use datardo_shared::state::consoles::entries_with;
use datardo_shared::text_units::group_thousands;

pub use datardo_shared::state::consoles::OUTPUT_KEEPS;

/// A reply is kept up to 16 MB (Datardo's choice).
pub const REPLY_KEPT_BYTES: u64 = 16 * 1024 * 1024;

/// The output once an entry is added: the oldest dropped from the top beyond 500.
#[must_use]
pub fn entries_after(entries: Vec<OutputEntry>, entry: &OutputEntry) -> Vec<OutputEntry> {
    entries_with(entries, entry)
}

/// How long a reply took: `0.4 ms`, `12 ms`, `1.24 s`, `12.4 s`.
#[must_use]
pub fn duration_text(milliseconds: f64) -> String {
    if milliseconds < 1.0 {
        return format!("{} ms", to_fixed(milliseconds, 1));
    }
    if milliseconds < 1000.0 {
        return format!("{} ms", js_number_text(math_round(milliseconds)));
    }
    let seconds = milliseconds / 1000.0;
    format!("{} s", to_fixed(seconds, if seconds < 10.0 { 2 } else { 1 }))
}

/// A size in bytes as the output says it: `9 bytes`, `1.0 MB`.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024.0 {
        return format!("{} {}", group_thousands(bytes), if bytes == 1.0 { "byte" } else { "bytes" });
    }
    let mut size = bytes / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    format!("{} {}", to_fixed(size, 1), UNITS.get(unit).unwrap_or(&"GB"))
}

/// The note of a reply cut at 16 MB: *Cut at 16 MB of 512.0 MB.*
#[must_use]
pub fn cut_note(total_bytes: f64) -> String {
    text::output::cut_at("16 MB", &size_text(total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::copy_reply::{CopyVariant, copied_text};
    use crate::console::testing::bulk;
    use crate::console::types::Protocol;

    fn entry(id: u64, line: &str) -> OutputEntry {
        OutputEntry {
            id,
            prompt: "db0>".into(),
            line: line.into(),
            sent_at: 0.0,
            took_ms: Some(0.4),
            reply: None,
            protocol: Protocol::Resp3,
            refusal: None,
            failure: None,
            notes: vec![],
        }
    }

    mod console_output {
        use super::*;

        #[test]
        fn drops_the_first_command_at_the_501st() {
            let mut entries = vec![];
            for id in 1..=501 {
                entries = entries_after(entries, &entry(id, "PING"));
            }
            assert_eq!(entries.len(), 500);
            assert_eq!(entries[0].id, 2);
        }

        #[test]
        fn copy_reply_copies_the_whole_of_a_string_of_1_048_576() {
            let blob = OutputEntry { reply: Some(bulk(&"a".repeat(1_048_576))), ..entry(3, "GET blob") };
            assert_eq!(copied_text(&blob, CopyVariant::Reply, None).map(|text| text.len()), Some(1_048_576 + 2));
        }
    }

    #[test]
    fn writes_numbers_with_to_fixed_as_javascript_does() {
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(0.05, 1), "0.1");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(9.995, 2), "9.99");
        assert_eq!(to_fixed(99.96, 1), "100.0");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(0.0, 1), "0.0");
        assert_eq!(duration_text(12.0), "12 ms");
        assert_eq!(duration_text(1240.0), "1.24 s");
        assert_eq!(duration_text(12_400.0), "12.4 s");
        assert_eq!(size_text(9.0), "9 bytes");
        assert_eq!(size_text(1024.0 * 1024.0 * 512.0), "512.0 MB");
    }
}
