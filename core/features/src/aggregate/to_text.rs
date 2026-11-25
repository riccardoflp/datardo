//! Ported from `src/features/aggregate/to-text.ts`
//! Feature: aggregate.to-text
//!
//! Writes the stages as one mongosh text, `[ { $match: … }, … ]`, for **Edit as text**, **Copy** and the queries list,
//! and the short form of a pipeline, `$match → $group`. Disabled stages are left out; a stage that does not parse is
//! written as it was typed, so that the text can still be read and corrected.

use super::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use super::mongosh::helpers::{Makers, no_makers};
use super::mongosh::parse::value_of;
use super::text;
use super::types::{Stage, stage_name};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// Whether a name is a stage operator: `$` followed by letters only.
#[must_use]
pub fn is_stage_operator(name: &str) -> bool {
    js_trim(name)
        .strip_prefix('$')
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|each| each.is_ascii_alphabetic()))
}

fn stage_text(stage: &Stage, makers: &mut Makers<'_>) -> String {
    let name = stage_name(stage);
    let parsed = if is_stage_operator(name) && !js_trim(&stage.body).is_empty() {
        value_of(&stage.body, makers).ok()
    } else {
        None
    };
    let Some(value) = parsed else {
        return format!("{{ {name}: {} }}", js_trim(&stage.body));
    };
    let mut wrapper = JsonObject::new();
    wrapper.insert(name.to_owned(), value);
    formatted_value(&Json::Object(wrapper), Layout::Pretty { width: PRETTY_WIDTH, level: Some(1) })
}

/// Feature: aggregate.to-text — the text of the enabled stages, read with the makers given. Without makers, a stage
/// holding `ISODate()` or `ObjectId()` is written as it was typed, so that the text does not freeze the time it was
/// written at.
#[must_use]
pub fn pipeline_text_with(stages: &[Stage], makers: &mut Makers<'_>) -> String {
    let items: Vec<String> =
        stages.iter().filter(|stage| stage.enabled).map(|stage| format!("  {}", stage_text(stage, makers))).collect();
    if items.is_empty() { "[]".to_owned() } else { format!("[\n{}\n]", items.join(",\n")) }
}

/// Feature: aggregate.to-text — the text of the enabled stages, without makers.
#[must_use]
pub fn pipeline_text(stages: &[Stage]) -> String {
    pipeline_text_with(stages, &mut no_makers())
}

/// The short form used in lists: the names of the enabled stages joined by ` → `, or *empty pipeline*.
#[must_use]
pub fn pipeline_summary(stages: &[Stage]) -> String {
    let names: Vec<&str> = stages.iter().filter(|stage| stage.enabled).map(stage_name).collect();
    if names.is_empty() { text::summary::EMPTY.to_owned() } else { names.join(text::summary::SEPARATOR) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_to_text {
        use super::super::*;
        use crate::aggregate::build::built_pipeline;
        use crate::aggregate::from_text::pipeline_stages;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::aggregate::testing::{off, stage};
        use serde_json::json;

        fn example() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\", createdAt: { $gte: ISODate(\"2024-01-01\") } }"),
                stage("$group", "{\n  _id: \"$customer\",\n  total: { $sum: \"$total\" }\n}"),
                off("$sort", "{ total: -1 }"),
                stage("$limit", "10"),
            ]
        }

        #[test]
        fn writes_the_first_worked_example_exactly_and_its_short_form() {
            assert_eq!(
                pipeline_text(&example()),
                [
                    "[",
                    "  {",
                    "    $match: {",
                    "      status: \"paid\",",
                    "      createdAt: { $gte: ISODate(\"2024-01-01T00:00:00.000Z\") }",
                    "    }",
                    "  },",
                    "  { $group: { _id: \"$customer\", total: { $sum: \"$total\" } } },",
                    "  { $limit: 10 }",
                    "]",
                ]
                .join("\n")
            );
            assert_eq!(pipeline_summary(&example()), "$match → $group → $limit");
        }

        #[test]
        fn writes_no_stages_as_brackets_and_the_short_form_empty_pipeline() {
            assert_eq!(pipeline_text(&[]), "[]");
            assert_eq!(pipeline_summary(&[]), "empty pipeline");
        }

        #[test]
        fn writes_an_unfinished_body_as_it_was_typed() {
            assert_eq!(pipeline_text(&[stage("$match", "{ status: ")]), "[\n  { $match: { status: }\n]");
        }

        #[test]
        fn gives_a_text_that_from_text_reads_back_to_the_same_pipeline_with_the_same_bson_types() {
            let stages = vec![
                stage("$match", "{ n: NumberLong(\"5\"), d: NumberDecimal(\"0.10\"), i: 5, f: 5.5, w: Double(5) }"),
                stage(
                    "$lookup",
                    "{ from: \"customers\", localField: \"customer\", foreignField: \"_id\", as: \"who\" }",
                ),
                stage(
                    "$project",
                    "{ at: ISODate(\"2024-01-01\"), id: ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\"), r: /^a/i }",
                ),
            ];
            let back = pipeline_stages(&pipeline_text(&stages), &mut no_makers()).unwrap();
            let sent = |list: &[Stage]| built_pipeline(list, i64::try_from(list.len()).unwrap() - 1, &mut no_makers());
            assert_eq!(sent(&back), sent(&stages));
            let built = sent(&stages).unwrap();
            assert_eq!(
                built.pipeline[0],
                json!({
                    "$match": {
                        "n": { "$numberLong": "5" },
                        "d": { "$numberDecimal": "0.10" },
                        "i": { "$numberInt": "5" },
                        "f": { "$numberDouble": "5.5" },
                        "w": { "$numberDouble": "5.0" },
                    },
                })
            );
        }

        #[test]
        fn keeps_a_stage_of_30_characters_on_one_line_and_writes_a_long_lookup_one_option_per_line() {
            assert_eq!(
                pipeline_text(&[stage("$match", "{ status: \"paid\" }")]),
                "[\n  { $match: { status: \"paid\" } }\n]"
            );
            let lookup = stage(
                "$lookup",
                "{ from: \"customers\", localField: \"customerId\", foreignField: \"_id\", as: \"customerDetails\" }",
            );
            assert_eq!(
                pipeline_text(&[lookup]),
                [
                    "[",
                    "  {",
                    "    $lookup: {",
                    "      from: \"customers\",",
                    "      localField: \"customerId\",",
                    "      foreignField: \"_id\",",
                    "      as: \"customerDetails\"",
                    "    }",
                    "  }",
                    "]",
                ]
                .join("\n")
            );
        }

        #[test]
        fn leaves_a_disabled_stage_out_of_the_text_and_of_the_short_form() {
            let stages = [stage("$match", "{}"), off("$sort", "{ a: 1 }")];
            assert!(!pipeline_text(&stages).contains("$sort"));
            assert_eq!(pipeline_summary(&stages), "$match");
        }

        #[test]
        fn keeps_isodate_as_it_was_typed_so_that_the_text_does_not_freeze_a_time() {
            assert_eq!(
                pipeline_text(&[stage("$match", "{ at: { $lt: ISODate() } }")]),
                "[\n  { $match: { at: { $lt: ISODate() } } }\n]"
            );
        }
    }
}
