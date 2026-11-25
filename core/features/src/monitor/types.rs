//! Ported from `src/features/monitor/types.ts`
//! What the features of the Monitor page share: the connection a feature is started on and how it is now, the
//! arguments it is started with, the slow operations and their query parts, and the suggested index of a query.

use super::parts::ejson::{JsonRecord, first_present, js_string_to_number, json_text, record_of};
use datardo_shared::connection::{MongoTopology, ServerInfo};
use datardo_shared::feature::{Answers, Context, Failure, args_of};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize, Serializer};

/// The sections of the Monitor page, in the order of the section bar.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum MonitorSection {
    Operations,
    SlowQueries,
    Stats,
    Replication,
    Sharding,
}

/// The sections in the order of the section bar.
pub const MONITOR_SECTIONS: [MonitorSection; 5] = [
    MonitorSection::Operations,
    MonitorSection::SlowQueries,
    MonitorSection::Stats,
    MonitorSection::Replication,
    MonitorSection::Sharding,
];

/// The connection a feature of the page works on, and how it is now (D14).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name, or its identifier when it is no longer saved.
    pub name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Whether the server it reaches is a mongos, as connecting found it.
    pub mongos: bool,
}

/// The arguments a feature was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonRecord {
    record_of(args_of(answers)).cloned().unwrap_or_default()
}

/// A text argument, or `None`.
#[must_use]
pub fn text_arg<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    record_of(args)?.get(name)?.as_str()
}

/// A number argument, or `None`.
#[must_use]
pub fn number_arg(args: &Json, name: &str) -> Option<f64> {
    record_of(args)?.get(name)?.as_f64().filter(|number| number.is_finite())
}

/// A yes-or-no argument: `true` only when it is `true`.
#[must_use]
pub fn is_on(args: &Json, name: &str) -> bool {
    record_of(args).and_then(|record| record.get(name)) == Some(&Json::Bool(true))
}

/// The connection a feature works on: `args.connection`, else its target's, else the current connection.
#[must_use]
pub fn monitor_connection(context: &Context, args: &Json) -> Option<MonitorConnection> {
    let id = match text_arg(args, "connection") {
        Some(named) => ConnectionId::from(named),
        None => context.target.connection().or(context.state.nav.current.as_ref())?.clone(),
    };
    let saved = saved_connection(&context.state.connections, &id);
    let server = context.state.connections.live.get(id.as_str()).and_then(|live| live.server.as_ref());
    let mongos = matches!(server, Some(ServerInfo::Mongodb(info)) if info.topology == MongoTopology::Sharded);
    Some(MonitorConnection {
        name: saved.map_or_else(|| id.to_string(), |saved| saved.saved.name.clone()),
        read_only: saved.is_some_and(|saved| saved.saved.read_only),
        mongos,
        id,
    })
}

/// The connection a feature works on; every control of the page names one, so a start without one is a fault.
///
/// # Errors
/// `<feature> is started on a connection.` when there is none.
pub fn required_connection(context: &Context, args: &Json) -> Result<MonitorConnection, Failure> {
    monitor_connection(context, args)
        .ok_or_else(|| Failure::new(format!("{} is started on a connection.", context.feature)))
}

/// The connection of a Read's arguments.
#[must_use]
pub fn read_connection(args: &Json) -> ConnectionId {
    ConnectionId::from(text_arg(args, "connection").unwrap_or(""))
}

/// The parts of a query an operation ran, as Extended JSON: what makes its shape and what is opened again.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct QueryParts {
    /// The filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Json>,
    /// The sort.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<Json>,
    /// The projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<Json>,
    /// The pipeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<Vec<Json>>,
    /// The update of an `update` or a `findAndModify`: its operators or its pipeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<Json>,
}

/// Where a slow operation was read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlowQuerySource {
    /// The profiler.
    Profiler,
    /// The server log.
    Log,
}

/// One slow operation the profiler or the server log recorded (glossary, "slow query").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowQuery {
    /// Where it was read.
    pub source: SlowQuerySource,
    /// When it ran, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// Its namespace.
    pub namespace: String,
    /// `find`, `aggregate`, `count`, `distinct`, `findAndModify`, `update`, `delete`, `insert`, or the command's name.
    pub kind: String,
    /// A next batch of the cursor of a query, counted with that query.
    pub get_more: bool,
    /// How long it ran.
    #[serde(serialize_with = "serialize_js_number")]
    pub millis: f64,
    /// The documents examined.
    #[serde(default, serialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub docs_examined: Option<f64>,
    /// The keys examined.
    #[serde(default, serialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub keys_examined: Option<f64>,
    /// The documents returned.
    #[serde(default, serialize_with = "optional_number", skip_serializing_if = "Option::is_none")]
    pub returned: Option<f64>,
    /// Its plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Whether it sorted in memory.
    pub in_memory_sort: bool,
    /// The application that ran it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<String>,
    /// The client that ran it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The users, as `name@database` joined by `, `.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub users: Option<String>,
    /// The parts of its query.
    pub query: QueryParts,
    /// The query shape (`monitor.query-shape`).
    pub shape: String,
    /// The command on one line, without the fields that are not the query, at most 300 characters then `…`.
    pub command: String,
    /// The whole profiler document or log entry, for the inspector island.
    pub record: Json,
}

#[allow(clippy::ref_option)]
fn optional_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    super::parts::ejson::serialize_optional_js_number(number, serializer)
}

/// The value of a field of the keys of an index: its direction (`1`, `-1`) or its kind (`"text"`, `"hashed"`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum IndexKeyValue {
    /// A direction.
    Number(#[serde(serialize_with = "serialize_js_number")] f64),
    /// A kind.
    Text(String),
}

impl IndexKeyValue {
    /// The value as JavaScript's `String` writes it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Number(number) => js_number_text(*number),
            Self::Text(text) => text.clone(),
        }
    }
}

/// A field of the keys of an index, with its direction (`1`, `-1`) or its kind (`"text"`, `"hashed"`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexKeyField {
    /// The field.
    pub field: String,
    /// Its direction or kind.
    pub value: IndexKeyValue,
}

/// The keys of an index, in order: `{ status: 1, createdAt: -1 }`.
pub type IndexKey = Vec<IndexKeyField>;

/// A field of a suggested index, ascending (`1`) or descending (`-1`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SuggestedIndexField {
    /// The field.
    pub field: String,
    /// `1` or `-1`.
    pub value: i8,
}

/// The keys of a suggested index, each ascending or descending (glossary, "suggested index").
pub type SuggestedIndex = Vec<SuggestedIndexField>;

/// The keys of an index from its key document, in the order of its fields.
#[must_use]
pub fn index_key_of(key: &Json) -> IndexKey {
    let Some(record) = record_of(key) else {
        return Vec::new();
    };
    record
        .iter()
        .map(|(field, value)| {
            let written =
                first_present(record_of(value), &["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"]);
            let number = match (value, written) {
                (Json::Number(number), _) => number.as_f64(),
                (_, Some(Json::String(written))) => Some(js_string_to_number(written)),
                _ => None,
            };
            let value = match (number, value) {
                (Some(number), _) => IndexKeyValue::Number(number),
                (None, Json::String(text)) => IndexKeyValue::Text(text.clone()),
                (None, other) => IndexKeyValue::Text(json_text(other)),
            };
            IndexKeyField { field: field.clone(), value }
        })
        .collect()
}

/// Whether a field is written bare in mongosh syntax: `/^[A-Za-z_$][\w$]*$/`.
fn is_bare_name(field: &str) -> bool {
    let mut characters = field.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$')
}

fn key_name(field: &str) -> String {
    if is_bare_name(field) { field.to_owned() } else { json_text(&Json::String(field.to_owned())) }
}

/// The keys of an index in mongosh syntax: `{ status: 1, createdAt: -1 }`, `{ customerId: 1, _id: "hashed" }`.
#[must_use]
pub fn index_key_text(key: &[IndexKeyField]) -> String {
    if key.is_empty() {
        return "{}".to_owned();
    }
    let fields: Vec<String> = key
        .iter()
        .map(|each| {
            let value = match &each.value {
                IndexKeyValue::Number(number) => js_number_text(*number),
                IndexKeyValue::Text(text) => json_text(&Json::String(text.clone())),
            };
            format!("{}: {value}", key_name(&each.field))
        })
        .collect();
    format!("{{ {} }}", fields.join(", "))
}

/// The keys of an index as the document `createIndex` is sent, with whole numbers of Extended JSON.
#[must_use]
pub fn index_key_document(key: &[IndexKeyField]) -> Json {
    let mut document = JsonObject::new();
    for each in key {
        let value = match &each.value {
            IndexKeyValue::Number(number) => serde_json::json!({ "$numberInt": js_number_text(*number) }),
            IndexKeyValue::Text(text) => Json::String(text.clone()),
        };
        document.insert(each.field.clone(), value);
    }
    Json::Object(document)
}

/// The name the server gives an index with these keys: `status_1_createdAt_-1`.
#[must_use]
pub fn default_index_name(key: &[IndexKeyField]) -> String {
    key.iter().map(|each| format!("{}_{}", each.field, each.value.text())).collect::<Vec<_>>().join("_")
}

/// Whether two index keys are the same fields in the same order with the same values.
#[must_use]
pub fn is_same_key(one: &[IndexKeyField], other: &[IndexKeyField]) -> bool {
    one.len() == other.len()
        && one.iter().zip(other).all(|(each, same)| {
            each.field == same.field
                && match (&each.value, &same.value) {
                    (IndexKeyValue::Number(first), IndexKeyValue::Number(second)) => first == second,
                    (IndexKeyValue::Text(first), IndexKeyValue::Text(second)) => first == second,
                    _ => false,
                }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_and_writes_the_keys_of_an_index() {
        let key = index_key_of(&json!({ "status": { "$numberInt": "1" }, "created at": -1, "_id": "hashed" }));
        assert_eq!(index_key_text(&key), r#"{ status: 1, "created at": -1, _id: "hashed" }"#);
        assert_eq!(default_index_name(&key), "status_1_created at_-1__id_hashed");
        assert_eq!(
            index_key_document(&key),
            json!({ "status": { "$numberInt": "1" }, "created at": { "$numberInt": "-1" }, "_id": "hashed" })
        );
        assert!(is_same_key(&key, &key.clone()));
        assert_eq!(
            serde_json::to_value(&key).ok(),
            Some(json!([
                { "field": "status", "value": 1 },
                { "field": "created at", "value": -1 },
                { "field": "_id", "value": "hashed" }
            ]))
        );
    }
}
