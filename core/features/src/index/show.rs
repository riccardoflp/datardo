//! Ported from `src/features/index/show.ts`
//! Feature: index.show
//!
//! The Indexes section of a collection tab: the indexes of the collection, then its search indexes, and everything that
//! changes them. `view` says what the section shows from its state, including how often it reads the lists again;
//! `plan` is what Go to starts: the active collection tab shows its Indexes section.

use crate::index::text;
use crate::nav::types::{app_step, start_args};
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The section's tab name, as `tab.activate` takes it.
pub const INDEX_SECTION: &str = "indexes";

/// A column the table of indexes sorts by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortColumn {
    /// The name.
    Name,
    /// The size.
    Size,
    /// The uses.
    Usage,
}

/// The order of the table: absent for the server's.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct IndexSort {
    /// The column.
    pub column: SortColumn,
    /// Whether it is descending.
    pub descending: bool,
}

/// Feature: index.show — the next order after a click on a column: first way, reversed, then the server's.
#[must_use]
pub fn next_sort(sort: Option<IndexSort>, column: SortColumn) -> Option<IndexSort> {
    let first = column != SortColumn::Name;
    match sort {
        Some(sort) if sort.column == column => {
            (sort.descending == first).then_some(IndexSort { column, descending: !first })
        }
        _ => Some(IndexSort { column, descending: first }),
    }
}

fn empty_plan(title: String, steps: Vec<datardo_shared::feature::Step>, after: Vec<After>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after,
    })
}

/// Feature: index.show — Go to's **Indexes**: the active collection tab shows its Indexes section; **Indexes** in the
/// menu of a collection of the tree (`{ connection, database, collection }`) opens its tab on that section.
///
/// # Errors
///
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let tab = active_tab_of(&context.state.tabs);
    let args = start_args(answers);
    let text_arg = |name: &str| args.get(name).and_then(Json::as_str);
    if let (Some(connection), Some(database), Some(named)) =
        (text_arg("connection"), text_arg("database"), text_arg("collection"))
    {
        let shows =
            json!({ "kind": "collection", "connection": connection, "database": database, "collection": named });
        let open = After::Start {
            feature: FeatureId::from("tab.open"),
            target: Target::Connection { connection: ConnectionId::from(connection) },
            args: Some(json!({ "shows": shows, "section": INDEX_SECTION })),
        };
        return Ok(empty_plan(text::show::plan(named), vec![], vec![open]));
    }
    let Some(tab) = tab else {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    };
    let TabShows::Collection { collection, view, .. } = &tab.shows else {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    };
    if *view == Some(true) {
        return Ok(empty_plan(text::SECTION.to_owned(), vec![], vec![]));
    }
    let step = app_step(
        &text::show::step(collection),
        "tab.activate",
        json!({ "tab": tab.id.as_str(), "section": INDEX_SECTION }),
    );
    Ok(empty_plan(text::show::plan(collection), vec![step], vec![]))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.show", plan };

#[cfg(test)]
mod tests {
    mod index_show {
        use super::super::*;
        use crate::connection::testing::{assert_json, from_json};
        use crate::index::testing::{context_on, plan_of, started};

        use datardo_shared::state::tabs::TabsState;
        use std::sync::Arc;

        #[test]
        fn sorts_by_size_largest_first_smallest_first_then_in_the_server_order() {
            let first = next_sort(None, SortColumn::Size);
            let second = next_sort(first, SortColumn::Size);
            assert_json(&first, &json!({ "column": "size", "descending": true }));
            assert_json(&second, &json!({ "column": "size", "descending": false }));
            assert!(next_sort(second, SortColumn::Size).is_none());
            assert_json(&next_sort(None, SortColumn::Name), &json!({ "column": "name", "descending": false }));
        }

        #[test]
        fn shows_the_indexes_section_of_the_active_collection_tab_from_go_to() {
            let mut context = context_on(false, "index.show");
            let mut state = (*context.state).clone();
            state.tabs = from_json::<TabsState>(json!({
                "restored": true,
                "tabs": [{
                    "id": "t1",
                    "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                    "lastActive": 0,
                    "loaded": true,
                }],
                "active": "t1",
                "collapsed": [],
                "closed": [],
                "nextId": 2,
            }));
            context.state = Arc::new(state);
            let shown = plan_of(plan(&context, &Answers::new()));
            assert_json(
                &shown.steps,
                &json!([{
                    "kind": "app",
                    "text": "Show the Indexes section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "indexes" },
                }]),
            );
        }

        // From `test/unit/index/window.test.ts`.

        /// The app's state with Local connected and current, its tab of `shop.orders` active on a section (or a view).
        fn state_on(read_only: bool, section: Option<&str>, view: bool) -> datardo_shared::state::AppState {
            use crate::connection::testing::{mongo_connection, state_with};
            use datardo_shared::state::tabs::Tab;
            let local = mongo_connection(&json!({ "readOnly": read_only }));
            let mut state = state_with(std::slice::from_ref(&local), &[("c-local", "connected")], true);
            let mut shows =
                json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" });
            if view {
                shows["view"] = json!(true);
            }
            let mut tab = json!({ "id": "t1", "shows": shows, "lastActive": 0, "loaded": true });
            if let Some(section) = section {
                tab["section"] = json!(section);
            }
            let tab: Tab = from_json(tab);
            state.nav.current = Some(local.saved.id);
            state.tabs.active = Some(tab.id.clone());
            state.tabs.tabs = vec![tab];
            state
        }

        #[test]
        fn offers_indexes_on_a_collection_tab_the_writes_on_a_connection_that_is_not_read_only() {
            use crate::index::commands::is_offered;
            use crate::palette::run_command::is_offered as is_offered_in_go_to;
            let documents = state_on(false, None, false);
            assert!(is_offered(&documents, "index.show"));
            assert!(is_offered(&documents, "index.create"));
            assert!(is_offered(&documents, "index.create-search"));
            assert!(!is_offered(&documents, "index.drop"));
            let indexes = state_on(false, Some("indexes"), false);
            for id in ["index.edit", "index.hide", "index.drop", "index.edit-search", "index.drop-search"] {
                assert!(is_offered(&indexes, id), "{id}");
                assert!(is_offered_in_go_to(&indexes, id), "{id}");
            }
            let read_only = state_on(true, Some("indexes"), false);
            assert!(is_offered(&read_only, "index.show"));
            assert!(!is_offered(&read_only, "index.create"));
            assert!(!is_offered(&read_only, "index.drop"));
            assert!(!is_offered(&state_on(false, None, true), "index.show"));
        }

        #[test]
        fn opens_the_collection_s_tab_on_its_indexes_section_from_the_tree_s_menu() {
            let shown = plan_of(plan(&context_on(false, "index.show"), &started(json!({}), "orders")));
            assert!(shown.steps.is_empty());
            assert_json(
                &shown.after,
                &json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": {
                        "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                        "section": "indexes",
                    },
                }]),
            );
        }
    }
}
