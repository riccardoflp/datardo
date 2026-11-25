//! Ported from `src/features/console/clear-history.ts`
//! Feature: console.clear-history
//!
//! Deletes the commands kept for the console of one connection, after a confirmation that says how many are
//! forgotten. The output of an open console stays, and the consoles of the other connections keep their history.

use super::text;
use super::types::{console_connection, console_of, start_args};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Danger, Decided, Level, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// How many commands are kept for the connection: its console's history, or `args.count` when the state has none.
#[allow(clippy::cast_precision_loss)]
fn kept_count(context: &Context, answers: &Answers, connection: &ConnectionId) -> f64 {
    if let Some(console) = console_of(&context.state, connection) {
        return console.history.len() as f64;
    }
    start_args(answers).get("count").and_then(Json::as_f64).unwrap_or(0.0)
}

/// Feature: console.clear-history — `clear the console history of Cache local`, confirmed.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let connection =
        console_connection(context).and_then(|id| saved_connection(&context.state.connections, &id).cloned());
    let name = connection.as_ref().map_or_else(String::new, |connection| connection.saved.name.clone());
    let count = connection.as_ref().map_or(0.0, |connection| kept_count(context, answers, &connection.saved.id));
    let Some(connection) = connection.filter(|_| count != 0.0) else {
        return Ok(refuse("console.clear-history/empty", text::clear_history::empty(&name)));
    };
    Ok(run(Plan {
        title: text::clear_history::title(&name),
        steps: vec![Step::App(AppStep {
            text: text::clear_history::step(&name),
            on_failure: None,
            group: None,
            action: "console.clear-history".to_owned(),
            args: json!({ "connection": connection.saved.id }),
        })],
        danger: Danger::Confirm {
            text: text::clear_history::forgotten(count),
            button: text::clear_history::BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::clear_history::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Notify {
            level: Level::Success,
            text: text::clear_history::cleared(&name),
            actions: None,
            details: None,
            element: None,
        }],
    }))
}

/// Feature: console.clear-history.
pub const CLEAR_HISTORY: OperationFeature = OperationFeature { id: "console.clear-history", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, cache_production, console_context, console_on, console_state, plan_of};
    use crate::console::types::ConsoleState;
    use datardo_shared::json::to_json;

    mod console_clear_history {
        use super::*;

        #[test]
        fn confirms_how_many_commands_are_forgotten_and_that_it_cannot_be_undone() {
            let history = (0..212).map(|index| format!("GET k{index}")).collect();
            let state = console_state(
                vec![
                    ConsoleState { history, ..console_on(&cache_local()) },
                    ConsoleState { history: vec!["GET a".into()], ..console_on(&cache_production()) },
                ],
                "7.2.4",
            );
            let cleared =
                plan_of(plan(&console_context("console.clear-history", state, &cache_local()), &Answers::new()));
            let written = to_json(&cleared);
            assert_eq!(written["title"], json!("Clear the console history of Cache local?"));
            assert_eq!(
                written["danger"],
                json!({
                    "kind": "confirm",
                    "text": "The 212 commands kept for this connection are forgotten.",
                    "button": "Clear history",
                })
            );
            assert_eq!(written["undo"], json!({ "cannot": "The commands are kept nowhere else." }));
            assert_eq!(written["steps"][0]["text"], json!("clear the console history of Cache local"));
            assert_eq!(written["steps"][0]["args"], json!({ "connection": "c-cache" }));
            assert_eq!(written["after"][0]["kind"], json!("notify"));
            assert_eq!(written["after"][0]["text"], json!("Cleared the console history of Cache local."));
        }

        #[test]
        fn refuses_an_empty_history_with_no_confirmation() {
            let state = console_state(vec![console_on(&cache_local())], "7.2.4");
            assert_eq!(
                to_json(&plan(&console_context("console.clear-history", state, &cache_local()), &Answers::new()).ok()),
                json!({
                    "kind": "refuse",
                    "code": "console.clear-history/empty",
                    "message": "The console history of Cache local is already empty.",
                })
            );
        }
    }
}
