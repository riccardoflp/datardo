//! Ported from `src/features/advisor/show.ts`
//! Feature: advisor.show
//!
//! The Index advisor page: for a scope (a connection, a database or a collection), the indexes to create, the
//! redundant ones and the unused ones, with what they were computed from, and the buttons that act on an advice.
//! The window draws the page (`src/features/advisor/show.ts`); `plan` is what the tree and Go to start: the tab of the
//! scope, one per scope; `parts/reading.rs` says which reads follow each other. Nothing is read on a timer. Ported
//! from Mongoster's `src/webview/advisor.ts`.

use super::text;
use super::types::{Scope, advisor_connection, scope_of, start_args};
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::TabShows;

/// The page's name in its path.
pub const ADVISOR_PAGE: &str = "advisor";

/// The scope as the page writes it: *every database*, `shop`, `shop.orders`.
#[must_use]
pub fn scope_text(scope: &Scope) -> String {
    match scope {
        Scope::Connection => text::toolbar::EVERY_DATABASE.to_owned(),
        Scope::Database { database } => database.clone(),
        Scope::Collection { database, collection } => format!("{database}.{collection}"),
    }
}

/// The name of the tab of a scope: `Index advisor`, `Index advisor · shop`, `Index advisor · shop.orders`.
#[must_use]
pub fn tab_title(scope: &Scope) -> String {
    match scope {
        Scope::Connection => text::tab(None),
        _ => text::tab(Some(&scope_text(scope))),
    }
}

/// Feature: advisor.show — the tree's **Index advisor** and Go to's: the tab of the scope, opened or made active.
///
/// # Errors
/// None: a connection that is not a saved MongoDB one opens nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = advisor_connection(context, &args);
    let saved = connection.as_ref().and_then(|connection| saved_connection(&context.state.connections, &connection.id));
    let Some(connection) = connection.filter(|_| saved.is_some_and(|saved| saved.saved.engine == EngineName::Mongodb))
    else {
        return Ok(run(app_plan(text::OPEN_PLAN, vec![], vec![])));
    };
    let scope = scope_of(context, &args);
    let (database, of) = match &scope {
        Scope::Connection => (None, None),
        Scope::Database { database } => (Some(database.clone()), None),
        Scope::Collection { database, collection } => (Some(database.clone()), Some(vec![collection.clone()])),
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection: connection.id,
                title: tab_title(&scope),
                page: ADVISOR_PAGE.to_owned(),
                database,
                of,
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "advisor.show", plan };

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/show.test.ts` whose subject is the tab of the page.

    mod advisor_show {
        use super::super::*;
        use crate::advisor::parts::reading::{AnalysisInput, NOTHING_READ, next_read};
        use crate::connection::testing::assert_match;
        use crate::monitor::testing::{context_on, local, monitor_state, plan_of, started_with};
        use datardo_shared::json::to_json;
        use datardo_shared::target::Target;
        use serde_json::json;

        fn with_target(target: Target) -> Context {
            Context { target, ..context_on("advisor.show", &local(), monitor_state()) }
        }

        #[test]
        fn from_the_pages_of_local_the_page_analyzes_every_database() {
            let input =
                AnalysisInput { connection: local().saved.id, scope: Scope::Connection, fallback: "test".to_owned() };
            assert_match(&next_read(&input, &NOTHING_READ).map(|need| need.args), &json!({ "step": "databases" }));
        }

        #[test]
        fn opens_one_tab_per_scope_named_index_advisor_index_advisor_shop_index_advisor_shop_orders() {
            let connection = local().saved.id;
            let tabs: Vec<_> = [
                Target::Connection { connection: connection.clone() },
                Target::Database { connection: connection.clone(), database: "shop".to_owned() },
                Target::Collection {
                    connection: connection.clone(),
                    database: "shop".to_owned(),
                    collection: "orders".to_owned(),
                },
            ]
            .into_iter()
            .map(|target| to_json(&plan_of(plan(&with_target(target), &started_with(Json::Null))))["steps"][0].clone())
            .collect();
            let shows = |more: Json| {
                let mut shows = json!({ "kind": "page", "connection": connection, "page": "advisor" });
                if let (Some(fields), Json::Object(more)) = (shows.as_object_mut(), more) {
                    fields.extend(more);
                }
                shows
            };
            assert_match(
                &tabs[0],
                &json!({
                    "action": "tab.open",
                    "args": { "shows": shows(json!({ "title": "Index advisor" })), "background": false },
                }),
            );
            assert_match(
                &tabs[1],
                &json!({ "args": { "shows": shows(json!({ "title": "Index advisor · shop", "database": "shop" })) } }),
            );
            assert_match(
                &tabs[2],
                &json!({
                    "args": {
                        "shows": shows(json!({ "title": "Index advisor · shop.orders", "database": "shop", "of": ["orders"] })),
                    },
                }),
            );
            assert_eq!(
                tab_title(&Scope::Collection { database: "shop".to_owned(), collection: "orders".to_owned() }),
                "Index advisor · shop.orders"
            );
        }
    }
}
