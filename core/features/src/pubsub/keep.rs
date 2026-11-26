//! Ported from `src/features/pubsub/keep.ts`
//! Feature: pubsub.keep
//!
//! Adds the messages that arrive to the list, holds them while the list is paused, and drops the oldest beyond the
//! limit. Each message gets a number, counted from 1 since the tab was opened, so that two equal messages stay two. The
//! rules are those of Mongoster's Watch tab (`src/webview/watch.ts › add`), with a limit of 10,000 in place of 1,000.
//! With **Events of** on, the limit counts the rows of `pubsub.event-rows`, each of which may hold several messages.

use super::event_rows::{ArrivedMessage, add_message, rebuilt_rows};
use super::oplog_event::oplog_event;
use super::types::{Arrived, Gap, Kept, Message, OplogLink, Row};

/// The list and the held messages together keep at most this many rows (Datardo's choice).
pub const KEPT_MOST: usize = 10_000;

/// The list of a page just opened.
#[must_use]
pub fn empty_kept() -> Kept {
    Kept { listed: vec![], held: vec![], paused: false, dropped: 0, next: 1, link: None }
}

/// Adds a row to the rows in place, joining the row of its event when it is one (`pubsub.event-rows`).
fn add_to(rows: &mut Vec<Row>, arrived: &Arrived, number: u64, link: Option<&OplogLink>) {
    match arrived {
        Arrived::Gap { from, to } => rows.push(Row::Gap(Gap { number, from: *from, to: *to })),
        Arrived::Message(arrival) => {
            let message = Message {
                number,
                received_at: arrival.received_at,
                channel: arrival.channel.clone(),
                pattern: arrival.pattern.clone(),
                message: arrival.message.clone(),
            };
            match link {
                None => rows.push(Row::Message(message)),
                Some(link) => {
                    let event = oplog_event(message.channel.as_slice(), message.message.as_slice(), link);
                    add_message(rows, ArrivedMessage { message, event });
                }
            }
        }
    }
}

/// The rows beyond the limit dropped, the oldest first, from `listed` first (rule 4).
fn limited(mut kept: Kept, most: usize) -> Kept {
    let all = kept.listed.len() + kept.held.len();
    if all <= most {
        return kept;
    }
    let over = all - most;
    let from_listed = over.min(kept.listed.len());
    kept.listed.drain(..from_listed);
    let from_held = (over - from_listed).min(kept.held.len());
    kept.held.drain(..from_held);
    kept.dropped += over as u64;
    kept
}

/// Feature: pubsub.keep — the list after the messages that arrived, in the order the server sent them, with at most
/// [`KEPT_MOST`] rows.
#[must_use]
pub fn messages_after(state: &Kept, arrived: &[Arrived]) -> Kept {
    messages_after_up_to(state, arrived, KEPT_MOST)
}

/// Feature: pubsub.keep — the list after the messages that arrived, with at most `most` rows.
#[must_use]
pub fn messages_after_up_to(state: &Kept, arrived: &[Arrived], most: usize) -> Kept {
    let mut rows = if state.paused { state.held.clone() } else { state.listed.clone() };
    let mut next = state.next;
    for each in arrived {
        add_to(&mut rows, each, next, state.link.as_ref());
        next += 1;
    }
    let after = if state.paused {
        Kept { held: rows, next, ..state.clone() }
    } else {
        Kept { listed: rows, next, ..state.clone() }
    };
    limited(after, most)
}

/// The list paused: what arrives is held, and the list stands still.
#[must_use]
pub fn paused_kept(state: &Kept) -> Kept {
    Kept { paused: true, ..state.clone() }
}

/// The list resumed: the held messages join it, in the order they arrived (rule 3).
#[must_use]
pub fn resumed_kept(state: &Kept) -> Kept {
    let mut listed = state.listed.clone();
    listed.extend(state.held.iter().cloned());
    Kept { listed, held: vec![], paused: false, ..state.clone() }
}

/// The list cleared: nothing listed or held, nothing dropped; the numbering goes on (rule 5).
#[must_use]
pub fn cleared_kept(state: &Kept) -> Kept {
    Kept { listed: vec![], held: vec![], dropped: 0, ..state.clone() }
}

/// The list with **Events of** set to a link, or turned off: its rows built again (`pubsub.event-rows`, rule 5), with
/// at most [`KEPT_MOST`] rows.
#[must_use]
pub fn kept_with_link(state: &Kept, link: Option<&OplogLink>) -> Kept {
    kept_with_link_up_to(state, link, KEPT_MOST)
}

/// The list with **Events of** set to a link, or turned off, with at most `most` rows.
#[must_use]
pub fn kept_with_link_up_to(state: &Kept, link: Option<&OplogLink>, most: usize) -> Kept {
    let relinked = Kept {
        listed: rebuilt_rows(&state.listed, link),
        held: rebuilt_rows(&state.held, link),
        link: link.cloned(),
        ..state.clone()
    };
    limited(relinked, most)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::copy;
    use crate::pubsub::export::{ExportFormat, exported_text};
    use crate::pubsub::messages::{MessagesInput, Range, view as messages};
    use crate::pubsub::testing::{
        NOW, OFFSET, app_link, arrived, arrived_at, cache_local, kept_with, page_of, plan_of, pubsub_context,
        pubsub_state, subscribed_page,
    };
    use crate::pubsub::types::PubSubPage;
    use datardo_shared::state::pubsub::{PubSubEvent, kept_after, kept_change, rows_change};
    use datardo_shared::state::{AppEvent, reduce};
    use serde_json::json;

    fn numbers(rows: &[Row]) -> Vec<u64> {
        rows.iter().map(Row::number).collect()
    }

    fn up_to(count: usize) -> Vec<Arrived> {
        (0..count)
            .map(|index| arrived_at("orders", format!("m{}", index + 1).as_bytes(), NOW + index as f64, None))
            .collect()
    }

    /// The list with these numbers listed and held, as the examples write it, and the next number after them.
    fn kept_of(listed: &[u64], held: &[u64], paused: bool) -> Kept {
        let most = listed.iter().chain(held).copied().max().unwrap_or(0);
        let all = messages_after_up_to(&empty_kept(), &up_to(most as usize), 100);
        Kept {
            listed: all.listed.iter().filter(|row| listed.contains(&row.number())).cloned().collect(),
            held: all.listed.iter().filter(|row| held.contains(&row.number())).cloned().collect(),
            paused,
            ..all
        }
    }

    fn one() -> Arrived {
        arrived("orders", "x")
    }

    mod pubsub_keep {
        use super::*;

        #[test]
        fn lists_the_message_that_arrives_when_not_paused_listed_1_2_and_3_arrives_gives_listed_1_2_3() {
            let after = messages_after_up_to(&kept_of(&[1, 2], &[], false), &[one()], 3);
            assert_eq!(numbers(&after.listed), vec![1, 2, 3]);
            assert_eq!(after.dropped, 0);
        }

        #[test]
        fn drops_the_oldest_beyond_the_limit_listed_1_2_3_and_4_arrives_gives_listed_2_3_4_and_dropped_1() {
            let after = messages_after_up_to(&kept_of(&[1, 2, 3], &[], false), &[one()], 3);
            assert_eq!(numbers(&after.listed), vec![2, 3, 4]);
            assert_eq!(after.dropped, 1);
        }

        #[test]
        fn holds_what_arrives_while_paused_listed_1_2_and_3_arrives_gives_listed_1_2_and_held_3() {
            let after = messages_after_up_to(&kept_of(&[1, 2], &[], true), &[one()], 3);
            assert_eq!(numbers(&after.listed), vec![1, 2]);
            assert_eq!(numbers(&after.held), vec![3]);
        }

        #[test]
        fn drops_from_the_list_first_listed_1_2_held_3_and_4_arrives_gives_listed_2_held_3_4_dropped_1() {
            let after = messages_after_up_to(&kept_of(&[1, 2], &[3], true), &[one()], 3);
            assert_eq!(numbers(&after.listed), vec![2]);
            assert_eq!(numbers(&after.held), vec![3, 4]);
            assert_eq!(after.dropped, 1);
        }

        #[test]
        fn moves_the_held_messages_to_the_list_when_resumed_listed_2_held_3_4_gives_listed_2_3_4() {
            let after = resumed_kept(&kept_of(&[2], &[3, 4], true));
            assert_eq!(numbers(&after.listed), vec![2, 3, 4]);
            assert_eq!(after.held, vec![]);
            assert!(!after.paused);
        }

        #[test]
        fn drops_from_the_held_messages_when_the_list_is_empty_held_3_4_5_and_6_arrives_gives_held_4_5_6() {
            let before = Kept { dropped: 2, ..kept_of(&[], &[3, 4, 5], true) };
            let after = messages_after_up_to(&before, &[one()], 3);
            assert_eq!(numbers(&after.held), vec![4, 5, 6]);
            assert_eq!(after.dropped, 3);
        }

        #[test]
        fn numbers_each_message_from_1_with_the_time_it_was_received_so_that_two_equal_messages_stay_two() {
            let after = messages_after(
                &empty_kept(),
                &[arrived_at("orders", b"same", NOW, None), arrived_at("orders", b"same", NOW + 5.0, None)],
            );
            let seen: Vec<(u64, f64)> = after
                .listed
                .iter()
                .map(|row| match row {
                    Row::Message(message) => (message.number, message.received_at),
                    other => panic!("{other:?}"),
                })
                .collect();
            assert_eq!(seen, vec![(1, NOW), (2, NOW + 5.0)]);
        }

        #[test]
        fn drops_the_oldest_with_the_10_001st_message_and_the_line_under_the_table_says_so() {
            let full = messages_after(&empty_kept(), &up_to(KEPT_MOST));
            assert_eq!(full.dropped, 0);
            let after = messages_after(&full, &[one()]);
            assert_eq!(after.listed.len(), 10_000);
            assert_eq!(after.listed[0].number(), 2);
            let mut page = page_of();
            page.kept = after;
            let view = messages(&MessagesInput {
                page: &page,
                now: NOW,
                read_only: None,
                range: Some(Range { start: 0, count: 1 }),
            });
            assert_eq!(
                view.dropped.as_deref(),
                Some("The list keeps the last 10,000 messages: 1 older one was dropped.")
            );
        }

        #[test]
        fn puts_a_message_that_was_dropped_in_no_export_and_in_no_copy() {
            let after = messages_after_up_to(&kept_of(&[1, 2, 3], &[], false), &[arrived("orders", "newest")], 3);
            let exported = exported_text(&after.listed, ExportFormat::Jsonl, OFFSET).unwrap();
            assert!(!exported.contains("\"m1\""));
            assert!(exported.contains("\"newest\""));
            let mut page = page_of();
            page.kept = after;
            page.fields.selected = vec![1];
            let state = pubsub_state(vec![page]);
            let answers = datardo_shared::feature::first_answers(json!({ "variant": "message", "rows": [1] }));
            let copied = plan_of(copy::plan(&pubsub_context("pubsub.copy", state, &cache_local()), &answers));
            assert!(copied.steps.is_empty());
        }

        #[test]
        fn empties_the_list_and_the_held_messages_on_clear_sets_dropped_to_0_and_goes_on_numbering() {
            let cleared = cleared_kept(&Kept { dropped: 4, ..kept_of(&[1, 2], &[3], true) });
            assert_eq!((cleared.listed.len(), cleared.held.len(), cleared.dropped, cleared.paused), (0, 0, 0, true));
            assert_eq!(messages_after(&cleared, &[one()]).held[0].number(), 4);
        }

        #[test]
        fn counts_rows_of_events_for_the_limit_with_events_of_on() {
            let event = r#"{"e":"u","d":{"_id":"abc"},"f":["qty"]}"#;
            let linked = Kept { link: Some(app_link()), ..empty_kept() };
            let after = messages_after_up_to(
                &linked,
                &[
                    arrived("app:orders", event),
                    arrived("app:tenant1::orders", event),
                    arrived("app:orders::abc", event),
                ],
                2,
            );
            assert_eq!(after.listed.len(), 1);
            assert_eq!(after.dropped, 0);
            assert!(paused_kept(&after).paused);
        }

        #[test]
        fn builds_the_rows_again_when_events_of_is_turned_on_or_off() {
            let event = r#"{"e":"i","d":{"_id":"abc"}}"#;
            let plain =
                messages_after(&empty_kept(), &[arrived("app:orders", event), arrived("app:orders::abc", event)]);
            assert_eq!(plain.listed.len(), 2);
            let linked = kept_with_link(&plain, Some(&app_link()));
            assert_eq!(linked.listed.len(), 1);
            assert_eq!(linked.link, Some(app_link()));
            let off = kept_with_link(&linked, None);
            assert_eq!(numbers(&off.listed), vec![1, 2]);
            assert_eq!(off.link, None);
        }

        /// What the window's list becomes once the main process sent it the change from `before` to `after`.
        fn sent(before: &Kept, after: &Kept) -> Kept {
            let page = PubSubPage { kept: before.clone(), ..subscribed_page() };
            let connection = page.fields.connection.clone();
            let state = reduce(
                pubsub_state(vec![page]),
                &AppEvent::PubSub(PubSubEvent::Kept {
                    connection: connection.clone(),
                    change: kept_change(before, after),
                }),
            );
            state.pubsub_pages.get(connection.as_str()).map_or_else(|| before.clone(), |page| page.kept.clone())
        }

        #[test]
        fn sends_only_the_rows_added_and_the_window_s_list_ends_equal_to_the_main_process_s() {
            let before = kept_with(&[arrived("orders", "1"), arrived("orders", "2")]);
            let after = messages_after(&before, &[arrived("orders", "3")]);
            let change = rows_change(&before.listed, &after.listed);
            assert_eq!(change.drop, 0);
            assert_eq!(numbers(&change.added), vec![3]);
            assert_eq!(sent(&before, &after), after);
        }

        #[test]
        fn sends_the_rows_dropped_by_the_limit_as_a_count_and_a_pause_and_a_resume_as_they_are() {
            let before = kept_with(&[arrived("orders", "1"), arrived("orders", "2"), arrived("orders", "3")]);
            let after = messages_after_up_to(&before, &[arrived("orders", "4")], 3);
            let change = rows_change(&before.listed, &after.listed);
            assert_eq!((change.drop, change.replaced.len()), (1, 0));
            assert_eq!(sent(&before, &after), after);
            let held = messages_after(&paused_kept(&after), &[arrived("orders", "5")]);
            assert_eq!(sent(&after, &held), held);
            assert_eq!(sent(&held, &resumed_kept(&held)), resumed_kept(&held));
            assert_eq!(kept_after(held.clone(), &kept_change(&held, &resumed_kept(&held))), resumed_kept(&held));
        }
    }
}
