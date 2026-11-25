//! Ported from `src/features/connection/trust-host-key.ts`
//! Feature: connection.trust-host-key — the host key of an SSH server is shown for confirmation the first time, and a
//! different key later is a warning. The main process calls it when a tunnel meets a key it does not know
//! (`HostKeyCheck`), with the server, the fingerprint and the one remembered.

use super::types::{app_step, arguments_of, nothing_to_do, plan_that_cannot_undo};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, NO_DANGER, OperationFeature, Outcome, StartedBy, Step, ask, refuse,
};
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use datardo_shared::text_units::js_number_text;
use serde_json::json;

/// The questions of the host key of an SSH server (connection.trust-host-key).
mod host_key_text {
    pub(super) const TRUST: &str = "Trust";
    pub(super) const TRUST_NEW: &str = "Trust new key";
    pub(super) const CANNOT_UNDO: &str = "There is no command to forget a known host.";

    pub(super) fn trust_title(server: &str) -> String {
        format!("Trust the SSH server {server}?")
    }

    pub(super) fn trust_detail(fingerprint: &str) -> String {
        format!(
            "Its host key fingerprint is\n{fingerprint}\nCompare it with the one of the server (ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub) before trusting it. It is remembered for the next connections."
        )
    }

    pub(super) fn changed(server: &str, before: &str, now: &str) -> String {
        format!(
            "The SSH host key of {server} has changed!\nRemembered: {before}\nNow: {now}\nThe server may have been reinstalled, or someone may be intercepting the connection. Trust the new key only if you know why it changed."
        )
    }

    pub(super) fn remember(server: &str) -> String {
        format!("remember the host key of {server}")
    }

    pub(super) fn not_trusted(server: &str) -> String {
        format!("SSH: the host key of {server} was not trusted")
    }
}

/// What the check knows of the key: the server, its fingerprint now, and the one remembered when there is one.
#[derive(Clone, PartialEq, Debug)]
pub struct HostKeyFacts {
    /// The SSH server.
    pub host: String,
    /// Its port.
    pub port: f64,
    /// The fingerprint of its key now.
    pub fingerprint: String,
    /// The fingerprint remembered.
    pub remembered: Option<String>,
}

/// The key of the known hosts for a server: `host:port`.
#[must_use]
pub fn server_key(host: &str, port: f64) -> String {
    format!("{host}:{}", js_number_text(port))
}

/// The facts the check gives, from the arguments of the feature.
#[must_use]
pub fn host_key_facts(answers: &Answers) -> Option<HostKeyFacts> {
    let args = arguments_of(answers);
    let host = args.get("host").and_then(Json::as_str)?;
    let port = args.get("port").and_then(Json::as_f64)?;
    let fingerprint = args.get("fingerprint").and_then(Json::as_str)?;
    Some(HostKeyFacts {
        host: host.to_owned(),
        port,
        fingerprint: fingerprint.to_owned(),
        remembered: args.get("remembered").and_then(Json::as_str).map(str::to_owned),
    })
}

/// The answer key the check sets once the user trusted a new server in the question.
pub const TRUSTED_ANSWER: &str = "trusted";

/// Feature: connection.trust-host-key — a known key connects; an unknown one asks **Trust the SSH server…?**; a
/// changed one is a confirmation; a scheduled task or a tool of the MCP server does not ask and refuses the key.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(facts) = host_key_facts(answers) else {
        return Ok(nothing_to_do("Trust the SSH server", host_key_text::CANNOT_UNDO));
    };
    let server = server_key(&facts.host, facts.port);
    if facts.remembered.as_deref() == Some(facts.fingerprint.as_str()) {
        return Ok(nothing_to_do(&host_key_text::trust_title(&server), host_key_text::CANNOT_UNDO));
    }
    if context.started_by != StartedBy::User {
        return Ok(refuse("connection.trust-host-key/not-trusted", host_key_text::not_trusted(&server)));
    }
    let changed = facts.remembered.is_some();
    if !changed && answers.get(TRUSTED_ANSWER) != Some(&Json::Bool(true)) {
        return Ok(ask(Question {
            title: host_key_text::trust_title(&server),
            text: Some(host_key_text::trust_detail(&facts.fingerprint)),
            button: host_key_text::TRUST.to_owned(),
            fields: Vec::new(),
            element: Some("connection.trust-host-key@dialog".to_owned()),
            about: None,
            key: None,
        }));
    }
    let step = app_step(
        "connection.remember-host-key",
        json!({ "server": server, "fingerprint": facts.fingerprint }),
        host_key_text::remember(&server),
    );
    let danger = match &facts.remembered {
        Some(remembered) => Danger::Confirm {
            text: host_key_text::changed(&server, remembered, &facts.fingerprint),
            button: host_key_text::TRUST_NEW.to_owned(),
        },
        None => NO_DANGER,
    };
    Ok(plan_that_cannot_undo(
        host_key_text::trust_title(&server),
        vec![Step::App(step)],
        danger,
        host_key_text::CANNOT_UNDO,
    ))
}

/// Feature: connection.trust-host-key.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.trust-host-key", plan };

#[cfg(test)]
mod connection_trust_host_key {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_json, assert_match, decided, merged, plan_of, question_of, state_of,
    };

    fn facts() -> Json {
        json!({ "host": "bastion", "port": 22, "fingerprint": "SHA256:new" })
    }

    fn user() -> Context {
        app_context("connection.trust-host-key", state_of(&[]))
    }

    #[test]
    fn a_key_equal_to_the_remembered_one_connects_without_asking() {
        let args = merged(facts(), &json!({ "remembered": "SHA256:new" }));
        let plan = plan_of(&decided(plan(&user(), &answers(json!({ "args": args })))));
        assert_eq!(plan["steps"], json!([]));
    }

    #[test]
    fn asks_about_a_server_met_for_the_first_time_then_remembers_its_key_by_host_port() {
        let question = question_of(&decided(plan(&user(), &answers(json!({ "args": facts() })))));
        assert_eq!(question["title"], "Trust the SSH server bastion:22?");
        assert_eq!(question["element"], "connection.trust-host-key@dialog");
        let trusted = plan_of(&decided(plan(&user(), &answers(json!({ "args": facts(), TRUSTED_ANSWER: true })))));
        assert_eq!(trusted["danger"]["kind"], "none");
        assert_match(
            &trusted["steps"][0],
            &json!({ "action": "connection.remember-host-key", "args": { "server": "bastion:22", "fingerprint": "SHA256:new" } }),
        );
    }

    #[test]
    fn warns_with_a_confirmation_when_the_key_changed() {
        let args = merged(facts(), &json!({ "remembered": "SHA256:old" }));
        let plan = plan_of(&decided(plan(&user(), &answers(json!({ "args": args })))));
        assert_match(&plan["danger"], &json!({ "kind": "confirm", "button": "Trust new key" }));
    }

    #[test]
    fn a_scheduled_task_or_a_tool_of_the_mcp_server_does_not_ask_the_key_is_not_trusted() {
        for started_by in [StartedBy::Task, StartedBy::Mcp] {
            let mut context = user();
            context.started_by = started_by;
            assert_json(
                &decided(plan(&context, &answers(json!({ "args": facts() })))),
                &json!({
                    "kind": "refuse",
                    "code": "connection.trust-host-key/not-trusted",
                    "message": "SSH: the host key of bastion:22 was not trusted",
                }),
            );
        }
    }
}
