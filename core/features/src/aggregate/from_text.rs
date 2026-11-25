//! Ported from `src/features/aggregate/from-text.ts`
//! Feature: aggregate.from-text
//!
//! Reads a pipeline typed or pasted as text into stages, all enabled: an array gives one stage per item, a single
//! object one stage. Each item must be an object with exactly one field whose name starts with `$`.

use super::mongosh::format::{Layout, formatted_value, is_typed_value};
use super::mongosh::helpers::Makers;
use super::mongosh::parse::value_of;
use super::text;
use super::types::Stage;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;

/// The width a stage body stays on one line within (Mongoster's 36 columns).
pub const BODY_WIDTH: usize = 36;

fn stage_of(item: &Json) -> Option<Stage> {
    let object = item.as_object().filter(|_| !is_typed_value(item))?;
    let mut entries = object.iter();
    let (Some((name, value)), None) = (entries.next(), entries.next()) else {
        return None;
    };
    if !name.starts_with('$') {
        return None;
    }
    let body = formatted_value(value, Layout::Pretty { width: BODY_WIDTH, level: None });
    Some(Stage { name: name.clone(), body, enabled: true })
}

/// Feature: aggregate.from-text — the stages of a text, or the message that says why it is not a pipeline.
/// `ISODate()` and `ObjectId()` need the makers of a context.
///
/// # Errors
/// The message when the text does not parse or an item is not a stage.
pub fn pipeline_stages(pipeline: &str, makers: &mut Makers<'_>) -> Result<Vec<Stage>, String> {
    if js_trim(pipeline).is_empty() {
        return Ok(vec![]);
    }
    let value = value_of(pipeline, makers).map_err(|error| error.message)?;
    let items = match value {
        Json::Array(items) => items,
        other => vec![other],
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| stage_of(item).ok_or_else(|| text::errors::stage_shape(index + 1)))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_from_text {
        use super::super::*;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::aggregate::testing::stage;

        fn read(text: &str) -> Result<Vec<Stage>, String> {
            pipeline_stages(text, &mut no_makers())
        }

        #[test]
        fn reads_the_first_worked_example_into_three_stages() {
            let read = read(
                "[ { $match: { status: \"paid\" } }, { $group: { _id: \"$customer\", total: { $sum: \"$total\" }, orders: { $sum: 1 } } }, { $limit: 10 } ]",
            );
            assert_eq!(
                read,
                Ok(vec![
                    stage("$match", "{ status: \"paid\" }"),
                    stage(
                        "$group",
                        "{\n  _id: \"$customer\",\n  total: { $sum: \"$total\" },\n  orders: { $sum: 1 }\n}"
                    ),
                    stage("$limit", "10"),
                ])
            );
        }

        #[test]
        fn reads_a_single_object_as_a_pipeline_of_one_stage() {
            assert_eq!(read("{ $match: { a: 1 } }"), Ok(vec![stage("$match", "{ a: 1 }")]));
        }

        #[test]
        fn refuses_items_that_are_not_a_single_operator() {
            for wrong in ["[ { a: 1 } ]", "[ { $match: {}, $sort: {} } ]", "[ 5 ]"] {
                assert_eq!(read(wrong), Err("Stage 1 must be an object with a single $operator key".to_owned()));
            }
        }

        #[test]
        fn gives_the_parser_s_message_for_a_text_it_cannot_read() {
            assert_eq!(read("{ $match: "), Err("JSON5: invalid end of input at 1:11".to_owned()));
        }

        #[test]
        fn reads_the_empty_text_as_no_stages() {
            assert_eq!(read(""), Ok(vec![]));
            assert_eq!(read("   \n "), Ok(vec![]));
        }

        #[test]
        fn writes_a_body_longer_than_36_columns_on_three_lines() {
            assert_eq!(
                read("[ { $match: { _id: ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\") } } ]"),
                Ok(vec![stage("$match", "{\n  _id: ObjectId(\"65f1c0de9a1b2c3d4e5f6a7b\")\n}")])
            );
        }

        #[test]
        fn reads_a_text_with_a_comment_line_between_two_stages() {
            assert_eq!(
                read("[\n  { $match: { a: 1 } },\n  // then sort\n  { $sort: { a: -1 } }\n]"),
                Ok(vec![stage("$match", "{ a: 1 }"), stage("$sort", "{ a: -1 }")])
            );
        }

        #[test]
        fn reports_the_second_item_of_a_match_and_a_limit_without_dollar() {
            assert_eq!(
                read("[ { $match: {} }, { limit: 5 } ]"),
                Err("Stage 2 must be an object with a single $operator key".to_owned())
            );
        }
    }
}
