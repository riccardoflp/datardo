//! Ported from `src/features/aggregate/write-output.ts`
//! Feature: aggregate.write-output
//!
//! Runs a pipeline whose last enabled stage, up to the stage shown, is `$out` or `$merge`: the server writes its
//! output into a collection instead of returning it. One step, the whole pipeline without paging, given up after 600
//! seconds.
//!
//! The danger follows D39: `$out` onto a collection that exists replaces it whole, so the plan is destructive and the
//! name of that collection is typed (`reports.archive` when the stage names another database); `$out` to a collection
//! that does not exist yet, and `$merge` in every form, are confirmed with one button. Whether the collection exists is
//! read each time the confirmation opens, with the names of its database (`palette.find-collections`); a view of that
//! name is not a collection, and a read that gives nothing usable takes the collection as existing. The server writes
//! the documents itself, so nothing is recorded for undo and nothing is published for redis-oplog.

use super::build::{WriteStage, built_pipeline};
use super::edit_as_text::stages_of_editor;
use super::mongosh::format::{Layout, formatted_value};
use super::run::{aggregate_request, page_time_limit_ms};
use super::text;
use super::types::{
    PipelinePlace, collection_target, editor_of, editor_plan, makers_of, place_of, run_after, up_to_index,
};
use crate::runner::kill::without_run_comment;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::EngineRequest;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, EngineStep, Level, OperationFeature, Outcome, Plan, Step, Undo,
    need_read, refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// How many times the time limit of the query a pipeline that writes may take: it goes through every document.
pub const WRITE_TIME_FACTOR: u64 = 10;

/// The collection a stage that writes names: its database and its name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WriteTarget {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The collection `$out` or `$merge` writes to: a name, or `{ db, coll }` (`into` for `$merge`).
#[must_use]
pub fn write_target(stage: &WriteStage, database: &str) -> Option<WriteTarget> {
    let named = match (&stage.body, stage.name.as_str()) {
        (Json::Object(body), "$merge") => body.get("into"),
        (body, _) => Some(body),
    };
    match named {
        Some(Json::String(collection)) => {
            Some(WriteTarget { database: database.to_owned(), collection: collection.clone() })
        }
        Some(Json::Object(fields)) => {
            let collection = fields.get("coll").and_then(Json::as_str)?;
            let database = fields.get("db").and_then(Json::as_str).unwrap_or(database);
            Some(WriteTarget { database: database.to_owned(), collection: collection.to_owned() })
        }
        _ => None,
    }
}

/// The name the user types: the collection, with its database before it when it is not the pipeline's database.
#[must_use]
pub fn typed_name(target: &WriteTarget, place: &PipelinePlace) -> String {
    if target.database == place.database {
        target.collection.clone()
    } else {
        format!("{}.{}", target.database, target.collection)
    }
}

/// Whether the names read hold the collection: a collection or a bucket's files, not a view. Unknown: it exists.
#[must_use]
pub fn collection_exists(names: Option<&Json>, target: &WriteTarget) -> bool {
    let Some(list) = names.and_then(Json::as_object).and_then(|names| names.get("names")).and_then(Json::as_array)
    else {
        return true;
    };
    list.iter().filter_map(Json::as_object).any(|each| {
        let name = match each.get("name") {
            Some(Json::String(name)) if each.get("database").and_then(Json::as_str) == Some(&target.database) => name,
            _ => return false,
        };
        let kind = each.get("kind").and_then(Json::as_str);
        if kind == Some("bucket") {
            return target.collection == format!("{name}.files") || target.collection == format!("{name}.chunks");
        }
        kind != Some("view") && *name == target.collection
    })
}

/// The danger of the plan: destructive for `$out` onto a collection that exists, confirm otherwise.
#[must_use]
pub fn write_danger(stage: &WriteStage, exists: bool, name: &str) -> Danger {
    let question = text::write_output::question(&stage.name, &formatted_value(&stage.body, Layout::OneLine));
    if stage.name == "$out" && exists {
        return Danger::Destructive {
            text: format!("{question}\n{}", text::write_output::replaces(name)),
            button: text::write_output::BUTTON.to_owned(),
            name: name.to_owned(),
        };
    }
    Danger::Confirm {
        text: format!("{question}\n{}", text::write_output::MODIFIES),
        button: text::write_output::BUTTON.to_owned(),
    }
}

fn write_plan(
    place: &PipelinePlace,
    pipeline: Vec<Json>,
    stage: &WriteStage,
    danger: Danger,
    limit_ms: u64,
) -> Outcome {
    let sent = aggregate_request(place, pipeline, limit_ms);
    // The step is shown without the comment of its run, which the runner writes as it sends it (`runner.cancel`).
    let shown = EngineRequest::Mongodb(without_run_comment(&sent));
    let request = EngineRequest::Mongodb(sent);
    let step = EngineStep {
        text: step_text(StepToWrite::Engine(&shown), Some(&collection_target(place))),
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
        fed: None,
    };
    let written = text::results::written(&stage.name, &formatted_value(&stage.body, Layout::OneLine));
    let after = vec![
        After::Notify { level: Level::Success, text: written, actions: None, details: None, element: None },
        After::Refresh { connection: Some(place.connection.clone()) },
    ];
    run(Plan {
        title: text::write_output::TITLE.to_owned(),
        steps: vec![Step::Engine(step)],
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: text::write_output::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    })
}

/// Runs a pipeline that writes, after its confirmation, with ten times the time limit of the query (none when the
/// setting is 0); a pipeline that does not write is run as a read.
///
/// # Errors
/// When the setting of the time limit is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Ok(run(editor_plan(text::write_output::TITLE, vec![], vec![])));
    };
    let editor = editor_of(context, answers);
    let read = match stages_of_editor(&editor, &mut makers_of(context)) {
        Ok(read) => read,
        Err(message) => return Ok(refuse("aggregate.write-output/invalid-stage", message)),
    };
    #[allow(clippy::cast_possible_wrap)]
    let up_to = if editor.text.is_none() { up_to_index(&editor) } else { read.stages.len() as i64 - 1 };
    let built = match built_pipeline(&read.stages, up_to, &mut makers_of(context)) {
        Ok(built) => built,
        Err(error) => return Ok(refuse("aggregate.write-output/invalid-stage", error.message)),
    };
    let Some(stage) = built.writes else {
        return Ok(run(editor_plan(text::plans::RUN, vec![], vec![run_after(&place, &editor)])));
    };
    if place.read_only {
        return Ok(refuse(
            "aggregate.write-output/read-only",
            text::errors::read_only_writes(&place.connection_name, &stage.name),
        ));
    }
    let target = write_target(&stage, &place.database)
        .unwrap_or_else(|| WriteTarget { database: place.database.clone(), collection: String::new() });
    if stage.name == "$out" && !answers.contains_key("names") {
        return Ok(need_read(
            "names",
            "palette.find-collections",
            json!({ "connection": place.connection.as_str(), "databases": [target.database] }),
        ));
    }
    let exists = stage.name == "$out" && collection_exists(answers.get("names"), &target);
    let danger = write_danger(&stage, exists, &typed_name(&target, &place));
    let limit_ms = WRITE_TIME_FACTOR.saturating_mul(page_time_limit_ms(context)?);
    Ok(write_plan(&place, built.pipeline, &stage, danger, limit_ms))
}

/// Feature: aggregate.write-output.
pub const WRITE_OUTPUT: OperationFeature = OperationFeature { id: "aggregate.write-output", plan };

#[cfg(test)]
mod tests {
    mod aggregate_write_output {
        use super::super::*;
        use crate::aggregate::testing::{
            answered, context_on, editor_of, found_names as names, off, outcome_json, plan_of, stage,
        };
        use crate::aggregate::types::PipelineEditor;
        use crate::connection::testing::assert_match;
        use datardo_shared::json::to_json;

        fn paid_out(target: &str) -> PipelineEditor {
            editor_of(vec![stage("$match", "{ status: \"paid\" }"), stage("$out", target)], None)
        }

        fn written(editor: &PipelineEditor, existing: Option<Json>, read_only: bool) -> Decided<Outcome> {
            let more = existing.map_or_else(|| json!({}), |names| json!({ "names": names }));
            plan(&context_on("aggregate.write-output", read_only), &answered(editor, &more))
        }

        #[test]
        fn reads_the_names_of_the_database_before_a_out() {
            assert_eq!(
                outcome_json(written(&paid_out("\"paid_orders\""), None, false)),
                json!({ "kind": "read", "need": { "key": "names", "read": "palette.find-collections",
                    "args": { "connection": "c-local", "databases": ["shop"] } } })
            );
        }

        #[test]
        fn confirms_a_out_to_a_new_collection_without_a_field_to_type() {
            let plan = plan_of(written(&paid_out("\"paid_orders\""), Some(names(&["orders"])), false));
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "confirm",
                    "text": "Run this pipeline? Its $out stage writes to \"paid_orders\".\nThis modifies the database. Select an earlier stage to preview without writing.",
                    "button": "Run",
                })
            );
            assert_eq!(
                plan.steps[0].text(),
                "db.orders.aggregate([{ $match: { status: \"paid\" } }, { $out: \"paid_orders\" }], { allowDiskUse: true, maxTimeMS: 600000 })"
            );
            assert!(matches!(plan.undo, Undo::Cannot { .. }));
            assert!(!plan.publishes);
        }

        #[test]
        fn writes_with_ten_times_the_time_limit_of_the_setting_none_when_it_is_0_and_carries_the_comment_of_its_run() {
            let on = |seconds: u64| {
                let mut context = context_on("aggregate.write-output", false);
                let mut state = (*context.state).clone();
                state.settings.stored =
                    serde_json::from_value(json!({ "datardo.query.timeLimitSeconds": seconds })).unwrap();
                context.state = std::sync::Arc::new(state);
                let more = json!({ "names": names(&["orders"]) });
                plan_of(plan(&context, &answered(&paid_out("\"paid_orders\""), &more)))
            };
            let five = on(5);
            assert!(five.steps[0].text().ends_with("{ allowDiskUse: true, maxTimeMS: 50000 })"));
            let none = on(0);
            assert!(none.steps[0].text().ends_with("{ allowDiskUse: true })"));
            let Step::Engine(step) = &none.steps[0] else { panic!("an engine step") };
            let EngineRequest::Mongodb(sent) = &step.request else { panic!("a MongoDB request") };
            assert_eq!((sent.time_limit_ms, sent.arguments[1]["comment"].clone()), (None, json!("datardo:run")));
        }

        #[test]
        fn asks_to_type_the_name_of_a_collection_a_out_replaces() {
            let plan = plan_of(written(&paid_out("\"archive\""), Some(names(&["orders", "archive"])), false));
            assert_match(&to_json(&plan.danger), &json!({ "kind": "destructive", "name": "archive", "button": "Run" }));
            let Danger::Destructive { text, .. } = &plan.danger else { panic!("Expected a destructive danger") };
            assert!(text.contains("It replaces the collection archive: the documents it holds now are lost."));
        }

        #[test]
        fn asks_to_type_db_coll_for_a_out_to_another_database_and_the_collection_itself() {
            let other = paid_out("{ db: \"reports\", coll: \"archive\" }");
            assert_match(
                &to_json(&plan_of(written(&other, Some(names(&["reports.archive"])), false)).danger),
                &json!({ "kind": "destructive", "name": "reports.archive" }),
            );
            assert_match(
                &to_json(&plan_of(written(&other, Some(names(&["orders"])), false)).danger),
                &json!({ "kind": "confirm" }),
            );
            assert_match(
                &to_json(&plan_of(written(&paid_out("\"orders\""), Some(names(&["orders"])), false)).danger),
                &json!({ "kind": "destructive", "name": "orders" }),
            );
        }

        #[test]
        fn asks_no_name_for_a_merge() {
            let merge = editor_of(vec![stage("$merge", "{ into: \"archive\", whenMatched: \"replace\" }")], None);
            assert_match(&to_json(&plan_of(written(&merge, None, false)).danger), &json!({ "kind": "confirm" }));
        }

        #[test]
        fn refuses_on_a_read_only_connection_without_reading_the_names() {
            assert_eq!(
                outcome_json(written(&paid_out("\"paid_orders\""), None, true)),
                json!({
                    "kind": "refuse",
                    "code": "aggregate.write-output/read-only",
                    "message": "The connection Production is read-only. Pipelines ending with $out write to the database.",
                })
            );
        }

        #[test]
        fn writes_nothing_while_stage_1_is_shown_or_the_out_is_disabled() {
            let shown = plan_of(written(&PipelineEditor { shown: Some(0), ..paid_out("\"x\"") }, None, false));
            assert!(shown.steps.is_empty());
            assert_match(&to_json(&shown.after[0]), &json!({ "kind": "start", "feature": "aggregate.run" }));
            let disabled =
                plan_of(written(&editor_of(vec![stage("$match", "{}"), off("$out", "\"x\"")], None), None, false));
            assert!(disabled.steps.is_empty());
        }

        #[test]
        fn refuses_a_out_that_is_not_last() {
            let outcome = outcome_json(written(
                &editor_of(vec![stage("$out", "\"copy\""), stage("$limit", "5")], None),
                None,
                false,
            ));
            assert_match(&outcome, &json!({ "kind": "refuse", "code": "aggregate.write-output/invalid-stage" }));
            assert!(outcome["message"].as_str().unwrap().contains("$out must be the last stage of the pipeline"));
        }
    }
}
