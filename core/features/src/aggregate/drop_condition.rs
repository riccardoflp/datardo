//! Ported from `src/features/aggregate/drop-condition.ts`
//! Feature: aggregate.drop-condition
//!
//! A cell or a column header dragged from the table adds its condition to the pipeline at the point the table shows:
//! the stage shown, or the last stage for the whole pipeline. That stage being an enabled `$match`, the condition is
//! merged into its body as into a filter (operators on the same field join into one range; a field of the elements of
//! an expanded array goes into the `$elemMatch` of that array); otherwise a new enabled `$match` with the condition is
//! inserted right after it, and becomes the stage shown when a stage was shown. The window that started it then runs
//! the pipeline up to that stage (`aggregate.run`), since the output of a read goes back to the control that started it.
//!
//! Started with `{ field, condition, within? }`: the dotted field, its condition as canonical Extended JSON (the value
//! for **equals**, `{ $lte: 50 }` for **to**…, as the drag and drop of the query bar makes it), and the expanded array
//! the field is an element field of.

use super::edit_as_text::{applied_editor, stages_of_editor, with_text_kept};
use super::mongosh::format::{Layout, formatted_value, is_typed_value};
use super::mongosh::parse::{js_ordered, value_of};
use super::text;
use super::types::{
    ErrorMark, PipelineEditor, Stage, editor_of, editor_plan, editor_step, makers_of, place_of, stage_name, start_arg,
    up_to_index, with_stages,
};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// The element of the table a cell or a header is dragged from, onto the pipeline editor.
pub const DROP_ELEMENT: &str = "aggregate.drop-condition@table";

/// An object of query operators, `{ $gte: 1, $lt: 5 }`, not a value of a BSON type.
fn operator_object(value: Option<&Json>) -> Option<&JsonObject> {
    let object = value?.as_object()?;
    let operators = !is_typed_value(value?) && !object.is_empty() && object.keys().all(|key| key.starts_with('$'));
    operators.then_some(object)
}

/// `{ ...object, [key]: value }`, the keys in the order of a JavaScript object.
fn with_key(object: &JsonObject, key: &str, value: Json) -> JsonObject {
    let mut merged = object.clone();
    merged.insert(key.to_owned(), value);
    js_ordered(merged)
}

fn with_field(filter: &JsonObject, key: &str, condition: &Json) -> JsonObject {
    let merged = match (operator_object(Some(condition)), operator_object(filter.get(key))) {
        (Some(condition), Some(existing)) => {
            let mut merged = existing.clone();
            merged.extend(condition.clone());
            Json::Object(js_ordered(merged))
        }
        _ => condition.clone(),
    };
    with_key(filter, key, merged)
}

/// A filter with a condition merged into it, as the drag and drop of the query bar merges it.
#[must_use]
pub fn merged_condition(filter: &JsonObject, key: &str, condition: &Json, within: Option<&str>) -> JsonObject {
    let element = within.and_then(|within| key.strip_prefix(within)?.strip_prefix('.').map(|rest| (within, rest)));
    let Some((within, element)) = element else {
        return with_field(filter, key, condition);
    };
    let target = operator_object(filter.get(within)).cloned().unwrap_or_default();
    let elements = target.get("$elemMatch").and_then(Json::as_object).cloned().unwrap_or_default();
    let elem_match = with_field(&elements, element, condition);
    let merged = with_key(&target, "$elemMatch", Json::Object(elem_match));
    with_key(filter, within, Json::Object(merged))
}

fn match_at(editor: &PipelineEditor, index: i64) -> Option<&Stage> {
    editor.stage_at(index).filter(|stage| stage.enabled && stage_name(stage) == "$match")
}

/// What the editor says while a cell is dragged over it: where the condition will go.
#[must_use]
pub fn drop_target(editor: &PipelineEditor) -> String {
    let index = up_to_index(editor);
    let number = usize::try_from(index + 1).unwrap_or(0);
    if match_at(editor, index).is_some() {
        return text::drop::into(number);
    }
    if index < 0 { text::drop::AS_NEW.to_owned() } else { text::drop::after(number) }
}

struct Dropped {
    field: String,
    condition: Json,
    within: Option<String>,
}

fn dropped_of(answers: &Answers) -> Option<Dropped> {
    let field = start_arg(answers, "field")?.as_str().filter(|field| !field.is_empty())?;
    let condition = start_arg(answers, "condition")?.clone();
    let within = start_arg(answers, "within").and_then(Json::as_str).map(str::to_owned);
    Some(Dropped { field: field.to_owned(), condition, within })
}

/// The editor after the drop and the text of its step, or why the stage cannot take it.
fn change_of(
    editor: &PipelineEditor,
    dropped: &Dropped,
    context: &Context,
    collection: &str,
) -> Result<(PipelineEditor, String), String> {
    let index = up_to_index(editor);
    let number = usize::try_from(index + 1).unwrap_or(0);
    let mut condition = JsonObject::new();
    condition.insert(dropped.field.clone(), dropped.condition.clone());
    let added = formatted_value(&Json::Object(condition), Layout::OneLine);
    let within = dropped.within.as_deref();
    if let Some(stage) = match_at(editor, index) {
        let parsed = if js_trim(&stage.body).is_empty() {
            Ok(Json::Object(JsonObject::new()))
        } else {
            value_of(&stage.body, &mut makers_of(context))
        };
        let filter = match &parsed {
            Ok(value @ Json::Object(filter)) if !is_typed_value(value) => filter,
            Ok(_) => return Err(text::errors::fix_before_drop(number, text::errors::NOT_AN_OBJECT)),
            Err(error) => return Err(text::errors::fix_before_drop(number, &error.message)),
        };
        let filter = merged_condition(filter, &dropped.field, &dropped.condition, within);
        let body = formatted_value(&Json::Object(filter), Layout::Filter);
        let stages = editor
            .stages
            .iter()
            .enumerate()
            .map(|(place, each)| {
                if i64::try_from(place).ok() == Some(index) {
                    Stage { body: body.clone(), ..each.clone() }
                } else {
                    each.clone()
                }
            })
            .collect();
        let step = text::steps::add_into(&added, number, "$match", collection);
        return Ok((with_stages(editor, stages, editor.shown, ErrorMark::KeepError), step));
    }
    let filter = merged_condition(&JsonObject::new(), &dropped.field, &dropped.condition, within);
    let inserted = Stage {
        name: "$match".to_owned(),
        body: formatted_value(&Json::Object(filter), Layout::Filter),
        enabled: true,
    };
    let stage_text = format!("$match {}", inserted.body);
    let mut stages = editor.stages.clone();
    stages.insert(number.min(stages.len()), inserted);
    let shown = editor.shown.map(|_| index + 1);
    let step = if index < 0 {
        text::steps::insert_first(&stage_text, collection)
    } else {
        text::steps::insert_after(&stage_text, number, collection)
    };
    Ok((with_stages(editor, stages, shown, ErrorMark::KeepError), step))
}

/// Adds the condition dropped to the pipeline; the window runs it up to the stage that received it.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let (Some(place), Some(dropped)) = (place_of(context, answers), dropped_of(answers)) else {
        return Ok(run(editor_plan(text::plans::DROP_CONDITION, vec![], vec![])));
    };
    let editor = editor_of(context, answers);
    if let Err(message) = stages_of_editor(&editor, &mut makers_of(context)) {
        return Ok(refuse("aggregate.drop-condition/invalid-text", message));
    }
    let applied = applied_editor(&editor, &mut makers_of(context)).unwrap_or_else(|| editor.clone());
    let (changed, step) = match change_of(&applied, &dropped, context, &place.collection) {
        Ok(change) => change,
        Err(refused) => return Ok(refuse("aggregate.drop-condition/invalid-stage", refused)),
    };
    let after = with_text_kept(&editor, changed);
    Ok(run(editor_plan(text::plans::DROP_CONDITION, vec![editor_step(step, &place, &after)], vec![])))
}

/// Feature: aggregate.drop-condition.
pub const DROP_CONDITION: OperationFeature = OperationFeature { id: "aggregate.drop-condition", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_drop_condition {
        use super::super::*;
        use crate::aggregate::testing::{
            context_on, editor_after, editor_of, names, plan_of, stage, value, with_pipeline,
        };
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn dropped(editor: &PipelineEditor, field: &str, condition: &str, within: Option<&str>) -> Json {
            let mut args = json!({ "field": field, "condition": value(condition) });
            if let Some(within) = within {
                args["within"] = json!(within);
            }
            editor_after(&plan_of(plan(&context_on("aggregate.drop-condition", false), &with_pipeline(editor, args))))
        }

        #[test]
        fn creates_stage_1_on_an_empty_pipeline_and_leaves_the_run_to_the_window() {
            let answers = with_pipeline(&editor_of(vec![], None), json!({ "field": "status", "condition": "paid" }));
            let plan = plan_of(plan(&context_on("aggregate.drop-condition", false), &answers));
            assert_eq!(editor_after(&plan)["stages"], json!([to_json(&stage("$match", "{ status: \"paid\" }"))]));
            assert_eq!(plan.steps[0].text(), "add the stage $match { status: \"paid\" } to the pipeline of orders");
            assert!(plan.after.is_empty());
        }

        #[test]
        fn joins_operators_on_the_same_field_into_one_range() {
            let editor = editor_of(vec![stage("$match", "{ total: { $gte: 10 } }")], None);
            let after = dropped(&editor, "total", "{ $lte: 50 }", None);
            assert_eq!(after["stages"][0]["body"], json!("{ total: { $gte: 10, $lte: 50 } }"));
        }

        #[test]
        fn adds_a_match_after_a_stage_that_is_not_one() {
            let editor = editor_of(vec![stage("$match", "{}"), stage("$group", "{ _id: \"$customer\" }")], None);
            let after = dropped(&editor, "_id", "ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")", None);
            assert_eq!(
                after["stages"][2],
                to_json(&stage("$match", "{ _id: ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\") }"))
            );
            assert_eq!(drop_target(&editor), "Drop to add the condition as a new $match after stage 2");
        }

        #[test]
        fn inserts_the_match_after_the_stage_shown_and_shows_it() {
            let editor = editor_of(vec![stage("$group", "{ _id: \"$a\" }"), stage("$sort", "{ _id: 1 }")], Some(0));
            let after = dropped(&editor, "n", "1", None);
            assert_eq!(names(&after), ["$group", "$match", "$sort"]);
            assert_eq!(after["shown"], json!(1));
        }

        #[test]
        fn puts_a_field_of_an_expanded_array_into_the_elem_match_of_the_array() {
            let after = dropped(&editor_of(vec![], None), "items.sku", "\"A1\"", Some("items"));
            assert_eq!(after["stages"][0]["body"], json!("{ items: { $elemMatch: { sku: \"A1\" } } }"));
        }

        #[test]
        fn changes_nothing_in_a_stage_whose_body_does_not_parse() {
            let answers = with_pipeline(
                &editor_of(vec![stage("$match", "{ a: ")], None),
                json!({ "field": "b", "condition": 1 }),
            );
            let outcome = plan(&context_on("aggregate.drop-condition", false), &answers);
            let Ok(Outcome::Refuse { code, message }) = outcome else { panic!("Expected a refusal, got {outcome:?}") };
            assert_eq!(code.as_str(), "aggregate.drop-condition/invalid-stage");
            assert!(message.starts_with("Fix stage 1 before adding conditions by drag & drop: JSON5"), "{message}");
        }
    }
}
