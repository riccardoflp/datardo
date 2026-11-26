//! Ported from `src/features/pubsub/event-rows.ts`
//! Feature: pubsub.event-rows
//!
//! redis-oplog publishes each event on several channels: the collection's, one per namespace, and the document's. With
//! **Events of** on, the list shows the event once and keeps the channels it arrived on, each with its time. Two equal
//! events stay two rows: the second one's first message comes from a channel the first row already has.

use super::oplog_event::oplog_event;
use super::types::{EventRow, Message, MessageOrGap, OplogEvent, OplogLink, Row, messages_of};

/// A message joins the row of an event whose first message arrived less than this before it (Datardo's choice).
pub const JOIN_WITHIN_MS: f64 = 2000.0;

/// A message that just arrived, numbered, with what `pubsub.oplog-event` made of it.
#[derive(Clone, PartialEq, Debug)]
pub struct ArrivedMessage {
    /// The message.
    pub message: Message,
    /// The event it is, when it is one.
    pub event: Option<OplogEvent>,
}

/// When a row's first message arrived.
fn first_time(row: &Row) -> f64 {
    match row {
        Row::Message(message) => message.received_at,
        Row::Gap(gap) => gap.to,
        Row::Event(event) => event.messages.first().map_or(0.0, |first| first.received_at),
    }
}

fn joins(row: &Row, message: &Message, event: &OplogEvent) -> bool {
    let Row::Event(row) = row else {
        return false;
    };
    row.messages.first().is_some_and(|first| {
        row.event.collection == event.collection
            && first.message == message.message
            && !row.messages.iter().any(|each| each.channel == message.channel)
    })
}

/// The place of the newest row the message joins (rule 2), or none when it is a row of its own. The rows are in the
/// order they arrived, so the search stops at the first row older than [`JOIN_WITHIN_MS`].
#[must_use]
pub fn joined_row(rows: &[Row], arrived: &ArrivedMessage) -> Option<usize> {
    let event = arrived.event.as_ref()?;
    for (index, row) in rows.iter().enumerate().rev() {
        if arrived.message.received_at - first_time(row) >= JOIN_WITHIN_MS {
            return None;
        }
        if joins(row, &arrived.message, event) {
            return Some(index);
        }
    }
    None
}

/// The row a message is on its own: an event with one channel, or the message.
#[must_use]
pub fn row_of(arrived: &ArrivedMessage) -> Row {
    match &arrived.event {
        None => Row::Message(arrived.message.clone()),
        Some(event) => Row::Event(EventRow {
            number: arrived.message.number,
            event: event.clone(),
            messages: vec![arrived.message.clone()],
        }),
    }
}

/// The row with one more message: the row keeps its place, its number and its time.
#[must_use]
pub fn with_message(row: &EventRow, message: Message) -> EventRow {
    let mut messages = row.messages.clone();
    messages.push(message);
    EventRow { messages, ..row.clone() }
}

/// Adds a message to the rows in place, joining the row of its event when it is one.
pub(crate) fn add_message(rows: &mut Vec<Row>, arrived: ArrivedMessage) {
    if let Some(index) = joined_row(rows, &arrived)
        && let Some(Row::Event(row)) = rows.get_mut(index)
    {
        row.messages.push(arrived.message);
        return;
    }
    rows.push(row_of(&arrived));
}

/// Feature: pubsub.event-rows — the rows after a message arrived.
#[must_use]
pub fn rows_after(rows: &[Row], arrived: &ArrivedMessage) -> Vec<Row> {
    let mut after = rows.to_vec();
    add_message(&mut after, arrived.clone());
    after
}

/// The rows built again from the messages they hold (rule 5): with no link, every message is its own row again, in
/// the order they arrived; with a link, the events are made rows by the rules above.
#[must_use]
pub fn rebuilt_rows(rows: &[Row], link: Option<&OplogLink>) -> Vec<Row> {
    let messages = messages_of(rows);
    let Some(link) = link else {
        return messages.into_iter().map(MessageOrGap::into_row).collect();
    };
    let mut built: Vec<Row> = Vec::new();
    for message in messages {
        match message {
            MessageOrGap::Gap(gap) => built.push(Row::Gap(gap)),
            MessageOrGap::Message(message) => {
                let event = oplog_event(message.channel.as_slice(), message.message.as_slice(), link);
                add_message(&mut built, ArrivedMessage { message, event });
            }
        }
    }
    built
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::testing::{NOW, app_link, arrived_at};
    use crate::pubsub::types::Arrived;

    const ABC: &str = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
    const XYZ: &str = r#"{"e":"u","d":{"_id":"xyz"},"f":["qty"]}"#;

    fn at(channel: &str, message: &str, received_at: f64) -> Arrived {
        arrived_at(channel, message.as_bytes(), received_at, None)
    }

    /// The three messages of one update of `"abc"` of `orders`, from `at`, 1 ms apart.
    fn three_of(from: f64, message: &str, id: &str) -> Vec<Arrived> {
        vec![
            at("app:orders", message, from),
            at("app:tenant1::orders", message, from + 1.0),
            at(&format!("app:orders::{id}"), message, from + 2.0),
        ]
    }

    /// The rows of the messages, each made a row by rows_after in the order they arrive.
    fn rows_of(messages: &[Arrived]) -> Vec<Row> {
        let mut rows: Vec<Row> = vec![];
        for (index, each) in messages.iter().enumerate() {
            if let Arrived::Message(each) = each {
                let message = Message {
                    number: index as u64 + 1,
                    received_at: each.received_at,
                    channel: each.channel.clone(),
                    pattern: each.pattern.clone(),
                    message: each.message.clone(),
                };
                let event = oplog_event(message.channel.as_slice(), message.message.as_slice(), &app_link());
                rows = rows_after(&rows, &ArrivedMessage { message, event });
            }
        }
        rows
    }

    fn channel_counts(rows: &[Row]) -> Vec<usize> {
        rows.iter().map(|row| if let Row::Event(event) = row { event.messages.len() } else { 1 }).collect()
    }

    mod pubsub_event_rows {
        use super::*;

        #[test]
        fn makes_the_three_messages_of_one_event_one_row_with_3_channels() {
            assert_eq!(channel_counts(&rows_of(&three_of(NOW, ABC, "abc"))), vec![3]);
        }

        #[test]
        fn makes_the_same_update_made_twice_500_ms_apart_2_rows_of_3_channels() {
            let messages = [three_of(NOW, ABC, "abc"), three_of(NOW + 500.0, ABC, "abc")].concat();
            assert_eq!(channel_counts(&rows_of(&messages)), vec![3, 3]);
        }

        #[test]
        fn makes_app_orders_of_two_equal_events_then_app_orders_abc_twice_2_rows_of_2_channels() {
            let messages = [
                at("app:orders", ABC, NOW),
                at("app:orders", ABC, NOW + 1.0),
                at("app:orders::abc", ABC, NOW + 2.0),
                at("app:orders::abc", ABC, NOW + 3.0),
            ];
            assert_eq!(channel_counts(&rows_of(&messages)), vec![2, 2]);
        }

        #[test]
        fn makes_app_orders_then_app_orders_abc_3_seconds_later_2_rows_of_1_channel() {
            let messages = [at("app:orders", ABC, NOW), at("app:orders::abc", ABC, NOW + 3000.0)];
            assert_eq!(channel_counts(&rows_of(&messages)), vec![1, 1]);
        }

        #[test]
        fn keeps_a_message_hello_on_app_news_between_the_first_and_the_second_a_row_of_its_own() {
            let three = three_of(NOW, ABC, "abc");
            let messages = [three[0].clone(), at("app:news", "hello", NOW), three[1].clone(), three[2].clone()];
            let rows = rows_of(&messages);
            assert_eq!(rows.iter().map(|row| matches!(row, Row::Event(_))).collect::<Vec<_>>(), vec![true, false]);
            assert_eq!(channel_counts(&rows), vec![3, 1]);
        }

        #[test]
        fn makes_the_events_of_abc_and_of_xyz_their_messages_interleaved_one_row_per_document() {
            let one = three_of(NOW, ABC, "abc");
            let other = three_of(NOW, XYZ, "xyz");
            let interleaved: Vec<Arrived> =
                one.iter().zip(&other).flat_map(|(first, second)| [first.clone(), second.clone()]).collect();
            let rows = rows_of(&interleaved);
            assert_eq!(channel_counts(&rows), vec![3, 3]);
            assert_eq!(
                rows.iter()
                    .map(|row| if let Row::Event(event) = row { event.event.document.clone() } else { String::new() })
                    .collect::<Vec<_>>(),
                vec!["\"abc\"", "\"xyz\""]
            );
        }

        // `lists in the inspector island, for a row with 3 channels, …` tests `pubsub.inspect`, which is not ported.

        #[test]
        fn never_makes_more_rows_than_messages_and_puts_every_message_in_exactly_one_row() {
            let channels = ["app:orders", "app:tenant1::orders", "app:orders::abc", "app:news", "app:orders::xyz"];
            let messages: Vec<Arrived> = (0..200)
                .map(|index| {
                    at(
                        channels[(index * 7) % channels.len()],
                        if index % 3 == 0 { XYZ } else { ABC },
                        NOW + (index * 97) as f64,
                    )
                })
                .collect();
            let rows = rows_of(&messages);
            assert!(rows.len() <= messages.len());
            assert_eq!(
                messages_of(&rows).iter().map(MessageOrGap::number).collect::<Vec<_>>(),
                (1..=200).collect::<Vec<u64>>()
            );
        }

        #[test]
        fn shows_every_message_as_its_own_row_again_with_events_of_off_in_the_order_they_arrived_and_builds_them_again_on()
         {
            let messages = [three_of(NOW, ABC, "abc"), vec![at("app:news", "hello", NOW + 10.0)]].concat();
            let off = rebuilt_rows(&rows_of(&messages), None);
            assert_eq!(
                off.iter().map(|row| (matches!(row, Row::Message(_)), row.number())).collect::<Vec<_>>(),
                vec![(true, 1), (true, 2), (true, 3), (true, 4)]
            );
            assert_eq!(channel_counts(&rebuilt_rows(&off, Some(&app_link()))), vec![3, 1]);
        }
    }
}
