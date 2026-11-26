//! Ported from `src/features/backup/restoring/guards.ts`
//! What a restore (`backup.restore`) does not let a backup decide, since a backup may come from someone else (T5): the
//! system databases and invalid names a backup gives its databases, the TTL indexes of a backup on a collection that was
//! already there (the server would delete documents the restore did not bring), and the collections a view of the
//! backup replaces, which the confirmation names.

use crate::backup::text::restore_text as text;
use crate::backup::types::{BackupDatabase, JsonDocument, SYSTEM_DATABASES, is_json_document};
use crate::manage::name_rules::{NameKind, name_error};
use crate::tree::types::{args_of, failure_of, text_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_entries, json_text, string_to_number};
use datardo_shared::json::{Json, js_number, to_json};
use datardo_shared::state::Record;

/// Why a database of a backup is not restored under the name the backup gives it: `admin`, `local` and `config` in any
/// case (a system database) and a name MongoDB refuses; `None` when it can be.
#[must_use]
pub fn refused_database(name: &str) -> Option<&'static str> {
    if SYSTEM_DATABASES.contains(&name.to_lowercase().as_str()) {
        return Some(text::SYSTEM_DATABASE);
    }
    name_error(NameKind::Database, name).map(|_| text::INVALID_DATABASE)
}

/// The databases of a backup that can be restored under their names, and the others with why.
#[derive(Clone, PartialEq, Debug)]
pub struct OfferedDatabases {
    /// Those restored under their names.
    pub offered: Vec<BackupDatabase>,
    /// The others, with why: `admin (a system database)`.
    pub not_offered: Vec<String>,
}

/// The databases of a backup that can be restored under their names, and the others with why: `admin (a system database)`.
#[must_use]
pub fn offered_databases(databases: &[BackupDatabase]) -> OfferedDatabases {
    let offered = databases.iter().filter(|each| refused_database(&each.name).is_none()).cloned().collect();
    let not_offered = databases
        .iter()
        .filter_map(|each| refused_database(&each.name).map(|why| format!("{} ({why})", each.name)))
        .collect();
    OfferedDatabases { offered, not_offered }
}

/// Whether an index of a backup makes the server delete documents: it has `expireAfterSeconds`.
#[must_use]
pub fn is_ttl_index(index: &JsonDocument) -> bool {
    index.get("expireAfterSeconds").is_some_and(|delay| !delay.is_null())
}

/// A number of Extended JSON (`{ $numberInt: "60" }`) or plain, as a number; NaN when it is not one.
fn number_of(value: Option<&Json>) -> f64 {
    match value {
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Json::Object(wrapper)) => {
            let digits = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"]
                .iter()
                .find_map(|name| wrapper.get(*name).filter(|value| !value.is_null()));
            digits.and_then(Json::as_str).map_or(f64::NAN, string_to_number)
        }
        _ => f64::NAN,
    }
}

/// The key of an index as text, its numbers read the same whether they are `Int32`, `Double` or plain.
fn key_text(index: &JsonDocument) -> String {
    let Some(Json::Object(key)) = index.get("key") else {
        return String::new();
    };
    let entries: Vec<Json> = js_entries(key)
        .into_iter()
        .map(|(field, how)| {
            let number = number_of(Some(how));
            let value = if number.is_nan() { how.clone() } else { js_number(number) };
            Json::Array(vec![Json::String(field.clone()), value])
        })
        .collect();
    json_text(&Json::Array(entries))
}

/// Whether a collection already has the TTL index of the backup: the same key and the same delay.
#[must_use]
pub fn has_same_ttl(index: &JsonDocument, own: &[JsonDocument]) -> bool {
    let delay = number_of(index.get("expireAfterSeconds"));
    own.iter().any(|each| {
        is_ttl_index(each) && number_of(each.get("expireAfterSeconds")) == delay && key_text(each) == key_text(index)
    })
}

/// How many indexes of a collection are read, and how long the server may take (R9.2; Datardo's choice).
const MOST_INDEXES: u64 = 1_000;
const INDEXES_TIME_LIMIT_MS: u64 = 30_000;

/// The indexes of a collection, by `<database>.<collection>`, as `getIndexes()` gives them.
pub type OwnIndexes = Record<Vec<JsonDocument>>;

/// A collection named in the arguments of a read.
struct Namespace {
    database: String,
    collection: String,
}

fn namespaces_of(args: &Json) -> Vec<Namespace> {
    args_of(args)
        .and_then(|fields| fields.get("namespaces"))
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .map(|each| Namespace {
            database: text_arg(each, "database", ""),
            collection: text_arg(each, "collection", ""),
        })
        .collect()
}

/// `backup.restore:indexes` — the request: `db.<collection>.getIndexes()` of each collection of `args.namespaces`.
#[must_use]
pub fn indexes_request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    let requests = namespaces_of(args)
        .into_iter()
        .map(|each| ConnectionRequest {
            connection: connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: each.database,
                collection: Some(each.collection),
                method: "listIndexes".to_owned(),
                arguments: Vec::new(),
                limit: Some(MOST_INDEXES),
                time_limit_ms: Some(INDEXES_TIME_LIMIT_MS),
                session: None,
            }),
        })
        .collect();
    ReadRequest::Engine { requests, failed_requests: None }
}

/// `backup.restore:indexes` — the indexes of each collection.
///
/// # Errors
/// The server's message when the indexes of a collection were refused.
pub fn indexes_parse(replies: &[Reply], args: &Json) -> Decided<OwnIndexes> {
    let mut indexes = OwnIndexes::new();
    for (index, each) in namespaces_of(args).into_iter().enumerate() {
        let reply = replies.get(index).map_or(Json::Null, Reply::to_json);
        if let Some(failure) = failure_of(&reply) {
            return Err(Failure::new(failure));
        }
        let specs = reply
            .as_array()
            .into_iter()
            .flatten()
            .filter(|spec| is_json_document(Some(spec)))
            .filter_map(|spec| spec.as_object().cloned())
            .collect();
        indexes.insert(format!("{}.{}", each.database, each.collection), specs);
    }
    Ok(indexes)
}

fn indexes_start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(indexes_request(context, args)))
}

fn indexes_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    indexes_parse(replies, args).map(|indexes| to_json(&indexes))
}

/// `backup.restore:indexes`: `db.<collection>.getIndexes()` of each existing collection whose backup has a TTL index.
pub const INDEXES_READ: ReadFeature =
    ReadFeature { id: "backup.restore:indexes", request: indexes_start, parse: indexes_parse_json, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::backup::testing::{context_on, default_state, local};
    use crate::connection::testing::{assert_json, assert_match};
    use datardo_shared::target::Target;
    use serde_json::json;

    fn document(value: Json) -> JsonDocument {
        value.as_object().cloned().unwrap_or_default()
    }

    // The other tests of `test/unit/backup/restore-guards.test.ts` run the plan of `backup.restore`, which is not ported
    // yet: they come with it.
    mod backup_restore {
        use super::*;

        #[test]
        fn says_why_a_database_of_a_backup_is_not_restored_under_its_name() {
            let why = ["admin", "Config", "LOCAL", "a.b", "shop"].map(refused_database);
            assert_eq!(
                why,
                [
                    Some("a system database"),
                    Some("a system database"),
                    Some("a system database"),
                    Some("not a valid database name"),
                    None
                ]
            );
        }

        #[test]
        fn tells_the_same_ttl_index_by_its_key_and_delay_whatever_the_type_of_the_numbers() {
            let index = document(
                json!({ "key": { "at": { "$numberInt": "1" } }, "expireAfterSeconds": { "$numberInt": "60" } }),
            );
            let own = |value: Json| [document(value)];
            assert!(has_same_ttl(
                &index,
                &own(json!({ "key": { "at": { "$numberDouble": "1.0" } }, "expireAfterSeconds": 60 }))
            ));
            assert!(!has_same_ttl(&index, &own(json!({ "key": { "at": 1 }, "expireAfterSeconds": 61 }))));
            assert!(!has_same_ttl(&index, &own(json!({ "key": { "other": 1 }, "expireAfterSeconds": 60 }))));
            assert!(!has_same_ttl(&index, &own(json!({ "key": { "at": 1 } }))));
        }

        #[test]
        fn reads_the_indexes_of_the_existing_collections_with_listindexes() {
            let args = json!({ "connection": local().saved.id, "namespaces": [{ "database": "shop", "collection": "orders" }] });
            let target = Target::Database { connection: local().saved.id, database: "shop".into() };
            let read = indexes_request(&context_on(target, "backup.restore", default_state()), &args);
            assert_match(
                &read,
                &json!({
                    "kind": "engine",
                    "requests": [{ "request": { "database": "shop", "collection": "orders", "method": "listIndexes" } }],
                }),
            );
            let parsed = indexes_parse(&[Reply::Mongo(json!([{ "name": "_id_" }]))], &args);
            assert_json(&parsed.ok(), &json!({ "shop.orders": [{ "name": "_id_" }] }));
        }
    }
}
