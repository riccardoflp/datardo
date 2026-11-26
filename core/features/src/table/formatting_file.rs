//! Ported from `src/features/table/formatting-file.ts`
//! Feature: table.formatting-file
//!
//! What a `.datardo-formatting.json` file holds: JSON with one group of formatting rules per scope and nothing of a
//! connection (no id, no name, no host), the names of the database and the collection only, to say where the rules
//! came from. How it is written, how it is read back without trusting it (Mongoster's `.mongoster-formatting.json`
//! too), and how the rules of a file are added to the rules of a scope. Nothing in it is run: a condition stays text.

use super::format_scopes::RulesByScope;
use super::text;
use crate::js_like::json_text;
use datardo_shared::formatting_rules::{
    FORMAT_SCOPES, FormatRule, FormatScope, LONGEST_FORMATTING_NAME, MOST_FORMATTING_RULES, read_format_rules,
};
use datardo_shared::json::{Json, to_json};
use datardo_shared::text_units::js_slice;
use serde::{Deserialize, Serialize};

/// The version of the file's form, in its `datardoFormatting` property.
pub const FORMATTING_FILE_VERSION: u32 = 1;

/// The characters of a larger file are not read.
pub const LARGEST_FORMATTING_FILE: usize = 1_000_000;

/// The end of the name of a formatting file.
pub const FORMATTING_FILE_SUFFIX: &str = ".datardo-formatting.json";

/// A group of a formatting file: the rules of one scope, and where a database's or a collection's came from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FormattingGroup {
    /// The scope.
    pub scope: FormatScope,
    /// The database the rules came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collection the rules came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The rules.
    pub rules: Vec<FormatRule>,
}

/// The groups of a file that can be used, and how many of its rules could not be read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct FormattingFile {
    /// The groups.
    pub groups: Vec<FormattingGroup>,
    /// How many rules could not be read.
    pub unreadable: usize,
}

/// Why a text is not a formatting file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormattingFileReason {
    /// Over 1 MB.
    TooLarge,
    /// Not JSON.
    NotJson,
    /// Not a file of formatting rules.
    NotFormatting,
    /// Of a later version.
    Newer,
}

/// Why a text is not a formatting file: the reason, which `table.import-formatting` refuses with, and its message.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FormattingFileProblem {
    /// The reason.
    pub reason: FormattingFileReason,
    /// What the user reads.
    pub message: String,
}

/// The place a file says its rules came from: the names of the database and the collection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FilePlace<'a> {
    /// The database.
    pub database: &'a str,
    /// The collection.
    pub collection: &'a str,
}

/// Feature: table.formatting-file
///
/// The text of a formatting file for the chosen scopes of the rules that reach a collection: one group per chosen
/// scope that has rules, the widest first, as JSON indented by two spaces and ending with a line break.
#[must_use]
pub fn formatting_file_text(rules: &RulesByScope, scopes: &[FormatScope], place: FilePlace<'_>) -> String {
    // The widest scope first: a file reads from what applies everywhere to what applies to one collection.
    let groups: Vec<FormattingGroup> = FORMAT_SCOPES
        .into_iter()
        .rev()
        .filter(|scope| scopes.contains(scope) && !rules.of(*scope).is_empty())
        .map(|scope| FormattingGroup {
            scope,
            database: matches!(scope, FormatScope::Database | FormatScope::Collection)
                .then(|| place.database.to_owned()),
            collection: (scope == FormatScope::Collection).then(|| place.collection.to_owned()),
            rules: rules.of(scope).to_vec(),
        })
        .collect();
    let file = serde_json::json!({ "datardoFormatting": FORMATTING_FILE_VERSION, "groups": to_json(&groups) });
    format!("{}\n", serde_json::to_string_pretty(&file).unwrap_or_default())
}

fn place_name(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::String(name)) if !name.is_empty() => Some(js_slice(name, LONGEST_FORMATTING_NAME).to_owned()),
        _ => None,
    }
}

fn problem(reason: FormattingFileReason, message: &str) -> FormattingFileProblem {
    FormattingFileProblem { reason, message: message.to_owned() }
}

/// The groups of a file of Datardo or of Mongoster, or why it is not one.
fn groups_of_value(value: &Json) -> Result<&[Json], FormattingFileProblem> {
    let not_formatting = || problem(FormattingFileReason::NotFormatting, text::formatting_file::NOT_FORMATTING);
    let Json::Object(record) = value else {
        return Err(not_formatting());
    };
    // `??`: a property that is null is read as missing.
    let version = record.get("datardoFormatting").filter(|each| !each.is_null()).or(record.get("mongosterFormatting"));
    let (Some(Json::Number(version)), Some(Json::Array(groups))) = (version, record.get("groups")) else {
        return Err(not_formatting());
    };
    if version.as_f64().unwrap_or(f64::NAN) > f64::from(FORMATTING_FILE_VERSION) {
        return Err(problem(FormattingFileReason::Newer, text::formatting_file::NEWER));
    }
    Ok(groups)
}

fn groups_of(entries: &[Json]) -> FormattingFile {
    let mut groups = Vec::new();
    let mut unreadable = 0;
    for entry in entries {
        let record = entry.as_object();
        let listed = record.and_then(|record| record.get("rules")).filter(|rules| rules.is_array());
        let scope =
            record.and_then(|record| record.get("scope")).and_then(Json::as_str).and_then(FormatScope::from_name);
        let (Some(record), Some(scope)) = (record, scope) else {
            unreadable += listed.and_then(Json::as_array).map_or(0, Vec::len);
            continue;
        };
        let read = read_format_rules(listed);
        unreadable += read.unreadable;
        if !read.rules.is_empty() {
            groups.push(FormattingGroup {
                scope,
                database: place_name(record.get("database")),
                collection: place_name(record.get("collection")),
                rules: read.rules,
            });
        }
    }
    FormattingFile { groups, unreadable }
}

/// Feature: table.formatting-file
///
/// The groups of a file's text, each with the rules it can use (`read_format_rules`), and how many could not be read;
/// or why the text is not a formatting file: over 1 MB, not JSON, not a file of formatting rules, of a later version.
/// A group of an unknown scope is dropped with its rules, counted.
///
/// # Errors
/// Why the text is not a formatting file.
pub fn groups_of_formatting_file(written: &str) -> Result<FormattingFile, FormattingFileProblem> {
    if written.encode_utf16().count() > LARGEST_FORMATTING_FILE {
        return Err(problem(FormattingFileReason::TooLarge, text::formatting_file::TOO_LARGE));
    }
    // A text that is not JSON is the answer, with the parser's message.
    let value: Json = serde_json::from_str(written).map_err(|error| FormattingFileProblem {
        reason: FormattingFileReason::NotJson,
        message: text::formatting_file::not_json(&error.to_string()),
    })?;
    Ok(groups_of(groups_of_value(&value)?))
}

/// A value as text with its keys in order, so that two rules equal but for the order of their fields compare equal.
fn sorted_text(value: &Json) -> String {
    match value {
        Json::Array(items) => format!("[{}]", items.iter().map(sorted_text).collect::<Vec<_>>().join(",")),
        Json::Object(record) => {
            let mut entries: Vec<(&String, &Json)> = record.iter().collect();
            entries.sort_by(|(first, _), (second, _)| first.encode_utf16().cmp(second.encode_utf16()));
            let fields: Vec<String> = entries
                .into_iter()
                .map(|(key, item)| format!("{}:{}", json_text(&Json::String(key.clone())), sorted_text(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        _ => json_text(value),
    }
}

fn without_id(rule: &FormatRule) -> String {
    let mut value = to_json(rule);
    if let Some(record) = value.as_object_mut() {
        record.remove("id");
    }
    sorted_text(&value)
}

fn same_rule(first: &FormatRule, second: &FormatRule) -> bool {
    without_id(first) == without_id(second)
}

/// The rule with another id.
#[must_use]
pub fn with_id(rule: &FormatRule, id: String) -> FormatRule {
    match rule {
        FormatRule::Field(field) => {
            FormatRule::Field(datardo_shared::formatting_rules::FieldRule { id, ..field.clone() })
        }
        FormatRule::Condition(condition) => {
            FormatRule::Condition(datardo_shared::formatting_rules::ConditionRule { id, ..condition.clone() })
        }
    }
}

/// The rules of a scope after an import, and how many were added, were already there, did not fit.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ImportedRules {
    /// The rules of the scope.
    pub rules: Vec<FormatRule>,
    /// How many were added.
    pub added: usize,
    /// How many were already there.
    pub already: usize,
    /// How many did not fit.
    pub over: usize,
}

/// Feature: table.formatting-file
///
/// The rules of a group added after the rules already in a scope, each with a new id from `new_id`: a rule equal to
/// one already there, all but its id, is skipped and counted; past 100 rules, the rest are counted as not fitting.
/// Nothing is replaced.
pub fn rules_with_imported(
    existing: &[FormatRule],
    incoming: &[FormatRule],
    new_id: &mut dyn FnMut() -> String,
) -> ImportedRules {
    let mut imported = ImportedRules { rules: existing.to_vec(), ..ImportedRules::default() };
    for rule in incoming {
        if imported.rules.iter().any(|each| same_rule(each, rule)) {
            imported.already += 1;
        } else if imported.rules.len() >= MOST_FORMATTING_RULES {
            imported.over += 1;
        } else {
            imported.rules.push(with_id(rule, new_id()));
            imported.added += 1;
        }
    }
    imported
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_formatting_file {
        use super::super::*;
        use crate::table::format_scopes::rules_by_scope;
        use crate::table::testing::{by_field, condition};
        use crate::table::types::TableCollection;
        use datardo_shared::formatting_rules::{
            CollectionFormatting, ConnectionFormatting, DatabaseFormatting, KeptFormatting, read_stored_formatting,
        };
        use serde_json::json;

        fn cond(id: &str, written: &str, color: &str, field: Option<&str>) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, field))
        }

        fn kept() -> KeptFormatting {
            let mut database = DatabaseFormatting {
                rules: vec![cond("d", "{ status: \"failed\" }", "red", None)],
                ..DatabaseFormatting::default()
            };
            database.collections.insert(
                "orders".into(),
                CollectionFormatting {
                    rules: vec![cond("o", "{ amount: { $gt: 5 } }", "green", Some("amount"))],
                    off: vec![],
                },
            );
            let mut connection = ConnectionFormatting::default();
            connection.databases.insert("shop".into(), database);
            let mut kept = KeptFormatting {
                global: vec![cond("g", "{ deleted: true }", "gray", None)],
                ..KeptFormatting::default()
            };
            kept.connections.insert("local".into(), connection);
            kept
        }

        fn orders() -> TableCollection {
            TableCollection { connection: "local".into(), database: "shop".into(), collection: "orders".into() }
        }

        fn read(text: &str) -> FormattingFile {
            match groups_of_formatting_file(text) {
                Ok(file) => file,
                Err(problem) => panic!("{}", problem.message),
            }
        }

        fn counter() -> impl FnMut() -> String {
            let mut next = 0;
            move || {
                next += 1;
                format!("new{next}")
            }
        }

        #[test]
        fn writes_the_groups_global_database_and_collection_in_that_order_and_reads_them_back_as_written() {
            let scopes = FORMAT_SCOPES;
            let place = FilePlace { database: "shop", collection: "orders" };
            let text = formatting_file_text(&rules_by_scope(&kept(), &orders()), &scopes, place);
            assert!(text.ends_with("}\n"));
            assert!(text.contains("\n  \"datardoFormatting\": 1,\n"));
            let file = read(&text);
            let places: Vec<_> = file
                .groups
                .iter()
                .map(|group| (group.scope, group.database.as_deref(), group.collection.as_deref()))
                .collect();
            assert_eq!(
                places,
                [
                    (FormatScope::Global, None, None),
                    (FormatScope::Database, Some("shop"), None),
                    (FormatScope::Collection, Some("shop"), Some("orders")),
                ]
            );
            let kept = kept();
            let shop = &kept.connections["local"].databases["shop"];
            let rules: Vec<_> = file.groups.iter().map(|group| group.rules.clone()).collect();
            assert_eq!(rules, [kept.global.clone(), shop.rules.clone(), shop.collections["orders"].rules.clone()]);
            assert_eq!(file.unreadable, 0);
            assert!(!text.contains("local"));
        }

        #[test]
        fn keeps_the_rules_it_can_use_without_unknown_properties_and_counts_the_others_and_an_unknown_scope() {
            let groups = json!([
                {
                    "scope": "collection",
                    "rules": [{ "id": "a", "condition": "{ a: 1 }", "color": "red", "extra": 1 }, { "id": "b", "color": "red" }, "rule"],
                },
                { "scope": "table", "rules": [{ "id": "c", "condition": "{}", "color": "red" }] },
            ]);
            let file = read(&json!({ "datardoFormatting": 1, "groups": groups }).to_string());
            assert_eq!(
                to_json(&file.groups),
                json!([{ "scope": "collection", "rules": [{ "id": "a", "condition": "{ a: 1 }", "color": "red" }] }])
            );
            assert_eq!(file.unreadable, 3);
        }

        #[test]
        fn refuses_what_is_not_a_formatting_file_each_with_its_message() {
            let refused =
                |text: &str| groups_of_formatting_file(text).err().map(|problem| (problem.reason, problem.message));
            let not_formatting = "The file is not a file of formatting rules exported from Datardo or Mongoster.";
            assert_eq!(refused("[]"), Some((FormattingFileReason::NotFormatting, not_formatting.to_owned())));
            assert_eq!(
                refused("{ \"groups\": [] }"),
                Some((FormattingFileReason::NotFormatting, not_formatting.to_owned()))
            );
            assert_eq!(
                refused("{ \"datardoFormatting\": 2, \"groups\": [] }"),
                Some((
                    FormattingFileReason::Newer,
                    "The file was exported by a newer Datardo: update Datardo to import it.".to_owned()
                ))
            );
            assert_eq!(
                refused(&" ".repeat(1_000_001)),
                Some((
                    FormattingFileReason::TooLarge,
                    "The file is larger than 1 MB: it is not a file of formatting rules.".to_owned()
                ))
            );
            let not_json = refused("{").unwrap();
            assert_eq!(not_json.0, FormattingFileReason::NotJson);
            assert!(not_json.1.starts_with("The file is not JSON: "));
        }

        #[test]
        fn reads_mongoster_s_file_its_condition_rules_without_kind_and_its_field_rule() {
            let mongoster = json!({
                "mongosterFormatting": 1,
                "groups": [{
                    "scope": "global",
                    "rules": [
                        { "id": "a", "condition": "{ status: \"failed\" }", "color": "red" },
                        { "id": "b", "kind": "condition", "condition": "{ ok: true }", "field": "ok", "color": "green" },
                        { "id": "c", "kind": "field", "field": "status", "target": "row", "mode": "values" },
                    ],
                }],
            });
            let file = read(&mongoster.to_string());
            let ids: Vec<&str> = file.groups[0].rules.iter().map(FormatRule::id).collect();
            assert_eq!(ids, ["a", "b", "c"]);
            assert_eq!(file.unreadable, 0);
        }

        #[test]
        fn reads_a_field_rule_back_as_written_and_an_unknown_target_mode_palette_or_scale_color_as_cell_and_auto() {
            let rule = by_field(
                "f",
                "status",
                &json!({
                    "target": "row", "mode": "scale", "min": 0, "max": 10, "scale": { "from": "red", "to": "green" },
                    "pinned": [{ "value": "\"gone\"", "color": "gray" }], "palette": "blue", "name": "By status",
                    "enabled": false,
                }),
            );
            let rule = FormatRule::Field(rule);
            assert_eq!(read_format_rules(Some(&json!([to_json(&rule)]))).rules, [rule]);
            let odd = json!({ "id": "g", "kind": "field", "field": " status ", "target": "side", "mode": "pie",
                "palette": "mauve", "scale": { "to": "x" } });
            assert_eq!(
                read_format_rules(Some(&json!([odd]))).rules,
                [FormatRule::Field(by_field("g", "status", &json!({})))]
            );
        }

        #[test]
        fn adds_the_rules_of_a_file_after_those_of_a_scope_with_new_ids_skipping_one_equal_but_for_its_id() {
            let existing = vec![cond("x", "{ a: 1 }", "red", None), cond("y", "{ b: 1 }", "blue", None)];
            let incoming = vec![
                serde_json::from_value::<FormatRule>(
                    json!({ "color": "blue", "condition": "{ b: 1 }", "id": "other" }),
                )
                .unwrap(),
                cond("p", "{ c: 1 }", "green", None),
                cond("q", "{ d: 1 }", "teal", Some("d")),
            ];
            let result = rules_with_imported(&existing, &incoming, &mut counter());
            let ids: Vec<&str> = result.rules.iter().map(FormatRule::id).collect();
            assert_eq!(ids, ["x", "y", "new1", "new2"]);
            assert_eq!((result.added, result.already, result.over), (2, 1, 0));
            assert_eq!(rules_with_imported(&result.rules, &incoming, &mut counter()).added, 0);
        }

        #[test]
        fn counts_the_rules_past_100_of_a_scope_as_not_fitting() {
            let full: Vec<FormatRule> =
                (0..99).map(|index| cond(&format!("r{index}"), &format!("{{ n: {index} }}"), "red", None)).collect();
            let result = rules_with_imported(
                &full,
                &[cond("a", "{ a: 1 }", "red", None), cond("b", "{ b: 1 }", "red", None)],
                &mut counter(),
            );
            assert_eq!((result.added, result.already, result.over), (1, 0, 1));
            assert_eq!(result.rules.len(), 100);
        }

        #[test]
        fn reads_the_rules_of_formatting_json_with_the_same_rules_100_at_most_in_a_scope() {
            let many: Vec<Json> =
                (0..120).map(|index| json!({ "id": format!("r{index}"), "condition": "{}", "color": "red" })).collect();
            let stored = read_stored_formatting(Some(&json!({
                "version": 1,
                "hidden": true,
                "global": many,
                "connections": {
                    "local": {
                        "rules": [{ "id": "c", "condition": "{}", "color": "mauve" }],
                        "databases": { "shop": { "rules": [], "collections": { "orders": { "rules": [], "off": ["global", "table"] } } } },
                    },
                    "broken": "x",
                },
            })));
            assert!(stored.hidden);
            assert_eq!(stored.kept.global.len(), 100);
            assert!(stored.kept.connections["local"].rules.is_empty());
            assert_eq!(
                stored.kept.connections["local"].databases["shop"].collections["orders"].off,
                [FormatScope::Global]
            );
            assert_eq!(stored.kept.connections.keys().collect::<Vec<_>>(), ["local"]);
            assert_eq!(
                to_json(&read_stored_formatting(Some(&Json::Null))),
                json!({ "hidden": false, "global": [], "connections": {} })
            );
        }
    }
}
