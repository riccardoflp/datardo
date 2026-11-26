//! Ported from `src/features/server/kill-client.ts`
//! Feature: server.kill-client
//!
//! Closes the connection of one client of the server: one step, `CLIENT KILL ID 42`, with the `id` as `CLIENT LIST`
//! gave it, after a confirmation that says who the client is and what closing it does. It cannot be undone. Built as
//! Mongoster's kill of a server operation (`src/monitor.ts › killOp`). It is not offered to an AI assistant.

use super::text;
use super::types::{
    ServerControl, StartOn, args_of, connection_target, number_of_reply, server_command, start_control, text_arg,
    time_text,
};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, RedisReply};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, EngineStep, Failure, Level, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// What the confirmation says of the client: the fields of its row the page passes with **Disconnect…**.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ClientToKill {
    /// Its id.
    pub id: String,
    /// Its address.
    pub address: Option<String>,
    /// Its name.
    pub name: Option<String>,
    /// Its user.
    pub user: Option<String>,
    /// How long it has been idle.
    pub idle_seconds: Option<f64>,
    /// Its last command.
    pub command: Option<String>,
    /// Its flags.
    pub flags: Option<String>,
}

/// The client of `args.client`, when it has an id.
#[must_use]
pub fn client_of_args(args: Option<&Json>) -> Option<ClientToKill> {
    let client = args_of(args).and_then(|args| args.get("client"));
    let id = text_arg(client, "id");
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let field = |name: &str| Some(text_arg(client, name)).filter(|value| !value.is_empty());
    Some(ClientToKill {
        address: field("address"),
        name: field("name"),
        user: field("user"),
        command: field("command"),
        flags: field("flags"),
        idle_seconds: args_of(client).and_then(|client| client.get("idleSeconds")).and_then(Json::as_f64),
        id,
    })
}

/// The client in one line: *10.0.0.7:52144 · orders-api · user app · idle 3 s · last command blpop*.
#[must_use]
pub fn client_line(client: &ClientToKill) -> String {
    [
        client.address.clone(),
        client.name.clone(),
        client.user.as_deref().map(text::kill::user),
        client.idle_seconds.map(|idle| text::kill::idle(&time_text(idle))),
        client.command.as_deref().map(text::kill::last_command),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The text of the confirmation, one paragraph per line, with the sentence of a replica or of the master.
#[must_use]
pub fn kill_text(client: &ClientToKill) -> String {
    let flags = client.flags.as_deref().unwrap_or_default();
    let mut lines = vec![client_line(client), text::kill::CLOSED.to_owned()];
    if flags.contains('S') {
        lines.push(text::kill::REPLICA.to_owned());
    }
    if flags.contains('M') {
        lines.push(text::kill::MASTER.to_owned());
    }
    lines.join("\n")
}

/// Why **Disconnect…** of a client is disabled, or `None` when it is enabled.
#[must_use]
pub fn disconnect_disabled(connection: &ConnectionView, own: bool) -> Option<String> {
    if connection.saved.read_only {
        return Some(crate::runner::text::read_only(&connection.saved.name));
    }
    own.then(|| text::kill::OWN_CONNECTION.to_owned())
}

/// **Disconnect…** of a client, at a place of the page, with the client's row as its arguments: `row` is the client
/// as JSON, whose `own` is left out of the arguments.
#[must_use]
pub fn disconnect_control(connection: &ConnectionView, row: &Json, element: &str, running: bool) -> ServerControl {
    let own = row.get("own").and_then(Json::as_bool).unwrap_or(false);
    let fields: JsonObject = row
        .as_object()
        .map(|object| object.iter().filter(|(name, _)| *name != "own").map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();
    start_control(
        text::clients::DISCONNECT,
        Some(element),
        "server.kill-client",
        StartOn {
            target: connection_target(&connection.saved.id),
            args: Some(json!({ "client": fields })),
            disabled_because: disconnect_disabled(connection, own),
            busy: running,
        },
    )
}

/// What follows the step, by what the server answered: the number of clients closed.
#[must_use]
pub fn kill_notification(reply: Option<&RedisReply>, client: &str) -> After {
    #[allow(clippy::float_cmp)]
    let gone = number_of_reply(reply) == Some(0.0);
    if gone {
        After::Notify {
            level: Level::Info,
            text: text::kill::already_gone(client),
            actions: None,
            details: None,
            element: None,
        }
    } else {
        After::Notify {
            level: Level::Success,
            text: text::kill::disconnected(client),
            actions: None,
            details: None,
            element: None,
        }
    }
}

/// Feature: server.kill-client — `args.client` is the row (`{ id, address, name, user, idleSeconds, command, flags }`)
/// and `args.own` what `CLIENT ID` answered to the page; the target is the connection. Refused on a read-only
/// connection and for the page's own client.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let connection = context.target.connection().and_then(|id| saved_connection(&context.state.connections, id));
    let args = answers.get("args");
    let (Some(connection), Some(client)) = (connection, client_of_args(args)) else {
        return Err(Failure::new("server.kill-client needs a Redis connection and a client."));
    };
    if connection.saved.read_only {
        return Ok(refuse("server.kill-client/read-only", crate::runner::text::read_only(&connection.saved.name)));
    }
    let own = text_arg(args, "own");
    if client.id == own {
        return Ok(refuse("server.kill-client/own-connection", text::kill::OWN_CONNECTION));
    }
    let request = EngineRequest::Redis(server_command(&["CLIENT", "KILL", "ID", &client.id]));
    let step = EngineStep {
        text: step_text(StepToWrite::Engine(&request), None),
        on_failure: None,
        group: None,
        connection: connection.saved.id.clone(),
        request,
        writes: true,
        fed: None,
    };
    let id = &connection.saved.id;
    let read_args = if own.is_empty() { json!({ "connection": id }) } else { json!({ "connection": id, "own": own }) };
    Ok(run(Plan {
        title: text::kill::title(&client.id),
        steps: vec![Step::Engine(step)],
        danger: Danger::Confirm { text: kill_text(&client), button: text::kill::BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: text::kill::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Start {
            feature: FeatureId::from("server.read-clients"),
            target: connection_target(id),
            args: Some(read_args),
        }],
    }))
}

#[cfg(test)]
mod tests {
    mod server_kill_client {
        use super::super::*;
        use crate::server::testing::{
            cache_local, cache_production, command_text, context_on, json_of, plan_of, server_state,
        };
        use datardo_shared::feature::first_answers;

        fn client_42() -> Json {
            json!({ "id": "42", "address": "10.0.0.7:52144", "name": "orders-api", "user": "app", "idleSeconds": 3,
                    "command": "blpop", "flags": "b" })
        }

        fn killing(client: Json, connection: &ConnectionView) -> Decided<Outcome> {
            let context = context_on("server.kill-client", connection, server_state());
            plan(&context, &first_answers(json!({ "client": client, "own": "149" })))
        }

        fn with(change: Json) -> Json {
            let mut client = client_42();
            if let (Some(client), Some(change)) = (client.as_object_mut(), change.as_object()) {
                client.extend(change.clone());
            }
            client
        }

        #[test]
        fn disconnect_on_the_client_42_shows_its_title_its_line_the_step_client_kill_id_42_and_the_button_disconnect() {
            let outcome = killing(client_42(), &cache_local());
            let shown = plan_of(&outcome);
            assert_eq!(shown.title, "Disconnect client 42?");
            assert_eq!(
                json_of(&shown.danger),
                json!({ "kind": "confirm",
                    "text": "10.0.0.7:52144 · orders-api · user app · idle 3 s · last command blpop\nIts connection is closed at once, and a transaction it had open is discarded. Most clients connect again by themselves.",
                    "button": "Disconnect" })
            );
            assert_eq!(shown.steps.len(), 1);
            let Step::Engine(step) = &shown.steps[0] else { panic!("not an engine step") };
            let EngineRequest::Redis(request) = &step.request else { panic!("not a Redis request") };
            assert_eq!(command_text(request), "CLIENT KILL ID 42");
            crate::connection::testing::assert_match(
                &shown.steps[0],
                &json!({ "kind": "engine", "connection": cache_local().saved.id, "writes": true }),
            );
        }

        #[test]
        fn the_log_line_is_the_step_s_text_client_kill_id_42() {
            assert_eq!(plan_of(&killing(client_42(), &cache_local())).steps[0].text(), "CLIENT KILL ID 42");
        }

        #[test]
        fn after_disconnect_1_says_disconnected_client_42_0_says_client_42_was_already_gone_then_the_clients_are_read_again()
         {
            assert_eq!(
                json_of(&kill_notification(Some(&RedisReply::Number(1.0)), "42")),
                json!({ "kind": "notify", "level": "success", "text": "Disconnected client 42." })
            );
            assert_eq!(
                json_of(&kill_notification(Some(&RedisReply::Number(0.0)), "42")),
                json!({ "kind": "notify", "level": "info", "text": "Client 42 was already gone." })
            );
            let id = cache_local().saved.id;
            assert_eq!(
                json_of(&plan_of(&killing(client_42(), &cache_local())).after),
                json!([{ "kind": "start", "feature": "server.read-clients",
                         "target": { "kind": "connection", "connection": id },
                         "args": { "connection": id, "own": "149" } }])
            );
        }

        #[test]
        fn the_confirmation_of_a_client_with_flags_s_has_the_sentence_about_the_replica_with_m_about_the_master() {
            let danger = |flags: &str| match &plan_of(&killing(with(json!({ "flags": flags })), &cache_local())).danger
            {
                Danger::Confirm { text, .. } => text.clone(),
                _ => String::new(),
            };
            assert!(
                danger("S").contains("This client is a replica: it will connect again and may copy the whole dataset.")
            );
            assert!(
                danger("M")
                    .contains("This is the link to the master: this server stops replicating until it connects again.")
            );
            assert!(!danger("b").contains("replica"));
        }

        #[test]
        fn disconnecting_the_client_named_datardo_pubsub_is_allowed() {
            let outcome = killing(with(json!({ "id": "77", "name": "datardo-pubsub" })), &cache_local());
            assert!(matches!(outcome, Ok(Outcome::Run { .. })));
        }

        #[test]
        fn on_cache_production_nothing_is_sent_and_the_refusal_is_server_kill_client_read_only() {
            assert_eq!(
                json_of(&killing(client_42(), &cache_production()).unwrap()),
                json!({ "kind": "refuse", "code": "server.kill-client/read-only",
                        "message": "The connection Cache production is read-only." })
            );
        }

        #[test]
        fn the_page_s_own_client_is_refused_with_server_kill_client_own_connection() {
            assert_eq!(
                json_of(&killing(with(json!({ "id": "149" })), &cache_local()).unwrap()),
                json!({ "kind": "refuse", "code": "server.kill-client/own-connection",
                        "message": "This is the connection Datardo reads this page with. Use Disconnect in the connection island." })
            );
        }

        #[test]
        fn no_operation_is_added_to_the_undo_history_the_plan_cannot_be_undone_and_says_why() {
            assert_eq!(
                json_of(&plan_of(&killing(client_42(), &cache_local())).undo),
                json!({ "cannot": "A closed connection cannot be opened again from the server, and what the client had not finished is lost." })
            );
        }
    }
}
