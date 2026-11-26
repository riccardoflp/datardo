//! Ported from `src/features/field/index.ts`
//! The column actions: renaming, removing and converting a field (`src/features/field`). Its Operations and its
//! Reads are listed in [`features`], as the runner starts them. Derivations are not listed, except
//! `field.type-counts`, which `field.convert-type` reads through the runner.

pub mod array_guard;
pub mod commands;
pub mod convert_plan;
pub mod convert_type;
pub mod layout_follows;
pub mod path_rules;
pub mod reads;
pub mod remove;
pub mod remove_plan;
pub mod rename;
pub mod rename_plan;
pub mod text;
pub mod type_counts;
pub mod types;

use datardo_shared::feature::{ReadFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(rename::FEATURE),
        RunnableFeature::Operation(remove::FEATURE),
        RunnableFeature::Operation(convert_type::FEATURE),
        RunnableFeature::Read(ReadFeature {
            id: "field.type-counts",
            request: type_counts::request,
            parse: type_counts::parse,
            after: None,
        }),
        RunnableFeature::Read(reads::left::FEATURE),
    ]
}

/// What the unit tests of the column actions build their contexts from (`test/unit/field/harness.ts`): the connection
/// Local (or Production, read-only), the collection `shop.people`, the column, and the filter of the query bar as
/// `query.parse` reads it.
#[cfg(test)]
pub(crate) mod testing {
    use super::types::JsonDocument;
    use crate::connection::testing::{context_of, from_json, mongo_connection, state_with};
    use datardo_shared::feature::{Answers, Context, Decided, Outcome};
    use datardo_shared::json::{Json, JsonObject, to_json};
    use datardo_shared::state::AppState;
    use datardo_shared::target::Target;
    use serde_json::json;

    /// The state with Local, and Production read-only; `stored` are the settings the user changed.
    pub(crate) fn state_of(stored: Json) -> AppState {
        let mut state = state_with(
            &[
                mongo_connection(&json!({})),
                mongo_connection(&json!({ "id": "c-production", "name": "Production", "readOnly": true })),
            ],
            &[],
            true,
        );
        state.settings.stored = from_json(stored);
        state
    }

    /// A context of a column action on `shop.people`.
    pub(crate) fn field_context(feature: &str, stored: Json) -> Context {
        context_of(
            feature,
            state_of(stored),
            Target::Collection {
                connection: "c-local".into(),
                database: "shop".to_owned(),
                collection: "people".to_owned(),
            },
        )
    }

    /// What a column action is started with: the column, and the filter of the query bar.
    #[derive(Clone, Debug, Default)]
    pub(crate) struct Start {
        pub(crate) field: &'static str,
        pub(crate) array: Option<&'static str>,
        pub(crate) filter: Option<Json>,
        pub(crate) written: Option<&'static str>,
        pub(crate) view: bool,
        pub(crate) connection: Option<&'static str>,
    }

    impl Start {
        /// The column `field`, with nothing else.
        pub(crate) fn field(field: &'static str) -> Self {
            Self { field, ..Self::default() }
        }
    }

    /// The answers holding the arguments of the start, with what was answered or read since.
    pub(crate) fn started(start: &Start, more: Json) -> Answers {
        let filter = match &start.filter {
            None => json!({ "kind": "empty" }),
            Some(value) => json!({ "kind": "value", "value": value }),
        };
        let mut args = JsonObject::new();
        args.insert("connection".to_owned(), json!(start.connection.unwrap_or("c-local")));
        args.insert("database".to_owned(), json!("shop"));
        args.insert("collection".to_owned(), json!("people"));
        args.insert("field".to_owned(), json!(start.field));
        if let Some(array) = start.array {
            args.insert("array".to_owned(), json!(array));
        }
        if start.view {
            args.insert("view".to_owned(), json!(true));
        }
        args.insert("filter".to_owned(), filter);
        if let Some(written) = start.written {
            args.insert("written".to_owned(), json!(written));
        }
        let mut answers = Answers::new();
        answers.insert("args".to_owned(), Json::Object(args));
        if let Json::Object(more) = more {
            answers.extend(more);
        }
        answers
    }

    /// The plan of an outcome that runs, as JSON; fails the test otherwise.
    #[track_caller]
    pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Json {
        let outcome = to_json(&outcome.unwrap());
        assert_eq!(outcome["kind"], "run", "Expected a plan, got {outcome}.");
        outcome["plan"].clone()
    }

    /// The read an outcome asks for, `{ key, read, args }`; fails the test otherwise.
    #[track_caller]
    pub(crate) fn read_of(outcome: Decided<Outcome>) -> Json {
        let outcome = to_json(&outcome.unwrap());
        assert_eq!(outcome["kind"], "read", "Expected a read, got {outcome}.");
        outcome["need"].clone()
    }

    /// The text of the danger of a plan; empty when it has none.
    pub(crate) fn danger_text(plan: &Json) -> String {
        plan["danger"]["text"].as_str().unwrap_or_default().to_owned()
    }

    /// The message of a refusal; empty for another outcome.
    pub(crate) fn message_of(outcome: &Json) -> String {
        if outcome["kind"] == "refuse" {
            outcome["message"].as_str().unwrap_or_default().to_owned()
        } else {
            String::new()
        }
    }

    /// A `{ $not: { $type: "array" } }` condition on `path`.
    pub(crate) fn not_array(path: &str) -> Json {
        json!({ path: { "$not": { "$type": "array" } } })
    }

    /// A document of the tests, from JSON.
    pub(crate) fn doc(value: Json) -> JsonDocument {
        from_json(value)
    }
}
