//! Ported from `src/features/console/output.ts`
//! Feature: console.output
//!
//! The list of what was run in a console since it was opened or cleared, the oldest at the top: each command at the
//! prompt it was typed at, with its secret arguments `***`, the time it was sent and the time its reply took; then
//! its reply as the lines of `console.reply`, its refusal or its notes. Each item has a context menu. The output keeps
//! the last 500 commands, shows the first 1,000 elements of an array and the first 10,000 characters of a line, and
//! follows the newest reply unless the user scrolled up.

use super::parse_line::{ReadLine, arguments_or_none, command_arguments};
use super::reply::{ReplyLine, reply_lines};
use super::secret_arguments::holds_secret;
use super::text;
use super::types::{ConsoleState, OutputEntry, Reply};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::state::consoles::entries_with;
use datardo_shared::text_units::{group_thousands, js_number_text, js_slice};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use datardo_shared::state::consoles::OUTPUT_KEEPS;

/// An array, a map or a set shows its first 1,000 elements, then **Show 1,000 more** (Datardo's choice).
pub const ELEMENTS_SHOWN: usize = 1000;

/// A line longer than 10,000 characters shows its first 10,000, then `…` and **Show all** (Datardo's choice).
pub const CHARACTERS_SHOWN: usize = 10_000;

/// A reply is kept up to 16 MB (Datardo's choice).
pub const REPLY_KEPT_BYTES: u64 = 16 * 1024 * 1024;

/// The output once an entry is added: the oldest dropped from the top beyond 500.
#[must_use]
pub fn entries_after(entries: Vec<OutputEntry>, entry: &OutputEntry) -> Vec<OutputEntry> {
    entries_with(entries, entry)
}

/// A number as JavaScript's `toFixed(digits)` writes it: rounded half away from zero on the exact value of the
/// double, `NaN` and numbers of 1e21 or more as `String` writes them.
#[must_use]
pub fn js_to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    // The exact digits of the double, far enough past the last one kept that no rounding of Rust's can reach it.
    let exact = format!("{:.*}", digits + 30, value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let (kept, rest) = fraction.split_at(digits.min(fraction.len()));
    let mut number: Vec<u8> = whole.bytes().chain(kept.bytes()).collect();
    if rest.as_bytes().first().is_some_and(|first| *first >= b'5') {
        let mut index = number.len();
        loop {
            if index == 0 {
                number.insert(0, b'1');
                break;
            }
            index -= 1;
            if let Some(digit) = number.get_mut(index) {
                if *digit == b'9' {
                    *digit = b'0';
                } else {
                    *digit += 1;
                    break;
                }
            }
        }
    }
    let text = String::from_utf8_lossy(&number).into_owned();
    let point = text.len() - digits;
    let (whole, fraction) = text.split_at(point);
    let sign = if value < 0.0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") }
}

/// How long a reply took: `0.4 ms`, `12 ms`, `1.24 s`, `12.4 s`.
#[must_use]
pub fn duration_text(milliseconds: f64) -> String {
    if milliseconds < 1.0 {
        return format!("{} ms", js_to_fixed(milliseconds, 1));
    }
    if milliseconds < 1000.0 {
        return format!("{} ms", js_number_text(js_round(milliseconds)));
    }
    let seconds = milliseconds / 1000.0;
    format!("{} s", js_to_fixed(seconds, if seconds < 10.0 { 2 } else { 1 }))
}

/// `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The time of day a command was sent, `14:05:09`, in the time zone `offset_minutes` east of UTC.
#[must_use]
pub fn clock_text(milliseconds: f64, offset_minutes: f64) -> String {
    let seconds_of_day = ((milliseconds + offset_minutes * 60_000.0) / 1000.0).floor() % 86_400.0;
    let day = if seconds_of_day < 0.0 { seconds_of_day + 86_400.0 } else { seconds_of_day };
    [(day / 3600.0).floor(), ((day % 3600.0) / 60.0).floor(), day % 60.0]
        .iter()
        .map(|part| format!("{:0>2}", js_number_text(*part)))
        .collect::<Vec<_>>()
        .join(":")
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
    format!("{} {}", js_to_fixed(size, 1), UNITS.get(unit).unwrap_or(&"GB"))
}

/// The note of a reply cut at 16 MB: *Cut at 16 MB of 512.0 MB.*
#[must_use]
pub fn cut_note(total_bytes: f64) -> String {
    text::output::cut_at("16 MB", &size_text(total_bytes))
}

/// An entry of a context menu: the feature it starts, where, and with what.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MenuEntry {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
    /// Its element.
    pub element: String,
    /// The arguments, texts and numbers.
    pub args: JsonObject,
}

/// **Show 1,000 more** and *1,000 of 12,500*.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct More {
    /// **Show 1,000 more**.
    pub label: String,
    /// *1,000 of 12,500*.
    pub shown_of: String,
}

/// **Show all** and the size of the longest string cut.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShowAll {
    /// **Show all**.
    pub label: String,
    /// The size: `1.0 MB`.
    pub size: String,
}

/// **Open Pub/Sub** under a refusal.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OpenPubSub {
    /// Its label.
    pub label: String,
    /// The feature it starts.
    pub feature: String,
}

/// A refusal under its command.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRefusal {
    /// The message.
    pub message: String,
    /// **Open Pub/Sub**, when the refusal offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_pub_sub: Option<OpenPubSub>,
}

/// One command of the output with what came of it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputItem {
    /// The entry's number.
    pub id: u64,
    /// The prompt it was typed at.
    pub prompt: String,
    /// The line.
    pub line: String,
    /// When it was sent: `14:05:09`.
    pub sent_at: String,
    /// How long its reply took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<String>,
    /// The reply's lines as drawn; a line longer than 10,000 characters is cut, with `…` at its end.
    pub lines: Vec<ReplyLine>,
    /// **Show 1,000 more** and *1,000 of 12,500*, when the reply has more elements than shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<More>,
    /// **Show all** and the size of the longest string cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_all: Option<ShowAll>,
    /// The refusal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<ItemRefusal>,
    /// What went wrong before a reply could arrive, in the error color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The notes.
    pub notes: Vec<String>,
    /// The context menu.
    pub menu: Vec<MenuEntry>,
}

/// What the output shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OutputView {
    /// Its label.
    pub label: String,
    /// *Type a Redis command and press Enter. …*, with nothing run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The items.
    pub items: Vec<OutputItem>,
    /// **Newest**, while the user has scrolled up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest: Option<String>,
}

/// What the output is drawn from: the console, the time zone, and what the user asked to see more of.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputInput {
    /// The console.
    pub console: ConsoleState,
    /// The time zone, in minutes east of UTC.
    pub offset_minutes: f64,
    /// By entry: how many elements are shown, when **Show 1,000 more** was pressed.
    pub shown: BTreeMap<u64, usize>,
    /// The entries whose **Show all** was pressed.
    pub whole: Vec<u64>,
    /// Whether the user scrolled up.
    pub scrolled_up: bool,
}

fn element_count(reply: &Reply) -> usize {
    match reply {
        Reply::Array { items } | Reply::Set { items } | Reply::Push { items } => items.len(),
        Reply::Map { entries } => entries.len(),
        _ => 0,
    }
}

/// The reply with its first `count` elements.
fn first_elements(reply: &Reply, count: usize) -> Reply {
    let first = |items: &[Reply]| items.iter().take(count).cloned().collect();
    match reply {
        Reply::Array { items } => Reply::Array { items: first(items) },
        Reply::Set { items } => Reply::Set { items: first(items) },
        Reply::Push { items } => Reply::Push { items: first(items) },
        Reply::Map { entries } => Reply::Map { entries: entries.iter().take(count).cloned().collect() },
        _ => reply.clone(),
    }
}

/// The lines cut at 10,000 characters, and the size of the longest string of a line cut.
fn cut_lines(lines: Vec<ReplyLine>) -> (Vec<ReplyLine>, Option<usize>) {
    let mut longest: Option<usize> = None;
    let cut = lines
        .into_iter()
        .map(|line| {
            if line.text.encode_utf16().count() <= CHARACTERS_SHOWN {
                return line;
            }
            let size = line.strings.iter().map(|each| each.0.len()).max().unwrap_or(0);
            longest = Some(longest.unwrap_or(0).max(size));
            ReplyLine { text: format!("{}…", js_slice(&line.text, CHARACTERS_SHOWN)), ..line }
        })
        .collect();
    (cut, longest)
}

fn menu_entry(label: &str, feature: &str, element: &str, args: &[(&str, Json)]) -> MenuEntry {
    MenuEntry {
        label: label.to_owned(),
        feature: feature.to_owned(),
        element: element.to_owned(),
        args: args.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect(),
    }
}

#[allow(clippy::cast_precision_loss)]
fn number(value: u64) -> Json {
    js_number(value as f64)
}

fn menu_of(entry: &OutputEntry) -> Vec<MenuEntry> {
    if entry.line.is_empty() {
        return vec![];
    }
    let copy = |label: &str, variant: &str| {
        menu_entry(
            label,
            "console.copy-reply",
            "console.copy-reply@item-menu",
            &[("variant", Json::from(variant)), ("entry", number(entry.id))],
        )
    };
    let mut menu = vec![copy(text::output::COPY_REPLY, "reply"), copy(text::output::COPY_COMMAND, "command")];
    if let ReadLine::Arguments { arguments, .. } = command_arguments(&entry.line)
        && !holds_secret(&arguments)
    {
        menu.push(menu_entry(
            text::output::RUN_AGAIN,
            "console.run",
            "console.run@item-menu",
            &[("line", Json::from(entry.line.as_str()))],
        ));
    }
    menu
}

/// **Copy value**, offered when the menu was opened on a string of a reply: the line and the string of that line.
#[must_use]
pub fn copy_value_entry(entry: u64, line: u64, string: u64) -> MenuEntry {
    menu_entry(
        text::output::COPY_VALUE,
        "console.copy-reply",
        "console.copy-reply@item-menu",
        &[
            ("variant", Json::from("value")),
            ("entry", number(entry)),
            ("line", number(line)),
            ("string", number(string)),
        ],
    )
}

/// The lines, **Show 1,000 more** and **Show all** of an entry.
struct ReplyPart {
    lines: Vec<ReplyLine>,
    more: Option<More>,
    show_all: Option<ShowAll>,
}

#[allow(clippy::cast_precision_loss)]
fn reply_part(entry: &OutputEntry, input: &OutputInput) -> ReplyPart {
    let Some(reply) = &entry.reply else {
        return ReplyPart { lines: vec![], more: None, show_all: None };
    };
    let total = element_count(reply);
    let shown = total.min(input.shown.get(&entry.id).copied().unwrap_or(ELEMENTS_SHOWN));
    let all = reply_lines(&first_elements(reply, shown), &arguments_or_none(&entry.line), entry.protocol);
    let (lines, longest) = if input.whole.contains(&entry.id) { (all, None) } else { cut_lines(all) };
    ReplyPart {
        lines,
        more: (shown < total).then(|| More {
            label: text::output::show_more(ELEMENTS_SHOWN.min(total - shown) as f64),
            shown_of: text::output::shown_of(shown as f64, total as f64),
        }),
        show_all: longest
            .map(|longest| ShowAll { label: text::output::SHOW_ALL.to_owned(), size: size_text(longest as f64) }),
    }
}

fn item_of(entry: &OutputEntry, input: &OutputInput) -> OutputItem {
    let part = reply_part(entry, input);
    OutputItem {
        id: entry.id,
        prompt: entry.prompt.clone(),
        line: entry.line.clone(),
        sent_at: clock_text(entry.sent_at, input.offset_minutes),
        took: entry.took_ms.map(duration_text),
        lines: part.lines,
        more: part.more,
        show_all: part.show_all,
        refusal: entry.refusal.as_ref().map(|refusal| ItemRefusal {
            message: refusal.message.clone(),
            open_pub_sub: refusal.offers_pub_sub.then(|| OpenPubSub {
                label: text::classify::OPEN_PUB_SUB.to_owned(),
                feature: "pubsub.show".to_owned(),
            }),
        }),
        failure: entry.failure.clone(),
        notes: entry.notes.clone(),
        menu: menu_of(entry),
    }
}

/// Feature: console.output — what the output shows.
#[must_use]
pub fn view(input: &OutputInput) -> OutputView {
    let items: Vec<OutputItem> = input.console.entries.iter().map(|entry| item_of(entry, input)).collect();
    OutputView {
        label: text::output::LABEL.to_owned(),
        empty: items.is_empty().then(|| text::show::EMPTY.to_owned()),
        items,
        newest: input.scrolled_up.then(|| text::output::NEWEST.to_owned()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::copy_reply::{CopyVariant, copied_text};
    use crate::console::testing::{bulk, cache_local, console_on};
    use crate::console::types::Protocol;
    use datardo_shared::state::consoles::EntryRefusal;

    pub(crate) fn entry(id: u64, line: &str) -> OutputEntry {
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

    fn input(console: ConsoleState) -> OutputInput {
        OutputInput { console, offset_minutes: 0.0, shown: BTreeMap::new(), whole: vec![], scrolled_up: false }
    }

    fn with_entries(entries: Vec<OutputEntry>) -> ConsoleState {
        ConsoleState { entries, ..console_on(&cache_local()) }
    }

    /// `Date.UTC(2026, 10, 19, 14, 5, 9)`.
    const TWO_PM: f64 = 1_795_097_109_000.0;

    mod console_output {
        use super::*;

        #[test]
        fn ends_with_the_line_db0_get_greeting_its_time_and_hello_world_after_get_greeting() {
            let console = with_entries(vec![OutputEntry {
                sent_at: TWO_PM,
                reply: Some(bulk("hello world")),
                ..entry(1, "GET greeting")
            }]);
            let shown = view(&input(console));
            let item = shown.items.last().expect("an item");
            assert_eq!(
                (item.prompt.as_str(), item.line.as_str(), item.sent_at.as_str(), item.took.as_deref()),
                ("db0>", "GET greeting", "14:05:09", Some("0.4 ms"))
            );
            assert_eq!(item.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["\"hello world\""]);
            assert_eq!(clock_text(TWO_PM, 60.0), "15:05:09");
            assert_eq!(duration_text(1240.0), "1.24 s");
        }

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
        fn shows_1_000_elements_of_12_500_and_show_1_000_more_then_2_000() {
            let items = (0..12_500).map(|index| bulk(&index.to_string())).collect();
            let console = with_entries(vec![OutputEntry {
                reply: Some(Reply::Array { items }),
                ..entry(7, "LRANGE queue 0 -1")
            }]);
            let first = &view(&input(console.clone())).items[0];
            assert_eq!(first.lines.len(), 1000);
            assert_eq!(first.more, Some(More { label: "Show 1,000 more".into(), shown_of: "1,000 of 12,500".into() }));
            let second = &view(&OutputInput { shown: BTreeMap::from([(7, 2000)]), ..input(console) }).items[0];
            assert_eq!(second.lines.len(), 2000);
        }

        #[test]
        fn shows_10_000_characters_of_a_string_of_1_048_576_and_show_all_and_copy_reply_copies_all_of_it() {
            let blob = OutputEntry { reply: Some(bulk(&"a".repeat(1_048_576))), ..entry(3, "GET blob") };
            let shown = &view(&input(with_entries(vec![blob.clone()]))).items[0];
            assert_eq!(shown.lines[0].text.encode_utf16().count(), 10_001);
            assert!(shown.lines[0].text.ends_with('…'));
            assert_eq!(shown.show_all, Some(ShowAll { label: "Show all".into(), size: "1.0 MB".into() }));
            let whole = &view(&OutputInput { whole: vec![3], ..input(with_entries(vec![blob.clone()])) }).items[0];
            assert_eq!(whole.show_all, None);
            assert_eq!(copied_text(&blob, CopyVariant::Reply, None).map(|text| text.len()), Some(1_048_576 + 2));
            assert_eq!(size_text(9.0), "9 bytes");
        }

        #[test]
        fn shows_newest_while_the_output_is_scrolled_up() {
            let console = console_on(&cache_local());
            assert_eq!(
                view(&OutputInput { scrolled_up: true, ..input(console.clone()) }).newest.as_deref(),
                Some("Newest")
            );
            assert_eq!(view(&input(console)).newest, None);
        }

        #[test]
        fn shows_a_refused_command_as_its_line_and_the_message_nothing_else() {
            let refused = OutputEntry {
                took_ms: None,
                refusal: Some(EntryRefusal {
                    code: "console.run/subscribe".into(),
                    message: "SUBSCRIBE…".into(),
                    offers_pub_sub: true,
                }),
                ..entry(4, "SUBSCRIBE orders")
            };
            let item = &view(&input(with_entries(vec![refused]))).items[0];
            assert!(item.lines.is_empty());
            assert_eq!(item.took, None);
            assert_eq!(
                serde_json::to_value(&item.refusal).ok(),
                Some(serde_json::json!({
                    "message": "SUBSCRIBE…",
                    "openPubSub": { "label": "Open Pub/Sub", "feature": "pubsub.show" },
                }))
            );
        }

        #[test]
        fn offers_copy_reply_copy_command_and_run_again_in_the_menu_of_an_item_never_run_again_with_a_secret() {
            let get = OutputEntry { reply: Some(bulk("x")), ..entry(1, "GET a") };
            let item = &view(&input(with_entries(vec![get]))).items[0];
            assert_eq!(
                item.menu.iter().map(|each| each.element.as_str()).collect::<Vec<_>>(),
                ["console.copy-reply@item-menu", "console.copy-reply@item-menu", "console.run@item-menu"]
            );
            let auth = &view(&input(with_entries(vec![entry(2, "AUTH app ***")]))).items[0];
            assert_eq!(
                auth.menu.iter().map(|each| each.label.as_str()).collect::<Vec<_>>(),
                ["Copy reply", "Copy command"]
            );
        }

        #[test]
        fn says_what_to_type_with_nothing_run() {
            assert_eq!(
                view(&input(console_on(&cache_local()))).empty.as_deref(),
                Some("Type a Redis command and press Enter. Up and Down go through the commands you ran before.")
            );
        }
    }

    #[test]
    fn writes_numbers_with_to_fixed_as_javascript_does() {
        assert_eq!(js_to_fixed(0.25, 1), "0.3");
        assert_eq!(js_to_fixed(0.05, 1), "0.1");
        assert_eq!(js_to_fixed(1.005, 2), "1.00");
        assert_eq!(js_to_fixed(9.995, 2), "9.99");
        assert_eq!(js_to_fixed(99.96, 1), "100.0");
        assert_eq!(js_to_fixed(-0.04, 1), "-0.0");
        assert_eq!(js_to_fixed(0.0, 1), "0.0");
        assert_eq!(duration_text(12.0), "12 ms");
        assert_eq!(duration_text(12_400.0), "12.4 s");
        assert_eq!(size_text(1024.0 * 1024.0 * 512.0), "512.0 MB");
    }
}
