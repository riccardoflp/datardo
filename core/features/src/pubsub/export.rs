//! Ported from `src/features/pubsub/export.ts`
//! Feature: pubsub.export
//!
//! Writes the messages of the list to a file, as JSON Lines, JSON or CSV, the oldest first, in UTF-8: the selected
//! rows, those the filter shows, or all of them. Bytes survive: a channel, a pattern or a message that is not valid
//! UTF-8 is written in hexadecimal. The plan names the rows when it is made, so that messages that arrive while the
//! file is written are not in it; the main process writes them with [`exported_text`].

use super::filter::{is_filtering, message_count, shown_messages};
use super::reconnect::gap_text;
use super::text;
use super::types::{
    MessageFilter, MessageOrGap, PubSubPage, Row, hex_of, local_time, messages_of, named_subscription,
    page_connection_of, pubsub_page_of, rows_numbered, start_args, text_of,
};
use crate::javascript::iso_string;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, FileAction, FileContent, FileStep, Level, NO_DANGER, Outcome, Plan,
    ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The formats of the file.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ExportFormat {
    Jsonl,
    Json,
    Csv,
}

impl ExportFormat {
    /// The value of the format, as its answer holds it.
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Jsonl => "jsonl",
            Self::Json => "json",
            Self::Csv => "csv",
        }
    }

    /// The extension of the format.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jsonl => ".jsonl",
            Self::Json => ".json",
            Self::Csv => ".csv",
        }
    }
}

/// Which rows are written.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ExportedRows {
    Selected,
    Shown,
    All,
}

impl ExportedRows {
    /// The value of the choice, as its answer holds it.
    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Selected => "selected",
            Self::Shown => "shown",
            Self::All => "all",
        }
    }
}

/// The identifier of the read of the file, with the system's file dialog.
pub const FILE_READ_ID: &str = "pubsub.export:file";

/// The writer of the main process that writes the rows a plan names (`FileStep.content`).
pub const MESSAGES_WRITER: &str = "pubsub.messages";

/// A time as `toISOString` writes it; a time no `Date` holds fails, as the `RangeError` of JavaScript.
fn iso_time(milliseconds: f64) -> Decided<String> {
    iso_string(milliseconds).ok_or_else(|| Failure::new("Invalid time value"))
}

/// A text field of a record, or its hexadecimal twin when the bytes are not valid UTF-8: `channelHex`, `messageHex`.
fn bytes_field(record: &mut JsonObject, name: &str, hex_name: &str, bytes: &[u8]) {
    match text_of(bytes) {
        Some(decoded) => record.insert(name.to_owned(), Json::from(decoded)),
        None => record.insert(hex_name.to_owned(), Json::from(hex_of(bytes))),
    };
}

/// One record, as a line of JSON Lines writes it: `time`, `channel`, `pattern` when it came through one, `message`.
///
/// # Errors
/// A time no `Date` holds.
pub fn message_record(row: &MessageOrGap) -> Decided<Json> {
    let message = match row {
        MessageOrGap::Gap(gap) => {
            return Ok(json!({ "gap": true, "from": iso_time(gap.from)?, "to": iso_time(gap.to)? }));
        }
        MessageOrGap::Message(message) => message,
    };
    let mut record = JsonObject::new();
    record.insert("time".to_owned(), Json::from(iso_time(message.received_at)?));
    bytes_field(&mut record, "channel", "channelHex", message.channel.as_slice());
    if let Some(pattern) = &message.pattern {
        bytes_field(&mut record, "pattern", "patternHex", pattern.as_slice());
    }
    bytes_field(&mut record, "message", "messageHex", message.message.as_slice());
    Ok(Json::Object(record))
}

/// A field of CSV as RFC 4180 says: in double quotes, with its quotes doubled, when it holds `,`, `"` or a line break.
fn csv_field(value: &str) -> String {
    if value.contains(['"', ',', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn csv_bytes(bytes: Option<&[u8]>) -> String {
    bytes.map_or_else(String::new, |bytes| text_of(bytes).unwrap_or_else(|| format!("0x{}", hex_of(bytes))))
}

fn csv_line(row: &MessageOrGap, offset_minutes: i64) -> Decided<String> {
    let fields = match row {
        MessageOrGap::Gap(gap) => {
            vec![iso_time(gap.from)?, String::new(), String::new(), gap_text(gap, offset_minutes)]
        }
        MessageOrGap::Message(message) => vec![
            iso_time(message.received_at)?,
            csv_bytes(Some(message.channel.as_slice())),
            csv_bytes(message.pattern.as_ref().map(|pattern| pattern.as_slice())),
            csv_bytes(Some(message.message.as_slice())),
        ],
    };
    Ok(fields.iter().map(|field| csv_field(field)).collect::<Vec<_>>().join(","))
}

/// What the file holds: one record per message of the rows, the oldest first; with an event, each of its messages.
///
/// # Errors
/// A time no `Date` holds.
pub fn exported_text(rows: &[Row], format: ExportFormat, offset_minutes: i64) -> Decided<String> {
    let messages = messages_of(rows);
    let records = || messages.iter().map(|each| message_record(each).map(|record| record.to_string()));
    Ok(match format {
        ExportFormat::Jsonl => {
            records().map(|line| line.map(|line| format!("{line}\n"))).collect::<Decided<String>>()?
        }
        ExportFormat::Json if messages.is_empty() => "[]\n".to_owned(),
        ExportFormat::Json => {
            let lines = records().map(|line| line.map(|line| format!("  {line}"))).collect::<Decided<Vec<_>>>()?;
            format!("[\n{}\n]\n", lines.join(",\n"))
        }
        ExportFormat::Csv => {
            let mut lines = vec!["time,channel,pattern,message".to_owned()];
            for each in &messages {
                lines.push(csv_line(each, offset_minutes)?);
            }
            lines.iter().map(|line| format!("{line}\r\n")).collect()
        }
    })
}

/// Whether a character is of `\p{L}` or `\p{N}`, as near as the standard library and the table of marks tell it.
fn is_letter_or_number(character: char) -> bool {
    (character.is_alphabetic() && !crate::js_like::is_mark(character)) || character.is_numeric()
}

/// The name the file dialog proposes: `pubsub-cache-local-20261117-140509`, then the extension of the format.
#[must_use]
pub fn export_file_name(connection: &str, now: f64, offset_minutes: i64, format: ExportFormat) -> String {
    let name: String = connection
        .to_lowercase()
        .chars()
        .map(|character| if is_letter_or_number(character) { character } else { '-' })
        .collect();
    let time = local_time(now, offset_minutes);
    let stamp = format!("{}{}{}-{}{}{}", time.year, time.month, time.day, time.hours, time.minutes, time.seconds);
    format!("pubsub-{name}-{stamp}{}", format.extension())
}

/// The rows a choice of **Messages** writes.
#[derive(Clone, PartialEq, Debug)]
pub struct RowChoice {
    /// The choice.
    pub value: ExportedRows,
    /// Its rows.
    pub rows: Vec<Row>,
}

/// The rows each choice of **Messages** writes, and the choices that apply, the first being the default.
#[must_use]
pub fn row_choices(page: &PubSubPage) -> Vec<RowChoice> {
    let listed = &page.kept.listed;
    let selected = rows_numbered(listed, &page.fields.selected);
    let mut choices = Vec::new();
    if !selected.is_empty() {
        choices.push(RowChoice { value: ExportedRows::Selected, rows: selected });
    }
    if is_filtering(&page.fields.filter) {
        choices.push(RowChoice { value: ExportedRows::Shown, rows: shown_messages(listed, &page.fields.filter) });
    }
    choices.push(RowChoice { value: ExportedRows::All, rows: listed.clone() });
    choices
}

fn choice_label(value: ExportedRows, rows: &[Row]) -> String {
    match value {
        ExportedRows::Selected => text::export::selected(rows.len() as f64),
        ExportedRows::Shown => text::export::shown(message_count(rows) as f64),
        ExportedRows::All => text::export::all(message_count(rows) as f64),
    }
}

fn choice(value: &str, label: String) -> Choice {
    Choice { value: value.to_owned(), label, description: None, color: None, element: None }
}

/// The form: **Messages** with the choices that apply, and **Format**.
#[must_use]
pub fn export_question(page: &PubSubPage) -> Question {
    let choices = row_choices(page);
    let formats = [
        (ExportFormat::Jsonl, text::export::formats::JSONL),
        (ExportFormat::Json, text::export::formats::JSON),
        (ExportFormat::Csv, text::export::formats::CSV),
    ];
    Question {
        title: text::export::QUESTION.to_owned(),
        text: None,
        button: text::export::BUTTON.to_owned(),
        fields: vec![
            Field::PickOne(PickOne {
                key: "messages".to_owned(),
                label: text::export::MESSAGES.to_owned(),
                default: Some(choices.first().map_or(ExportedRows::All, |first| first.value).value().to_owned()),
                choices: choices
                    .iter()
                    .map(|each| choice(each.value.value(), choice_label(each.value, &each.rows)))
                    .collect(),
            }),
            Field::PickOne(PickOne {
                key: "format".to_owned(),
                label: text::export::FORMAT.to_owned(),
                default: Some("jsonl".to_owned()),
                choices: formats.iter().map(|(format, label)| choice(format.value(), (*label).to_owned())).collect(),
            }),
        ],
        element: None,
        about: None,
        key: None,
    }
}

fn format_of(value: Option<&Json>) -> ExportFormat {
    match value.and_then(Json::as_str) {
        Some("json") => ExportFormat::Json,
        Some("csv") => ExportFormat::Csv,
        _ => ExportFormat::Jsonl,
    }
}

/// The last part of a path, after its last `/` or `\`.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The page as the window shows it: the rows selected and the filter live in the window, which starts the export with
/// them (`{ selected, filter }`); without them, those of the page.
#[must_use]
pub fn shown_page(page: &PubSubPage, args: &JsonObject) -> PubSubPage {
    let mut shown = page.clone();
    if let Some(selected) = args.get("selected").and_then(Json::as_array) {
        // A number that is not a whole count names no row.
        shown.fields.selected = selected
            .iter()
            .filter_map(Json::as_f64)
            .filter(|each| each.fract() == 0.0 && *each >= 0.0)
            .map(|each| each as u64)
            .collect();
    }
    if let Some(fields) = args.get("filter").and_then(Json::as_object) {
        shown.fields.filter = MessageFilter {
            text: fields.get("text").and_then(Json::as_str).unwrap_or("").to_owned(),
            subscription: named_subscription(fields.get("subscription")),
        };
    }
    shown
}

/// Feature: pubsub.export — asks which messages and the format, then the file, and writes it.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let kept = id.as_ref().and_then(|id| pubsub_page_of(&context.state, id));
    let (Some(connection), Some(kept)) = (connection, kept.filter(|kept| message_count(&kept.kept.listed) > 0)) else {
        return Ok(refuse("pubsub.export/empty", text::export::EMPTY));
    };
    let page = shown_page(kept, &start_args(answers));
    let Some(messages_answer) = answers.get("messages") else {
        return Ok(ask(export_question(&page)));
    };
    let format = format_of(answers.get("format"));
    let Some(file) = answers.get("file") else {
        let name = export_file_name(&connection.saved.name, context.now, page.fields.offset_minutes, format);
        return Ok(need_read("file", FILE_READ_ID, json!({ "name": name })));
    };
    let choices = row_choices(&page);
    let rows = choices
        .iter()
        .find(|each| Some(each.value.value()) == messages_answer.as_str())
        .or_else(|| choices.last())
        .map(|each| each.rows.clone())
        .unwrap_or_default();
    let messages = messages_of(&rows).iter().filter(|each| matches!(each, MessageOrGap::Message(_))).count() as f64;
    let chosen = file.as_str().filter(|file| !file.is_empty());
    let steps = chosen
        .map(|file| {
            vec![Step::File(FileStep {
                text: format!("write {file}"),
                on_failure: None,
                group: None,
                action: FileAction::Write,
                path: file.to_owned(),
                content: Some(FileContent {
                    writer: MESSAGES_WRITER.to_owned(),
                    args: json!({
                        "connection": connection.saved.id,
                        "format": format,
                        "rows": rows.iter().map(Row::number).collect::<Vec<_>>(),
                    }),
                }),
            })]
        })
        .unwrap_or_default();
    let after = chosen
        .map(|file| {
            vec![After::Notify {
                level: Level::Success,
                text: text::export::exported(messages, base_name(file)),
                actions: None,
                details: None,
                element: None,
            }]
        })
        .unwrap_or_default();
    Ok(run(Plan {
        title: text::export::title(messages),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::export::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "pubsub.choose-file".to_owned(), args: args.clone() }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(path)) => Json::String(path),
        _ => Json::Null,
    })
}

/// `pubsub.export:file`: the system's save dialog, an app read that answers the path, or null when it was closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::reconnect::reconnected_page;
    use crate::pubsub::testing::{
        NOW, OFFSET, arrived, arrived_at, cache_local, kept_with, page_of, plan_of, pubsub_context, pubsub_state,
        refusal_code,
    };
    use crate::pubsub::types::{Kept, PageConnection};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::Bytes;

    /// The records of a CSV file, read as RFC 4180 says.
    fn csv_records(file: &str) -> Vec<Vec<String>> {
        let characters: Vec<char> = file.chars().collect();
        let mut records = vec![];
        let mut record = vec![];
        let mut field = String::new();
        let mut quoted = false;
        let mut index = 0;
        while index < characters.len() {
            let character = characters[index];
            let next = characters.get(index + 1).copied();
            if quoted {
                if character == '"' && next == Some('"') {
                    field.push('"');
                    index += 1;
                } else if character == '"' {
                    quoted = false;
                } else {
                    field.push(character);
                }
            } else if character == '"' {
                quoted = true;
            } else if character == ',' {
                record.push(std::mem::take(&mut field));
            } else if character == '\r' && next == Some('\n') {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
                index += 1;
            } else {
                field.push(character);
            }
            index += 1;
        }
        records
    }

    fn export_of(page: PubSubPage, answers: &Answers) -> Decided<Outcome> {
        plan(&pubsub_context("pubsub.export", pubsub_state(vec![page]), &cache_local()), answers)
    }

    fn answers(value: Json) -> Answers {
        value.as_object().cloned().unwrap()
    }

    fn two() -> Kept {
        kept_with(&[
            arrived_at("orders:1", b"hello", NOW, Some("orders:*")),
            arrived_at("orders", br#"{"status":"paid"}"#, NOW + 1.0, None),
        ])
    }

    fn with_kept(kept: Kept) -> PubSubPage {
        let mut page = page_of();
        page.kept = kept;
        page
    }

    fn first_labels(outcome: Decided<Outcome>) -> (Vec<String>, Option<String>) {
        let Ok(Outcome::Ask { question }) = outcome else { panic!("a question") };
        let Field::PickOne(field) = &question.fields[0] else { panic!("a pick-one") };
        (field.choices.iter().map(|each| each.label.clone()).collect(), field.default.clone())
    }

    mod pubsub_export {
        use super::*;

        #[test]
        fn writes_two_lines_for_two_messages_as_json_lines_the_older_first_each_an_object_that_parses() {
            let text = exported_text(&two().listed, ExportFormat::Jsonl, OFFSET).unwrap();
            let lines: Vec<Json> =
                text.trim_end().split('\n').map(|line| serde_json::from_str(line).unwrap()).collect();
            assert_eq!(
                lines,
                vec![
                    json!({ "time": "2025-11-17T17:20:00.000Z", "channel": "orders:1", "pattern": "orders:*", "message": "hello" }),
                    json!({ "time": "2025-11-17T17:20:00.001Z", "channel": "orders", "message": "{\"status\":\"paid\"}" }),
                ]
            );
        }

        #[test]
        fn writes_the_message_status_paid_as_a_string_as_it_arrived() {
            assert!(
                exported_text(&two().listed, ExportFormat::Jsonl, OFFSET)
                    .unwrap()
                    .contains(r#""message":"{\"status\":\"paid\"}""#)
            );
        }

        #[test]
        fn writes_the_bytes_00_ff_41_with_messagehex_00ff41_and_no_message_and_in_csv_as_0x00ff41() {
            let binary = kept_with(&[arrived_at("orders", &[0x00, 0xff, 0x41], NOW, None)]).listed;
            let line = exported_text(&binary, ExportFormat::Jsonl, OFFSET).unwrap();
            assert!(line.contains(r#""messageHex":"00ff41""#));
            assert!(!line.contains(r#""message":"#));
            assert_eq!(
                csv_records(&exported_text(&binary, ExportFormat::Csv, OFFSET).unwrap())[1],
                vec!["2025-11-17T17:20:00.000Z", "orders", "", "0x00ff41"]
            );
            let channel: Vec<Row> = kept_with(&[arrived("x", "y")])
                .listed
                .into_iter()
                .map(|row| match row {
                    Row::Message(message) => {
                        Row::Message(crate::pubsub::types::Message { channel: Bytes(vec![0xff]), ..message })
                    }
                    other => other,
                })
                .collect();
            assert!(exported_text(&channel, ExportFormat::Jsonl, OFFSET).unwrap().contains(r#""channelHex":"ff""#));
        }

        #[test]
        fn writes_a_message_with_a_comma_a_quote_and_a_line_break_as_one_record_of_the_csv_file_read_back_whole() {
            let awkward = "a, \"b\"\nc";
            let records = csv_records(
                &exported_text(&kept_with(&[arrived("orders", awkward)]).listed, ExportFormat::Csv, OFFSET).unwrap(),
            );
            assert_eq!(
                records,
                vec![
                    vec!["time", "channel", "pattern", "message"],
                    vec!["2025-11-17T17:20:00.000Z", "orders", "", awkward],
                ]
            );
        }

        #[test]
        fn writes_one_array_of_the_same_objects_as_json() {
            let parsed: Json =
                serde_json::from_str(&exported_text(&two().listed, ExportFormat::Json, OFFSET).unwrap()).unwrap();
            assert_eq!(parsed.as_array().map(Vec::len), Some(2));
        }

        #[test]
        fn offers_the_37_shown_by_the_filter_and_all_1_204_the_first_chosen_with_a_filter_and_none_selected() {
            let messages: Vec<_> = (0..1204)
                .map(|index| {
                    let text = if index < 37 { format!("paid {index}") } else { format!("new {index}") };
                    arrived_at("orders", text.as_bytes(), NOW + index as f64, None)
                })
                .collect();
            let mut page = with_kept(kept_with(&messages));
            page.fields.filter = MessageFilter { text: "paid".into(), subscription: None };
            assert_eq!(
                first_labels(export_of(page, &Answers::new())),
                (vec!["The 37 shown by the filter".to_owned(), "All 1,204".to_owned()], Some("shown".to_owned()))
            );
        }

        #[test]
        fn asks_the_system_s_file_dialog_for_the_file_named_pubsub_cache_local_20251117_182000_jsonl_and_writes_it() {
            let mut page = with_kept(two());
            page.fields.selected = vec![2];
            let asked =
                export_of(page.clone(), &answers(json!({ "messages": "selected", "format": "jsonl" }))).unwrap();
            assert_eq!(
                datardo_shared::json::to_json(&asked),
                json!({ "kind": "read", "need": { "key": "file", "read": "pubsub.export:file",
                        "args": { "name": "pubsub-cache-local-20251117-182000.jsonl" } } })
            );
            let file = r"C:\Users\ada\Documents\pubsub-cache-local-20251117-182000.jsonl";
            let planned =
                plan_of(export_of(page, &answers(json!({ "messages": "selected", "format": "jsonl", "file": file }))));
            assert_eq!(planned.title, "Export 1 message");
            assert_eq!(planned.steps[0].text(), format!("write {file}"));
            let Step::File(step) = &planned.steps[0] else { panic!("a file step") };
            assert_eq!(
                step.content.as_ref().map(|content| content.args.clone()),
                Some(json!({ "connection": "c-cache", "format": "jsonl", "rows": [2] }))
            );
            assert_eq!(
                datardo_shared::json::to_json(&planned.after),
                json!([{ "kind": "notify", "level": "success", "text": "Exported 1 message to pubsub-cache-local-20251117-182000.jsonl." }])
            );
            assert_eq!(
                export_file_name("Cache local", NOW, OFFSET, ExportFormat::Csv),
                "pubsub-cache-local-20251117-182000.csv"
            );
        }

        #[test]
        fn writes_no_file_until_the_form_and_the_file_dialog_are_answered_and_none_when_either_is_cancelled() {
            assert!(matches!(export_of(with_kept(two()), &Answers::new()), Ok(Outcome::Ask { .. })));
            assert!(matches!(
                export_of(with_kept(two()), &answers(json!({ "messages": "all", "format": "csv" }))),
                Ok(Outcome::Read { .. })
            ));
            let cancelled = plan_of(export_of(
                with_kept(two()),
                &answers(json!({ "messages": "all", "format": "csv", "file": null })),
            ));
            assert!(cancelled.steps.is_empty());
            assert!(cancelled.after.is_empty());
        }

        #[test]
        fn offers_the_rows_the_window_has_selected_and_shows_given_with_the_intent() {
            let asked =
                export_of(with_kept(two()), &first_answers(json!({ "selected": [1], "filter": { "text": "paid" } })));
            assert_eq!(first_labels(asked).0, vec!["The 1 selected", "The 1 shown by the filter", "All 2"]);
        }

        #[test]
        fn refuses_an_empty_list_with_pubsub_export_empty() {
            assert_eq!(refusal_code(export_of(page_of(), &Answers::new())), "pubsub.export/empty");
        }

        #[test]
        fn writes_the_row_of_a_gap_as_a_record_with_gap_true_and_its_two_times() {
            let mut disconnected = page_of();
            disconnected.fields.page_connection = PageConnection::Disconnected;
            disconnected.fields.disconnected_at = Some(NOW);
            let page = reconnected_page(&disconnected, NOW + 3000.0);
            assert_eq!(
                exported_text(&page.kept.listed, ExportFormat::Jsonl, OFFSET).unwrap(),
                "{\"gap\":true,\"from\":\"2025-11-17T17:20:00.000Z\",\"to\":\"2025-11-17T17:20:03.000Z\"}\n"
            );
        }
    }
}
