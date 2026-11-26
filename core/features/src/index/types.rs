//! Ported from `src/features/index/types.ts`
//! What the features of the index area share: the collection a feature was started on, the indexes and search indexes
//! as `index.list` and `index.list-search` return them, the values the user typed, and the steps sent to MongoDB.

use crate::nav::types::start_args;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Context, EngineStep, OnFailure};
use datardo_shared::js::{date_parse, is_js_space, json_text, serialize_opt_js_number, string_to_number};
use datardo_shared::json::{Json, JsonObject, js_number, json_bytes, serialize_js_number};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};

/// A document of JSON: an object that is not an array.
pub type JsonDocument = JsonObject;

/// Whether a value is a document of JSON (not an array, not bytes).
#[must_use]
pub fn is_document(value: &Json) -> bool {
    value.is_object() && json_bytes(value).is_none()
}

/// The value as a document of JSON, when it is one.
#[must_use]
pub fn as_document(value: &Json) -> Option<&JsonDocument> {
    if is_document(value) { value.as_object() } else { None }
}

/// The value, when there is one, as a document of JSON.
#[must_use]
pub fn document_of(value: Option<&Json>) -> Option<&JsonDocument> {
    value.and_then(as_document)
}

/// Text the user typed in mongosh syntax, as `query.parse` reads it in the caller: nothing typed, a value, or the
/// parse error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ParsedText {
    /// Nothing typed.
    Empty,
    /// A value.
    Value {
        /// The value.
        value: Json,
    },
    /// The parse error.
    Invalid {
        /// Its message.
        message: String,
    },
}

/// An input of a dialog in mongosh syntax: the text as typed and what it reads as.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextInput {
    /// The text as typed.
    pub text: String,
    /// What it reads as.
    pub parsed: ParsedText,
}

/// A value as text: a string as it is, anything else as JSON.
#[must_use]
pub fn json_text_of(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(value) => json_text(value),
        None => "null".to_owned(),
    }
}

/// Nothing typed.
#[must_use]
pub fn empty_input() -> TextInput {
    TextInput { text: String::new(), parsed: ParsedText::Empty }
}

/// The input that shows a value: its text in mongosh syntax, and the value itself.
#[must_use]
pub fn input_of(text: &str, value: Json) -> TextInput {
    TextInput { text: text.to_owned(), parsed: ParsedText::Value { value } }
}

/// An answer that should hold text the user typed, as [`ParsedText`]. The index dialog answers with what
/// `query.parse` read; a generic form answers with the text itself, which is read here as JSON (a part of mongosh
/// syntax) until the dialog is drawn.
#[must_use]
pub fn parsed_answer(answer: Option<&Json>) -> ParsedText {
    match answer {
        None => ParsedText::Empty,
        Some(Json::String(text)) => {
            if text.chars().all(is_js_space) {
                ParsedText::Empty
            } else {
                read_json(text)
            }
        }
        Some(value) => {
            if let Some(object) = as_document(value)
                && matches!(object.get("kind").and_then(Json::as_str), Some("empty" | "value" | "invalid"))
                && let Ok(parsed) = serde_json::from_value::<ParsedText>(value.clone())
            {
                return parsed;
            }
            ParsedText::Value { value: value.clone() }
        }
    }
}

/// `JSON.parse` of the text. The message of an error is shorter than JavaScript's, which names the token and its
/// position.
fn read_json(text: &str) -> ParsedText {
    match serde_json::from_str::<Json>(text) {
        Ok(value) => ParsedText::Value { value },
        Err(error) if error.is_eof() => ParsedText::Invalid { message: "Unexpected end of JSON input".to_owned() },
        Err(_) => ParsedText::Invalid { message: format!("{} is not valid JSON", json_text(&Json::from(text))) },
    }
}

const NUMBER_WRAPPERS: [&str; 3] = ["$numberInt", "$numberLong", "$numberDouble"];

/// The largest integer a JavaScript number holds exactly.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A number of canonical Extended JSON as a plain number, when it is one exactly; `None` otherwise.
fn plain_number(value: &JsonDocument) -> Option<f64> {
    if value.len() != 1 {
        return None;
    }
    let (key, inner) = value.iter().next()?;
    if !NUMBER_WRAPPERS.contains(&key.as_str()) {
        return None;
    }
    let number = string_to_number(inner.as_str()?);
    let safe = key != "$numberLong" || (number.fract() == 0.0 && number.abs() <= MAX_SAFE_INTEGER);
    (number.is_finite() && safe).then_some(number)
}

/// A value of canonical Extended JSON with its numbers written plainly (`{ "$numberInt": "1" }` is `1`), as relaxed
/// Extended JSON writes them; dates, ids, decimals and the numbers JSON cannot hold exactly keep their wrapper.
#[must_use]
pub fn relaxed_value(value: &Json) -> Json {
    if let Json::Array(items) = value {
        return Json::Array(items.iter().map(relaxed_value).collect());
    }
    let Some(object) = as_document(value) else {
        return value.clone();
    };
    if let Some(number) = plain_number(object) {
        return js_number(number);
    }
    if object.len() == 1 && (object.contains_key("$date") || object.contains_key("$oid")) {
        return value.clone();
    }
    Json::Object(object.iter().map(|(key, item)| (key.clone(), relaxed_value(item))).collect())
}

/// A relaxed document: `relaxed_value` of a document, or `{}`.
#[must_use]
pub fn relaxed_document(value: Option<&Json>) -> JsonDocument {
    match value.filter(|value| is_document(value)).map(relaxed_value) {
        Some(Json::Object(object)) if json_bytes(&Json::Object(object.clone())).is_none() => object,
        _ => JsonDocument::new(),
    }
}

/// A plain number, or one of canonical Extended JSON; `None` otherwise.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    let value = value?;
    if let Json::Number(number) = value {
        return number.as_f64();
    }
    let object = as_document(value)?;
    let wrapper = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"]
        .into_iter()
        .find_map(|name| object.get(name).and_then(Json::as_str))?;
    let number = string_to_number(wrapper);
    (!number.is_nan()).then_some(number)
}

/// A date of Extended JSON (`{ $date: { $numberLong } }`, `{ $date: "…" }`) in milliseconds since 1970.
#[must_use]
pub fn date_of(value: Option<&Json>) -> Option<f64> {
    let inner = document_of(value)?.get("$date");
    let time = match inner {
        Some(Json::String(text)) => Some(date_parse(text)),
        other => number_of(other),
    }?;
    (!time.is_nan()).then_some(time)
}

/// An error of a server, as a failed reply carries it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerError {
    /// The message.
    pub message: String,
    /// The code: a number or a text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Json>,
    /// The name of the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_name: Option<String>,
}

/// The error of a request that failed: a failed reply `{ kind: 'error', message, code }` or a reply of MongoDB with
/// `ok: 0`; `None` for a reply.
#[must_use]
pub fn failure_of(reply: &Json) -> Option<ServerError> {
    let object = as_document(reply)?;
    let failed = object.get("kind").and_then(Json::as_str) == Some("error")
        || (object.get("ok").is_some() && number_of(object.get("ok")) == Some(0.0));
    if !failed {
        return None;
    }
    let message = match object.get("message") {
        Some(Json::Null) | None => object.get("errmsg"),
        some => some,
    };
    let code = match number_of(object.get("code")) {
        Some(number) => Some(js_number(number)),
        None => object.get("code").filter(|code| code.is_string()).cloned(),
    };
    Some(ServerError {
        message: message.and_then(Json::as_str).unwrap_or("The server refused the command.").to_owned(),
        code,
        code_name: object.get("codeName").and_then(Json::as_str).map(str::to_owned),
    })
}

/// The keys and the options of an index, as `createIndex` takes them; values relaxed.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct IndexDefinition {
    /// The keys.
    pub keys: JsonDocument,
    /// The options.
    pub options: JsonDocument,
}

/// The uses one member counts.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MemberUsage {
    /// The shard, on a sharded cluster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard: Option<String>,
    /// The host.
    pub host: String,
    /// The uses.
    #[serde(serialize_with = "serialize_js_number")]
    pub uses: f64,
    /// When its counter started, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub since: Option<f64>,
}

/// How far a build is: done and total of its phase.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BuildProgress {
    /// Done.
    #[serde(serialize_with = "serialize_js_number")]
    pub done: f64,
    /// Total.
    #[serde(serialize_with = "serialize_js_number")]
    pub total: f64,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
}

/// An index of the collection, as `index.list` returns it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexInfo {
    /// Its name.
    pub name: String,
    /// Its keys.
    pub key: JsonDocument,
    /// Every other option as the server reports it, relaxed (`v`, `unique`, `expireAfterSeconds`, …).
    pub options: JsonDocument,
    /// Its size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub size: Option<f64>,
    /// Its uses.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub uses: Option<f64>,
    /// Since when they are counted.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub since: Option<f64>,
    /// Only when more than one member reports uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<MemberUsage>>,
    /// Whether it is being built.
    pub building: bool,
    /// How far the build is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<BuildProgress>,
}

/// The sizes of the collection, summed over the shards; absent when they could not be read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexTotals {
    /// The documents.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub documents: Option<f64>,
    /// The size of the data.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub data_size: Option<f64>,
    /// The size of the indexes.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub index_size: Option<f64>,
}

/// What `index.list` returns.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct IndexList {
    /// The indexes.
    pub indexes: Vec<IndexInfo>,
    /// The sizes of the collection.
    pub totals: IndexTotals,
}

/// The two types of search index.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SearchIndexType {
    /// A search index.
    #[serde(rename = "search")]
    Search,
    /// A vector search index.
    #[serde(rename = "vectorSearch")]
    VectorSearch,
}

impl SearchIndexType {
    /// The type as the server writes it: `search`, `vectorSearch`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::VectorSearch => "vectorSearch",
        }
    }

    /// The type of this text, when it is one.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        match text {
            "search" => Some(Self::Search),
            "vectorSearch" => Some(Self::VectorSearch),
            _ => None,
        }
    }
}

/// The state of one host of a search index (`statusDetail`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchHost {
    /// The host.
    pub host: String,
    /// Its status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Whether it can be queried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queryable: Option<bool>,
    /// Its message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The status of the new definition being built beside the main one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<String>,
}

/// A search index of the collection, as `index.list-search` returns it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchIndexInfo {
    /// Its name.
    pub name: String,
    /// `search`, `vectorSearch`, or what the server says.
    #[serde(rename = "type")]
    pub type_: String,
    /// Its status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Whether it can be queried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queryable: Option<bool>,
    /// Its definition.
    pub definition: JsonDocument,
    /// Its message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Its hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<Vec<SearchHost>>,
}

/// What `index.list-search` returns: the indexes, a server without search, or an error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SearchIndexList {
    /// The indexes.
    Indexes {
        /// The indexes.
        indexes: Vec<SearchIndexInfo>,
    },
    /// A server without search.
    Unsupported {
        /// Why.
        message: String,
    },
    /// An error.
    Error {
        /// The error.
        message: String,
    },
}

/// The shortest and longest arrays of numbers seen.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct VectorLengths {
    /// The shortest.
    #[serde(serialize_with = "serialize_js_number")]
    pub min: f64,
    /// The longest.
    #[serde(serialize_with = "serialize_js_number")]
    pub max: f64,
}

/// A field of the documents sampled, as `query.autocomplete` gives it to the search index dialog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampledField {
    /// Its path.
    pub path: String,
    /// Its BSON types: `string`, `int`, `object`, `array`, …
    pub types: Vec<String>,
    /// The share of the documents that have it, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub ratio: Option<f64>,
    /// For arrays of numbers only: the shortest and longest seen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<VectorLengths>,
}

/// The collection a feature of this area was started on, with its connection.
#[derive(Clone, PartialEq, Debug)]
pub struct IndexSubject {
    /// The connection.
    pub connection: ConnectionView,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Whether the collection is a view.
    pub view: bool,
    /// The arguments the feature was started with.
    pub args: JsonObject,
}

fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty())
}

/// The collection a feature was started on: its arguments (`{ connection, database, collection, view }`), the target
/// when it is a collection, or the collection tab that is active (Go to). `None` when none is known.
#[must_use]
pub fn subject_of(context: &Context, answers: &Answers) -> Option<IndexSubject> {
    let args = start_args(answers);
    let target = match &context.target {
        Target::Collection { connection, database, collection } => Some((connection, database, collection)),
        _ => None,
    };
    let shown = active_tab_of(&context.state.tabs).and_then(|tab| match &tab.shows {
        TabShows::Collection { connection, database, collection, view } => {
            Some((connection, database, collection, *view))
        }
        _ => None,
    });
    let id = text_of(args.get("connection")).map(str::to_owned).or_else(|| match (&target, &context.target) {
        (Some((connection, _, _)), _) => Some(connection.as_str().to_owned()),
        (None, Target::Connection { connection }) => Some(connection.as_str().to_owned()),
        _ => shown.map(|(connection, ..)| connection.as_str().to_owned()),
    })?;
    let database = text_of(args.get("database"))
        .map(str::to_owned)
        .or_else(|| target.map(|(_, database, _)| database.clone()))
        .or_else(|| shown.map(|(_, database, ..)| database.clone()))?;
    let collection = text_of(args.get("collection"))
        .map(str::to_owned)
        .or_else(|| target.map(|(_, _, collection)| collection.clone()))
        .or_else(|| shown.map(|(_, _, collection, _)| collection.clone()))?;
    let connection = context.state.connections.saved.iter().find(|each| each.saved.id.as_str() == id)?.clone();
    let view = match args.get("view") {
        Some(Json::Bool(true)) => true,
        None => shown.is_some_and(|(.., view)| view == Some(true)),
        Some(_) => false,
    };
    Some(IndexSubject { connection, database, collection, view, args })
}

/// The subject, with the text of one of its arguments (`index`, `name`); `None` when either is missing.
#[must_use]
pub fn subject_with_text(context: &Context, answers: &Answers, name: &str) -> Option<(IndexSubject, String)> {
    let subject = subject_of(context, answers)?;
    let text = subject.args.get(name)?.as_str()?.to_owned();
    Some((subject, text))
}

/// The target the steps are written against, so that their text reads `db.orders.…`.
#[must_use]
pub fn collection_target(subject: &IndexSubject) -> Target {
    Target::Collection {
        connection: subject.connection.saved.id.clone(),
        database: subject.database.clone(),
        collection: subject.collection.clone(),
    }
}

/// The arguments of a Read of this area about the subject's collection, with `more` after them.
#[must_use]
pub fn read_args(subject: &IndexSubject, more: JsonDocument) -> Json {
    let mut args = JsonDocument::new();
    args.insert("connection".to_owned(), Json::from(subject.connection.saved.id.as_str()));
    args.insert("database".to_owned(), Json::from(subject.database.as_str()));
    args.insert("collection".to_owned(), Json::from(subject.collection.as_str()));
    args.extend(more);
    Json::Object(args)
}

/// The connection, database and collection of a Read's arguments.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ReadTarget {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The connection, database and collection of a Read's arguments.
#[must_use]
pub fn read_target(args: &Json) -> ReadTarget {
    let text = |name: &str| args.as_object().and_then(|args| args.get(name)).and_then(Json::as_str).unwrap_or("");
    ReadTarget {
        connection: text("connection").to_owned(),
        database: text("database").to_owned(),
        collection: text("collection").to_owned(),
    }
}

/// Where a request is sent: to a collection, or to its database.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RequestOn {
    /// The collection.
    Collection,
    /// The database.
    Database,
}

/// A request to the collection, or with [`RequestOn::Database`] to its database.
#[must_use]
pub fn mongo_request(database: &str, collection: &str, method: &str, args: Vec<Json>, on: RequestOn) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: (on == RequestOn::Collection).then(|| collection.to_owned()),
        method: method.to_owned(),
        arguments: args,
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// A request to the subject's collection, or with [`RequestOn::Database`] to its database.
#[must_use]
pub fn subject_request(subject: &IndexSubject, method: &str, args: Vec<Json>, on: RequestOn) -> MongoRequest {
    mongo_request(&subject.database, &subject.collection, method, args, on)
}

/// A step that writes, with its text as `runner.step-text` writes it.
#[must_use]
pub fn write_step(subject: &IndexSubject, request: MongoRequest, on_failure: Option<OnFailure>) -> EngineStep {
    let request = EngineRequest::Mongodb(request);
    let text = step_text(StepToWrite::Engine(&request), Some(&collection_target(subject)));
    EngineStep {
        text,
        on_failure,
        group: None,
        connection: subject.connection.saved.id.clone(),
        request,
        writes: true,
        fed: None,
    }
}

/// A whole number with a comma every three digits and the word after it, singular for 1: `1,204 uses`.
#[must_use]
pub fn counted(value: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(value), if value == 1.0 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relaxes_numbers_and_keeps_dates() {
        let value = json!({ "a": { "$numberInt": "1" }, "b": { "$numberLong": "9007199254740993" },
            "c": { "$date": { "$numberLong": "5" } }, "d": [{ "$numberDouble": "1.5" }] });
        assert_eq!(
            relaxed_value(&value),
            json!({ "a": 1, "b": { "$numberLong": "9007199254740993" }, "c": { "$date": { "$numberLong": "5" } },
                "d": [1.5] })
        );
    }

    #[test]
    fn counts_with_commas() {
        assert_eq!(counted(1204.0, "use", "uses"), "1,204 uses");
        assert_eq!(counted(1.0, "use", "uses"), "1 use");
    }

    #[test]
    fn reads_failures() {
        assert_eq!(
            failure_of(&json!({ "ok": 0, "errmsg": "no", "code": { "$numberInt": "13" }, "codeName": "Unauthorized" })),
            Some(ServerError {
                message: "no".to_owned(),
                code: Some(json!(13)),
                code_name: Some("Unauthorized".to_owned())
            })
        );
        assert_eq!(failure_of(&json!({ "ok": 1 })), None);
    }
}
