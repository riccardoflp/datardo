//! Ported from `src/features/relation/referrers.ts`
//! Feature: relation.referrers
//!
//! Works out, from the references of a database, the collections and the filters that find the documents referring
//! to a document: the referring collection filtered on its field with the value the reference reaches, `{ userId:
//! <_id> }`, `{ "author.$id": <_id> }` for DBRefs; MongoDB matches a field inside an array as it is written. Ported from
//! Mongoster's `referencingTargets`.

use super::model::values::is_reference_value;
use super::targets::filter_on;
use super::types::{ReferenceTarget, Relation, RelationKind, compare_text};
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::subdocument;
use datardo_shared::json::Json;

/// The value at a dotted path of a document, without going into arrays or typed values.
fn value_at<'a>(document: &'a Json, path: &str) -> Option<&'a Json> {
    let mut current = document;
    for part in path.split('.') {
        current = subdocument(Some(current))?.get(part)?;
    }
    Some(current)
}

/// Feature: relation.referrers — the documents that refer to `document`, one target per collection and filter.
#[must_use]
pub fn referencing_targets(incoming: &[Relation], document: &Json) -> Vec<ReferenceTarget> {
    if !document.is_object() {
        return Vec::new();
    }
    let mut found: Vec<ReferenceTarget> = Vec::new();
    for relation in incoming.iter().filter(|each| each.kind != RelationKind::View) {
        let value = value_at(document, &relation.to_field);
        let Some(value) = value.filter(|value| is_reference_value(Some(value))) else {
            continue;
        };
        let field = if relation.kind == RelationKind::Dbref {
            format!("{}.$id", relation.field)
        } else {
            relation.field.clone()
        };
        let filter = filter_on(&field, std::slice::from_ref(value));
        let filter_text = formatted_value(&filter, Layout::OneLine, None);
        if found.iter().any(|each| each.collection == relation.from && each.filter_text == filter_text) {
            continue;
        }
        found.push(ReferenceTarget {
            collection: relation.from.clone(),
            filter,
            filter_text,
            label: format!("{}.{}", relation.from, relation.field_label),
            count: 1,
        });
    }
    found.sort_by(|left, right| compare_text(&left.label, &right.label));
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_referrers {
        use super::super::*;
        use crate::relation::targets::collection_references;
        use crate::relation::testing::{ada, oid, relation, shop_references, view_relation};
        use serde_json::json;

        fn incoming(collection: &str) -> Vec<Relation> {
            collection_references(&shop_references(), collection).incoming
        }

        fn shown(targets: &[ReferenceTarget]) -> Vec<[String; 3]> {
            targets
                .iter()
                .map(|target| [target.collection.clone(), target.filter_text.clone(), target.label.clone()])
                .collect()
        }

        fn row(collection: &str, filter: &str, label: &str) -> [String; 3] {
            [collection.to_owned(), filter.to_owned(), label.to_owned()]
        }

        const OBJECT_ID_AA: &str = "ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\")";

        #[test]
        fn finds_what_refers_to_a_user_with_an_email_in_the_order_of_the_labels() {
            let user = json!({ "_id": ada(), "email": "ada@example.com" });
            assert_eq!(
                shown(&referencing_targets(&incoming("users"), &user)),
                [
                    row("orders", &format!("{{ customer: {OBJECT_ID_AA} }}"), "orders.customer"),
                    row("orders", "{ customerEmail: \"ada@example.com\" }", "orders.customerEmail"),
                    row("orders", &format!("{{ owner: {OBJECT_ID_AA} }}"), "orders.owner"),
                    row("posts", &format!("{{ \"author.$id\": {OBJECT_ID_AA} }}"), "posts.author"),
                ]
            );
        }

        #[test]
        fn finds_the_same_without_orders_customeremail_for_a_user_without_email() {
            let labels: Vec<String> = referencing_targets(&incoming("users"), &json!({ "_id": oid("ab") }))
                .into_iter()
                .map(|target| target.label)
                .collect();
            assert_eq!(labels, ["orders.customer", "orders.owner", "posts.author"]);
        }

        #[test]
        fn finds_what_refers_to_a_tag() {
            let tag = "{ tagIds: ObjectId(\"000000000000000000000001\") }";
            assert_eq!(
                shown(&referencing_targets(&incoming("tags"), &json!({ "_id": oid("01") }))),
                [row("orders", tag, "orders.tagIds"), row("posts", tag, "posts.tagIds")]
            );
        }

        #[test]
        fn finds_what_refers_to_an_admin() {
            assert_eq!(
                shown(&referencing_targets(&incoming("admins"), &json!({ "_id": oid("ac") }))),
                [row("orders", "{ owner: ObjectId(\"0000000000000000000000ac\") }", "orders.owner")]
            );
        }

        #[test]
        fn finds_nothing_for_an_order_nothing_refers_to_orders() {
            assert!(referencing_targets(&incoming("orders"), &json!({ "_id": oid("1") })).is_empty());
        }

        #[test]
        fn labels_a_field_inside_an_array_with_and_writes_its_filter_on_the_dotted_path() {
            let comments = [Relation {
                field_label: "comments[].authorId".to_owned(),
                ..relation("posts.comments.authorId", "users._id")
            }];
            assert_eq!(
                shown(&referencing_targets(&comments, &json!({ "_id": ada() }))),
                [row("posts", &format!("{{ \"comments.authorId\": {OBJECT_ID_AA} }}"), "posts.comments[].authorId")]
            );
        }

        #[test]
        fn gives_no_target_for_the_references_to_id_when_the_id_is_a_sub_document() {
            let user = json!({ "_id": { "region": "eu", "n": 1 } });
            assert!(referencing_targets(&incoming("users"), &user).is_empty());
        }

        #[test]
        fn gives_one_target_for_two_references_with_the_same_collection_and_filter() {
            let twice = [relation("orders.customer", "users._id"), relation("orders.customer", "users._id")];
            assert_eq!(referencing_targets(&twice, &json!({ "_id": ada() })).len(), 1);
        }

        #[test]
        fn never_gives_a_target_for_the_relation_of_a_view_to_its_collection() {
            let view_only = [view_relation("recent", "orders")];
            assert!(referencing_targets(&view_only, &json!({ "_id": ada() })).is_empty());
        }
    }
}
