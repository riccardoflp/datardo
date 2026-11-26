//! Ported from `src/features/relation/detect.ts`
//! Feature: relation.detect
//!
//! Decides, from the candidates and from what a lookup of their sampled values found, which fields refer to which
//! collection; adds the DBRefs, which name their collection, and the views, which read one. ObjectIds and UUIDs do not
//! repeat by chance, so 20% found is enough; strings and numbers do, so 60% and at least 2 are needed.

use super::model::values::reference_key;
use super::text;
use super::types::{Candidate, FoundValues, ReferenceType, Relation, RelationKind, SampledCollection, compare_text};
use std::collections::{HashMap, HashSet};

/// The collections and views of a database, with the fields of their samples.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SampledDatabase<'a> {
    /// The database.
    pub database: &'a str,
    /// Its collections and views.
    pub collections: &'a [SampledCollection],
}

/// Whether enough of the values looked up were found for a candidate of this type to be a reference.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn is_reference(type_: ReferenceType, found: u64, looked_up: u64) -> bool {
    if found == 0 || looked_up == 0 {
        return false;
    }
    let share = found as f64 / looked_up as f64;
    if matches!(type_, ReferenceType::ObjectId | ReferenceType::Uuid) {
        return share >= 0.2;
    }
    share >= 0.6 && (looked_up < 3 || found >= 2)
}

/// The text a relation is sorted by: `orders.customerId→customers._id`.
#[must_use]
pub fn relation_key(relation: &Relation) -> String {
    format!("{}.{}→{}.{}", relation.from, relation.field, relation.to, relation.to_field)
}

fn found_keys(found: &[FoundValues]) -> HashMap<String, HashSet<String>> {
    let mut keys: HashMap<String, HashSet<String>> = HashMap::new();
    for each in found {
        let set = keys.entry(format!("{}\u{0}{}", each.collection, each.field)).or_default();
        set.extend(each.values.iter().map(reference_key));
    }
    keys
}

/// Relations by their keys, in the order a key was first set, a later one replacing an earlier one in its place.
fn set_kept(kept: &mut Vec<(String, Relation)>, key: String, relation: Relation) {
    match kept.iter_mut().find(|(known, _)| *known == key) {
        Some((_, before)) => *before = relation,
        None => kept.push((key, relation)),
    }
}

fn sorted_by_key(kept: Vec<(String, Relation)>) -> Vec<Relation> {
    let mut list: Vec<Relation> = kept.into_iter().map(|(_, relation)| relation).collect();
    list.sort_by(|left, right| compare_text(&relation_key(left), &relation_key(right)));
    list
}

#[allow(clippy::cast_precision_loss)]
fn references(candidates: &[Candidate], found: &[FoundValues]) -> Vec<Relation> {
    let keys = found_keys(found);
    let none = HashSet::new();
    let mut kept: Vec<(String, Relation)> = Vec::new();
    for candidate in candidates {
        for target in &candidate.targets {
            let there = keys.get(&format!("{}\u{0}{}", target.collection, target.field)).unwrap_or(&none);
            let count = candidate.values.iter().filter(|value| there.contains(&reference_key(value))).count() as u64;
            let looked_up = candidate.values.len() as u64;
            if !is_reference(candidate.type_, count, looked_up) {
                continue;
            }
            let relation = Relation {
                from: candidate.collection.clone(),
                field: candidate.field.path.clone(),
                field_label: candidate.field.label.clone(),
                to: target.collection.clone(),
                to_field: target.field.clone(),
                several: candidate.field.several,
                kind: RelationKind::Reference,
                found: count,
                looked_up,
            };
            let key = relation_key(&relation);
            let better = match kept.iter().find(|(known, _)| *known == key) {
                None => true,
                Some((_, before)) => (before.found as f64 / before.looked_up as f64) < count as f64 / looked_up as f64,
            };
            if better {
                set_kept(&mut kept, key, relation);
            }
        }
    }
    sorted_by_key(kept)
}

fn dbref_relations(database: SampledDatabase<'_>) -> Vec<Relation> {
    let names: HashSet<&str> = database.collections.iter().map(|collection| collection.name.as_str()).collect();
    let mut unique: Vec<(String, Relation)> = Vec::new();
    for collection in database.collections {
        for field in &collection.fields {
            let named = field
                .dbrefs
                .iter()
                .filter(|named| named.database.as_deref().is_none_or(|other| other == database.database))
                .filter(|named| names.contains(named.collection.as_str()));
            for named in named {
                let relation = Relation {
                    from: collection.name.clone(),
                    field: field.path.clone(),
                    field_label: field.label.clone(),
                    to: named.collection.clone(),
                    to_field: "_id".to_owned(),
                    several: field.several,
                    kind: RelationKind::Dbref,
                    found: 0,
                    looked_up: 0,
                };
                set_kept(&mut unique, relation_key(&relation), relation);
            }
        }
    }
    sorted_by_key(unique)
}

fn view_relations(database: SampledDatabase<'_>) -> Vec<Relation> {
    let names: HashSet<&str> = database.collections.iter().map(|collection| collection.name.as_str()).collect();
    let mut list: Vec<Relation> = database
        .collections
        .iter()
        .filter(|collection| collection.view && collection.view_on.as_deref().is_some_and(|on| names.contains(on)))
        .map(|view| Relation {
            from: view.name.clone(),
            field: String::new(),
            field_label: String::new(),
            to: view.view_on.clone().unwrap_or_default(),
            to_field: String::new(),
            several: false,
            kind: RelationKind::View,
            found: 0,
            looked_up: 0,
        })
        .collect();
    list.sort_by(|left, right| compare_text(&left.from, &right.from));
    list
}

/// Feature: relation.detect — the relations of the database: the references sorted by `from.field→to.field`, then the
/// DBRefs, then the views.
#[must_use]
pub fn relations(database: SampledDatabase<'_>, candidates: &[Candidate], found: &[FoundValues]) -> Vec<Relation> {
    let mut all = references(candidates, found);
    all.extend(dbref_relations(database));
    all.extend(view_relations(database));
    all
}

/// How a relation is described in the list of the diagram, in tooltips and by the tool `describe_relations`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn relation_text(relation: &Relation) -> String {
    if relation.kind == RelationKind::View {
        return text::relation::view(&relation.from, &relation.to);
    }
    let how = if relation.several { text::relation::MANY_TO_MANY } else { text::relation::MANY_TO_ONE };
    let found = if relation.kind == RelationKind::Dbref {
        text::relation::DBREF.to_owned()
    } else {
        text::relation::found(relation.found as f64, relation.looked_up as f64)
    };
    format!("{}.{} → {}.{} · {how} · {found}", relation.from, relation.field_label, relation.to, relation.to_field)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_detect {
        use super::super::*;
        use crate::relation::testing::{int, long, oid, relation, sampled, view};
        use crate::relation::types::{SampledField, TargetField};
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        const NO_COLLECTIONS: SampledDatabase<'static> = SampledDatabase { database: "shop", collections: &[] };

        fn field(path: &str, several: bool) -> SampledField {
            SampledField {
                path: path.to_owned(),
                label: path.replacen("items.", "items[].", 1),
                depth: path.split('.').count() - 1,
                types: Vec::new(),
                share: 1.0,
                several,
                values: Vec::new(),
                dbrefs: Vec::new(),
            }
        }

        /// A candidate of `orders`; a field of `items` holds several references.
        fn candidate(path: &str, type_: ReferenceType, values: Vec<Json>, targets: &[&str]) -> Candidate {
            let targets = targets
                .iter()
                .map(|each| {
                    let (collection, field) = each.split_once('.').unwrap_or((each, ""));
                    TargetField { collection: collection.to_owned(), field: field.to_owned() }
                })
                .collect();
            Candidate {
                collection: "orders".to_owned(),
                field: field(path, path.starts_with("items.")),
                type_,
                values,
                targets,
            }
        }

        fn object_ids(count: usize) -> Vec<Json> {
            (0..count).map(|at| oid(&format!("a{at}"))).collect()
        }

        fn strings(count: usize) -> Vec<Json> {
            (0..count).map(|at| json!(format!("P-{at}"))).collect()
        }

        fn found(target: &str, values: Vec<Json>) -> FoundValues {
            let (collection, field) = target.split_once('.').unwrap_or((target, ""));
            FoundValues { collection: collection.to_owned(), field: field.to_owned(), values }
        }

        fn detected(each: Candidate, results: &[FoundValues]) -> Vec<String> {
            relations(NO_COLLECTIONS, &[each], results)
                .iter()
                .map(|one| format!("{}.{} → {}.{}", one.from, one.field, one.to, one.to_field))
                .collect()
        }

        #[test]
        fn gives_each_candidate_its_relations() {
            use ReferenceType::{Number, ObjectId, String as Text};
            let ints: Vec<Json> = (1..=5).map(int).collect();
            let longs: Vec<Json> = ["1", "2", "3", "4", "5"].into_iter().map(long).collect();
            let both = ["customers._id", "orders._id"];
            let cases: Vec<(&str, Candidate, Vec<FoundValues>, Vec<&str>)> = vec![
                (
                    "customerId, 20 ObjectIds, found 20 and 0",
                    candidate("customerId", ObjectId, object_ids(20), &both),
                    vec![found("customers._id", object_ids(20))],
                    vec!["orders.customerId → customers._id"],
                ),
                (
                    "items[].productId, 20 strings, 18 found",
                    candidate("items.productId", Text, strings(20), &["products._id"]),
                    vec![found("products._id", strings(18))],
                    vec!["orders.items.productId → products._id"],
                ),
                (
                    "note, 1 ObjectId, found nowhere",
                    candidate("note", ObjectId, object_ids(1), &both),
                    vec![found("customers._id", vec![]), found("orders._id", vec![])],
                    vec![],
                ),
                (
                    "customerEmail, 20 strings, 20 found",
                    candidate("customerEmail", Text, strings(20), &["customers.email"]),
                    vec![found("customers.email", strings(20))],
                    vec!["orders.customerEmail → customers.email"],
                ),
                (
                    "storeId, 5 Int32 found as Int64",
                    candidate("storeId", Number, ints, &["stores._id"]),
                    vec![found("stores._id", longs)],
                    vec!["orders.storeId → stores._id"],
                ),
                (
                    "parentId, 20 ObjectIds, 0 and 4 found (20%)",
                    candidate("parentId", ObjectId, object_ids(20), &both),
                    vec![found("orders._id", object_ids(4))],
                    vec!["orders.parentId → orders._id"],
                ),
                (
                    "refundOf, 20 ObjectIds, 0 and 3 found (15%)",
                    candidate("refundOf", ObjectId, object_ids(20), &both),
                    vec![found("orders._id", object_ids(3))],
                    vec![],
                ),
                (
                    "productId, 11 of 20 strings (55%)",
                    candidate("productId", Text, strings(20), &["products._id"]),
                    vec![found("products._id", strings(11))],
                    vec![],
                ),
                (
                    "productId, 12 of 20 strings (60%)",
                    candidate("productId", Text, strings(20), &["products._id"]),
                    vec![found("products._id", strings(12))],
                    vec!["orders.productId → products._id"],
                ),
                (
                    "productId, 1 of 1 string (fewer than 3 looked up)",
                    candidate("productId", Text, strings(1), &["products._id"]),
                    vec![found("products._id", strings(1))],
                    vec!["orders.productId → products._id"],
                ),
                (
                    "productId, 1 of 2 strings (50%)",
                    candidate("productId", Text, strings(2), &["products._id"]),
                    vec![found("products._id", strings(1))],
                    vec![],
                ),
                (
                    "productId, 2 of 3 strings (67%, and 2 found)",
                    candidate("productId", Text, strings(3), &["products._id"]),
                    vec![found("products._id", strings(2))],
                    vec!["orders.productId → products._id"],
                ),
            ];
            for (name, each, results, expected) in cases {
                assert_eq!(detected(each, &results), expected, "{name}");
            }
        }

        #[test]
        fn describes_the_items_productid_reference_as_many_to_many() {
            let listed = relations(
                NO_COLLECTIONS,
                &[candidate("items.productId", ReferenceType::String, strings(20), &["products._id"])],
                &[found("products._id", strings(18))],
            );
            assert_eq!(
                listed.first().map(relation_text).unwrap_or_default(),
                "orders.items[].productId → products._id · many-to-many (an array of references) · 18 of 20 sampled values found"
            );
        }

        #[test]
        fn gives_a_dbref_owner_its_relation_and_none_for_a_dbref_of_another_database() {
            let collections = [
                sampled("customers", &[json!({ "_id": oid("1") })], &[]),
                sampled(
                    "orders",
                    &[
                        json!({ "_id": oid("2"), "owner": { "$ref": "customers", "$id": oid("1") } }),
                        json!({ "_id": oid("3"), "seller": { "$ref": "customers", "$id": 7, "$db": "crm" } }),
                    ],
                    &[],
                ),
            ];
            let listed = relations(SampledDatabase { database: "shop", collections: &collections }, &[], &[]);
            assert_eq!(listed.len(), 1);
            let owner = &listed[0];
            let shown = to_json(owner);
            assert_eq!(
                [&shown["from"], &shown["field"], &shown["to"], &shown["toField"], &shown["kind"]],
                [&json!("orders"), &json!("owner"), &json!("customers"), &json!("_id"), &json!("dbref")]
            );
            assert_eq!(relation_text(owner), "orders.owner → customers._id · many-to-one · DBRef");
        }

        #[test]
        fn accepts_a_dbref_whose_db_is_this_database() {
            let collections = [
                sampled("users", &[json!({ "_id": oid("1") })], &[]),
                sampled(
                    "posts",
                    &[json!({ "_id": oid("2"), "author": { "$ref": "users", "$id": oid("1"), "$db": "shop" } })],
                    &[],
                ),
            ];
            let kinds: Vec<RelationKind> =
                relations(SampledDatabase { database: "shop", collections: &collections }, &[], &[])
                    .iter()
                    .map(|each| each.kind)
                    .collect();
            assert_eq!(kinds, [RelationKind::Dbref]);
        }

        #[test]
        fn gives_an_objectid_field_found_in_the_ids_of_two_collections_two_relations() {
            let each = candidate("ownerId", ReferenceType::ObjectId, object_ids(5), &["users._id", "admins._id"]);
            let results = [found("users._id", object_ids(5)), found("admins._id", object_ids(2))];
            assert_eq!(detected(each, &results), ["orders.ownerId → admins._id", "orders.ownerId → users._id"]);
        }

        #[test]
        fn finds_numberint_7_in_a_stores_id_holding_numberlong_7() {
            let each = candidate("storeId", ReferenceType::Number, vec![int(7)], &["stores._id"]);
            assert_eq!(detected(each, &[found("stores._id", vec![long("7")])]), ["orders.storeId → stores._id"]);
        }

        #[test]
        fn gives_a_field_of_dbrefs_naming_customers_and_suppliers_two_dbref_relations_a_missing_collection_none() {
            let collections = [
                sampled("customers", &[json!({ "_id": oid("1") })], &[]),
                sampled(
                    "orders",
                    &[
                        json!({ "_id": oid("2"), "party": { "$ref": "customers", "$id": oid("1") } }),
                        json!({ "_id": oid("3"), "party": { "$ref": "suppliers", "$id": oid("4") } }),
                        json!({ "_id": oid("5"), "party": { "$ref": "carriers", "$id": oid("6") } }),
                    ],
                    &[],
                ),
                sampled("suppliers", &[json!({ "_id": oid("4") })], &[]),
            ];
            let listed: Vec<String> =
                relations(SampledDatabase { database: "shop", collections: &collections }, &[], &[])
                    .iter()
                    .map(|each| format!("{} {}", to_json(&each.kind).as_str().unwrap_or_default(), each.to))
                    .collect();
            assert_eq!(listed, ["dbref customers", "dbref suppliers"]);
        }

        #[test]
        fn links_a_view_to_its_collection_and_not_to_a_collection_the_database_does_not_have() {
            let collections = [
                sampled("orders", &[json!({ "_id": oid("1") })], &[]),
                view("recent", "orders"),
                view("elsewhere", "archive"),
            ];
            let listed = relations(SampledDatabase { database: "shop", collections: &collections }, &[], &[]);
            let texts: Vec<String> = listed.iter().map(relation_text).collect();
            assert_eq!(texts, ["recent is a view of orders"]);
        }

        #[test]
        fn describes_a_field_inside_an_array_and_an_array_of_ids_as_holding_several_references() {
            let items = Relation {
                field_label: "items[].productId".to_owned(),
                several: true,
                ..relation("orders.items.productId", "products._id")
            };
            let tags = Relation { several: true, ..relation("orders.tagIds", "tags._id") };
            assert!(relation_text(&items).contains("many-to-many (an array of references)"));
            assert!(relation_text(&tags).contains("many-to-many (an array of references)"));
            let listed =
                sampled("orders", &[json!({ "_id": 1, "items": [{ "productId": "P-1" }], "tagIds": [oid("1")] })], &[])
                    .fields;
            let several: Vec<&str> = listed.iter().filter(|each| each.several).map(|each| each.path.as_str()).collect();
            assert_eq!(several, ["items.productId", "tagIds"]);
        }

        #[test]
        fn describes_a_reference_as_in_the_card() {
            assert_eq!(
                relation_text(&relation("orders.customerId", "customers._id")),
                "orders.customerId → customers._id · many-to-one · 20 of 20 sampled values found"
            );
        }

        #[test]
        fn returns_the_reference_of_carts_before_the_one_of_orders() {
            let from_orders = candidate("customerId", ReferenceType::ObjectId, object_ids(3), &["customers._id"]);
            let from_carts = Candidate { collection: "carts".to_owned(), ..from_orders.clone() };
            let listed =
                relations(NO_COLLECTIONS, &[from_orders, from_carts], &[found("customers._id", object_ids(3))]);
            let from: Vec<&str> = listed.iter().map(|each| each.from.as_str()).collect();
            assert_eq!(from, ["carts", "orders"]);
        }
    }
}
