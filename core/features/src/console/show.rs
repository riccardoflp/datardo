//! Ported from `src/features/console/show.ts`
//! Feature: console.show
//!
//! The console tab of a Redis connection: the toolbar with the console's database as a menu, **Clear output** and the
//! notice that commands run here are not recorded in the undo history; the output; the input. One tab per connection,
//! on a connection of its own to the server. The window draws it (`src/features/console/show.ts`); `plan` is what
//! **Console** of the tree island and Go to start: it opens the tab, connecting the connection first when it is not
//! connected.

use super::text;
use super::types::console_connection;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::target::Target;
use serde_json::json;

/// The status line shows a command as work in progress once it has run for 400 ms (Datardo's choice).
pub const WORK_SHOWN_AFTER_MS: u64 = 400;

/// Whether **Console** is offered: the connection is a Redis connection.
#[must_use]
pub fn is_offered(state: &AppState, connection: &str) -> bool {
    state.connections.saved.iter().any(|each| each.saved.id == connection && each.saved.engine == EngineName::Redis)
}

/// Feature: console.show — opens the console tab of the Redis connection, connecting it first when it is not.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let id = console_connection(context).or_else(|| context.state.nav.current.clone());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, &id));
    let mut after = vec![];
    if let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Redis) {
        let target = Target::Connection { connection: connection.saved.id.clone() };
        if connection_state(&context.state.connections, &connection.saved.id) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": { "kind": "console", "connection": connection.saved.id } })),
        });
    }
    Ok(run(Plan {
        title: text::show::TITLE.to_owned(),
        steps: vec![],
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: text::connect::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

/// Feature: console.show.
pub const SHOW: OperationFeature = OperationFeature { id: "console.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::testing::{cache_local, console_context, console_state, mongo_connection, plan_of};
    use datardo_shared::json::to_json;
    use datardo_shared::state::record::Record;

    mod console_show {
        use super::*;

        #[test]
        fn opens_the_tab_console_of_cache_local_connecting_it_first_when_it_is_not() {
            let context = console_context("console.show", console_state(vec![], "7.2.4"), &cache_local());
            let opened = plan_of(plan(&context, &Answers::new()));
            assert!(opened.steps.is_empty());
            assert_eq!(
                to_json(&opened.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-cache" },
                    "args": { "shows": { "kind": "console", "connection": "c-cache" } },
                }])
            );
            let mut disconnected = console_state(vec![], "7.2.4");
            disconnected.connections.live = Record::new();
            let context = console_context("console.show", disconnected, &cache_local());
            let kinds: Vec<_> = to_json(&plan_of(plan(&context, &Answers::new())).after)
                .as_array()
                .unwrap()
                .iter()
                .map(|each| each["kind"].clone())
                .collect();
            assert_eq!(kinds, [json!("start"), json!("start")]);
        }

        #[test]
        fn is_not_offered_with_a_mongodb_connection_current() {
            let orders = mongo_connection(json!({ "id": "c-orders" }));
            let mut state = console_state(vec![], "7.2.4");
            state.connections.saved = vec![cache_local(), orders];
            assert!(!is_offered(&state, "c-orders"));
            assert!(is_offered(&state, "c-cache"));
        }
    }
}
