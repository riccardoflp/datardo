//! Ported from `src/features/field/convert-type.ts`
//! Feature: field.convert-type
//!
//! Converts the values of a field to another BSON type with `$convert`, keeping the values that cannot be converted.
//! Started from **Convert type…** in the menu of a column header with `{ connection, database, collection, field,
//! array?, view?, filter, written? }`; it reads the current types of the field (`field.type-counts`), asks the type,
//! counts the values to convert with and without the array guard, and confirms.

use super::convert_plan::{CONVERT_TYPES, ConvertType, convert_plan, convert_type_of};
use super::path_rules::field_path_error;
use super::reads::left::left_after;
use super::text::{self, documents_text};
use super::type_counts::TypeCount;
use super::types::{
    Buttons, FieldPlace, GuardCodes, after_of, count_need, count_of, danger_of, document_of, field_undo, filter_of,
    guard, label_of, place_of, scope_of, undo_title, update_many_step,
};
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, OperationFeature, Outcome, Plan, Step, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde_json::json;

/// The list **Convert `<field>`**: the line with the current types, most frequent first (without them when counting
/// failed), and the types with their descriptions.
#[must_use]
pub fn convert_question(place: &FieldPlace, counts: &[TypeCount]) -> Question {
    let line = if counts.is_empty() {
        text::convert::LINE.to_owned()
    } else {
        let now: Vec<(String, f64)> = counts.iter().map(|each| (each.type_.clone(), each.count)).collect();
        format!("{} · {}", text::convert::LINE, text::convert::now(&now))
    };
    Question {
        title: text::convert::title(&place.field),
        text: None,
        button: text::convert::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "type".to_owned(),
            label: line,
            choices: CONVERT_TYPES
                .iter()
                .map(|each| Choice {
                    value: each.type_.as_str().to_owned(),
                    label: each.type_.as_str().to_owned(),
                    description: Some(each.description.to_owned()),
                    color: None,
                    element: None,
                })
                .collect(),
            default: None,
        })],
        element: None,
        about: None,
        key: None,
    }
}

fn types_read(place: &FieldPlace) -> Outcome {
    let args = json!({
        "connection": place.connection.saved.id,
        "database": place.database,
        "collection": place.collection,
        "filter": filter_of(place),
        "field": place.field,
    });
    need_read("types", "field.type-counts", args)
}

/// The rows of the count of the types, as read; none when the read gave nothing usable.
fn types_of(answers: &Answers) -> Vec<TypeCount> {
    let Some(Json::Array(types)) = answers.get("types") else {
        return Vec::new();
    };
    types
        .iter()
        .filter_map(|value| {
            let row = document_of(value)?;
            let type_ = row.get("type")?.as_str()?;
            let count = row.get("count")?.as_f64()?;
            Some(TypeCount { type_: type_.to_owned(), count })
        })
        .collect()
}

/// The plan once the values are counted.
fn convert_run(
    context: &Context,
    place: &FieldPlace,
    type_: ConvertType,
    (reached, converted): (f64, f64),
) -> Decided<Outcome> {
    let conversion = convert_plan(&filter_of(place), &place.field, type_);
    let scope = scope_of(place);
    if converted == 0.0 {
        return Ok(refuse(
            "field.convert-type/nothing-to-convert",
            text::convert::nothing(&place.field, &scope, type_.as_str()),
        ));
    }
    let left_out = reached - converted;
    let mut lines =
        vec![text::convert::question(&place.field, type_.as_str(), converted, &scope), text::convert::KEEP.to_owned()];
    if left_out > 0.0 {
        lines.push(text::convert::left_out(left_out, &place.field));
    }
    let undo = field_undo(context, place, &conversion.filter, converted)?;
    let mut after = after_of(place, text::convert::done(&place.field, type_.as_str(), converted, &place.collection));
    after.push(left_after(place, &conversion.filter));
    Ok(run(Plan {
        title: undo_title(&text::convert::undo(&place.field, type_.as_str()), place),
        steps: vec![Step::Engine(update_many_step(place, &conversion.filter, Json::Array(conversion.update.clone())))],
        danger: danger_of(
            place,
            &lines,
            undo.recorded,
            Buttons { some: text::convert::CONFIRM, all: text::convert::CONFIRM_ALL },
        ),
        touches: Some(documents_text(converted)),
        undo: undo.undo,
        publishes: true,
        after,
    }))
}

fn refusal_of(place: &FieldPlace) -> Option<Outcome> {
    let refused = guard(
        place,
        GuardCodes {
            read_only: "field.convert-type/read-only",
            view: "field.convert-type/view",
            invalid_filter: "field.convert-type/invalid-filter",
        },
    );
    if refused.is_some() {
        return refused;
    }
    if let Some(array) = &place.array {
        let message =
            format!("{}\n{}", text::array_element(&label_of(place), array, text::convert::ACTION), text::ARRAY_ADVICE);
        return Some(refuse("field.convert-type/array-element", message));
    }
    field_path_error(&place.field)
        .map(|invalid| refuse("field.convert-type/invalid-path", text::invalid_path(&place.field, &invalid)))
}

/// Feature: field.convert-type — refuses, reads the types, asks one, counts, then plans the `$convert`.
///
/// # Errors
/// When it is not started on a column of a saved connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(Failure::new(
            "field.convert-type needs { connection, database, collection, field } of a saved connection.",
        ));
    };
    if let Some(refused) = refusal_of(&place) {
        return Ok(refused);
    }
    let Some(type_) = convert_type_of(answers.get("type")) else {
        return Ok(if answers.get("types").is_none() {
            types_read(&place)
        } else {
            ask(convert_question(&place, &types_of(answers)))
        });
    };
    let conversion = convert_plan(&filter_of(&place), &place.field, type_);
    let Some(reached) = count_of(answers, "reached") else {
        return Ok(count_need(context, &place, "reached", &conversion.reached));
    };
    match count_of(answers, "converted") {
        None => Ok(count_need(context, &place, "converted", &conversion.filter)),
        Some(converted) => convert_run(context, &place, type_, (reached, converted)),
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "field.convert-type", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::field::reads::left;
    use crate::field::testing::{Start, danger_text, field_context, message_of, plan_of, read_of, started};
    use datardo_shared::feature::{ReadStart, Reply};
    use datardo_shared::json::to_json;

    fn context() -> Context {
        field_context("field.convert-type", json!({}))
    }

    fn undo_off() -> Context {
        field_context("field.convert-type", json!({ "datardo.undo.enabled": false }))
    }

    fn types() -> Json {
        json!([
            { "type": "string", "count": 2 },
            { "type": "double", "count": 1 },
            { "type": "null", "count": 1 },
            { "type": "array", "count": 1 },
            { "type": "int", "count": 1 },
        ])
    }

    fn by_kind() -> Start {
        Start { filter: Some(json!({ "kind": "x" })), written: Some("{ kind: \"x\" }"), ..Start::field("v") }
    }

    fn counted(start: &Start, reached: u32, converted: u32) -> Answers {
        started(start, json!({ "types": types(), "type": "int", "reached": reached, "converted": converted }))
    }

    mod field_convert_type {
        use super::*;

        #[test]
        fn reads_the_types_of_v_first_then_lists_them_with_the_types_to_convert_to() {
            let read = read_of(plan(&context(), &started(&Start::field("v"), json!({}))));
            assert_match(&read, &json!({ "key": "types", "read": "field.type-counts" }));
            assert_match(&read["args"], &json!({ "field": "v", "filter": {} }));
            let outcome =
                to_json(&plan(&context(), &started(&Start::field("v"), json!({ "types": types() }))).unwrap());
            assert_eq!(outcome["kind"], "ask");
            assert_eq!(outcome["question"]["title"], "Convert v");
            let field = &outcome["question"]["fields"][0];
            assert_eq!(
                field["label"],
                "Type to convert the values to · now: string 2 · double 1 · null 1 · array 1 · int 1"
            );
            let values: Vec<&Json> =
                field["choices"].as_array().unwrap().iter().map(|choice| &choice["value"]).collect();
            assert_eq!(
                to_json(&values),
                json!(["string", "int", "long", "double", "decimal", "bool", "date", "objectId"])
            );
        }

        #[test]
        fn opens_the_list_without_the_now_part_when_counting_failed_or_took_too_long() {
            let outcome = to_json(&plan(&context(), &started(&Start::field("v"), json!({ "types": [] }))).unwrap());
            assert_eq!(outcome["question"]["fields"][0]["label"], "Type to convert the values to");
        }

        #[test]
        fn asks_about_3_documents_for_int_keeping_the_values_that_cannot_be_converted() {
            let first =
                read_of(plan(&context(), &started(&Start::field("v"), json!({ "types": types(), "type": "int" }))));
            assert_match(
                &first["args"],
                &json!({ "filter": "{ v: { $exists: true, $not: { $type: [\"int\", \"null\", \"array\"] } } }" }),
            );
            let converted = plan_of(plan(&context(), &counted(&Start::field("v"), 3, 3)));
            assert_eq!(
                converted["steps"][0]["text"],
                "db.people.updateMany({ v: { $exists: true, $not: { $type: [\"int\", \"null\", \"array\"] } } }, \
                 [{ $set: { v: { $convert: { input: \"$v\", to: \"int\", onError: \"$v\", onNull: \"$v\" } } } }])"
            );
            assert_eq!(
                danger_text(&converted),
                "Convert v to int in 3 documents of people?\n\
                 Values that can't be converted keep their value and type; null and arrays are left as they are.\n\
                 The filter is empty, so every document of the collection is affected."
            );
            assert_match(&converted["danger"], &json!({ "kind": "confirm", "button": "Convert in all" }));
        }

        #[test]
        fn leaves_out_and_counts_a_document_where_nested_is_an_array() {
            let converted = plan_of(plan(&context(), &counted(&Start::field("nested.n"), 3, 2)));
            assert!(danger_text(&converted).contains("1 document where nested.n is inside an array is left out."));
        }

        #[test]
        fn writes_nothing_when_every_value_already_has_the_type() {
            assert_json(
                &plan(&context(), &counted(&by_kind(), 0, 0)).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "field.convert-type/nothing-to-convert",
                    "message": "No value of v matching the filter needs converting to int: null, missing values and arrays are left as they are.",
                }),
            );
        }

        #[test]
        fn writes_nothing_on_items_qty() {
            let start = Start { array: Some("items"), ..Start::field("items.qty") };
            let outcome = to_json(&plan(&context(), &started(&start, json!({}))).unwrap());
            assert_match(&outcome, &json!({ "kind": "refuse", "code": "field.convert-type/array-element" }));
            assert!(message_of(&outcome).contains(
                "items[].qty is a field of the elements of the array items: Convert type can't change fields inside arrays."
            ));
        }

        #[test]
        fn with_an_empty_filter_and_the_undo_history_off_asks_to_type_people() {
            let converted = plan_of(plan(&undo_off(), &counted(&Start::field("v"), 3, 3)));
            assert_match(
                &converted["danger"],
                &json!({ "kind": "destructive", "button": "Convert in all", "name": "people" }),
            );
        }

        #[test]
        fn with_a_filter_and_the_undo_history_off_confirms_with_convert() {
            let converted = plan_of(plan(&undo_off(), &counted(&by_kind(), 3, 3)));
            assert_match(&converted["danger"], &json!({ "kind": "confirm", "button": "Convert" }));
        }

        #[test]
        fn is_in_the_undo_history_as_convert_field_v_to_int_and_publishes_for_redis_oplog() {
            let converted = plan_of(plan(&context(), &counted(&Start::field("v"), 3, 3)));
            assert_eq!(converted["title"], "Convert field v to int");
            assert_eq!(converted["publishes"], true);
            assert_match(&converted["undo"], &json!({ "keeps": { "collection": "people", "written": {} } }));
        }

        #[test]
        fn counts_the_values_still_not_converted_after_the_write_and_says_1_value_could_not_be_converted() {
            let converted = plan_of(plan(&context(), &counted(&Start::field("v"), 3, 3)));
            assert_match(
                &converted["after"][0],
                &json!({ "kind": "notify", "level": "success", "text": "Converted v to int in 3 documents of people." }),
            );
            let start = converted["after"].as_array().unwrap().iter().find(|after| after["kind"] == "start").unwrap();
            assert_match(
                start,
                &json!({
                    "feature": "field.convert-type:left",
                    "args": {
                        "collection": "people",
                        "filter": { "v": { "$exists": true, "$not": { "$type": ["int", "null", "array"] } } }
                    }
                }),
            );
            let Ok(ReadStart::Request(read)) = left::request(&context(), &start["args"]) else { panic!("no request") };
            assert_match(&read, &json!({ "requests": [{ "request": { "method": "countDocuments" } }] }));
            let one = left::parse(&[Reply::Mongo(json!({ "$numberLong": "1" }))], &Json::Null).unwrap();
            assert_json(
                &left::after(&one, &context()),
                &json!([{ "kind": "notify", "level": "warning", "text": "1 value couldn't be converted and kept its type." }]),
            );
            let none = left::parse(&[Reply::Mongo(json!({ "$numberInt": "0" }))], &Json::Null).unwrap();
            assert_json(&left::after(&none, &context()), &json!([]));
        }

        #[test]
        fn is_refused_on_a_view_and_on_a_read_only_connection() {
            let view = Start { view: true, ..Start::field("v") };
            assert_match(
                &plan(&context(), &started(&view, json!({}))).unwrap(),
                &json!({ "code": "field.convert-type/view" }),
            );
            let production = Start { connection: Some("c-production"), ..Start::field("v") };
            assert_match(
                &plan(&context(), &started(&production, json!({}))).unwrap(),
                &json!({ "code": "field.convert-type/read-only" }),
            );
        }
    }
}
