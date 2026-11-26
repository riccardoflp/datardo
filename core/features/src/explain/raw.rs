//! Ported from `src/features/explain/raw.ts`
//! Feature: explain.raw
//!
//! Everything the server returned, as a tree, in place of the summary: an object is a row with `{`, its fields under it
//! and `}`, an array the same with `[` and `]`; a value is written in mongosh syntax with its type, a Long staying a
//! Long. The fields are in the order of the server, and nothing is left out or cut. The first three levels start
//! unfolded and the deeper ones folded; a click on a row folds or unfolds it, and a folded row reads its size.

use super::text;
use crate::aggregate::mongosh::format::{Layout, formatted_value, is_typed_value};
use crate::js_like::{js_entries, json_text};
use crate::schema::types::{BsonType, bson_type_of};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// The levels that start unfolded: the output itself and the two under it.
pub const UNFOLDED_LEVELS: usize = 3;

/// What the raw output is drawn from: the output kept by `explain.run`, and the rows whose fold the user changed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RawState {
    /// The output.
    pub output: Json,
    /// The paths of the rows folded or unfolded by a click, against how they start.
    pub toggled: Vec<String>,
}

/// The bracket a row that opens starts with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum OpenBracket {
    /// `{`, a document.
    #[serde(rename = "{")]
    Brace,
    /// `[`, a list.
    #[serde(rename = "[")]
    Square,
}

/// The bracket a row that closes ends with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum CloseBracket {
    /// `}`, a document.
    #[serde(rename = "}")]
    Brace,
    /// `]`, a list.
    #[serde(rename = "]")]
    Square,
}

/// One row of the tree.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RawRow {
    /// A document or a list that is not empty.
    Open {
        /// Its level, 0 for the output.
        depth: usize,
        /// The name of the field, or the index of the item, in its parent; absent for the output itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// Its path ([`raw_path`]).
        path: String,
        /// `{` or `[`.
        bracket: OpenBracket,
        /// Whether it is folded.
        folded: bool,
        /// *3 fields* or *2 items*, read while folded.
        size: String,
        /// The toggled paths a click on the row leads to.
        next: Vec<String>,
    },
    /// The end of a row that opens, when it is unfolded.
    Close {
        /// Its level.
        depth: usize,
        /// `}` or `]`.
        bracket: CloseBracket,
    },
    /// A value.
    Value {
        /// Its level.
        depth: usize,
        /// The name of the field, or the index of the item; absent for the output itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// In mongosh syntax: `NumberLong(1200)`, `ISODate("2024-03-01T10:20:30.123Z")`.
        text: String,
        /// The type the value is colored by.
        #[serde(rename = "type")]
        type_: BsonType,
    },
}

/// What `explain.raw` shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RawView {
    /// The rows.
    pub rows: Vec<RawRow>,
}

/// The path of a row: the keys from the output to it, as JSON so that no key can be mistaken for another.
#[must_use]
pub fn raw_path(keys: &[String]) -> String {
    json_text(&Json::Array(keys.iter().map(|key| Json::String(key.clone())).collect()))
}

/// The items of a value drawn as a row that opens, by their names: a document or a list that is not empty and not a
/// typed value.
fn opening_entries(value: &Json) -> Option<(bool, Vec<(String, &Json)>)> {
    match value {
        Json::Array(items) if !items.is_empty() => {
            Some((true, items.iter().enumerate().map(|(index, item)| (index.to_string(), item)).collect()))
        }
        Json::Object(document) if !document.is_empty() && !is_typed_value(value) => {
            Some((false, js_entries(document).into_iter().map(|(key, item)| (key.clone(), item)).collect()))
        }
        _ => None,
    }
}

fn rows_of(value: &Json, keys: &[String], key: Option<&str>, toggled: &[String], rows: &mut Vec<RawRow>) {
    let depth = keys.len();
    let named = key.map(str::to_owned);
    let Some((list, entries)) = opening_entries(value) else {
        rows.push(RawRow::Value {
            depth,
            key: named,
            text: formatted_value(value, Layout::OneLine),
            type_: bson_type_of(Some(value)),
        });
        return;
    };
    let path = raw_path(keys);
    let is_toggled = toggled.contains(&path);
    let folded = (depth >= UNFOLDED_LEVELS) != is_toggled;
    let next = if is_toggled {
        toggled.iter().filter(|each| **each != path).cloned().collect()
    } else {
        toggled.iter().cloned().chain(std::iter::once(path.clone())).collect()
    };
    #[allow(clippy::cast_precision_loss)]
    let count = entries.len() as f64;
    let size = if list { text::raw_size::items(count) } else { text::raw_size::fields(count) };
    let bracket = if list { OpenBracket::Square } else { OpenBracket::Brace };
    rows.push(RawRow::Open { depth, key: named, path, bracket, folded, size, next });
    if folded {
        return;
    }
    for (name, item) in entries {
        let mut inner = keys.to_vec();
        inner.push(name.clone());
        rows_of(item, &inner, Some(&name), toggled, rows);
    }
    rows.push(RawRow::Close { depth, bracket: if list { CloseBracket::Square } else { CloseBracket::Brace } });
}

/// Feature: explain.raw — the rows of the raw output.
#[must_use]
pub fn view(state: &RawState) -> RawView {
    let mut rows = Vec::new();
    rows_of(&state.output, &[], None, &state.toggled, &mut rows);
    RawView { rows }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod explain_raw {
        use super::super::*;
        use crate::explain::testing::{explain_reply, int};
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn keys(names: &[&str]) -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        }

        fn rows(output: &Json, toggled: Vec<String>) -> Vec<RawRow> {
            view(&RawState { output: output.clone(), toggled }).rows
        }

        /// The row that opens at these keys: its folding, its size, its bracket and where a click leads.
        fn open_at<'a>(rows: &'a [RawRow], at: &[&str]) -> (&'a bool, &'a str, OpenBracket, &'a Vec<String>) {
            let path = raw_path(&keys(at));
            rows.iter()
                .find_map(|row| match row {
                    RawRow::Open { path: found, folded, size, bracket, next, .. } if *found == path => {
                        Some((folded, size.as_str(), *bracket, next))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("No row opens at {path}"))
        }

        fn keys_at_depth(rows: &[RawRow], at: usize) -> Vec<String> {
            rows.iter()
                .filter_map(|row| match row {
                    RawRow::Open { depth, key, .. } | RawRow::Value { depth, key, .. } if *depth == at => {
                        Some(key.clone().unwrap_or_default())
                    }
                    _ => None,
                })
                .collect()
        }

        /// The values: their key, their text, their type and their depth.
        fn values(rows: &[RawRow]) -> Vec<(String, String, BsonType, usize)> {
            rows.iter()
                .filter_map(|row| match row {
                    RawRow::Value { depth, key, text, type_ } => {
                        Some((key.clone().unwrap_or_default(), text.clone(), *type_, *depth))
                    }
                    _ => None,
                })
                .collect()
        }

        #[test]
        fn shows_the_fields_of_the_output_at_the_first_level_in_the_order_of_the_server() {
            let output = explain_reply("find-ixscan");
            let found = keys_at_depth(&rows(&output, vec![]), 1);
            let server: Vec<String> = output.as_object().unwrap().keys().cloned().collect();
            assert_eq!(found, server);
            assert_eq!(found[..3], keys(&["explainVersion", "queryPlanner", "executionStats"]));
            assert!(found.contains(&"serverInfo".to_owned()));
        }

        #[test]
        fn starts_the_input_stage_of_execution_stages_folded_reading_its_number_of_fields_and_unfolds_it_on_a_click() {
            let output = explain_reply("find-ixscan");
            let input_stage = ["executionStats", "executionStages", "inputStage"];
            let started = rows(&output, vec![]);
            assert!(!open_at(&started, &["executionStats", "executionStages"]).0);
            let (folded, size, bracket, next) = open_at(&started, &input_stage);
            assert_eq!((*folded, size, bracket), (true, "24 fields", OpenBracket::Brace));
            assert!(!values(&started).iter().any(|(key, ..)| key == "keysExamined"));
            let unfolded = rows(&output, next.clone());
            assert!(!open_at(&unfolded, &input_stage).0);
            assert!(values(&unfolded).iter().any(|(key, _, _, depth)| key == "keysExamined" && *depth == 4));
            assert!(open_at(&unfolded, &input_stage).3.is_empty());
        }

        #[test]
        fn folds_a_level_that_starts_unfolded_on_a_click_and_closes_each_row_it_opens() {
            let output = explain_reply("find-collscan");
            let started = rows(&output, vec![]);
            let next = open_at(&started, &["queryPlanner"]).3.clone();
            let folded = rows(&output, next);
            assert!(*open_at(&folded, &["queryPlanner"]).0);
            assert!(folded.len() < started.len());
            let opened = started.iter().filter(|row| matches!(row, RawRow::Open { folded: false, .. })).count();
            assert_eq!(started.iter().filter(|row| matches!(row, RawRow::Close { .. })).count(), opened);
            assert_eq!(to_json(started.last().unwrap()), json!({ "kind": "close", "depth": 0, "bracket": "}" }));
        }

        #[test]
        fn gives_the_rejected_plans_that_the_summary_only_counts_whole() {
            let output = explain_reply("find-ixscan-sort");
            let rejected = ["queryPlanner", "rejectedPlans"];
            let started = rows(&output, vec![]);
            let (_, size, bracket, _) = open_at(&started, &rejected);
            assert_eq!((bracket, size), (OpenBracket::Square, "1 item"));
            let (folded, _, _, next) = open_at(&started, &["queryPlanner", "rejectedPlans", "0"]);
            assert!(*folded);
            let mut toggled = next.clone();
            toggled.push(raw_path(&keys(&["queryPlanner", "rejectedPlans", "0", "inputStage"])));
            let whole = rows(&output, toggled);
            assert!(values(&whole).iter().any(|(key, text, ..)| key == "indexName" && text == "\"createdAt_-1\""));
        }

        #[test]
        fn shows_the_timestamp_and_the_binary_signature_of_cluster_time_with_their_types() {
            let started = rows(&explain_reply("find-collscan"), vec![]);
            let found = values(&started);
            let (_, text, type_, depth) = found.iter().find(|(key, ..)| key == "clusterTime").unwrap();
            assert_eq!((*type_, *depth), (BsonType::Timestamp, 2));
            let inner = text.strip_prefix("Timestamp({ t: ").and_then(|rest| rest.strip_suffix(" })")).unwrap();
            let (t, i) = inner.split_once(", i: ").unwrap();
            assert!(
                t.bytes().all(|byte| byte.is_ascii_digit()) && i.bytes().all(|byte| byte.is_ascii_digit()),
                "{text}"
            );
            assert!(!open_at(&started, &["$clusterTime", "signature"]).0);
            assert_eq!(found.iter().find(|(key, ..)| key == "hash").unwrap().2, BsonType::BinData);
            assert_eq!(found.iter().find(|(key, ..)| key == "keyId").unwrap().2, BsonType::Int);
        }

        #[test]
        fn writes_each_value_in_mongosh_syntax_with_its_type_a_long_staying_a_long_nothing_cut() {
            let long = "x".repeat(5000);
            let output = json!({
                "n": { "$numberLong": "1200" },
                "at": { "$date": { "$numberLong": "1709288430123" } },
                "d": { "$numberDouble": "1.5" },
                "i": int(3),
                "text": long,
                "none": null,
                "empty": {},
                "list": [],
            });
            let found = values(&rows(&output, vec![]));
            let types: Vec<(&str, BsonType)> = found.iter().map(|(key, _, type_, _)| (key.as_str(), *type_)).collect();
            assert_eq!(
                types,
                vec![
                    ("n", BsonType::Long),
                    ("at", BsonType::Date),
                    ("d", BsonType::Double),
                    ("i", BsonType::Int),
                    ("text", BsonType::String),
                    ("none", BsonType::Null),
                    ("empty", BsonType::Object),
                    ("list", BsonType::Array),
                ]
            );
            assert!(found[0].1.contains("1200"));
            assert_ne!(found[0].1, "1200");
            assert_eq!(found[1].1, "ISODate(\"2024-03-01T10:20:30.123Z\")");
            assert_eq!(found[4].1, json_text(&Json::String(long)));
        }

        #[test]
        fn draws_an_output_that_is_not_a_document_as_one_value() {
            assert_eq!(
                to_json(&rows(&json!("nothing"), vec![])),
                json!([{ "kind": "value", "depth": 0, "text": "\"nothing\"", "type": "string" }])
            );
        }
    }
}
