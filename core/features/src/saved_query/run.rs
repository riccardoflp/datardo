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
