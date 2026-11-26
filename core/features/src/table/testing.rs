//! What the unit tests of the table area share (`test/unit/table/people.ts`, `test/unit/table/formatting.ts`): *the
//! three people* of `shop.people` as canonical Extended JSON, the leaves of a tree of columns, values and documents
//! written in mongosh syntax, and rules.

#![allow(dead_code, reason = "the helpers of every test of the area, some used by few")]

use super::format_scopes::with_collection_rules;
use super::types::{ColumnNode, Document, TableCollection};
use crate::connection::testing::{from_json, mongo_connection};
use crate::query::parse::parsed_value;
use datardo_shared::feature::Context;
use datardo_shared::formatting_rules::{ConditionRule, FieldRule, FormatRule, KeptFormatting, written_rules};
use datardo_shared::json::Json;
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Arc;

fn document_of(value: Json) -> Document {
    match value {
        Json::Object(document) => document,
        _ => panic!("not a document"),
    }
}

/// Ada, Bob and Cy.
pub(crate) fn people() -> Vec<Document> {
    let int = |value: i32| json!({ "$numberInt": value.to_string() });
    vec![
        document_of(json!({
            "_id": int(1),
            "name": "Ada",
            "address": { "city": "Milano", "zip": "20100" },
            "items": [
                { "sku": "A1", "qty": int(2) },
                { "sku": "B2", "qty": int(1), "options": { "color": "red" } },
            ],
            "tags": ["a", "b"],
        })),
        document_of(json!({
            "_id": int(2), "name": "Bob", "address": "unknown", "email": "bob@example.com", "items": [], "tags": [],
        })),
        document_of(json!({
            "_id": int(3),
            "name": "Cy",
            "address": { "city": "Roma", "geo": { "lat": { "$numberDouble": "41.9" }, "lng": { "$numberDouble": "12.5" } } },
            "items": [{ "sku": "C3", "qty": int(5), "parts": [{ "n": int(1) }] }, int(7)],
        })),
    ]
}

/// The leaves of a tree of columns, written as the cards write them: `address ▸`, `items ▸[]`.
pub(crate) fn leaf_names(nodes: &[ColumnNode]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| match &node.children {
            Some(children) => leaf_names(children),
            None if !node.expandable => vec![node.key.clone()],
            None if node.array => vec![format!("{} ▸[]", node.key)],
            None => vec![format!("{} ▸", node.key)],
        })
        .collect()
}

/// The keys of the leaves of a tree of columns.
pub(crate) fn leaf_keys(nodes: &[ColumnNode]) -> Vec<String> {
    nodes
        .iter()
        .flat_map(|node| match &node.children {
            Some(children) => leaf_keys(children),
            None => vec![node.key.clone()],
        })
        .collect()
}

/// A value written in mongosh syntax, as `query.parse` reads it: canonical Extended JSON.
#[track_caller]
pub(crate) fn value(written: &str) -> Json {
    match parsed_value(written, 0.0, &|| "000000000000000000000000".to_owned()) {
        Ok(value) => value,
        Err(problem) => panic!("{}", datardo_shared::json::to_json(&problem)),
    }
}

/// Documents written in mongosh syntax.
#[track_caller]
pub(crate) fn documents(written: &[&str]) -> Vec<Document> {
    written.iter().map(|each| document_of(value(each))).collect()
}

/// A condition rule of the row, or of a field's cell.
pub(crate) fn condition(id: &str, written: &str, color: &str, field: Option<&str>) -> ConditionRule {
    let mut rule = json!({ "id": id, "condition": written, "color": color });
    if let Some(field) = field {
        rule["field"] = json!(field);
    }
    from_json(rule)
}

/// A field rule in `auto`, with what the test gives it (`more`, an object of its other fields).
pub(crate) fn by_field(id: &str, field: &str, more: &Json) -> FieldRule {
    let mut rule = json!({ "id": id, "kind": "field", "field": field, "target": "cell", "mode": "auto" });
    if let (Some(rule), Some(more)) = (rule.as_object_mut(), more.as_object()) {
        for (key, value) in more {
            rule.insert(key.clone(), value.clone());
        }
    }
    from_json(rule)
}

/// `shop.orders` on Local, the collection of the tests of formatting.
pub(crate) fn orders_place() -> TableCollection {
    TableCollection { connection: "c-local".into(), database: "shop".into(), collection: "orders".into() }
}

/// The app's state with Local saved and the rules of `shop.orders` given (`stateWith` of the tests of formatting).
pub(crate) fn formatting_state(rules: &[FormatRule]) -> AppState {
    let mut state = initial_state();
    state.connections.saved = vec![mongo_connection(&json!({}))];
    state.table.formatting.hidden = false;
    state.table.formatting.kept = with_collection_rules(&KeptFormatting::default(), &orders_place(), rules.to_vec());
    state
}

/// A context of the feature on `shop.orders` of Local, with the rules of `shop.orders` given.
pub(crate) fn formatting_context(feature: &str, rules: &[FormatRule]) -> Context {
    formatting_context_on(feature, rules, crate::query::testing::orders())
}

/// [`formatting_context`] on another target.
pub(crate) fn formatting_context_on(feature: &str, rules: &[FormatRule], target: Target) -> Context {
    Context { state: Arc::new(formatting_state(rules)), target, ..crate::query::testing::context_of(feature) }
}

/// A rule as `formatting.json` writes it (`writtenRules([rule])[0]`).
pub(crate) fn written(rule: &FormatRule) -> Json {
    written_rules(std::slice::from_ref(rule)).into_iter().next().unwrap_or(Json::Null)
}
