//! Ported from `src/features/field/types.ts`
//! What the column actions share: the column and the collection they were started on, the filter of the query bar,
//! the counts they read, whether their write will be recorded, and the steps they send. The three operations ask,
//! count, confirm and then write as **Update many** does (field.md, "Common to the three operations").

use super::text;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::types::makers_of;
use crate::nav::types::start_args;
use crate::runner::step_text::{StepToWrite, step_text};
use crate::schema::types::wrapper_key;
use crate::undo::note::undo_note;
use crate::undo::types::undo_settings;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Danger, Decided, EngineStep, Level, Outcome, Undo, need_read, refuse,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{is_js_space, js_trim, string_to_number, utf16_length, utf16_slice};
use datardo_shared::json::{Json, JsonObject, js_number, json_bytes};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A document of JSON: an object that is not an array.
pub type JsonDocument = JsonObject;

/// A field's dotted name: `address.city` (glossary, "field path").
pub type FieldPath = String;

/// The document a value is, when it is a document of JSON (not an array, not bytes).
#[must_use]
pub fn document_of(value: &Json) -> Option<&JsonDocument> {
    value.as_object().filter(|_| json_bytes(value).is_none())
}

/// Whether a value is a document of JSON (not an array, not bytes).
#[must_use]
pub fn is_document(value: &Json) -> bool {
    document_of(value).is_some()
}

/// Whether a filter read is a document: an object that is not a value of a BSON type (`{ $numberInt: "5" }`).
fn filter_document(value: &Json) -> Option<&JsonDocument> {
    document_of(value).filter(|_| wrapper_key(Some(value)).is_none())
}

const NUMBER_WRAPPERS: [&str; 4] = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"];

/// A number of canonical Extended JSON (`{ "$numberInt": "3" }`) or of plain JSON; `None` otherwise.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    let value = value?;
    if let Json::Number(number) = value {
        return number.as_f64();
    }
    let document = document_of(value)?;
    let digits = NUMBER_WRAPPERS.iter().find_map(|name| document.get(*name).and_then(Json::as_str))?;
    let number = string_to_number(digits);
    (!number.is_nan()).then_some(number)
}

/// The filter of the query bar, as `query.parse` read it in the caller: nothing typed, a value, or the parse error. The
/// same shape `chart.filter-from-mark` is given.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ParsedText {
    /// Nothing typed.
    Empty,
    /// A value.
    Value {
        /// The value read.
        value: Json,
    },
    /// The parse error.
    Invalid {
        /// Why the text is not a value.
        message: String,
    },
}

/// The column and the collection a column action was started on.
#[derive(Clone, PartialEq, Debug)]
pub struct FieldPlace {
    /// The connection.
    pub connection: ConnectionView,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The field path of the column: `items.sku` for the column `items[].sku`.
    pub field: FieldPath,
    /// For a field of the elements of an expanded array, the field path of that array: `items`.
    pub array: Option<FieldPath>,
    /// Whether the collection is a view.
    pub view: bool,
    /// The filter of the query bar, read.
    pub filter: ParsedText,
    /// The filter as written in the query bar, for the title of the undo history.
    pub written: String,
}

/// The filter given: text of the query bar, read in mongosh syntax as `query.parse` reads it, or what `query.parse` read
/// already.
fn parsed_of(value: Option<&Json>, makers: &mut Makers<'_>) -> ParsedText {
    let Some(value) = value else {
        return ParsedText::Empty;
    };
    if let Json::String(written) = value {
        if js_trim(written).is_empty() {
            return ParsedText::Empty;
        }
        return match value_of(written, makers) {
            Ok(value) => ParsedText::Value { value },
            Err(error) => ParsedText::Invalid { message: error.message },
        };
    }
    if let Some(fields) = document_of(value) {
        // What `query.parse` read: a value missing from it is `undefined` in TypeScript, which no check takes for a
        // filter, as `null`.
        match fields.get("kind").and_then(Json::as_str) {
            Some("empty") => return ParsedText::Empty,
            Some("value") => return ParsedText::Value { value: fields.get("value").cloned().unwrap_or(Json::Null) },
            Some("invalid") => {
                let message = fields.get("message").and_then(Json::as_str).unwrap_or_default().to_owned();
                return ParsedText::Invalid { message };
            }
            _ => {}
        }
    }
    ParsedText::Value { value: value.clone() }
}

fn text_of<'a>(fields: &'a JsonObject, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str).filter(|value| !value.is_empty())
}

/// The place a column action was started on, from its arguments: `{ connection, database, collection, field, array?,
/// view?, filter, written? }`, where `filter` is the text of the query bar, or what `query.parse` read from it. The
/// connection, database and collection fall back to the target. `None` when the connection is not a saved one.
#[must_use]
pub fn place_of(context: &Context, answers: &Answers) -> Option<FieldPlace> {
    let args = start_args(answers);
    let target = match &context.target {
        Target::Collection { connection, database, collection } => Some((connection, database, collection)),
        _ => None,
    };
    let id = text_of(&args, "connection").or_else(|| target.map(|(connection, _, _)| connection.as_str()))?;
    let connection = context.state.connections.saved.iter().find(|each| each.saved.id == id)?;
    let field = text_of(&args, "field")?;
    let written = text_of(&args, "written").map_or_else(
        || args.get("filter").and_then(Json::as_str).map(|filter| js_trim(filter).to_owned()).unwrap_or_default(),
        str::to_owned,
    );
    Some(FieldPlace {
        connection: connection.clone(),
        database: text_of(&args, "database")
            .map(str::to_owned)
            .or_else(|| target.map(|(_, database, _)| database.clone()))
            .unwrap_or_default(),
        collection: text_of(&args, "collection")
            .map(str::to_owned)
            .or_else(|| target.map(|(_, _, collection)| collection.clone()))
            .unwrap_or_default(),
        field: field.to_owned(),
        array: text_of(&args, "array").map(str::to_owned),
        view: args.get("view") == Some(&Json::Bool(true)),
        filter: parsed_of(args.get("filter"), &mut makers_of(context)),
        written,
    })
}

/// The refusal codes a check raises, written whole by each feature (R4.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GuardCodes {
    /// On a read-only connection.
    pub read_only: &'static str,
    /// On a view.
    pub view: &'static str,
    /// With a filter that does not parse.
    pub invalid_filter: &'static str,
}

/// The refusals every column action makes first: a read-only connection, a view, a filter that does not parse.
#[must_use]
pub fn guard(place: &FieldPlace, codes: GuardCodes) -> Option<Outcome> {
    if place.connection.saved.read_only {
        return Some(refuse(codes.read_only, text::read_only(&place.connection.saved.name)));
    }
    if place.view {
        return Some(refuse(codes.view, text::VIEW));
    }
    let invalid = match &place.filter {
        ParsedText::Empty => false,
        ParsedText::Invalid { .. } => true,
        ParsedText::Value { value } => filter_document(value).is_none(),
    };
    invalid.then(|| refuse(codes.invalid_filter, text::INVALID_FILTER))
}

/// The user's filter as a document: `{}` when nothing is typed.
#[must_use]
pub fn filter_of(place: &FieldPlace) -> JsonDocument {
    match &place.filter {
        ParsedText::Value { value } => filter_document(value).cloned().unwrap_or_default(),
        _ => JsonDocument::new(),
    }
}

/// Whether the filter of the query bar is empty: `{}` once parsed, blank text included (D39).
#[must_use]
pub fn is_empty_filter(place: &FieldPlace) -> bool {
    filter_of(place).is_empty()
}

/// `<scope>`: *of people* for an empty filter, *matching the filter* otherwise.
#[must_use]
pub fn scope_of(place: &FieldPlace) -> String {
    text::scope(&place.collection, is_empty_filter(place))
}

/// The column as the table names it: `items[].sku` for a field of the elements of `items`, the field otherwise.
#[must_use]
pub fn label_of(place: &FieldPlace) -> String {
    match &place.array {
        None => place.field.clone(),
        #[allow(clippy::cast_precision_loss)]
        Some(array) => {
            let rest = utf16_slice(&place.field, utf16_length(array) as f64, utf16_length(&place.field) as f64);
            format!("{array}[]{rest}")
        }
    }
}

/// The time limit of each count, in ms (the cards' 60,000).
pub const COUNT_TIME_LIMIT_MS: u64 = 60_000;

/// The read of how many documents match `filter`, exactly (`query.count`), under `key`. `query.count` takes the filter
/// as text, so the filter is written in mongosh syntax, which `query.parse` reads back with its types.
#[must_use]
pub fn count_need(context: &Context, place: &FieldPlace, key: &str, filter: &JsonDocument) -> Outcome {
    let args = json!({
        "connection": place.connection.saved.id,
        "database": place.database,
        "collection": place.collection,
        "filter": mongosh_value(&Json::Object(filter.clone()), WHOLE_VALUE),
        "at": js_number(context.now),
        "kind": "collection",
        "exact": true,
    });
    need_read(key, "query.count", args)
}

/// The count read under `key`, a number or `{ count }`; `None` while it was not read.
#[must_use]
pub fn count_of(answers: &Answers, key: &str) -> Option<f64> {
    let count = answers.get(key);
    match count.and_then(document_of) {
        Some(document) => number_of(document.get("count")),
        None => number_of(count),
    }
}

/// The two buttons of a confirmation: with a filter, and with an empty filter.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Buttons {
    /// With a filter.
    pub some: &'static str,
    /// With an empty filter.
    pub all: &'static str,
}

/// The danger of a column action (D39): *destructive*, asking the name of the collection, when the filter of the query
/// bar is empty and the write will not be recorded; *confirm* otherwise. With an empty filter the confirmation says so
/// and its button is **`<Action>` in all**.
#[must_use]
pub fn danger_of(place: &FieldPlace, lines: &[String], recorded: bool, buttons: Buttons) -> Danger {
    if !is_empty_filter(place) {
        return Danger::Confirm { text: lines.join("\n"), button: buttons.some.to_owned() };
    }
    let mut all = lines.to_vec();
    all.push(text::EMPTY_FILTER.to_owned());
    let all = all.join("\n");
    if recorded {
        Danger::Confirm { text: all, button: buttons.all.to_owned() }
    } else {
        Danger::Destructive { text: all, button: buttons.all.to_owned(), name: place.collection.clone() }
    }
}

/// The collection as the text of a step names it.
fn target_of(place: &FieldPlace) -> Target {
    Target::Collection {
        connection: place.connection.saved.id.clone(),
        database: place.database.clone(),
        collection: place.collection.clone(),
    }
}

/// How long the write may take, in ms (Datardo's choice: as long as the counts before it).
pub const WRITE_TIME_LIMIT_MS: u64 = 60_000;

/// `db.people.updateMany(<filter>, <update>)`, as the confirmation shows it and the Log records it.
#[must_use]
pub fn update_many_step(place: &FieldPlace, filter: &JsonDocument, update: Json) -> EngineStep {
    let request = EngineRequest::Mongodb(MongoRequest {
        database: place.database.clone(),
        collection: Some(place.collection.clone()),
        method: "updateMany".to_owned(),
        arguments: vec![Json::Object(filter.clone()), update],
        limit: None,
        time_limit_ms: Some(WRITE_TIME_LIMIT_MS),
        session: None,
    });
    let text = step_text(StepToWrite::Engine(&request), Some(&target_of(place)));
    EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: ConnectionId::from(place.connection.saved.id.as_str()),
        request,
        writes: true,
        fed: None,
    }
}

/// The app action that renames or drops a field in the columns' layout of a collection (`field.layout-follows`).
pub const LAYOUT_ACTION: &str = "table.rename-in-layout";

/// The app step that makes the columns' layout follow the field: renamed to `to`, or dropped without it.
#[must_use]
pub fn layout_step(place: &FieldPlace, step_line: String, to: Option<&str>) -> AppStep {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(place.connection.saved.id.as_str()));
    args.insert("database".to_owned(), Json::from(place.database.as_str()));
    args.insert("collection".to_owned(), Json::from(place.collection.as_str()));
    args.insert("from".to_owned(), Json::from(place.field.as_str()));
    if let Some(to) = to {
        args.insert("to".to_owned(), Json::from(to));
    }
    AppStep {
        text: step_line,
        on_failure: None,
        group: None,
        action: LAYOUT_ACTION.to_owned(),
        args: Json::Object(args),
    }
}

/// What the undo history keeps: the documents matching the filter the step sends, the filter as written, and the
/// number of documents counted, which `undo.note` compares with the limit of the settings.
#[must_use]
pub fn kept_of(place: &FieldPlace, filter: &JsonDocument, count: f64) -> Json {
    json!({
        "kind": "filter",
        "connection": place.connection.saved.id,
        "database": place.database,
        "collection": place.collection,
        "filter": filter,
        "written": filter_of(place),
        "count": js_number(count),
    })
}

/// The `undo` of a column action, and whether it will be recorded, known before its confirmation (`undo.note`).
#[derive(Clone, PartialEq, Debug)]
pub struct FieldUndo {
    /// What the undo history keeps, or why it cannot.
    pub undo: Undo,
    /// Whether it will be recorded.
    pub recorded: bool,
}

/// The `undo` of a column action that writes the `count` documents matching `filter`: what to keep when `undo.note`
/// says it will be recorded, and otherwise the line that says why not, which its confirmation shows.
///
/// # Errors
/// When a `datardo.undo` setting is not declared as Datardo is built with it.
pub fn field_undo(context: &Context, place: &FieldPlace, filter: &JsonDocument, count: f64) -> Decided<FieldUndo> {
    let keeps = kept_of(place, filter, count);
    let settings = undo_settings(&context.state.settings)?;
    let note = undo_note(&place.connection, &Undo::Keeps { keeps: keeps.clone() }, count, &settings);
    let undo = if note.recorded { Undo::Keeps { keeps } } else { Undo::Cannot { cannot: note.line } };
    Ok(FieldUndo { undo, recorded: note.recorded })
}

/// The longest title of an operation in the undo history, in characters (the cards' 300).
pub const LONGEST_TITLE: usize = 300;

/// The text with each run of white space as one space (`replace(/\s+/gu, " ")`).
fn one_spaced(text: &str) -> String {
    let mut spaced = String::with_capacity(text.len());
    let mut in_space = false;
    for character in text.chars() {
        if is_js_space(character) {
            if !in_space {
                spaced.push(' ');
            }
            in_space = true;
        } else {
            spaced.push(character);
            in_space = false;
        }
    }
    spaced
}

/// The title of the undo history: the action, then ` where <filter>` when there is one, cut at 300 characters.
#[must_use]
pub fn undo_title(action: &str, place: &FieldPlace) -> String {
    let spaced = one_spaced(&place.written);
    let written = js_trim(&spaced);
    let filter = if written.is_empty() {
        mongosh_value(&Json::Object(filter_of(place)), WHOLE_VALUE)
    } else {
        written.to_owned()
    };
    let title = if is_empty_filter(place) { action.to_owned() } else { format!("{action} where {filter}") };
    if title.chars().count() <= LONGEST_TITLE {
        return title;
    }
    let kept: String = title.chars().take(LONGEST_TITLE - 1).collect();
    format!("{kept}…")
}

/// What follows a column action: the notification, and the table runs its query again.
#[must_use]
pub fn after_of(place: &FieldPlace, done: String) -> Vec<After> {
    vec![
        After::Notify { level: Level::Success, text: done, actions: None, details: None, element: None },
        After::Refresh { connection: Some(ConnectionId::from(place.connection.saved.id.as_str())) },
    ]
}
