//! Ported from `src/features/aggregate/sort-column.ts`
//! Feature: aggregate.sort-column
//!
//! A click on a column header sorts the output shown, by adding or changing a `$sort` stage at the point the table
//! shows (the stage shown, or the last stage): a stage that is not an enabled `$sort` gets a `$sort { <field>: 1 }`
//! right after it, which becomes the stage shown when a stage was shown; an enabled `$sort` without the field, or with
//! it ascending, becomes `{ <field>: 1 }` or `{ <field>: -1 }`, one field at a time as in Find; one with the field
//! descending is removed. The window that started it then runs the pipeline (`aggregate.run`), since the output of a
//! read goes back to the control that started it. Started with `{ field }`; the field of the column of an expanded
//! array is its dotted path (`items[].sku` sorts by `items.sku`).

use super::edit_as_text::{applied_editor, stages_of_editor, with_text_kept};
use super::mongosh::format::{Layout, formatted_value};
use super::mongosh::helpers::no_makers;
use super::mongosh::parse::value_of;
use super::remove_stage::without_stage;
use super::text;
use super::types::{
    ErrorMark, PipelineEditor, Stage, editor_of, editor_plan, editor_step, makers_of, place_of, stage_name, start_arg,
    up_to_index, with_stages,
};
use crate::monitor::parts::ejson::js_string_to_number;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// The element of the table whose header sorts the output of the pipeline.
pub const SORT_ELEMENT: &str = "aggregate.sort-column@table";

/// The dotted path of a column: `items[].sku` is `items.sku`.
#[must_use]
pub fn sort_field(column: &str) -> String {
    column.replace("[]", "")
}

/// `Number(value)` of a direction: a number, or the text of a wrapper.
fn number_of(value: &Json) -> f64 {
    match value {
        Json::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Json::String(text) => js_string_to_number(text),
        Json::Bool(flag) => f64::from(u8::from(*flag)),
        Json::Null => 0.0,
        _ => f64::NAN,
    }
}

fn sort_body(body: &str) -> Option<JsonObject> {
    match value_of(body, &mut no_makers()) {
        Ok(Json::Object(object)) => Some(object),
        _ => None,
    }
}

/// The direction of a field in a sort body: 1, -1, or 0 when it is not there or the body does not parse.
fn direction_of(body: &str, field: &str) -> i32 {
    let Some(direction) = sort_body(body).and_then(|object| object.get(field).cloned()) else {
        return 0;
    };
    let inner = match &direction {
        Json::Object(fields) => fields.values().next().cloned(),
        Json::Array(items) => items.first().cloned(),
        other => Some(other.clone()),
    };
    let number = inner.as_ref().map_or(f64::NAN, number_of);
    if number == 1.0 {
        1
    } else if number == -1.0 {
        -1
    } else {
        0
    }
}

fn shown_stage(editor: &PipelineEditor) -> Option<&Stage> {
    editor.stage_at(up_to_index(editor)).filter(|stage| stage.enabled && stage_name(stage) == "$sort")
}

/// The direction each field has in the sort at the point the table shows, for the `▲` and `▼` of the headers, as in
/// Find: the fields of the enabled `$sort` that is the stage shown, or the last stage; none otherwise.
#[must_use]
pub fn sort_directions(editor: &PipelineEditor) -> Vec<(String, i32)> {
    let Some(stage) = shown_stage(editor) else {
        return vec![];
    };
    let Some(object) = sort_body(&stage.body) else {
        return vec![];
    };
    object
        .keys()
        .filter_map(|field| {
            let direction = direction_of(&stage.body, field);
            (direction != 0).then(|| (field.clone(), direction))
        })
        .collect()
}

fn one_field(field: &str, direction: &str) -> String {
    let mut object = JsonObject::new();
    object.insert(field.to_owned(), json!({ "$numberInt": direction }));
    formatted_value(&Json::Object(object), Layout::OneLine)
}

/// The editor after a click on the header of `field`, and the text of its step.
#[must_use]
pub fn sorted_editor(editor: &PipelineEditor, field: &str, collection: &str) -> (PipelineEditor, String) {
    let index = up_to_index(editor);
    let number = usize::try_from(index + 1).unwrap_or(0);
    if let Some(stage) = shown_stage(editor) {
        let direction = direction_of(&stage.body, field);
        if direction == -1 {
            return (without_stage(editor, index), text::steps::remove(number, "$sort", collection));
        }
        let body = one_field(field, if direction == 1 { "-1" } else { "1" });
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
        let step = text::steps::set_body(number, "$sort", collection, &body);
        return (with_stages(editor, stages, editor.shown, ErrorMark::KeepError), step);
    }
    let inserted = Stage { name: "$sort".to_owned(), body: one_field(field, "1"), enabled: true };
    let stage_text = format!("$sort {}", inserted.body);
    let mut stages = editor.stages.clone();
    stages.insert(number.min(stages.len()), inserted);
    let step = if index < 0 {
        text::steps::insert_first(&stage_text, collection)
    } else {
        text::steps::insert_after(&stage_text, number, collection)
    };
    let shown = editor.shown.map(|_| index + 1);
    (with_stages(editor, stages, shown, ErrorMark::KeepError), step)
}

/// Sorts the output shown by the column clicked; the window runs the pipeline once it is done.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers);
    let column = start_arg(answers, "field").and_then(Json::as_str).filter(|column| !column.is_empty());
    let (Some(place), Some(column)) = (place, column) else {
        return Ok(run(editor_plan(text::plans::SORT_COLUMN, vec![], vec![])));
    };
    let editor = editor_of(context, answers);
    if let Err(message) = stages_of_editor(&editor, &mut makers_of(context)) {
        return Ok(refuse("aggregate.sort-column/invalid-text", message));
    }
    let applied = applied_editor(&editor, &mut makers_of(context)).unwrap_or_else(|| editor.clone());
    let (sorted, step) = sorted_editor(&applied, &sort_field(column), &place.collection);
    let after = with_text_kept(&editor, sorted);
    Ok(run(editor_plan(text::plans::SORT_COLUMN, vec![editor_step(step, &place, &after)], vec![])))
}

/// Feature: aggregate.sort-column.
pub const SORT_COLUMN: OperationFeature = OperationFeature { id: "aggregate.sort-column", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_sort_column {
        use super::super::*;
        use crate::aggregate::testing::{
            after_json, context_on, editor_after, editor_of, off, plan_of, stage, with_pipeline,
        };
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn sorted(editor: &PipelineEditor, field: &str) -> Json {
            let answers = with_pipeline(editor, json!({ "field": field }));
            editor_after(&plan_of(plan(&context_on("aggregate.sort-column", false), &answers)))
        }

        fn two() -> Vec<Stage> {
            vec![stage("$match", "{}"), stage("$group", "{ _id: \"$customer\", total: { $sum: \"$total\" } }")]
        }

        fn stage_count(editor: &Json) -> usize {
            editor["stages"].as_array().unwrap().len()
        }

        #[test]
        fn adds_a_sort_makes_it_descending_then_removes_it() {
            let once = sorted(&editor_of(two(), None), "total");
            assert_eq!(once["stages"][2], to_json(&stage("$sort", "{ total: 1 }")));
            let twice = after_json(plan, once, json!({ "field": "total" }));
            assert_eq!(twice["stages"][2]["body"], json!("{ total: -1 }"));
            assert_eq!(stage_count(&after_json(plan, twice, json!({ "field": "total" }))), 2);
        }

        #[test]
        fn sorts_by_another_field_one_field_at_a_time() {
            let mut stages = two();
            stages.push(stage("$sort", "{ total: 1 }"));
            assert_eq!(sorted(&editor_of(stages, None), "_id")["stages"][2]["body"], json!("{ _id: 1 }"));
        }

        #[test]
        fn inserts_the_sort_after_the_stage_shown_and_shows_it() {
            let mut stages = two();
            stages.push(stage("$limit", "5"));
            let after = sorted(&editor_of(stages, Some(0)), "total");
            assert_eq!(after["shown"], json!(1));
            // That stage 3 is dimmed is the view's (stage-marks.ts, not ported yet): it follows the stage shown.
            assert_eq!(after["stages"][1]["name"], json!("$sort"));
        }

        #[test]
        fn sorts_a_column_of_an_expanded_array_by_its_dotted_path() {
            assert_eq!(sort_field("items[].sku"), "items.sku");
            assert_eq!(
                sorted(&editor_of(vec![], None), "items[].sku")["stages"][0]["body"],
                json!("{ \"items.sku\": 1 }")
            );
        }

        #[test]
        fn gives_the_headers_the_directions_of_the_enabled_sort_at_the_point_the_table_shows() {
            let stages = vec![
                stage("$match", "{ status: \"paid\" }"),
                off("$limit", "10"),
                stage("$sort", "{ total: -1, _id: 1 }"),
            ];
            assert!(sort_directions(&editor_of(stages.clone(), Some(0))).is_empty());
            assert_eq!(
                sort_directions(&editor_of(stages.clone(), None)),
                [("total".to_owned(), -1), ("_id".to_owned(), 1)]
            );
            let disabled = stages.iter().map(|each| Stage { enabled: false, ..each.clone() }).collect();
            assert!(sort_directions(&editor_of(disabled, None)).is_empty());
        }
    }
}
