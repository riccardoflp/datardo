//! Ported from `src/features/relation/candidates.ts`
//! Feature: relation.candidates
//!
//! Picks, from the samples of a database, the fields whose values could be the `_id` or a unique field of a
//! collection, the values to look up for each, and the collections to look them up in. ObjectIds and UUIDs do not
//! repeat by chance, so every collection whose `_id`s have that type is a target; strings and numbers do, so only a
//! collection the field is named after is (`relation.name-match`). A unique field is a target when the field is named
//! like it.

use super::name_match::{last_name, names_match};
use super::types::{Candidate, ReferenceType, SampledCollection, SampledField, TargetField};
use std::collections::HashMap;

/// The number of distinct sampled values looked up per candidate.
pub const VALUES_LOOKED_UP: usize = 20;

/// Of a collection that is not a view: its sampled fields and its unique fields of one field.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CandidateSample<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its sampled fields.
    pub fields: &'a [SampledField],
    /// Its unique fields of one field.
    pub unique: &'a [String],
}

impl<'a> From<&'a SampledCollection> for CandidateSample<'a> {
    fn from(collection: &'a SampledCollection) -> Self {
        Self { name: &collection.name, fields: &collection.fields, unique: &collection.unique }
    }
}

/// The type most of the sampled `_id`s of a collection have; the first such type on a tie.
#[must_use]
pub fn id_type(sample: &CandidateSample<'_>) -> Option<ReferenceType> {
    let ids = sample.fields.iter().find(|field| field.path == "_id");
    let mut best: Option<(ReferenceType, usize)> = None;
    for each in ids.map(|field| field.values.as_slice()).unwrap_or_default() {
        if best.is_none_or(|(_, count)| each.values.len() > count) {
            best = Some((each.type_, each.values.len()));
        }
    }
    best.map(|(type_, _)| type_)
}

fn is_id_type(type_: ReferenceType) -> bool {
    matches!(type_, ReferenceType::ObjectId | ReferenceType::Uuid)
}

/// Whether a unique field `unique` of `collection` is named like the candidate's last name.
fn named_like_unique(last: &str, unique: &str, collection: &str) -> bool {
    let unique_last = last_name(unique).to_lowercase();
    if last == unique_last {
        return true;
    }
    // `slice(0, -0)` is empty.
    let before = if unique_last.is_empty() { "" } else { last.strip_suffix(unique_last.as_str()).unwrap_or_default() };
    last.ends_with(unique_last.as_str()) && names_match(before, collection)
}

struct Pointing<'a> {
    from: &'a CandidateSample<'a>,
    field: &'a SampledField,
    type_: ReferenceType,
}

fn targets_in(
    target: &CandidateSample<'_>,
    target_id_type: Option<ReferenceType>,
    at: &Pointing<'_>,
) -> Vec<TargetField> {
    let mut found = Vec::new();
    if target_id_type == Some(at.type_) && (is_id_type(at.type_) || names_match(&at.field.path, target.name)) {
        found.push(TargetField { collection: target.name.to_owned(), field: "_id".to_owned() });
    }
    let last = last_name(&at.field.path).to_lowercase();
    for unique in target.unique {
        let itself = target.name == at.from.name && *unique == at.field.path;
        if !itself && named_like_unique(&last, unique, target.name) {
            found.push(TargetField { collection: target.name.to_owned(), field: unique.clone() });
        }
    }
    found
}

/// Feature: relation.candidates — the fields to look up, per type of their values, with their targets.
#[must_use]
pub fn candidates(samples: &[CandidateSample<'_>]) -> Vec<Candidate> {
    // By name, the last sample of a name counting, as a `Map` of the TypeScript keeps it.
    let id_types: HashMap<&str, Option<ReferenceType>> =
        samples.iter().map(|sample| (sample.name, id_type(sample))).collect();
    let mut found = Vec::new();
    for from in samples {
        for field in from.fields.iter().filter(|each| each.path != "_id") {
            for typed in &field.values {
                let values: Vec<_> = typed.values.iter().take(VALUES_LOOKED_UP).cloned().collect();
                let at = Pointing { from, field, type_: typed.type_ };
                let targets: Vec<TargetField> = samples
                    .iter()
                    .flat_map(|target| targets_in(target, id_types.get(target.name).copied().flatten(), &at))
                    .collect();
                if !values.is_empty() && !targets.is_empty() {
                    found.push(Candidate {
                        collection: from.name.to_owned(),
                        field: field.clone(),
                        type_: typed.type_,
                        values,
                        targets,
                    });
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    mod relation_candidates {
        use super::super::*;
        use datardo_shared::json::{Json, to_json};
        use serde_json::json;

        fn fixture() -> Json {
            serde_json::from_str(include_str!("../../tests/fixtures/relation/candidates.json")).unwrap_or_default()
        }

        /// The samples of a worked example and what the TypeScript found in them, from
        /// `tests/fixtures/relation/candidates.json`.
        fn scenario(name: &str) -> (Vec<SampledCollection>, Json) {
            let scenario = fixture()["scenarios"][name].clone();
            let samples = serde_json::from_value(scenario["samples"].clone()).unwrap_or_default();
            (samples, scenario["candidates"].clone())
        }

        fn found_in(collections: &[SampledCollection]) -> Vec<Candidate> {
            let samples: Vec<CandidateSample<'_>> = collections.iter().map(CandidateSample::from).collect();
            candidates(&samples)
        }

        fn targets_of(list: &[Candidate], path: &str, type_: Option<ReferenceType>) -> Vec<String> {
            list.iter()
                .filter(|each| each.collection == "orders" && each.field.path == path)
                .filter(|each| type_.is_none_or(|type_| each.type_ == type_))
                .flat_map(|each| each.targets.iter().map(|target| format!("{}.{}", target.collection, target.field)))
                .collect()
        }

        #[test]
        fn finds_what_the_typescript_finds_in_every_worked_example() {
            for name in ["shop", "shopCode", "twoIdOnly", "accounts", "logs", "tree"] {
                let (samples, expected) = scenario(name);
                assert!(!samples.is_empty(), "{name}");
                assert_eq!(to_json(&found_in(&samples)), expected, "{name}");
            }
        }

        #[test]
        fn looks_each_field_up_in_its_targets() {
            let (samples, _) = scenario("shop");
            let found = found_in(&samples);
            let cases: [(&str, &[&str]); 9] = [
                ("customerId", &["customers._id", "orders._id"]),
                ("items.productId", &["products._id"]),
                ("status", &[]),
                ("total", &[]),
                ("storeId", &["stores._id"]),
                ("customerEmail", &["customers.email"]),
                ("email", &["customers.email"]),
                ("code", &[]),
                ("_id", &[]),
            ];
            for (path, targets) in cases {
                assert_eq!(targets_of(&found, path, None), targets, "{path}");
            }
        }

        #[test]
        fn looks_code_up_in_products_code_once_products_has_a_unique_index_on_code_alone() {
            let (samples, _) = scenario("shopCode");
            assert_eq!(targets_of(&found_in(&samples), "code", None), ["products.code"]);
        }

        #[test]
        fn looks_the_objectids_of_ref_up_in_customers_id_and_orders_id_and_its_strings_nowhere() {
            let (samples, _) = scenario("shop");
            let found = found_in(&samples);
            assert_eq!(targets_of(&found, "ref", Some(ReferenceType::ObjectId)), ["customers._id", "orders._id"]);
            assert!(targets_of(&found, "ref", Some(ReferenceType::String)).is_empty());
        }

        #[test]
        fn looks_up_the_first_20_of_45_distinct_objectids_in_the_order_of_the_sample() {
            let (samples, _) = scenario("shop");
            let found = found_in(&samples);
            let customer = found.iter().find(|each| each.collection == "orders" && each.field.path == "customerId");
            let ids = fixture()["customerIds"].as_array().cloned().unwrap_or_default();
            assert_eq!(ids.len(), 45);
            let first: Vec<Json> = ids.into_iter().take(20).collect();
            assert_eq!(customer.map(|each| each.values.clone()), Some(first));
        }

        #[test]
        fn gives_no_target_for_a_unique_index_of_two_fields_a_partial_unique_index_or_the_id_index() {
            let unique = crate::relation::read::parse_unique(Some(&json!([
                { "v": 2, "key": { "_id": 1 }, "name": "_id_" },
                { "v": 2, "key": { "code": 1, "shop": 1 }, "name": "code_1_shop_1", "unique": true },
                {
                    "v": 2,
                    "key": { "code": 1 },
                    "name": "code_1",
                    "unique": true,
                    "partialFilterExpression": { "code": { "$exists": true } }
                }
            ])));
            assert!(unique.is_empty());
            let (mut samples, _) = scenario("shopCode");
            for each in &mut samples {
                each.unique.clone_from(&unique);
            }
            assert!(targets_of(&found_in(&samples), "code", None).is_empty());
        }

        #[test]
        fn never_makes_the_id_of_orders_a_candidate_also_when_its_objectids_are_ids_of_another_collection() {
            let (samples, _) = scenario("twoIdOnly");
            assert!(found_in(&samples).is_empty());
        }

        #[test]
        fn gives_a_collection_with_60_objectid_and_40_string_ids_the_type_objectid() {
            let (samples, _) = scenario("accounts");
            let accounts = samples.first().map(|accounts| id_type(&CandidateSample::from(accounts)));
            assert_eq!(accounts, Some(Some(ReferenceType::ObjectId)));
            assert!(found_in(&samples).iter().all(|each| each.field.path != "accountId"));
        }

        #[test]
        fn finds_no_candidate_in_a_database_of_one_collection_unless_objectids_can_be_looked_up_in_its_own_ids() {
            let (logs, _) = scenario("logs");
            assert!(found_in(&logs).is_empty());
            let (tree, _) = scenario("tree");
            let found: Vec<Json> =
                found_in(&tree).iter().map(|each| json!([each.field.path, to_json(&each.targets)])).collect();
            assert_eq!(found, [json!(["parentId", [{ "collection": "categories", "field": "_id" }]])]);
        }
    }
}
