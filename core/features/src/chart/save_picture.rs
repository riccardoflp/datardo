//! Ported from `src/features/chart/save-picture.ts`
//! Feature: chart.save-picture
//!
//! Writes the chart as it is drawn to a PNG file the user chooses. The picture is made by the window, which draws the
//! chart, and given as the arguments of the intent; the plan asks where with the system's save dialog (the app read
//! `chart.save-picture:file`, which answers the path, or null when the dialog was closed), then writes it. Nothing is
//! sent to the server.

use super::text;
use super::types::{CHART_TYPES, ChartType};
use crate::nav::types::start_args;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, FileAction, FileContent, FileStep, Level, NO_DANGER, OperationFeature,
    Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo, need_read, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use serde_json::json;

/// The writer of the main process that writes a picture given as base64 (`FileStep.content`).
pub const PICTURE_WRITER: &str = "chart.picture";

/// The identifier of the read of the file's place, with the system's save dialog.
pub const FILE_READ_ID: &str = "chart.save-picture:file";

/// The app action of the main process that shows the system's save dialog and answers the path chosen.
pub const CHOOSE_FILE_ACTION: &str = "chart.choose-file";

/// What **Save picture…** is started with: the collection of the tab, the type drawn, and the picture as base64.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PictureArgs {
    /// The collection of the tab.
    pub collection: String,
    /// The type drawn.
    pub type_: ChartType,
    /// The picture as base64.
    pub picture: String,
}

/// Whether a character is one of `\ / : * ? " < > |`, which a file's name cannot hold on every system.
fn is_forbidden(character: char) -> bool {
    matches!(character, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

/// The name the dialog proposes: the collection and the type, `orders-bar.png`; each run of the characters
/// `\ / : * ? " < > |` of the collection's name is written `_`.
#[must_use]
pub fn picture_name(collection: &str, type_: ChartType) -> String {
    let mut name = String::new();
    let mut in_run = false;
    for character in collection.chars() {
        if is_forbidden(character) {
            if !in_run {
                name.push('_');
            }
            in_run = true;
        } else {
            name.push(character);
            in_run = false;
        }
    }
    format!("{name}-{}.png", text::type_word(type_))
}

/// What the save dialog is asked with: its title **Save chart**, the name it proposes, the kind *PNG image*.
#[must_use]
pub fn dialog_args(args: &PictureArgs) -> Json {
    json!({
        "title": text::picture::TITLE,
        "name": picture_name(&args.collection, args.type_),
        "kind": text::picture::KIND,
        "extensions": ["png"],
    })
}

fn picture_args(answers: &Answers) -> Option<PictureArgs> {
    let args = start_args(answers);
    let collection = args.get("collection")?.as_str()?;
    let picture = args.get("picture")?.as_str()?;
    let named = args.get("type")?.as_str()?;
    let type_ = CHART_TYPES.into_iter().find(|each| text::type_word(*each) == named)?;
    Some(PictureArgs { collection: collection.to_owned(), type_, picture: picture.to_owned() })
}

fn nothing() -> Plan {
    Plan {
        title: text::picture::PLAN.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::picture::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }
}

/// Feature: chart.save-picture — asks for the file, then writes the picture to it; nothing when the dialog is closed.
///
/// # Errors
///
/// When it is started without `{ collection, type, picture }` from the Chart section.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(args) = picture_args(answers) else {
        return Err(Failure::new("chart.save-picture needs { collection, type, picture } from the Chart section."));
    };
    let Some(file) = answers.get("file") else {
        return Ok(need_read("file", FILE_READ_ID, dialog_args(&args)));
    };
    let file = match file {
        Json::String(file) if !js_trim(file).is_empty() => file,
        _ => return Ok(run(nothing())),
    };
    Ok(run(Plan {
        steps: vec![Step::File(FileStep {
            text: format!("write {file}"),
            on_failure: None,
            group: None,
            action: FileAction::Write,
            path: file.clone(),
            content: Some(FileContent { writer: PICTURE_WRITER.to_owned(), args: json!({ "picture": args.picture }) }),
        })],
        after: vec![After::Notify {
            level: Level::Success,
            text: text::picture::saved(file),
            actions: None,
            details: None,
            element: None,
        }],
        ..nothing()
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "chart.save-picture", plan };

/// `chart.save-picture:file`: the system's save dialog, an app read that answers the path.
///
/// # Errors
///
/// Never.
pub fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: CHOOSE_FILE_ACTION.to_owned(), args: args.clone() }))
}

/// `chart.save-picture:file`: the path chosen, or null when the dialog was closed.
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

/// `chart.save-picture:file`: the system's save dialog, an app read that answers the path, or null when closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

#[cfg(test)]
mod tests {
    mod chart_save_picture {
        use super::super::*;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::{JsonObject, to_json};
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use std::sync::Arc;

        fn context() -> Context {
            Context {
                feature: FeatureId::from("chart.save-picture"),
                now: 1_763_400_000_000.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(initial_state()),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        fn answers(more: Json) -> Answers {
            let mut answers = JsonObject::new();
            answers
                .insert("args".to_owned(), json!({ "collection": "orders", "type": "bar", "picture": "iVBORw0KGgo=" }));
            if let Json::Object(more) = more {
                answers.extend(more);
            }
            answers
        }

        fn planned(more: Json) -> Json {
            to_json(&plan(&context(), &answers(more)).unwrap())
        }

        #[test]
        fn proposes_the_name_of_the_collection_and_the_type() {
            assert_eq!(picture_name("orders", ChartType::Bar), "orders-bar.png");
            assert_eq!(picture_name("a:b", ChartType::Histogram), "a_b-histogram.png");
            assert_eq!(picture_name("a/\\b", ChartType::Pie), "a_b-pie.png");
        }

        #[test]
        fn asks_for_the_file_first_in_the_system_s_save_dialog_titled_save_chart_for_png_images() {
            assert_eq!(
                planned(json!({})),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "file",
                        "read": "chart.save-picture:file",
                        "args": { "title": "Save chart", "name": "orders-bar.png", "kind": "PNG image", "extensions": ["png"] }
                    }
                })
            );
            let request = (FILE_READ.request)(&context(), &json!({ "title": "Save chart" })).unwrap();
            let ReadStart::Request(request) = request else { panic!("expected a request") };
            assert_eq!(
                to_json(&request),
                json!({ "kind": "app", "action": "chart.choose-file", "args": { "title": "Save chart" } })
            );
            assert_eq!(
                (FILE_READ.parse)(&[Reply::App(json!("orders-bar.png"))], &Json::Null).unwrap(),
                json!("orders-bar.png")
            );
        }

        #[test]
        fn writes_nothing_and_says_nothing_when_the_dialog_is_cancelled() {
            assert_eq!((FILE_READ.parse)(&[Reply::App(Json::Null)], &Json::Null).unwrap(), Json::Null);
            let outcome = planned(json!({ "file": null }));
            assert_eq!(json!([outcome["plan"]["steps"], outcome["plan"]["after"]]), json!([[], []]));
        }

        #[test]
        fn writes_the_picture_to_the_file_chosen_and_says_so() {
            let path = "C:\\Users\\me\\orders-bar.png";
            assert_eq!(
                planned(json!({ "file": path })),
                json!({
                    "kind": "run",
                    "plan": {
                        "title": "Save the chart as a picture",
                        "steps": [{
                            "kind": "file",
                            "text": format!("write {path}"),
                            "action": "write",
                            "path": path,
                            "content": { "writer": PICTURE_WRITER, "args": { "picture": "iVBORw0KGgo=" } }
                        }],
                        "danger": { "kind": "none" },
                        "undo": { "cannot": "The file is written, and deleting it is up to the user." },
                        "publishes": false,
                        "after": [{ "kind": "notify", "level": "success", "text": format!("Saved the chart to {path}.") }]
                    }
                })
            );
        }

        #[test]
        fn sends_nothing_to_the_server_so_it_is_allowed_on_a_read_only_connection() {
            let outcome = planned(json!({ "file": "orders-bar.png" }));
            let kinds: Vec<&Json> =
                outcome["plan"]["steps"].as_array().unwrap().iter().map(|step| &step["kind"]).collect();
            assert_eq!(kinds, [&json!("file")]);
        }

        #[test]
        fn needs_the_picture_of_the_chart_section() {
            let mut answers = JsonObject::new();
            answers.insert("args".to_owned(), json!({ "collection": "orders", "type": "bar" }));
            let failure = plan(&context(), &answers).unwrap_err();
            assert!(failure.message.contains("collection, type, picture"));
        }
    }
}
