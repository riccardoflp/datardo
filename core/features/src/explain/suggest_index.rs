//! Ported from `src/features/explain/suggest-index.ts`
//! Feature: explain.suggest-index
//!
//! The keys of an index that would serve a filter and a sort, by the rule of equality, sort, range (ESR): the equality
//! fields of the filter, then the fields of the sort, then the range fields. Creating the index is `index.create`.

use super::types::{IndexKey, JsonDocument, json_document};
use crate::aggregate::mongosh::format::{Layout, formatted_value, is_typed_value};
use crate::aggregate::mongosh::parse::js_ordered;
use crate::js_like::{js_entries, number_of_text};
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// The operators that make a field a range field when it has neither `$eq` nor `$in` (rule 3).
pub const RANGE_OPERATORS: [&str; 9] = ["$gt", "$gte", "$lt", "$lte", "$ne", "$nin", "$regex", "$exists", "$not"];

/// A document of operators only, `{ $gte: 1 }`: not a value of a BSON type such as `{ $oid: "…" }`.
fn operators_of(value: &Json) -> Option<&JsonDocument> {
    let document = value.as_object()?;
    if is_typed_value(value) || document.is_empty() || !document.keys().all(|key| key.starts_with('$')) {
        return None;
    }
    Some(document)
}

fn is_regular_expression(value: &Json) -> bool {
    value.as_object().is_some_and(|document| document.contains_key("$regularExpression"))
}

/// What a condition makes of its field.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConditionKind {
    Equality,
    Range,
    None,
}

/// What a condition makes of its field: an equality field, a range field, or neither (rules 2 to 4).
fn condition_kind(condition: &Json) -> ConditionKind {
    if is_regular_expression(condition) {
        return ConditionKind::Range;
    }
    let Some(operators) = operators_of(condition) else {
        return ConditionKind::Equality;
    };
    if operators.contains_key("$eq") || operators.contains_key("$in") {
        return ConditionKind::Equality;
    }
    if operators.keys().any(|operator| RANGE_OPERATORS.contains(&operator.as_str())) {
        return ConditionKind::Range;
    }
    if operators.contains_key("$elemMatch") { ConditionKind::Equality } else { ConditionKind::None }
}

/// The direction of a field of the sort: `-1` for minus one of any number type, ascending otherwise.
fn direction(value: Option<&Json>) -> i32 {
    let Some(value) = value else {
        return 1;
    };
    if value.as_f64() == Some(-1.0) {
        return -1;
    }
    let Some(document) = value.as_object() else {
        return 1;
    };
    let inner = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"]
        .iter()
        .find_map(|name| document.get(*name).filter(|inner| !inner.is_null()));
    match inner {
        Some(Json::String(text)) if number_of_text(text) == -1.0 => -1,
        _ => 1,
    }
}

/// Feature: explain.suggest-index — the keys, in order, for a parsed filter and sort (canonical Extended JSON); `None`
/// when there is none. A filter that is not an object gives the keys of the sort alone.
#[must_use]
pub fn suggested_index(filter: Option<&Json>, sort: Option<&Json>) -> Option<Vec<IndexKey>> {
    let mut equality: Vec<&str> = Vec::new();
    let mut range: Vec<&str> = Vec::new();
    let fields = json_document(filter).map(js_entries).unwrap_or_default();
    for (field, condition) in fields {
        if field.starts_with('$') {
            continue;
        }
        match condition_kind(condition) {
            ConditionKind::Equality => equality.push(field),
            ConditionKind::Range => range.push(field),
            ConditionKind::None => {}
        }
    }
    let mut keys: Vec<IndexKey> =
        equality.into_iter().map(|field| IndexKey { field: field.to_owned(), direction: 1 }).collect();
    let has = |keys: &[IndexKey], field: &str| keys.iter().any(|key| key.field == field);
    let sorted = json_document(sort).map(js_entries).unwrap_or_default();
    for (field, value) in sorted {
        if !has(&keys, field) {
            keys.push(IndexKey { field: field.clone(), direction: direction(Some(value)) });
        }
    }
    for field in range {
        if !has(&keys, field) {
            keys.push(IndexKey { field: field.to_owned(), direction: 1 });
        }
    }
    if keys.is_empty() { None } else { Some(keys) }
}

/// The keys as the index dialog takes them: a document of canonical Extended JSON, `{ status: 1, createdAt: -1 }`.
#[must_use]
pub fn index_keys_document(keys: &[IndexKey]) -> Json {
    let mut document = JsonObject::new();
    for key in keys {
        document.insert(key.field.clone(), json!({ "$numberInt": key.direction.to_string() }));
    }
    Json::Object(js_ordered(document))
}

/// The keys in mongosh syntax, as the Explain section shows them: `{ status: 1, createdAt: -1, total: 1 }`.
#[must_use]
pub fn index_keys_text(keys: &[IndexKey]) -> String {
    formatted_value(&index_keys_document(keys), Layout::OneLine)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod explain_suggest_index {
        use super::super::*;
        use crate::aggregate::mongosh::parse::parsed_value;
        use crate::explain::run::{explain_result, index_query_of_pipeline};
        use crate::explain::testing::{explain_reply, replies};

        /// A value of mongosh syntax as `query.parse` gives it: canonical Extended JSON.
        fn value(text: &str) -> Json {
            parsed_value(text, Some(0.0), Some(Box::new(|| "000000000000000000000000".to_owned()))).unwrap()
        }

        /// The keys suggested for a filter and a sort, as the Explain section writes them; `nothing` when there is
        /// none.
        fn keys_of(filter: &str, sort: Option<&str>) -> String {
            let sort = sort.map(value);
            suggested_index(Some(&value(filter)), sort.as_ref())
                .map_or_else(|| "nothing".to_owned(), |keys| index_keys_text(&keys))
        }

        fn key(field: &str, direction: i32) -> IndexKey {
            IndexKey { field: field.to_owned(), direction }
        }

        #[test]
        fn suggests_for_each_filter_and_sort_the_keys() {
            let cases: [(&str, Option<&str>, &str); 11] = [
                (
                    "{ status: \"paid\", total: { $gte: 100 } }",
                    Some("{ createdAt: -1 }"),
                    "{ status: 1, createdAt: -1, total: 1 }",
                ),
                (
                    "{ age: { $gte: 18 }, status: \"active\", country: { $in: [\"it\", \"fr\"] } }",
                    Some("{ createdAt: -1 }"),
                    "{ status: 1, country: 1, createdAt: -1, age: 1 }",
                ),
                ("{ status: \"paid\" }", Some("{ status: -1, createdAt: -1 }"), "{ status: 1, createdAt: -1 }"),
                ("{ name: /^ma/i }", None, "{ name: 1 }"),
                (
                    "{ name: /^a/, a: { $ne: 1 }, b: { $exists: true }, c: { $eq: 2 }, tags: { $elemMatch: { k: \"x\" } } }",
                    None,
                    "{ c: 1, tags: 1, name: 1, a: 1, b: 1 }",
                ),
                ("{ a: { $gt: 1, $in: [1, 2] }, b: { $size: 2 }, c: { $all: [1] }, d: null }", None, "{ a: 1, d: 1 }"),
                ("{ $or: [{ a: 1 }, { b: 2 }], c: 1 }", None, "{ c: 1 }"),
                (
                    "{ _id: ObjectId(\"0123456789abcdef01234567\"), d: ISODate(\"2024-01-01T00:00:00Z\") }",
                    None,
                    "{ _id: 1, d: 1 }",
                ),
                ("{}", Some("{ ts: -1 }"), "{ ts: -1 }"),
                ("{ $expr: { $gt: [\"$a\", \"$b\"] } }", None, "nothing"),
                ("{}", Some("{}"), "nothing"),
            ];
            for (filter, sort, keys) in cases {
                assert_eq!(keys_of(filter, sort), keys, "{filter} {sort:?}");
            }
        }

        #[test]
        fn gives_a_pipeline_that_starts_with_match_and_sort_their_keys_and_one_that_starts_with_group_none() {
            let match_then_sort = [value("{ $match: { status: \"paid\" } }"), value("{ $sort: { createdAt: -1 } }")];
            let query = index_query_of_pipeline(&match_then_sort);
            let keys = suggested_index(query.filter.as_ref(), query.sort.as_ref());
            assert_eq!(
                keys.map_or_else(|| "nothing".to_owned(), |keys| index_keys_text(&keys)),
                "{ status: 1, createdAt: -1 }"
            );
            let grouped =
                index_query_of_pipeline(&[value("{ $group: { _id: \"$status\" } }"), value("{ $sort: { _id: 1 } }")]);
            assert_eq!(suggested_index(grouped.filter.as_ref(), grouped.sort.as_ref()), None);
        }

        #[test]
        fn gives_a_pipeline_that_starts_with_sort_the_keys_of_the_sort() {
            let query =
                index_query_of_pipeline(&[value("{ $sort: { createdAt: -1 } }"), value("{ $match: { a: 1 } }")]);
            assert_eq!(datardo_shared::json::to_json(&query), json!({ "sort": value("{ createdAt: -1 }") }));
        }

        #[test]
        fn gives_a_filter_that_is_not_an_object_the_keys_of_the_sort_alone() {
            let keys = suggested_index(Some(&value("[1, 2]")), Some(&value("{ createdAt: -1, total: 1 }")));
            assert_eq!(keys, Some(vec![key("createdAt", -1), key("total", 1)]));
        }

        #[test]
        fn suggests_nothing_for_an_explain_with_an_index_and_no_in_memory_sort_whatever_the_rule_would_give() {
            let args =
                json!({ "mode": "find", "query": { "filter": "{ status: \"paid\", total: { $gt: 1 } }", "sort": "" } });
            assert_eq!(explain_result(&replies(explain_reply("find-ixscan")), &args).suggestion, None);
        }

        #[test]
        fn suggests_the_keys_for_an_explain_with_a_collscan_or_an_in_memory_sort() {
            let collscan = explain_result(
                &replies(explain_reply("find-collscan")),
                &json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }" } }),
            );
            assert_eq!(collscan.suggestion, Some(vec![key("status", 1)]));
            let sorted = explain_result(
                &replies(explain_reply("find-ixscan-sort")),
                &json!({ "mode": "find", "query": { "filter": "{ status: \"paid\" }", "sort": "{ createdAt: -1 }" } }),
            );
            assert_eq!(sorted.suggestion, Some(vec![key("status", 1), key("createdAt", -1)]));
        }
    }
}
