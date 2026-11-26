//! Ported from `src/features/relation/targets.ts`
//! Feature: relation.targets
//!
//! Works out, from the references of a database, the collection and the filter the value of a field leads to: `{ _id:
//! <value> }`, `{ _id: { $in: [<values>] } }` for an array, `{ email: "…" }` for a unique field; a DBRef leads to the
//! collection it names, in this database only. Ported from Mongoster's `referenceTargets`.

use super::model::values::{db_ref, distinct_values, is_reference_value};
use super::types::{ReferenceTarget, Relation, RelationKind};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The references of a collection: those leaving its fields and those reaching them; views left out.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionReferences {
    /// Those leaving its fields.
    pub outgoing: Vec<Relation>,
    /// Those reaching them.
    pub incoming: Vec<Relation>,
}

/// The outgoing and incoming references of `collection` among the relations of its database.
#[must_use]
pub fn collection_references(relations: &[Relation], collection: &str) -> CollectionReferences {
    let references = || relations.iter().filter(|relation| relation.kind != RelationKind::View);
    CollectionReferences {
        outgoing: references().filter(|relation| relation.from == collection).cloned().collect(),
        incoming: references().filter(|relation| relation.to == collection).cloned().collect(),
    }
}

/// The filter on `field` of these values: one value as it is, several with `$in`.
#[must_use]
pub fn filter_on(field: &str, values: &[Json]) -> Json {
    let condition = match values {
        [only] => only.clone(),
        _ => json!({ "$in": values }),
    };
    let mut filter = JsonObject::new();
    filter.insert(field.to_owned(), condition);
    Json::Object(filter)
}

fn target(collection: &str, field: &str, values: &[Json]) -> ReferenceTarget {
    let filter = filter_on(field, values);
    ReferenceTarget {
        collection: collection.to_owned(),
        filter_text: formatted_value(&filter, Layout::OneLine, None),
        filter,
        label: format!("{collection}.{field}"),
        count: values.len() as u64,
    }
}

fn dbref_ids<'a>(values: &[&'a Json], relation: &Relation, database: &str) -> Vec<&'a Json> {
    values
        .iter()
        .filter_map(|value| {
            let reference = db_ref(Some(value))?;
            let to = matches!(reference.get("$ref"), Some(Json::String(to)) if *to == relation.to);
            let here = match reference.get("$db") {
                None => true,
                Some(Json::String(named)) => named == database,
                Some(_) => false,
            };
            if to && here { reference.get("$id") } else { None }
        })
        .collect()
}

/// Feature: relation.targets — where the value of the field at `path` leads, one target per collection reached.
#[must_use]
pub fn reference_targets(
    outgoing: &[Relation],
    path: &str,
    value: Option<&Json>,
    database: &str,
) -> Vec<ReferenceTarget> {
    let dbref_field = path.strip_suffix(".$id");
    let references: Vec<&Relation> = outgoing
        .iter()
        .filter(|relation| {
            relation.kind != RelationKind::View
                && (relation.field == path
                    || (relation.kind == RelationKind::Dbref && Some(relation.field.as_str()) == dbref_field))
        })
        .collect();
    let value = match value {
        None | Some(Json::Null) => return Vec::new(),
        Some(value) => value,
    };
    if references.is_empty() {
        return Vec::new();
    }
    let values: Vec<&Json> = match value {
        Json::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let mut found: Vec<ReferenceTarget> = Vec::new();
    for relation in references {
        let whole_dbref = relation.kind == RelationKind::Dbref && dbref_field.is_none();
        let ids = if whole_dbref { dbref_ids(&values, relation, database) } else { values.clone() };
        let field = if whole_dbref { "_id" } else { relation.to_field.as_str() };
        let kept = distinct_values(ids.into_iter().filter(|each| is_reference_value(Some(each))));
        let label = format!("{}.{field}", relation.to);
        if !kept.is_empty() && !found.iter().any(|each| each.label == label) {
            found.push(target(&relation.to, field, &kept));
        }
    }
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_targets {
        use super::super::*;
        use crate::relation::testing::{ada, long, oid, relation, shop_references, uuid};
        use datardo_shared::json::to_json;

        fn orders() -> Vec<Relation> {
            collection_references(&shop_references(), "orders").outgoing
        }

        fn posts() -> Vec<Relation> {
            collection_references(&shop_references(), "posts").outgoing
        }

        fn shown(targets: &[ReferenceTarget]) -> Vec<Json> {
            targets
                .iter()
                .map(|target| json!([target.collection, target.filter_text, target.label, target.count]))
                .collect()
        }

        #[test]
        fn leads_customer_to_users_on_id() {
            assert_eq!(
                shown(&reference_targets(&orders(), "customer", Some(&ada()), "shop")),
                [json!(["users", "{ _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }", "users._id", 1])]
            );
        }

        #[test]
        fn leads_tagids_to_tags_with_in_each_value_once() {
            let tags = json!([oid("01"), oid("02"), oid("01")]);
            let targets = reference_targets(&orders(), "tagIds", Some(&tags), "shop");
            let target = targets.first().unwrap();
            assert_eq!(target.filter, json!({ "_id": { "$in": [oid("01"), oid("02")] } }));
            assert_eq!(target.count, 2);
            assert_eq!(
                target.filter_text,
                "{ _id: { $in: [ObjectId(\"000000000000000000000001\"), ObjectId(\"000000000000000000000002\")] } }"
            );
        }

        #[test]
        fn leads_tagids_holding_one_value_to_tags_without_in() {
            assert_eq!(
                shown(&reference_targets(&orders(), "tagIds", Some(&json!([oid("01")])), "shop")),
                [json!(["tags", "{ _id: ObjectId(\"000000000000000000000001\") }", "tags._id", 1])]
            );
        }

        #[test]
        fn leads_customeremail_to_users_on_email() {
            assert_eq!(
                shown(&reference_targets(&orders(), "customerEmail", Some(&json!("ada@example.com")), "shop")),
                [json!(["users", "{ email: \"ada@example.com\" }", "users.email", 1])]
            );
        }

        #[test]
        fn leads_owner_to_users_and_to_admins_with_the_same_filter() {
            let targets = reference_targets(&orders(), "owner", Some(&ada()), "shop");
            let labels: Vec<&str> = targets.iter().map(|target| target.label.as_str()).collect();
            assert_eq!(labels, ["users._id", "admins._id"]);
            let texts: std::collections::HashSet<&str> =
                targets.iter().map(|target| target.filter_text.as_str()).collect();
            assert_eq!(texts.len(), 1);
        }

        #[test]
        fn leads_a_dbref_author_to_users_on_id_also_from_the_column_author_id() {
            let expected = [json!(["users", "{ _id: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }", "users._id", 1])];
            let author = json!({ "$ref": "users", "$id": ada() });
            assert_eq!(shown(&reference_targets(&posts(), "author", Some(&author), "shop")), expected);
            assert_eq!(shown(&reference_targets(&posts(), "author.$id", Some(&ada()), "shop")), expected);
        }

        #[test]
        fn leads_a_dbref_of_another_database_nowhere() {
            let author = json!({ "$ref": "users", "$id": ada(), "$db": "crm" });
            assert!(reference_targets(&posts(), "author", Some(&author), "shop").is_empty());
        }

        #[test]
        fn leads_a_customer_that_is_null_missing_an_empty_string_true_or_a_date_nowhere() {
            let values = [
                Some(Json::Null),
                None,
                Some(json!("")),
                Some(json!(true)),
                Some(json!({ "$date": { "$numberLong": "1700000000000" } })),
            ];
            for value in values {
                assert!(reference_targets(&orders(), "customer", value.as_ref(), "shop").is_empty(), "{value:?}");
            }
        }

        #[test]
        fn leads_total_nowhere_the_field_is_not_a_reference() {
            let total = json!({ "$numberDouble": "42.5" });
            assert!(reference_targets(&orders(), "total", Some(&total), "shop").is_empty());
        }

        #[test]
        fn writes_a_long_as_numberlong_7_and_a_uuid_as_uuid() {
            let outgoing = [relation("orders.storeId", "stores._id"), relation("orders.sessionId", "sessions._id")];
            let store = reference_targets(&outgoing, "storeId", Some(&long("7")), "shop");
            assert_eq!(store.first().map(|each| each.filter_text.as_str()), Some("{ _id: NumberLong(7) }"));
            let session_id = uuid("0123456789abcdef0123456789abcdef");
            let session = reference_targets(&outgoing, "sessionId", Some(&session_id), "shop");
            assert_eq!(
                session.first().map(|each| each.filter_text.as_str()),
                Some("{ _id: UUID(\"01234567-89ab-cdef-0123-456789abcdef\") }")
            );
        }

        #[test]
        fn drops_a_null_and_counts_a_duplicate_once_in_an_array() {
            let tags = json!([null, "a", oid("01"), oid("01")]);
            let targets = reference_targets(&orders(), "tagIds", Some(&tags), "shop");
            assert_eq!(
                targets.first().map(|each| each.filter_text.as_str()),
                Some("{ _id: { $in: [\"a\", ObjectId(\"000000000000000000000001\")] } }")
            );
        }

        #[test]
        fn never_gives_a_target_for_the_relation_of_a_view_to_its_collection() {
            assert_eq!(
                to_json(&collection_references(&shop_references(), "recent")),
                json!({ "outgoing": [], "incoming": [] })
            );
            let view_only: Vec<Relation> =
                shop_references().into_iter().filter(|each| each.kind == RelationKind::View).collect();
            assert!(reference_targets(&view_only, "", Some(&ada()), "shop").is_empty());
        }
    }
}
