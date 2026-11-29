//! Ported from `src/features/manage/index.ts`
//! Creating, renaming and dropping databases and collections (`src/features/manage`). Derivations and views are not
//! listed in [`features`].

pub mod commands;
pub mod create_collection;
pub mod create_database;
pub mod definition;
pub mod drop_collection;
pub mod drop_database;
pub mod edit_validation;
pub mod edit_view;
pub mod generate_json_schema;
pub mod name_rules;
pub mod read_options;
pub mod reads;
pub mod rename_collection;
pub mod rename_database;
pub mod text;
pub mod types;
pub mod validation;

use datardo_shared::feature::RunnableFeature;

/// The Operations and the Reads of the manage area, as the runner starts them.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(create_database::FEATURE),
        RunnableFeature::Operation(create_collection::FEATURE),
        RunnableFeature::Operation(rename_collection::FEATURE),
        RunnableFeature::Operation(rename_database::FEATURE),
        RunnableFeature::Operation(drop_collection::FEATURE),
        RunnableFeature::Operation(drop_database::FEATURE),
        RunnableFeature::Read(read_options::FEATURE),
        RunnableFeature::Operation(definition::FEATURE),
        RunnableFeature::Operation(edit_view::FEATURE),
        RunnableFeature::Operation(validation::FEATURE),
        RunnableFeature::Operation(edit_validation::FEATURE),
        RunnableFeature::Read(reads::index_names::FEATURE),
        RunnableFeature::Read(reads::sample::FEATURE),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the unit tests of the manage area build their contexts from (`test/unit/manage/harness.ts`): the
    //! connection Local (or Production, read-only), the database `shop`, the tabs open, the lists the reads give; and a
    //! small summary of a sample, as `schema.analyze` gives it (`test/unit/manage/summary.ts`).

    use super::generate_json_schema::{SampleField, SampleSummary, SampleType};
    use crate::connection::testing::{context_of, from_json, mongo_connection, state_of as connections_state};
    use crate::table::format_scopes::with_collection_rules;
    use crate::table::types::TableCollection;
    use datardo_shared::feature::{Answers, Context, Decided, Outcome};
    use datardo_shared::formatting_rules::{FormatRule, no_formatting};
    use datardo_shared::js::js_keys;
    use datardo_shared::json::{Json, JsonObject, to_json};
    use datardo_shared::state::AppState;
    use datardo_shared::state::tabs::Tab;
    use datardo_shared::target::Target;
    use serde_json::json;

    /// The state with Local, and Production read-only, with the tabs given; the first is active.
    pub(crate) fn state_of(tabs: Vec<Tab>) -> AppState {
        let mut state = connections_state(&[
            mongo_connection(&json!({})),
            mongo_connection(&json!({ "id": "c-production", "name": "Production", "readOnly": true })),
        ]);
        if let Some(first) = tabs.first() {
            state.tabs.active = Some(first.id.clone());
        }
        state.tabs.tabs = tabs;
        state
    }

    /// A tab showing `shows`.
    pub(crate) fn tab_of(id: u32, shows: Json) -> Tab {
        from_json(json!({ "id": format!("t{id}"), "shows": shows, "lastActive": 0, "loaded": true }))
    }

    /// A collection tab of `shop` on Local.
    pub(crate) fn collection_tab(id: u32, collection: &str, view: bool) -> Tab {
        let mut shows =
            json!({ "kind": "collection", "connection": "c-local", "database": "shop", "collection": collection });
        if view && let Some(shows) = shows.as_object_mut() {
            shows.insert("view".to_owned(), Json::Bool(true));
        }
        tab_of(id, shows)
    }

    /// A context of a manage feature, started on the connection Local by default.
    pub(crate) fn manage_context(feature: &str, tabs: Vec<Tab>, target: Option<Target>) -> Context {
        let target = target.unwrap_or_else(|| Target::Connection { connection: "c-local".into() });
        context_of(feature, state_of(tabs), target)
    }

    /// The answers holding the arguments of the start (Local, with what is given), and what was answered or read
    /// since.
    pub(crate) fn started(args: Json, more: Json) -> Answers {
        let mut start = JsonObject::new();
        start.insert("connection".to_owned(), Json::from("c-local"));
        if let Json::Object(args) = args {
            start.extend(args);
        }
        let mut answers = Answers::new();
        answers.insert("args".to_owned(), Json::Object(start));
        if let Json::Object(more) = more {
            answers.extend(more);
        }
        answers
    }

    /// The plan of an outcome that runs; fails the test otherwise.
    #[track_caller]
    pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Json {
        let outcome = to_json(&outcome.unwrap_or_else(|failure| panic!("failed: {failure}")));
        assert_eq!(outcome["kind"], "run", "Expected a plan, got {outcome}.");
        outcome["plan"].clone()
    }

    /// The read an outcome asks for; fails the test otherwise.
    #[track_caller]
    pub(crate) fn read_of(outcome: Decided<Outcome>) -> Json {
        let outcome = to_json(&outcome.unwrap_or_else(|failure| panic!("failed: {failure}")));
        assert_eq!(outcome["kind"], "read", "Expected a read, got {outcome}.");
        outcome["need"].clone()
    }

    /// The texts of the steps of a plan.
    pub(crate) fn step_texts(plan: &Json) -> Vec<String> {
        plan["steps"]
            .as_array()
            .map(|steps| steps.iter().map(|step| step["text"].as_str().unwrap_or_default().to_owned()).collect())
            .unwrap_or_default()
    }

    /// `{ id: 'r1', condition: '{ status: "failed" }', color: 'red' }`, the rule of `forget-formatting.test.ts`.
    pub(crate) fn failed_rule() -> FormatRule {
        from_json(json!({ "id": "r1", "condition": "{ status: \"failed\" }", "color": "red" }))
    }

    /// The state with Local alone and the rules of `forget-formatting.test.ts` (`stateWithRules`): on shop.orders,
    /// shop.fs.files, shop.logs and crm.users of Local, and on shop.orders of Staging.
    pub(crate) fn state_with_rules() -> AppState {
        let kept = [
            ("c-local", "shop", "orders"),
            ("c-local", "shop", "fs.files"),
            ("c-local", "shop", "logs"),
            ("c-local", "crm", "users"),
            ("c-staging", "shop", "orders"),
        ]
        .into_iter()
        .fold(no_formatting(), |each, (connection, database, collection)| {
            let place = TableCollection {
                connection: connection.to_owned(),
                database: database.to_owned(),
                collection: collection.to_owned(),
            };
            with_collection_rules(&each, &place, vec![failed_rule()])
        });
        let mut state = connections_state(&[mongo_connection(&json!({}))]);
        state.table.formatting.kept = kept;
        state
    }

    /// What `tree.list-collections` gives for these entries.
    pub(crate) fn listed(entries: &[(&str, &str)]) -> Json {
        let entries: Vec<Json> = entries
            .iter()
            .map(|(name, kind)| json!({ "name": name, "kind": kind, "system": name.starts_with("system.") }))
            .collect();
        json!({ "buckets": [], "entries": entries })
    }

    /// A reply of `listCollections` recorded from MongoDB 8.2 (`test/integration/manage/record-replies.test.ts`).
    pub(crate) fn recorded_options(name: &str) -> Json {
        let text = match name {
            "view" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-manage-options-view.json"),
            "validator" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-manage-options-validator.json"),
            "missing" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-manage-options-missing.json"),
            _ => panic!("no recorded options {name}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// The name of a value of a BSON type, by its key in canonical Extended JSON.
    fn wrapper(key: &str) -> Option<&'static str> {
        Some(match key {
            "$oid" => "objectId",
            "$numberInt" => "int",
            "$numberLong" => "long",
            "$numberDouble" => "double",
            "$numberDecimal" => "decimal",
            "$date" => "date",
            "$binary" => "binData",
            "$regularExpression" => "regex",
            "$timestamp" => "timestamp",
            _ => return None,
        })
    }

    /// The BSON type of a value of canonical Extended JSON; a plain whole number is an `int`.
    fn type_of(value: &Json) -> &'static str {
        match value {
            Json::Null => "null",
            Json::Array(_) => "array",
            Json::String(_) => "string",
            Json::Bool(_) => "bool",
            Json::Number(number) => {
                if number.as_f64().is_some_and(|number| number.fract() == 0.0) {
                    "int"
                } else {
                    "double"
                }
            }
            Json::Object(object) => {
                let keys = js_keys(object);
                match keys.as_slice() {
                    [key] => wrapper(key).unwrap_or("object"),
                    _ => "object",
                }
            }
        }
    }

    fn count(values: usize) -> u64 {
        u64::try_from(values).unwrap()
    }

    /// The summary of values seen in `of` objects (or array elements).
    fn field_of(name: &str, values: &[&Json], of: usize) -> SampleField {
        let mut order: Vec<&str> = Vec::new();
        let mut counts: Vec<usize> = Vec::new();
        for value in values {
            let type_ = type_of(value);
            match order.iter().position(|each| *each == type_) {
                Some(index) => counts[index] += 1,
                None => {
                    order.push(type_);
                    counts.push(1);
                }
            }
        }
        let objects: Vec<&JsonObject> =
            values.iter().filter(|value| type_of(value) == "object").filter_map(|value| value.as_object()).collect();
        let elements: Vec<&Json> = values.iter().filter_map(|value| value.as_array()).flatten().collect();
        let mut types: Vec<SampleType> = order
            .iter()
            .zip(&counts)
            .map(|(type_, count_)| SampleType {
                type_: (*type_).to_owned(),
                count: count(*count_),
                elements: (*type_ == "array").then(|| Box::new(field_of("[]", &elements, elements.len()))),
            })
            .collect();
        types.sort_by_key(|type_| std::cmp::Reverse(type_.count));
        let fields = (!objects.is_empty()).then(|| fields_of(&objects));
        SampleField { name: name.to_owned(), count: count(values.len()), of: count(of), types, fields }
    }

    fn fields_of(objects: &[&JsonObject]) -> Vec<SampleField> {
        let mut names: Vec<&String> = Vec::new();
        for object in objects {
            for key in js_keys(object) {
                if !names.contains(&key) {
                    names.push(key);
                }
            }
        }
        names
            .into_iter()
            .map(|name| {
                let values: Vec<&Json> = objects.iter().filter_map(|object| object.get(name)).collect();
                field_of(name, &values, objects.len())
            })
            .collect()
    }

    /// The summary of the documents of a sample.
    pub(crate) fn summary_of(documents: &[Json]) -> SampleSummary {
        let objects: Vec<&JsonObject> = documents.iter().filter_map(Json::as_object).collect();
        SampleSummary { analyzed: count(documents.len()), fields: fields_of(&objects) }
    }
}
