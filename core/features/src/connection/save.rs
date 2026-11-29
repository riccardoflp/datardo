//! Ported from `src/features/connection/save.ts`
//! Feature: connection.save — saves a new connection, or the changes to one, with its secrets, its TLS settings, its
//! SSH tunnel and its redis-oplog link.

use super::add::FORM_PAGE;
use super::allow_changes::allow_changes_danger;
use super::disconnect::{disconnect_step, has_client};
use super::read_form::connection_from_form;
use super::text::plan_text;
use super::types::{app_step, arguments_of, connection_by_id, connections_of, form_from_json, no_file_missing};
use datardo_shared::connection::{ConnectionDraft, ConnectionView, SecretChange};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Failure, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo,
    refuse, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::tabs::{Tab, TabShows};
use datardo_shared::target::Target;
use serde_json::json;

/// A whole number in base 36, as `Number.prototype.toString(36)` writes it.
fn base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut written = Vec::new();
    loop {
        written.push(DIGITS[usize::try_from(value % 36).unwrap_or(0)]);
        value /= 36;
        if value == 0 {
            break;
        }
    }
    written.reverse();
    String::from_utf8(written).unwrap_or_default()
}

/// A new id that no saved connection has, from the time: `c-<time in base 36>`, then `-2`, `-3`…
#[must_use]
pub fn new_connection_id(now: f64, taken: &[&str]) -> ConnectionId {
    let whole = now.floor().max(0.0);
    // The time is a whole number from 0; past the range of u64 it is kept at its largest value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let base = format!("c-{}", base36(whole as u64));
    let mut id = base.clone();
    let mut suffix = 2;
    while taken.contains(&id.as_str()) {
        id = format!("{base}-{suffix}");
        suffix += 1;
    }
    ConnectionId::from(id)
}

fn changes(secret: &SecretChange, saved: bool) -> bool {
    matches!(secret, SecretChange::Replace { .. }) || (matches!(secret, SecretChange::Drop) && saved)
}

/// Whether saving the draft changes what reaches the server: then a connected connection is disconnected first.
#[must_use]
pub fn changes_the_reach(saved: &ConnectionView, draft: &ConnectionDraft) -> bool {
    let secrets = &saved.secrets;
    let option_changed = draft
        .secret_options
        .iter()
        .any(|(name, change)| changes(change, secrets.secret_options.iter().any(|each| each == name)));
    saved.address.as_deref() != Some(draft.address.as_str())
        || changes(&draft.password, secrets.password)
        || option_changed
        || changes(&draft.key_password, secrets.key_password)
        || changes(&draft.ssh_password, secrets.ssh_password)
        || changes(&draft.passphrase, secrets.passphrase)
        || to_json(&saved.saved.tls) != to_json(&draft.tls)
        || to_json(&saved.saved.ssh) != to_json(&draft.ssh)
}

/// The open tab of the form that was saved: of the connection it edits, or of a new connection of its engine.
#[must_use]
pub fn form_tab<'a>(state: &'a AppState, editing: Option<&ConnectionId>, engine: EngineName) -> Option<&'a Tab> {
    state.tabs.tabs.iter().find(|tab| match &tab.shows {
        TabShows::App { page, edits, engine: shown, .. } if page == FORM_PAGE => match editing {
            None => edits.is_none() && *shown == Some(engine),
            Some(editing) => edits.as_ref() == Some(editing),
        },
        _ => false,
    })
}

fn after_saving(id: &ConnectionId, name: &str, tab: Option<&Tab>, then_connect: bool) -> Vec<After> {
    let mut after = Vec::new();
    if let Some(tab) = tab {
        after.push(After::Start {
            feature: FeatureId::from("tab.close"),
            target: Target::App,
            args: Some(json!({ "tab": tab.id })),
        });
    }
    after.push(After::Notify {
        level: Level::Success,
        text: plan_text::saved(name),
        actions: None,
        details: None,
        element: None,
    });
    if then_connect {
        let target = Target::Connection { connection: id.clone() };
        after.push(After::Start {
            feature: FeatureId::from("nav.switch-connection"),
            target: target.clone(),
            args: Some(json!({ "connection": id })),
        });
        after.push(After::Start { feature: FeatureId::from("connection.connect"), target, args: None });
    }
    after
}

/// The step that makes the first connection saved the current one (`nav.empty`).
fn made_current(id: &ConnectionId, name: &str) -> AppStep {
    app_step("nav.make-current", json!({ "connection": id }), plan_text::make_current(name))
}

/// Feature: connection.save — `args` is `{ form, connection, connect }`: the fields of the form, the saved connection
/// it edits (null for a new one), and whether it is **Save and connect**. The plan is `save the connection <name>`,
/// after `disconnect <name>` when a connected connection changes what reaches the server. Turning **Read-only** off
/// asks the confirmation of `connection.allow-changes`.
///
/// # Errors
///
/// The arguments have no form, or the connection edited is no longer saved.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    let form_json = args.get("form").cloned().unwrap_or(Json::Null);
    let Some(form) = form_from_json(&form_json) else {
        return Err(Failure::new("connection.save needs the fields of the form."));
    };
    let editing = args.get("connection").and_then(Json::as_str).map(ConnectionId::from);
    let saved = editing.as_ref().and_then(|editing| connection_by_id(context, editing));
    if let (Some(editing), None) = (&editing, saved) {
        return Err(Failure::new(format!("The connection {editing} is no longer saved.")));
    }
    let draft = match connection_from_form(&form, saved, &no_file_missing()) {
        Err(refusal) => return Ok(refuse(&refusal.code, refusal.message)),
        Ok(draft) => draft,
    };
    let connections = connections_of(&context.state);
    let id = saved.map_or_else(
        || {
            let taken: Vec<&str> = connections.saved.iter().map(|each| each.saved.id.as_str()).collect();
            new_connection_id(context.now, &taken)
        },
        |saved| saved.saved.id.clone(),
    );
    let disconnecting = saved
        .filter(|saved| has_client(connection_state(connections, &saved.saved.id)) && changes_the_reach(saved, &draft));
    let mut steps: Vec<Step> = Vec::new();
    if let Some(saved) = disconnecting {
        steps.push(Step::App(disconnect_step(saved)));
    }
    steps.push(Step::App(app_step(
        "connection.write",
        json!({ "connection": id, "isNew": saved.is_none(), "form": form_json }),
        plan_text::save_connection(&draft.name),
    )));
    if connections.saved.is_empty() {
        steps.push(Step::App(made_current(&id, &draft.name)));
    }
    let allowing = saved.filter(|saved| saved.saved.read_only && !draft.read_only);
    let tab = form_tab(&context.state, editing.as_ref(), form.engine);
    Ok(run(Plan {
        title: allowing.map_or_else(
            || plan_text::save_connection(&draft.name),
            |saved| plan_text::allow_changes_question(&saved.saved.name),
        ),
        steps,
        danger: allowing.map_or(NO_DANGER, allow_changes_danger),
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_SAVE.to_owned() },
        publishes: false,
        after: after_saving(&id, &draft.name, tab, args.get("connect") == Some(&Json::Bool(true))),
    }))
}

/// Feature: connection.save.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.save", plan };

#[cfg(test)]
mod connection_save {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_json, assert_match, decided, form_json, form_of, from_json, merged,
        mongo_connection, state_of, state_with, steps_of,
    };

    fn saving(args: Json, state: AppState) -> Json {
        decided(plan(&app_context("connection.save", state), &answers(json!({ "args": args }))))
    }

    fn local_state() -> AppState {
        state_of(&[mongo_connection(&json!({}))])
    }

    #[test]
    fn saves_a_new_connection_with_a_new_id_and_its_name_and_says_so() {
        let form = form_of("mongodb", &json!({ "connectionString": "mongodb://ada@db9:27017/app" }));
        let saved = saving(json!({ "form": form_json(&form), "connection": null }), local_state());
        assert_eq!(steps_of(&saved), ["save the connection db9:27017"]);
        assert_match(
            &saved["plan"]["steps"][0],
            &json!({ "kind": "app", "action": "connection.write", "args": { "connection": "c-mi3etw5c", "isNew": true } }),
        );
        assert_json(&saved["plan"]["danger"], &json!({ "kind": "none" }));
        assert_json(&saved["plan"]["undo"], &json!({ "cannot": "The previous settings and secrets are not kept." }));
        assert_json(
            &saved["plan"]["after"],
            &json!([{ "kind": "notify", "level": "success", "text": "Connection db9:27017 saved" }]),
        );
    }

    #[test]
    fn names_a_connection_with_an_empty_name_after_its_hosts_whatever_the_password_holds() {
        for (engine, connection_string, name) in [
            ("mongodb", "mongodb://u:pa/ss@h:27017", "h:27017"),
            ("redis", "redis://:p@ss@cache:6379", "cache:6379"),
            ("mongodb", "mongodb://u:p@h:port", "MongoDB"),
        ] {
            let form =
                form_of(engine, &json!({ "connectionString": connection_string, "redisMode": "connection-string" }));
            let saved = saving(json!({ "form": form_json(&form), "connection": null }), local_state());
            assert_eq!(steps_of(&saved), [format!("save the connection {name}")]);
            let said = format!("{} {}", saved["plan"]["title"], saved["plan"]["after"]);
            assert!(!said.contains("pa/ss") && !said.contains("p@ss") && !said.contains("h:port"), "{said}");
        }
    }

    #[test]
    fn keeps_beside_the_connection_the_hosts_of_connection_string_secrets_and_none_when_it_has_none_to_show() {
        let read = |connection_string: &str| {
            let form = form_of("mongodb", &json!({ "connectionString": connection_string }));
            connection_from_form(&form, None, &no_file_missing()).map(|draft| draft.hosts)
        };
        assert_eq!(read("mongodb://u:pa/ss@h:27017"), Ok("h:27017".to_owned()));
        assert_eq!(read("mongodb://ada:p@ss@db1:27017,db2:27017/app"), Ok("db1:27017,db2:27017".to_owned()));
        assert_eq!(read("mongodb://u:p@h:port"), Ok(String::new()));
    }

    #[test]
    fn gives_a_new_id_that_no_other_connection_has() {
        assert_eq!(new_connection_id(1_763_400_000_000.0, &[]).as_str(), "c-mi3etw5c");
        assert_eq!(new_connection_id(1_763_400_000_000.0, &["c-mi3etw5c", "c-mi3etw5c-2"]).as_str(), "c-mi3etw5c-3");
    }

    #[test]
    fn leaves_a_connected_connection_connected_when_only_its_name_changes() {
        let local = mongo_connection(&json!({}));
        let form = form_of("mongodb", &json!({ "name": "Renamed", "connectionString": "mongodb://ada@db1:27017/app" }));
        let state = state_with(std::slice::from_ref(&local), &[("c-local", "connected")], true);
        let saved = saving(json!({ "form": form_json(&form), "connection": "c-local" }), state);
        assert_eq!(steps_of(&saved), ["save the connection Renamed"]);
    }

    #[test]
    fn disconnects_a_connected_connection_first_when_another_host_is_saved() {
        let local = mongo_connection(&json!({}));
        let form = form_of("mongodb", &json!({ "name": "Local", "connectionString": "mongodb://ada@db2:27017/app" }));
        let state = state_with(std::slice::from_ref(&local), &[("c-local", "connected")], true);
        let saved = saving(json!({ "form": form_json(&form), "connection": "c-local" }), state);
        assert_eq!(steps_of(&saved), ["disconnect Local", "save the connection Local"]);
    }

    #[test]
    fn asks_the_confirmation_of_allow_changes_when_read_only_is_turned_off() {
        let read_only = mongo_connection(&json!({ "readOnly": true }));
        let form = form_json(&form_of(
            "mongodb",
            &json!({ "name": "Local", "connectionString": "mongodb://ada@db1:27017/app" }),
        ));
        let saved =
            saving(json!({ "form": form, "connection": "c-local" }), state_of(std::slice::from_ref(&read_only)));
        assert_eq!(saved["plan"]["title"], "Allow changes through Local?");
        assert_json(
            &saved["plan"]["danger"],
            &json!({
                "kind": "confirm",
                "text": "Documents, indexes, collections and databases can then be modified from Datardo.",
                "button": "Allow changes",
            }),
        );
        let still = saving(
            json!({ "form": merged(form, &json!({ "readOnly": true })), "connection": "c-local" }),
            state_of(std::slice::from_ref(&read_only)),
        );
        assert_json(&still["plan"]["danger"], &json!({ "kind": "none" }));
    }

    #[test]
    fn with_save_and_connect_makes_it_current_and_connects_it_after_saving() {
        let form = form_of("mongodb", &json!({ "name": "Local", "connectionString": "mongodb://ada@db1:27017/app" }));
        let saved =
            saving(json!({ "form": form_json(&form), "connection": "c-local", "connect": true }), local_state());
        let after = saved["plan"]["after"].as_array().cloned().unwrap_or_default();
        assert_json(
            &after.get(1..).unwrap_or(&[]),
            &json!([
                {
                    "kind": "start",
                    "feature": "nav.switch-connection",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": { "connection": "c-local" },
                },
                { "kind": "start", "feature": "connection.connect", "target": { "kind": "connection", "connection": "c-local" } },
            ]),
        );
    }

    #[test]
    fn refuses_what_the_form_refuses_with_the_code_of_connection_read_form() {
        let form = form_of("mongodb", &json!({ "connectionString": "localhost:27017" }));
        assert_json(
            &saving(json!({ "form": form_json(&form), "connection": null }), local_state()),
            &json!({
                "kind": "refuse",
                "code": "connection.read-form/connection-string",
                "message": "The connection string must start with mongodb:// or mongodb+srv://",
            }),
        );
    }

    #[test]
    fn makes_the_first_connection_saved_the_current_one_and_closes_the_form_tab_after_saving() {
        let form = form_of("mongodb", &json!({ "name": "First", "connectionString": "mongodb://db9:27017" }));
        let mut state = state_of(&[]);
        let form_tab: Tab = from_json(json!({
            "id": "t3",
            "shows": { "kind": "app", "page": "connection-form", "engine": "mongodb" },
            "lastActive": 0,
            "loaded": true,
        }));
        state.tabs.active = Some(form_tab.id.clone());
        state.tabs.tabs = vec![form_tab];
        let saved = saving(json!({ "form": form_json(&form), "connection": null }), state);
        assert_eq!(steps_of(&saved), ["save the connection First", "make First the current connection"]);
        assert_json(
            &saved["plan"]["after"][0],
            &json!({ "kind": "start", "feature": "tab.close", "target": { "kind": "app" }, "args": { "tab": "t3" } }),
        );
    }
}
