//! Ported from `src/features/pubsub/copy.ts`
//! Feature: pubsub.copy
//!
//! Copies the selected messages, or one part of a message, to the clipboard, one per line, the oldest first: the
//! message (its text, or its bytes in hexadecimal when it is not valid UTF-8), the channel, the message as a record of
//! JSON Lines, or a `PUBLISH` command the console reads back to the same bytes. Nothing is sent to the server.

use super::export::message_record;
use super::reconnect::gap_text;
use super::text;
use super::types::{
    Message, Row, hex_of, kept_rows, messages_of, name_text, page_connection_of, pubsub_page_of, rows_numbered,
    start_args, text_of,
};
use crate::console::reply::quoted_string;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, Outcome, Plan, Step, Undo, args_of, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What is copied: the message, the channel, the message as JSON, or a `PUBLISH` command.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CopyVariant {
    Message,
    Channel,
    Json,
    Command,
}

/// Whether a word of a command line must be written in double quotes for `console.parse-line` to read it back:
/// `/[\s"'\\\p{Cc}]/u`.
fn needs_quotes(bytes: &[u8]) -> bool {
    text_of(bytes).is_none_or(|decoded| {
        decoded.is_empty()
            || decoded.chars().any(|character| {
                datardo_shared::text_units::is_js_space(character)
                    || matches!(character, '"' | '\'' | '\\')
                    || character.is_control()
            })
    })
}

/// A word of a command line: as it is, or as `console.reply` writes a string, when it needs quotes.
#[must_use]
pub fn command_word(bytes: &[u8]) -> String {
    if needs_quotes(bytes) { quoted_string(bytes) } else { text_of(bytes).unwrap_or_default() }
}

/// The message a row stands for: itself, or the first message of an event (its messages are equal).
fn message_of_row(row: &Row) -> Option<&Message> {
    match row {
        Row::Message(message) => Some(message),
        Row::Event(event) => event.messages.first(),
        Row::Gap(_) => None,
    }
}

fn line_of(row: &Row, variant: CopyVariant, offset_minutes: i64) -> Option<String> {
    let Some(message) = message_of_row(row) else {
        return match row {
            Row::Gap(gap) if variant == CopyVariant::Message => Some(gap_text(gap, offset_minutes)),
            _ => None,
        };
    };
    match variant {
        CopyVariant::Message => {
            Some(text_of(message.message.as_slice()).unwrap_or_else(|| hex_of(message.message.as_slice())))
        }
        CopyVariant::Channel => Some(name_text(message.channel.as_slice())),
        CopyVariant::Command => Some(format!(
            "PUBLISH {} {}",
            command_word(message.channel.as_slice()),
            command_word(message.message.as_slice())
        )),
        CopyVariant::Json => None,
    }
}

/// What is copied of the rows, one per line, the oldest first.
///
/// # Errors
/// A time no `Date` holds, for the variant `json`.
pub fn copied_text(rows: &[Row], variant: CopyVariant, offset_minutes: i64) -> Decided<String> {
    let mut ordered = rows.to_vec();
    ordered.sort_by_key(Row::number);
    if variant == CopyVariant::Json {
        let lines = messages_of(&ordered)
            .iter()
            .map(|each| message_record(each).map(|record| record.to_string()))
            .collect::<Decided<Vec<_>>>()?;
        return Ok(lines.join("\n"));
    }
    Ok(ordered.iter().filter_map(|row| line_of(row, variant, offset_minutes)).collect::<Vec<_>>().join("\n"))
}

fn variant_of(value: Option<&Json>) -> CopyVariant {
    match value.and_then(Json::as_str) {
        Some("channel") => CopyVariant::Channel,
        Some("json") => CopyVariant::Json,
        Some("command") => CopyVariant::Command,
        _ => CopyVariant::Message,
    }
}

/// The numbers of an array of numbers, or none when it is not one; a number that is not a whole count names no row.
fn numbers_of(value: Option<&Json>) -> Option<Vec<u64>> {
    let items = value?.as_array()?;
    let numbers: Option<Vec<f64>> = items.iter().map(Json::as_f64).collect();
    Some(numbers?.into_iter().filter(|each| each.fract() == 0.0 && *each >= 0.0).map(|each| each as u64).collect())
}

/// Feature: pubsub.copy — `{ variant, rows? }` from a row's menu, the bar of the selection or the inspector island, or
/// the variant alone from Go to: the app step `copy 3 messages to the clipboard`, then *Copied 3 messages.*
///
/// # Errors
/// A time no `Date` holds, for the variant `json`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let page = id.as_ref().and_then(|id| pubsub_page_of(&context.state, id));
    let args = start_args(answers);
    let from_command = args_of(answers).is_string();
    let variant = variant_of(if from_command { Some(args_of(answers)) } else { args.get("variant") });
    let numbers = (if from_command { None } else { numbers_of(args.get("rows")) })
        .or_else(|| page.map(|page| page.fields.selected.clone()))
        .unwrap_or_default();
    let rows = page.map(|page| rows_numbered(&kept_rows(&page.kept), &numbers)).unwrap_or_default();
    let copied = match page {
        Some(page) => copied_text(&rows, variant, page.fields.offset_minutes)?,
        None => String::new(),
    };
    let steps = match connection {
        Some(_) if !rows.is_empty() => vec![Step::App(AppStep {
            text: text::copy::step(rows.len() as f64),
            on_failure: None,
            group: None,
            action: "nav.copy".to_owned(),
            args: json!({ "text": copied }),
        })],
        _ => vec![],
    };
    let after = if steps.is_empty() {
        vec![]
    } else {
        vec![After::Notify {
            level: Level::Success,
            text: text::copy::copied(rows.len() as f64),
            actions: None,
            details: None,
            element: None,
        }]
    };
    Ok(run(Plan {
        title: text::copy::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::copy::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::parse_line::{ReadLine, command_arguments};
    use crate::pubsub::testing::{
        NOW, OFFSET, arrived_at, bytes, cache_local, kept_with, page_of, plan_of, pubsub_context, pubsub_state,
    };
    use crate::pubsub::types::{Kept, PageConnection, Subscription, SubscriptionKind};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    fn rows() -> Vec<Row> {
        kept_with(&[
            arrived_at("orders", br#"{"status":"paid"}"#, NOW, None),
            arrived_at("orders", b"hello world", NOW + 1.0, None),
            arrived_at("orders", &[0x00, 0xff, 0x41], NOW + 2.0, None),
        ])
        .listed
    }

    mod pubsub_copy {
        use super::*;

        #[test]
        fn copies_exactly_the_17_characters_of_status_paid_with_copy_message() {
            assert_eq!(copied_text(&rows()[0..1], CopyVariant::Message, OFFSET).unwrap(), r#"{"status":"paid"}"#);
        }

        #[test]
        fn copies_publish_orders_hello_world_and_publish_orders_x00_xffa_which_the_console_reads_back_to_the_same_bytes()
         {
            assert_eq!(
                copied_text(&rows()[1..2], CopyVariant::Command, OFFSET).unwrap(),
                r#"PUBLISH orders "hello world""#
            );
            let binary = copied_text(&rows()[2..3], CopyVariant::Command, OFFSET).unwrap();
            assert_eq!(binary, r#"PUBLISH orders "\x00\xffA""#);
            let ReadLine::Arguments { arguments, .. } = command_arguments(&binary) else { panic!("arguments") };
            assert_eq!(arguments[2].0, vec![0x00, 0xff, 0x41]);
            assert_eq!(command_word(br#"{"status":"paid"}"#), r#""{\"status\":\"paid\"}""#);
        }

        #[test]
        fn copies_three_lines_the_oldest_first_for_three_rows_selected() {
            let mut reversed = rows();
            reversed.reverse();
            assert_eq!(copied_text(&reversed, CopyVariant::Channel, OFFSET).unwrap(), "orders\norders\norders");
            assert_eq!(
                copied_text(&rows(), CopyVariant::Message, OFFSET).unwrap().split('\n').collect::<Vec<_>>(),
                vec![r#"{"status":"paid"}"#, "hello world", "00ff41"]
            );
        }

        #[test]
        fn copies_one_object_per_message_as_json_as_pubsub_export_writes_a_line_of_json_lines() {
            assert_eq!(
                copied_text(&rows()[0..1], CopyVariant::Json, OFFSET).unwrap(),
                r#"{"time":"2025-11-17T17:20:00.000Z","channel":"orders","message":"{\"status\":\"paid\"}"}"#
            );
        }

        #[test]
        fn sends_nothing_to_the_server_one_app_step_that_copies_to_the_clipboard_then_copied_3_messages() {
            let mut page = page_of();
            page.fields.page_connection = PageConnection::Open;
            page.fields.subscriptions = vec![Subscription {
                kind: SubscriptionKind::Channel,
                name: bytes("orders"),
                answered: true,
                received: 0,
            }];
            page.kept = Kept { listed: rows(), next: 4, ..kept_with(&[]) };
            page.fields.selected = vec![1, 2, 3];
            let planned = plan_of(plan(
                &pubsub_context("pubsub.copy", pubsub_state(vec![page]), &cache_local()),
                &first_answers(json!("message")),
            ));
            assert_eq!(
                planned
                    .steps
                    .iter()
                    .map(|step| (matches!(step, Step::App(_)), step.text().to_owned()))
                    .collect::<Vec<_>>(),
                vec![(true, "copy 3 messages to the clipboard".to_owned())]
            );
            assert_eq!(
                to_json(&planned.after),
                json!([{ "kind": "notify", "level": "success", "text": "Copied 3 messages." }])
            );
        }
    }
}
