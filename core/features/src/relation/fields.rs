//! Ported from `src/features/relation/fields.ts`
//! Feature: relation.fields
//!
//! The fields the sampled documents of a collection have: their paths (as a filter writes them) and labels (with `[]`
//! for the arrays they go through), their types, how often they are there, whether they hold several values, the
//! values that could be references and the collections their DBRefs name.

use super::model::values::{db_ref, is_db_ref, reference_type_of};
use super::types::{DbRefTarget, ReferenceType, SampledField, TypedValues};
use crate::js_like::json_text;
use crate::query::mongosh::ejson::{bson_type, js_entries, subdocument};
use datardo_shared::json::{Json, to_json};
use std::collections::{HashMap, HashSet};

/// At most this many paths are kept per collection; fields met after that are ignored.
pub const MOST_PATHS: usize = 300;

/// At most this many distinct values are kept per field and type.
pub const MOST_VALUES: usize = 100;

/// What is counted of one path; the TypeScript's `Map`s are lists in the order of their keys' first setting.
struct FieldCount {
    path: String,
    label: String,
    depth: usize,
    order: usize,
    documents: usize,
    several: bool,
    types: Vec<(String, usize)>,
    values: Vec<(ReferenceType, Vec<(String, Json)>)>,
    dbrefs: Vec<(String, DbRefTarget)>,
}

#[derive(Clone)]
struct Visit {
    path: String,
    label: String,
    depth: usize,
    several: bool,
}

/// What one walk of the sample counts, and the paths met in the current document.
#[derive(Default)]
struct Walk {
    counts: Vec<FieldCount>,
    places: HashMap<String, usize>,
    seen: HashSet<String>,
}

fn count_type(count: &mut FieldCount, type_: &str) {
    match count.types.iter_mut().find(|(known, _)| known == type_) {
        Some((_, times)) => *times += 1,
        None => count.types.push((type_.to_owned(), 1)),
    }
}

/// The place of the count of a path in the walk, made when there is room for one more.
fn field_count(walk: &mut Walk, at: &Visit) -> Option<usize> {
    if let Some(known) = walk.places.get(&at.path) {
        return Some(*known);
    }
    if walk.counts.len() >= MOST_PATHS {
        return None;
    }
    let place = walk.counts.len();
    walk.counts.push(FieldCount {
        path: at.path.clone(),
        label: at.label.clone(),
        depth: at.depth,
        order: place,
        documents: 0,
        several: false,
        types: Vec::new(),
        values: Vec::new(),
        dbrefs: Vec::new(),
    });
    walk.places.insert(at.path.clone(), place);
    Some(place)
}

fn visit(walk: &mut Walk, value: &Json, at: &Visit) {
    let Some(place) = field_count(walk, at) else {
        return;
    };
    if walk.seen.insert(at.path.clone())
        && let Some(count) = walk.counts.get_mut(place)
    {
        count.documents += 1;
    }
    if let Some(count) = walk.counts.get_mut(place) {
        count.several |= at.several;
    }
    let Json::Array(items) = value else {
        visit_value(walk, place, value, at);
        return;
    };
    if items.is_empty()
        && let Some(count) = walk.counts.get_mut(place)
    {
        count_type(count, "array");
    }
    let inner = Visit { label: format!("{}[]", at.label), several: true, ..at.clone() };
    for item in items.iter().filter(|each| !each.is_array()) {
        if let Some(count) = walk.counts.get_mut(place) {
            count_type(count, "array");
            count.several |= subdocument(Some(item)).is_none() || is_db_ref(Some(item));
        }
        visit_value(walk, place, item, &inner);
    }
}

fn keep_value(count: &mut FieldCount, value: &Json) {
    let Some(type_) = reference_type_of(value) else {
        return;
    };
    let at = match count.values.iter().position(|(known, _)| *known == type_) {
        Some(at) => at,
        None => {
            count.values.push((type_, Vec::new()));
            count.values.len() - 1
        }
    };
    if let Some((_, by_type)) = count.values.get_mut(at) {
        let key = json_text(value);
        // A value already kept is the same value again: only a new one is added, while there is room.
        if by_type.len() < MOST_VALUES && !by_type.iter().any(|(known, _)| *known == key) {
            by_type.push((key, value.clone()));
        }
    }
}

fn visit_value(walk: &mut Walk, place: usize, value: &Json, at: &Visit) {
    if let Some(reference) = db_ref(Some(value)) {
        let collection = match reference.get("$ref") {
            Some(Json::String(collection)) => collection.clone(),
            _ => String::new(),
        };
        let database = match reference.get("$db") {
            Some(Json::String(database)) => Some(database.clone()),
            _ => None,
        };
        let named = DbRefTarget { collection, database };
        let key = json_text(&to_json(&named));
        if let Some(count) = walk.counts.get_mut(place) {
            count_type(count, "dbref");
            match count.dbrefs.iter_mut().find(|(known, _)| *known == key) {
                Some((_, kept)) => *kept = named,
                None => count.dbrefs.push((key, named)),
            }
        }
        return;
    }
    if let Some(object) = subdocument(Some(value)) {
        if let Some(count) = walk.counts.get_mut(place) {
            count_type(count, "object");
        }
        for (key, inner) in js_entries(object) {
            let path = format!("{}.{key}", at.path);
            let label = format!("{}.{key}", at.label);
            visit(walk, inner, &Visit { path, label, depth: at.depth + 1, several: at.several });
        }
        return;
    }
    if let Some(count) = walk.counts.get_mut(place) {
        count_type(count, bson_type(value).as_str());
        keep_value(count, value);
    }
}

#[allow(clippy::cast_precision_loss)]
fn sampled_field(count: FieldCount, documents: usize) -> SampledField {
    let mut types = count.types;
    types.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    SampledField {
        path: count.path,
        label: count.label,
        depth: count.depth,
        types: types.into_iter().map(|(type_, _)| type_).collect(),
        share: (count.documents as f64 / documents.max(1) as f64).min(1.0),
        several: count.several,
        values: count
            .values
            .into_iter()
            .map(|(type_, values)| TypedValues { type_, values: values.into_iter().map(|(_, value)| value).collect() })
            .collect(),
        dbrefs: count.dbrefs.into_iter().map(|(_, named)| named).collect(),
    }
}

/// Feature: relation.fields — the fields of the sampled documents, `_id` first, then in order of first appearance.
#[must_use]
pub fn fields(documents: &[Json]) -> Vec<SampledField> {
    let mut walk = Walk::default();
    let objects: Vec<_> = documents.iter().filter_map(Json::as_object).collect();
    for document in &objects {
        walk.seen = HashSet::new();
        for (key, value) in js_entries(document) {
            visit(&mut walk, value, &Visit { path: key.clone(), label: key.clone(), depth: 0, several: false });
        }
    }
    let mut counts = walk.counts;
    counts.sort_by_key(|count| (count.path != "_id", count.order));
    counts.into_iter().map(|count| sampled_field(count, objects.len())).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_fields {
        use super::super::*;
        use crate::relation::testing::{diagram_fixture, int, oid};
        use serde_json::json;

        fn example() -> Vec<Json> {
            vec![
                json!({
                    "_id": { "$oid": "65f1c0a2b3d4e5f6a7b8c9d0" },
                    "customerId": { "$oid": "65f1c0a2b3d4e5f6a7b8c9aa" },
                    "items": [
                        { "productId": "P-1", "qty": int(2) },
                        { "productId": "P-7", "qty": int(1) },
                    ],
                    "tagIds": [oid("01"), oid("02")],
                }),
                json!({ "_id": { "$oid": "65f1c0a2b3d4e5f6a7b8c9d1" }, "customerId": null, "ship": { "city": "Turin" } }),
            ]
        }

        #[test]
        fn gives_the_table_of_the_worked_example() {
            let table: Vec<Json> = fields(&example())
                .iter()
                .map(|field| {
                    json!([field.path, field.label, field.depth, field.types, to_json(&field)["share"], field.several])
                })
                .collect();
            assert_eq!(
                table,
                [
                    json!(["_id", "_id", 0, ["objectId"], 1, false]),
                    json!(["customerId", "customerId", 0, ["objectId", "null"], 1, false]),
                    json!(["items", "items", 0, ["array", "object"], 0.5, false]),
                    json!(["items.productId", "items[].productId", 1, ["string"], 0.5, true]),
                    json!(["items.qty", "items[].qty", 1, ["int"], 0.5, true]),
                    json!(["tagIds", "tagIds", 0, ["array", "objectId"], 0.5, true]),
                    json!(["ship", "ship", 0, ["object"], 0.5, false]),
                    json!(["ship.city", "ship.city", 1, ["string"], 0.5, false]),
                ]
            );
        }

        #[test]
        fn gives_the_values_that_could_be_references_of_the_worked_example() {
            let listed = fields(&example());
            let values =
                |path: &str| to_json(&listed.iter().find(|field| field.path == path).map(|field| field.values.clone()));
            assert_eq!(
                values("customerId"),
                json!([{ "type": "objectId", "values": [{ "$oid": "65f1c0a2b3d4e5f6a7b8c9aa" }] }])
            );
            assert_eq!(values("items.productId"), json!([{ "type": "string", "values": ["P-1", "P-7"] }]));
            assert_eq!(values("items.qty"), json!([{ "type": "number", "values": [int(2), int(1)] }]));
            assert_eq!(values("tagIds"), json!([{ "type": "objectId", "values": [oid("01"), oid("02")] }]));
            assert_eq!(values("ship.city"), json!([{ "type": "string", "values": ["Turin"] }]));
            assert_eq!(values("items"), json!([]));
        }

        #[test]
        fn keeps_the_first_300_of_350_different_paths_in_order_of_appearance() {
            let document: datardo_shared::json::JsonObject = (0..350).map(|at| (format!("f{at}"), json!(at))).collect();
            let paths: Vec<String> = fields(&[Json::Object(document)]).into_iter().map(|field| field.path).collect();
            assert_eq!(paths.len(), 300);
            assert_eq!(paths[0], "f0");
            assert_eq!(paths[299], "f299");
        }

        #[test]
        fn gives_a_share_of_80_to_a_field_in_80_of_100_documents_also_inside_arrays_of_several_elements() {
            let documents: Vec<Json> = (0..100)
                .map(|at| {
                    if at < 80 {
                        json!({ "_id": at, "items": [{ "sku": "a" }, { "sku": "b" }, { "sku": "c" }] })
                    } else {
                        json!({ "_id": at })
                    }
                })
                .collect();
            let sku = fields(&documents).into_iter().find(|field| field.path == "items.sku");
            assert_eq!(sku.map(|field| field.share), Some(0.8));
        }

        #[test]
        fn skips_an_array_inside_an_array() {
            let listed = fields(&[json!({ "_id": 1, "a": [[1, 2]] })]);
            let a = &listed[1];
            assert_eq!((a.path.as_str(), a.types.len(), a.values.len()), ("a", 0, 0));
        }

        #[test]
        fn gives_an_empty_array_the_type_array() {
            let listed = fields(&[json!({ "_id": 1, "a": [] })]);
            assert_eq!((listed[1].path.as_str(), listed[1].types.clone()), ("a", vec!["array".to_owned()]));
        }

        #[test]
        fn gives_a_dbref_the_type_dbref_the_collection_it_names_and_no_sub_fields() {
            let listed = fields(&[json!({ "_id": 1, "author": { "$ref": "users", "$id": 7 } })]);
            let paths: Vec<&str> = listed.iter().map(|field| field.path.as_str()).collect();
            assert_eq!(paths, ["_id", "author"]);
            assert_eq!(listed[1].types, ["dbref"]);
            assert_eq!(to_json(&listed[1].dbrefs), json!([{ "collection": "users" }]));
        }

        #[test]
        fn keeps_the_first_100_of_250_distinct_strings() {
            let documents: Vec<Json> = (0..250).map(|at| json!({ "_id": at, "code": format!("c{at}") })).collect();
            let listed = fields(&documents);
            let code = listed.iter().find(|field| field.path == "code").unwrap();
            let strings = &code.values.iter().find(|typed| typed.type_ == ReferenceType::String).unwrap().values;
            assert_eq!(strings.len(), 100);
            assert_eq!(strings[0], json!("c0"));
            assert_eq!(strings[99], json!("c99"));
        }

        #[test]
        fn gives_what_the_typescript_gives_of_documents_of_every_kind() {
            let fixture = diagram_fixture();
            let documents = fixture["fields"]["documents"].as_array().unwrap();
            assert_eq!(to_json(&fields(documents)), fixture["fields"]["fields"]);
        }
    }
}
