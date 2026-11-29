//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.drop` and `moveConnections`, for the cards of Home
//! Feature: home.drag-card
//!
//! Moves a connection between the folders of Home by dragging its card, as **Move to folder…** does with a list to pick
//! from. Started on the connection dragged, with where it was dropped: `{ folder: "Live" }` on a folder's group,
//! `{ folder: null }` on the connections in no folder, `{ onto: "<connection id>" }` on another card; with neither, it
//! was dropped outside **Connections** and nothing moves. The clipboard is not touched (`connection.paste`).

use crate::connection::copy::text as clipboard_text;
use crate::connection::text::organize_text;
use crate::connection::types::{app_step, arguments_of, connection_by_id, target_connection};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde_json::json;

/// Why a drag cannot be undone from the undo history.
pub const CANNOT_UNDO: &str = "Drag it back.";

/// Where the card was dropped: the folder it joins (`None` for no folder), or nowhere.
fn dropped_on(context: &Context, answers: &Answers) -> Option<Option<String>> {
    let args = arguments_of(answers);
    if let Some(folder) = args.get("folder") {
        return Some(folder.as_str().map(str::trim).filter(|folder| !folder.is_empty()).map(str::to_owned));
    }
    let onto = args.get("onto").and_then(Json::as_str)?;
    Some(connection_by_id(context, &ConnectionId::from(onto))?.saved.folder.clone())
}

fn plan_of(title: String, steps: Vec<Step>, after: Vec<After>) -> Outcome {
    run(Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

/// Feature: home.drag-card — the step of `connection.move-to-folder`, or none when the card stays where it was.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(plan_of("Move to folder".to_owned(), Vec::new(), Vec::new()));
    };
    let name = &connection.saved.name;
    let title = organize_text::move_title(name);
    let folder = match dropped_on(context, answers) {
        Some(folder) if folder != connection.saved.folder => folder,
        _ => return Ok(plan_of(title, Vec::new(), Vec::new())),
    };
    let (step, said) = match &folder {
        None => (organize_text::move_out(name), clipboard_text::MOVED_OUT.to_owned()),
        Some(folder) => (organize_text::move_to(name, folder), clipboard_text::moved_to(folder)),
    };
    let args = json!({ "connection": connection.saved.id, "folder": folder });
    let notice = After::Notify { level: Level::Success, text: said, actions: None, details: None, element: None };
    Ok(plan_of(title, vec![Step::App(app_step("connection.set-folder", args, step))], vec![notice]))
}

/// Feature: home.drag-card, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "home.drag-card", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod home_drag_card {
    use super::*;
    use crate::connection::testing::{answers, assert_match, context_of, mongo_connection, notified, on, state_of};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::json::to_json;
    use serde_json::Value;

    fn production() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-prod", "name": "Production", "folder": "Work", "readOnly": true }))
    }

    fn all() -> Vec<ConnectionView> {
        vec![
            production(),
            mongo_connection(&json!({ "id": "c-staging", "name": "Staging", "folder": "Dev" })),
            mongo_connection(&json!({})),
            mongo_connection(&json!({ "id": "c-other", "name": "Other", "folder": "Work" })),
        ]
    }

    fn dropped(given: Value) -> Value {
        let context = context_of("home.drag-card", state_of(&all()), on(&production()));
        to_json(&plan(&context, &answers(json!({ "args": given }))).unwrap())["plan"].clone()
    }

    #[test]
    fn moves_production_dragged_onto_the_heading_live_into_live() {
        let planned = dropped(json!({ "folder": "Live" }));
        assert_match(
            &planned["steps"][0],
            &json!({
                "action": "connection.set-folder",
                "text": "move Production to the folder Live",
                "args": { "connection": "c-prod", "folder": "Live" },
            }),
        );
        assert_eq!(notified(&planned), "1 connection moved to Live");
    }

    #[test]
    fn moves_it_into_the_folder_of_the_card_dropped_on_or_out_of_its_folder() {
        assert_match(&dropped(json!({ "onto": "c-staging" }))["steps"][0], &json!({ "args": { "folder": "Dev" } }));
        let out = dropped(json!({ "onto": "c-local" }));
        assert_match(
            &out["steps"][0],
            &json!({ "args": { "folder": null }, "text": "move Production out of its folder" }),
        );
        assert_eq!(notified(&out), "1 connection moved out of its folder");
        assert_match(&dropped(json!({ "folder": null }))["steps"][0], &json!({ "args": { "folder": null } }));
    }

    #[test]
    fn moves_nothing_and_says_nothing_on_itself_its_own_folder_or_outside_connections() {
        for given in [json!({ "onto": "c-prod" }), json!({ "onto": "c-other" }), json!({ "folder": "Work" }), json!({})]
        {
            let planned = dropped(given);
            assert_eq!(planned["steps"], json!([]));
            assert_eq!(planned["after"], json!([]));
        }
    }

    #[test]
    fn does_not_touch_the_clipboard() {
        assert!(!dropped(json!({ "folder": "Live" })).to_string().contains("clipboard"));
    }
}
