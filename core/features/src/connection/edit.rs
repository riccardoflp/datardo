//! Ported from `src/features/connection/edit.ts`
//! Feature: connection.edit — opens the connection form of a saved connection, to change anything about it.

use super::add::{FormOpened, empty_ssh, empty_tls, form_shows, new_form};
use super::redis_string::redis_from_string;
use super::text::plan_text;
use super::types::{connection_by_id, connections_of, nothing_to_do, plan_that_cannot_undo, target_connection};
use datardo_shared::js::locale_compare;
use datardo_shared::connection::{ConnectionForm, ConnectionView, FormOplog, FormSsh, FormTls, RedisMode};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, ask};
use datardo_shared::ids::{ConnectionId, FeatureId};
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

/// The form of a saved connection, with its saved values and every secret field empty.
#[must_use]
pub fn saved_form(saved: &ConnectionView) -> ConnectionForm {
    let settings = &saved.saved;
    let address = saved.address.clone().unwrap_or_default();
    let mut form = ConnectionForm {
        name: settings.name.clone(),
        connection_string: address.clone(),
        color: settings.color.clone(),
        read_only: settings.read_only,
        queries_folder: settings.queries_folder.clone().unwrap_or_default(),
        tls: settings.tls.as_ref().map_or_else(empty_tls, |tls| FormTls {
            on: true,
            ca_file: tls.ca_file.clone().unwrap_or_default(),
            certificate_key_file: tls.certificate_key_file.clone().unwrap_or_default(),
            allow_invalid_certificates: tls.allow_invalid_certificates == Some(true),
            allow_invalid_hostnames: tls.allow_invalid_hostnames == Some(true),
            ..empty_tls()
        }),
        ssh: settings.ssh.as_ref().map_or_else(empty_ssh, |ssh| FormSsh {
            on: true,
            host: ssh.host.clone(),
            port: ssh.port.to_string(),
            username: ssh.username.clone(),
            authentication: ssh.authentication,
            private_key_file: ssh.private_key_file.clone().unwrap_or_default(),
            ..empty_ssh()
        }),
        oplog: FormOplog {
            on: settings.publishes_to.is_some(),
            connection: settings.publishes_to.as_ref().map_or_else(String::new, |id| id.as_str().to_owned()),
            settings: settings.oplog.clone(),
        },
        ..new_form(settings.engine, settings.folder.as_deref().unwrap_or(""))
    };
    if settings.engine == EngineName::Redis {
        match redis_from_string(&address) {
            Err(_) => form.redis_mode = RedisMode::ConnectionString,
            Ok(read) => {
                form.host = read.host;
                form.port = read.port.to_string();
                form.username = read.username;
                form.database = read.database.to_string();
            }
        }
    }
    form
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
