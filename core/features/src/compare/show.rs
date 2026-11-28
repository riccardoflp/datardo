//! Ported from `src/features/compare/show.ts`
//! Feature: compare.show
//!
//! The comparison page of two collections: the left and the right side, the options, the counts of what was found and
//! the list of the differences, with the difference of the selected row in the inspector island; the window draws it
//! (`src/features/compare/show.ts`). `plan` is what **Compare with…** and Go to start: the page tab with the collection
//! on the left. The page reads with `compare.read` and then `compare.read-details`, and writes with
//! `compare.copy-document` and `compare.make-like`.

use super::page::keep::keep_plan;
use super::text;
use super::types::SideRef;
use crate::nav::types::{app_plan, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;

/// The page's name in a tab.
pub const COMPARE_PAGE: &str = "compare";

/// The tab's title: `Compare: orders`, or `Compare: orders ↔ orders2` when the right collection has another name.
#[must_use]
pub fn tab_title(left: &SideRef, right: Option<&SideRef>) -> String {
    text::title(&left.collection, right.map(|right| right.collection.as_str()))
}

/// The tab of the comparison of a collection, before its right side is chosen.
#[must_use]
pub fn page_shows(left: &SideRef) -> TabShows {
    TabShows::Page {
        connection: left.connection.clone(),
        title: tab_title(left, None),
        page: COMPARE_PAGE.to_owned(),
        database: Some(left.database.clone()),
        of: Some(vec![format!("{}.{}", left.database, left.collection)]),
    }
}

fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty())
}

/// The collection of the node of the tree **Compare with…** was chosen on: `{ connection, database, collection }`.
fn left_of_args(args: &JsonObject) -> Option<SideRef> {
    Some(SideRef {
        connection: ConnectionId::from(text_of(args.get("connection"))?),
        database: text_of(args.get("database"))?.to_owned(),
        collection: text_of(args.get("collection"))?.to_owned(),
        view: args.get("view") == Some(&Json::Bool(true)),
    })
}

/// The collection the page compares: the node of the tree it was started on, or the collection of the active tab.
fn left_of(context: &Context, answers: &Answers) -> Option<SideRef> {
    if let Target::Collection { connection, database, collection } = &context.target {
        return Some(SideRef {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: false,
        });
    }
    if let Some(from_tree) = left_of_args(&start_args(answers)) {
        return Some(from_tree);
    }
    match &active_tab_of(&context.state.tabs)?.shows {
        TabShows::Collection { connection, database, collection, view } => Some(SideRef {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
            view: *view == Some(true),
        }),
        _ => None,
    }
}

/// Feature: compare.show — **Compare with…**: the page tab with the collection on the left; nothing without one. The
/// page starts it with `{ keep }` to keep its sides and options with its tab (`page/keep.rs`).
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if args.contains_key("keep") {
        return Ok(keep_plan(context, args.get("keep")));
    }
    let left = left_of(context, answers).filter(|left| {
        context
            .state
            .connections
            .saved
            .iter()
            .find(|each| each.saved.id == left.connection)
            .is_some_and(|saved| saved.saved.engine == EngineName::Mongodb)
    });
    let Some(left) = left else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest { shows: page_shows(&left), background: false, section: None, memory: None, draft: None },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "compare.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::page::memory::{KeptComparison, choices_of};
    use crate::compare::read::parse as parse_read;
    use crate::compare::testing::{context_with, double, int, left_side, right_side, started};
    use crate::compare::types::{ComparisonOptions, Side, other_side};
    use crate::connection::testing::{assert_match, from_json};
    use crate::document::testing::plan_of;
    use datardo_shared::feature::Reply;
    use datardo_shared::json::to_json;
    use datardo_shared::state::tabs::Tab;
    use serde_json::json;
    use std::sync::Arc;

    fn left_ref() -> SideRef {
        from_json(left_side())
    }

    fn right_ref() -> SideRef {
        from_json(right_side())
    }

    fn read_args(numbers_by_value: bool) -> Json {
        json!({
            "left": left_side(),
            "right": right_side(),
            "options": { "filter": "", "ignore": "", "ignoreOrder": true, "numbersByValue": numbers_by_value },
        })
    }

    fn replies(sides: [Json; 2]) -> Vec<Reply> {
        sides.into_iter().map(Reply::Mongo).collect()
    }

    mod compare_show {
        use super::*;

        #[test]
        fn opens_on_shop_orders_of_local_a_tab_titled_compare_orders_with_connection_at_local_same_connection() {
            let planned = plan_of(plan(&context_with("compare.show"), &Answers::new()));
            assert!(planned.to_string().contains(&to_json(&page_shows(&left_ref())).to_string()));
            assert_match(
                &page_shows(&left_ref()),
                &json!({ "kind": "page", "page": "compare", "title": "Compare: orders" }),
            );
        }

        #[test]
        fn titles_the_tab_compare_orders_orders_2023_when_the_right_collection_has_another_name() {
            let other = SideRef { collection: "orders_2023".to_owned(), ..right_ref() };
            assert_eq!(tab_title(&left_ref(), Some(&other)), "Compare: orders ↔ orders_2023");
            assert_eq!(tab_title(&left_ref(), Some(&right_ref())), "Compare: orders");
        }

        #[test]
        fn moves_1_against_1_0_from_identical_to_different_when_compare_numbers_by_value_is_unticked() {
            let sides = || [json!([{ "_id": int(1), "n": int(1) }]), json!([{ "_id": int(1), "n": double("1.0") }])];
            let read = |numbers_by_value: bool| -> Json {
                parse_read(&replies(sides()), &read_args(numbers_by_value)).unwrap_or_else(|error| panic!("{error}"))
            };
            assert_match(&read(true)["counts"], &json!({ "identical": 1, "different": 0 }));
            assert_match(&read(false)["counts"], &json!({ "identical": 0, "different": 1 }));
        }

        #[test]
        fn puts_shop_orders_of_local_on_the_right_after_the_swap_and_the_documents_only_left_become_only_right() {
            let left_reply = json!([{ "_id": int(1) }, { "_id": int(4) }]);
            let right_reply = json!([{ "_id": int(1) }]);
            let before = parse_read(&replies([left_reply.clone(), right_reply.clone()]), &read_args(true))
                .unwrap_or_else(|error| panic!("{error}"));
            let swapped_args =
                json!({ "left": right_side(), "right": left_side(), "options": read_args(true)["options"] });
            let after = parse_read(&replies([right_reply, left_reply]), &swapped_args)
                .unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(before["differences"], json!([{ "id": int(4), "kind": "only-left" }]));
            assert_eq!(after["differences"], json!([{ "id": int(4), "kind": "only-right" }]));
            assert_eq!(other_side(Side::Left), Side::Right);
        }

        #[test]
        fn opens_nothing_without_a_collection() {
            let mut context = context_with("compare.show");
            context.target = Target::Connection { connection: "c-local".into() };
            assert_eq!(plan_of(plan(&context, &Answers::new()))["steps"], json!([]));
        }

        // test/unit/compare/memory.test.ts
        #[test]
        fn changes_the_title_of_the_tab_to_compare_orders_orders_2023_and_keeps_its_choices_with_it() {
            let mut context = context_with("compare.show");
            let tab: Tab = from_json(json!({
                "id": "tab-7",
                "shows": to_json(&page_shows(&left_ref())),
                "lastActive": 0,
                "loaded": true,
            }));
            let mut state = (*context.state).clone();
            state.tabs.tabs = vec![tab];
            context.state = Arc::new(state);
            let kept = KeptComparison {
                left: left_ref(),
                right: Some(SideRef {
                    connection: "c-prod".into(),
                    database: "shop".to_owned(),
                    collection: "orders_2023".to_owned(),
                    view: false,
                }),
                options: ComparisonOptions {
                    filter: "{ status: \"new\" }".to_owned(),
                    ignore: "updatedAt".to_owned(),
                    ignore_order: false,
                    numbers_by_value: true,
                },
            };
            let choices = to_json(&choices_of(&kept));
            let keep = |tab: &str| started(json!({ "keep": { "tab": tab, "choices": choices } }), json!({}));
            let planned = plan_of(plan(&context, &keep("tab-7")));
            assert_eq!(
                planned["steps"],
                json!([{
                    "kind": "app",
                    "text": "keep the sides and options of Compare: orders ↔ orders_2023 with its tab",
                    "action": "compare.keep",
                    "args": { "tab": "tab-7", "title": "Compare: orders ↔ orders_2023", "choices": choices },
                }])
            );
            assert_eq!(planned["danger"], json!({ "kind": "none" }));
            assert_eq!(plan_of(plan(&context, &keep("tab-9")))["steps"], json!([]));
        }

        // test/unit/compare/memory.test.ts
        #[test]
        fn opens_on_the_collection_of_the_node_of_the_tree_it_was_chosen_on() {
            let mut context = context_with("compare.show");
            context.target = Target::Connection { connection: "c-local".into() };
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
            let outcome = plan(&context, &started(args, json!({})));
            assert!(plan_of(outcome).to_string().contains(&to_json(&page_shows(&left_ref())).to_string()));
        }

        /// The state of `compare.show`'s context with Local connected and current, and a tab showing this active.
        fn with_active(shows: Json) -> datardo_shared::state::AppState {
            let mut state = (*context_with("compare.show").state).clone();
            let tab: Tab = from_json(json!({ "id": "tab-1", "shows": shows, "lastActive": 0, "loaded": true }));
            state.connections.live = from_json(json!({ "c-local": { "state": "connected" } }));
            state.nav.current = Some("c-local".into());
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        #[test]
        fn offers_compare_with_in_go_to_on_a_collection_tab_and_compare_structure_with_on_a_tab_of_a_database() {
            use crate::palette::run_command::is_offered;
            let collection = with_active(
                json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" }),
            );
            assert!(is_offered(&collection, "compare.show"));
            assert!(is_offered(&collection, "structure.show"));
            let page = with_active(json!({
                "kind": "page",
                "connection": "c-local",
                "page": "structure",
                "title": "Structure: shop",
                "database": "shop",
            }));
            assert!(!is_offered(&page, "compare.show"));
            assert!(is_offered(&page, "structure.show"));
            let home =
                with_active(json!({ "kind": "page", "connection": "c-local", "page": "overview", "title": "Local" }));
            assert!(!is_offered(&home, "structure.show"));
        }
    }
}
