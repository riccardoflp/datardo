//! Ported from `src/features/document/copy-value.ts`
//! Feature: document.copy-value. Copies one value of the inspected document in mongosh syntax (`query.format`):
//! `ISODate("2024-03-15T10:00:00.000Z")`, `NumberLong("9007199254740993")`, a sub-document or an array on several
//! lines, which pastes into the query bar as it is. It writes nothing, so it works on a read-only connection, on a view
//! and in **Aggregate**.
//!
//! Started with `{ value }`, the value as canonical Extended JSON.

use super::text;
use super::types::required_arg;
use crate::aggregate::mongosh::format::{Layout, formatted_value};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::json::Json;

/// A value as it is copied: on one line when it is a single value, every entry on its own line otherwise.
#[must_use]
pub fn copied_value(value: &Json) -> String {
    formatted_value(value, Layout::Pretty { width: 0, level: None })
}

/// Copies the value to the clipboard; the status line says so.
///
/// # Errors
/// When the feature is started without `value`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let value = required_arg(context, answers, "value")?;
    Ok(run(Plan {
        title: text::copy::VALUE.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::undo::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![
            After::Copy { text: copied_value(&value) },
            After::Notify {
                level: Level::Info,
                text: text::COPIED.to_owned(),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.copy-value", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::testing::{ContextOptions, context, context_on, int, long, plan_of, production, started};
    use serde_json::json;

    fn copied(value: Json) -> Json {
        plan_of(plan(&context("document.copy-value"), &started(json!({ "value": value }), json!({}))))["after"].clone()
    }

    fn contains(after: &Json, expected: &Json) -> bool {
        after.as_array().is_some_and(|after| after.contains(expected))
    }

    mod document_copy_value {
        use super::*;

        #[test]
        fn copies_createdat_as_isodate_2024_03_15t10_00_00_000z_and_says_so() {
            assert_eq!(
                copied(json!({ "$date": { "$numberLong": "1710496800000" } })),
                json!([
                    { "kind": "copy", "text": "ISODate(\"2024-03-15T10:00:00.000Z\")" },
                    { "kind": "notify", "level": "info", "text": "Copied to the clipboard" },
                ])
            );
        }

        #[test]
        fn copies_a_long_beyond_the_safe_integers_as_numberlong_9007199254740993() {
            assert!(contains(
                &copied(long("9007199254740993")),
                &json!({ "kind": "copy", "text": "NumberLong(\"9007199254740993\")" })
            ));
        }

        #[test]
        fn copies_a_whole_sub_document_on_several_lines_which_reads_back_as_the_same_value() {
            assert!(contains(
                &copied(json!({ "city": "Rome", "zip": int(100) })),
                &json!({ "kind": "copy", "text": "{\n  city: \"Rome\",\n  zip: 100\n}" })
            ));
        }

        #[test]
        fn works_on_a_read_only_connection_and_writes_nothing() {
            let read_only = context_on(
                "document.copy-value",
                ContextOptions { connection: Some(production()), ..ContextOptions::default() },
            );
            let plan = plan_of(plan(&read_only, &started(json!({ "value": int(1) }), json!({}))));
            assert_eq!(plan["steps"], json!([]));
            assert_eq!(plan["danger"], json!({ "kind": "none" }));
        }
    }
}
