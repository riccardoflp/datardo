//! Ported from `src/features/search/model/page.ts`
//! What a Search documents tab keeps and is told (`search.show`): its input kept with the tab as one choice, `search`,
//! in the text of JSON, and read back made valid; the search of the tab as the app's state holds it; and what an ask
//! of the main process does to the input (a scope from a node of the tree, or a whole input to search with, from the
//! tool `open_search`).

use super::super::types::{CollectionScan, READ_LIMITS, SearchInput, SearchMode, SearchRun, first_input};
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::Record;
use datardo_shared::state::search::SearchTabState;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The name of the tab's choice that keeps the input.
pub const INPUT_CHOICE: &str = "search";

fn texts(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|names| names.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// An input from what was kept or asked, each part that is missing or not valid as it starts.
#[must_use]
pub fn input_of(value: &Json) -> SearchInput {
    let Some(value) = value.as_object() else {
        return first_input();
    };
    let database = value.get("database").and_then(Json::as_str).map(str::to_owned);
    let ticked = texts(value.get("collections"));
    let read = value.get("read").and_then(Json::as_f64);
    SearchInput {
        text: value.get("text").and_then(Json::as_str).unwrap_or_default().to_owned(),
        mode: if value.get("mode").and_then(Json::as_str) == Some("regex") {
            SearchMode::Regex
        } else {
            SearchMode::Contains
        },
        collections: if database.is_none() { Vec::new() } else { ticked },
        database,
        match_case: value.get("matchCase") == Some(&Json::Bool(true)),
        field_names: value.get("fieldNames") == Some(&Json::Bool(true)),
        views: value.get("views") == Some(&Json::Bool(true)),
        read: READ_LIMITS.into_iter().find(|limit| Some(f64::from(*limit)) == read).unwrap_or(0),
    }
}

/// The input as JSON, for the arguments of a feature.
#[must_use]
pub fn input_json(input: &SearchInput) -> Json {
    let mut fields = JsonObject::new();
    fields.insert("text".to_owned(), json!(input.text));
    fields.insert("mode".to_owned(), json!(input.mode.as_str()));
    if let Some(database) = &input.database {
        fields.insert("database".to_owned(), json!(database));
    }
    fields.insert("collections".to_owned(), json!(input.collections));
    fields.insert("matchCase".to_owned(), json!(input.match_case));
    fields.insert("fieldNames".to_owned(), json!(input.field_names));
    fields.insert("views".to_owned(), json!(input.views));
    fields.insert("read".to_owned(), json!(input.read));
    Json::Object(fields)
}

/// The input a tab kept in its choices; the first input when it kept none.
#[must_use]
pub fn kept_input(choices: Option<&Record<String>>) -> SearchInput {
    let Some(kept) = choices.and_then(|choices| choices.get(INPUT_CHOICE)) else {
        return first_input();
    };
    // A choice that is not JSON was not written by this page: the page starts as it does the first time.
    serde_json::from_str::<Json>(kept).map_or_else(|_| first_input(), |value| input_of(&value))
}

/// The choices that keep an input with the tab.
#[must_use]
pub fn input_choices(input: &SearchInput) -> Record<String> {
    Record::new().with(INPUT_CHOICE, json_text(&input_json(input)))
}

/// The search of a tab, whole, as the app's state holds it; none before the first **Search**, or when what the state
/// holds is not a search (the TypeScript casts it).
#[must_use]
pub fn run_of_tab(tab: Option<&SearchTabState>) -> Option<SearchRun> {
    let tab = tab?;
    let Some(Json::Object(head)) = &tab.run else {
        return None;
    };
    let mut run: SearchRun = serde_json::from_value(Json::Object(head.clone())).ok()?;
    run.scans = tab.scans.iter().filter_map(|scan| serde_json::from_value(scan.clone()).ok()).collect();
    Some(run)
}

/// The head of a search as the app's state keeps it: everything but its collections.
#[must_use]
pub fn head_of(run: &SearchRun) -> Json {
    let mut head = serde_json::to_value(run).unwrap_or(Json::Null);
    if let Some(fields) = head.as_object_mut() {
        fields.shift_remove("scans");
    }
    head
}

/// A collection's scan as the app's state keeps it.
#[must_use]
pub fn scan_json(scan: &CollectionScan) -> Json {
    serde_json::to_value(scan).unwrap_or(Json::Null)
}

/// What an ask of the main process does: the input after it, and whether the page searches at once.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct AskedInput {
    /// The input after the ask.
    pub input: SearchInput,
    /// Whether the page searches at once.
    pub start: bool,
}

/// The input after an ask: `{ scope: { database, collections } }` sets **In** and the collections ticked, leaving the
/// rest; `{ input }` replaces the whole input and searches.
#[must_use]
pub fn input_after_ask(input: &SearchInput, ask: &Json) -> AskedInput {
    let Some(ask) = ask.as_object() else {
        return AskedInput { input: input.clone(), start: false };
    };
    if let Some(scope) = ask.get("scope").and_then(Json::as_object)
        && let Some(database) = scope.get("database").and_then(Json::as_str)
    {
        let collections = texts(scope.get("collections"));
        return AskedInput {
            input: SearchInput { database: Some(database.to_owned()), collections, ..input.clone() },
            start: false,
        };
    }
    match ask.get("input") {
        Some(asked @ Json::Object(_)) => AskedInput { input: input_of(asked), start: true },
        _ => AskedInput { input: input.clone(), start: false },
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::types::{CollectionState, RunState, SearchCollection};
    use super::*;

    fn mario() -> SearchInput {
        SearchInput {
            text: "mario".to_owned(),
            database: Some("shop".to_owned()),
            collections: vec!["orders".to_owned()],
            read: 1000,
            ..first_input()
        }
    }

    mod search_show {
        use super::*;

        #[test]
        fn keeps_the_input_of_the_page_with_the_tab_as_one_choice_and_reads_it_back_made_valid() {
            let choices = input_choices(&mario());
            assert_eq!(choices.keys().collect::<Vec<_>>(), ["search"]);
            assert_eq!(kept_input(Some(&choices)), mario());
            assert_eq!(kept_input(None), first_input());
            assert_eq!(kept_input(Some(&Record::new().with("search", "not json".to_owned()))), first_input());
            assert_eq!(
                input_of(&json!({ "text": "x", "read": 7, "mode": "other", "collections": ["a"] })),
                SearchInput { text: "x".to_owned(), ..first_input() }
            );
        }

        #[test]
        fn sets_the_scope_from_a_node_of_the_tree_without_searching_an_input_from_open_search_searches() {
            assert_eq!(
                input_after_ask(&first_input(), &json!({ "scope": { "database": "shop", "collections": ["orders"] } })),
                AskedInput {
                    input: SearchInput {
                        database: Some("shop".to_owned()),
                        collections: vec!["orders".to_owned()],
                        ..first_input()
                    },
                    start: false,
                }
            );
            let scoped = input_after_ask(&mario(), &json!({ "scope": { "database": "crm", "collections": [] } })).input;
            assert_eq!(
                (scoped.text.as_str(), scoped.database.as_deref(), scoped.collections.len()),
                ("mario", Some("crm"), 0)
            );
            assert_eq!(
                input_after_ask(&first_input(), &json!({ "input": input_json(&mario()) })),
                AskedInput { input: mario(), start: true }
            );
            assert_eq!(input_after_ask(&mario(), &Json::Null), AskedInput { input: mario(), start: false });
        }

        #[test]
        fn keeps_the_search_of_a_tab_in_the_app_state_a_collection_apart() {
            let run = SearchRun {
                id: 1.0,
                text: "mario".to_owned(),
                every_database: false,
                state: RunState::Searching,
                scans: vec![CollectionScan {
                    collection: SearchCollection {
                        database: "shop".to_owned(),
                        collection: "orders".to_owned(),
                        view: false,
                        estimate: None,
                    },
                    state: CollectionState::Waiting,
                    read: 0.0,
                    found: 0.0,
                    results: Vec::new(),
                    ids: Vec::new(),
                }],
                excluded: None,
                started_at: 1000.0,
                ended_at: None,
                error: None,
            };
            let head = head_of(&run);
            assert_eq!(
                head,
                json!({ "id": 1, "text": "mario", "everyDatabase": false, "state": "searching", "startedAt": 1000 })
            );
            let tab = SearchTabState { run: Some(head), scans: run.scans.iter().map(scan_json).collect(), ask: None };
            assert_eq!(run_of_tab(Some(&tab)), Some(run));
            assert_eq!(run_of_tab(None), None);
        }
    }
}
