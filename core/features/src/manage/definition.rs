//! Ported from `src/features/manage/definition.ts`
//! Feature: manage.definition
//!
//! The Definition section of a view's tab: the source and the pipeline of the view in an editor, in mongosh syntax,
//! where they are changed and saved (`manage.edit-view`). The window draws it (`src/features/manage/definition.ts`);
//! `plan` is what **Edit view definition…** starts: the view's tab opens on this section.

use super::text;
use super::types::{KnownPlace, ManagePlace, connection_target, known_place, namespace_of, pick_collection, place_of};
use crate::nav::types::app_plan;
use datardo_shared::feature::{After, Answers, Context, Decided, Failure, OperationFeature, Outcome, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use serde_json::json;

/// The section's name, as `tab.open` and `tab.activate` take it.
pub const DEFINITION_SECTION: &str = "definition";

/// The message under the editor when MongoDB refused a save: *Not applied: …*.
#[must_use]
pub fn not_applied(message: &str) -> String {
    text::definition::not_applied(message)
}

/// The After that opens a collection's tab on one of its sections.
#[must_use]
pub fn open_section(place: &KnownPlace, section: &str, view: bool) -> After {
    let mut shows = json!({
        "kind": "collection",
        "connection": place.connection.saved.id,
        "database": place.database,
        "collection": place.collection,
    });
    if view && let Some(shows) = shows.as_object_mut() {
        shows.insert("view".to_owned(), Json::Bool(true));
    }
    After::Start {
        feature: FeatureId::from("tab.open"),
        target: connection_target(place),
        args: Some(json!({ "shows": shows, "section": section })),
    }
}

/// The place without its collection when the collection is known to be of the other kind (a collection where a view is
/// edited, or the reverse), so that one of the right kind is picked.
#[must_use]
pub fn other_kind(place: ManagePlace, other: bool) -> ManagePlace {
    if place.view != Some(other) {
        return place;
    }
    ManagePlace { collection: None, view: None, tab: None, ..place }
}

/// Feature: manage.definition — **Edit view definition…**: the view's tab opens on its Definition section.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.definition needs a connection."));
    };
    let on_view = other_kind(started, false);
    if let Some(picking) = pick_collection(&on_view, answers, text::section::PICK_VIEW, &["view"]) {
        return Ok(picking);
    }
    let place = known_place(on_view)?;
    let title = text::section::definition_title(&namespace_of(&place.database, &place.collection));
    Ok(run(app_plan(&title, vec![], vec![open_section(&place, DEFINITION_SECTION, true)])))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.definition", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_match, decided, plan_of, question_of};
    use crate::manage::testing::{collection_tab, manage_context, started};
    use datardo_shared::target::Target;

    mod manage_definition {
        use super::*;

        #[test]
        fn opens_the_view_tab_on_its_definition_section() {
            let context = manage_context("manage.definition", vec![], None);
            let opened = plan_of(&decided(plan(
                &context,
                &started(json!({ "database": "shop", "collection": "recent" }), json!({})),
            )));
            assert_eq!(
                opened["after"],
                json!([
                    {
                        "kind": "start",
                        "feature": "tab.open",
                        "target": { "kind": "connection", "connection": "c-local" },
                        "args": {
                            "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "recent", "view": true },
                            "section": "definition",
                        },
                    },
                ])
            );
        }

        #[test]
        fn from_go_to_on_a_collection_tab_asks_to_pick_a_view_a_collection_has_no_definition_section() {
            let context =
                manage_context("manage.definition", vec![collection_tab(1, "orders", false)], Some(Target::App));
            let read = decided(plan(&context, &Answers::new()));
            assert_match(
                &read,
                &json!({ "kind": "read", "need": { "key": "collections", "read": "tree.list-collections" } }),
            );
            let collections = json!({
                "buckets": [],
                "entries": [
                    { "name": "orders", "kind": "collection", "system": false },
                    { "name": "recent", "kind": "view", "system": false },
                ],
            });
            let mut answers = Answers::new();
            answers.insert("collections".to_owned(), collections);
            let pick = question_of(&decided(plan(&context, &answers)));
            assert_match(&pick["fields"][0], &json!({ "key": "collection", "choices": [{ "value": "recent" }] }));
        }
    }
}
