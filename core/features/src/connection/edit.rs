//! Ported from `src/features/connection/edit.ts`
//! Feature: connection.edit — opens the connection form of a saved connection, to change anything about it.

use super::add::{FormOpened, form_shows};
use super::text::plan_text;
use super::types::{connection_by_id, connections_of, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, ask};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::locale_compare;
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::target::Target;
use serde_json::json;

const NOTHING_TO_UNDO: &str = "Nothing to undo: closing the form saves nothing.";

/// The saved connections by folder, then by name: the list **Which connection?** offers.
#[must_use]
pub fn by_folder(saved: &[ConnectionView]) -> Vec<&ConnectionView> {
    let mut sorted: Vec<&ConnectionView> = saved.iter().collect();
    sorted.sort_by(|a, b| {
        locale_compare(a.saved.folder.as_deref().unwrap_or(""), b.saved.folder.as_deref().unwrap_or(""))
            .then_with(|| locale_compare(&a.saved.name, &b.saved.name))
            .then_with(|| locale_compare(a.saved.id.as_str(), b.saved.id.as_str()))
    });
    sorted
}

fn which_connection(saved: &[ConnectionView]) -> Outcome {
    ask(Question {
        title: plan_text::EDIT_TITLE.to_owned(),
        text: None,
        button: plan_text::OPEN.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "connection".to_owned(),
            label: plan_text::WHICH_CONNECTION.to_owned(),
            choices: by_folder(saved)
                .into_iter()
                .map(|each| Choice {
                    value: each.saved.id.as_str().to_owned(),
                    label: each.saved.name.clone(),
                    description: each.saved.folder.clone(),
                    color: None,
                    element: None,
                })
                .collect(),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    })
}

fn chosen<'a>(context: &'a Context, answers: &Answers) -> Option<&'a ConnectionView> {
    if let Some(from_target) = target_connection(context) {
        return Some(from_target);
    }
    let picked = match answers.get("connection").and_then(Json::as_str) {
        Some(picked) => Some(ConnectionId::from(picked)),
        None => context.state.nav.current.clone(),
    };
    picked.and_then(|picked| connection_by_id(context, &picked))
}

/// Feature: connection.edit — opens the form of the connection; from Go to with no current connection, asks which.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = chosen(context, answers) else {
        let saved = &connections_of(&context.state).saved;
        return Ok(if saved.is_empty() || answers.contains_key("connection") {
            nothing_to_do(plan_text::EDIT_TITLE, NOTHING_TO_UNDO)
        } else {
            which_connection(saved)
        });
    };
    let mut outcome = plan_that_cannot_undo(plan_text::EDIT_TITLE, Vec::new(), NO_DANGER, NOTHING_TO_UNDO);
    if let Outcome::Run { plan } = &mut outcome {
        plan.after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target: Target::App,
            args: Some(json!({ "shows": form_shows(&FormOpened::Edits(connection.saved.id.clone())) })),
        });
    }
    Ok(outcome)
}

/// Feature: connection.edit.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.edit", plan };

#[cfg(test)]
mod connection_edit {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_match, context_of, decided, mongo_connection, on, redis_connection, state_of,
    };
    use serde_json::json;

    #[test]
    fn opens_the_form_of_the_connection_it_was_started_on() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.edit", state_of(std::slice::from_ref(&local)), on(&local));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "run",
                "plan": {
                    "steps": [],
                    "after": [{
                        "kind": "start",
                        "feature": "tab.open",
                        "args": { "shows": { "kind": "app", "page": "connection-form", "edits": "c-local" } },
                    }],
                },
            }),
        );
    }

    #[test]
    fn from_go_to_with_no_current_connection_asks_which_by_folder() {
        let local = mongo_connection(&json!({}));
        let cache = redis_connection(&json!({ "folder": "Work" }));
        let context = app_context("connection.edit", state_of(&[cache, local]));
        assert_match(
            &decided(plan(&context, &answers(json!({})))),
            &json!({
                "kind": "ask",
                "question": {
                    "fields": [{
                        "key": "connection",
                        "choices": [
                            { "value": "c-local", "label": "Local" },
                            { "value": "c-cache", "label": "Cache local", "description": "Work" },
                        ],
                    }],
                },
            }),
        );
        assert_match(
            &decided(plan(&context, &answers(json!({ "connection": "c-cache" })))),
            &json!({ "plan": { "after": [{ "args": { "shows": { "edits": "c-cache" } } }] } }),
        );
    }
}
