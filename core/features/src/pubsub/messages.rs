//! Ported from `src/features/pubsub/messages.ts`
//! Feature: pubsub.messages
//!
//! The list of the messages the page received, the newest at the top, each with the time it arrived, its channel and
//! what it says on one line (`value.format`). With **Events of** on, one row per event (`pubsub.event-rows`), with its
//! operation, its collection, its document and its fields. The table draws only the rows on screen: `range` says which
//! of the rows shown are wanted, counted from the top.

use super::copy::command_word;
use super::filter::{counts_text, is_filtering, message_count, shown_messages};
use super::reconnect::gap_text;
use super::subscriptions::MenuEntry;
use super::text;
use super::types::{
    EventRow, Message, PubSubPage, Row, hex_of, line_text, local_time, name_text, operation_text, text_of,
};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The table adds what arrived at most this many times a second (Datardo's choice).
pub const ADDITIONS_PER_SECOND: u32 = 10;

/// A screen reader is told of new messages at most this often, in milliseconds (Datardo's choice).
pub const ANNOUNCE_EVERY_MS: f64 = 5000.0;

/// The kind of a row.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum RowKind {
    Message,
    Gap,
    Event,
}

/// One row of the table.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct MessageRowView {
    /// Its number.
    pub number: u64,
    /// Its kind.
    pub kind: RowKind,
    /// The text of each column; a message among events, and a gap, span the columns after **Time**.
    pub cells: Vec<String>,
    /// Whether it spans the columns after **Time**.
    pub spans: bool,
    /// *through the pattern orders:\**, for a message that arrived through a pattern.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// A click shows the row in the inspector island.
    pub open: MenuEntry,
    /// Its context menu.
    pub menu: Vec<MenuEntry>,
}

/// The bar of the selection.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SelectionBar {
    /// *3 selected*
    pub text: String,
    /// **Copy**
    pub copy: MenuEntry,
    /// **Export…**
    pub export: MenuEntry,
    /// **Clear selection**
    pub clear: String,
}

/// What the table shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct MessagesView {
    /// The titles of the columns.
    pub columns: Vec<String>,
    /// The rows of `range`, the newest first.
    pub rows: Vec<MessageRowView>,
    /// How many rows the filter shows, for the scroll bar.
    pub shown: usize,
    /// The counts.
    pub counts: String,
    /// *The list keeps the last 10,000 messages: …*
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dropped: Option<String>,
    /// What the table shows with no row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The bar of the selection, with a row selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<SelectionBar>,
}

/// The rows wanted, from the top.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Range {
    /// The first.
    pub start: usize,
    /// How many.
    pub count: usize,
}

/// What the table is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct MessagesInput<'a> {
    /// The page.
    pub page: &'a PubSubPage,
    /// The time.
    pub now: f64,
    /// The tooltip of **Publish again…** on a read-only connection.
    pub read_only: Option<String>,
    /// The rows wanted, from the top; all of them when absent.
    pub range: Option<Range>,
}

/// The time a row arrived: `14:05:09.123`, with the date for another day than today, `11-16 14:05:09.123`.
#[must_use]
pub fn time_text(milliseconds: f64, now: f64, offset_minutes: i64) -> String {
    let time = local_time(milliseconds, offset_minutes);
    let today = local_time(now, offset_minutes);
    let clock = format!("{}:{}:{}.{}", time.hours, time.minutes, time.seconds, time.milliseconds);
    let same_day = time.year == today.year && time.month == today.month && time.day == today.day;
    if same_day { clock } else { format!("{}-{} {clock}", time.month, time.day) }
}

/// The words of a screen reader's announcement of new rows: *12 new messages*.
#[must_use]
pub fn announce_text(rows: usize) -> String {
    text::messages::announce(rows as f64)
}

/// The button at the top of a table scrolled down: **12 new**.
#[must_use]
pub fn new_rows_text(rows: usize) -> String {
    text::messages::new_rows(rows as f64)
}

fn copy_entry(label: &str, variant: &str, number: u64) -> MenuEntry {
    MenuEntry::starts(
        label,
        "pubsub.copy",
        Some("pubsub.copy@row-menu"),
        Some(json!({ "variant": variant, "rows": [number] })),
    )
}

/// The arguments of **Publish again…**: the channel, and the message as text, or in hexadecimal when it is not.
#[must_use]
pub fn publish_args(message: &Message) -> Json {
    let channel = name_text(message.channel.as_slice());
    match text_of(message.message.as_slice()) {
        None => json!({ "channel": channel, "messageHex": hex_of(message.message.as_slice()) }),
        Some(decoded) => json!({ "channel": channel, "message": decoded }),
    }
}

fn menu_of(row: &Row, message: Option<&Message>, read_only: Option<&String>) -> Vec<MenuEntry> {
    let number = row.number();
    let Some(message) = message else {
        return vec![copy_entry(text::copy::MESSAGE, "message", number), copy_entry(text::copy::JSON, "json", number)];
    };
    let mut menu = vec![
        copy_entry(text::copy::MESSAGE, "message", number),
        copy_entry(text::copy::CHANNEL, "channel", number),
        copy_entry(text::copy::JSON, "json", number),
        copy_entry(text::copy::COMMAND, "command", number),
        MenuEntry {
            disabled: read_only.cloned(),
            ..MenuEntry::starts(
                text::messages::PUBLISH_AGAIN,
                "pubsub.publish",
                Some("pubsub.publish@row-menu"),
                Some(publish_args(message)),
            )
        },
    ];
    if message.pattern.is_some() {
        menu.push(MenuEntry::starts(
            text::messages::SUBSCRIBE_TO,
            "pubsub.subscribe",
            None,
            Some(json!({ "names": command_word(message.channel.as_slice()), "kind": "channel" })),
        ));
    }
    menu
}

fn event_cells(row: &EventRow) -> Vec<String> {
    vec![
        operation_text(row.event.operation).to_owned(),
        row.event.collection.clone(),
        row.event.document.clone(),
        row.event.fields.as_deref().unwrap_or_default().join(", "),
    ]
}

fn cells_of(row: &Row, input: &MessagesInput<'_>, events: bool) -> (Vec<String>, bool) {
    let offset = input.page.fields.offset_minutes;
    let time = |at: f64| time_text(at, input.now, offset);
    match row {
        Row::Gap(gap) => (vec![time(gap.from), gap_text(gap, offset)], true),
        Row::Event(event) => {
            let mut cells = vec![time(event.messages.first().map_or(0.0, |first| first.received_at))];
            cells.extend(event_cells(event));
            (cells, false)
        }
        Row::Message(message) => (
            vec![
                time(message.received_at),
                name_text(message.channel.as_slice()),
                line_text(message.message.as_slice()),
            ],
            events,
        ),
    }
}

fn row_view(row: &Row, input: &MessagesInput<'_>, events: bool) -> MessageRowView {
    let (message, kind) = match row {
        Row::Event(event) => (event.messages.first(), RowKind::Event),
        Row::Message(message) => (Some(message), RowKind::Message),
        Row::Gap(_) => (None, RowKind::Gap),
    };
    let pattern = match row {
        Row::Message(message) => message.pattern.as_ref(),
        _ => None,
    };
    let (cells, spans) = cells_of(row, input, events);
    MessageRowView {
        number: row.number(),
        kind,
        cells,
        spans,
        tooltip: pattern.map(|pattern| text::messages::through_pattern(&name_text(pattern.as_slice()))),
        selected: input.page.fields.selected.contains(&row.number()),
        open: MenuEntry::starts(
            "",
            "pubsub.inspect",
            Some("pubsub.inspect@table"),
            Some(json!({ "row": row.number() })),
        ),
        menu: menu_of(row, message, input.read_only.as_ref()),
    }
}

fn empty_text(page: &PubSubPage, listed: usize) -> String {
    if listed > 0 {
        return text::messages::NO_MATCH.to_owned();
    }
    if page.fields.subscriptions.is_empty() { text::messages::NOT_SUBSCRIBED } else { text::messages::LISTENING }
        .to_owned()
}

fn selection_of(page: &PubSubPage) -> SelectionBar {
    SelectionBar {
        text: text::messages::selected(page.fields.selected.len() as f64),
        copy: MenuEntry::starts(
            text::copy::COPY,
            "pubsub.copy",
            Some("pubsub.copy@selection-bar"),
            Some(json!({ "variant": "message" })),
        ),
        export: MenuEntry::starts(text::show::EXPORT, "pubsub.export", Some("pubsub.export@selection-bar"), None),
        clear: text::messages::CLEAR_SELECTION.to_owned(),
    }
}

/// Feature: pubsub.messages — what the table of messages shows.
#[must_use]
pub fn view(input: &MessagesInput<'_>) -> MessagesView {
    let page = input.page;
    let events = page.kept.link.is_some();
    let mut shown = shown_messages(&page.kept.listed, &page.fields.filter);
    shown.reverse();
    let range = input.range.unwrap_or(Range { start: 0, count: shown.len() });
    let columns: Vec<String> = if events {
        vec![
            text::messages::TIME,
            text::messages::OPERATION,
            text::messages::COLLECTION,
            text::messages::DOCUMENT,
            text::messages::FIELDS,
        ]
    } else {
        vec![text::messages::TIME, text::messages::CHANNEL, text::messages::MESSAGE]
    }
    .into_iter()
    .map(str::to_owned)
    .collect();
    MessagesView {
        columns,
        rows: shown.iter().skip(range.start).take(range.count).map(|row| row_view(row, input, events)).collect(),
        shown: shown.len(),
        counts: counts_text(message_count(&shown), message_count(&page.kept.listed), is_filtering(&page.fields.filter)),
        dropped: (page.kept.dropped != 0).then(|| text::messages::dropped(page.kept.dropped as f64)),
        empty: shown.is_empty().then(|| empty_text(page, page.kept.listed.len())),
        selection: (!page.fields.selected.is_empty()).then(|| selection_of(page)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::keep::{kept_with_link, messages_after};
    use crate::pubsub::testing::{NOW, app_link, arrived, arrived_at, kept_with, page_of};
    use crate::pubsub::types::{Kept, MessageFilter};

    fn with_kept(kept: Kept) -> PubSubPage {
        let mut page = page_of();
        page.kept = kept;
        page
    }

    fn of(page: &PubSubPage) -> MessagesView {
        view(&MessagesInput { page, now: NOW, read_only: None, range: None })
    }

    mod pubsub_messages {
        use super::*;

        #[test]
        fn adds_a_row_at_the_top_for_publish_orders_hello_with_the_time_orders_and_hello() {
            let page =
                with_kept(kept_with(&[arrived_at("orders", b"first", NOW - 1000.0, None), arrived("orders", "hello")]));
            assert_eq!(of(&page).rows[0].cells, vec!["18:20:00.000", "orders", "hello"]);
        }

        #[test]
        fn shows_a_b_as_it_is_and_the_3_bytes_00_ff_41_in_hexadecimal() {
            let page = with_kept(kept_with(&[
                arrived("orders", r#"{"a":"b"}"#),
                arrived_at("orders", &[0, 255, 65], NOW, None),
            ]));
            assert_eq!(
                of(&page).rows.iter().map(|row| row.cells[2].clone()).collect::<Vec<_>>(),
                vec!["00 ff 41", r#"{"a":"b"}"#]
            );
        }

        #[test]
        fn shows_200_of_5_000_characters_and_and_the_inspector_the_whole_message() {
            // The inspector island's part of this test is `pubsub.inspect`'s, which is not ported.
            let long = "x".repeat(5000);
            let mut page = with_kept(kept_with(&[arrived("orders", &long)]));
            page.fields.inspected = Some(1);
            assert_eq!(of(&page).rows[0].cells[2], format!("{}…", "x".repeat(200)));
        }

        #[test]
        fn lists_two_rows_for_one_message_through_orders_1_and_orders_one_with_the_tooltip_through_the_pattern_orders()
        {
            let page =
                with_kept(kept_with(&[arrived("orders:1", "x"), arrived_at("orders:1", b"x", NOW, Some("orders:*"))]));
            assert_eq!(
                of(&page).rows.iter().map(|row| row.tooltip.clone()).collect::<Vec<_>>(),
                vec![Some("through the pattern orders:*".to_owned()), None]
            );
        }

        #[test]
        fn shows_the_date_for_a_message_of_another_day() {
            let page = with_kept(kept_with(&[arrived_at("orders", b"x", NOW - 86_400_000.0, None)]));
            assert_eq!(of(&page).rows[0].cells[0], "11-16 18:20:00.000");
        }

        #[test]
        fn draws_only_the_rows_of_the_range_and_says_12_new_and_12_new_messages() {
            let all: Vec<_> = (0..50).map(|index| arrived("orders", &index.to_string())).collect();
            let page = with_kept(kept_with(&all));
            let shown = view(&MessagesInput {
                page: &page,
                now: NOW,
                read_only: None,
                range: Some(Range { start: 10, count: 5 }),
            });
            assert_eq!((shown.rows.len(), shown.shown, shown.rows[0].cells[2].as_str()), (5, 50, "39"));
            assert_eq!(
                (new_rows_text(12), announce_text(12), ANNOUNCE_EVERY_MS),
                ("12 new".to_owned(), "12 new messages".to_owned(), 5000.0)
            );
        }

        #[test]
        fn shows_37_rows_with_a_filter_that_matches_37_so_that_ctrl_a_selects_37() {
            let all: Vec<_> =
                (0..100).map(|index| arrived("orders", if index < 37 { "paid" } else { "new" })).collect();
            let mut page = with_kept(kept_with(&all));
            page.fields.filter = MessageFilter { text: "paid".into(), subscription: None };
            let shown = of(&page);
            assert_eq!((shown.shown, shown.counts.as_str()), (37, "37 of 100 messages"));
        }

        #[test]
        fn shows_the_columns_of_events_with_events_of_on_and_puts_back_time_channel_message_with_off() {
            let event = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
            let kept =
                messages_after(&kept_with_link(&kept_with(&[]), Some(&app_link())), &[arrived("app:orders", event)]);
            let shown = of(&with_kept(kept.clone()));
            assert_eq!(shown.columns, vec!["Time", "Operation", "Collection", "Document", "Fields"]);
            assert_eq!(shown.rows[0].cells, vec!["18:20:00.000", "update", "orders", "\"abc\"", "qty"]);
            let off = of(&with_kept(kept_with_link(&kept, None)));
            assert_eq!(off.columns, vec!["Time", "Channel", "Message"]);
            assert_eq!(off.rows[0].cells[1..], ["app:orders".to_owned(), event.to_owned()]);
        }

        #[test]
        fn offers_subscribe_to_this_channel_for_a_message_that_came_through_a_pattern_and_the_selection_bar() {
            let mut page = with_kept(kept_with(&[arrived_at("orders:1", b"x", NOW, Some("orders:*"))]));
            page.fields.selected = vec![1];
            let shown = of(&page);
            assert!(shown.rows[0].menu.iter().any(|each| each.label == "Subscribe to this channel"));
            let selection = shown.selection.unwrap();
            assert_eq!(selection.text, "1 selected");
            assert_eq!(selection.export.element.as_deref(), Some("pubsub.export@selection-bar"));
        }
    }
}
