//! `formatting.json`, the rules of conditional formatting and whether **Hide formatting** is on (data.md; D72), at
//! version 1: `hidden`, `global` and `connections`, each connection with its `rules` and `databases`, each database
//! with its `rules` and `collections`, each collection with its `rules` and the scopes it leaves out (`off`). It is
//! read with the rules of a formatting file (`datardo_shared::formatting_rules::read_stored_formatting`), which keep
//! what can be used and drop the rest; it is written in a stated order, the ids sorted and the empty entries left out
//! (R3.2), each rule in Mongoster's form (`table.formatting-file`).
//!
//! Ported from `src/storage/formatting.ts`.

use crate::store::{StoredFile, Unreadable};
use datardo_shared::formatting_rules::{
    CollectionFormatting, ConnectionFormatting, DatabaseFormatting, FormatRule, StoredFormatting,
    read_stored_formatting, written_rules,
};
use datardo_shared::json::{Json, JsonObject, to_json};
use std::collections::BTreeMap;

fn rules_written(rules: &[FormatRule]) -> Json {
    Json::Array(written_rules(rules))
}

/// The entries of a record in the order of their names (JavaScript's `sort()`, by UTF-16 code units), written; those
/// that hold nothing are left out.
fn sorted_entries<V>(record: &BTreeMap<String, V>, write: fn(&V) -> Option<JsonObject>) -> JsonObject {
    let mut names: Vec<&String> = record.keys().collect();
    names.sort_by(|one, other| one.encode_utf16().cmp(other.encode_utf16()));
    names
        .into_iter()
        .filter_map(|name| record.get(name).and_then(write).map(|object| (name.clone(), Json::Object(object))))
        .collect()
}

fn collection_written(collection: &CollectionFormatting) -> Option<JsonObject> {
    if collection.rules.is_empty() && collection.off.is_empty() {
        return None;
    }
    let mut object = JsonObject::new();
    object.insert("rules".to_owned(), rules_written(&collection.rules));
    if !collection.off.is_empty() {
        object.insert("off".to_owned(), to_json(&collection.off));
    }
    Some(object)
}

fn database_written(database: &DatabaseFormatting) -> Option<JsonObject> {
    let collections = sorted_entries(&database.collections, collection_written);
    if database.rules.is_empty() && collections.is_empty() {
        return None;
    }
    let mut object = JsonObject::new();
    object.insert("rules".to_owned(), rules_written(&database.rules));
    object.insert("collections".to_owned(), Json::Object(collections));
    Some(object)
}

fn connection_written(connection: &ConnectionFormatting) -> Option<JsonObject> {
    let databases = sorted_entries(&connection.databases, database_written);
    if connection.rules.is_empty() && databases.is_empty() {
        return None;
    }
    let mut object = JsonObject::new();
    object.insert("rules".to_owned(), rules_written(&connection.rules));
    object.insert("databases".to_owned(), Json::Object(databases));
    Some(object)
}

/// What `formatting.json` holds besides its version, in the order it is written.
#[must_use]
pub fn formatting_written(formatting: &StoredFormatting) -> JsonObject {
    let mut object = JsonObject::new();
    object.insert("hidden".to_owned(), Json::Bool(formatting.hidden));
    object.insert("global".to_owned(), rules_written(&formatting.kept.global));
    object.insert(
        "connections".to_owned(),
        Json::Object(sorted_entries(&formatting.kept.connections, connection_written)),
    );
    object
}

/// The kind of `formatting.json`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FormattingFile;

impl StoredFile for FormattingFile {
    type Value = StoredFormatting;

    fn path(&self) -> String {
        "formatting.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The formatting rules"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> StoredFormatting {
        StoredFormatting::default()
    }

    fn read(&self, object: &JsonObject) -> Result<StoredFormatting, Unreadable> {
        Ok(read_stored_formatting(Some(&Json::Object(object.clone()))))
    }

    fn write(&self, value: &StoredFormatting) -> JsonObject {
        formatting_written(value)
    }
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/storage/formatting.test.ts`. The features' `collectionRules`, `withCollectionRules` and
    //! `rulesInOrder` are not part of storage: the tests reach the rules of a scope through the stored types instead.

    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use datardo_shared::color::PresetColor;
    use datardo_shared::formatting_rules::{ConditionRule, False, FieldPalette, FieldRuleMode, FormatScope};
    use serde_json::json;

    fn recorded() -> std::path::PathBuf {
        fixture("stored/formatting/v1/formatting.json")
    }

    fn recorded_scopes() -> std::path::PathBuf {
        fixture("stored/formatting/v1-scopes/formatting.json")
    }

    fn orders(formatting: &StoredFormatting) -> Option<&CollectionFormatting> {
        formatting.kept.connections.get("c-local")?.databases.get("shop")?.collections.get("orders")
    }

    fn condition(id: &str, written: &str, color: PresetColor) -> ConditionRule {
        ConditionRule {
            id: id.to_owned(),
            kind: None,
            condition: written.to_owned(),
            color,
            field: None,
            name: None,
            enabled: None,
        }
    }

    fn with_orders_rules(formatting: &StoredFormatting, rules: Vec<FormatRule>) -> StoredFormatting {
        let mut after = formatting.clone();
        let collections = &mut after
            .kept
            .connections
            .entry("c-local".to_owned())
            .or_default()
            .databases
            .entry("shop".to_owned())
            .or_default()
            .collections;
        collections.entry("orders".to_owned()).or_default().rules = rules;
        after
    }

    mod table_edit_format_rule {
        use super::*;

        #[test]
        fn reads_the_file_recorded_at_version_1_hidden_the_rules_of_each_collection_in_their_order_turned_off_and_named()
         {
            let folder = folder();
            put(&folder.path().join("formatting.json"), read(&recorded()));
            let mut store = Store::new(folder.path(), FormattingFile);
            assert_eq!(store.load().unwrap(), Found::Current);
            let kept = store.get();
            assert!(kept.hidden);
            let rules = &orders(kept).unwrap().rules;
            assert_eq!(
                rules.as_slice(),
                [
                    FormatRule::Condition(ConditionRule {
                        name: Some("Failed payments".to_owned()),
                        ..condition("6b0d4f0e-2d4b-4c1e-9a43-3f1f6f6f1a01", "{ status: \"failed\" }", PresetColor::Red)
                    }),
                    FormatRule::Condition(ConditionRule {
                        field: Some("amount".to_owned()),
                        enabled: Some(False),
                        ..condition(
                            "6b0d4f0e-2d4b-4c1e-9a43-3f1f6f6f1a02",
                            "{ amount: { $gt: 1000 } }",
                            PresetColor::Orange
                        )
                    }),
                ]
            );
            let people = &kept.kept.connections["c-local"].databases["shop"].collections["people"];
            assert_eq!(people.rules.len(), 1);
        }

        #[test]
        fn writes_back_the_file_it_read_as_it_was() {
            let folder = folder();
            let written = read(&recorded());
            put(&folder.path().join("formatting.json"), &written);
            let mut store = Store::new(folder.path(), FormattingFile);
            store.load().unwrap();
            store.set(store.get().clone());
            store.flush().unwrap();
            assert_eq!(json(&folder.path().join("formatting.json")), serde_json::from_str::<Json>(&written).unwrap());
        }

        #[test]
        fn after_a_restart_a_teal_rule_is_teal_and_a_collection_without_rules_leaves_nothing_in_the_file() {
            let folder = folder();
            let mut store = Store::new(folder.path(), FormattingFile);
            assert_eq!(store.load().unwrap(), Found::Missing);
            let rule = FormatRule::Condition(condition("r1", "{ a: 1 }", PresetColor::Teal));
            store.set(with_orders_rules(store.get(), vec![rule.clone()]));
            store.flush().unwrap();
            let mut again = Store::new(folder.path(), FormattingFile);
            again.load().unwrap();
            assert_eq!(orders(again.get()).map(|each| each.rules.clone()), Some(vec![rule]));
            again.set(with_orders_rules(again.get(), vec![]));
            again.flush().unwrap();
            assert_eq!(
                json(&folder.path().join("formatting.json")),
                json!({ "version": 1, "hidden": false, "global": [], "connections": {} })
            );
        }

        #[test]
        fn sets_a_damaged_file_aside_and_reads_it_as_empty_and_never_writes_a_file_of_a_newer_version() {
            let folder = folder();
            put(&folder.path().join("formatting.json"), "{ not json");
            let mut damaged = Store::new(folder.path(), FormattingFile);
            assert!(matches!(damaged.load().unwrap(), Found::Damaged { .. }));
            assert_eq!(damaged.get(), &StoredFormatting::default());
            assert!(names(folder.path()).iter().any(|name| name.contains(".damaged-")));
            put(&folder.path().join("formatting.json"), r#"{"version":2,"hidden":true}"#);
            let mut newer = Store::new(folder.path(), FormattingFile);
            assert_eq!(newer.load().unwrap(), Found::Newer { version: 2 });
            assert!(!newer.set(newer.get().clone()));
        }
    }

    mod table_format_scopes {
        use super::*;

        #[test]
        fn reads_the_rules_of_a_database_a_connection_and_everywhere_field_rules_and_off_and_writes_them_back() {
            let folder = folder();
            let written = read(&recorded_scopes());
            put(&folder.path().join("formatting.json"), &written);
            let mut store = Store::new(folder.path(), FormattingFile);
            assert_eq!(store.load().unwrap(), Found::Current);
            let kept = store.get();
            let collection = orders(kept).unwrap();
            assert_eq!(collection.off, [FormatScope::Global]);
            let connection = &kept.kept.connections["c-local"];
            for rules in [&collection.rules, &connection.databases["shop"].rules, &connection.rules] {
                assert!(matches!(rules.as_slice(), [FormatRule::Field(_)]));
            }
            let FormatRule::Field(status) = &collection.rules[0] else { panic!("a field rule") };
            assert_eq!(status.mode, FieldRuleMode::Values);
            assert_eq!(
                status.pinned.as_ref().map(|pins| (pins[0].value.as_str(), pins[0].color)),
                Some(("\"failed\"", PresetColor::Red))
            );
            assert_eq!(status.palette, Some(FieldPalette::Preset(PresetColor::Blue)));
            assert_eq!(status.enabled, Some(False));
            assert_eq!(kept.kept.global.len(), 1);
            store.set(store.get().clone());
            store.flush().unwrap();
            assert_eq!(json(&folder.path().join("formatting.json")), serde_json::from_str::<Json>(&written).unwrap());
        }
    }

    mod table_toggle_formatting {
        use super::*;

        #[test]
        fn formatting_hidden_before_a_quit_is_hidden_after_the_restart() {
            let folder = folder();
            let mut store = Store::new(folder.path(), FormattingFile);
            store.load().unwrap();
            store.set(StoredFormatting { hidden: true, ..store.get().clone() });
            store.flush().unwrap();
            let mut again = Store::new(folder.path(), FormattingFile);
            again.load().unwrap();
            assert!(again.get().hidden);
        }
    }
}
