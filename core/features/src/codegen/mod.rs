//! Ported from `src/features/codegen/index.ts`
//! The code of a query in other languages (`src/features/codegen`). The Operations of the area, as the runner starts
//! them, are in [`features`]. Derivations and views are not listed: the code is written in the window, and nothing is
//! read from a deployment.

pub mod commands;
pub mod copy;
pub mod csharp;
pub mod go;
pub mod java;
pub mod layout;
pub mod mongosh;
pub mod nodejs;
pub mod python;
pub mod show;
pub mod source;
pub mod text;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![RunnableFeature::Operation(show::SHOW), RunnableFeature::Operation(copy::COPY)]
}

/// The two queries the worked examples of the languages use, on `shop.orders` (codegen.md, `codegen.source`), as
/// `query.parse` gives them: canonical Extended JSON (`test/unit/codegen/queries.ts`); and the fixture of the
/// TypeScript's code.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    use super::source::{CodeQuery, CodeTarget};
    use crate::chart::types::JsonDocument;
    use datardo_shared::js::date_parse;
    use datardo_shared::js::js_number_text;
    use datardo_shared::json::Json;
    use serde_json::json;

    /// An Int32 of canonical Extended JSON.
    pub(crate) fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// A date of canonical Extended JSON.
    pub(crate) fn date(iso: &str) -> Json {
        json!({ "$date": { "$numberLong": js_number_text(date_parse(iso)) } })
    }

    /// A document of a JSON object.
    pub(crate) fn document(value: Json) -> JsonDocument {
        match value {
            Json::Object(document) => document,
            other => panic!("not a document: {other}"),
        }
    }

    /// The filter of the find example.
    pub(crate) fn find_filter() -> JsonDocument {
        document(json!({
            "status": "paid",
            "customer": { "$oid": "65f1c0de9a1b2c3d4e5f6a7b" },
            "createdAt": { "$gte": date("2024-01-01T00:00:00.000Z") }
        }))
    }

    /// The find example.
    pub(crate) fn find_example() -> CodeQuery {
        CodeQuery::Find {
            filter: find_filter(),
            projection: Some(document(json!({ "total": int(1), "status": int(1) }))),
            sort: Some(document(json!({ "createdAt": int(-1) }))),
            collation: None,
            hint: None,
        }
    }

    /// The stages of the pipeline example.
    pub(crate) fn pipeline_stages() -> Vec<Json> {
        vec![
            json!({ "$match": { "status": "paid" } }),
            json!({ "$group": { "_id": "$customer", "total": { "$sum": "$total" }, "orders": { "$sum": int(1) } } }),
            json!({ "$sort": { "total": int(-1) } }),
            json!({ "$limit": int(10) }),
        ]
    }

    /// The pipeline example.
    pub(crate) fn pipeline_example() -> CodeQuery {
        CodeQuery::Aggregate { pipeline: pipeline_stages() }
    }

    /// Nothing typed.
    pub(crate) fn empty_find() -> CodeQuery {
        CodeQuery::Find { filter: JsonDocument::new(), projection: None, sort: None, collation: None, hint: None }
    }

    /// The lines of the query, on `shop.orders`.
    pub(crate) fn lines() -> CodeTarget {
        CodeTarget { database: "shop".to_owned(), collection: "orders".to_owned(), program: false }
    }

    /// A full program, on `shop.orders`.
    pub(crate) fn program() -> CodeTarget {
        CodeTarget { program: true, ..lines() }
    }

    /// A filter with a value of every BSON type the tables of `codegen.types` list.
    pub(crate) fn every_type() -> JsonDocument {
        document(json!({
            "id": { "$oid": "65f1c0de9a1b2c3d4e5f6a7b" },
            "at": date("2024-03-01T10:20:30.123Z"),
            "long": { "$numberLong": "9007199254740993" },
            "decimal": { "$numberDecimal": "0.10" },
            "int": int(42),
            "double": { "$numberDouble": "2.5" },
            "big": { "$numberDouble": "3000000000" },
            "regex": { "$regularExpression": { "pattern": "^ma", "options": "i" } },
            "uuid": { "$binary": { "base64": "OyQRAeK7QlWMr0E2xWapYg==", "subType": "04" } },
            "binary": { "$binary": { "base64": "AQID", "subType": "00" } },
            "timestamp": { "$timestamp": { "t": 1_700_000_000, "i": 1 } },
            "min": { "$minKey": 1 },
            "max": { "$maxKey": 1 },
            "none": null,
            "yes": true,
            "nan": { "$numberDouble": "NaN" },
            "list": [int(1), "a"],
            "empty": {}
        }))
    }

    /// The queries and targets of `tests/fixtures/codegen/code.json`, each with the code the TypeScript wrote in
    /// every language.
    pub(crate) fn code_fixture() -> Vec<(CodeQuery, CodeTarget, Json)> {
        let fixture: Json = serde_json::from_str(include_str!("../../tests/fixtures/codegen/code.json")).unwrap();
        fixture
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                (
                    serde_json::from_value(case["query"].clone()).unwrap(),
                    serde_json::from_value(case["target"].clone()).unwrap(),
                    case["code"].clone(),
                )
            })
            .collect()
    }

    /// That a generator writes, for each case of the fixture, exactly the code the TypeScript wrote.
    pub(crate) fn assert_fixture(language: &str, generate: fn(&CodeQuery, &CodeTarget) -> String) {
        let cases = code_fixture();
        assert!(!cases.is_empty());
        for (query, target, code) in cases {
            let expected = code[language].as_str().unwrap();
            assert_eq!(generate(&query, &target), expected, "{language}: {query:?} {target:?}");
        }
    }
}
