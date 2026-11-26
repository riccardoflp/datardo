//! Ported from `src/features/mcp/change-port.ts`
//! Feature: mcp.change-port
//!
//! Moves the server to another port, for when 37018 is taken: a number asked in the dialog **Port of Datardo's MCP
//! server**, then one app step, `set datardo.mcp.port to <port>`. The port suggested is the current one, or, when it is
//! taken, the first free one the main process found from the next port, up to 50 further (`freePort` of the server's
//! state). Once the server listens on the new port, the main process shows [`moved_notice`]; when the new port cannot
//! be used either, it shows the warning of `mcp.server` instead.

use super::read_data::mcp_settings;
use super::text;
use super::tool::server_state::server_state_of;
use super::types::{DEFAULT_PORT, HIGHEST_PORT, LOWEST_PORT};
use crate::javascript::is_integer;
use crate::query::mongosh::ejson::js_string_to_number;
use crate::settings::change::write_step;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, NotificationAction, OperationFeature, Outcome, Plan, Step,
    Undo, ask, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::state::mcp::McpServerState;
use datardo_shared::target::Target;
use datardo_shared::text_units::js_trim;

/// A whole number from 1024 to 65535, spaces around allowed.
pub const PORT_PATTERN: &str =
    r"^\s*(102[4-9]|10[3-9]\d|1[1-9]\d\d|[2-9]\d{3}|[1-5]\d{4}|6[0-4]\d{3}|65[0-4]\d\d|655[0-2]\d|6553[0-5])\s*$";

/// The rule of the field.
#[must_use]
pub fn port_rule() -> TextRule {
    TextRule::Pattern { pattern: PORT_PATTERN.to_owned(), message: text::port::RULE.to_owned() }
}

/// The port an entry names, when it is one from 1024 to 65535.
#[must_use]
pub fn port_of(entry: Option<&Json>) -> Option<u32> {
    let value = match entry {
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Json::String(text)) => js_string_to_number(js_trim(text)),
        _ => f64::NAN,
    };
    if is_integer(value) && value >= f64::from(LOWEST_PORT) && value <= f64::from(HIGHEST_PORT) {
        // Whole and within 1024 to 65535: the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let port = value as u32;
        Some(port)
    } else {
        None
    }
}

/// The ports the main process tries, in order, when the port is taken: from the next one, up to 50 ports further,
/// never past 65535. The first that can be listened on becomes `freePort` of the state.
#[must_use]
pub fn candidate_ports(port: u32) -> Vec<u32> {
    let last = port.saturating_add(50).min(HIGHEST_PORT);
    (port.saturating_add(1)..=last).collect()
}

/// The first of the candidates that is free, given which are; `None` when none is.
#[must_use]
pub fn first_free_port(port: u32, free: impl Fn(u32) -> bool) -> Option<u32> {
    candidate_ports(port).into_iter().find(|candidate| free(*candidate))
}

/// The port suggested, and how the dialog says the current one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SuggestedPort {
    /// The port the field starts with.
    pub port: u32,
    /// The current port as the line says it: `37018`, or `37018 (taken)`.
    pub now: String,
}

/// The port suggested: the current one, or the free one found when it is taken.
#[must_use]
pub fn suggested_port(context: &Context) -> SuggestedPort {
    let port = mcp_settings(&context.state.settings).port;
    if let McpServerState::NotRunning { taken: true, free_port, .. } = server_state_of(&context.state) {
        return SuggestedPort { port: free_port.map_or(port, u32::from), now: text::port::taken(port) };
    }
    SuggestedPort { port, now: port.to_string() }
}

/// The notification once the server listens on the new port, with **Copy configuration…**.
#[must_use]
pub fn moved_notice(to: u32, from: u32) -> After {
    After::Notify {
        level: Level::Success,
        text: text::port::moved(to, from),
        actions: Some(vec![NotificationAction {
            label: text::port::COPY.to_owned(),
            element: Some("mcp.setup@notification".to_owned()),
            feature: FeatureId::from("mcp.setup"),
            target: Target::App,
            args: None,
        }]),
        details: None,
        element: None,
    }
}

/// Feature: mcp.change-port — ask the port, then set it; the port already set changes nothing.
///
/// # Errors
/// None: it always asks or plans.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let current = mcp_settings(&context.state.settings).port;
    let Some(chosen) = port_of(answers.get("port")) else {
        let suggested = suggested_port(context);
        return Ok(ask(Question {
            title: text::port::TITLE.to_owned(),
            text: Some(text::port::line(&suggested.now)),
            button: text::port::BUTTON.to_owned(),
            fields: vec![Field::Text(TextField {
                key: "port".to_owned(),
                label: text::port::LABEL.to_owned(),
                default: Some(suggested.port.to_string()),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![port_rule()]),
            })],
            element: None,
            about: None,
            key: None,
        }));
    };
    let title = format!("set datardo.mcp.port to {chosen}");
    let steps = if chosen == current {
        vec![]
    } else {
        let value = if chosen == DEFAULT_PORT { Json::Null } else { Json::from(chosen) };
        vec![Step::App(write_step(&title, "datardo.mcp.port", value))]
    };
    Ok(run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::port::CANNOT.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: mcp.change-port.
pub const CHANGE_PORT: OperationFeature = OperationFeature { id: "mcp.change-port", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_change_port {
        use super::super::*;
        use crate::mcp::testing::{StateOptions, mcp_context, mcp_state, plan_of};
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn taken() -> McpServerState {
            McpServerState::NotRunning {
                port: 37018,
                why: "Port 37018 is used by another program.".to_owned(),
                taken: true,
                free_port: Some(37019),
            }
        }

        fn answers(value: Json) -> Answers {
            value.as_object().cloned().unwrap()
        }

        /// What the pattern accepts, read as its alternatives say: spaces (`\s`), then a number of four or five
        /// digits from 1024 to 65535 without a leading zero, then spaces.
        fn pattern_accepts(entry: &str) -> bool {
            let digits = js_trim(entry);
            (4..=5).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && !digits.starts_with('0')
                && digits.parse::<u32>().is_ok_and(|port| (1024..=65535).contains(&port))
        }

        #[test]
        fn asks_the_port_saying_when_it_is_taken_and_suggests_the_free_port_found() {
            let state = mcp_state(StateOptions {
                settings: Some(json!({ "datardo.mcp.enabled": true })),
                server: Some(taken()),
                ..StateOptions::default()
            });
            let outcome = plan(&mcp_context("mcp.change-port", state), &Answers::new()).unwrap();
            let Outcome::Ask { question } = outcome else { panic!("Expected a question") };
            assert_eq!(question.title, "Port of Datardo's MCP server");
            assert_eq!(
                question.text.as_deref(),
                Some("On 127.0.0.1, now 37018 (taken). The AI clients you configured need the new address afterwards.")
            );
            let field = to_json(&question.fields[0]);
            assert_eq!(field["kind"], json!("text"));
            assert_eq!(field["key"], json!("port"));
            assert_eq!(field["default"], json!("37019"));
            assert_eq!(
                suggested_port(&mcp_context("mcp.change-port", mcp_state(StateOptions::default()))),
                SuggestedPort { port: 37018, now: "37018".to_owned() }
            );
        }

        #[test]
        fn finds_the_first_free_port_from_the_next_one_up_to_50_further() {
            assert_eq!(first_free_port(37018, |port| port != 37018), Some(37019));
            assert_eq!(first_free_port(37018, |port| port > 37019), Some(37020));
            assert_eq!(candidate_ports(37018).len(), 50);
            assert_eq!(candidate_ports(37018)[49], 37068);
            assert_eq!(candidate_ports(65530), vec![65531, 65532, 65533, 65534, 65535]);
            assert_eq!(first_free_port(37018, |_| false), None);
        }

        #[test]
        fn accepts_only_a_number_from_1024_to_65535() {
            assert_eq!(
                PORT_PATTERN,
                "^\\s*(102[4-9]|10[3-9]\\d|1[1-9]\\d\\d|[2-9]\\d{3}|[1-5]\\d{4}|6[0-4]\\d{3}|65[0-4]\\d\\d|655[0-2]\\d|6553[0-5])\\s*$"
            );
            for wrong in ["80", "70000", "abc", "1023", "65536", ""] {
                assert!(!pattern_accepts(wrong), "{wrong}");
                assert_eq!(port_of(Some(&json!(wrong))), None, "{wrong}");
            }
            for right in ["1024", "37019", " 65535 ", "9999", "10000"] {
                assert!(pattern_accepts(right), "{right}");
                assert_eq!(port_of(Some(&json!(right))), Some(right.trim().parse().unwrap()), "{right}");
            }
        }

        #[test]
        fn sets_the_port_the_default_one_as_no_setting() {
            let context = mcp_context("mcp.change-port", mcp_state(StateOptions::default()));
            let moved = plan_of(plan(&context, &answers(json!({ "port": "37019" }))).unwrap());
            assert_eq!(
                to_json(&moved.steps),
                json!([{
                    "kind": "app",
                    "action": "settings.write",
                    "args": { "name": "datardo.mcp.port", "value": 37019 },
                    "text": "set datardo.mcp.port to 37019",
                }])
            );
            let state = mcp_state(StateOptions {
                settings: Some(json!({ "datardo.mcp.port": 37019 })),
                ..StateOptions::default()
            });
            let back =
                plan_of(plan(&mcp_context("mcp.change-port", state), &answers(json!({ "port": "37018" }))).unwrap());
            assert_eq!(to_json(&back.steps)[0]["args"], json!({ "name": "datardo.mcp.port", "value": null }));
        }

        #[test]
        fn changes_nothing_for_the_port_already_set_and_says_nothing_with_the_server_off() {
            let context = mcp_context("mcp.change-port", mcp_state(StateOptions::default()));
            assert!(plan_of(plan(&context, &answers(json!({ "port": "37018" }))).unwrap()).steps.is_empty());
            assert!(plan_of(plan(&context, &answers(json!({ "port": "37019" }))).unwrap()).after.is_empty());
        }

        #[test]
        fn tells_the_new_port_once_the_server_listens_with_copy_configuration() {
            assert_eq!(
                to_json(&moved_notice(37019, 37018)),
                json!({
                    "kind": "notify",
                    "level": "success",
                    "text": "Datardo's MCP server now listens on port 37019. Give the new address to the AI clients configured with port 37018.",
                    "actions": [{
                        "label": "Copy configuration…",
                        "element": "mcp.setup@notification",
                        "feature": "mcp.setup",
                        "target": { "kind": "app" },
                    }],
                })
            );
        }
    }
}
