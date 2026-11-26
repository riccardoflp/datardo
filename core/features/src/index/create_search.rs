//! Ported from `src/features/index/create-search.ts`
//! Feature: index.create-search
//!
//! Creates an Atlas Search or Vector Search index from its name, type and definition. The dialog answers with `name`,
//! `type` and `definition` (`ParsedText`).

use crate::index::search_checks::{default_search_name, type_mismatch};
use crate::index::search_dialog::search_dialog_question;
use crate::index::text;
use crate::index::types::{
    JsonDocument, ParsedText, RequestOn, SearchIndexList, SearchIndexType, as_document, json_text_of, parsed_answer,
    read_args, subject_of, subject_request, write_step,
};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask,
    need_read, refuse, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// What the dialog answered: a definition of a type, or why it is refused with its text.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AnsweredSearch {
    /// A definition of a type.
    Definition {
        /// The type.
        #[serde(rename = "type")]
        type_: SearchIndexType,
        /// The definition.
        definition: JsonDocument,
    },
    /// A type that is neither `search` nor `vectorSearch`.
    UnknownType {
        /// Why.
        text: String,
    },
    /// No definition, or one that does not parse.
    Invalid {
        /// Why.
        text: String,
    },
    /// A definition that is not an object.
    NotAnObject {
        /// Why.
        text: String,
    },
    /// A definition of the other type.
    TypeMismatch {
        /// Why.
        text: String,
    },
}

/// The type of search index a value names, when it names one: `search` or `vectorSearch`.
#[must_use]
pub fn search_type_of(value: Option<&Json>) -> Option<SearchIndexType> {
    value.and_then(Json::as_str).and_then(SearchIndexType::of)
}

/// Whether a value is one of the two types of search index.
#[must_use]
pub fn is_search_type(value: Option<&Json>) -> bool {
    search_type_of(value).is_some()
}

/// Feature: index.create-search — the type and the definition answered, checked as `index.search-checks` says.
#[must_use]
pub fn answered_search(answers: &Answers, fixed_type: Option<SearchIndexType>) -> AnsweredSearch {
    let type_ = match fixed_type {
        Some(type_) => type_,
        None => {
            let answered = answers.get("type").filter(|value| !value.is_null());
            match answered {
                None => SearchIndexType::Search,
                Some(value) => match search_type_of(Some(value)) {
                    Some(type_) => type_,
                    None => {
                        return AnsweredSearch::UnknownType {
                            text: text::search::unknown_type(&json_text_of(Some(value))),
                        };
                    }
                },
            }
        }
    };
    let value = match parsed_answer(answers.get("definition")) {
        ParsedText::Empty => return AnsweredSearch::Invalid { text: text::search::DEFINITION_EMPTY.to_owned() },
        ParsedText::Invalid { message } => {
            return AnsweredSearch::Invalid { text: text::search::definition_invalid(&message) };
        }
        ParsedText::Value { value } => value,
    };
    let Some(definition) = as_document(&value) else {
        return AnsweredSearch::NotAnObject { text: text::search::NOT_AN_OBJECT.to_owned() };
    };
    match type_mismatch(type_, &value) {
        None => AnsweredSearch::Definition { type_, definition: definition.clone() },
        Some(mismatch) => AnsweredSearch::TypeMismatch { text: mismatch.to_owned() },
    }
}

/// The name answered, or the one an empty name gets.
#[must_use]
pub fn answered_name(answers: &Answers, type_: SearchIndexType) -> String {
    match answers.get("name").and_then(Json::as_str).map(js_trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => default_search_name(type_).to_owned(),
    }
}

/// The list of search indexes `index.list-search` read, under `searchIndexes`; `None` when it was not read, and when
/// what is there is not a list.
#[must_use]
pub fn answered_search_list(answers: &Answers) -> Option<SearchIndexList> {
    answers.get("searchIndexes").and_then(|list| serde_json::from_value(list.clone()).ok())
}

/// Feature: index.create-search — `db.movies.createSearchIndex("default", { … })`, or with `"vectorSearch"` before the
/// definition; a name already taken is refused when the list of search indexes can be read.
///
/// # Errors
///
/// When it is not started on a collection of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(subject) = subject_of(context, answers) else {
        return Err(Failure::new("index.create-search needs { connection, database, collection }."));
    };
    if subject.connection.saved.read_only {
        return Ok(refuse("index.create-search/read-only", text::read_only(&subject.connection.saved.name)));
    }
    if subject.view {
        return Ok(refuse("index.create-search/view", text::VIEW_NO_SEARCH_INDEXES));
    }
    if answers.get("definition").is_none() {
        let title = text::search_dialog::create_title(&subject.collection);
        let about = read_args(&subject, JsonDocument::new());
        return Ok(ask(search_dialog_question(&title, text::search_dialog::CREATE, None, about.as_object())));
    }
    let (type_, definition) = match answered_search(answers, None) {
        AnsweredSearch::Definition { type_, definition } => (type_, definition),
        AnsweredSearch::UnknownType { text } => return Ok(refuse("index.create-search/unknown-type", text)),
        AnsweredSearch::Invalid { text } => return Ok(refuse("index.create-search/invalid", text)),
        AnsweredSearch::NotAnObject { text } => return Ok(refuse("index.create-search/not-an-object", text)),
        AnsweredSearch::TypeMismatch { text } => return Ok(refuse("index.create-search/type-mismatch", text)),
    };
    let name = answered_name(answers, type_);
    if answers.get("searchIndexes").is_none() {
        let mut more = JsonDocument::new();
        more.insert("name".to_owned(), Json::from(name.as_str()));
        return Ok(need_read("searchIndexes", "index.list-search", read_args(&subject, more)));
    }
    if let Some(SearchIndexList::Indexes { indexes }) = answered_search_list(answers)
        && indexes.iter().any(|index| index.name == name)
    {
        return Ok(refuse("index.create-search/name-taken", text::search::name_taken(&name)));
    }
    let definition = Json::Object(definition);
    let args = match type_ {
        SearchIndexType::VectorSearch => vec![Json::from(name.as_str()), Json::from("vectorSearch"), definition],
        SearchIndexType::Search => vec![Json::from(name.as_str()), definition],
    };
    let request = subject_request(&subject, "createSearchIndex", args, RequestOn::Collection);
    Ok(run(Plan {
        title: text::search::create_plan(&name),
        steps: vec![Step::Engine(write_step(&subject, request, None))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Refresh { connection: Some(subject.connection.saved.id.clone()) },
            After::Notify {
                level: Level::Success,
                text: text::search::created(&name),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "index.create-search", plan };

#[cfg(test)]
mod tests {
    mod index_create_search {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, mongo_reply};
        use crate::index::search_checks::explained_search_error;
        use crate::index::testing::{context_on, mongo_requests, notices, plan_of, refusal_of, started, value};
        use crate::index::types::ServerError;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn context() -> Context {
            context_on(false, "index.create-search")
        }

        fn none() -> Json {
            json!({ "kind": "indexes", "indexes": [] })
        }

        fn vector() -> Json {
            json!({ "fields": [{ "type": "vector", "path": "embedding", "numDimensions": 1536, "similarity": "cosine" }] })
        }

        fn answered(type_: &str, definition: Json, list: Json, name: &str) -> Answers {
            let mut answers = started(json!({}), "movies");
            answers.insert("name".to_owned(), json!(name));
            answers.insert("type".to_owned(), json!(type_));
            answers.insert("definition".to_owned(), value(definition));
            answers.insert("searchIndexes".to_owned(), list);
            answers
        }

        fn error(message: &str) -> ServerError {
            ServerError { message: message.to_owned(), code: None, code_name: None }
        }

        #[test]
        fn names_an_empty_name_default_or_vector_index_for_a_vector_index() {
            let search =
                plan_of(plan(&context(), &answered("search", json!({ "mappings": { "dynamic": true } }), none(), "")));
            assert_match(
                &mongo_requests(&search)[0],
                &json!({
                    "collection": "movies",
                    "method": "createSearchIndex",
                    "arguments": ["default", { "mappings": { "dynamic": true } }],
                }),
            );
            assert_eq!(
                notices(&search),
                ["Created search index default: it is being built, and can be queried once its status is READY."]
            );
            let vectors = plan_of(plan(&context(), &answered("vectorSearch", vector(), none(), "")));
            assert_json(
                &to_json(mongo_requests(&vectors)[0])["arguments"],
                &json!(["vector_index", "vectorSearch", vector()]),
            );
            let mut unread = answered("search", json!({ "mappings": { "dynamic": true } }), none(), "");
            unread.shift_remove("searchIndexes");
            assert_json(
                &plan(&context(), &unread).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "searchIndexes",
                        "read": "index.list-search",
                        "args": { "connection": "c-local", "database": "shop", "collection": "movies", "name": "default" },
                    },
                }),
            );
        }

        #[test]
        fn refuses_a_name_already_taken_and_creates_nothing() {
            let taken =
                json!({ "kind": "indexes", "indexes": [{ "name": "default", "type": "search", "definition": {} }] });
            assert_eq!(
                refusal_of(plan(&context(), &answered("search", json!({ "mappings": { "dynamic": true } }), taken, ""))),
                (
                    "index.create-search/name-taken".to_owned(),
                    "A search index named default already exists: open it in the list to change its definition, or choose another name.".to_owned()
                )
            );
        }

        #[test]
        fn refuses_a_fields_list_for_a_search_index() {
            let (code, text) = refusal_of(plan(&context(), &answered("search", vector(), none(), "")));
            assert_eq!(code, "index.create-search/type-mismatch");
            assert!(text.starts_with("A search index is defined by its mappings, "));
        }

        #[test]
        fn shows_the_server_error_of_an_invalid_field_type_without_the_path_of_the_command() {
            let message = "\"userCommand.indexes[0].mappings.fields.title.type\" must be one of [string, number]";
            assert!(
                explained_search_error(&error(message)).starts_with("\"mappings.fields.title.type\" must be one of")
            );
            let typo = plan_of(plan(
                &context(),
                &answered("search", json!({ "mappings": { "fields": { "title": { "type": "strin" } } } }), none(), ""),
            ));
            assert_eq!(mongo_requests(&typo).len(), 1);
        }

        #[test]
        fn fails_on_a_server_without_search_with_the_help_that_says_what_it_lacks() {
            let recorded =
                mongo_reply(include_str!("../../../../test/fixtures/replies/mongodb-8.2-index-list-search-error.json"));
            let message = recorded["message"].as_str().unwrap();
            assert!(explained_search_error(&error(message)).starts_with(
                "Search indexes need MongoDB Atlas, an Atlas local deployment (atlas deployments setup --type local) or MongoDB Community 8.3 or later with mongot: this server has no search."
            ));
            let unsupported = json!({ "kind": "unsupported", "message": message });
            let shown = plan_of(plan(
                &context(),
                &answered("search", json!({ "mappings": { "dynamic": true } }), unsupported, ""),
            ));
            assert_eq!(mongo_requests(&shown).len(), 1);
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_refuses_what_the_dialog_would() {
            assert_eq!(
                refusal_of(plan(&context_on(true, "index.create-search"), &started(json!({}), "movies"))),
                ("index.create-search/read-only".to_owned(), "The connection Production is read-only.".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &started(json!({ "view": true }), "movies"))).0,
                "index.create-search/view"
            );
            assert_eq!(
                refusal_of(plan(&context(), &answered("text", json!({}), none(), ""))).1,
                "Unknown search index type text: it is search or vectorSearch."
            );
            let mut invalid = answered("search", json!({}), none(), "");
            invalid.insert("definition".to_owned(), json!({ "kind": "invalid", "message": "Unexpected token" }));
            assert_eq!(
                refusal_of(plan(&context(), &invalid)),
                ("index.create-search/invalid".to_owned(), "Definition: Unexpected token".to_owned())
            );
            assert_eq!(
                refusal_of(plan(&context(), &answered("search", json!([1]), none(), ""))).0,
                "index.create-search/not-an-object"
            );
        }
    }
}
