//! Ported from `src/features/relation/export-svg.ts`
//! Feature: relation.export-svg
//!
//! Saves the diagram as a picture, with the boxes where they are on the page. Started from the page with
//! `{ connection, database, graph, boxes, keysOnly }`; asks where to save with the system's dialog (the app read
//! `relation.export-svg:file`, which answers the path, or null when the dialog was closed), then writes the file.
//! **Reveal** in the notification starts the feature again with `{ reveal: <path> }`, which shows the file in its
//! folder: a browser would run the scripts an SVG may hold, and the diagram's text comes from the database (T24). The
//! main process shows only the file this feature wrote in this session.

use super::model::args::{boxes_arg, graph_arg, required_start};
use super::svg::picture::diagram_svg;
use super::text;
use crate::nav::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{
    After, Answers, Context, Decided, FileAction, FileContent, FileStep, Level, NO_DANGER, NotificationAction,
    OperationFeature, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo, need_read, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// The identifier of the read of the file's place, with the system's save dialog.
pub const FILE_READ_ID: &str = "relation.export-svg:file";

/// The app action of the main process that shows the system's save dialog and answers the path chosen.
pub const CHOOSE_FILE_ACTION: &str = "relation.choose-file";

/// The app action that shows a file this feature wrote in its folder, in the system's file manager.
pub const REVEAL_FILE_ACTION: &str = "relation.reveal-file";

/// The writer of the main process that writes the text given (`FileStep.content`).
pub const SVG_WRITER: &str = "relation.svg";

/// What the save dialog is asked with: its title, the name it proposes in the home folder, the type of file.
#[must_use]
pub fn dialog_args(database: &str) -> Json {
    json!({
        "mode": "save",
        "title": text::svg::DIALOG,
        "name": text::svg::name(database),
        "folder": "home",
        "kind": text::svg::KIND,
        "extensions": ["svg"],
    })
}

fn reveal_plan(path: &str) -> Outcome {
    run(app_plan(
        text::svg::REVEAL_TITLE,
        vec![app_step(&text::svg::reveal_step(path), REVEAL_FILE_ACTION, json!({ "path": path }))],
        Vec::new(),
    ))
}

fn save_plan(database: &str, path: &str, svg: String) -> Outcome {
    run(Plan {
        title: text::svg::TITLE.to_owned(),
        steps: vec![Step::File(FileStep {
            text: format!("write {path}"),
            on_failure: None,
            group: None,
            action: FileAction::Write,
            path: path.to_owned(),
            content: Some(FileContent { writer: SVG_WRITER.to_owned(), args: json!({ "text": svg }) }),
        })],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::svg::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![After::Notify {
            level: Level::Success,
            text: text::svg::saved(database, path),
            actions: Some(vec![NotificationAction {
                label: text::svg::REVEAL.to_owned(),
                element: None,
                feature: FeatureId::from("relation.export-svg"),
                target: Target::App,
                args: Some(json!({ "reveal": path })),
            }]),
            details: None,
            element: None,
        }],
    })
}

/// Feature: relation.export-svg — asks where, then `write C:\Users\ada\shop-diagram.svg`; nothing when closed.
///
/// # Errors
///
/// When it is started on no database, or with a `graph` or `boxes` that are not those of a page.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(Json::String(revealed)) = start_args(answers).get("reveal") {
        return Ok(reveal_plan(revealed));
    }
    let (args, place) = required_start(context, answers)?;
    let graph = graph_arg(&args)?;
    let boxes = boxes_arg(&args)?;
    let (Some(graph), Some(boxes)) = (graph, boxes) else {
        return Ok(run(app_plan(text::svg::TITLE, Vec::new(), Vec::new())));
    };
    if graph.collections.is_empty() {
        return Ok(run(app_plan(text::svg::TITLE, Vec::new(), Vec::new())));
    }
    let Some(file) = answers.get("file") else {
        return Ok(need_read("file", FILE_READ_ID, dialog_args(&place.database)));
    };
    let file = match file {
        Json::String(file) if !file.is_empty() => file,
        _ => return Ok(run(app_plan(text::svg::TITLE, Vec::new(), Vec::new()))),
    };
    let keys_only = args.get("keysOnly") == Some(&Json::Bool(true));
    Ok(save_plan(&place.database, file, diagram_svg(&graph, &boxes, keys_only)))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "relation.export-svg", plan };

/// `relation.export-svg:file`: the system's save dialog, an app read that answers the path.
///
/// # Errors
///
/// Never.
pub fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: CHOOSE_FILE_ACTION.to_owned(), args: args.clone() }))
}

/// `relation.export-svg:file`: the path chosen, or null when the dialog was closed.
///
/// # Errors
///
/// Never.
pub fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(path)) => Json::String(path),
        _ => Json::Null,
    })
}

/// `relation.export-svg:file`: the system's save dialog, an app read that answers the path, or null when closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

#[cfg(test)]
mod tests {
    mod relation_export_svg {
        use super::super::*;
        use crate::relation::layout::{LayoutGraph, layout};
        use crate::relation::testing::{context_on, plan_of, shop_graph};
        use crate::relation::types::{LayoutBox, ReferenceGraph};
        use datardo_shared::json::{JsonObject, to_json};

        const PATH: &str = "C:\\Users\\ada\\shop-diagram.svg";

        fn boxes() -> Vec<LayoutBox> {
            let graph = shop_graph();
            layout(LayoutGraph { collections: &graph.collections, relations: &graph.relations }, false).boxes
        }

        fn start(more: Json, answers: Json) -> Outcome {
            let mut args = json!({
                "connection": "c-local",
                "database": "shop",
                "graph": shop_graph(),
                "boxes": boxes(),
                "keysOnly": false
            });
            if let (Json::Object(base), Json::Object(more)) = (&mut args, more) {
                base.extend(more);
            }
            let mut all = JsonObject::new();
            all.insert("args".to_owned(), args);
            if let Json::Object(answers) = answers {
                all.extend(answers);
            }
            plan(&context_on("relation.export-svg", None), &all).unwrap()
        }

        #[test]
        fn proposes_shop_diagram_svg_in_the_dialog_save_the_diagram() {
            assert_eq!(
                to_json(&start(json!({}), json!({}))),
                json!({ "kind": "read", "need": { "key": "file", "read": FILE_READ_ID, "args": dialog_args("shop") } })
            );
            let asked = dialog_args("shop");
            assert_eq!(asked["title"], json!("Save the diagram"));
            assert_eq!(asked["name"], json!("shop-diagram.svg"));
            assert_eq!(asked["kind"], json!("SVG image"));
        }

        #[test]
        fn writes_the_file_and_says_where_with_reveal() {
            let saved = to_json(&plan_of(start(json!({}), json!({ "file": PATH }))));
            let step = &saved["steps"][0];
            assert_eq!(step["kind"], json!("file"));
            assert_eq!(step["text"], json!(format!("write {PATH}")));
            assert_eq!(step["path"], json!(PATH));
            assert_eq!(
                step["content"],
                json!({ "writer": SVG_WRITER, "args": { "text": diagram_svg(&shop_graph(), &boxes(), false) } })
            );
            assert_eq!(
                saved["after"],
                json!([{
                    "kind": "notify",
                    "level": "success",
                    "text": format!("Saved the diagram of shop to {PATH}."),
                    "actions": [{
                        "label": "Reveal",
                        "feature": "relation.export-svg",
                        "target": { "kind": "app" },
                        "args": { "reveal": PATH }
                    }]
                }])
            );
            assert_eq!(
                saved["undo"],
                json!({ "cannot": "Nothing is written to a deployment; the file can be deleted." })
            );
        }

        #[test]
        fn shows_the_file_saved_in_its_folder_from_reveal_and_opens_it_in_no_program() {
            let mut answers = JsonObject::new();
            answers.insert("args".to_owned(), json!({ "reveal": PATH }));
            let shown = to_json(&plan_of(plan(&context_on("relation.export-svg", None), &answers).unwrap()));
            assert_eq!(
                shown["steps"],
                json!([{ "kind": "app", "text": format!("show {PATH} in its folder"), "action": REVEAL_FILE_ACTION, "args": { "path": PATH } }])
            );
        }

        #[test]
        fn writes_nothing_and_says_nothing_when_the_dialog_is_closed() {
            assert_eq!((FILE_READ.parse)(&[Reply::App(Json::Null)], &json!({})).unwrap(), Json::Null);
            let closed = plan_of(start(json!({}), json!({ "file": null })));
            assert!(closed.steps.is_empty());
            assert!(closed.after.is_empty());
        }

        #[test]
        fn writes_nothing_for_a_diagram_without_collections() {
            let empty = ReferenceGraph { collections: Vec::new(), relations: Vec::new(), ..shop_graph() };
            let planned = plan_of(start(json!({ "graph": empty, "boxes": [] }), json!({})));
            assert!(planned.steps.is_empty());
        }

        #[test]
        fn is_allowed_on_a_read_only_connection_it_writes_nothing_to_a_deployment() {
            let saved = plan_of(start(json!({}), json!({ "file": PATH })));
            assert!(saved.steps.iter().all(|step| matches!(step, Step::File(_))));
        }
    }
}
