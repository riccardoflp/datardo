//! Ported from `src/features/aggregate/types.ts`
//! What the cards of the aggregate area share: the pipeline of a collection tab (its stages, the stage shown, the text
//! while it is shown, the stage of the last error), where it is (the collection, its connection, its tab), how it is
//! read from the arguments of a feature and from the memory of its tab, and the app step that sets it.
//!
//! The pipeline of a tab is kept in the tab's memory (`TabMemory.pipeline`) as the JSON of [`PipelineEditor`], so
//! that `tab.restore` brings back its stages, the disabled ones and the stage shown (`aggregate.show`).

use super::mongosh::helpers::Makers;
use crate::monitor::parts::ejson::json_text;
use datardo_shared::feature::{After, Answers, AppStep, Context, NO_DANGER, Plan, Step, Undo};
use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{Tab, TabShows};
use datardo_shared::target::Target;
use datardo_shared::text_units::js_trim;
use serde::Serialize;
use serde_json::json;

/// One stage of a pipeline: its name (`$match`), its body in mongosh syntax, and whether it is enabled.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Stage {
    /// Its name.
    pub name: String,
    /// Its body.
    pub body: String,
    /// Whether it is sent.
    pub enabled: bool,
}

impl Stage {
    /// A stage of a name and a body.
    #[must_use]
    pub fn new(name: &str, body: &str, enabled: bool) -> Self {
        Self { name: name.to_owned(), body: body.to_owned(), enabled }
    }
}

/// The text of a pipeline while it is shown, and the message while it is marked as invalid.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct EditorText {
    /// What it holds.
    pub value: String,
    /// The message while it is marked as invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid: Option<String>,
}

/// The stage the last run stopped on, from 0, with its message (`aggregate.stage-marks`).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct StageError {
    /// The stage, from 0.
    #[serde(serialize_with = "serialize_js_number")]
    pub stage: f64,
    /// The message.
    pub message: String,
}

/// The pipeline of a collection tab, as the pipeline editor shows it. Its JSON has its fields in the order the
/// TypeScript writes a pipeline read back: the stages, the text, the error, the stage shown.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct PipelineEditor {
    /// The stages.
    pub stages: Vec<Stage>,
    /// While the text is shown: what it holds, and the message while it is marked as invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<EditorText>,
    /// The stage the last run stopped on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<StageError>,
    /// The stage shown, from 0; absent while the whole pipeline is shown. Never the last stage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<i64>,
}

impl PipelineEditor {
    /// An editor of these stages, the whole pipeline shown.
    #[must_use]
    pub fn of(stages: Vec<Stage>) -> Self {
        Self { stages, ..Self::default() }
    }

    /// The stage at an index from 0, which may be before the first.
    #[must_use]
    pub fn stage_at(&self, index: i64) -> Option<&Stage> {
        usize::try_from(index).ok().and_then(|index| self.stages.get(index))
    }

    /// The number of stages, as a signed index.
    #[must_use]
    pub fn count(&self) -> i64 {
        i64::try_from(self.stages.len()).unwrap_or(i64::MAX)
    }
}

/// A pipeline with no stages, shown as stages.
#[must_use]
pub fn empty_editor() -> PipelineEditor {
    PipelineEditor::default()
}

/// The stages that may write: the last enabled stage only (`aggregate.build`).
pub const WRITE_STAGE_NAMES: &[&str] = &["$out", "$merge"];

/// The Atlas Search stages, which the server takes only as the first enabled stage.
pub const FIRST_STAGE_NAMES: &[&str] = &["$search", "$searchMeta", "$vectorSearch"];

/// The name of a stage as it is sent: trimmed.
#[must_use]
pub fn stage_name(stage: &Stage) -> &str {
    js_trim(&stage.name)
}

/// The index, from 0, of the last stage the pipeline is sent up to: the stage shown, or the last stage.
#[must_use]
pub fn up_to_index(editor: &PipelineEditor) -> i64 {
    editor.shown.unwrap_or(editor.count() - 1)
}

/// The editor with its stage shown kept only when it is a stage before the last, as the rules of the cards say.
#[must_use]
pub fn normalized(mut editor: PipelineEditor) -> PipelineEditor {
    editor.shown = editor.shown.filter(|shown| *shown >= 0 && *shown < editor.count() - 1);
    editor
}

/// What becomes of the mark of error when the stages change: it stays on its stage, or it goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ErrorMark {
    /// It stays on its stage.
    KeepError,
    /// It goes.
    ClearError,
}

/// The editor with other stages, and the stage shown given (`None` shows the whole pipeline).
#[must_use]
pub fn with_stages(editor: &PipelineEditor, stages: Vec<Stage>, shown: Option<i64>, mark: ErrorMark) -> PipelineEditor {
    #[allow(clippy::cast_precision_loss)]
    let count = stages.len() as f64;
    let error = match mark {
        ErrorMark::KeepError => editor.error.clone().filter(|error| error.stage < count),
        ErrorMark::ClearError => None,
    };
    normalized(PipelineEditor { stages, text: editor.text.clone(), error, shown })
}

fn read_stage(value: &Json) -> Option<Stage> {
    let record = value.as_object()?;
    let name = record.get("name")?.as_str()?;
    let body = record.get("body")?.as_str()?;
    Some(Stage {
        name: name.to_owned(),
        body: body.to_owned(),
        enabled: record.get("enabled") != Some(&Json::Bool(false)),
    })
}

fn read_text(value: Option<&Json>) -> Option<EditorText> {
    let record = value?.as_object()?;
    let text = record.get("value")?.as_str()?;
    let invalid = record.get("invalid").and_then(Json::as_str).map(str::to_owned);
    Some(EditorText { value: text.to_owned(), invalid })
}

fn read_error(value: Option<&Json>) -> Option<StageError> {
    let record = value?.as_object()?;
    let stage = record.get("stage")?.as_f64()?;
    let message = record.get("message")?.as_str()?;
    Some(StageError { stage, message: message.to_owned() })
}

/// A whole number of a JSON value, as `Number.isInteger` takes it, when it fits an `i64`.
#[must_use]
pub fn integer_of(value: Option<&Json>) -> Option<i64> {
    let number = value?.as_f64()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let whole = (number.fract() == 0.0 && number.abs() < 9.2e18).then_some(number as i64);
    whole
}

/// A pipeline editor read back from JSON (the arguments of a feature, the memory of a tab); `None` if not one.
#[must_use]
pub fn read_editor(value: Option<&Json>) -> Option<PipelineEditor> {
    let record = value?.as_object()?;
    let stages = record.get("stages")?.as_array()?.iter().map(read_stage).collect::<Option<Vec<Stage>>>()?;
    Some(normalized(PipelineEditor {
        stages,
        text: read_text(record.get("text")),
        error: read_error(record.get("error")),
        shown: integer_of(record.get("shown")),
    }))
}

/// The editor as JSON, for the arguments of a step and for the memory of a tab.
#[must_use]
pub fn editor_json(editor: &PipelineEditor) -> Json {
    to_json(editor)
}

/// Where a pipeline is: the collection or view of a tab, on a saved connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelinePlace {
    /// The connection.
    pub connection: ConnectionId,
    /// Its name.
    pub connection_name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Whether the tab is of a view.
    pub view: bool,
    /// The tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
}

/// The arguments a feature was started with, as an object; `None` when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> Option<&JsonObject> {
    answers.get("args").and_then(Json::as_object)
}

/// An argument the feature was started with.
#[must_use]
pub fn start_arg<'a>(answers: &'a Answers, key: &str) -> Option<&'a Json> {
    start_args(answers).and_then(|args| args.get(key))
}

fn tab_of<'a>(context: &'a Context, answers: &Answers) -> Option<&'a Tab> {
    let id = match start_arg(answers, "tab") {
        Some(Json::String(named)) => Some(TabId::from(named.as_str())),
        _ => context.state.tabs.active.clone(),
    };
    let id = id?;
    context.state.tabs.tabs.iter().find(|tab| tab.id == id)
}

/// The collection of the pipeline: the collection tab named by `args.tab` or active, else the target.
#[must_use]
pub fn place_of(context: &Context, answers: &Answers) -> Option<PipelinePlace> {
    let tab = tab_of(context, answers);
    let shows = tab.and_then(|tab| match &tab.shows {
        TabShows::Collection { connection, database, collection, view } => {
            Some((connection, database, collection, *view == Some(true)))
        }
        _ => None,
    });
    let (connection, database, collection, view) = match (&shows, &context.target) {
        (Some(shows), _) => *shows,
        (None, Target::Collection { connection, database, collection }) => (connection, database, collection, false),
        (None, _) => return None,
    };
    let saved = saved_connection(&context.state.connections, connection);
    Some(PipelinePlace {
        connection: connection.clone(),
        connection_name: saved.map_or_else(|| connection.to_string(), |saved| saved.saved.name.clone()),
        read_only: saved.is_some_and(|saved| saved.saved.read_only),
        database: database.clone(),
        collection: collection.clone(),
        view,
        tab: if shows.is_some() { tab.map(|tab| tab.id.clone()) } else { None },
    })
}

/// The pipeline as a tab keeps it (`TabMemory.pipeline`): the JSON of the editor read back, so that the window and the
/// main process write the same text for the same pipeline, as `tab.restore` saves it.
#[must_use]
pub fn kept_pipeline(editor: &PipelineEditor) -> String {
    let json = editor_json(editor);
    json_text(&editor_json(&read_editor(Some(&json)).unwrap_or_else(|| editor.clone())))
}

/// The pipeline a tab kept, read back; `None` when nothing usable is kept.
#[must_use]
pub fn restored_pipeline(kept: Option<&str>) -> Option<PipelineEditor> {
    // A memory that is not the JSON of an editor (an older text) is read as no pipeline: the editor shows it empty.
    let json: Json = serde_json::from_str(kept?).ok()?;
    read_editor(Some(&json))
}

fn memory_editor(tab: Option<&Tab>) -> Option<PipelineEditor> {
    restored_pipeline(tab?.memory.as_ref()?.pipeline.as_deref())
}

/// The pipeline a feature works on: `args.pipeline` as the window sent it, or the one kept in the tab's memory.
#[must_use]
pub fn editor_of(context: &Context, answers: &Answers) -> PipelineEditor {
    read_editor(start_arg(answers, "pipeline"))
        .or_else(|| memory_editor(tab_of(context, answers)))
        .unwrap_or_else(empty_editor)
}

/// The target of the collection of a pipeline.
#[must_use]
pub fn collection_target(place: &PipelinePlace) -> Target {
    Target::Collection {
        connection: place.connection.clone(),
        database: place.database.clone(),
        collection: place.collection.clone(),
    }
}

/// Why the Operations of the pipeline cannot be undone from the undo history.
pub const TAB_ONLY: &str = "It changes the pipeline of the tab, not a deployment, so nothing is recorded.";

/// The app step that sets the pipeline of a tab (the main process keeps it in the tab's memory).
#[must_use]
pub fn editor_step(step_text: String, place: &PipelinePlace, editor: &PipelineEditor) -> Step {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(place.connection.as_str()));
    args.insert("database".to_owned(), Json::from(place.database.as_str()));
    args.insert("collection".to_owned(), Json::from(place.collection.as_str()));
    if let Some(tab) = &place.tab {
        args.insert("tab".to_owned(), Json::from(tab.as_str()));
    }
    args.insert("pipeline".to_owned(), editor_json(editor));
    Step::App(AppStep {
        text: step_text,
        on_failure: None,
        group: None,
        action: "aggregate.set-pipeline".to_owned(),
        args: Json::Object(args),
    })
}

/// A plan of app steps that runs at once and writes nothing to a deployment.
#[must_use]
pub fn editor_plan(title: &str, steps: Vec<Step>, after: Vec<After>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: TAB_ONLY.to_owned() },
        publishes: false,
        after,
    }
}

/// Runs the pipeline of the editor again from its first page (`aggregate.run`).
#[must_use]
pub fn run_after(place: &PipelinePlace, editor: &PipelineEditor) -> After {
    let mut args = JsonObject::new();
    if let Some(tab) = &place.tab {
        args.insert("tab".to_owned(), Json::from(tab.as_str()));
    }
    args.insert("pipeline".to_owned(), editor_json(editor));
    args.insert("page".to_owned(), json!(1));
    After::Start {
        feature: FeatureId::from("aggregate.run"),
        target: collection_target(place),
        args: Some(Json::Object(args)),
    }
}

/// What reading mongosh syntax needs in a feature: the time of the context, and new ids made from it with a counter, so
/// that `ObjectId()` in a stage draws no random value.
#[must_use]
pub fn makers_of(context: &Context) -> Makers<'static> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let seconds = (context.now / 1000.0).floor().max(0.0) as u64;
    let hex = format!("{seconds:08x}");
    let seconds = hex[hex.len() - 8..].to_owned();
    let mut counter: u64 = 0;
    Makers {
        now: Some(context.now),
        new_id: Some(Box::new(move || {
            counter += 1;
            format!("{seconds}0000000000{counter:06x}")
        })),
        on_plain_number: None,
    }
}

/// The stage a feature was started on, `args.stage`, from 0; `None` when none is named or it is not a stage.
#[must_use]
pub fn stage_arg(answers: &Answers, editor: &PipelineEditor) -> Option<i64> {
    integer_of(start_arg(answers, "stage")).filter(|stage| *stage >= 0 && *stage < editor.count())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_show_keeps_the_pipeline_of_a_tab {
        use super::super::*;
        use crate::aggregate::testing::{editor_of, off, stage};
        use serde_json::json;

        fn editor() -> PipelineEditor {
            editor_of(
                vec![
                    stage("$match", "{ status: \"paid\" }"),
                    off("$limit", "10"),
                    stage("$sort", "{ total: -1, _id: 1 }"),
                ],
                Some(0),
            )
        }

        // The other tests of this describe drive the main process (src/main/aggregate.ts), which stays TypeScript.
        #[test]
        fn writes_the_same_text_for_the_same_pipeline_however_it_was_built() {
            assert_eq!(restored_pipeline(Some(&kept_pipeline(&editor()))), Some(editor()));
            let stages = editor_json(&editor())["stages"].clone();
            let shuffled = read_editor(Some(&json!({ "shown": 0, "stages": stages }))).unwrap();
            assert_eq!(kept_pipeline(&shuffled), kept_pipeline(&editor()));
            assert_eq!(restored_pipeline(Some("not JSON")), None);
            assert_eq!(restored_pipeline(None), None);
        }
    }
}
