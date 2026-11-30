//! Ported from `src/features/saved-query/run.ts`
//! Feature: saved-query.run
//!
//! Puts a saved or recent query back in its collection tab and runs it. Started with `{ connection, database,
//! collection, tab?, query, name? }`, the query as the list holds it; or with `{ …, saved, query? }` (`saved_ref_of`),
//! the query read from the list as it is now, as a pin holds only the file of a query in the folder. The step
//! `saved-query.load` puts the query in the tab, opening one when none of the collection is open (`tab.open`); the
//! window then shows it, a find in the query bar and a pipeline in the pipeline editor with the whole pipeline shown,
//! and runs it as its own run button does (`query.run`, `aggregate.run`, which hands a pipeline ending with `$out` or
//! `$merge` to `aggregate.write-output`): a run started by the main process would give its page to no tab.

use super::recent::{list_answer, read_list};
use super::show::query_line;
use super::text;
use super::types::{
    CollectionScope, QueryText, app_step, arguments_of, find_saved, nothing_to_do, query_json, read_query_text,
    saved_ref_of, scope_json, scope_of,
};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::TabId;
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;

/// The collection tab the query goes to: the one named or active when it shows the collection, else any that does.
#[must_use]
pub fn tab_of_collection(context: &Context, scope: &CollectionScope) -> Option<TabId> {
    let tabs = &context.state.tabs;
    let shows = |id: Option<&TabId>| -> bool {
        let Some(id) = id else {
            return false;
        };
        tabs.tabs.iter().find(|each| &each.id == id).is_some_and(|tab| {
            matches!(&tab.shows, TabShows::Collection { connection, database, collection, .. }
                if *connection == scope.connection && *database == scope.database && *collection == scope.collection)
        })
    };
    if shows(scope.tab.as_ref()) {
        return scope.tab.clone();
    }
    if shows(tabs.active.as_ref()) {
        return tabs.active.clone();
    }
    tabs.tabs.iter().find(|each| shows(Some(&each.id))).map(|each| each.id.clone())
}

/// The query to run, with its name when it has one.
struct Found {
    query: QueryText,
    name: Option<String>,
}

enum QueryOf {
    None,
    Read,
    Found(Found),
}

fn query_of(answers: &Answers) -> QueryOf {
    let args = arguments_of(answers);
    let given = read_query_text(args.get("query"));
    let name = args.get("name").and_then(Json::as_str).map(str::to_owned);
    let Some(reference) = saved_ref_of(answers) else {
        return given.map_or(QueryOf::None, |query| QueryOf::Found(Found { query, name }));
    };
    let Some(list) = list_answer(answers) else {
        return QueryOf::Read;
    };
    // The saved query as it is now; the query a pin of one for me holds when it is no longer listed.
    if let Some(saved) = find_saved(&list.saved, &reference) {
        return QueryOf::Found(Found { query: saved.query().clone(), name: Some(saved.name().to_owned()) });
    }
    given.map_or(QueryOf::None, |query| QueryOf::Found(Found { query, name: Some(reference.name) }))
}

/// Feature: saved-query.run — `set the query of orders to "Paid this month"`, then runs it.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(scope) = scope_of(context, answers) else {
        return Ok(nothing_to_do(text::run::TITLE, text::run::CANNOT_UNDO));
    };
    let found = match query_of(answers) {
        QueryOf::None => return Ok(nothing_to_do(text::run::TITLE, text::run::CANNOT_UNDO)),
        QueryOf::Read => return Ok(read_list(&scope)),
        QueryOf::Found(found) => found,
    };
    let tab = tab_of_collection(context, &scope);
    let what = found.name.as_ref().map_or_else(|| query_line(&found.query), |name| format!("\"{name}\""));
    let mut args = scope_json(&scope);
    if let Some(tab) = tab {
        args.insert("tab".to_owned(), Json::from(tab.as_str()));
    }
    args.insert("query".to_owned(), query_json(&found.query));
    Ok(run(Plan {
        title: text::run::TITLE.to_owned(),
        steps: vec![Step::App(app_step(
            "saved-query.load",
            Json::Object(args),
            text::run::step(&scope.collection, &what),
        ))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::run::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.run", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_run {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, from_json};
        use crate::saved_query::testing::saved_ref;
        use crate::saved_query::testing::{
            answers_with, answers_with_more, app_args, app_state, context_on, context_on_local, find, in_folder,
            list_json, paid, pipeline, plan_of, step_texts,
        };
        use crate::saved_query::types::SavedQuery;
        use datardo_shared::state::AppState;
        use datardo_shared::state::tabs::Tab;
        use serde_json::json;

        fn with_tabs(tabs: Vec<Tab>, active: Option<&str>) -> AppState {
            let mut state = app_state();
            state.tabs.tabs = tabs;
            if let Some(active) = active {
                state.tabs.active = Some(TabId::from(active));
            }
            state
        }

        fn collection_tab(id: &str, collection: &str) -> Tab {
            from_json(json!({
                "id": id,
                "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": collection },
                "lastActive": 1,
                "loaded": true,
            }))
        }

        fn paid_this_month() -> QueryText {
            find("{ status: \"paid\" }", "{ createdAt: -1 }", "")
        }

        fn on_t1() -> Context {
            context_on("saved-query.run", "c-local", with_tabs(vec![collection_tab("t1", "orders")], Some("t1")))
        }

        #[test]
        fn replaces_the_filter_the_sort_and_the_projection_of_the_tab_with_the_three_texts_as_saved_and_runs_the_first_page()
         {
            let outcome = plan(
                &on_t1(),
                &answers_with(&json!({ "query": query_json(&paid_this_month()), "name": "Paid this month" })),
            )
            .unwrap();
            assert_eq!(step_texts(&outcome), ["set the query of orders to \"Paid this month\""]);
            assert_eq!(
                app_args(&outcome, "saved-query.load"),
                json!({
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "tab": "t1",
                    "query": { "kind": "find", "filter": "{ status: \"paid\" }", "sort": "{ createdAt: -1 }", "projection": "" },
                })
            );
            // The window shows the query in the tab and runs its first page, as its run button does (`query.run`).
            assert!(plan_of(&outcome).after.is_empty());
        }

        #[test]
        fn hands_the_window_a_find_with_its_collation_and_its_hint_to_fill_their_fields() {
            let mario = QueryText::Find(
                crate::saved_query::types::FindText::new("{ name: \"mario\" }", "", "")
                    .with_options("{ locale: \"it\", strength: 1 }", "status_1"),
            );
            let outcome =
                plan(&on_t1(), &answers_with(&json!({ "query": query_json(&mario), "name": "mario" }))).unwrap();
            assert_eq!(
                app_args(&outcome, "saved-query.load")["query"],
                json!({
                    "kind": "find",
                    "filter": "{ name: \"mario\" }",
                    "sort": "",
                    "projection": "",
                    "collation": "{ locale: \"it\", strength: 1 }",
                    "hint": "status_1",
                })
            );
        }

        #[test]
        fn switches_to_the_pipeline_editor_with_its_stages_disabled_ones_disabled_and_runs_the_whole_pipeline() {
            let stages = pipeline(&[("$match", "{}", true), ("$sort", "{ a: 1 }", false)]);
            let outcome = plan(&on_t1(), &answers_with(&json!({ "query": query_json(&stages) }))).unwrap();
            assert_eq!(step_texts(&outcome), ["set the query of orders to aggregate $match"]);
            // The window switches the tab to Aggregate with the whole pipeline shown, and runs it (`aggregate.run`).
            assert_eq!(app_args(&outcome, "saved-query.load")["query"], query_json(&stages));
        }

        #[test]
        fn leaves_aggregate_run_to_hand_a_pipeline_ending_with_out_to_aggregate_write_output_and_writes_nothing_itself()
        {
            let out = pipeline(&[("$out", "\"copy\"", true)]);
            let outcome =
                plan(&context_on_local("saved-query.run"), &answers_with(&json!({ "query": query_json(&out) })))
                    .unwrap();
            assert!(plan_of(&outcome).steps.iter().all(|step| matches!(step, Step::App(_))));
            assert!(plan_of(&outcome).after.is_empty());
        }

        #[test]
        fn opens_a_tab_of_shop_orders_when_none_is_open_from_go_to() {
            let context =
                context_on("saved-query.run", "c-local", with_tabs(vec![collection_tab("t2", "sales")], Some("t2")));
            let outcome = plan(&context, &answers_with(&json!({ "query": query_json(&paid_this_month()) }))).unwrap();
            // With no tab named, the main process opens the tab of shop.orders and loads the query there.
            assert_eq!(app_args(&outcome, "saved-query.load").get("tab"), None);
            assert_match(
                &app_args(&outcome, "saved-query.load"),
                &json!({ "database": "shop", "collection": "orders" }),
            );
        }

        #[test]
        fn fills_a_filter_that_is_not_valid_mongosh_as_it_is_query_run_marks_it_as_invalid_and_sends_nothing() {
            let outcome = plan(
                &context_on_local("saved-query.run"),
                &answers_with(&json!({ "query": query_json(&find("{ a: ", "", "")) })),
            )
            .unwrap();
            assert_match(&app_args(&outcome, "saved-query.load")["query"], &json!({ "filter": "{ a: " }));
        }

        #[test]
        fn reads_the_query_of_a_pin_of_a_file_in_the_folder_from_the_list_and_runs_nothing_when_the_file_is_gone() {
            let file = SavedQuery::Folder(in_folder("Paid", "paid.json", paid()));
            let args = json!({ "saved": saved_ref(&file) });
            let context = context_on_local("saved-query.run");
            assert_match(
                &plan(&context, &answers_with(&args)).unwrap(),
                &json!({ "kind": "read", "need": { "key": "list" } }),
            );
            let listed = answers_with_more(&args, &json!({ "list": list_json(vec![file], vec![]) }));
            assert_eq!(step_texts(&plan(&context, &listed).unwrap()), ["set the query of orders to \"Paid\""]);
            let gone = answers_with_more(&args, &json!({ "list": list_json(vec![], vec![]) }));
            assert_json(&plan_of(&plan(&context, &gone).unwrap()).steps, &json!([]));
        }
    }
}
