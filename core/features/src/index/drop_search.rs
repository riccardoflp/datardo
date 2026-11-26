//! Ported from `src/features/index/drop-search.ts`
//! Feature: index.drop-search
//!
//! Drops a search index after a confirmation; the server removes it in the background. Started with `{ connection,
//! database, collection, index }`.

use crate::index::text;
use crate::index::types::{RequestOn, subject_request, subject_with_text, write_step};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::Json;

/// Feature: index.drop-search — `db.movies.dropSearchIndex("titles")`, after typing the index's name.
///
/// # Errors
///
/// When it is not started on a search index of a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some((subject, name)) = subject_with_text(context, answers, "index") else {
        return Err(Failure::new("index.drop-search needs { connection, database, collection, index }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.drop-search/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.drop-search/view", text::VIEW_NO_SEARCH_INDEXES));
    }
    let request = subject_request(&subject, "dropSearchIndex", vec![Json::from(name.as_str())], RequestOn::Collection);
    Ok(run(Plan {
        title: text::search::drop_title(&name, &subject.collection),
        steps: vec![Step::Engine(write_step(&subject, request, None))],
        danger: Danger::Destructive {
            text: text::search::DROP_TEXT.to_owned(),
            button: text::search::DROP.to_owned(),
            name: name.clone(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Refresh { connection: Some(subject.connection.saved.id.clone()) }],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.drop-search", plan };

#[cfg(test)]
mod tests {
    mod index_drop_search {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::index::testing::{context_on, mongo_requests, plan_of, refusal_of, started};
        use serde_json::json;

        fn context() -> Context {
            context_on(false, "index.drop-search")
        }

        #[test]
        fn asks_drop_search_index_titles_on_movies_and_drops_it_after_its_name_is_typed() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "titles" }), "movies")));
            assert_eq!(shown.title, "Drop search index titles on movies?");
            assert_json(
                &shown.danger,
                &json!({
                    "kind": "destructive",
                    "text": "The $search, $searchMeta and $vectorSearch stages that use it will return no results. The server removes it in the background.",
                    "button": "Drop",
                    "name": "titles",
                }),
            );
            assert_json(&shown.after, &json!([{ "kind": "refresh", "connection": "c-local" }]));
        }

        #[test]
        fn shows_the_step_db_movies_drop_search_index_titles_and_says_it_cannot_be_undone() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "titles" }), "movies")));
            assert_eq!(shown.steps[0].text(), "db.movies.dropSearchIndex(\"titles\")");
            assert_json(
                &shown.undo,
                &json!({ "cannot": "An index is not a document: this can't be undone from the undo history." }),
            );
        }

        #[test]
        fn sends_the_drop_of_an_index_that_no_longer_exists_for_the_server_to_name_it() {
            let shown = plan_of(plan(&context(), &started(json!({ "index": "gone" }), "movies")));
            assert_match(&mongo_requests(&shown)[0], &json!({ "method": "dropSearchIndex", "arguments": ["gone"] }));
        }

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_eq!(
                refusal_of(plan(
                    &context_on(true, "index.drop-search"),
                    &started(json!({ "index": "titles" }), "movies")
                )),
                ("index.drop-search/read-only".to_owned(), "The connection Production is read-only.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "index": "titles", "view": true }), "movies"))).0,
                "index.drop-search/view"
            );
        }
    }
}
