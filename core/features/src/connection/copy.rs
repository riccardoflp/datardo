//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.copy`, for connections
//! Feature: connection.copy
//!
//! Takes a connection to the clipboard of connections, to paste it on a folder or on a connection as a second
//! connection with the same settings (`connection.paste`). The clipboard of connections is kept until Datardo quits,
//! in the runner's remembered values under [`CONNECTION_CLIPBOARD`]; the tree clipboard is apart (`tree.copy`) and
//! keeps what it holds.

use super::types::{app_step, target_connection};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::to_json;
use datardo_shared::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The key the clipboard of connections is remembered under, in `state.runner.remembered`.
pub const CONNECTION_CLIPBOARD: &str = "connection.copy";

/// The action of the app that puts a connection on the clipboard of connections (`{ clipboard }`).
pub const PUT_ACTION: &str = "connection.put-on-clipboard";

/// The action of the app that empties the clipboard of connections, when it still holds the value given (`{ if }`).
pub const EMPTY_ACTION: &str = "connection.empty-clipboard";

/// What the clipboard of connections holds: a connection, and whether it was cut.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConnectionClipboard {
    /// The connection.
    pub connection: ConnectionId,
    /// **Cut** took it: the next **Paste** moves it to the folder pasted on, once.
    #[serde(default)]
    pub cut: bool,
}

/// What the clipboard of connections holds now, if anything.
#[must_use]
pub fn connection_clipboard(state: &AppState) -> Option<ConnectionClipboard> {
    let held = state.runner.remembered.get(CONNECTION_CLIPBOARD)?;
    serde_json::from_value(held.clone()).ok()
}

/// The app step that empties the clipboard of connections after the **Paste** that moved what it held.
#[must_use]
pub fn empty_step(held: &ConnectionClipboard) -> Step {
    Step::App(app_step(EMPTY_ACTION, json!({ "if": to_json(held) }), text::EMPTY))
}

fn plan_of(title: &str, steps: Vec<Step>, after: Vec<After>) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

/// The plan of **Copy** (`cut: false`) and **Cut** (`cut: true`) of the connection the feature was started on.
#[must_use]
pub fn take(context: &Context, cut: bool) -> Outcome {
    let title = if cut { text::CUT } else { text::COPY };
    let Some(connection) = target_connection(context) else { return plan_of(title, Vec::new(), Vec::new()) };
    let name = &connection.saved.name;
    let clipboard = ConnectionClipboard { connection: connection.saved.id.clone(), cut };
    let steps = vec![
        Step::App(app_step(PUT_ACTION, json!({ "clipboard": to_json(&clipboard) }), text::put(name, cut))),
        Step::App(app_step("nav.copy", json!({ "text": name }), text::copy_name(name))),
    ];
    let said =
        After::Notify { level: Level::Info, text: text::taken(1, cut), actions: None, details: None, element: None };
    plan_of(title, steps, vec![said])
}

/// Feature: connection.copy — the connection on the clipboard of connections, to paste it as a second connection.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(take(context, false))
}

/// Feature: connection.copy, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.copy", plan };

/// What **Copy**, **Cut** and **Paste** of connections say, word for word as their cards write it.
pub mod text {
    use datardo_shared::text_units::group_thousands;

    /// **Copy**.
    pub const COPY: &str = "Copy";
    /// **Cut**.
    pub const CUT: &str = "Cut";
    /// **Paste**.
    pub const PASTE: &str = "Paste";
    /// Why **Copy** and **Cut** cannot be undone.
    pub const CANNOT_UNDO: &str = "The next Copy or Cut replaces it.";
    /// Why a paste that moved a connection cannot be undone from the undo history.
    pub const CANNOT_UNDO_MOVE: &str = "Move it back.";
    /// The step that empties the clipboard of connections after a move.
    pub const EMPTY: &str = "empty the clipboard of connections";
    /// Nothing on the clipboard of connections.
    pub const NOTHING_COPIED: &str = "Nothing to paste: copy a connection first.";
    /// The connection copied was removed since.
    pub const REMOVED: &str = "The copied connection has been removed.";

    /// `put the connection Production on the clipboard of connections, to copy`.
    #[must_use]
    pub fn put(name: &str, cut: bool) -> String {
        format!(
            "put the connection {name} on the clipboard of connections, {}",
            if cut { "to move" } else { "to copy" }
        )
    }

    /// `copy Production to the clipboard`.
    #[must_use]
    pub fn copy_name(name: &str) -> String {
        format!("copy {name} to the clipboard")
    }

    /// `1 connection copied: paste on a folder or a connection`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn taken(count: usize, cut: bool) -> String {
        let what = if count == 1 { "connection" } else { "connections" };
        let how = if cut { "cut" } else { "copied" };
        format!("{} {what} {how}: paste on a folder or a connection", group_thousands(count as f64))
    }

    /// `Pasted the connection Production copy`.
    #[must_use]
    pub fn pasted(name: &str) -> String {
        format!("Pasted the connection {name}")
    }

    /// `1 connection moved to Live`.
    #[must_use]
    pub fn moved_to(folder: &str) -> String {
        format!("1 connection moved to {folder}")
    }

    /// When the connection left its folder.
    pub const MOVED_OUT: &str = "1 connection moved out of its folder";
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod connection_copy {
    use super::*;
    use crate::connection::testing::{assert_match, context_of, mongo_connection, notified, on, plan_of, state_of};
    use serde_json::Value;

    fn production() -> datardo_shared::connection::ConnectionView {
        mongo_connection(&json!({ "id": "c-prod", "name": "Production", "readOnly": true, "folder": "Work" }))
    }

    fn copied() -> Value {
        let context = context_of("connection.copy", state_of(&[production()]), on(&production()));
        plan_of(&to_json(&plan(&context, &Answers::new()).unwrap()))
    }

    #[test]
    fn puts_production_on_the_system_s_clipboard_and_says_one_connection_copied() {
        let planned = copied();
        assert_match(
            &planned["steps"][0],
            &json!({
                "action": "connection.put-on-clipboard",
                "text": "put the connection Production on the clipboard of connections, to copy",
                "args": { "clipboard": { "connection": "c-prod", "cut": false } },
            }),
        );
        assert_match(&planned["steps"][1], &json!({ "action": "nav.copy", "args": { "text": "Production" } }));
        assert_eq!(notified(&planned), "1 connection copied: paste on a folder or a connection");
    }

    #[test]
    fn copies_a_read_only_connection_and_puts_none_of_its_secrets_on_the_clipboard() {
        let planned = copied();
        let text = planned.to_string();
        assert!(!text.contains("mongodb://"));
        assert_eq!(planned["steps"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn leaves_the_tree_clipboard_apart() {
        let planned = copied();
        assert!(!planned.to_string().contains("tree.put-on-clipboard"));
        let mut state = state_of(&[production()]);
        state.runner.remembered = state.runner.remembered.with(CONNECTION_CLIPBOARD, json!({ "connection": "c-prod" }));
        state.runner.remembered = state.runner.remembered.with("tree.copy", json!({ "connection": "c-local" }));
        assert_eq!(
            connection_clipboard(&state),
            Some(ConnectionClipboard { connection: ConnectionId::from("c-prod"), cut: false })
        );
    }
}
