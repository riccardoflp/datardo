//! Ported from `src/features/mcp/output-limits.ts`
//! Feature: mcp.output-limits — what bounds every tool of the MCP server: how much text it returns (`MAX_OUTPUT`), how
//! long a query or a command may run (`MAX_TIME_MS`), where counts stop (`COUNT_CAP`), the largest `skip`
//! (`SKIP_MAX`), the messages of one batch (`MAX_BATCH`), and the tools' own bounds on items and values, so that a
//! result never floods the model's context and a tool never runs for long on the user's server.
//!
//! Lengths are counted as JavaScript counts them, in UTF-16 code units.

use datardo_shared::text_units::{group_thousands, js_slice};

/// Characters of output of every tool, with no exception.
pub const MAX_OUTPUT: usize = 60_000;

/// The `maxTimeMS` of every query and command the tools send to MongoDB, and how long a Redis tool waits.
pub const MAX_TIME_MS: u64 = 30_000;

/// Counts stop here unless `exact` is asked.
pub const COUNT_CAP: u64 = 100_000;

/// The largest `skip` of `find_documents`, so that a call cannot make the server walk a collection for nothing.
pub const SKIP_MAX: u64 = 1_000_000;

/// The messages of one JSON-RPC batch, each of which may run a command for [`MAX_TIME_MS`] (`mcp.server`).
pub const MAX_BATCH: usize = 20;

/// The characters `watch_changes`, `write_history` and `redis_scan_keys` keep for their head and foot.
pub const HEAD_AND_FOOT: usize = 2000;

/// Characters of a value in a change, an oplog entry or a Redis value before it is cut.
pub const LONGEST_VALUE: usize = 1500;

/// Characters of a distinct value, a running operation's command or a slow command before it is cut with `…`.
pub const LONGEST_LINE: usize = 300;

/// Field lines of `describe_collection`.
pub const MOST_FIELDS: usize = 400;

/// A bound of a tool, as `[default, lowest, highest]`.
pub type Bound = [u32; 3];

/// The tools' own bounds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bounds {
    /// Documents of `find_documents` and `aggregate`.
    pub documents: Bound,
    /// Values of `distinct_values`.
    pub distinct_values: Bound,
    /// Keys of `redis_scan_keys`.
    pub keys: Bound,
    /// Items of the other lists.
    pub items: Bound,
}

/// The tools' own bounds, as `[default, lowest, highest]`.
pub const BOUNDS: Bounds =
    Bounds { documents: [20, 1, 100], distinct_values: [50, 1, 500], keys: [100, 1, 1000], items: [20, 1, 100] };

/// `SCAN` asks for at most this many keys at a time *(Datardo's choice)*.
pub const SCAN_COUNT: u32 = 500;

/// `redis_scan_keys` sends `SCAN` at most this many times in a call *(Datardo's choice)*.
pub const SCAN_CALLS: u32 = 20;

/// Bytes of a string `redis_read_value` reads in one call *(Datardo's choice)*.
pub const STRING_PART: u32 = 4000;

/// The length of a text as JavaScript's `length` gives it: its UTF-16 code units.
pub(crate) fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The index, in UTF-16 code units, of the last `needle` at or before `from`, as JavaScript's
/// `lastIndexOf(needle, from)` finds a character of one unit; `None` for `-1`.
fn last_index_of(text: &str, needle: char, from: usize) -> Option<usize> {
    let mut units = 0;
    let mut found = None;
    for character in text.chars() {
        if units > from {
            break;
        }
        if character == needle {
            found = Some(units);
        }
        units += character.len_utf16();
    }
    found
}

/// The line that ends a text cut at [`MAX_OUTPUT`].
#[must_use]
pub fn truncation_line(max: usize) -> String {
    #[allow(clippy::cast_precision_loss)]
    let max = max as f64;
    format!("… (output truncated at {} characters)", group_thousands(max))
}

/// Feature: mcp.output-limits — the text, or its start cut at the last line break before `max` when that is past half
/// of it (otherwise at `max`), followed by a line that says it was cut. [`MAX_OUTPUT`] is the usual `max`.
#[must_use]
pub fn truncated(text: &str, max: usize) -> String {
    if js_length(text) <= max {
        return text.to_owned();
    }
    let cut = match last_index_of(text, '\n', max) {
        Some(line_break) if line_break * 2 > max => line_break,
        _ => max,
    };
    format!("{}\n{}", js_slice(text, cut), truncation_line(max))
}

/// A value of a change, an oplog entry or a key, cut at `most` characters ([`LONGEST_VALUE`] usually) with
/// `… (<n> more characters)`.
#[must_use]
pub fn clipped_value(text: &str, most: usize) -> String {
    let length = js_length(text);
    if length <= most {
        return text.to_owned();
    }
    #[allow(clippy::cast_precision_loss)]
    let more = (length - most) as f64;
    format!("{}… ({} more characters)", js_slice(text, most), group_thousands(more))
}

/// A line cut at `most` characters ([`LONGEST_LINE`] usually) with `…`: a distinct value, the command of an
/// operation, a slow command.
#[must_use]
pub fn clipped_line(text: &str, most: usize) -> String {
    if js_length(text) <= most { text.to_owned() } else { format!("{}…", js_slice(text, most)) }
}

/// The items that fit, whole, and how many were left out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FittedItems {
    /// The items that fit.
    pub shown: Vec<String>,
    /// How many were left out.
    pub left: usize,
}

/// The items, each one or more lines, that fit whole in `room` characters (usually `MAX_OUTPUT - HEAD_AND_FOOT`, once
/// [`HEAD_AND_FOOT`] characters are kept for the head and the foot); the others are left out whole and counted, so
/// that the next call can get them.
#[must_use]
pub fn fitted_items<T: AsRef<str>>(items: &[T], room: usize) -> FittedItems {
    let mut used = 0;
    let mut shown = 0;
    for item in items {
        let length = js_length(item.as_ref());
        if used + length + 1 > room {
            break;
        }
        used += length + 1;
        shown += 1;
    }
    FittedItems {
        shown: items.iter().take(shown).map(|item| item.as_ref().to_owned()).collect(),
        left: items.len() - shown,
    }
}

/// The room [`fitted_items`] usually has: [`MAX_OUTPUT`] less [`HEAD_AND_FOOT`].
pub const ITEMS_ROOM: usize = MAX_OUTPUT - HEAD_AND_FOOT;

/// `1,234 documents`, `1 document`: a count with its word, singular for one; the plural is `<word>s` when `None`.
#[must_use]
pub fn counted(count: f64, word: &str, plural: Option<&str>) -> String {
    #[allow(clippy::float_cmp)]
    let one = count == 1.0;
    let word = if one { word.to_owned() } else { plural.map_or_else(|| format!("{word}s"), str::to_owned) };
    format!("{} {word}", group_thousands(count))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    mod mcp_output_limits {
        use super::super::*;

        #[test]
        fn cuts_a_long_text_at_its_last_line_break_past_half_of_the_limit_and_says_so() {
            let text = format!("{}\n{}", "a".repeat(59_990), "b".repeat(10_009));
            assert_eq!(
                truncated(&text, MAX_OUTPUT),
                format!("{}\n… (output truncated at 60,000 characters)", "a".repeat(59_990))
            );
        }

        #[test]
        fn cuts_a_text_with_no_line_break_at_the_limit() {
            let text = "x".repeat(70_000);
            assert_eq!(
                truncated(&text, MAX_OUTPUT),
                format!("{}\n{}", "x".repeat(60_000), truncation_line(MAX_OUTPUT))
            );
        }

        #[test]
        fn keeps_a_text_that_fits() {
            assert_eq!(truncated("short", MAX_OUTPUT), "short");
        }

        #[test]
        fn cuts_a_value_of_2_000_characters_at_1_500_and_counts_the_rest() {
            assert_eq!(
                clipped_value(&"v".repeat(2000), LONGEST_VALUE),
                format!("{}… (500 more characters)", "v".repeat(1500))
            );
        }

        #[test]
        fn keeps_whole_items_within_the_room_left_by_the_head_and_the_foot_and_counts_the_others() {
            let items = vec!["i".repeat(999); 100];
            let fitted = fitted_items(&items, ITEMS_ROOM);
            assert_eq!(fitted.shown.len(), 58);
            assert_eq!(fitted.left, 42);
        }

        #[test]
        fn has_the_bounds_of_the_card() {
            assert_eq!([MAX_OUTPUT as u64, MAX_TIME_MS, COUNT_CAP], [60_000, 30_000, 100_000]);
            assert_eq!([SKIP_MAX, MAX_BATCH as u64], [1_000_000, 20]);
        }
    }

    #[test]
    fn counts_in_utf16_units_and_writes_counts_with_their_word() {
        assert_eq!(clipped_line("😀😀", 2), "😀…");
        assert_eq!(clipped_line("abc", 3), "abc");
        assert_eq!(counted(1.0, "document", None), "1 document");
        assert_eq!(counted(1234.0, "document", None), "1,234 documents");
        assert_eq!(counted(2.0, "index", Some("indexes")), "2 indexes");
        assert_eq!(truncated("aaaa\nbbbb", 6), "aaaa\n… (output truncated at 6 characters)");
        assert_eq!(truncated("aaa\nbbbbb", 6), "aaa\nbb\n… (output truncated at 6 characters)");
        assert_eq!(truncated("éé😀\nb", 3), "éé\n… (output truncated at 3 characters)");
    }
}
