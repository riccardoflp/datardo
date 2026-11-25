//! Ported from `src/features/console/copy-reply.ts`
//! Feature: console.copy-reply
//!
//! Copies a reply of the output, one of its values, or its command, to the clipboard. The reply is copied whole, also
//! the parts the output has not drawn; a value is copied without its quotes and with its escapes undone, or in
//! hexadecimal when it is not valid UTF-8; the command as the output shows it, its secrets `***`.

use super::parse_line::arguments_or_none;
use super::reply::{reply_lines, utf8_text};
use super::text;
use super::types::{OutputEntry, console_connection, console_of, start_args};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What is copied: the whole reply, one value of it, or the command.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CopyVariant {
    /// The whole reply.
    Reply,
    /// One value of it.
    Value,
    /// The command.
    Command,
}

/// The bytes of a value in hexadecimal, as `value.format` writes a value that is not text: `00ff41`.
#[must_use]
pub fn hex_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A value as copied: its text, or its bytes in hexadecimal when it is not valid UTF-8.
#[must_use]
pub fn value_text(bytes: &[u8]) -> String {
    utf8_text(bytes).unwrap_or_else(|| hex_text(bytes))
}

/// Where a value is in a reply: the line of `console.reply`, and the string of that line, from 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ValuePlace {
    /// The line.
    pub line: usize,
    /// The string of that line.
    pub string: usize,
}

/// The text copied from an entry of the output, or none when there is nothing to copy.
#[must_use]
pub fn copied_text(entry: &OutputEntry, variant: CopyVariant, place: Option<ValuePlace>) -> Option<String> {
    if variant == CopyVariant::Command {
        return Some(entry.line.clone());
    }
    let Some(reply) = &entry.reply else {
        return if variant == CopyVariant::Reply {
            entry.refusal.as_ref().map(|refusal| refusal.message.clone())
        } else {
            None
        };
    };
    let lines = reply_lines(reply, &arguments_or_none(&entry.line), entry.protocol);
    if variant == CopyVariant::Reply {
        return Some(lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n"));
    }
    let place = place?;
    let bytes = lines.get(place.line)?.strings.get(place.string)?;
    Some(value_text(bytes.as_slice()))
}

fn variant_of(value: Option<&Json>) -> CopyVariant {
    match value.and_then(Json::as_str) {
        Some("value") => CopyVariant::Value,
        Some("command") => CopyVariant::Command,
        _ => CopyVariant::Reply,
    }
}

/// A number of the arguments as an index; a number that is no index finds nothing, as in the TypeScript.
fn index_of(value: f64) -> usize {
    if value >= 0.0 && value.fract() == 0.0 && value < 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index = value as usize;
        index
    } else {
        usize::MAX
    }
}

fn place_of(args: &JsonObject) -> Option<ValuePlace> {
    let line = args.get("line").and_then(Json::as_f64)?;
    let string = args.get("string").and_then(Json::as_f64).unwrap_or(0.0);
    Some(ValuePlace { line: index_of(line), string: index_of(string) })
}

fn step_text(variant: CopyVariant, line: &str) -> String {
    match variant {
        CopyVariant::Reply => text::copy::reply(line),
        CopyVariant::Value => text::copy::value(line),
        CopyVariant::Command => text::copy::command(line),
    }
}

/// Feature: console.copy-reply — `{ variant, entry, line?, string? }`: the app step `copy the reply of GET greeting
/// to the clipboard`, then *Copied.*
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let console = console_connection(context).and_then(|connection| console_of(&context.state, &connection));
    // From Go to, the variant of the command is the whole of the arguments, and the newest entry is copied.
    let from_command = answers.get("args").is_some_and(Json::is_string);
    let entry = if from_command {
        console.and_then(|console| console.entries.last())
    } else {
        #[allow(clippy::cast_precision_loss)]
        let wanted = |each: &&OutputEntry| args.get("entry").and_then(Json::as_f64) == Some(each.id as f64);
        console.and_then(|console| console.entries.iter().find(wanted))
    };
    let variant = variant_of(if from_command { answers.get("args") } else { args.get("variant") });
    let steps: Vec<Step> = entry
        .and_then(|entry| copied_text(entry, variant, place_of(&args)).map(|copied| (entry, copied)))
        .map(|(entry, copied)| {
            vec![Step::App(AppStep {
                text: step_text(variant, &entry.line),
                on_failure: None,
                group: None,
                action: "nav.copy".to_owned(),
                args: json!({ "text": copied }),
            })]
        })
        .unwrap_or_default();
    let after = if steps.is_empty() {
        vec![]
    } else {
        vec![After::Notify {
            level: Level::Success,
            text: text::copy::COPIED.to_owned(),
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

/// Feature: console.copy-reply.
pub const COPY_REPLY: OperationFeature = OperationFeature { id: "console.copy-reply", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{bulk, bytes, cache_local, console_context, console_on, console_state, plan_of};
    use crate::console::types::{ConsoleState, Protocol, Reply};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    fn entry(id: u64, line: &str, reply: Option<Reply>) -> OutputEntry {
        OutputEntry {
            id,
            prompt: "db0>".into(),
            line: line.into(),
            sent_at: 0.0,
            took_ms: Some(1.0),
            reply,
            protocol: Protocol::Resp3,
            refusal: None,
            failure: None,
            notes: vec![],
        }
    }

    mod console_copy_reply {
        use super::*;

        fn lrange() -> OutputEntry {
            let items = (0..1500).map(|index| bulk(&index.to_string())).collect();
            entry(1, "LRANGE queue 0 -1", Some(Reply::Array { items }))
        }

        #[test]
        fn copies_every_line_of_the_whole_reply_also_the_parts_the_output_has_not_drawn() {
            let copied = copied_text(&lrange(), CopyVariant::Reply, None).unwrap_or_default();
            let lines: Vec<&str> = copied.split('\n').collect();
            assert_eq!(lines.len(), 1500);
            assert_eq!(lines[1499], "1500) \"1499\"");
        }

        #[test]
        fn copies_a_value_without_its_quotes_and_with_its_escapes_undone_or_in_hexadecimal() {
            let at = Some(ValuePlace { line: 0, string: 0 });
            let greeting = entry(2, "GET greeting", Some(bulk("hello world")));
            assert_eq!(copied_text(&greeting, CopyVariant::Value, at).as_deref(), Some("hello world"));
            let json = entry(3, "GET json", Some(bulk("{\"a\":\"b\"}\n")));
            assert_eq!(copied_text(&json, CopyVariant::Value, at).as_deref(), Some("{\"a\":\"b\"}\n"));
            let binary = entry(4, "GET bin", Some(Reply::Bulk { bytes: bytes(&[0x00, 0xff, 0x41]) }));
            assert_eq!(copied_text(&binary, CopyVariant::Value, at).as_deref(), Some("00ff41"));
        }

        #[test]
        fn copies_the_command_auth_app_as_the_output_shows_it_the_password_was_never_kept() {
            let auth = entry(5, "AUTH app ***", Some(Reply::Simple { text: "OK".into() }));
            assert_eq!(copied_text(&auth, CopyVariant::Command, None).as_deref(), Some("AUTH app ***"));
        }

        #[test]
        fn writes_nothing_but_the_app_step_sends_nothing_to_the_server_and_says_copied() {
            let console = ConsoleState {
                entries: vec![entry(2, "GET greeting", Some(bulk("hi")))],
                ..console_on(&cache_local())
            };
            let state = console_state(vec![console], "7.2.4");
            let context = console_context("console.copy-reply", state, &cache_local());
            let copied = plan_of(plan(&context, &first_answers(json!({ "variant": "reply", "entry": 2 }))));
            assert_eq!(
                to_json(&copied.steps),
                json!([{
                    "kind": "app",
                    "text": "copy the reply of GET greeting to the clipboard",
                    "action": "nav.copy",
                    "args": { "text": "\"hi\"" },
                }])
            );
            assert_eq!(to_json(&copied.after), json!([{ "kind": "notify", "level": "success", "text": "Copied." }]));
            let from_go_to = plan_of(plan(&context, &first_answers(json!("command"))));
            assert_eq!(to_json(&from_go_to.steps)[0]["args"], json!({ "text": "GET greeting" }));
        }
    }
}
