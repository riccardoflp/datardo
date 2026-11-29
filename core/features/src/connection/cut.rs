//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.copy` with `cut`, for connections
//! Feature: connection.cut
//!
//! Takes a connection to the clipboard of connections as `connection.copy` does, to move it to the folder of the next
//! **Paste** instead of copying it (`connection.paste`). A read-only connection is cut too: moving it between folders
//! writes nothing to a deployment.

use super::copy::take;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};

/// Feature: connection.cut — the connection on the clipboard of connections, to move it.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(take(context, true))
}

/// Feature: connection.cut, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.cut", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod connection_cut {
    use super::*;
    use crate::connection::testing::{assert_match, context_of, mongo_connection, notified, on, plan_of, state_of};
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[test]
    fn says_one_connection_cut_puts_production_on_the_system_s_clipboard_and_moves_nothing_yet() {
        let production = mongo_connection(&json!({ "id": "c-prod", "name": "Production", "folder": "Work" }));
        let context = context_of("connection.cut", state_of(std::slice::from_ref(&production)), on(&production));
        let planned = plan_of(&to_json(&plan(&context, &Answers::new()).unwrap()));
        assert_eq!(notified(&planned), "1 connection cut: paste on a folder or a connection");
        assert_match(
            &planned["steps"][0],
            &json!({ "args": { "clipboard": { "connection": "c-prod", "cut": true } } }),
        );
        assert_match(&planned["steps"][1], &json!({ "args": { "text": "Production" } }));
        assert!(!planned.to_string().contains("connection.set-folder"));
    }

    #[test]
    fn cuts_a_read_only_connection() {
        let production = mongo_connection(&json!({ "id": "c-prod", "name": "Production", "readOnly": true }));
        let context = context_of("connection.cut", state_of(std::slice::from_ref(&production)), on(&production));
        let planned = plan_of(&to_json(&plan(&context, &Answers::new()).unwrap()));
        assert_eq!(planned["steps"].as_array().map(Vec::len), Some(2));
    }
}
