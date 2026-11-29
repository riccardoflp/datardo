//! Ported from `src/features/monitor/query-shape.ts`
//! Feature: monitor.query-shape
//!
//! A query with its literal values replaced by `?`, on one line: what makes two runs of the same query with other
//! values one row of the Slow queries section. Field names keep their order, a field path (`"$customerId"`) stays, a
//! list of values of any length is `[?]`, and the numbers of a sort and of a projection stay. Ported from Mongoster's
//! `src/shared/profile.ts › shapeOf`, `shapeOfQuery`. The query parts are Extended JSON, canonical or relaxed.

use super::parts::ejson::{JsonRecord, is_regular_expression, is_typed_value, number_of, record_of};
use super::types::QueryParts;
use datardo_shared::js::{js_number_text, json_text};
use datardo_shared::json::Json;

/// The parts and the stages inside which numbers and booleans are the shape (rule 5).
const KEEPING_PARTS: [&str; 4] = ["sort", "projection", "$sort", "$project"];

/// Whether a key is written bare: `/^[A-Za-z_$][\w$]*$/`.
fn is_bare_key(key: &str) -> bool {
    let mut characters = key.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$')
}

fn key_text(key: &str) -> String {
    if is_bare_key(key) { key.to_owned() } else { json_text(&Json::String(key.to_owned())) }
}

/// Whether a string has the form of a field path (`"$total"`, `"$items.qty"`) or of a variable (`"$$ROOT"`):
/// `/^\$\$?[A-Za-z_][\w.]*$/`. A value may start with `$` too (a password hash such as `"$2b$10$…"`, a price such as
/// `"$19.99"`), and is then no path.
fn is_field_path(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('$') else {
        return false;
    };
    let rest = rest.strip_prefix('$').unwrap_or(rest);
    let mut characters = rest.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '.')
}

/// Whether a number is what a sort or a projection says of a field: 1, -1 or 0; any other is a value.
#[allow(clippy::float_cmp)]
fn is_field_direction(number: f64) -> bool {
    number == 1.0 || number == -1.0 || number == 0.0
}

fn typed_shape(value: &Json, keep: bool) -> String {
    if is_regular_expression(value) {
        return "/?/".to_owned();
    }
    match number_of(value) {
        Some(number) if keep && is_field_direction(number) => js_number_text(number),
        _ => "?".to_owned(),
    }
}

fn list_shape(items: &[Json], keep: bool) -> String {
    if items.is_empty() {
        return "[]".to_owned();
    }
    let mut shapes: Vec<String> = Vec::new();
    for item in items {
        let shape = value_shape(item, keep);
        if !shapes.contains(&shape) {
            shapes.push(shape);
        }
    }
    if shapes.len() == 1 && shapes.first().is_some_and(|shape| shape == "?") {
        "[?]".to_owned()
    } else {
        format!("[{}]", shapes.join(", "))
    }
}

fn document_shape(value: &JsonRecord, keep: bool) -> String {
    if value.is_empty() {
        return "{}".to_owned();
    }
    let fields: Vec<String> = value
        .iter()
        .map(|(key, item)| {
            format!("{}: {}", key_text(key), value_shape(item, keep || KEEPING_PARTS.contains(&key.as_str())))
        })
        .collect();
    format!("{{ {} }}", fields.join(", "))
}

/// The shape of one value; `keep` inside a sort or a projection, where numbers and booleans are the shape.
#[must_use]
pub fn value_shape(value: &Json, keep: bool) -> String {
    match value {
        Json::Null => "?".to_owned(),
        Json::Array(items) => list_shape(items, keep),
        Json::Object(_) => {
            if is_typed_value(value) {
                typed_shape(value, keep)
            } else {
                record_of(value).map_or_else(|| "?".to_owned(), |record| document_shape(record, keep))
            }
        }
        Json::String(text) if is_field_path(text) => json_text(value),
        Json::Number(number) if keep && number.as_f64().is_some_and(is_field_direction) => {
            js_number_text(number.as_f64().unwrap_or(f64::NAN))
        }
        Json::Bool(boolean) if keep => boolean.to_string(),
        _ => "?".to_owned(),
    }
}

/// The kinds whose shape is `{}` when they have no part at all.
const FILTER_KINDS: [&str; 3] = ["find", "count", "distinct"];

/// Feature: monitor.query-shape — the shape of a query of a kind of operation.
#[must_use]
pub fn query_shape(kind: &str, query: &QueryParts) -> String {
    if kind == "aggregate" {
        return list_shape(query.pipeline.as_deref().unwrap_or_default(), false);
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(filter) = &query.filter {
        parts.push(value_shape(filter, false));
    }
    if let Some(sort) = &query.sort {
        parts.push(format!("sort {}", value_shape(sort, true)));
    }
    if let Some(projection) = &query.projection {
        parts.push(format!("project {}", value_shape(projection, true)));
    }
    if let Some(update) = &query.update {
        parts.push(format!("update {}", value_shape(update, false)));
    }
    if parts.is_empty() {
        return if FILTER_KINDS.contains(&kind) { "{}".to_owned() } else { String::new() };
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    fn parts(value: Json) -> QueryParts {
        serde_json::from_value(value).unwrap_or_default()
    }

    mod monitor_query_shape {
        use super::*;

        #[test]
        fn gives_the_shape_of_each_of_the_worked_examples() {
            let examples = [
                (
                    "find",
                    json!({ "filter": { "status": "paid", "age": { "$gt": 30 } } }),
                    "{ status: ?, age: { $gt: ? } }",
                ),
                (
                    "find",
                    json!({ "filter": { "status": "new" }, "sort": { "createdAt": -1 }, "projection": { "name": 1, "_id": 0 } }),
                    "{ status: ? } · sort { createdAt: -1 } · project { name: 1, _id: 0 }",
                ),
                ("find", json!({ "filter": { "status": { "$in": ["a", "b", "c"] } } }), "{ status: { $in: [?] } }"),
                ("find", json!({ "filter": { "tags": { "$in": [] } } }), "{ tags: { $in: [] } }"),
                (
                    "find",
                    json!({ "filter": { "$or": [{ "a": 1 }, { "b": 2 }, { "a": 5 }] } }),
                    "{ $or: [{ a: ? }, { b: ? }] }",
                ),
                (
                    "find",
                    json!({ "filter": {
                        "name": { "$regularExpression": { "pattern": "^ma", "options": "i" } },
                        "_id": { "$oid": "65f1c0de9a1b2c3d4e5f6a2c" }
                    } }),
                    "{ name: /?/, _id: ? }",
                ),
                (
                    "find",
                    json!({ "filter": { "address.city": "Rome", "deletedAt": null } }),
                    "{ \"address.city\": ?, deletedAt: ? }",
                ),
                ("find", json!({}), "{}"),
                ("count", json!({ "filter": {} }), "{}"),
                (
                    "update",
                    json!({ "filter": { "_id": 7 }, "update": { "$set": { "status": "paid" } } }),
                    "{ _id: ? } · update { $set: { status: ? } }",
                ),
                (
                    "aggregate",
                    json!({ "pipeline": [
                        { "$match": { "status": "paid" } },
                        { "$sort": { "total": -1 } },
                        { "$group": { "_id": "$customerId", "n": { "$sum": 1 } } },
                        { "$limit": 10 }
                    ] }),
                    "[{ $match: { status: ? } }, { $sort: { total: -1 } }, { $group: { _id: \"$customerId\", n: { $sum: ? } } }, { $limit: ? }]",
                ),
                (
                    "aggregate",
                    json!({ "pipeline": [{ "$project": { "name": 1, "active": true } }] }),
                    "[{ $project: { name: 1, active: true } }]",
                ),
                ("insert", json!({}), ""),
            ];
            for (kind, query, shape) in examples {
                assert_eq!(query_shape(kind, &parts(query)), shape);
            }
        }

        #[test]
        fn gives_status_paid_and_status_new_the_same_shape_and_state_paid_another() {
            let paid = query_shape("find", &parts(json!({ "filter": { "status": "paid" } })));
            assert_eq!(query_shape("find", &parts(json!({ "filter": { "status": "new" } }))), paid);
            assert_ne!(query_shape("find", &parts(json!({ "filter": { "state": "paid" } }))), paid);
        }

        #[test]
        fn counts_the_order_of_the_fields() {
            assert_ne!(
                query_shape("find", &parts(json!({ "filter": { "a": 1, "b": 2 } }))),
                query_shape("find", &parts(json!({ "filter": { "b": 2, "a": 1 } })))
            );
        }

        #[test]
        fn gives_in_lists_of_1_and_of_500_values_the_same_shape() {
            let many: Vec<Json> = (0..500).map(Json::from).collect();
            assert_eq!(
                query_shape("find", &parts(json!({ "filter": { "_id": { "$in": [1] } } }))),
                query_shape("find", &parts(json!({ "filter": { "_id": { "$in": many } } })))
            );
        }

        #[test]
        fn tells_a_sort_by_created_at_1_from_one_by_created_at_minus_1_also_in_canonical_extended_json() {
            let ascending = query_shape("find", &parts(json!({ "sort": { "createdAt": int(1) } })));
            assert_eq!(ascending, "sort { createdAt: 1 }");
            assert_eq!(
                query_shape("find", &parts(json!({ "sort": { "createdAt": int(-1) } }))),
                "sort { createdAt: -1 }"
            );
        }

        #[test]
        fn keeps_only_the_strings_of_a_field_path_and_the_numbers_a_sort_or_a_projection_says_of_a_field() {
            let update = json!({ "filter": { "_id": 7 }, "update": { "$set": {
                "hash": "$2b$10$N9qo8uLOickgx2ZMRZoMye", "price": "$19.99", "copy": "$a.b", "all": "$$ROOT" } } });
            assert_eq!(
                query_shape("update", &parts(update)),
                "{ _id: ? } · update { $set: { hash: ?, price: ?, copy: \"$a.b\", all: \"$$ROOT\" } }"
            );
            let find = json!({ "projection": {
                "a": 1, "b": true, "c": { "$literal": 4242 }, "d": { "$cond": ["$x", 7, false] }, "e": int(42) } });
            assert_eq!(
                query_shape("find", &parts(find)),
                "project { a: 1, b: true, c: { $literal: ? }, d: { $cond: [\"$x\", ?, false] }, e: ? }"
            );
        }

        #[test]
        fn makes_a_canonical_number_of_a_filter_a_question_mark() {
            assert_eq!(
                query_shape("find", &parts(json!({ "filter": { "total": { "$gt": int(100) } } }))),
                "{ total: { $gt: ? } }"
            );
        }
    }
}
