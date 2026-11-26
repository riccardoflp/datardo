//! Ported from `src/features/relation/open-referencing.ts`
//! Feature: relation.open-referencing
//!
//! Opens a collection whose field refers to the collection of a document, filtered on the documents that refer to that
//! one (`relation.referrers`). Started from a line under **Referenced by** or an entry of **Find referencing
//! documents** with `{ connection, database, incoming, document, label }`: the incoming references of the collection,
//! the document, and the label of the line (`orders.userId`).

use super::model::args::{json_arg, relations_arg, required_start};
use super::model::open_filtered::open_filtered_plan;
use super::referrers::referencing_targets;
use super::text;
use crate::nav::types::app_plan;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;

/// Feature: relation.open-referencing — `open shop.orders with the filter { userId: ObjectId("…") }`.
///
/// # Errors
///
/// When it is started on no database, or with `incoming` references that are not relations.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (args, place) = required_start(context, answers)?;
    let document = json_arg(&args, "document").cloned().unwrap_or(Json::Null);
    let targets = referencing_targets(&relations_arg(&args, "incoming")?, &document);
    let target = match args.get("label") {
        Some(Json::String(label)) => targets.iter().find(|each| each.label == *label),
        _ if targets.len() == 1 => targets.first(),
        _ => None,
    };
    Ok(match target {
        None => run(app_plan(text::open::REFERENCING_TITLE, Vec::new(), Vec::new())),
        Some(target) => open_filtered_plan(&place, target, text::open::REFERENCING_TITLE),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "relation.open-referencing", plan };

#[cfg(test)]
mod tests {
    mod relation_open_referencing {
        use super::super::*;
        use crate::relation::targets::collection_references;
        use crate::relation::testing::{ada, context_on, oid, plan_of, relation};
        use crate::relation::types::{Relation, RelationKind};
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn references() -> Vec<Relation> {
            vec![
                relation("orders.userId", "users._id"),
                Relation {
                    field_label: "comments[].authorId".to_owned(),
                    ..relation("posts.comments.authorId", "users._id")
                },
                Relation { kind: RelationKind::Dbref, found: 0, looked_up: 0, ..relation("posts.author", "users._id") },
                Relation { several: true, ..relation("posts.tagIds", "tags._id") },
                relation("categories.parentId", "categories._id"),
            ]
        }

        fn open(collection: &str, document: Json, label: &str) -> Json {
            let incoming = collection_references(&references(), collection).incoming;
            let args = json!({ "connection": "c-local", "database": "shop", "incoming": incoming, "document": document, "label": label });
            to_json(&plan_of(plan(&context_on("relation.open-referencing", None), &first_answers(args)).unwrap()))
        }

        #[test]
        fn opens_shop_orders_with_the_filter_on_userid() {
            let opened = open("users", json!({ "_id": ada() }), "orders.userId");
            let steps = opened["steps"].as_array().unwrap();
            assert_eq!(steps.len(), 1);
            assert_eq!(steps[0]["kind"], json!("app"));
            assert_eq!(
                steps[0]["text"],
                json!("open shop.orders with the filter { userId: ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }")
            );
            assert_eq!(steps[0]["args"]["collection"], json!("orders"));
            assert_eq!(steps[0]["args"]["sort"], json!(""));
            assert_eq!(steps[0]["args"]["projection"], json!(""));
            assert_eq!(opened["title"], json!("Find referencing documents"));
        }

        #[test]
        fn opens_shop_posts_with_the_tag_in_the_array_tagids() {
            assert_eq!(
                open("tags", json!({ "_id": oid("01") }), "posts.tagIds")["steps"][0]["text"],
                json!("open shop.posts with the filter { tagIds: ObjectId(\"000000000000000000000001\") }")
            );
        }

        #[test]
        fn opens_shop_posts_on_comments_authorid() {
            assert_eq!(
                open("users", json!({ "_id": ada() }), "posts.comments[].authorId")["steps"][0]["text"],
                json!(
                    "open shop.posts with the filter { \"comments.authorId\": ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }"
                )
            );
        }

        #[test]
        fn opens_the_same_collection_for_a_collection_that_refers_to_itself() {
            let args = &open("categories", json!({ "_id": oid("c1") }), "categories.parentId")["steps"][0]["args"];
            assert_eq!(args["collection"], json!("categories"));
            assert_eq!(args["filter"], json!("{ parentId: ObjectId(\"0000000000000000000000c1\") }"));
        }

        #[test]
        fn opens_the_filter_on_author_id_for_a_field_of_dbrefs() {
            assert_eq!(
                open("users", json!({ "_id": ada() }), "posts.author")["steps"][0]["args"]["filter"],
                json!("{ \"author.$id\": ObjectId(\"65f1c0a2b3d4e5f6a7b8c9aa\") }")
            );
        }

        #[test]
        fn opens_nothing_for_a_line_that_is_not_there() {
            assert_eq!(open("orders", json!({ "_id": oid("1") }), "orders.userId")["steps"], json!([]));
        }
    }
}
