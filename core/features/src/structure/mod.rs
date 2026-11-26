//! Ported from `src/features/structure/index.ts`
//! Comparing the structure of two databases (`src/features/structure`): the Operations and the Read of the area, as
//! the runner starts them. Derivations are not listed; `structure.show` is, for the tree and Go to, which open the page.

use datardo_shared::feature::RunnableFeature;

pub mod apply;
pub mod commands;
pub mod copy_script;
pub mod model;
pub mod open_in_playground;
pub mod read;
pub mod script;
pub mod show;
pub mod text;
pub mod types;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(read::READ),
        RunnableFeature::Operation(copy_script::COPY_SCRIPT),
        RunnableFeature::Operation(open_in_playground::OPEN_IN_PLAYGROUND),
        RunnableFeature::Operation(apply::APPLY),
    ]
}

/// What the tests of the structure area start from: the fixture `tests/fixtures/structure/model.json`, written by
/// `scripts/fixtures/structure.ts` from the TypeScript, with the differences `diffStructure` finds for pairs of
/// databases (`structure.steps` is not ported yet) and what the ported functions gave for them; the fixture
/// `tests/fixtures/structure/features.json`, written by `scripts/fixtures/structure-features.ts`, with the answers the
/// tests of the Operations start them with and what the TypeScript returned; and the connections and contexts of
/// `test/unit/structure/build.ts`.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    use super::types::{StructureDifference, StructureSide};
    use crate::connection::testing::{mongo_connection, state_with};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::feature::{Answers, Context, Decided, Outcome, Plan, Platform, StartedBy, first_answers};
    use datardo_shared::ids::{ConnectionId, FeatureId};
    use datardo_shared::js::date_utc;
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::question::Question;
    use datardo_shared::target::Target;
    use datardo_shared::zone::LocalZone;
    use serde_json::json;
    use std::sync::{Arc, OnceLock};

    /// The fixture of the Operations.
    pub(crate) fn features_fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/structure/features.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// The differences of the fixture of the Operations, by name: `worked`, `named`, `twoDropped`, `onlyRight`,
    /// `creating`, `dropping`, `recentView`, `collation`, `same`.
    pub(crate) fn recorded_differences(name: &str) -> Vec<StructureDifference> {
        serde_json::from_value(features_fixture()["differences"][name].clone())
            .unwrap_or_else(|error| panic!("the differences {name}: {error}"))
    }

    /// The differences of the worked example of the card: `dev › shop` on the left, `prod › shop` on the right.
    pub(crate) fn worked_example() -> Vec<StructureDifference> {
        recorded_differences("worked")
    }

    /// A call of the fixture of the Operations: its answers, its context, and the outcome the TypeScript returned.
    pub(crate) fn recorded_call(name: &str) -> (Answers, Context, &'static Json) {
        let call = &features_fixture()["calls"][name];
        let answers = call["answers"].as_object().cloned().unwrap_or_else(|| panic!("no call {name}"));
        let feature = call["feature"].as_str().unwrap_or_default();
        let saved = (call["readOnly"] == Json::Bool(true)).then(|| vec![dev(), production()]);
        (answers, context_with(feature, saved), &call["outcome"])
    }

    /// Runs a call of the fixture of the Operations with `plan`, checks that it returns what the TypeScript returned,
    /// and gives the outcome.
    pub(crate) fn checked_call(name: &str, plan: fn(&Context, &Answers) -> Decided<Outcome>) -> Outcome {
        let (answers, context, expected) = recorded_call(name);
        let outcome = plan(&context, &answers).unwrap_or_else(|failure| panic!("{name}: {failure}"));
        assert_eq!(&to_json(&outcome), expected, "{name}");
        outcome
    }

    /// `Int32` as canonical Extended JSON.
    pub(crate) fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// Dev, a MongoDB connection that writes.
    pub(crate) fn dev() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-dev", "name": "Dev" }))
    }

    /// Production, a read-only MongoDB connection.
    pub(crate) fn production() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-prod", "name": "Production", "readOnly": true }))
    }

    /// Production that writes.
    pub(crate) fn writable_production() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-prod", "name": "Production" }))
    }

    /// A context of a feature of the area with these connections saved (Dev and Production that writes when
    /// `None`), at a fixed time.
    pub(crate) fn context_with(feature: &str, saved: Option<Vec<ConnectionView>>) -> Context {
        let saved = saved.unwrap_or_else(|| vec![dev(), writable_production()]);
        Context {
            feature: FeatureId::from(feature),
            now: date_utc(2026, 10, 19, 9),
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::Database { connection: ConnectionId::from("c-dev"), database: "shop".to_owned() },
            state: Arc::new(state_with(&saved, &[], true)),
            zone: LocalZone::UTC,
        }
    }

    /// `shop` of Dev, the left side of the tests.
    pub(crate) fn dev_shop() -> StructureSide {
        StructureSide { connection: "c-dev".to_owned(), database: "shop".to_owned() }
    }

    /// `shop` of Production, the right side of the tests.
    pub(crate) fn prod_shop() -> StructureSide {
        StructureSide { connection: "c-prod".to_owned(), database: "shop".to_owned() }
    }

    /// The answers of an operation of the page started on Dev › shop and Production › shop after a comparison that
    /// found these differences, with more arguments (`drops`, `chosen`, `difference`, …) and more answers.
    pub(crate) fn page_start(differences: &[StructureDifference], more: Json, answers: Json) -> Answers {
        let mut args = json!({
            "left": dev_shop(),
            "right": prod_shop(),
            "comparison": { "left": dev_shop(), "right": prod_shop(), "differences": differences },
        });
        if let (Some(args), Json::Object(more)) = (args.as_object_mut(), more) {
            args.extend(more);
        }
        let mut started = first_answers(args);
        if let Json::Object(answers) = answers {
            started.extend(answers);
        }
        started
    }

    /// The plan of an outcome, which must be one.
    pub(crate) fn plan_of(outcome: &Outcome) -> &Plan {
        match outcome {
            Outcome::Run { plan } => plan,
            other => panic!("Expected a plan, got {}", to_json(other)),
        }
    }

    /// The question of an outcome, which must be one.
    pub(crate) fn question_of(outcome: &Outcome) -> &Question {
        match outcome {
            Outcome::Ask { question } => question,
            other => panic!("Expected a question, got {}", to_json(other)),
        }
    }

    /// The code and message of a refusal, which the outcome must be.
    pub(crate) fn refusal_of(outcome: &Outcome) -> (String, String) {
        match outcome {
            Outcome::Refuse { code, message } => (code.as_str().to_owned(), message.clone()),
            other => panic!("Expected a refusal, got {}", to_json(other)),
        }
    }

    /// The fixture.
    pub(crate) fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/structure/model.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// The names of the cases: pairs of databases compared.
    pub(crate) fn case_names() -> Vec<&'static str> {
        fixture()["cases"].as_object().map(|cases| cases.keys().map(String::as_str).collect()).unwrap_or_default()
    }

    /// A case of the fixture.
    pub(crate) fn case(name: &str) -> &'static Json {
        &fixture()["cases"][name]
    }

    /// The differences of a case.
    pub(crate) fn differences(name: &str) -> Vec<StructureDifference> {
        serde_json::from_value(case(name)["differences"].clone())
            .unwrap_or_else(|error| panic!("the differences of {name}: {error}"))
    }

    /// The difference of an object of a collection, as `differenceOf` of `test/unit/structure/build.ts` finds it.
    pub(crate) fn difference_of<'a>(
        differences: &'a [StructureDifference],
        collection: &str,
        object: &str,
        name: Option<&str>,
    ) -> &'a StructureDifference {
        differences
            .iter()
            .find(|each| {
                each.collection == collection
                    && datardo_shared::json::to_json(&each.object) == object
                    && (name.is_none() || each.name.as_deref() == name)
            })
            .unwrap_or_else(|| panic!("No difference {collection} {object} {}", name.unwrap_or_default()))
    }

    /// Asserts that a value gives exactly the JSON of the fixture, the order of the keys counting.
    pub(crate) fn assert_json<T: serde::Serialize>(actual: &T, expected: &Json, what: &str) {
        let actual = datardo_shared::json::to_json(actual);
        assert_eq!(
            serde_json::to_string(&actual).unwrap_or_default(),
            serde_json::to_string(expected).unwrap_or_default(),
            "{what}"
        );
    }
}
