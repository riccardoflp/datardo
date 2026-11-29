//! Ported from `src/features/playground/runtime.ts`
//! Feature: playground.runtime
//!
//! The names a script has: `db`, collections with the methods of mongosh, cursors, the BSON types, and printing, and
//! nothing else of Datardo or of the system. [`runtime`] describes them for the process of a run, which builds the
//! objects: each method that reaches the database becomes a [`calls::PlaygroundCall`] sent to the core, which checks
//! it (`playground.writes`) and answers it. Ported from Mongoster's `src/playground/shell.ts` (`Shell`,
//! `ShellCursor`, `ShellMongo`, `helpers`).
//!
//! The TypeScript re-exports the messages of [`calls`] and the printing of [`printing`]; they are used from there.

pub mod calls;
pub mod methods;
pub mod printing;

use self::calls::{CursorCall, CursorOf, PlaygroundCall, Receiver};
use self::methods::{
    COLLECTION_METHODS, CURSOR_READS, CURSOR_SHAPES, DATABASE_METHODS, MONGO_WORDS, SESSION_WORDS,
    is_missing_on_aggregation,
};
use self::printing::PRINTERS;
use super::rewrite::REWRITE_NAMES;
use super::text;
use super::types::json_object;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// What a run starts with: its database, the default one or that of the last `use("…")` before what it runs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RuntimeRun {
    /// The database.
    pub database: String,
}

/// The methods of each object of the runtime.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeMethods {
    /// Those of `db`.
    pub database: Vec<String>,
    /// Those of a collection.
    pub collection: Vec<String>,
    /// Those that shape a cursor.
    pub cursor_shapes: Vec<String>,
    /// Those that read a cursor.
    pub cursor_reads: Vec<String>,
    /// Those of the connection.
    pub mongo: Vec<String>,
    /// Those of a session.
    pub session: Vec<String>,
}

/// The names of a script and what the process gives each.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Runtime {
    /// `db` at the start of the run.
    pub database: String,
    /// The names the process defines, besides those of the language (`Date`, `Math`, `JSON`, `Promise`, `Map`…).
    pub names: Vec<String>,
    /// Names the process removes or never defines, so that a script that uses them gets a `ReferenceError`.
    pub absent: Vec<String>,
    /// The BSON types, as functions.
    pub types: Vec<String>,
    /// The methods of each object.
    pub methods: RuntimeMethods,
}

/// The BSON types a script has.
pub const BSON_TYPES: &[&str] = &[
    "ObjectId",
    "ISODate",
    "NumberLong",
    "NumberInt",
    "Int32",
    "Double",
    "NumberDecimal",
    "Decimal128",
    "UUID",
    "BinData",
    "Timestamp",
    "MinKey",
    "MaxKey",
    "Code",
    "EJSON",
];

/// What a script never has: no module system, no process, no timers, no files and no network.
pub const ABSENT_NAMES: &[&str] = &[
    "require",
    "module",
    "exports",
    "process",
    "global",
    "Buffer",
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "setTimeout",
    "setInterval",
    "setImmediate",
    "clearTimeout",
    "clearInterval",
    "clearImmediate",
    "queueMicrotask",
    "importScripts",
];

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// Feature: playground.runtime — the names a script has for a run on `run.database`: `db` (the current database,
/// which `use("name")` changes), `use`, the functions of printing and `console`, `sleep`, the BSON types and the
/// functions the rewritten script calls (`__datardoResolve`, `__datardoIterate`, `__datardoSync`,
/// `__datardoFinish`); no `require`, `import`, `process`, timers, files or network.
#[must_use]
pub fn runtime(run: &RuntimeRun) -> Runtime {
    let mut names = owned(&["db", "use", "print", "printjson", "console", "sleep"]);
    names.extend(owned(BSON_TYPES));
    names.extend(owned(&REWRITE_NAMES));
    Runtime {
        database: run.database.clone(),
        names,
        absent: owned(ABSENT_NAMES),
        types: owned(BSON_TYPES),
        methods: RuntimeMethods {
            database: owned(DATABASE_METHODS),
            collection: owned(COLLECTION_METHODS),
            cursor_shapes: owned(CURSOR_SHAPES),
            cursor_reads: owned(CURSOR_READS),
            mongo: MONGO_WORDS.iter().map(|(name, _)| (*name).to_owned()).collect(),
            session: SESSION_WORDS.iter().map(|(name, _)| (*name).to_owned()).collect(),
        },
    }
}

/// The names of printing, as the process defines them (`print`, `printjson`, `console.log`…).
#[must_use]
pub fn printing_names() -> Vec<&'static str> {
    PRINTERS.iter().map(|(name, _)| *name).collect()
}

/// What `use(name)` answers: the new database and `switched to db <name>`, or the script's error.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum UseAnswer {
    /// The database is switched.
    Switched {
        /// The new database.
        database: String,
        /// `switched to db <name>`.
        reply: String,
    },
    /// The script's error.
    Error {
        /// Its message.
        message: String,
    },
}

/// `use("shop")` → `switched to db shop`; `use()` with anything but a name → *use(): the database name is a string*.
#[must_use]
pub fn use_database(name: Option<&Json>) -> UseAnswer {
    match name {
        Some(Json::String(name)) if !name.is_empty() => {
            UseAnswer::Switched { database: name.clone(), reply: text::runtime::switched(name) }
        }
        _ => UseAnswer::Error { message: text::runtime::USE_NAME.to_owned() },
    }
}

/// Whether a cursor has a method: those of shaping and reading; an aggregation's cursor lacks some, and the call
/// throws *cursor.hint() is not available on this cursor*.
#[must_use]
pub fn cursor_method_problem(of: CursorOf, method: &str) -> Option<String> {
    let known = CURSOR_SHAPES.contains(&method) || CURSOR_READS.contains(&method);
    let missing = of == CursorOf::Aggregate && is_missing_on_aggregation(method);
    if known && !missing { None } else { Some(text::runtime::not_on_cursor(method)) }
}

/// Whether a name of `db` is one of its methods; any other is the collection of that name (`db.orders`).
#[must_use]
pub fn is_database_method(name: &str, in_session: bool) -> bool {
    DATABASE_METHODS.contains(&name) || (in_session && name == "getSession")
}

/// Whether a name of a collection is one of its methods; any other is a collection with a dotted name.
#[must_use]
pub fn is_collection_method(name: &str) -> bool {
    COLLECTION_METHODS.contains(&name)
}

/// The name of a collection reached through another: `db.logs.archive`, `db.system.views`.
#[must_use]
pub fn dotted_collection(collection: &str, name: &str) -> String {
    format!("{collection}.{name}")
}

/// The call a cursor's read sends: the cursor with its shape, and the reading method. `size` is `count`; the result
/// of a run reads `toArray` with a limit of 201 (`RESULT_DOCUMENTS` and one more, to know whether there are others).
#[must_use]
pub fn cursor_read(cursor: &CursorCall, method: &str, script_database: &str) -> PlaygroundCall {
    PlaygroundCall {
        on: Receiver::Cursor,
        database: cursor.database.clone(),
        collection: cursor.collection.clone(),
        method: if method == "size" { "count".to_owned() } else { method.to_owned() },
        arguments: Vec::new(),
        script_database: script_database.to_owned(),
        line: None,
        session: None,
        cursor: Some(cursor.clone()),
    }
}

/// The value `getCollectionNames` answers: the names of `listCollections`, sorted.
#[must_use]
pub fn collection_names(collections: &[Json]) -> Vec<String> {
    let mut names: Vec<String> = collections
        .iter()
        .filter_map(|each| json_object(Some(each)).and_then(|object| object.get("name")).and_then(Json::as_str))
        .map(str::to_owned)
        .collect();
    // `<` on strings compares UTF-16 code units.
    names.sort_by(|first, second| first.encode_utf16().cmp(second.encode_utf16()));
    names
}

#[cfg(test)]
mod tests {
    mod playground_runtime {
        use super::super::calls::{CursorShape, RESULT_DOCUMENTS};
        use super::super::printing::{PrintLayout, Printed, printed_line};
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn find_cursor() -> CursorCall {
            CursorCall {
                id: 1,
                of: CursorOf::Find,
                database: "shop".to_owned(),
                collection: Some("orders".to_owned()),
                arguments: vec![json!({ "status": "paid" })],
                shape: vec![
                    CursorShape {
                        method: "sort".to_owned(),
                        arguments: vec![json!({ "total": { "$numberInt": "-1" } })],
                    },
                    CursorShape { method: "limit".to_owned(), arguments: vec![json!({ "$numberInt": "3" })] },
                ],
            }
        }

        #[test]
        fn has_db_and_the_bson_types_and_no_require_process_timers_or_fetch() {
            let names = runtime(&RuntimeRun { database: "shop".to_owned() });
            assert_eq!(names.database, "shop");
            for name in ["db", "use", "print", "printjson", "console", "sleep"] {
                assert!(names.names.iter().any(|each| each == name), "{name}");
            }
            for name in ["__datardoResolve", "__datardoIterate", "__datardoSync", "__datardoFinish"] {
                assert!(names.names.iter().any(|each| each == name), "{name}");
            }
            for name in ["ObjectId", "ISODate", "NumberDecimal", "Timestamp", "EJSON"] {
                assert!(names.types.iter().any(|each| each == name), "{name}");
            }
            for absent in ["setTimeout", "require", "process", "fetch"] {
                assert!(names.absent.iter().any(|each| each == absent));
                assert!(!names.names.iter().any(|each| each == absent));
            }
        }

        #[test]
        fn answers_use_shop_with_switched_to_db_shop_and_refuses_a_name_that_is_not_a_string() {
            assert_eq!(
                to_json(&use_database(Some(&json!("shop")))),
                json!({ "kind": "switched", "database": "shop", "reply": "switched to db shop" })
            );
            assert_eq!(
                to_json(&use_database(Some(&json!(3)))),
                json!({ "kind": "error", "message": "use(): the database name is a string" })
            );
        }

        #[test]
        fn reads_a_shaped_find_cursor_with_one_find() {
            let read = cursor_read(&find_cursor(), "toArray", "shop");
            assert_eq!(read.on, Receiver::Cursor);
            assert_eq!(read.database, "shop");
            assert_eq!(read.collection.as_deref(), Some("orders"));
            assert_eq!(read.method, "toArray");
            let shape: Vec<&str> =
                read.cursor.iter().flat_map(|cursor| cursor.shape.iter().map(|each| each.method.as_str())).collect();
            assert_eq!(shape, ["sort", "limit"]);
            assert_eq!(cursor_read(&find_cursor(), "size", "shop").method, "count");
        }

        #[test]
        fn refuses_hint_on_an_aggregation_cursor_and_knows_the_methods_of_a_find_cursor() {
            assert_eq!(
                cursor_method_problem(CursorOf::Aggregate, "hint").as_deref(),
                Some("cursor.hint() is not available on this cursor")
            );
            assert_eq!(cursor_method_problem(CursorOf::Find, "hint"), None);
            assert_eq!(cursor_method_problem(CursorOf::Find, "itcount"), None);
            assert_eq!(
                cursor_method_problem(CursorOf::Find, "nope").as_deref(),
                Some("cursor.nope() is not available on this cursor")
            );
        }

        #[test]
        fn takes_any_other_name_of_db_as_a_collection_dotted_names_too() {
            assert!(is_database_method("getSiblingDB", false));
            assert!(!is_database_method("orders", false));
            assert!(!is_database_method("getSession", false));
            assert!(is_database_method("getSession", true));
            assert!(is_collection_method("findOneAndUpdate"));
            assert!(!is_collection_method("archive"));
            assert_eq!(dotted_collection("logs", "archive"), "logs.archive");
        }

        #[test]
        fn prints_strings_as_they_are_and_values_in_mongosh_syntax() {
            let line = printed_line(
                &[
                    Printed::String { text: "total".to_owned() },
                    Printed::Value { value: json!({ "$numberLong": "5" }) },
                    Printed::Value { value: json!({ "a": { "$numberInt": "1" } }) },
                ],
                PrintLayout::Line,
            );
            assert_eq!(line, "total NumberLong(5) { a: 1 }");
            assert_eq!(printed_line(&[Printed::Cursor, Printed::Mongo], PrintLayout::Line), "[cursor] [Mongo]");
        }

        #[test]
        fn prints_printjson_on_several_lines() {
            let long: serde_json::Map<String, Json> =
                (0..12).map(|index| (format!("field{index}"), json!("value"))).collect();
            let line = printed_line(&[Printed::Value { value: Json::Object(long) }], PrintLayout::Pretty);
            assert!(line.split('\n').count() > 1);
        }

        #[test]
        fn answers_get_collection_names_sorted() {
            assert_eq!(
                collection_names(&[json!({ "name": "stock" }), json!({ "name": "orders" }), json!({ "type": "view" })]),
                ["orders", "stock"]
            );
        }

        #[test]
        fn shows_200_documents_of_a_cursor() {
            assert_eq!(RESULT_DOCUMENTS, 200);
        }
    }
}
