//! Ported from `src/features/console/connect.ts`
//! Feature: console.connect
//!
//! Opens the console's own connection to the server, which nothing else in Datardo uses, so that `SELECT`, `MULTI`,
//! `WATCH` and a command that takes long change nothing for the keys tabs, the tree island and the other pages. It
//! goes through the same TLS options and SSH tunnel as the connection, says `HELLO 3` with the connection's user and
//! password and the name `datardo-console`, and selects the console's database. A server without RESP3 gets `AUTH`
//! and `CLIENT SETNAME` instead, and the console reads replies in RESP2.

use super::secret_arguments::MASKED_ARGUMENT;
use super::text;
use super::types::{console_connection, console_of};
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OnFailure, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::connections::{connection_state, saved_connection};
use serde_json::json;

/// The name the server sees for the console's connection (`CLIENT LIST` shows `name=datardo-console`).
pub const CONSOLE_CLIENT_NAME: &str = "datardo-console";

/// The user `HELLO` and `AUTH` name when the connection has a password and no user name.
pub const DEFAULT_USER: &str = "default";

/// The part of an address after `redis://` or `rediss://`, when it is one.
fn after_scheme(address: &str) -> Option<&str> {
    address.strip_prefix("redis://").or_else(|| address.strip_prefix("rediss://"))
}

/// The database of a saved Redis connection, from the path of its address: `redis://cache:6379/2` gives 2.
#[must_use]
pub fn saved_database(connection: &ConnectionView) -> u32 {
    // `^rediss?:\/\/[^/]*\/(\d+)`
    let Some(rest) = connection.address.as_deref().and_then(after_scheme) else {
        return 0;
    };
    let Some((_, path)) = rest.split_once('/') else {
        return 0;
    };
    let digits: String = path.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { 0 } else { digits.parse().unwrap_or(u32::MAX) }
}

/// A text as JavaScript's `decodeURIComponent` reads it: each `%XX` a byte, the bytes UTF-8; none when it cannot.
fn decode_uri_component(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

/// The user of a saved Redis connection, from its address, without its password: `redis://app@cache` gives `app`.
#[must_use]
pub fn saved_user(connection: &ConnectionView) -> String {
    // `^rediss?:\/\/([^@/]*)@`
    let credentials = connection.address.as_deref().and_then(after_scheme).and_then(|rest| {
        let end = rest.find(['@', '/'])?;
        rest.get(end..).is_some_and(|tail| tail.starts_with('@')).then(|| rest.get(..end)).flatten()
    });
    let user = credentials.map_or("", |credentials| credentials.split(':').next().unwrap_or(""));
    // Not percent-encoded: the text is the user.
    decode_uri_component(user).unwrap_or_else(|| user.to_owned())
}

/// The user `AUTH` names, or none when the connection has no password.
fn auth_user(connection: &ConnectionView) -> Option<String> {
    if !connection.secrets.password {
        return None;
    }
    let user = saved_user(connection);
    Some(if user.is_empty() { DEFAULT_USER.to_owned() } else { user })
}

fn app_step(step_text: String, action: &str, connection: &ConnectionView, user: Option<&str>) -> AppStep {
    let mut args = json!({ "connection": connection.saved.id });
    if let (Some(user), Some(object)) = (user, args.as_object_mut()) {
        object.insert("user".to_owned(), Json::from(user));
    }
    AppStep { text: step_text, on_failure: None, group: None, action: action.to_owned(), args }
}

/// `CLIENT SETNAME datardo-console` or `SELECT 2`, sent by the main process on the console's connection. They are app
/// steps, not engine steps, so that the steps of `console.stop` do not wait in the runner's queue behind the command
/// they stop, which holds the console's connection.
fn console_command(connection: &ConnectionView, action: &str, words: &[&str]) -> AppStep {
    AppStep {
        text: words.join(" "),
        on_failure: None,
        group: None,
        action: action.to_owned(),
        args: json!({ "connection": connection.saved.id, "words": words }),
    }
}

/// `HELLO 3 AUTH app *** SETNAME datardo-console`, and `AUTH` and `CLIENT SETNAME` for a server without RESP3.
fn hello_step(connection: &ConnectionView) -> AppStep {
    let user = auth_user(connection);
    let auth = user.as_ref().map_or_else(String::new, |user| format!(" AUTH {user} {MASKED_ARGUMENT}"));
    let mut instead: Vec<Step> = user
        .iter()
        .map(|user| {
            Step::App(app_step(format!("AUTH {user} {MASKED_ARGUMENT}"), "console.auth", connection, Some(user)))
        })
        .collect();
    instead.push(Step::App(console_command(
        connection,
        "console.setname",
        &["CLIENT", "SETNAME", CONSOLE_CLIENT_NAME],
    )));
    AppStep {
        on_failure: Some(OnFailure::Instead {
            steps: instead,
            codes: Some(vec![Json::from("NOPROTO"), Json::from("ERR unknown command")]),
        }),
        ..app_step(format!("HELLO 3{auth} SETNAME {CONSOLE_CLIENT_NAME}"), "console.hello", connection, user.as_deref())
    }
}

/// The steps that open the console's connection on `database`.
#[must_use]
pub fn connect_steps(connection: &ConnectionView, database: u32) -> Vec<Step> {
    let mut steps = vec![
        Step::App(app_step(text::connect::open(&connection.saved.hosts), "console.open", connection, None)),
        Step::App(hello_step(connection)),
    ];
    if database != 0 {
        let database = database.to_string();
        steps.push(Step::App(console_command(connection, "console.select", &["SELECT", &database])));
    }
    steps
}

/// Feature: console.connect — the steps that open the console's own connection, on a connection that is connected.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let connection =
        console_connection(context).and_then(|id| saved_connection(&context.state.connections, &id).cloned());
    let Some(connection) = connection.filter(|connection| {
        connection_state(&context.state.connections, &connection.saved.id) == ConnectionStateName::Connected
    }) else {
        let name = console_connection(context)
            .and_then(|id| saved_connection(&context.state.connections, &id).map(|each| each.saved.name.clone()))
            .unwrap_or_default();
        return Ok(refuse("console.connect/not-connected", text::run::not_connected(&name)));
    };
    let database = console_of(&context.state, &connection.saved.id)
        .map_or_else(|| saved_database(&connection), |console| console.session.database);
    Ok(run(Plan {
        title: text::connect::title(&connection.saved.name),
        steps: connect_steps(&connection, database),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::connect::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: console.connect.
pub const CONNECT: OperationFeature = OperationFeature { id: "console.connect", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, console_context, console_on, console_state, plan_of, redis_connection};
    use crate::console::types::{ConsoleSession, ConsoleState, Protocol};
    use datardo_shared::feature::Answers;
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::record::Record;

    fn with_password() -> ConnectionView {
        redis_connection(json!({
            "hosts": "cache.example.com:6379",
            "address": "redis://app@cache.example.com:6379/2",
            "secrets": { "connectionString": true, "password": true, "secretOptions": [], "keyPassword": false,
                         "sshPassword": false, "passphrase": false },
        }))
    }

    fn state_of(connection: ConnectionView, consoles: Vec<ConsoleState>) -> AppState {
        let mut state = console_state(consoles, "7.2.4");
        state.connections.saved = vec![connection];
        state
    }

    fn texts(steps: &[Step]) -> Vec<String> {
        steps.iter().map(|step| step.text().to_owned()).collect()
    }

    mod console_connect {
        use super::*;

        #[test]
        fn opens_a_connection_of_its_own_says_hello_3_with_the_user_and_the_name_datardo_console_and_selects_db2() {
            let context = console_context("console.connect", state_of(with_password(), vec![]), &with_password());
            let opened = plan_of(plan(&context, &Answers::new()));
            assert_eq!(
                texts(&opened.steps),
                [
                    "open a connection to cache.example.com:6379 for the console",
                    "HELLO 3 AUTH app *** SETNAME datardo-console",
                    "SELECT 2",
                ]
            );
            // Sent on the console's connection by the main process, so that console.stop never waits behind the
            // command.
            let third = to_json(&opened.steps[2]);
            assert_eq!(third["kind"], json!("app"));
            assert_eq!(third["action"], json!("console.select"));
            assert_eq!(third["args"], json!({ "connection": "c-cache", "words": ["SELECT", "2"] }));
            assert_eq!(to_json(&opened.danger), json!({ "kind": "none" }));
            assert!(!to_json(&opened).to_string().contains("s3cret"));
        }

        #[test]
        fn leaves_auth_out_without_a_password_and_names_the_user_default_with_a_password_and_no_user_name() {
            let context = console_context("console.connect", state_of(cache_local(), vec![]), &cache_local());
            let no_password = plan_of(plan(&context, &Answers::new()));
            assert_eq!(
                texts(&no_password.steps),
                ["open a connection to cache:6379 for the console", "HELLO 3 SETNAME datardo-console"]
            );
            let no_user = redis_connection(json!({
                "address": "redis://cache",
                "secrets": { "connectionString": true, "password": true, "secretOptions": [], "keyPassword": false,
                             "sshPassword": false, "passphrase": false },
            }));
            let context = console_context("console.connect", state_of(no_user.clone(), vec![]), &no_user);
            let opened = plan_of(plan(&context, &Answers::new()));
            assert_eq!(opened.steps[1].text(), "HELLO 3 AUTH default *** SETNAME datardo-console");
        }

        #[test]
        fn goes_on_with_auth_app_and_client_setname_datardo_console_when_hello_is_unknown_to_the_server() {
            let context = console_context("console.connect", state_of(with_password(), vec![]), &with_password());
            let opened = plan_of(plan(&context, &Answers::new()));
            let Some(OnFailure::Instead { steps, codes }) = opened.steps[1].on_failure() else {
                panic!("expected steps instead");
            };
            assert_eq!(codes, &Some(vec![json!("NOPROTO"), json!("ERR unknown command")]));
            assert_eq!(texts(steps), ["AUTH app ***", "CLIENT SETNAME datardo-console"]);
        }

        #[test]
        fn selects_the_database_the_console_was_on_when_it_opens_again() {
            let console = ConsoleState {
                session: ConsoleSession { database: 5, transaction: None, watching: false, protocol: Protocol::Resp3 },
                ..console_on(&with_password())
            };
            let context =
                console_context("console.connect", state_of(with_password(), vec![console]), &with_password());
            assert!(texts(&plan_of(plan(&context, &Answers::new())).steps).contains(&"SELECT 5".to_owned()));
        }

        #[test]
        fn refuses_a_connection_that_is_not_connected() {
            let mut state = state_of(with_password(), vec![]);
            state.connections.live = Record::new();
            let context = console_context("console.connect", state, &with_password());
            assert_eq!(
                to_json(&plan(&context, &Answers::new()).ok()),
                json!({
                    "kind": "refuse",
                    "code": "console.connect/not-connected",
                    "message": "Cache local is not connected.",
                })
            );
        }

        #[test]
        fn reads_the_database_and_the_user_of_the_saved_connection_from_its_address() {
            assert_eq!(saved_database(&with_password()), 2);
            assert_eq!(saved_database(&cache_local()), 0);
            assert_eq!(saved_user(&with_password()), "app");
            assert_eq!(saved_user(&redis_connection(json!({ "address": "rediss://my%20user@h:6380/0" }))), "my user");
        }
    }
}
