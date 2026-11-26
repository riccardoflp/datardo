//! Ported from `src/features/mcp/setup.ts`
//! Feature: mcp.setup
//!
//! One command turns the server on and gives the configuration for the AI client in use: a list to pick from, titled
//! `Datardo MCP server · <status>`. The two copies are app steps the application fills with the token from the secret
//! storage ([`claude_command`], [`json_configuration`]): the token is never in the dialog, the plan or the window.

use super::log::LOG_SOURCE;
use super::read_data::mcp_settings;
use super::text;
use super::tool::server_state::{server_state_of, url_of};
use crate::settings::change::write_step;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, StartedBy, Step,
    Undo, ask, run,
};
use datardo_shared::ids::{FeatureId, Place};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::AppState;
use datardo_shared::state::mcp::McpServerState;
use datardo_shared::target::Target;
use serde_json::json;

/// The app action that copies a configuration with the token: `{ form: "claude" | "json" }`.
pub const COPY_ACTION: &str = "mcp.copy-configuration";

/// The name the clients know the server by.
pub const SERVER_NAME: &str = "datardo";

/// `claude mcp add --transport http datardo http://127.0.0.1:37018/mcp --header "Authorization: Bearer <token>"`.
#[must_use]
pub fn claude_command(url: &str, token: &str) -> String {
    format!("claude mcp add --transport http {SERVER_NAME} {url} --header \"Authorization: Bearer {token}\"")
}

/// The `mcpServers` configuration, indented by two spaces.
#[must_use]
pub fn json_configuration(url: &str, token: &str) -> String {
    let configuration = json!({
        "mcpServers": { (SERVER_NAME): { "type": "http", "url": url, "headers": { "Authorization": format!("Bearer {token}") } } },
    });
    // Writing a JSON value cannot fail; `JSON.stringify(…, null, 2)` writes it the same way.
    serde_json::to_string_pretty(&configuration).unwrap_or_default()
}

/// The status of the title: `Running on http://127.0.0.1:37018/mcp`, `Off`, `Not running: <why>`, `starting`.
#[must_use]
pub fn status_text(state: &AppState) -> String {
    match server_state_of(state) {
        McpServerState::Off => text::setup::OFF.to_owned(),
        McpServerState::Running { .. } => text::setup::running(&url_of(state)),
        McpServerState::Starting { .. } => text::setup::STARTING.to_owned(),
        McpServerState::NotRunning { why, .. } => text::setup::not_running(&why),
    }
}

fn choice(value: &str, label: &str, description: Option<String>, element: Option<&str>) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description,
        color: None,
        element: element.map(str::to_owned),
    }
}

/// The entries of the list, by the server's state.
#[must_use]
pub fn setup_choices(state: &AppState) -> Vec<Choice> {
    let settings = mcp_settings(&state.settings);
    let url = url_of(state);
    let mut choices = vec![];
    if !settings.enabled {
        choices.push(choice("on", text::setup::TURN_ON, None, None));
    }
    choices.extend([
        choice("claude", text::setup::CLAUDE, Some(claude_command(&url, text::setup::HIDDEN_TOKEN)), None),
        choice("json", text::setup::JSON, Some(text::setup::JSON_LINE.to_owned()), None),
        choice("log", text::setup::LOG, Some(text::setup::LOG_LINE.to_owned()), Some("mcp.log@dialog")),
        choice("port", text::setup::PORT, Some(text::setup::port_line(settings.port)), Some("mcp.change-port@dialog")),
        choice("token", text::setup::TOKEN, Some(text::setup::TOKEN_LINE.to_owned()), Some("mcp.access-token@dialog")),
    ]);
    if settings.enabled {
        choices.push(choice("off", text::setup::TURN_OFF, None, None));
    }
    choices
}

fn enabled_step(on: bool) -> AppStep {
    write_step(
        &format!("set datardo.mcp.enabled to {on}"),
        "datardo.mcp.enabled",
        if on { Json::Bool(true) } else { Json::Null },
    )
}

fn setup_plan(title: &str, steps: Vec<AppStep>, after: Vec<After>) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(Step::App).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::setup::NOTHING_TO_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

fn start(feature: &str) -> After {
    After::Start { feature: FeatureId::from(feature), target: Target::App, args: None }
}

fn picked(entry: &str) -> Outcome {
    match entry {
        "on" | "off" => {
            let step = enabled_step(entry == "on");
            setup_plan(&step.text.clone(), vec![step], vec![])
        }
        "claude" | "json" => setup_plan(
            text::setup::COPY_STEP,
            vec![AppStep {
                text: text::setup::COPY_STEP.to_owned(),
                on_failure: None,
                group: None,
                action: COPY_ACTION.to_owned(),
                args: json!({ "form": entry }),
            }],
            vec![After::Notify {
                level: Level::Info,
                text: text::setup::COPIED.to_owned(),
                actions: None,
                details: None,
                element: None,
            }],
        ),
        "log" => setup_plan(
            text::setup::LOG,
            vec![],
            vec![After::Open { page: "log".to_owned(), at: Some(format!("source:{LOG_SOURCE}")) }],
        ),
        "port" => setup_plan(text::setup::PORT, vec![], vec![start("mcp.change-port")]),
        _ => setup_plan(text::setup::TOKEN, vec![], vec![start("mcp.access-token")]),
    }
}

/// Feature: mcp.setup — from Go to with the server off, the server is turned on first and the dialog opens after;
/// from the top bar, the dialog opens and nothing changes until an entry is picked.
///
/// # Errors
/// None: it always asks or plans.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(Json::String(entry)) = answers.get("entry") {
        return Ok(picked(entry));
    }
    let enabled = mcp_settings(&context.state.settings).enabled;
    if !enabled && context.place != Some(Place::TopBar) && context.started_by == StartedBy::User {
        let step = enabled_step(true);
        return Ok(setup_plan(&step.text.clone(), vec![step], vec![start("mcp.setup")]));
    }
    Ok(ask(Question {
        title: text::setup::title(&status_text(&context.state)),
        text: Some(text::setup::LINE.to_owned()),
        button: text::setup::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "entry".to_owned(),
            label: text::setup::LINE.to_owned(),
            choices: setup_choices(&context.state),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    }))
}

/// Feature: mcp.setup.
pub const SETUP: OperationFeature = OperationFeature { id: "mcp.setup", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_setup {
        use super::super::*;
        use crate::mcp::testing::{StateOptions, mcp_context, mcp_context_at, mcp_state, plan_of};
        use datardo_shared::json::to_json;

        const URL: &str = "http://127.0.0.1:37018/mcp";

        fn on() -> Json {
            json!({ "datardo.mcp.enabled": true })
        }

        fn with(settings: Json, server: Option<McpServerState>) -> AppState {
            mcp_state(StateOptions { settings: Some(settings), server, ..StateOptions::default() })
        }

        fn not_running() -> McpServerState {
            McpServerState::NotRunning {
                port: 37018,
                why: "Port 37018 is used by another program.".to_owned(),
                taken: true,
                free_port: None,
            }
        }

        fn entry(value: &str) -> Answers {
            json!({ "entry": value }).as_object().cloned().unwrap()
        }

        #[test]
        fn turns_the_server_on_before_the_dialog_when_started_from_go_to_with_the_server_off() {
            let made =
                plan_of(plan(&mcp_context("mcp.setup", mcp_state(StateOptions::default())), &Answers::new()).unwrap());
            assert_eq!(
                to_json(&made.steps),
                json!([{
                    "kind": "app",
                    "action": "settings.write",
                    "args": { "name": "datardo.mcp.enabled", "value": true },
                    "text": "set datardo.mcp.enabled to true",
                }])
            );
            assert_eq!(
                to_json(&made.after),
                json!([{ "kind": "start", "feature": "mcp.setup", "target": { "kind": "app" } }])
            );
        }

        #[test]
        fn changes_nothing_from_the_top_bar_until_an_entry_is_picked() {
            let context = mcp_context_at("mcp.setup", mcp_state(StateOptions::default()), Place::TopBar);
            let Outcome::Ask { question } = plan(&context, &Answers::new()).unwrap() else {
                panic!("Expected a question")
            };
            assert_eq!(question.title, "Datardo MCP server · Off");
            assert_eq!(question.text.as_deref(), Some("Copy the configuration for your AI assistant."));
        }

        #[test]
        fn says_the_status_in_the_title() {
            assert_eq!(
                status_text(&with(on(), Some(McpServerState::Running { port: 37018 }))),
                format!("Running on {URL}")
            );
            assert_eq!(status_text(&mcp_state(StateOptions::default())), "Off");
            assert_eq!(status_text(&with(on(), Some(McpServerState::Starting { port: 37018 }))), "starting");
            assert_eq!(
                status_text(&with(on(), Some(not_running()))),
                "Not running: Port 37018 is used by another program."
            );
        }

        #[test]
        fn lists_turn_the_server_on_first_with_the_server_off_and_turn_the_server_off_last_with_it_on() {
            let labels = |settings: Json| -> Vec<String> {
                setup_choices(&with(settings, None)).into_iter().map(|choice| choice.label).collect()
            };
            assert_eq!(
                labels(json!({})),
                vec![
                    "Turn the server on",
                    "Copy the command for Claude Code",
                    "Copy the JSON configuration",
                    "Show the log",
                    "Change the port…",
                    "Generate a new access token",
                ]
            );
            assert_eq!(
                labels(on()),
                vec![
                    "Copy the command for Claude Code",
                    "Copy the JSON configuration",
                    "Show the log",
                    "Change the port…",
                    "Generate a new access token",
                    "Turn the server off",
                ]
            );
        }

        #[test]
        fn shows_the_command_with_in_place_of_the_token_and_never_the_token() {
            let choices = setup_choices(&with(on(), None));
            let line = |value: &str| {
                choices.iter().find(|choice| choice.value == value).and_then(|choice| choice.description.clone())
            };
            assert_eq!(line("claude"), Some(claude_command(URL, "…")));
            assert_eq!(
                line("json").as_deref(),
                Some("For the mcpServers of .mcp.json, Cursor, Windsurf and other clients that support HTTP servers")
            );
            assert_eq!(line("port").as_deref(), Some("Now 37018. The configured clients need the new address"));
            assert_eq!(line("log").as_deref(), Some("The tools the AI called"));
        }

        #[test]
        fn writes_the_command_for_claude_code_and_the_json_configuration() {
            assert_eq!(
                claude_command(URL, "T"),
                format!("claude mcp add --transport http datardo {URL} --header \"Authorization: Bearer T\"")
            );
            assert_eq!(
                json_configuration(URL, "T"),
                format!(
                    "{{\n  \"mcpServers\": {{\n    \"datardo\": {{\n      \"type\": \"http\",\n      \"url\": \"{URL}\",\n      \"headers\": {{\n        \"Authorization\": \"Bearer T\"\n      }}\n    }}\n  }}\n}}"
                )
            );
        }

        #[test]
        fn copies_through_the_main_process_which_reads_the_token_and_says_to_keep_it_private() {
            let made = plan_of(plan(&mcp_context("mcp.setup", with(on(), None)), &entry("claude")).unwrap());
            assert_eq!(
                to_json(&made.steps),
                json!([{
                    "kind": "app",
                    "action": "mcp.copy-configuration",
                    "args": { "form": "claude" },
                    "text": "copy to the clipboard",
                }])
            );
            assert_eq!(
                to_json(&made.after),
                json!([{
                    "kind": "notify",
                    "level": "info",
                    "text": "Copied. It contains the access token of the MCP server: keep it private.",
                }])
            );
        }

        #[test]
        fn starts_the_other_features_for_their_entries_and_turns_the_server_off() {
            let after = |value: &str| {
                to_json(&plan_of(plan(&mcp_context("mcp.setup", with(on(), None)), &entry(value)).unwrap()).after)
            };
            assert_eq!(after("log"), json!([{ "kind": "open", "page": "log", "at": "source:MCP" }]));
            assert_eq!(
                after("port"),
                json!([{ "kind": "start", "feature": "mcp.change-port", "target": { "kind": "app" } }])
            );
            assert_eq!(
                after("token"),
                json!([{ "kind": "start", "feature": "mcp.access-token", "target": { "kind": "app" } }])
            );
            let off = plan_of(plan(&mcp_context("mcp.setup", with(on(), None)), &entry("off")).unwrap());
            assert_eq!(
                to_json(&off.steps),
                json!([{
                    "kind": "app",
                    "action": "settings.write",
                    "args": { "name": "datardo.mcp.enabled", "value": null },
                    "text": "set datardo.mcp.enabled to false",
                }])
            );
        }
    }
}
