//! Ported from `src/features/index/edit-search.ts`
//! Feature: index.edit-search
//!
//! Gives a search index a new definition; the server builds it in the background, and queries use the old one until
//! then. Started with `{ connection, database, collection, index }`, and the row's `type` and `definition` when it has
//! them; the dialog answers with `definition` (`ParsedText`).

use crate::index::create_search::{AnsweredSearch, answered_search, answered_search_list, search_type_of};
use crate::index::search_checks::definition_type;
use crate::index::search_dialog::{EditedSearchIndex, search_dialog_question};
use crate::index::search_form::dynamic_definition;
use crate::index::text;
use crate::index::types::{
    IndexSubject, JsonDocument, RequestOn, SearchIndexList, SearchIndexType, as_document, read_args, subject_request,
    subject_with_text, write_step,
};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask,
    need_read, refuse, run,
};
use datardo_shared::json::Json;

/// The index being edited: from the arguments, or from the list read; a dropped one opens on the template.
fn edited_index(subject: &IndexSubject, name: &str, list: Option<&SearchIndexList>) -> EditedSearchIndex {
    if let Some(type_) = search_type_of(subject.args.get("type"))
        && let Some(definition) = subject.args.get("definition").and_then(as_document)
    {
        return EditedSearchIndex { name: name.to_owned(), type_, definition: definition.clone() };
    }
    let found = match list {
        Some(SearchIndexList::Indexes { indexes }) => indexes.iter().find(|index| index.name == name),
        _ => None,
    };
    let found_type = found.and_then(|found| {
        SearchIndexType::of(&found.type_).or_else(|| definition_type(&Json::Object(found.definition.clone())))
    });
    EditedSearchIndex {
        name: name.to_owned(),
        type_: found_type.unwrap_or(SearchIndexType::Search),
        definition: found.map_or_else(dynamic_definition, |found| found.definition.clone()),
    }
}

fn has_row_definition(subject: &IndexSubject) -> bool {
    search_type_of(subject.args.get("type")).is_some() && subject.args.get("definition").and_then(as_document).is_some()
}

/// Feature: index.edit-search — `db.movies.updateSearchIndex("titles", { … })`, with the name and the type fixed.
///
/// # Errors
///
/// When it is not started on a search index of a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some((subject, name)) = subject_with_text(context, answers, "index") else {
        return Err(Failure::new("index.edit-search needs { connection, database, collection, index }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.edit-search/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.edit-search/view", text::VIEW_NO_SEARCH_INDEXES));
    }
    if answers.get("searchIndexes").is_none() && !has_row_definition(&subject) {
        let mut more = JsonDocument::new();
        more.insert("name".to_owned(), Json::from(name.as_str()));
        return Ok(need_read("searchIndexes", "index.list-search", read_args(&subject, more)));
    }
    let edited = edited_index(&subject, &name, answered_search_list(answers).as_ref());
    if answers.get("definition").is_none() {
        let about = read_args(&subject, JsonDocument::new());
        return Ok(ask(search_dialog_question(
            &text::search_dialog::edit_title(&name),
            text::search_dialog::SAVE,
            Some(&edited),
            about.as_object(),
        )));
    }
    let definition = match answered_search(answers, Some(edited.type_)) {
        AnsweredSearch::Definition { definition, .. } => definition,
        AnsweredSearch::Invalid { text } => return Ok(refuse("index.edit-search/invalid", text)),
        AnsweredSearch::NotAnObject { text } => return Ok(refuse("index.edit-search/not-an-object", text)),
        AnsweredSearch::TypeMismatch { text } | AnsweredSearch::UnknownType { text } => {
            return Ok(refuse("index.edit-search/type-mismatch", text));
        }
    };
    let request = subject_request(
        &subject,
        "updateSearchIndex",
        vec![Json::from(name.as_str()), Json::Object(definition)],
        RequestOn::Collection,
    );
    Ok(run(Plan {
        title: text::search::edit_plan(&name),
        steps: vec![Step::Engine(write_step(&subject, request, None))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(subject.connection.saved.id.clone()) },
            After::Notify {
                level: Level::Success,
                text: text::search::edited(&name),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.edit-search", plan };

#[cfg(test)]
mod tests {
    mod index_edit_search {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::index::testing::{context_on, mongo_requests, notices, plan_of, refusal_of, started, value};
        use serde_json::json;

        fn context() -> Context {
            context_on(false, "index.edit-search")
        }

        fn row() -> Json {
            json!({ "index": "titles", "type": "search", "definition": { "mappings": { "dynamic": true } } })
        }

        fn with(mut answers: Answers, key: &str, value: Json) -> Answers {
            answers.insert(key.to_owned(), value);
            answers
        }

        #[test]
        fn saves_a_new_definition_of_titles_built_while_the_old_one_answers_queries() {
            let definition = json!({ "mappings": { "dynamic": false, "fields": { "title": { "type": "string" } } } });
            let shown =
                plan_of(plan(&context(), &with(started(row(), "movies"), "definition", value(definition.clone()))));
            assert_match(
                &mongo_requests(&shown)[0],
                &json!({ "method": "updateSearchIndex", "arguments": ["titles", definition] }),
            );
            assert_json(&shown.danger, &json!({ "kind": "none" }));
            assert_eq!(
                notices(&shown),
                [
                    "Search index titles: the new definition is being built. Queries keep using the previous one until it is ready."
                ]
            );
        }

        #[test]
        fn sends_the_change_of_an_index_that_no_longer_exists_for_the_server_to_name_it() {
            let gone = with(
                started(json!({ "index": "gone" }), "movies"),
                "searchIndexes",
                json!({ "kind": "indexes", "indexes": [] }),
            );
            let asked = plan(&context(), &gone).unwrap();
            assert!(matches!(asked, Outcome::Ask { .. }));
            let sent =
                plan_of(plan(&context(), &with(gone, "definition", value(json!({ "mappings": { "dynamic": true } })))));
            assert_eq!(mongo_requests(&sent)[0].arguments[0], json!("gone"));
        }

        #[test]
        fn refuses_mappings_for_a_vector_search_index() {
            let vector_row = json!({ "index": "vectors", "type": "vectorSearch", "definition": { "fields": [] } });
            let (code, text) = refusal_of(plan(
                &context(),
                &with(started(vector_row, "movies"), "definition", value(json!({ "mappings": { "dynamic": true } }))),
            ));
            assert_eq!(code, "index.edit-search/type-mismatch");
            assert!(text.starts_with("A vector search index is defined by a fields list, "));
        }

        #[test]
        fn has_no_edit_on_an_index_that_is_deleting() {
            let state: crate::index::show::IndexSectionState = serde_json::from_value(json!({
                "collection": "movies",
                "readOnly": false,
                "now": 0,
                "shown": true,
                "loading": false,
                "changing": false,
                "searchIndexes": {
                    "kind": "indexes",
                    "indexes": [{ "name": "titles", "type": "search", "status": "DELETING", "definition": {} }],
                },
            }))
            .unwrap();
            assert!(crate::index::show::view(&state).unwrap().search.rows[0].menu.is_empty());
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.edit-search"), &started(row(), "movies"))).0,
                "index.edit-search/read-only"
            );
        }
    }
}
