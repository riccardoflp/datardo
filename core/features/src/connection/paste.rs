//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.paste` (`pasteConnections`, `moveConnections`)
//! Feature: connection.paste
//!
//! Makes a second connection with the settings of the copied one, in the folder pasted on; after **Cut**, moves the cut
//! connection to that folder instead. Started on a connection (its folder, or none), with `{ folder }` on a folder, or
//! with neither (`Ctrl+V` elsewhere on Home: the copied connection's own folder). The core copies the secrets inside
//! the secret storage (`connection.duplicate`'s action): the window never receives them.

use super::copy::{ConnectionClipboard, connection_clipboard, empty_step, text};
use super::save::new_connection_id;
use super::text::plan_text;
use super::types::{app_step, arguments_of, connection_by_id, connections_of, target_connection};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde_json::json;
use std::collections::HashSet;

/// A free name for the copy of a connection: `Production copy`, then `Production copy 2`, `Production copy 3`.
#[must_use]
pub fn copy_label(name: &str, taken: &HashSet<String>) -> String {
    let base = format!("{name} copy");
    if !taken.contains(&base) {
        return base;
    }
    (2_u64..).map(|number| format!("{base} {number}")).find(|candidate| !taken.contains(candidate)).unwrap_or(base)
}

/// The step that saves a copy of a connection under a new id and name, in a folder (`None` for none): its settings,
/// the formatting rules of the connection and of its databases, and its secrets inside the secret storage.
#[must_use]
pub fn copy_step(connection: &ConnectionView, copy: &ConnectionId, name: &str, folder: Option<&str>) -> Step {
    let args = json!({ "connection": connection.saved.id, "copy": copy, "name": name, "folder": folder });
    Step::App(app_step("connection.duplicate", args, plan_text::save_connection(name)))
}

/// The name and the id of a new copy of a connection, free among the saved ones.
#[must_use]
pub fn new_copy(context: &Context, connection: &ConnectionView) -> (String, ConnectionId) {
    let saved = &connections_of(&context.state).saved;
    let names: HashSet<String> = saved.iter().map(|each| each.saved.name.clone()).collect();
    let taken: Vec<&str> = saved.iter().map(|each| each.saved.id.as_str()).collect();
    (copy_label(&connection.saved.name, &names), new_connection_id(context.now, &taken))
}

/// The folder pasted on: `args.folder` (a folder's heading), the folder of the connection started on (none when it is
/// in no folder), otherwise the copied connection's own.
fn folder_of(context: &Context, answers: &Answers, copied: &ConnectionView) -> Option<String> {
    if let Some(folder) = arguments_of(answers).get("folder") {
        return folder.as_str().map(str::trim).filter(|folder| !folder.is_empty()).map(str::to_owned);
    }
    match target_connection(context) {
        Some(on) => on.saved.folder.clone(),
        None => copied.saved.folder.clone(),
    }
}

fn notice(text: String) -> After {
    After::Notify { level: Level::Success, text, actions: None, details: None, element: None }
}

fn plan_of(title: String, steps: Vec<Step>, cannot: &str, after: Vec<After>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after,
    })
}

/// After **Cut**: the step of `connection.move-to-folder`, then the clipboard emptied; nothing when it is there.
fn moved(held: &ConnectionClipboard, connection: &ConnectionView, folder: Option<String>) -> Outcome {
    let name = &connection.saved.name;
    let title = super::text::organize_text::move_title(name);
    if folder == connection.saved.folder {
        return plan_of(title, Vec::new(), text::CANNOT_UNDO_MOVE, Vec::new());
    }
    let (step, said) = match &folder {
        None => (super::text::organize_text::move_out(name), text::MOVED_OUT.to_owned()),
        Some(folder) => (super::text::organize_text::move_to(name, folder), text::moved_to(folder)),
    };
    let args = json!({ "connection": connection.saved.id, "folder": folder });
    let steps = vec![Step::App(app_step("connection.set-folder", args, step)), empty_step(held)];
    plan_of(title, steps, text::CANNOT_UNDO_MOVE, vec![notice(said)])
}

/// Feature: connection.paste — `save the connection Production copy` in the folder pasted on, or after **Cut** `move
/// Production to the folder Live`.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(held) = connection_clipboard(&context.state) else {
        return Ok(refuse("connection.paste/nothing-copied", text::NOTHING_COPIED));
    };
    let Some(copied) = connection_by_id(context, &held.connection) else {
        return Ok(refuse("connection.paste/removed", text::REMOVED));
    };
    let folder = folder_of(context, answers, copied);
    if held.cut {
        return Ok(moved(&held, copied, folder));
    }
    let (name, id) = new_copy(context, copied);
    let steps = vec![copy_step(copied, &id, &name, folder.as_deref())];
    let cannot = super::text::organize_text::CANNOT_UNDO_DUPLICATE;
    Ok(plan_of(format!("{} {}", text::PASTE, copied.saved.name), steps, cannot, vec![notice(text::pasted(&name))]))
}

/// Feature: connection.paste, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.paste", plan };

/// The arguments `connection.paste` reads, for the window: `{ folder }` on a folder's heading.
#[must_use]
pub fn on_folder(folder: &str) -> Json {
    json!({ "folder": folder })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod connection_paste {
    use super::*;
    use crate::connection::copy::CONNECTION_CLIPBOARD;
    use crate::connection::testing::{answers, app_context, assert_match, context_of, mongo_connection, notified, on};
    use datardo_shared::json::to_json;
    use datardo_shared::state::AppState;
    use datardo_shared::target::Target;
    use serde_json::Value;

    fn production() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-prod", "name": "Production", "folder": "Work", "readOnly": true }))
    }

    fn staging() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-staging", "name": "Staging", "folder": "Dev" }))
    }

    fn local() -> ConnectionView {
        mongo_connection(&json!({}))
    }

    fn state(saved: &[ConnectionView], held: Option<Value>) -> AppState {
        let mut state = crate::connection::testing::state_of(saved);
        if let Some(held) = held {
            state.runner.remembered = state.runner.remembered.with(CONNECTION_CLIPBOARD, held);
        }
        state
    }

    fn copied(cut: bool) -> Option<Value> {
        Some(json!({ "connection": "c-prod", "cut": cut }))
    }

    fn pasted(state: AppState, target: Target, given: Value) -> Value {
        let context = context_of("connection.paste", state, target);
        to_json(&plan(&context, &answers(json!({ "args": given }))).unwrap())
    }

    fn all() -> Vec<ConnectionView> {
        vec![production(), staging(), local()]
    }

    #[test]
    fn pastes_production_copy_on_the_folder_local_then_production_copy_2() {
        let planned = pasted(state(&all(), copied(false)), Target::App, json!({ "folder": "Local" }));
        assert_match(
            &planned["plan"]["steps"][0],
            &json!({
                "action": "connection.duplicate",
                "text": "save the connection Production copy",
                "args": { "connection": "c-prod", "name": "Production copy", "folder": "Local" },
            }),
        );
        assert_eq!(notified(&planned["plan"]), "Pasted the connection Production copy");
        let mut more = all();
        more.push(mongo_connection(&json!({ "id": "c-copy", "name": "Production copy" })));
        let again = pasted(state(&more, copied(false)), Target::App, json!({ "folder": "Local" }));
        assert_match(&again["plan"]["steps"][0], &json!({ "args": { "name": "Production copy 2" } }));
    }

    #[test]
    fn goes_to_the_folder_of_the_card_pasted_on_or_to_none_or_to_its_own_folder() {
        let on_staging = pasted(state(&all(), copied(false)), on(&staging()), json!({}));
        assert_match(&on_staging["plan"]["steps"][0], &json!({ "args": { "folder": "Dev" } }));
        let on_local = pasted(state(&all(), copied(false)), on(&local()), json!({}));
        assert_match(&on_local["plan"]["steps"][0], &json!({ "args": { "folder": null } }));
        let elsewhere = pasted(state(&all(), copied(false)), Target::App, json!({}));
        assert_match(&elsewhere["plan"]["steps"][0], &json!({ "args": { "folder": "Work" } }));
    }

    #[test]
    fn gives_the_copy_its_own_id_and_connects_to_nothing() {
        let planned = pasted(state(&all(), copied(false)), Target::App, json!({}));
        let args = &planned["plan"]["steps"][0]["args"];
        assert_ne!(args["copy"], "c-prod");
        assert_eq!(planned["plan"]["steps"].as_array().map(Vec::len), Some(1));
        assert!(planned["plan"]["after"].as_array().unwrap().iter().all(|after| after["kind"] == "notify"));
    }

    #[test]
    fn moves_production_after_cut_to_live_keeping_its_id_and_empties_the_clipboard() {
        let planned = pasted(state(&all(), copied(true)), Target::App, json!({ "folder": "Live" }));
        assert_match(
            &planned["plan"]["steps"][0],
            &json!({ "action": "connection.set-folder", "args": { "connection": "c-prod", "folder": "Live" } }),
        );
        assert_match(
            &planned["plan"]["steps"][1],
            &json!({ "action": "connection.empty-clipboard", "args": { "if": { "connection": "c-prod", "cut": true } } }),
        );
        assert_eq!(notified(&planned["plan"]), "1 connection moved to Live");
        let nothing = pasted(state(&all(), None), Target::App, json!({}));
        assert_eq!(nothing["message"], "Nothing to paste: copy a connection first.");
        assert_eq!(nothing["code"], "connection.paste/nothing-copied");
    }

    #[test]
    fn moves_out_of_its_folder_on_a_card_in_none_and_nothing_on_a_card_of_its_own_folder() {
        let out = pasted(state(&all(), copied(true)), on(&local()), json!({}));
        assert_eq!(notified(&out["plan"]), "1 connection moved out of its folder");
        let colleague = mongo_connection(&json!({ "id": "c-other", "name": "Other", "folder": "Work" }));
        let mut saved = all();
        saved.push(colleague.clone());
        let same = pasted(state(&saved, copied(true)), on(&colleague), json!({}));
        assert_eq!(same["plan"]["steps"], json!([]));
        assert_eq!(same["plan"]["after"], json!([]));
    }

    #[test]
    fn says_the_copied_connection_has_been_removed_and_saves_nothing() {
        let planned = pasted(state(&[local()], copied(false)), Target::App, json!({}));
        assert_eq!(
            planned,
            json!({ "kind": "refuse", "code": "connection.paste/removed", "message": "The copied connection has been removed." })
        );
    }

    #[test]
    fn writes_names_not_secrets_in_the_steps() {
        let planned = pasted(state(&all(), copied(false)), app_context("x", AppState::default()).target, json!({}));
        assert!(!planned.to_string().contains("mongodb://"));
    }
}
