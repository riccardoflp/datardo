//! Ported from `src/features/pubsub/filter.ts`
//! Feature: pubsub.filter
//!
//! Shows only the rows whose channel or message holds every word typed, without case, and, with a subscription chosen
//! by **Show only its messages**, only those that arrived through it. What is received and kept does not change: the
//! filter applies to the messages that arrive later too, and to those a pause holds when they are resumed. A row that
//! marks a gap stays shown, since the messages it warns of may be the very ones looked for.

use super::types::{
    EventRow, Message, MessageFilter, NamedSubscription, Row, is_through, messages_text, name_text, operation_text,
    searched_text,
};
use datardo_shared::text_units::{group_thousands, is_js_space, js_trim};

/// No filter: every row is shown.
#[must_use]
pub fn no_filter() -> MessageFilter {
    MessageFilter { text: String::new(), subscription: None }
}

/// Whether a filter is on: a word typed, or a subscription chosen.
#[must_use]
pub fn is_filtering(filter: &MessageFilter) -> bool {
    !js_trim(&filter.text).is_empty() || filter.subscription.is_some()
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase().split(is_js_space).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn arrived_through(message: &Message, subscription: Option<&NamedSubscription>) -> bool {
    subscription.is_none_or(|subscription| is_through(message, subscription))
}

/// What the words are looked for in: the channel and the message as `value.format` gives it (rules 1 and 2).
fn message_texts(message: &Message) -> Vec<String> {
    vec![name_text(message.channel.as_slice()), searched_text(message.message.as_slice())]
}

/// For an event, also its operation, its collection, its document and its fields (rule 3).
fn event_texts(row: &EventRow) -> Vec<String> {
    let mut texts: Vec<String> = row.messages.iter().map(|each| name_text(each.channel.as_slice())).collect();
    texts.extend(row.messages.first().map(|first| searched_text(first.message.as_slice())));
    texts.push(operation_text(row.event.operation).to_owned());
    texts.push(row.event.collection.clone());
    texts.push(row.event.document.clone());
    texts.extend(row.event.fields.iter().flatten().cloned());
    texts
}

fn holds_every(texts: &[String], words: &[String]) -> bool {
    let lower: Vec<String> = texts.iter().map(|each| each.to_lowercase()).collect();
    words.iter().all(|word| lower.iter().any(|each| each.contains(word.as_str())))
}

fn is_shown(row: &Row, words: &[String], subscription: Option<&NamedSubscription>) -> bool {
    match row {
        Row::Gap(_) => true,
        Row::Message(message) => arrived_through(message, subscription) && holds_every(&message_texts(message), words),
        Row::Event(event) => {
            event.messages.iter().any(|each| arrived_through(each, subscription))
                && holds_every(&event_texts(event), words)
        }
    }
}

/// Feature: pubsub.filter — the rows shown, in the same order.
#[must_use]
pub fn shown_messages(messages: &[Row], filter: &MessageFilter) -> Vec<Row> {
    if !is_filtering(filter) {
        return messages.to_vec();
    }
    let words = words_of(&filter.text);
    messages.iter().filter(|row| is_shown(row, &words, filter.subscription.as_ref())).cloned().collect()
}

/// How many rows are messages or events, not gaps.
#[must_use]
pub fn message_count(rows: &[Row]) -> usize {
    rows.iter().filter(|row| !matches!(row, Row::Gap(_))).count()
}

/// The line of the counts (rule 6): *37 of 1,204 messages* while a filter is on, *1,204 messages* without.
#[must_use]
pub fn counts_text(shown: usize, all: usize, filtering: bool) -> String {
    if filtering { format!("{} of {}", group_thousands(shown as f64), messages_text(all)) } else { messages_text(all) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::keep::{messages_after, resumed_kept};
    use crate::pubsub::messages::{MessagesInput, view as messages};
    use crate::pubsub::testing::{NOW, arrived, arrived_at, bytes, kept_with, page_of};
    use crate::pubsub::types::{Kept, OplogLink, SubscriptionKind};

    fn three() -> Kept {
        kept_with(&[
            arrived("orders", r#"{"status":"paid"}"#),
            arrived("orders", r#"{"status":"new"}"#),
            arrived("invoices", "PAID 42"),
        ])
    }

    fn text(typed: &str) -> MessageFilter {
        MessageFilter { text: typed.to_owned(), subscription: None }
    }

    fn only(kind: SubscriptionKind, name: &str) -> MessageFilter {
        MessageFilter { text: String::new(), subscription: Some(NamedSubscription { kind, name: bytes(name) }) }
    }

    fn shown(filter: &MessageFilter, from: &[Row]) -> Vec<u64> {
        shown_messages(from, filter).iter().map(Row::number).collect()
    }

    mod pubsub_filter {
        use super::*;

        #[test]
        fn with_the_filter_j_shows_the_rows_j() {
            let rows = three().listed;
            for (typed, expected) in [
                ("", vec![1, 2, 3]),
                ("paid", vec![1, 3]),
                ("orders paid", vec![1]),
                ("ORDERS", vec![1, 2]),
                ("refund", vec![]),
            ] {
                assert_eq!(shown(&text(typed), &rows), expected, "{typed}");
            }
        }

        #[test]
        fn shows_the_list_with_no_message_matches_the_filter_when_nothing_matches() {
            let mut page = page_of();
            page.kept = three();
            page.fields.filter = text("refund");
            let view = messages(&MessagesInput { page: &page, now: NOW, read_only: None, range: None });
            assert_eq!(view.empty.as_deref(), Some("No message matches the filter."));
        }

        #[test]
        fn shows_only_the_messages_of_the_subscription_chosen_invoices_gives_the_third() {
            assert_eq!(shown(&only(SubscriptionKind::Channel, "invoices"), &three().listed), vec![3]);
        }

        #[test]
        fn tells_a_message_of_a_channel_from_one_of_a_pattern_when_a_subscription_is_chosen() {
            let both =
                kept_with(&[arrived("orders:1", "x"), arrived_at("orders:1", b"x", NOW, Some("orders:*"))]).listed;
            assert_eq!(shown(&only(SubscriptionKind::Pattern, "orders:*"), &both), vec![2]);
            assert_eq!(shown(&only(SubscriptionKind::Channel, "orders:1"), &both), vec![1]);
        }

        #[test]
        fn keeps_a_message_that_does_not_match_and_shows_it_when_the_filter_is_emptied() {
            let filter = text("paid");
            let kept = messages_after(
                &kept_with(&[arrived("orders", r#"{"status":"paid"}"#)]),
                &[arrived("orders", r#"{"status":"new"}"#)],
            );
            assert_eq!(kept.listed.len(), 2);
            assert_eq!(shown(&filter, &kept.listed), vec![1]);
            assert_eq!(shown(&text(""), &kept.listed), vec![1, 2]);
        }

        #[test]
        fn applies_to_the_messages_a_pause_held_once_they_are_resumed() {
            let paused = Kept { paused: true, ..kept_with(&[arrived("orders", "paid")]) };
            let resumed =
                resumed_kept(&messages_after(&paused, &[arrived("orders", "new"), arrived("orders", "paid too")]));
            assert_eq!(shown(&text("paid"), &resumed.listed), vec![1, 3]);
        }

        #[test]
        fn finds_a_message_of_the_bytes_00_ff_41_by_the_filter_00ff() {
            let binary =
                kept_with(&[arrived_at("orders", &[0x00, 0xff, 0x41], NOW, None), arrived("orders", "text")]).listed;
            assert_eq!(shown(&text("00ff"), &binary), vec![1]);
            assert_eq!(shown(&text("00FF41"), &binary), vec![1]);
        }

        #[test]
        fn looks_for_the_words_in_the_operation_the_collection_the_document_and_the_fields_of_an_event() {
            let event = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
            let linked_kept =
                Kept { link: Some(OplogLink { prefix: "app:".into(), namespaces: vec![] }), ..kept_with(&[]) };
            let linked =
                messages_after(&linked_kept, &[arrived("app:orders", event), arrived("app:news", "hello")]).listed;
            assert_eq!(shown(&text("update qty"), &linked), vec![1]);
            assert_eq!(shown(&text("\"abc\""), &linked), vec![1]);
            assert_eq!(shown(&text("hello"), &linked), vec![2]);
        }

        #[test]
        fn says_37_of_1_204_messages_while_a_filter_is_on_and_1_204_messages_without() {
            assert_eq!(counts_text(37, 1204, true), "37 of 1,204 messages");
            assert_eq!(counts_text(1204, 1204, false), "1,204 messages");
        }
    }
}
