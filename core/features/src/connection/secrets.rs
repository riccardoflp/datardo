//! Ported from `src/features/connection/secrets.ts`
//! Feature: connection.secrets — where the connection string and the passwords of a connection are kept, when they are
//! deleted, and where they can and cannot go. Its steps are those of the other cards of the area that save, read or
//! remove a connection; started alone it saves or deletes the secrets of one connection.

use super::text::plan_text;
use super::types::{app_step, arguments_of, nothing_to_do, target_connection};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// The keys of the secrets of a connection in the secret storage (data.md, security.md "Secrets").
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct SecretKeys {
    /// The key of its connection string.
    pub string: String,
    /// The key of its other secrets.
    pub options: String,
}

/// The keys of the secrets of a connection in the secret storage (data.md, security.md "Secrets").
#[must_use]
pub fn secret_keys(connection: &str) -> SecretKeys {
    SecretKeys {
        string: format!("connection/{connection}/string"),
        options: format!("connection/{connection}/options"),
    }
}

/// The key of the access token of the MCP server, kept in the same storage (`mcp.server`).
pub const MCP_TOKEN_KEY: &str = "mcp/token";

/// The step `save the secrets of <name>`: the secrets the form says, the empty fields keeping the saved ones.
#[must_use]
pub fn save_secrets_step(connection: &ConnectionView, form: Json) -> AppStep {
    app_step(
        "secrets.write",
        json!({ "connection": connection.saved.id, "form": form }),
        plan_text::save_secrets(&connection.saved.name),
    )
}

/// The step `delete the secrets of <name>`: every value of the connection in the secret storage.
#[must_use]
pub fn delete_secrets_step(connection: &ConnectionView) -> AppStep {
    app_step(
        "secrets.delete",
        json!({ "connection": connection.saved.id }),
        plan_text::delete_secrets(&connection.saved.name),
    )
}

/// Feature: connection.secrets — `args` is `{ delete: true }` to delete the secrets of the connection, or `{ form }` to
/// save those the form says. Nothing is written in clear text: the main process encrypts each value, or keeps it in
/// memory when the system has no keychain.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Secrets", plan_text::CANNOT_UNDO_SECRETS));
    };
    let args = arguments_of(answers);
    let step = if args.get("delete") == Some(&Json::Bool(true)) {
        delete_secrets_step(connection)
    } else {
        save_secrets_step(connection, args.get("form").cloned().unwrap_or(Json::Null))
    };
    Ok(run(Plan {
        title: step.text.clone(),
        steps: vec![Step::App(step)],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_SECRETS.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: connection.secrets.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.secrets", plan };

#[cfg(test)]
mod connection_secrets {
    use super::*;
    use crate::connection::testing::{
        answers, assert_json, assert_match, context_of, decided, mongo_connection, on, state_of,
    };
    use serde_json::json;

    #[test]
    fn keeps_the_secrets_under_the_id_of_the_connection() {
        assert_json(
            &secret_keys("c-local"),
            &json!({ "string": "connection/c-local/string", "options": "connection/c-local/options" }),
        );
    }

    #[test]
    fn plans_delete_the_secrets_of_name_and_save_the_secrets_of_name_showing_no_secret() {
        let local = mongo_connection(&json!({}));
        let context = context_of("connection.secrets", state_of(std::slice::from_ref(&local)), on(&local));
        let deleting = decided(plan(&context, &answers(json!({ "args": { "delete": true } }))));
        assert_match(
            &deleting,
            &json!({ "kind": "run", "plan": { "steps": [{ "action": "secrets.delete", "text": "delete the secrets of Local" }] } }),
        );
        let form = json!({ "engine": "mongodb", "connectionString": "mongodb://ada@db1/app", "password": "s3cret" });
        let saving = decided(plan(&context, &answers(json!({ "args": { "form": form } }))));
        assert_match(
            &saving,
            &json!({ "kind": "run", "plan": { "steps": [{ "action": "secrets.write", "text": "save the secrets of Local" }] } }),
        );
        let texts: Vec<&str> =
            saving["plan"]["steps"].as_array().into_iter().flatten().filter_map(|step| step["text"].as_str()).collect();
        assert!(!texts.join("\n").contains("s3cret"));
    }
}
