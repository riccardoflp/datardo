//! Ported from `src/features/tab/same-target.ts`
//! Feature: tab.same-target. Says whether something asked to be opened is already open: two things are the same when
//! their keys are equal. The key never holds a secret, the text of a query or a value.

use crate::nav::pin::hex_of_text;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::Platform;
use datardo_shared::js::{js_number_text, js_trim, json_quoted, json_text, string_to_number};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;

/// Whether paths are compared without regard to case: on Windows and macOS.
fn is_case_folded(platform: Platform) -> bool {
    matches!(platform, Platform::Windows | Platform::Macos)
}

/// Whether a text is only ASCII digits, as `\d*` matches it.
fn is_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A number written as text, as one value whatever its type: `7`, `7.0` and `7e0` are `7`.
#[must_use]
pub fn number_value(written: &str) -> String {
    // `/^([+-]?)(\d*)(?:\.(\d*))?$/u` on the trimmed text.
    let trimmed = js_trim(written);
    let (sign, rest) = match trimmed.strip_prefix(['+', '-']) {
        Some(rest) => (trimmed.get(..1).unwrap_or_default(), rest),
        None => ("", trimmed),
    };
    let (whole, fraction) = rest.split_once('.').unwrap_or((rest, ""));
    if !is_digits(whole) || !is_digits(fraction) {
        let value = string_to_number(written);
        return if value.is_nan() { "NaN".to_owned() } else { js_number_text(value) };
    }
    // `replace(/^0+(?=\d)/u, '') || '0'`: the leading zeros go, one digit stays.
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let fraction = fraction.trim_end_matches('0');
    let digits = if fraction.is_empty() { whole.to_owned() } else { format!("{whole}.{fraction}") };
    if digits == "0" || sign != "-" { digits } else { format!("-{digits}") }
}

const NUMBER_WRAPPERS: [&str; 4] = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"];

/// The value of an `_id` as canonical Extended JSON, with numbers compared by value whatever their type.
fn id_value(json: &Json) -> String {
    if let Json::Number(number) = json {
        return format!("number:{}", number_value(&js_number_text(number.as_f64().unwrap_or(f64::NAN))));
    }
    if let Json::Object(object) = json
        && let (1, Some((name, Json::String(written)))) = (object.len(), object.iter().next())
        && NUMBER_WRAPPERS.contains(&name.as_str())
    {
        return format!("number:{}", number_value(written));
    }
    format!("value:{}", json_text(json))
}

/// The key of an `_id`: from its Extended JSON when it is known, else from its text as the table shows it.
fn id_key(id: &str, id_json: Option<&String>, new_document: Option<u64>) -> String {
    if let Some(number) = new_document {
        return format!("new:{number}");
    }
    let Some(written) = id_json else {
        return format!("text:{id}");
    };
    match serde_json::from_str::<Json>(written) {
        Ok(json) => id_value(&json),
        // Not JSON: the text itself is the best identity there is, and the tab stays one of its own.
        Err(_) => format!("text:{written}"),
    }
}

/// A value of the list `JSON.stringify` writes.
enum Listed<'a> {
    Text(&'a str),
    Number(u32),
    Null,
}

/// `JSON.stringify` of a list of texts, numbers and nulls.
fn listed(values: &[Listed<'_>]) -> String {
    let written: Vec<String> = values
        .iter()
        .map(|value| match value {
            Listed::Text(text) => json_quoted(text),
            Listed::Number(number) => number.to_string(),
            Listed::Null => "null".to_owned(),
        })
        .collect();
    format!("[{}]", written.join(","))
}

fn playground_key(connection: &str, title: &str, file: Option<&String>, platform: Platform) -> String {
    let Some(file) = file else {
        // Never saved: the same as nothing, so its key is its own (its title is the only one of its group).
        return format!("playground:unsaved:{}", listed(&[Listed::Text(connection), Listed::Text(title)]));
    };
    let path = if platform == Platform::Windows { file.replace('/', "\\") } else { file.clone() };
    format!("playground:{}", if is_case_folded(platform) { path.to_lowercase() } else { path })
}

/// Feature: tab.same-target. The key of what a tab shows. A tab of the app is `page:settings`; the others are the
/// kind and what tells them apart, the connection by its identity. TypeScript's `platform` defaults to `linux`.
#[must_use]
pub fn target_key(target: &TabShows, platform: Platform) -> String {
    match target {
        TabShows::App { page, edits, engine, .. } => match (edits, engine) {
            (Some(edits), _) => format!("page:{page}:{edits}"),
            (None, None) => format!("page:{page}"),
            (None, Some(engine)) => {
                let engine = match engine {
                    EngineName::Mongodb => "mongodb",
                    EngineName::Redis => "redis",
                };
                format!("page:{page}:new:{engine}")
            }
        },
        TabShows::Collection { connection, database, collection, .. } => format!(
            "collection:{}",
            listed(&[Listed::Text(connection.as_str()), Listed::Text(database), Listed::Text(collection)])
        ),
        TabShows::Document { connection, database, collection, id, id_json, new_document, .. } => {
            let key = id_key(id, id_json.as_ref(), *new_document);
            format!(
                "document:{}",
                listed(&[
                    Listed::Text(connection.as_str()),
                    Listed::Text(database),
                    Listed::Text(collection),
                    Listed::Text(&key),
                ])
            )
        }
        TabShows::Keys { connection, database, namespace, .. } => format!(
            "keys:{}",
            listed(&[
                Listed::Text(connection.as_str()),
                Listed::Number(*database),
                Listed::Text(namespace.as_deref().unwrap_or_default()),
            ])
        ),
        TabShows::Key { connection, database, key, key_hex, .. } => {
            let hex = key_hex.clone().unwrap_or_else(|| hex_of_text(key));
            format!(
                "key:{}",
                listed(&[Listed::Text(connection.as_str()), Listed::Number(*database), Listed::Text(&hex)])
            )
        }
        TabShows::Playground { connection, title, file } => {
            playground_key(connection.as_str(), title, file.as_ref(), platform)
        }
        TabShows::Console { connection } => format!("console:{}", listed(&[Listed::Text(connection.as_str())])),
        TabShows::Page { connection, page, database, of, .. } => {
            let mut values = vec![
                Listed::Text(connection.as_str()),
                Listed::Text(page),
                database.as_deref().map_or(Listed::Null, Listed::Text),
            ];
            values.extend(of.iter().flatten().map(|side| Listed::Text(side)));
            format!("connection-page:{}", listed(&values))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::open::FEATURE as OPEN;
    use crate::tab::testing::{Harness, cache_local, collection, document, keys, local, orders, staging};
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::TabMemory;
    use serde_json::json;

    fn key(shows: &TabShows) -> String {
        target_key(shows, Platform::Linux)
    }

    fn playground(title: &str, file: Option<&str>) -> TabShows {
        TabShows::Playground { connection: local().saved.id, title: title.to_owned(), file: file.map(str::to_owned) }
    }

    fn new_document(number: u64) -> TabShows {
        TabShows::Document {
            connection: local().saved.id,
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            id: "New document 1".to_owned(),
            id_json: None,
            new_document: Some(number),
            view: None,
        }
    }

    mod tab_same_target {
        use super::*;

        #[test]
        fn shop_orders_of_local_twice_the_second_time_with_another_filter_leaves_one_tab() {
            let mut h = Harness::new();
            h.open(&orders(), false);
            h.start(OPEN, json!({ "shows": to_json(&orders()), "memory": { "query": "{ status: \"paid\" }" } }));
            assert_eq!(h.titles(), ["orders"]);
            let memory = TabMemory { query: Some("{ status: \"paid\" }".to_owned()), ..TabMemory::default() };
            assert_eq!(h.tab("orders").memory, Some(memory));
        }

        #[test]
        fn the_document_id_number_long_7_is_the_document_id_7_7_is_another() {
            let seven = key(&document("7", Some("{\"$numberInt\":\"7\"}")));
            assert_eq!(key(&document("NumberLong(7)", Some("{\"$numberLong\":\"7\"}"))), seven);
            assert_eq!(key(&document("7.0", Some("{\"$numberDouble\":\"7.0\"}"))), seven);
            assert_ne!(key(&document("\"7\"", Some("\"7\""))), seven);
        }

        #[test]
        fn new_playground_twice_opens_two_tabs_the_same_file_twice_without_regard_to_case_on_windows_opens_one() {
            assert_ne!(key(&playground("Playground 1", None)), key(&playground("Playground 2", None)));
            let one =
                target_key(&playground("cleanup.mongodb.js", Some("C:\\work\\cleanup.mongodb.js")), Platform::Windows);
            let other =
                target_key(&playground("cleanup.mongodb.js", Some("c:\\WORK\\cleanup.mongodb.js")), Platform::Windows);
            assert_eq!(other, one);
        }

        #[test]
        fn the_console_of_cache_local_chosen_twice_leaves_one_console_tab() {
            let mut h = Harness::new();
            let console = TabShows::Console { connection: cache_local().saved.id };
            h.open(&console, false);
            h.open(&console, false);
            assert_eq!(h.titles(), ["Console"]);
        }

        #[test]
        fn the_same_collection_on_two_connections_has_two_tabs_one_in_each_group() {
            let mut h = Harness::of(vec![local(), staging()]);
            h.open(&orders(), false);
            h.open(&collection("orders", "shop", Some(staging().saved.id)), false);
            let connections: Vec<String> = h
                .state
                .tabs
                .tabs
                .iter()
                .map(|tab| match &tab.shows {
                    TabShows::Collection { connection, .. } => connection.as_str().to_owned(),
                    _ => String::new(),
                })
                .collect();
            assert_eq!(connections, ["local", "staging"]);
        }

        #[test]
        fn the_keys_of_db0_with_a_pattern_and_without_are_the_same_a_namespace_and_db0_are_not() {
            assert_eq!(key(&keys(0, None)), key(&keys(0, None).clone()));
            let namespace = TabShows::Keys {
                connection: cache_local().saved.id,
                database: 0,
                namespace: Some("orders:".to_owned()),
                separator: ":".to_owned(),
            };
            assert_ne!(key(&namespace), key(&keys(0, None)));
        }

        #[test]
        fn a_page_of_the_app_is_page_settings_as_the_places_of_back_name_it() {
            let settings = TabShows::App { page: "settings".to_owned(), edits: None, engine: None, folder: None };
            assert_eq!(key(&settings), "page:settings");
        }
    }

    mod tab_open {
        use super::*;

        // The part of this case on the view of a document is `tab.types`'s, ported with it.
        #[test]
        fn tells_two_new_documents_apart_and_keeps_the_view_of_a_document_of_a_view() {
            assert_ne!(key(&new_document(1)), key(&new_document(2)));
        }
    }

    /// The keys the TypeScript writes, for each kind (scripts/fixtures/tab-same-target.ts).
    #[test]
    fn writes_the_keys_as_the_typescript_does() {
        let shows = |value: Json| -> TabShows { serde_json::from_value(value).unwrap() };
        let cases: [(Json, &str); 9] = [
            (json!({ "kind": "app", "page": "connection-form", "engine": "redis" }), "page:connection-form:new:redis"),
            (json!({ "kind": "app", "page": "connection-form", "edits": "c-1" }), "page:connection-form:c-1"),
            (
                json!({ "kind": "collection", "connection": "c\"1", "database": "shop", "collection": "orders" }),
                r#"collection:["c\"1","shop","orders"]"#,
            ),
            (json!({ "kind": "keys", "connection": "c-2", "database": 0, "separator": ":" }), r#"keys:["c-2",0,""]"#),
            (
                json!({ "kind": "key", "connection": "c-2", "database": 1, "key": "ab", "separator": ":" }),
                r#"key:["c-2",1,"6162"]"#,
            ),
            (
                json!({ "kind": "page", "connection": "c", "page": "compare", "title": "Compare", "of": ["a", "b"] }),
                r#"connection-page:["c","compare",null,"a","b"]"#,
            ),
            (
                json!({ "kind": "document", "connection": "c", "database": "d", "collection": "o", "id": "x",
                    "idJson": "{\"b\":1,\"2\":true,\"a\":[1.50]}" }),
                r#"document:["c","d","o","value:{\"2\":true,\"b\":1,\"a\":[1.5]}"]"#,
            ),
            (
                json!({ "kind": "document", "connection": "c", "database": "d", "collection": "o", "id": "x",
                    "idJson": "not json" }),
                r#"document:["c","d","o","text:not json"]"#,
            ),
            (json!({ "kind": "playground", "connection": "c", "title": "P 1" }), r#"playground:unsaved:["c","P 1"]"#),
        ];
        for (value, written) in cases {
            assert_eq!(key(&shows(value)), written);
        }
    }

    /// Numbers written as text, as `numberValue` gives them.
    #[test]
    fn writes_a_number_once_whatever_its_form() {
        let cases = [
            ("007.50", "7.5"),
            ("-0", "0"),
            ("-0.0", "0"),
            ("+7", "7"),
            ("", "0"),
            (".", "0"),
            ("7.", "7"),
            (" 12 ", "12"),
            ("-12.340", "-12.34"),
            ("7e0", "7"),
            ("1e21", "1e+21"),
            ("0x10", "16"),
            ("x", "NaN"),
            ("1.2.3", "NaN"),
        ];
        for (written, value) in cases {
            assert_eq!(number_value(written), value, "{written}");
        }
    }
}
