//! Ported from `src/features/undo/record.ts`
//! Feature: undo.record — before a write to documents or to keys, Datardo keeps what the write is about to change as
//! it is, so that the write can be undone later, also after Datardo is closed and started again.
//!
//! The runner calls [`plan`] for every plan whose `undo` names what to keep, with `answers.args` as [`RecordArgs`]
//! (made by [`crate::undo::plans::record_args::record_args_for`]). Before the first step: it reads (`undo.keep`), may
//! ask whether to go on without undo, and ends with a plan of no step whose `undo` is `{ keeps }` (recording) or
//! `{ cannot }` (not recording). After the last step, called again with the same answers and `answers.wrote`
//! (`{ failedIds, insertedIds }`): it reads the fingerprints after, and returns the plan that saves the operation, or
//! a plan of no step when nothing is kept.

use super::files::records::records_json;
use super::kept::{Candidates, DocumentCandidate, Kept, KeyCandidate, is_nothing_kept, kept_records};
use super::note::undo_note;
use super::reads::keep::{
    AfterRead, BeforeRead, DocumentImage, KEEP_READ, KeepArgs, KeepDatabase, after_read_of, before_read_of,
};
use super::text::record_text;
use super::types::{
    Keeps, MEGABYTE, OperationId, UndoEntry, UndoSettings, app_step, arguments_of, base64_bytes, keeps_json, keeps_of,
    operation_id, same_value_key, undo_settings,
};
use crate::javascript::utf16_length;
use crate::js_like::js_round;
use crate::runner::text::type_to_confirm;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Platform, Undo, ask, need_read, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::undo::UndoPlace;
use datardo_shared::target::Target;
use datardo_shared::text_units::characters;
use serde::Serialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// The title of an operation is cut to 300 characters.
pub const LONGEST_TITLE: usize = 300;

/// What the runner gives as `answers.args`: the plan being recorded.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordArgs {
    /// The plan's title.
    pub title: String,
    /// What it keeps.
    pub keeps: Keeps,
    /// The documents or keys the plan announces.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// The button of the plan's confirmation (**Update**, **Delete**); **Continue** for a plan not confirmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// The operation this plan undoes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<OperationId>,
    /// The identifier of the operation, made by the runner; the time in base 36 otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<OperationId>,
}

/// The arguments of the plan being recorded; none when they are missing.
#[must_use]
pub fn record_args_of(answers: &Answers) -> Option<RecordArgs> {
    let fields = arguments_of(answers);
    let keeps = keeps_of(fields.get("keeps").unwrap_or(&Json::Null))?;
    let title = fields.get("title")?.as_str()?.to_owned();
    let text = |name: &str| fields.get(name).and_then(Json::as_str);
    Some(RecordArgs {
        title,
        keeps,
        count: fields.get("count").and_then(Json::as_f64).unwrap_or(0.0),
        action: text("action").map(str::to_owned),
        undo_of: text("undoOf").map(operation_id),
        id: text("id").map(operation_id),
    })
}

/// The saved connection the write goes through.
#[must_use]
pub fn write_connection(context: &Context) -> Option<&ConnectionView> {
    saved_connection(&context.state.connections, context.target.connection()?)
}

/// The title as the history lists it: 300 characters at most, 299 and `…` when cut.
#[must_use]
pub fn operation_title(title: &str) -> String {
    let units = characters(title);
    if units.len() <= LONGEST_TITLE { title.to_owned() } else { format!("{}…", units[..LONGEST_TITLE - 1].concat()) }
}

/// The name of an operation's file in the folder of the undo history.
#[must_use]
pub fn entry_file_name(id: &OperationId) -> String {
    format!("{}.json.gz", id.as_str())
}

/// The image of a document the write inserts: its `_id` only, the size of `{ _id }`.
fn inserted_image(id: &Json) -> DocumentImage {
    #[allow(clippy::cast_precision_loss)]
    let size = utf16_length(&same_value_key(&json!({ "_id": id }))) as f64;
    DocumentImage { id: id.clone(), before: None, before_fingerprint: None, size }
}

/// The images of what was already read: the documents or keys an undo read as they are now.
fn given_images(keeps: &Keeps) -> Option<BeforeRead> {
    match keeps {
        Keeps::Images { images } => before_read_of(images),
        Keeps::Inserted { ids, .. } => Some(BeforeRead::Documents { docs: ids.iter().map(inserted_image).collect() }),
        _ => None,
    }
}

/// The first image wins: a document or a key read twice in one operation keeps the value it had before the first
/// step.
#[must_use]
pub fn with_images(kept: BeforeRead, more: BeforeRead) -> BeforeRead {
    match (kept, more) {
        (kept @ BeforeRead::Failed { .. }, _) => kept,
        (_, more @ BeforeRead::Failed { .. }) => more,
        (BeforeRead::Documents { mut docs }, BeforeRead::Documents { docs: more }) => {
            let known: HashSet<String> = docs.iter().map(|each| same_value_key(&each.id)).collect();
            docs.extend(more.into_iter().filter(|each| !known.contains(&same_value_key(&each.id))));
            BeforeRead::Documents { docs }
        }
        (BeforeRead::Keys { mut keys }, BeforeRead::Keys { keys: more }) => {
            let known: HashSet<String> = keys.iter().map(|each| each.key.clone()).collect();
            keys.extend(more.into_iter().filter(|each| !known.contains(&each.key)));
            BeforeRead::Keys { keys }
        }
        (kept, _) => kept,
    }
}

/// An insert that fails takes its `_id` out of what is kept: kept, undoing it would delete a document already there.
#[must_use]
pub fn without_ids(kept: BeforeRead, ids: &[Json]) -> BeforeRead {
    match kept {
        BeforeRead::Documents { docs } if !ids.is_empty() => {
            let failed: HashSet<String> = ids.iter().map(same_value_key).collect();
            BeforeRead::Documents {
                docs: docs.into_iter().filter(|each| !failed.contains(&same_value_key(&each.id))).collect(),
            }
        }
        kept => kept,
    }
}

fn bytes_of(read: &BeforeRead) -> f64 {
    match read {
        BeforeRead::Documents { docs } => docs.iter().map(|each| each.size).sum(),
        BeforeRead::Keys { keys } => keys
            .iter()
            .map(|each| base64_bytes(&each.key) + base64_bytes(each.before.as_ref().map_or("", |image| &image.dump)))
            .sum(),
        BeforeRead::Failed { .. } => 0.0,
    }
}

/// Why what was read is too large for the undo history: `more than 10,000 documents`, `more than 20 MB`.
#[must_use]
pub fn over_limit_reason(read: &BeforeRead, settings: &UndoSettings) -> Option<String> {
    let (count, unit) = match read {
        BeforeRead::Failed { .. } => return None,
        BeforeRead::Documents { docs } => (docs.len(), "document"),
        BeforeRead::Keys { keys } => (keys.len(), "key"),
    };
    #[allow(clippy::cast_precision_loss)]
    if count as f64 > settings.max_documents_per_operation {
        return Some(record_text::more_than_count(settings.max_documents_per_operation, unit));
    }
    (bytes_of(read) > settings.max_operation_bytes)
        .then(|| record_text::more_than_size(js_round(settings.max_operation_bytes / MEGABYTE)))
}

/// Whether a filter, as the user wrote it, is a document with no field.
fn is_empty_filter(keeps: &Keeps) -> bool {
    match keeps {
        Keeps::Filter { filter, written, .. } => {
            written.as_ref().unwrap_or(filter).as_object().is_some_and(serde_json::Map::is_empty)
        }
        _ => false,
    }
}

/// The question asked when what is kept turns out too large or cannot be read: go on without undo, or close.
#[must_use]
pub fn without_undo_question(args: &RecordArgs, read: &BeforeRead, reason: Option<&str>) -> Outcome {
    let action = args.action.as_deref().unwrap_or(record_text::CONTINUE);
    let text = match read {
        BeforeRead::Failed { error } => record_text::keys_not_kept(error),
        BeforeRead::Keys { .. } => record_text::too_many_keys(reason.unwrap_or_default()),
        BeforeRead::Documents { .. } => record_text::too_many_documents(reason.unwrap_or_default()),
    };
    let name = match &args.keeps {
        Keeps::Filter { collection, .. } => collection.as_str(),
        _ => "",
    };
    let fields = if is_empty_filter(&args.keeps) {
        vec![Field::Text(TextField {
            key: "confirmName".to_owned(),
            label: type_to_confirm(name),
            default: None,
            placeholder: None,
            secret: None,
            selection: None,
            rules: Some(vec![TextRule::Equals { value: name.to_owned(), message: type_to_confirm(name) }]),
        })]
    } else {
        vec![]
    };
    ask(Question {
        title: record_text::question(action),
        text: Some(text),
        button: record_text::without_undo(action),
        fields,
        element: None,
        about: None,
        key: None,
    })
}

/// A plan of no step: the runner learns from its `undo` whether the write is recorded.
fn decided(title: &str, undo: Undo) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo,
        publishes: false,
        after: vec![],
    })
}

fn cannot(title: &str, cannot: String) -> Outcome {
    decided(title, Undo::Cannot { cannot })
}

/// The connection of the target, or an empty one.
fn target_connection(context: &Context) -> ConnectionId {
    context.target.connection().cloned().unwrap_or_else(|| ConnectionId::from(""))
}

fn keep_args(context: &Context, keeps: &Keeps, settings: &UndoSettings) -> Json {
    to_json(&KeepArgs::Before {
        connection: target_connection(context),
        keeps: keeps.clone(),
        limit: settings.max_documents_per_operation + 1.0,
    })
}

/// What was learned before the steps: an outcome to return, or what was read.
enum Before {
    Outcome(Outcome),
    Read(BeforeRead),
}

/// Before the steps: read what `keeps` names, ask when it is too large, and say whether the write is recorded.
fn before(context: &Context, answers: &Answers, args: &RecordArgs, settings: &UndoSettings) -> Before {
    let read = given_images(&args.keeps).or_else(|| answers.get("before").and_then(before_read_of));
    let Some(read) = read else {
        return Before::Outcome(need_read("before", KEEP_READ, keep_args(context, &args.keeps, settings)));
    };
    let reason = over_limit_reason(&read, settings);
    if matches!(read, BeforeRead::Failed { .. }) || reason.is_some() {
        if answers.get("withoutUndo") != Some(&Json::Bool(true)) {
            return Before::Outcome(without_undo_question(args, &read, reason.as_deref()));
        }
        let why = match &read {
            BeforeRead::Failed { error } => record_text::keys_not_kept(error),
            _ => reason.unwrap_or_default(),
        };
        return Before::Outcome(cannot(&args.title, why));
    }
    Before::Read(read)
}

fn keeps_database(keeps: &Keeps) -> &str {
    match keeps {
        Keeps::Filter { database, .. } | Keeps::Ids { database, .. } | Keeps::Inserted { database, .. } => database,
        _ => "",
    }
}

fn keeps_collection(keeps: &Keeps) -> &str {
    match keeps {
        Keeps::Filter { collection, .. } | Keeps::Ids { collection, .. } | Keeps::Inserted { collection, .. } => {
            collection
        }
        _ => "",
    }
}

/// The database and the collection of a write to documents: the target's, or what `keeps` names.
fn documents_place(context: &Context, keeps: &Keeps) -> (String, String) {
    match &context.target {
        Target::Collection { database, collection, .. } => (database.clone(), collection.clone()),
        _ => (keeps_database(keeps).to_owned(), keeps_collection(keeps).to_owned()),
    }
}

/// The ids or keys to read again after the write.
fn after_args(context: &Context, args: &RecordArgs, read: &BeforeRead) -> Json {
    let connection = target_connection(context);
    let after = match read {
        BeforeRead::Keys { keys } => KeepArgs::After {
            connection,
            database: KeepDatabase::Number(match &context.target {
                Target::RedisDatabase { database, .. } | Target::Key { database, .. } => *database,
                _ => 0,
            }),
            collection: None,
            ids: None,
            keys: Some(keys.iter().map(|each| each.key.clone()).collect()),
        },
        _ => {
            let (database, collection) = documents_place(context, &args.keeps);
            let ids = match read {
                BeforeRead::Documents { docs } => docs.iter().map(|each| each.id.clone()).collect(),
                _ => vec![],
            };
            KeepArgs::After {
                connection,
                database: KeepDatabase::Name(database),
                collection: Some(collection),
                ids: Some(ids),
                keys: None,
            }
        }
    };
    to_json(&after)
}

/// The records of the write: what was read before, with the fingerprints read after.
#[must_use]
pub fn candidates_of(read: &BeforeRead, after: &AfterRead) -> Candidates {
    match read {
        BeforeRead::Keys { keys } => {
            let now: HashMap<&str, _> = match after {
                AfterRead::Keys { keys } => keys.iter().map(|each| (each.key.as_str(), &each.after)).collect(),
                AfterRead::Documents { .. } => HashMap::new(),
            };
            Candidates::Keys {
                keys: keys
                    .iter()
                    .map(|each| KeyCandidate {
                        key: each.key.clone(),
                        before: each.before.clone(),
                        before_fingerprint: each.before_fingerprint.clone(),
                        after: now.get(each.key.as_str()).and_then(|after| (*after).clone()),
                    })
                    .collect(),
            }
        }
        BeforeRead::Documents { docs } => {
            let now: HashMap<String, _> = match after {
                AfterRead::Documents { docs } => {
                    docs.iter().map(|each| (same_value_key(&each.id), &each.after)).collect()
                }
                AfterRead::Keys { .. } => HashMap::new(),
            };
            Candidates::Documents {
                docs: docs
                    .iter()
                    .map(|each| DocumentCandidate {
                        id: each.id.clone(),
                        before: each.before.clone(),
                        before_fingerprint: each.before_fingerprint.clone(),
                        after: now.get(&same_value_key(&each.id)).and_then(|after| (*after).clone()),
                    })
                    .collect(),
            }
        }
        BeforeRead::Failed { .. } => Candidates::Documents { docs: vec![] },
    }
}

/// A whole number in base 36, as `Number.prototype.toString(36)` writes it.
fn base36(value: f64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mut value = value.max(0.0) as u64;
    let mut written = Vec::new();
    loop {
        written.push(char::from(DIGITS[usize::try_from(value % 36).unwrap_or(0)]));
        value /= 36;
        if value == 0 {
            break;
        }
    }
    written.iter().rev().collect()
}

/// The operation as the index lists it; its size is filled once its file is written.
#[must_use]
pub fn entry_of(context: &Context, args: &RecordArgs, kept: &Kept) -> Option<UndoEntry> {
    let connection = write_connection(context)?;
    let place = match &context.target {
        Target::RedisDatabase { database, .. } | Target::Key { database, .. } => {
            UndoPlace::Redis { database: *database }
        }
        _ => {
            let (database, collection) = documents_place(context, &args.keeps);
            UndoPlace::Mongodb { database, collection }
        }
    };
    Some(UndoEntry {
        id: args.id.clone().unwrap_or_else(|| OperationId(base36(context.now))),
        time: context.now,
        connection: connection.saved.id.clone(),
        connection_name: connection.saved.name.clone(),
        title: operation_title(&args.title),
        inserted: kept.inserted,
        updated: kept.updated,
        deleted: kept.deleted,
        size: 0,
        undone: None,
        undo_of: args.undo_of.clone(),
        place,
    })
}

/// `<data folder>/undo/<id>.json.gz`, with the separator of the system.
#[must_use]
pub fn operation_path(context: &Context, id: &OperationId) -> String {
    let separator = if context.platform == Platform::Windows { "\\" } else { "/" };
    [context.state.app.data_folder.as_str(), "undo", &entry_file_name(id)].join(separator)
}

/// After the steps: the plan that writes the operation's file, then adds it to the index; none when nothing is kept.
fn save(context: &Context, answers: &Answers, args: &RecordArgs, read: &BeforeRead) -> Outcome {
    let Some(after) = answers.get("after").and_then(after_read_of) else {
        return need_read("after", KEEP_READ, after_args(context, args, read));
    };
    let kept = kept_records(&candidates_of(read, &after));
    let entry = if is_nothing_kept(&kept) { None } else { entry_of(context, args, &kept) };
    let Some(entry) = entry else {
        return cannot(&args.title, record_text::RECORD_CANNOT_UNDO.to_owned());
    };
    run(Plan {
        title: entry.title.clone(),
        steps: vec![
            app_step(
                "undo.write-operation",
                json!({ "operation": entry.id, "records": records_json(&kept.records) }),
                record_text::write_file(&operation_path(context, &entry.id)),
            ),
            app_step(
                "undo.add-operation",
                json!({ "entry": to_json(&entry) }),
                record_text::add_operation(&entry.title),
            ),
        ],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: record_text::RECORD_CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Start { feature: FeatureId::from("undo.limits"), target: Target::App, args: None }],
    })
}

/// Feature: undo.record.
///
/// # Errors
/// When a `datardo.undo` setting is not declared, which a test rules out.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(args) = record_args_of(answers) else {
        return Ok(cannot("", record_text::OFF.to_owned()));
    };
    let settings = undo_settings(&context.state.settings)?;
    let Some(connection) = write_connection(context) else {
        return Ok(cannot(&args.title, record_text::OFF.to_owned()));
    };
    let note = undo_note(connection, &Undo::Keeps { keeps: keeps_json(&args.keeps) }, args.count, &settings);
    if !note.recorded {
        return Ok(cannot(&args.title, note.line));
    }
    let read = match before(context, answers, &args, &settings) {
        Before::Outcome(outcome) => return Ok(outcome),
        Before::Read(read) => read,
    };
    if let BeforeRead::Failed { error } = &read {
        return Ok(cannot(&args.title, record_text::keys_not_kept(error)));
    }
    let Some(wrote) = answers.get("wrote") else {
        return Ok(decided(&args.title, Undo::Keeps { keeps: to_json(&read) }));
    };
    let kept = with_generated_ids(without_ids(read, &ids_of_wrote(wrote, "failedIds")), &args.keeps, wrote);
    if let BeforeRead::Failed { error } = &kept {
        return Ok(cannot(&args.title, record_text::keys_not_kept(error)));
    }
    Ok(save(context, answers, &args, &kept))
}

/// Feature: undo.record.
pub const RECORD: OperationFeature = OperationFeature { id: "undo.record", plan };

fn ids_of_wrote(wrote: &Json, name: &str) -> Vec<Json> {
    wrote.get(name).and_then(Json::as_array).cloned().unwrap_or_default()
}

/// An insert keeps also the `_id`s the server gave to the documents that had none, from the replies of its steps.
fn with_generated_ids(kept: BeforeRead, keeps: &Keeps, wrote: &Json) -> BeforeRead {
    let generated = ids_of_wrote(wrote, "insertedIds");
    if !matches!(keeps, Keeps::Inserted { .. }) || generated.is_empty() {
        return kept;
    }
    let images = BeforeRead::Documents { docs: generated.iter().map(inserted_image).collect() };
    with_images(kept, images)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::undo::reads::keep::{KeyImageRead, after_requests, before_requests};
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, assert_match, cache, changed, context_of, default_undo, keys_target, local,
        orders_target, outcome_of, plan_of, with_args, with_settings,
    };
    use crate::undo::types::KeyImage;
    use datardo_shared::engine_request::ConnectionRequest;
    use datardo_shared::json::js_number;
    use datardo_shared::state::undo::initial_undo_state;

    const ORDER: &str = "b3JkZXJzOjQy";

    fn image(id: i64, size: f64, before: Option<Json>) -> DocumentImage {
        DocumentImage { id: json!(id), before, before_fingerprint: None, size }
    }

    fn plain(id: i64, size: f64) -> DocumentImage {
        image(id, size, Some(json!({ "_id": id, "status": "a" })))
    }

    fn documents(count: i64, size: f64) -> BeforeRead {
        BeforeRead::Documents { docs: (0..count).map(|index| plain(index, size)).collect() }
    }

    fn empty() -> Keeps {
        Keeps::Filter { database: "shop".into(), collection: "orders".into(), filter: json!({}), written: None }
    }

    fn old() -> Keeps {
        Keeps::Filter {
            database: "shop".into(),
            collection: "orders".into(),
            filter: json!({ "status": "old" }),
            written: None,
        }
    }

    struct Recording {
        keeps: Keeps,
        count: f64,
        action: Option<&'static str>,
        title: String,
        target: Target,
        connections: Vec<ConnectionView>,
        stored: Json,
    }

    fn recording(keeps: Keeps) -> Recording {
        Recording {
            keeps,
            count: 1.0,
            action: None,
            title: "Update many in shop.orders".to_owned(),
            target: orders_target(),
            connections: vec![local(), cache()],
            stored: json!({}),
        }
    }

    fn record(recording: Recording, answers: &Json) -> Decided<Outcome> {
        let mut state = with_settings(app_state_with(initial_undo_state(), &recording.connections), &recording.stored);
        state.app.data_folder = "D:\\data".to_owned();
        let mut args = json!({ "title": recording.title, "keeps": keeps_json(&recording.keeps), "count": recording.count, "id": "op-7" });
        if let (Some(action), Some(fields)) = (recording.action, args.as_object_mut()) {
            fields.insert("action".to_owned(), json!(action));
        }
        plan(&context_of("undo.record", state, NOW, recording.target), &with_args(args, answers))
    }

    fn cannot(outcome: Decided<Outcome>) -> Option<String> {
        let result = plan_of(outcome);
        assert!(result.steps.is_empty());
        match result.undo {
            Undo::Cannot { cannot } => Some(cannot),
            Undo::Keeps { .. } => None,
        }
    }

    fn words(requests: &[ConnectionRequest]) -> Vec<String> {
        requests
            .iter()
            .filter_map(|each| match &each.request {
                datardo_shared::engine_request::EngineRequest::Redis(request) => {
                    request.command.first().and_then(|word| word.as_text()).map(str::to_owned)
                }
                datardo_shared::engine_request::EngineRequest::Mongodb(_) => None,
            })
            .collect()
    }

    mod undo_record {
        use super::*;

        #[test]
        fn records_nothing_when_the_history_is_off_the_connection_read_only_or_not_keeping_it_or_over_the_limit() {
            let off = Recording { stored: json!({ "datardo.undo.enabled": false }), ..recording(old()) };
            assert!(cannot(record(off, &json!({}))).is_some());
            let read_only =
                Recording { connections: vec![changed(&local(), &json!({ "readOnly": true }))], ..recording(old()) };
            assert!(cannot(record(read_only, &json!({}))).is_some());
            let not_kept =
                Recording { connections: vec![changed(&local(), &json!({ "keepsUndo": false }))], ..recording(old()) };
            assert_eq!(
                cannot(record(not_kept, &json!({}))).as_deref(),
                Some("The undo history is off for this connection: this can't be undone.")
            );
            let over = Recording { count: 10_001.0, ..recording(old()) };
            assert_eq!(
                cannot(record(over, &json!({}))).as_deref(),
                Some("This can't be undone: the undo history keeps operations of up to 10,000 documents.")
            );
        }

        #[test]
        fn keeps_the_image_read_first_a_document_or_a_key_read_twice_keeps_its_value_before_the_first_step() {
            let first = BeforeRead::Documents { docs: vec![image(1, 100.0, Some(json!({ "_id": 1, "v": 1 })))] };
            let second = BeforeRead::Documents {
                docs: vec![image(1, 100.0, Some(json!({ "_id": 1, "v": 2 }))), plain(2, 100.0)],
            };
            assert_eq!(
                with_images(first, second),
                BeforeRead::Documents {
                    docs: vec![image(1, 100.0, Some(json!({ "_id": 1, "v": 1 }))), plain(2, 100.0)]
                }
            );
            let key_first = BeforeRead::Keys {
                keys: vec![KeyImageRead {
                    key: ORDER.into(),
                    before: Some(KeyImage { dump: "AA==".into(), pttl: -1.0, type_: "string".into() }),
                    before_fingerprint: None,
                }],
            };
            let key_again = BeforeRead::Keys {
                keys: vec![KeyImageRead { key: ORDER.into(), before: None, before_fingerprint: None }],
            };
            assert_eq!(with_images(key_first.clone(), key_again), key_first);
        }

        #[test]
        fn keeps_a_document_the_write_inserts_as_its_id_only_without_reading_it() {
            let inserted =
                Keeps::Inserted { database: "shop".into(), collection: "orders".into(), ids: vec![json!(41)] };
            let result = plan_of(record(recording(inserted), &json!({})));
            let Undo::Keeps { keeps } = &result.undo else { unreachable!("it keeps") };
            assert_match(
                keeps,
                &json!({ "kind": "documents", "docs": [{ "id": 41, "before": null, "beforeFingerprint": null }] }),
            );
            assert!(keeps["docs"][0]["size"].is_number());
        }

        #[test]
        fn records_10_000_documents_and_not_10_001_more_than_10_000_documents() {
            assert_eq!(over_limit_reason(&documents(10_000, 100.0), &default_undo()), None);
            assert_eq!(
                over_limit_reason(&documents(10_001, 100.0), &default_undo()).as_deref(),
                Some("more than 10,000 documents")
            );
        }

        #[test]
        fn records_no_documents_of_more_than_20_mb_and_counts_the_dumps_and_the_names_of_keys() {
            assert_eq!(
                over_limit_reason(&documents(21, MEGABYTE), &default_undo()).as_deref(),
                Some("more than 20 MB")
            );
            // `btoa('x'.repeat(21 * megabyte))`: each three `x` are `eHh4`.
            let big = BeforeRead::Keys {
                keys: vec![KeyImageRead {
                    key: ORDER.into(),
                    before: Some(KeyImage { dump: "eHh4".repeat(7_340_032), pttl: -1.0, type_: "string".into() }),
                    before_fingerprint: None,
                }],
            };
            assert_eq!(over_limit_reason(&big, &default_undo()).as_deref(), Some("more than 20 MB"));
        }

        #[test]
        fn asks_update_without_the_possibility_to_undo_when_the_documents_turn_out_to_take_25_mb() {
            let answers = json!({ "before": to_json(&documents(25, MEGABYTE)) });
            let update = || Recording { action: Some("Update"), ..recording(old()) };
            assert_match(
                &outcome_of(record(update(), &answers)),
                &json!({
                    "kind": "ask",
                    "question": {
                        "title": "Update without the possibility to undo?",
                        "button": "Update without undo",
                        "fields": [],
                    },
                }),
            );
            let mut yes = answers.clone();
            yes["withoutUndo"] = json!(true);
            assert_eq!(cannot(record(update(), &yes)).as_deref(), Some("more than 20 MB"));
        }

        #[test]
        fn asks_type_orders_to_confirm_for_a_delete_many_with_an_empty_filter_that_passes_a_limit() {
            let delete = Recording { action: Some("Delete"), ..recording(empty()) };
            let outcome = outcome_of(record(delete, &json!({ "before": to_json(&documents(25, MEGABYTE)) })));
            assert_match(
                &outcome,
                &json!({
                    "kind": "ask",
                    "question": {
                        "title": "Delete without the possibility to undo?",
                        "button": "Delete without undo",
                        "fields": [{
                            "kind": "text",
                            "key": "confirmName",
                            "label": "Type orders to confirm",
                            "rules": [{ "kind": "equals", "value": "orders" }],
                        }],
                    },
                }),
            );
        }

        #[test]
        fn asks_with_no_field_for_the_filter_status_old_nor_for_id_exists_true() {
            for filter in [json!({ "status": "old" }), json!({ "_id": { "$exists": true } })] {
                let keeps =
                    Keeps::Filter { database: "shop".into(), collection: "orders".into(), filter, written: None };
                let delete = Recording { action: Some("Delete"), ..recording(keeps) };
                assert_match(
                    &outcome_of(record(delete, &json!({ "before": to_json(&documents(10_001, 100.0)) }))),
                    &json!({ "question": { "fields": [] } }),
                );
            }
        }

        #[test]
        fn has_the_field_when_the_filter_written_is_though_the_filter_sent_names_a_field() {
            let keeps = Keeps::Filter {
                database: "shop".into(),
                collection: "people".into(),
                filter: json!({ "note": { "$exists": true } }),
                written: Some(json!({})),
            };
            let remove = Recording { action: Some("Remove"), ..recording(keeps) };
            assert_match(
                &outcome_of(record(remove, &json!({ "before": to_json(&documents(10_001, 100.0)) }))),
                &json!({
                    "question": {
                        "title": "Remove without the possibility to undo?",
                        "fields": [{ "label": "Type people to confirm" }],
                    },
                }),
            );
        }

        #[test]
        fn never_has_the_field_when_keeping_documents_by_their_ids_or_keys() {
            let ids = Keeps::Ids { database: "shop".into(), collection: "orders".into(), ids: vec![json!(1)] };
            let delete = Recording { action: Some("Delete"), ..recording(ids) };
            assert_match(
                &outcome_of(record(delete, &json!({ "before": to_json(&documents(10_001, 100.0)) }))),
                &json!({ "question": { "fields": [] } }),
            );
            let keys = Keeps::Keys { database: 0, keys: vec![ORDER.into()] };
            let delete = Recording { action: Some("Delete"), target: keys_target(), ..recording(keys) };
            let failed = record(delete, &json!({ "before": { "kind": "failed", "error": "NOPERM" } }));
            assert_match(
                &outcome_of(failed),
                &json!({
                    "kind": "ask",
                    "question": { "text": "The keys can't be kept for the undo history: NOPERM", "fields": [] },
                }),
            );
        }

        #[test]
        fn reads_dump_pttl_and_type_of_a_key_before_the_write_and_dump_and_pttl_after_it() {
            let keys = Keeps::Keys { database: 0, keys: vec![ORDER.into()] };
            let keep = Recording { target: keys_target(), ..recording(keys.clone()) };
            assert_match(
                &outcome_of(record(keep, &json!({}))),
                &json!({ "kind": "read", "need": { "key": "before", "read": KEEP_READ } }),
            );
            assert_eq!(words(&before_requests(&"c-cache".into(), &keys, 10_001.0)), ["DUMP", "PTTL", "TYPE"]);
            let after = KeepArgs::After {
                connection: "c-cache".into(),
                database: KeepDatabase::Number(0),
                collection: None,
                ids: None,
                keys: Some(vec![ORDER.into()]),
            };
            assert_eq!(words(&after_requests(&after)), ["DUMP", "PTTL"]);
        }

        #[test]
        fn records_nothing_for_a_write_that_changed_nothing() {
            let before = BeforeRead::Documents {
                docs: vec![DocumentImage { before_fingerprint: Some("same".into()), ..plain(1, 100.0) }],
            };
            let answers = json!({
                "before": to_json(&before),
                "wrote": { "failedIds": [] },
                "after": { "kind": "documents", "docs": [{ "id": 1, "after": "same" }] },
            });
            assert!(cannot(record(recording(old()), &answers)).is_some());
        }

        #[test]
        fn writes_the_file_then_lists_the_operation_with_its_title_cut_to_300_characters_and_its_numbers() {
            let before = BeforeRead::Documents {
                docs: vec![DocumentImage { before_fingerprint: Some("a".into()), ..plain(1, 100.0) }],
            };
            let answers = json!({
                "before": to_json(&before),
                "wrote": { "failedIds": [] },
                "after": { "kind": "documents", "docs": [{ "id": 1, "after": "b" }] },
            });
            let title = "x".repeat(301);
            let result = plan_of(record(Recording { title: title.clone(), ..recording(old()) }, &answers));
            let actions: Vec<&str> = result
                .steps
                .iter()
                .filter_map(|step| match step {
                    datardo_shared::feature::Step::App(step) => Some(step.action.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(actions, ["undo.write-operation", "undo.add-operation"]);
            assert_eq!(result.steps[0].text(), "write D:\\data\\undo\\op-7.json.gz");
            let datardo_shared::feature::Step::App(add) = &result.steps[1] else { unreachable!("an app step") };
            assert_match(
                &add.args,
                &json!({
                    "entry": {
                        "id": "op-7",
                        "time": js_number(NOW),
                        "connection": "c-local",
                        "title": operation_title(&title),
                        "inserted": 0,
                        "updated": 1,
                        "deleted": 0,
                    },
                }),
            );
            assert_eq!(operation_title(&title), format!("{}…", "x".repeat(299)));
            assert_eq!(operation_title(&"x".repeat(300)), "x".repeat(300));
            assert_json(
                &result.after,
                &json!([{ "kind": "start", "feature": "undo.limits", "target": { "kind": "app" } }]),
            );
        }

        #[test]
        fn never_keeps_an_insert_that_failed_on_an_existing_id() {
            let inserted =
                Keeps::Inserted { database: "shop".into(), collection: "orders".into(), ids: vec![json!(1), json!(2)] };
            assert_match(
                &outcome_of(record(recording(inserted), &json!({ "wrote": { "failedIds": [1] } }))),
                &json!({ "kind": "read", "need": { "key": "after", "args": { "ids": [2] } } }),
            );
        }

        #[test]
        fn keeps_also_the_ids_the_server_gave_to_inserted_documents_that_had_none_from_the_replies() {
            let given = json!({ "$oid": "6afe48bc6ece4e0d19cc4293" });
            let inserted =
                Keeps::Inserted { database: "shop".into(), collection: "orders".into(), ids: vec![json!(41)] };
            let outcome = record(
                Recording { count: 2.0, ..recording(inserted) },
                &json!({ "wrote": { "failedIds": [], "insertedIds": [given] } }),
            );
            assert_match(
                &outcome_of(outcome),
                &json!({ "kind": "read", "need": { "key": "after", "args": { "ids": [41, given] } } }),
            );
        }
    }
}
