//! What the unit tests of the connection area build their contexts from: saved connections, their states, a form
//! (`test/unit/connection/context.ts`), and the check of `toMatchObject`.

#![allow(clippy::panic, reason = "what a test does not expect fails it")]

use datardo_shared::connection::{ConnectionForm, ConnectionView};
use datardo_shared::feature::{Context, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::connections::ConnectionsState;
use datardo_shared::state::{AppState, initial_state};
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;
use std::sync::Arc;

/// `toMatchObject`: every field `expected` has is in `actual` and matches; arrays match element by element and have
/// the same length; any other value is equal.
pub(crate) fn matches(actual: &Json, expected: &Json) -> Result<(), String> {
    match (actual, expected) {
        (Json::Object(actual), Json::Object(expected)) => {
            for (key, value) in expected {
                let Some(found) = actual.get(key) else {
                    return Err(format!("missing {key}"));
                };
                matches(found, value).map_err(|error| format!("{key}: {error}"))?;
            }
            Ok(())
        }
        (Json::Array(actual), Json::Array(expected)) => {
            if actual.len() != expected.len() {
                return Err(format!("length {} instead of {}", actual.len(), expected.len()));
            }
            for (index, (found, value)) in actual.iter().zip(expected).enumerate() {
                matches(found, value).map_err(|error| format!("[{index}]: {error}"))?;
            }
            Ok(())
        }
        (Json::Number(a), Json::Number(b)) if a.as_f64() == b.as_f64() => Ok(()),
        _ if actual == expected => Ok(()),
        _ => Err(format!("{actual} instead of {expected}")),
    }
}

/// Asserts `expect(actual).toMatchObject(expected)`.
#[track_caller]
pub(crate) fn assert_match<T: Serialize + ?Sized>(actual: &T, expected: &Json) {
    let actual = to_json(actual);
    if let Err(error) = matches(&actual, expected) {
        panic!("{error}\nactual: {actual:#}\nexpected: {expected:#}");
    }
}

/// Asserts `expect(actual).toEqual(expected)`, compared as JSON.
#[track_caller]
pub(crate) fn assert_json<T: Serialize + ?Sized>(actual: &T, expected: &Json) {
    let actual = to_json(actual);
    assert_eq!(&actual, expected, "\nactual: {actual:#}\nexpected: {expected:#}");
}

/// `value` with the fields of `overrides` put over it.
pub(crate) fn merged(mut value: Json, overrides: &Json) -> Json {
    if let (Json::Object(fields), Json::Object(overrides)) = (&mut value, overrides) {
        for (key, each) in overrides {
            fields.insert(key.clone(), each.clone());
        }
    }
    value
}

/// A value read from JSON, which the test wrote.
#[track_caller]
pub(crate) fn from_json<T: serde::de::DeserializeOwned>(value: Json) -> T {
    match serde_json::from_value(value) {
        Ok(read) => read,
        Err(error) => panic!("not the type expected: {error}"),
    }
}

/// A saved MongoDB connection named Local, with its password saved.
pub(crate) fn mongo_connection(overrides: &Json) -> ConnectionView {
    from_json(merged(
        json!({
            "id": "c-local",
            "name": "Local",
            "engine": "mongodb",
            "hosts": "db1:27017",
            "readOnly": false,
            "keepsUndo": true,
            "address": "mongodb://ada@db1:27017/app",
            "secrets": secrets(&json!({ "connectionString": true, "password": true })),
        }),
        overrides,
    ))
}

/// A saved Redis connection named Cache local.
pub(crate) fn redis_connection(overrides: &Json) -> ConnectionView {
    from_json(merged(
        json!({
            "id": "c-cache",
            "name": "Cache local",
            "engine": "redis",
            "hosts": "cache:6379",
            "readOnly": false,
            "keepsUndo": true,
            "address": "redis://cache",
            "secrets": secrets(&json!({ "connectionString": true })),
        }),
        overrides,
    ))
}

/// The secrets saved: none, but those of `overrides`.
pub(crate) fn secrets(overrides: &Json) -> Json {
    merged(
        json!({
            "connectionString": false,
            "password": false,
            "secretOptions": [],
            "keyPassword": false,
            "sshPassword": false,
            "passphrase": false,
        }),
        overrides,
    )
}

/// The app's state with these connections, each in the state given (not connected otherwise).
pub(crate) fn state_with(saved: &[ConnectionView], states: &[(&str, &str)], keychain: bool) -> AppState {
    let live: serde_json::Map<String, Json> =
        states.iter().map(|(id, state)| ((*id).to_owned(), json!({ "state": state }))).collect();
    let connections: ConnectionsState = from_json(json!({
        "loaded": true,
        "saved": to_json(saved),
        "live": live,
        "keychain": keychain,
        "readOnlyFile": false,
    }));
    let mut state = initial_state();
    state.connections = connections;
    state
}

/// The app's state with these connections, not connected, with a keychain.
pub(crate) fn state_of(saved: &[ConnectionView]) -> AppState {
    state_with(saved, &[], true)
}

/// A context of the feature, at a fixed time, on a target.
pub(crate) fn context_of(feature: &str, state: AppState, target: Target) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: 1_763_400_000_000.0,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target,
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// A context of the feature on the app.
pub(crate) fn app_context(feature: &str, state: AppState) -> Context {
    context_of(feature, state, Target::App)
}

/// The target of a connection.
pub(crate) fn on(connection: &ConnectionView) -> Target {
    Target::Connection { connection: connection.saved.id.clone() }
}

/// The answers of a feature, from JSON.
pub(crate) fn answers(value: Json) -> datardo_shared::feature::Answers {
    value.as_object().cloned().unwrap_or_default()
}

/// A form with its defaults for an engine, changed by `overrides`.
pub(crate) fn form_of(engine: &str, overrides: &Json) -> ConnectionForm {
    let connection_string = if engine == "mongodb" { "mongodb://localhost:27017" } else { "" };
    from_json(merged(
        json!({
            "engine": engine,
            "name": "",
            "connectionString": connection_string,
            "password": "",
            "redisMode": "fields",
            "host": "localhost",
            "port": "6379",
            "username": "",
            "database": "0",
            "folder": "",
            "color": "",
            "readOnly": false,
            "queriesFolder": "",
            "tls": {
                "on": false,
                "caFile": "",
                "certificateKeyFile": "",
                "keyPassword": "",
                "allowInvalidCertificates": false,
                "allowInvalidHostnames": false,
            },
            "ssh": {
                "on": false,
                "host": "",
                "port": "22",
                "username": "",
                "authentication": "password",
                "password": "",
                "privateKeyFile": "",
                "passphrase": "",
            },
            "oplog": { "on": false, "connection": "" },
        }),
        overrides,
    ))
}

/// The JSON of what a feature decided; a failure fails the test.
#[track_caller]
pub(crate) fn decided<T: Serialize>(result: datardo_shared::feature::Decided<T>) -> Json {
    match result {
        Ok(value) => to_json(&value),
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// The JSON of a form, as the window sends it.
pub(crate) fn form_json(form: &ConnectionForm) -> Json {
    to_json(form)
}

/// The texts of the steps of a plan, or the kind of the outcome when it is not a plan.
#[track_caller]
pub(crate) fn steps_of(outcome: &Json) -> Vec<String> {
    if outcome["kind"] != "run" {
        return vec![outcome["kind"].as_str().unwrap_or("").to_owned()];
    }
    outcome["plan"]["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| step["text"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// The JSON of what a Read's `request` returned: the request, or the outcome instead, as the TypeScript core returns
/// either.
#[track_caller]
pub(crate) fn started(result: datardo_shared::feature::Decided<datardo_shared::feature::ReadStart>) -> Json {
    match decided_value(result) {
        datardo_shared::feature::ReadStart::Request(request) => to_json(&request),
        datardo_shared::feature::ReadStart::Outcome(outcome) => to_json(&outcome),
    }
}

/// What a feature decided; a failure fails the test.
#[track_caller]
pub(crate) fn decided_value<T>(result: datardo_shared::feature::Decided<T>) -> T {
    match result {
        Ok(value) => value,
        Err(failure) => panic!("the feature failed: {}", failure.message),
    }
}

/// A recorded reply of MongoDB (`test/fixtures/replies/`, R11.3), canonical Extended JSON.
#[track_caller]
pub(crate) fn mongo_reply(text: &str) -> Json {
    match serde_json::from_str(text) {
        Ok(reply) => reply,
        Err(error) => panic!("not JSON: {error}"),
    }
}

/// A recorded reply of Redis, as the main process sends its bytes: the tagged object of bytes.
pub(crate) fn redis_reply(bytes: &[u8]) -> Json {
    use datardo_shared::json::Bytes;
    to_json(&Bytes(bytes.to_vec()))
}

/// Whether `text` is `prefix`, then digits, then `suffix`: what `/^<prefix>\d+<suffix>$/` matches.
pub(crate) fn is_numbered(text: &str, prefix: &str, suffix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The question of an outcome; another outcome fails the test.
#[track_caller]
pub(crate) fn question_of(outcome: &Json) -> Json {
    assert_eq!(outcome["kind"], "ask", "expected a question, got {outcome}");
    outcome["question"].clone()
}

/// The plan of an outcome; another outcome fails the test.
#[track_caller]
pub(crate) fn plan_of(outcome: &Json) -> Json {
    assert_eq!(outcome["kind"], "run", "expected a plan, got {outcome}");
    outcome["plan"].clone()
}

/// The arguments of the app steps of a plan, and the other steps whole.
pub(crate) fn step_args(plan: &Json) -> Vec<Json> {
    plan["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| if step["kind"] == "app" { step["args"].clone() } else { step.clone() })
        .collect()
}

/// The text of the notification that follows a plan.
pub(crate) fn notified(plan: &Json) -> String {
    let after = &plan["after"][0];
    if after["kind"] == "notify" { after["text"].as_str().unwrap_or("").to_owned() } else { String::new() }
}

/// What the tests of the files of connections share: reading a file, its problem, and secrets encrypted as a file
/// holds them, all with the fake crypto.
pub(crate) mod files {
    use crate::connection::encryption::encrypt_secrets;
    use crate::connection::encryption::fake::FakeCrypto;
    use crate::connection::read_file::connections_from_text;
    use crate::connection::types::{FileConnection, FileConnections};
    use crate::connection::write_file::{
        ExportFormat, ExportOptions, ExportSecrets, ExportedText, connections_to_text,
    };
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::AppState;
    use serde_json::json;

    fn text_of(value: &Json) -> String {
        value.as_str().map_or_else(|| value.to_string(), str::to_owned)
    }

    /// The connections of a file, given as its text or its JSON.
    #[track_caller]
    pub(crate) fn read(value: &Json, passphrase: Option<&str>) -> FileConnections {
        match connections_from_text(&text_of(value), passphrase, &FakeCrypto::new()) {
            Ok(file) => file,
            Err(problem) => panic!("{}", problem.problem),
        }
    }

    /// The problem of a file, or `no problem`.
    pub(crate) fn problem(value: &Json, passphrase: Option<&str>) -> String {
        connections_from_text(&text_of(value), passphrase, &FakeCrypto::new())
            .map_or_else(|problem| problem.problem, |_| "no problem".to_owned())
    }

    /// Secrets encrypted as an entry holds them.
    pub(crate) fn encrypted(secrets: &Json, passphrase: &str) -> String {
        let text = json!({ "secrets": secrets }).to_string();
        encrypt_secrets(&[text], passphrase, &FakeCrypto::new()).into_iter().next().unwrap_or_default()
    }

    /// A file of Compass.
    pub(crate) fn compass(connections: Json) -> Json {
        json!({ "type": "Compass Connections", "version": 1, "connections": connections })
    }

    /// A file of Datardo.
    pub(crate) fn datardo(connections: Json) -> Json {
        json!({ "type": "Datardo Connections", "version": 1, "connections": connections })
    }

    /// A file of Mongoster.
    pub(crate) fn mongoster(connections: Json) -> Json {
        json!({ "type": "Mongoster Connections", "version": 1, "connections": connections })
    }

    /// The text of connections written to a format without their secrets, and its notes.
    #[track_caller]
    pub(crate) fn written(connections: &[FileConnection], format: ExportFormat) -> ExportedText {
        let options = ExportOptions { format, secrets: ExportSecrets::Remove, passphrase: None };
        match connections_to_text(connections, &options, &FakeCrypto::new()) {
            Ok(written) => written,
            Err(problem) => panic!("{}", problem.problem),
        }
    }

    /// What **Import connections** decides for a file read, with the choices of `more`, on the app's state.
    pub(crate) fn imported(file: &FileConnections, more: Json, state: AppState) -> Json {
        let mut given = json!({
            "source": "file",
            "source-read": { "text": "[]", "name": "connections.json" },
            "parsed-0": { "file": to_json(file), "same": [] },
        });
        if let (Some(fields), Json::Object(more)) = (given.as_object_mut(), more) {
            fields.extend(more);
        }
        let context = super::app_context("connection.import", state);
        super::decided(crate::connection::import::plan(&context, &super::answers(given)))
    }

    /// The saved connections the steps of an import plan write.
    #[track_caller]
    pub(crate) fn saved_of(outcome: &Json) -> Vec<Json> {
        super::plan_of(outcome)["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|step| step["kind"] == "app" && step["action"] == "connection.import-one")
            .map(|step| step["args"]["saved"].clone())
            .collect()
    }
}
