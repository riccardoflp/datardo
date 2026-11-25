//! Ported from `src/features/aggregate/build.ts`
//! Feature: aggregate.build
//!
//! Turns the stages of the editor into the pipeline the server receives, up to the stage shown, or says which stage is
//! wrong. Only the enabled stages up to the stage shown are read; a stage number in a message counts every stage of the
//! editor from 1, disabled ones included. Values keep the BSON types as typed: the pipeline is canonical Extended JSON.

use super::mongosh::helpers::Makers;
use super::mongosh::parse::value_of;
use super::text;
use super::to_text::is_stage_operator;
use super::types::{FIRST_STAGE_NAMES, Stage, WRITE_STAGE_NAMES, stage_name};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// The last stage of a pipeline that writes: `$out` or `$merge`, its place in the editor from 0, and its body.
#[derive(Clone, PartialEq, Debug)]
pub struct WriteStage {
    /// Its place in the editor, from 0.
    pub index: usize,
    /// Its name.
    pub name: String,
    /// Its body.
    pub body: Json,
}

/// The pipeline to send, and the stage that writes when it ends with one.
#[derive(Clone, PartialEq, Debug)]
pub struct BuiltPipeline {
    /// The stages, canonical Extended JSON.
    pub pipeline: Vec<Json>,
    /// The stage that writes.
    pub writes: Option<WriteStage>,
}

/// Why a pipeline cannot be built, and the stage, from 0.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PipelineError {
    /// The message.
    pub message: String,
    /// The stage, from 0.
    pub stage: usize,
}

fn read_stage(stage: &Stage, index: usize, makers: &mut Makers<'_>) -> Result<WriteStage, String> {
    let name = stage_name(stage);
    let failed = |reason: &str| text::errors::stage(index + 1, name, reason);
    if !is_stage_operator(name) {
        return Err(failed(&text::errors::not_operator(name)));
    }
    if js_trim(&stage.body).is_empty() {
        return Err(failed(text::errors::EMPTY_BODY));
    }
    match value_of(&stage.body, makers) {
        Ok(body) => Ok(WriteStage { index, name: name.to_owned(), body }),
        Err(error) => Err(failed(&error.message)),
    }
}

fn misplaced(reads: &[WriteStage]) -> Option<PipelineError> {
    let not_first =
        reads.iter().enumerate().find(|(place, read)| *place > 0 && FIRST_STAGE_NAMES.contains(&read.name.as_str()));
    if let Some((_, read)) = not_first {
        return Some(PipelineError { message: text::errors::must_be_first(&read.name), stage: read.index });
    }
    let not_last = reads
        .iter()
        .enumerate()
        .find(|(place, read)| place + 1 < reads.len() && WRITE_STAGE_NAMES.contains(&read.name.as_str()));
    not_last.map(|(_, read)| PipelineError { message: text::errors::must_be_last(&read.name), stage: read.index })
}

/// Feature: aggregate.build — the pipeline of the stages up to `up_to` (the index from 0 of the stage shown, the last
/// one for the whole pipeline). `ISODate()` and `ObjectId()` in a body need the makers of a context.
///
/// # Errors
/// The message and the stage when a stage is wrong.
pub fn built_pipeline(stages: &[Stage], up_to: i64, makers: &mut Makers<'_>) -> Result<BuiltPipeline, PipelineError> {
    let mut reads = Vec::new();
    for (index, stage) in stages.iter().enumerate() {
        if i64::try_from(index).unwrap_or(i64::MAX) > up_to || !stage.enabled {
            continue;
        }
        reads.push(read_stage(stage, index, makers).map_err(|message| PipelineError { message, stage: index })?);
    }
    if let Some(wrong) = misplaced(&reads) {
        return Err(wrong);
    }
    let pipeline = reads
        .iter()
        .map(|read| {
            let mut stage = JsonObject::new();
            stage.insert(read.name.clone(), read.body.clone());
            Json::Object(stage)
        })
        .collect();
    let writes = reads.pop().filter(|last| WRITE_STAGE_NAMES.contains(&last.name.as_str()));
    Ok(BuiltPipeline { pipeline, writes })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_build {
        use super::super::*;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::aggregate::testing::{off, stage, value};
        use serde_json::json;

        fn built(stages: &[Stage], up_to: i64) -> Result<BuiltPipeline, PipelineError> {
            built_pipeline(stages, up_to, &mut no_makers())
        }

        fn sent(pipeline: Vec<Json>) -> Result<BuiltPipeline, PipelineError> {
            Ok(BuiltPipeline { pipeline, writes: None })
        }

        fn failed(message: &str, stage: usize) -> Result<BuiltPipeline, PipelineError> {
            Err(PipelineError { message: message.to_owned(), stage })
        }

        fn three() -> Vec<Stage> {
            vec![
                stage("$match", "{ status: \"paid\" }"),
                stage("$group", "{ _id: \"$customer\", n: { $sum: 1 } }"),
                stage("$sort", "{ n: -1 }"),
            ]
        }

        #[test]
        fn builds_the_nine_worked_examples() {
            let group = || value("{ $group: { _id: \"$customer\", n: { $sum: 1 } } }");
            let paid = || value("{ $match: { status: \"paid\" } }");
            assert_eq!(built(&three(), 2), sent(vec![paid(), group(), value("{ $sort: { n: -1 } }")]));
            assert_eq!(built(&three(), 1), sent(vec![paid(), group()]));
            let mut first_off = vec![off("$match", "{ status: \"paid\" }")];
            first_off.extend(three().into_iter().skip(1));
            assert_eq!(built(&first_off, 2), sent(vec![group(), value("{ $sort: { n: -1 } }")]));
            let out = [stage("$match", "{ a: 1 }"), stage("$out", "\"copy\"")];
            assert_eq!(
                built(&out, 1),
                Ok(BuiltPipeline {
                    pipeline: vec![value("{ $match: { a: 1 } }"), json!({ "$out": "copy" })],
                    writes: Some(WriteStage { index: 1, name: "$out".to_owned(), body: json!("copy") }),
                })
            );
            assert_eq!(built(&out, 0), sent(vec![value("{ $match: { a: 1 } }")]));
            assert_eq!(
                built(&[stage("$out", "\"copy\""), stage("$match", "{ a: 1 }")], 1),
                failed("$out must be the last stage of the pipeline", 0)
            );
            let search = stage("$search", "{ index: \"default\", text: { query: \"x\", path: \"name\" } }");
            assert_eq!(
                built(&[stage("$match", "{ a: 1 }"), search], 1),
                failed("$search must be the first stage of the pipeline", 1)
            );
            assert_eq!(
                built(&[off("$match", "{}"), stage("$group", "{ _id: ")], 1),
                failed("Stage 2 ($group): JSON5: invalid end of input at 1:8", 1)
            );
            assert_eq!(built(&[], -1), sent(vec![]));
        }

        #[test]
        fn never_parses_a_disabled_stage() {
            assert!(built(&[off("$match", "{{{"), stage("$limit", "5")], 1).is_ok());
        }

        #[test]
        fn never_parses_a_stage_after_the_stage_shown() {
            assert!(built(&[stage("$match", "{}"), stage("$sort", "{ a: 1 }"), stage("$limit", "{{{")], 0).is_ok());
        }

        #[test]
        fn names_the_number_the_stage_has_in_the_editor() {
            let error = built(&[off("$match", "{}"), stage("$sort", "{ a: ")], 1).unwrap_err();
            assert!(error.message.starts_with("Stage 2 ($sort): "));
        }

        #[test]
        fn sends_numberlong_9007199254740993_as_an_int64_of_that_exact_value() {
            assert_eq!(
                built(&[stage("$match", "{ n: NumberLong(\"9007199254740993\") }")], 0),
                sent(vec![json!({ "$match": { "n": { "$numberLong": "9007199254740993" } } })])
            );
        }

        #[test]
        fn gives_no_error_for_a_disabled_out_in_the_middle_and_the_pipeline_does_not_write() {
            let built = built(&[stage("$match", "{}"), off("$out", "\"x\""), stage("$limit", "5")], 2).unwrap();
            assert!(built.writes.is_none());
        }

        #[test]
        fn refuses_a_name_that_is_not_a_stage_operator_and_an_empty_body() {
            assert_eq!(
                built(&[stage("$match", "{}"), stage("match", "{}")], 1),
                failed("Stage 2 (match): \"match\" is not a stage operator (e.g. $match)", 1)
            );
            assert_eq!(
                built(&[stage("$match", "{}"), stage("$match", "  ")], 1),
                failed("Stage 2 ($match): The stage body is empty", 1)
            );
        }

        #[test]
        fn sends_5_as_an_int32_5_5_as_a_double_and_numberdecimal_0_10_as_a_decimal128() {
            let built = built(&[stage("$match", "{ a: 5, b: 5.5, c: NumberDecimal(\"0.10\") }")], 0).unwrap();
            assert_eq!(
                built.pipeline,
                vec![json!({
                    "$match": { "a": { "$numberInt": "5" }, "b": { "$numberDouble": "5.5" }, "c": { "$numberDecimal": "0.10" } }
                })]
            );
        }
    }
}
