//! Ported from `src/features/playground/autocomplete.ts`
//! Feature: playground.autocomplete
//!
//! Suggestions while typing a script: the collections and methods after `db.`, the methods of a collection, a cursor,
//! the connection and a session, and inside a call the fields, operators and values the query bar suggests. The
//! collections of a database and a sample of a collection are read by the window as [`CompletionNeed`] says, kept
//! 120 seconds, and given back in the hints; autocomplete never runs a line of the script. Ported from Mongoster's
//! `src/playground/context.ts` and `src/playground/playground.ts` (`Playgrounds.completions`).
//!
//! The script is scanned, not parsed ([`super::complete::receiver`]): nothing here needs the playground's process.
//! Offsets are in UTF-16 code units, as the editor counts them.

use super::complete::arguments::{Argument, argument_kind, argument_suggestions};
use super::complete::receiver::{MemberAt, call_at, member_at};
use super::runtime::is_database_method;
use super::runtime::methods::{COLLECTION_WORDS, CURSOR_WORDS, DATABASE_WORDS, MONGO_WORDS, MethodWord, SESSION_WORDS};
use super::statements::database_at;
use crate::aggregate::complete::fields::{FieldHint, fields_of_documents};
use crate::aggregate::complete::items::{Suggestion, SuggestionKind, match_score};
use crate::monitor::parts::ejson::json_text;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What autocomplete knows, by what the window has read: the collections of databases, the fields of collections.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionHints {
    /// The playground's default database.
    pub default_database: String,
    /// The names of the collections, by database; a database not read yet is absent.
    pub collections: BTreeMap<String, Vec<String>>,
    /// The fields of a sample, by `<database>.<collection>`; a collection not sampled yet is absent.
    pub fields: BTreeMap<String, Vec<FieldHint>>,
    /// Whether the connection is connected: a playground that is not suggests methods only, and reads nothing.
    pub connected: bool,
}

/// What a suggestion of a playground is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaygroundSuggestionKind {
    /// A field.
    Field,
    /// An operator.
    Operator,
    /// A stage.
    Stage,
    /// A value.
    Value,
    /// A collection.
    Collection,
    /// A method.
    Method,
}

impl From<SuggestionKind> for PlaygroundSuggestionKind {
    fn from(kind: SuggestionKind) -> Self {
        match kind {
            SuggestionKind::Field => Self::Field,
            SuggestionKind::Operator => Self::Operator,
            SuggestionKind::Stage => Self::Stage,
            SuggestionKind::Value => Self::Value,
        }
    }
}

/// A suggestion of a playground: a collection, a method, or what the query bar suggests inside a call.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PlaygroundSuggestion {
    /// What the list shows.
    pub label: String,
    /// Its note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What it is.
    pub kind: PlaygroundSuggestionKind,
    /// The text that replaces what was typed.
    pub insert: String,
    /// Where the caret lands inside `insert`, in UTF-16 code units; at its end when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
}

impl From<Suggestion> for PlaygroundSuggestion {
    fn from(suggestion: Suggestion) -> Self {
        Self {
            label: suggestion.label,
            detail: suggestion.detail,
            kind: suggestion.kind.into(),
            insert: suggestion.insert,
            cursor: suggestion.cursor,
        }
    }
}

/// What the window reads for autocomplete, when it has not yet, and keeps for [`HINTS_KEPT_MS`].
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CompletionNeed {
    /// The collections of a database.
    Collections {
        /// The database.
        database: String,
    },
    /// A sample of a collection.
    Sample {
        /// The database.
        database: String,
        /// The collection.
        collection: String,
    },
}

/// The suggestions at the caret, what they replace, and what more autocomplete would like to know.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Completions {
    /// Where what they replace starts.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// The suggestions.
    pub items: Vec<PlaygroundSuggestion>,
    /// What more to read.
    pub needs: Vec<CompletionNeed>,
}

/// The names and the samples read are kept 120 seconds of typing.
pub const HINTS_KEPT_MS: u64 = 120_000;

/// The size of the sample of a collection.
pub const SAMPLE_SIZE: u64 = 300;

/// The time the sample may take, in ms.
pub const SAMPLE_TIME_LIMIT_MS: u64 = 10_000;

/// `listCollections` with `nameOnly: true`, for the collections suggested after `db.`.
#[must_use]
pub fn collections_request(database: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![serde_json::json!({}), serde_json::json!({ "nameOnly": true })],
        limit: None,
        time_limit_ms: Some(SAMPLE_TIME_LIMIT_MS),
        session: None,
    }
}

/// `db.<collection>.aggregate([{ $sample: { size: 300 } }])` with `maxTimeMS: 10000`, analyzed for its fields.
#[must_use]
pub fn sample_request(database: &str, collection: &str) -> MongoRequest {
    let pipeline = serde_json::json!([{ "$sample": { "size": { "$numberInt": SAMPLE_SIZE.to_string() } } }]);
    MongoRequest {
        database: database.to_owned(),
        collection: Some(collection.to_owned()),
        method: "aggregate".to_owned(),
        arguments: vec![
            pipeline,
            serde_json::json!({ "maxTimeMS": { "$numberInt": SAMPLE_TIME_LIMIT_MS.to_string() } }),
        ],
        limit: Some(SAMPLE_SIZE),
        time_limit_ms: Some(SAMPLE_TIME_LIMIT_MS),
        session: None,
    }
}

fn method(&(name, template): &MethodWord) -> PlaygroundSuggestion {
    let caret = template
        .find('|')
        .map_or_else(|| template.encode_utf16().count(), |at| template.get(..at).unwrap_or("").encode_utf16().count());
    PlaygroundSuggestion {
        label: name.to_owned(),
        detail: None,
        kind: PlaygroundSuggestionKind::Method,
        insert: template.replacen('|', "", 1),
        cursor: Some(caret),
    }
}

/// `/^[A-Za-z_$][\w$]*$/`: a name written as it is after `db.`.
fn is_plain_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || matches!(first, '_' | '$'))
        && characters.all(|each| each.is_ascii_alphanumeric() || matches!(each, '_' | '$'))
}

fn collection(name: &str) -> PlaygroundSuggestion {
    let plain = is_plain_name(name) && !is_database_method(name, false);
    PlaygroundSuggestion {
        label: name.to_owned(),
        detail: None,
        kind: PlaygroundSuggestionKind::Collection,
        insert: if plain {
            name.to_owned()
        } else {
            format!("getCollection({})", json_text(&Json::String(name.to_owned())))
        },
        cursor: None,
    }
}

/// The items that match what was typed, best first, in their order among equals.
fn matching(items: Vec<PlaygroundSuggestion>, prefix: &str) -> Vec<PlaygroundSuggestion> {
    let mut scored: Vec<(PlaygroundSuggestion, u32)> = items
        .into_iter()
        .map(|item| {
            let score = match_score(&item.label, prefix);
            (item, score)
        })
        .filter(|(item, score)| *score > 0 && item.label != prefix)
        .collect();
    // A stable sort keeps the order of the items among the same score.
    scored.sort_by_key(|each| std::cmp::Reverse(each.1));
    scored.into_iter().map(|(item, _)| item).collect()
}

/// The items found, and what more to read.
struct Found {
    items: Vec<PlaygroundSuggestion>,
    needs: Vec<CompletionNeed>,
}

fn database_items(database: &str, hints: &CompletionHints) -> Found {
    let known = hints.collections.get(database);
    let needs = if known.is_none() && hints.connected {
        vec![CompletionNeed::Collections { database: database.to_owned() }]
    } else {
        Vec::new()
    };
    let mut items: Vec<PlaygroundSuggestion> = known.into_iter().flatten().map(|name| collection(name)).collect();
    items.extend(DATABASE_WORDS.iter().map(method));
    Found { items, needs }
}

fn words(words: &[MethodWord]) -> Found {
    Found { items: words.iter().map(method).collect(), needs: Vec::new() }
}

fn member_items(member: &MemberAt, database: &str, hints: &CompletionHints) -> Found {
    match member {
        MemberAt::Db { database: named, .. } => database_items(named.as_deref().unwrap_or(database), hints),
        MemberAt::Collection { .. } => words(COLLECTION_WORDS),
        MemberAt::Cursor { .. } => words(CURSOR_WORDS),
        MemberAt::Mongo { .. } => words(MONGO_WORDS),
        MemberAt::Session { .. } => words(SESSION_WORDS),
    }
}

/// The prefix typed of a member, and where it starts.
fn typed_of(member: &MemberAt) -> (&str, usize) {
    match member {
        MemberAt::Db { prefix, start, .. }
        | MemberAt::Collection { prefix, start, .. }
        | MemberAt::Cursor { prefix, start }
        | MemberAt::Mongo { prefix, start }
        | MemberAt::Session { prefix, start } => (prefix, *start),
    }
}

/// Where the word at `offset` ends: after the characters of `[\w$]`.
fn word_end(units: &[u16], offset: usize) -> usize {
    let mut end = offset;
    while units.get(end).is_some_and(|unit| {
        u8::try_from(*unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    }) {
        end += 1;
    }
    end
}

fn in_call(text: &str, offset: usize, database: &str, hints: &CompletionHints) -> Option<Completions> {
    let call = call_at(text, offset)?;
    let collection = call.collection.as_ref()?;
    let units: Vec<u16> = text.encode_utf16().collect();
    let end = offset.min(units.len());
    let argument_text = units.get(call.argument_start.min(end)..end).map(String::from_utf16_lossy).unwrap_or_default();
    let kind = argument_kind(&call, &argument_text)?;
    let on = call.database.as_deref().unwrap_or(database);
    let key = format!("{on}.{collection}");
    let fields = hints.fields.get(&key);
    let needs = if fields.is_none() && hints.connected {
        vec![CompletionNeed::Sample { database: on.to_owned(), collection: collection.clone() }]
    } else {
        Vec::new()
    };
    let argument = Argument { start: call.argument_start, kind };
    Some(match argument_suggestions(text, offset, argument, fields.map_or(&[], Vec::as_slice)) {
        None => Completions { from: offset, to: offset, items: Vec::new(), needs },
        Some(found) => Completions {
            from: found.from,
            to: found.to,
            items: found.items.into_iter().map(PlaygroundSuggestion::from).collect(),
            needs,
        },
    })
}

/// Feature: playground.autocomplete — the suggestions at `offset` of the script `text`: after a `.`, the collections
/// and the methods of what it follows; inside the arguments of a call on a collection, those of the query bar for that
/// argument. The database is that of the last `use("…")` before the caret, else the default one, or the one the
/// receiver names (`getSiblingDB("x")`, `getDB("x")`, `session.getDatabase("x")`). Nothing in a comment, a string or
/// a regular expression after a `.`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn completions(text: &str, offset: usize, hints: &CompletionHints) -> Completions {
    let database = database_at(text, offset as f64).unwrap_or_else(|| hints.default_database.clone());
    if let Some(member) = member_at(text, offset) {
        let found = member_items(&member, &database, hints);
        let (prefix, start) = typed_of(&member);
        let units: Vec<u16> = text.encode_utf16().collect();
        return Completions {
            from: start,
            to: word_end(&units, offset),
            items: matching(found.items, prefix),
            needs: found.needs,
        };
    }
    in_call(text, offset, &database, hints).unwrap_or(Completions {
        from: offset,
        to: offset,
        items: Vec::new(),
        needs: Vec::new(),
    })
}

/// The read of the collections of a database, for the list after `db.`: `{ connection, database }`.
pub const COLLECTIONS_READ_ID: &str = "playground.autocomplete:collections";

/// The read of a sample of a collection, for the fields inside a call: `{ connection, database, collection }`.
pub const SAMPLE_READ_ID: &str = "playground.autocomplete:sample";

fn text_argument<'a>(args: &'a Json, name: &str) -> &'a str {
    args.get(name).and_then(Json::as_str).unwrap_or("")
}

fn one_request(args: &Json, request: MongoRequest) -> ReadStart {
    ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(text_argument(args, "connection")),
            request: EngineRequest::Mongodb(request),
        }],
        // A list or a sample that cannot be read leaves the suggestions without it, and shows no error.
        failed_requests: Some(FailedRequests::AreReplies),
    })
}

fn collections_request_of(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(one_request(args, collections_request(text_argument(args, "database"))))
}

fn collections_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    let mut names: Vec<String> = match &reply {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(|each| match each {
                Json::String(name) => Some(name.clone()),
                other => other.get("name").and_then(Json::as_str).map(str::to_owned),
            })
            .collect(),
        _ => Vec::new(),
    };
    // `<` on strings compares UTF-16 code units.
    names.sort_by(|first, second| first.encode_utf16().cmp(second.encode_utf16()));
    Ok(Json::Array(names.into_iter().map(Json::String).collect()))
}

/// `playground.autocomplete:collections`: the names of the collections, sorted; none when they cannot be read.
pub const COLLECTIONS_READ: ReadFeature =
    ReadFeature { id: COLLECTIONS_READ_ID, request: collections_request_of, parse: collections_parse, after: None };

fn sample_request_of(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(one_request(args, sample_request(text_argument(args, "database"), text_argument(args, "collection"))))
}

fn sample_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let fields = match replies.first().map(Reply::to_json) {
        Some(Json::Array(documents)) => fields_of_documents(&documents),
        _ => Vec::new(),
    };
    Ok(serde_json::to_value(fields)?)
}

/// `playground.autocomplete:sample`: the fields of a sample of the collection; none when it cannot be read.
pub const SAMPLE_READ: ReadFeature =
    ReadFeature { id: SAMPLE_READ_ID, request: sample_request_of, parse: sample_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    mod playground_autocomplete {
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn hints() -> CompletionHints {
            serde_json::from_value(json!({
                "defaultDatabase": "shop",
                "collections": { "shop": ["order-items", "orders", "users"], "archive": ["old-orders"] },
                "fields": {
                    "shop.orders": [
                        { "path": "status", "types": ["string"], "ratio": 1, "values": [{ "value": "paid", "count": 3 }] },
                        { "path": "total", "types": ["double"], "ratio": 1, "values": [] }
                    ]
                },
                "connected": true
            }))
            .unwrap()
        }

        fn at_with(script: &str, given: &CompletionHints) -> Completions {
            let at = script.find('|').unwrap();
            let offset = script[..at].encode_utf16().count();
            completions(&script.replacen('|', "", 1), offset, given)
        }

        fn at(script: &str) -> Completions {
            at_with(script, &hints())
        }

        fn labels_with(script: &str, given: &CompletionHints) -> Vec<String> {
            at_with(script, given).items.into_iter().map(|each| each.label).collect()
        }

        fn labels(script: &str) -> Vec<String> {
            labels_with(script, &hints())
        }

        const DATABASE_METHODS: [&str; 16] = [
            "getCollection",
            "getCollectionNames",
            "getCollectionInfos",
            "getName",
            "getSiblingDB",
            "getMongo",
            "aggregate",
            "runCommand",
            "adminCommand",
            "stats",
            "serverStatus",
            "version",
            "currentOp",
            "createCollection",
            "createView",
            "dropDatabase",
        ];

        fn with_methods(first: &[&str]) -> Vec<String> {
            first.iter().chain(DATABASE_METHODS.iter()).map(|each| (*each).to_owned()).collect()
        }

        fn empty() -> CompletionHints {
            CompletionHints { default_database: "shop".to_owned(), connected: true, ..CompletionHints::default() }
        }

        #[test]
        fn lists_the_collections_then_the_methods_of_db_after_db() {
            let found = at("db.|");
            let labels: Vec<String> = found.items.iter().map(|each| each.label.clone()).collect();
            assert_eq!(labels, with_methods(&["order-items", "orders", "users"]));
            assert_eq!(found.items.first().map(|each| each.insert.as_str()), Some("getCollection(\"order-items\")"));
            assert_eq!(found.needs, Vec::new());
        }

        #[test]
        fn lists_the_methods_of_a_collection_that_match_what_was_typed() {
            assert_eq!(
                labels("db.orders.fi|"),
                ["find", "findOne", "findOneAndUpdate", "findOneAndReplace", "findOneAndDelete"]
            );
        }

        #[test]
        fn inserts_a_method_with_its_brackets_and_the_caret_inside() {
            let found = at("db.orders.fi|");
            let find = found.items.first().unwrap();
            assert_eq!(find.insert, "find({ })");
            assert_eq!(find.cursor, Some("find({ ".len()));
        }

        #[test]
        fn suggests_the_fields_of_the_sample_in_a_filter() {
            assert!(labels("db.orders.find({ sta| })").contains(&"status".to_owned()));
        }

        #[test]
        fn lists_the_methods_of_a_cursor_in_order() {
            assert_eq!(
                labels("db.orders.find({ status: \"paid\" }).|"),
                [
                    "sort",
                    "limit",
                    "skip",
                    "project",
                    "toArray",
                    "count",
                    "forEach",
                    "map",
                    "hint",
                    "collation",
                    "maxTimeMS",
                    "explain",
                    "hasNext",
                    "next",
                    "itcount"
                ]
            );
        }

        #[test]
        fn suggests_the_fields_as_for_a_sort_in_sort() {
            let found = labels("db.orders.find({}).sort({ | })");
            assert!(found.contains(&"status".to_owned()));
            assert!(found.contains(&"total".to_owned()));
        }

        #[test]
        fn lists_the_methods_of_a_session_held_in_a_variable() {
            assert_eq!(
                labels("const s = db.getMongo().startSession(); s.|"),
                [
                    "getDatabase",
                    "startTransaction",
                    "commitTransaction",
                    "abortTransaction",
                    "withTransaction",
                    "endSession",
                    "inTransaction",
                    "hasEnded",
                    "getSessionId",
                    "getClusterTime",
                    "getOperationTime",
                    "getMongo"
                ]
            );
        }

        #[test]
        fn lists_the_collections_of_the_database_a_session_names() {
            assert_eq!(
                labels("const s = db.getMongo().startSession(); s.getDatabase(\"archive\").|"),
                with_methods(&["old-orders"])
            );
        }

        #[test]
        fn lists_the_methods_of_the_connection() {
            assert_eq!(labels("db.getMongo().|"), ["startSession", "getDB", "getDBNames", "getDBs"]);
        }

        #[test]
        fn suggests_nothing_after_a_dot_in_a_comment() {
            assert_eq!(labels("// db.|"), Vec::<String>::new());
        }

        #[test]
        fn lists_the_collections_of_archive_after_use_archive() {
            assert_eq!(labels("use(\"archive\")\ndb.|").first().map(String::as_str), Some("old-orders"));
        }

        #[test]
        fn asks_for_the_collections_and_a_sample_it_does_not_know_yet_only_when_connected() {
            assert_eq!(
                to_json(&at_with("db.|", &empty()).needs),
                json!([{ "kind": "collections", "database": "shop" }])
            );
            assert_eq!(
                to_json(&at_with("db.orders.find({ | })", &empty()).needs),
                json!([{ "kind": "sample", "database": "shop", "collection": "orders" }])
            );
            let offline = CompletionHints { connected: false, ..empty() };
            assert_eq!(at_with("db.|", &offline).needs, Vec::new());
            assert_eq!(labels_with("db.|", &offline), with_methods(&[]));
            assert_eq!(at_with("db.orders.find({ | })", &offline).needs, Vec::new());
        }

        #[test]
        fn reads_only_list_collections_and_the_sample_aggregation() {
            let collections = to_json(&EngineRequest::Mongodb(collections_request("shop")));
            assert_eq!(collections.get("method"), Some(&json!("listCollections")));
            assert_eq!(collections.get("arguments"), Some(&json!([{}, { "nameOnly": true }])));
            let sample = to_json(&EngineRequest::Mongodb(sample_request("shop", "orders")));
            assert_eq!(sample.get("method"), Some(&json!("aggregate")));
            assert_eq!(sample.get("collection"), Some(&json!("orders")));
            assert_eq!(
                sample.get("arguments"),
                Some(
                    &json!([[{ "$sample": { "size": { "$numberInt": "300" } } }], { "maxTimeMS": { "$numberInt": "10000" } }])
                )
            );
        }
    }
}
