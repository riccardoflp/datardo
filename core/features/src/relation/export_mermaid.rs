//! Ported from `src/features/relation/export-mermaid.ts`
//! Feature: relation.export-mermaid
//!
//! Copies the diagram as the text of a Mermaid `erDiagram`, to paste into a README, a wiki or an issue: one block per
//! collection with the rows its box shows, one line per relation. Moving boxes does not change it. Started from the
//! page with `{ connection, database, graph, keysOnly }`, the references as the page holds them.

use super::model::args::{graph_arg, required_start};
use super::model::rows::{first_type, row_mark, shown_fields};
use super::text;
use super::types::{ReferenceGraph, Relation, RelationKind, SampledCollection};
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::js::utf16_cmp;
use datardo_shared::json::Json;
use serde_json::json;

/// The app action that puts a text on the clipboard.
pub const COPY_ACTION: &str = "nav.copy";

/// A name as Mermaid takes it: each character other than `A-Z a-z 0-9 _ -` written `_`.
fn mermaid_name(name: &str) -> String {
    name.chars()
        .map(
            |character| {
                if character.is_ascii_alphanumeric() || character == '_' || character == '-' { character } else { '_' }
            },
        )
        .collect()
}

fn block(collection: &SampledCollection, relations: &[Relation], keys_only: bool) -> Vec<String> {
    let rows = shown_fields(collection, relations, keys_only).rows;
    let lines = rows.into_iter().map(|field| {
        let mark =
            row_mark(collection, relations, field).map_or_else(String::new, |mark| format!(" {}", mark.as_str()));
        let type_ = mermaid_name(first_type(field).unwrap_or("any"));
        format!("    {type_} {}{mark}", mermaid_name(&field.label.replace("[]", "")))
    });
    std::iter::once(format!("  {} {{", mermaid_name(&collection.name)))
        .chain(lines)
        .chain(std::iter::once("  }".to_owned()))
        .collect()
}

fn relation_line(relation: &Relation) -> String {
    let view = relation.kind == RelationKind::View;
    let label = if view { "view of" } else { relation.field_label.as_str() };
    let link = if view {
        "||--||"
    } else if relation.several {
        "}o--o{"
    } else {
        "}o--||"
    };
    format!(
        "  {} {link} {} : \"{}\"",
        mermaid_name(&relation.from),
        mermaid_name(&relation.to),
        label.replace('"', "'")
    )
}

/// The text of the diagram as a Mermaid `erDiagram`, ending with a new line.
#[must_use]
pub fn mermaid_text(graph: &ReferenceGraph, keys_only: bool) -> String {
    let mut collections: Vec<&SampledCollection> = graph.collections.iter().collect();
    collections.sort_by(|left, right| utf16_cmp(&left.name, &right.name));
    let lines: Vec<String> = std::iter::once("erDiagram".to_owned())
        .chain(collections.into_iter().flat_map(|collection| block(collection, &graph.relations, keys_only)))
        .chain(graph.relations.iter().map(relation_line))
        .collect();
    format!("{}\n", lines.join("\n"))
}

/// Feature: relation.export-mermaid — copies the Mermaid text of the diagram; says *Copied to the clipboard*.
///
/// # Errors
///
/// When it is started on no database, or with a `graph` that is not the references of a page.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (args, place) = required_start(context, answers)?;
    let Some(graph) = graph_arg(&args)?.filter(|graph| !graph.collections.is_empty()) else {
        return Ok(run(app_plan(text::mermaid::TITLE, Vec::new(), Vec::new())));
    };
    let copied = mermaid_text(&graph, args.get("keysOnly") == Some(&Json::Bool(true)));
    Ok(run(Plan {
        danger: NO_DANGER,
        undo: Undo::Cannot { cannot: text::mermaid::NOTHING_WRITTEN.to_owned() },
        after: vec![After::Notify {
            level: Level::Success,
            text: text::COPIED.to_owned(),
            actions: None,
            details: None,
            element: None,
        }],
        ..app_plan(
            text::mermaid::TITLE,
            vec![app_step(&text::mermaid::step(&place.database), COPY_ACTION, json!({ "text": copied }))],
            Vec::new(),
        )
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "relation.export-mermaid", plan };

#[cfg(test)]
mod tests {
    mod relation_export_mermaid {
        use super::super::*;
        use crate::relation::testing::{context_on, oid, plan_of, relation, sampled, shop_graph, view, view_relation};
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;

        const EXAMPLE: &str = "erDiagram
  customers {
    objectId _id PK
    string name
    string email UK
  }
  orders {
    objectId _id PK
    objectId customerId FK
    string productId FK
    double total
  }
  products {
    string _id PK
    string name
  }
  orders }o--|| customers : \"customerId\"
  orders }o--|| products : \"productId\"
";

        fn start(more: Json) -> Json {
            let mut args = json!({ "connection": "c-local", "database": "shop" });
            if let (Json::Object(base), Json::Object(more)) = (&mut args, more) {
                base.extend(more);
            }
            to_json(&plan_of(plan(&context_on("relation.export-mermaid", None), &first_answers(args)).unwrap()))
        }

        #[test]
        fn copies_the_worked_example_exactly_with_a_new_line_at_its_end() {
            assert_eq!(mermaid_text(&shop_graph(), false), EXAMPLE);
            let copied = start(json!({ "graph": shop_graph(), "keysOnly": false }));
            assert_eq!(
                copied["steps"],
                json!([{
                    "kind": "app",
                    "text": "copy the Mermaid diagram of shop to the clipboard",
                    "action": COPY_ACTION,
                    "args": { "text": EXAMPLE }
                }])
            );
            assert_eq!(
                copied["after"],
                json!([{ "kind": "notify", "level": "success", "text": "Copied to the clipboard" }])
            );
            assert_eq!(copied["undo"], json!({ "cannot": "Nothing is written to a deployment." }));
        }

        #[test]
        fn writes_a_field_inside_an_array_without_and_its_relation_as_many_to_many() {
            let graph = ReferenceGraph {
                collections: vec![
                    sampled("orders", &[json!({ "_id": oid("2"), "items": [{ "productId": "P-1" }] })], &[]),
                    sampled("products", &[json!({ "_id": "P-1" })], &[]),
                ],
                relations: vec![Relation {
                    field_label: "items[].productId".to_owned(),
                    several: true,
                    ..relation("orders.items.productId", "products._id")
                }],
                ..shop_graph()
            };
            let text = mermaid_text(&graph, false);
            assert!(text.contains("    string items_productId FK\n"));
            assert!(text.contains("  orders }o--o{ products : \"items[].productId\"\n"));
        }

        #[test]
        fn writes_a_view_recent_on_orders_as_a_view_of() {
            let graph = ReferenceGraph {
                collections: vec![sampled("orders", &[json!({ "_id": oid("2") })], &[]), view("recent", "orders")],
                relations: vec![view_relation("recent", "orders")],
                ..shop_graph()
            };
            assert!(mermaid_text(&graph, false).contains("  recent ||--|| orders : \"view of\"\n"));
        }

        #[test]
        fn writes_crm_customers_as_crm_customers_in_its_block_and_its_relations() {
            let graph = ReferenceGraph {
                collections: vec![
                    sampled("crm.customers", &[json!({ "_id": oid("1") })], &[]),
                    sampled("orders", &[json!({ "_id": oid("2"), "customerId": oid("1") })], &[]),
                ],
                relations: vec![Relation {
                    to: "crm.customers".to_owned(),
                    ..relation("orders.customerId", "customers._id")
                }],
                ..shop_graph()
            };
            let text = mermaid_text(&graph, false);
            assert!(text.contains("  crm_customers {\n"));
            assert!(text.contains("  orders }o--|| crm_customers : \"customerId\"\n"));
        }

        #[test]
        fn keeps_only_id_the_unique_fields_and_the_fields_of_relations_with_keys_only() {
            let text = mermaid_text(&shop_graph(), true);
            assert!(text.contains("  customers {\n    objectId _id PK\n    string email UK\n  }\n"));
            assert!(text.contains(
                "  orders {\n    objectId _id PK\n    objectId customerId FK\n    string productId FK\n  }\n"
            ));
            assert!(text.contains("  products {\n    string _id PK\n  }\n"));
        }

        #[test]
        fn does_not_change_with_moved_boxes() {
            let moved =
                start(json!({ "graph": shop_graph(), "boxes": [{ "name": "orders", "left": 900, "top": 900 }] }));
            assert_eq!(moved["steps"][0]["args"], json!({ "text": EXAMPLE }));
        }

        #[test]
        fn copies_nothing_from_a_diagram_without_collections() {
            let empty = ReferenceGraph { collections: Vec::new(), relations: Vec::new(), ..shop_graph() };
            assert_eq!(start(json!({ "graph": empty }))["steps"], json!([]));
        }
    }
}
