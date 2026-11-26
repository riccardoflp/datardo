//! Comparing the structure of two databases (`src/features/structure`).

pub mod commands;
pub mod model;
pub mod script;
pub mod text;
pub mod types;

/// What the tests of the structure area start from: the fixture `tests/fixtures/structure/model.json`, written by
/// `scripts/fixtures/structure.ts` from the TypeScript, with the differences `diffStructure` finds for pairs of
/// databases (`structure.steps` is not ported yet) and what the ported functions gave for them.
#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod testing {
    use super::types::StructureDifference;
    use datardo_shared::json::Json;
    use std::sync::OnceLock;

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
