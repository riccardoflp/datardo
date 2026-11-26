//! Ported from `src/features/compare/field-diff.ts`
//! Feature: compare.field-diff
//!
//! The fields in which two documents with the same `_id` differ, each with its value on the left and on the right (as
//! canonical Extended JSON, absent where that side lacks the field), the two BSON types when they are the only
//! difference, and the summary the list shows. The order of fields is never a row of a field: two documents that differ
//! only by it give the one row `(field order)`.

use super::equality::{child_path, comparable, compared_text};
use super::types::{EqualityOptions, MOST_FIELD_ROWS};
use crate::javascript::number_of_json;
use crate::js_like::{js_entries, json_text};
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::{BsonType, bson_type, wrapper_type};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// The path of the row of two documents that differ only by the order of their fields.
pub const FIELD_ORDER_PATH: &str = "(field order)";

/// One differing field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldRow {
    /// The path with the index of array elements: `items.1.qty`.
    pub path: String,
    /// The value on the left, absent where the left lacks the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Json>,
    /// The value on the right, absent where the right lacks the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Json>,
    /// The two BSON types, when the values are written the same in relaxed form and differ by type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<[String; 2]>,
}

/// The rows, and their summary for the list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FieldDifference {
    /// The rows.
    pub rows: Vec<FieldRow>,
    /// Their summary.
    pub summary: String,
}

/// Where the walk is: the path shown (with indexes) and the path **Ignore** is matched with (without them).
struct Where<'a> {
    path: &'a str,
    ignore_path: &'a str,
}

/// The names of the BSON types, as the row shows them beside the values.
fn type_name(value: &Json) -> String {
    match bson_type(value) {
        BsonType::Bool => "boolean".to_owned(),
        other => other.as_str().to_owned(),
    }
}

fn is_number_type(kind: Option<BsonType>) -> bool {
    matches!(kind, Some(BsonType::Int | BsonType::Long | BsonType::Double))
}

/// `String(Number(Object.values(object)[0]))`: the number a wrapper of a number holds, as JavaScript writes it.
fn wrapped_number_text(object: &JsonObject) -> String {
    js_number_text(number_of_json(js_entries(object).first().map(|(_, item)| *item)))
}

/// A value as relaxed Extended JSON writes it: numbers of every type as plain numbers.
fn relaxed_text(value: &Json) -> String {
    match value {
        Json::Array(items) => format!("[{}]", items.iter().map(relaxed_text).collect::<Vec<_>>().join(",")),
        Json::Object(object) => {
            let kind = wrapper_type(object);
            if is_number_type(kind) {
                return wrapped_number_text(object);
            }
            if kind.is_some() {
                return json_text(value);
            }
            let fields: Vec<String> = js_entries(object)
                .into_iter()
                .map(|(name, item)| format!("{}:{}", json_text(&Json::String(name.clone())), relaxed_text(item)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        _ => json_text(value),
    }
}

/// A value as its row shows it when only its type differs: a number of any type as a plain number (`1`).
#[must_use]
pub fn relaxed_value_text(value: &Json) -> String {
    match value {
        Json::Object(object) if is_number_type(wrapper_type(object)) => wrapped_number_text(object),
        _ => formatted_value(value, Layout::OneLine, None),
    }
}

fn as_document(value: &Json) -> Option<&JsonObject> {
    value.as_object().filter(|object| wrapper_type(object).is_none())
}

fn whole_row(left: &Json, right: &Json, path: &str) -> FieldRow {
    let same_text = relaxed_text(left) == relaxed_text(right);
    FieldRow {
        path: path.to_owned(),
        left: Some(left.clone()),
        right: Some(right.clone()),
        types: same_text.then(|| [type_name(left), type_name(right)]),
    }
}

struct Walk<'a> {
    rows: Vec<FieldRow>,
    options: &'a EqualityOptions,
}

impl Walk<'_> {
    fn is_same(&self, left: &Json, right: &Json, ignore_path: &str) -> bool {
        let unordered = EqualityOptions { ignore_order: true, ..self.options.clone() };
        compared_text(left, &unordered, ignore_path) == compared_text(right, &unordered, ignore_path)
    }

    fn values(&mut self, left: &Json, right: &Json, place: &Where<'_>) {
        if self.rows.len() >= MOST_FIELD_ROWS || self.is_same(left, right, place.ignore_path) {
            return;
        }
        if let (Some(left), Some(right)) = (as_document(left), as_document(right)) {
            self.documents(left, right, place);
            return;
        }
        if let (Json::Array(lefts), Json::Array(rights)) = (left, right)
            && lefts.len() == rights.len()
        {
            for (index, (item, other)) in lefts.iter().zip(rights).enumerate() {
                let path = child_path(place.path, &index.to_string());
                self.values(item, other, &Where { path: &path, ignore_path: place.ignore_path });
            }
            return;
        }
        self.rows.push(whole_row(left, right, place.path));
    }

    fn documents(&mut self, left: &JsonObject, right: &JsonObject, place: &Where<'_>) {
        let lefts = js_entries(left).into_iter().map(|(name, _)| name);
        let rights = js_entries(right).into_iter().map(|(name, _)| name).filter(|name| !left.contains_key(*name));
        let names: Vec<&String> = lefts.chain(rights).collect();
        for name in names {
            let ignore_path = child_path(place.ignore_path, name);
            if self.rows.len() >= MOST_FIELD_ROWS || self.options.ignore.contains(&ignore_path) {
                continue;
            }
            let path = child_path(place.path, name);
            match (left.get(name), right.get(name)) {
                (in_left, None) => {
                    self.rows.push(FieldRow {
                        path,
                        left: Some(in_left.cloned().unwrap_or(Json::Null)),
                        right: None,
                        types: None,
                    });
                }
                (None, Some(in_right)) => {
                    self.rows.push(FieldRow { path, left: None, right: Some(in_right.clone()), types: None });
                }
                (Some(in_left), Some(in_right)) => {
                    self.values(in_left, in_right, &Where { path: &path, ignore_path: &ignore_path });
                }
            }
        }
    }
}

/// The paths of the rows joined by `, `; with more than 4, the first 4 and the number of the others.
#[must_use]
pub fn fields_summary(rows: &[FieldRow]) -> String {
    let paths: Vec<&str> = rows.iter().map(|row| row.path.as_str()).collect();
    if paths.len() > 4 { format!("{} (+{})", paths[..4].join(", "), paths.len() - 4) } else { paths.join(", ") }
}

/// Feature: compare.field-diff — the differing fields of two documents with the options of the comparison.
#[must_use]
pub fn field_diff(left: &Json, right: &Json, options: &EqualityOptions) -> FieldDifference {
    let mut walk = Walk { rows: Vec::new(), options };
    walk.values(left, right, &Where { path: "", ignore_path: "" });
    let rows = if walk.rows.is_empty() && comparable(left, options) != comparable(right, options) {
        vec![FieldRow { path: FIELD_ORDER_PATH.to_owned(), left: None, right: None, types: None }]
    } else {
        walk.rows.truncate(MOST_FIELD_ROWS);
        walk.rows
    };
    let summary = fields_summary(&rows);
    FieldDifference { rows, summary }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::compare::equality::tests::{double, int};
    use crate::compare::page::inspector::{InspectorView, inspector_view};
    use crate::compare::read_details::DetailEntry;
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn options(ignore: &[&str], ignore_order: bool, numbers_by_value: bool) -> EqualityOptions {
        EqualityOptions {
            ignore: ignore.iter().map(|path| (*path).to_owned()).collect(),
            ignore_order,
            numbers_by_value,
        }
    }

    fn defaults() -> EqualityOptions {
        options(&[], true, true)
    }

    fn by_type() -> EqualityOptions {
        options(&[], true, false)
    }

    fn rows_of(left: &Json, right: &Json, given: &EqualityOptions) -> Json {
        to_json(&field_diff(left, right, given).rows)
    }

    fn different(difference: FieldDifference) -> DetailEntry {
        DetailEntry::Different { id: int(1), rows: difference.rows, summary: difference.summary }
    }

    fn shown_rows(entry: &DetailEntry) -> Json {
        match inspector_view(entry, None) {
            InspectorView::Different { rows, .. } => to_json(&rows),
            InspectorView::OneSide { .. } => panic!("not the inspector of a different document"),
        }
    }

    mod compare_field_diff {
        use super::*;

        #[test]
        fn a_changed_value() {
            let rows = rows_of(
                &json!({ "_id": int(1), "status": "new", "total": int(10) }),
                &json!({ "_id": int(1), "status": "paid", "total": int(10) }),
                &defaults(),
            );
            assert_eq!(rows, json!([{ "path": "status", "left": "new", "right": "paid" }]));
        }

        #[test]
        fn a_field_only_on_the_right() {
            let rows = rows_of(
                &json!({ "_id": int(1), "a": int(1) }),
                &json!({ "_id": int(1), "a": int(1), "b": int(2) }),
                &defaults(),
            );
            assert_eq!(rows, json!([{ "path": "b", "right": int(2) }]));
        }

        #[test]
        fn a_field_of_a_sub_document() {
            let rows = rows_of(
                &json!({ "_id": int(1), "ship": { "city": "Turin", "zip": "10100" } }),
                &json!({ "_id": int(1), "ship": { "city": "Turin", "zip": "10121" } }),
                &defaults(),
            );
            assert_eq!(rows, json!([{ "path": "ship.zip", "left": "10100", "right": "10121" }]));
        }

        #[test]
        fn an_element_of_an_array_of_the_same_length() {
            let rows = rows_of(
                &json!({ "_id": int(1), "items": [{ "sku": "A", "qty": int(1) }, { "sku": "B", "qty": int(2) }] }),
                &json!({ "_id": int(1), "items": [{ "sku": "A", "qty": int(1) }, { "sku": "B", "qty": int(3) }] }),
                &defaults(),
            );
            assert_eq!(rows, json!([{ "path": "items.1.qty", "left": int(2), "right": int(3) }]));
        }

        #[test]
        fn arrays_of_different_lengths_whole() {
            let rows = rows_of(
                &json!({ "_id": int(1), "tags": ["a", "b"] }),
                &json!({ "_id": int(1), "tags": ["a", "b", "c"] }),
                &defaults(),
            );
            assert_eq!(rows, json!([{ "path": "tags", "left": ["a", "b"], "right": ["a", "b", "c"] }]));
        }

        #[test]
        fn numbers_by_type() {
            let rows = rows_of(
                &json!({ "_id": int(1), "n": int(1) }),
                &json!({ "_id": int(1), "n": double("1.0") }),
                &by_type(),
            );
            assert_eq!(
                rows,
                json!([{ "path": "n", "left": int(1), "right": double("1.0"), "types": ["int", "double"] }])
            );
        }

        #[test]
        fn a_string_and_a_number() {
            let rows =
                rows_of(&json!({ "_id": int(1), "v": "1" }), &json!({ "_id": int(1), "v": int(1) }), &defaults());
            assert_eq!(rows, json!([{ "path": "v", "left": "1", "right": int(1) }]));
        }

        #[test]
        fn only_the_order_of_fields() {
            let rows = rows_of(
                &json!({ "_id": int(1), "a": int(1), "b": int(2) }),
                &json!({ "_id": int(1), "b": int(2), "a": int(1) }),
                &options(&[], false, true),
            );
            assert_eq!(rows, json!([{ "path": "(field order)" }]));
        }

        #[test]
        fn an_ignored_field() {
            let rows = rows_of(
                &json!({ "_id": int(1), "a": "x", "updatedAt": int(1) }),
                &json!({ "_id": int(1), "a": "y", "updatedAt": int(2) }),
                &options(&["updatedAt"], true, true),
            );
            assert_eq!(rows, json!([{ "path": "a", "left": "x", "right": "y" }]));
        }

        #[test]
        fn an_ignored_field_of_array_elements() {
            let rows = rows_of(
                &json!({ "_id": int(1), "items": [{ "price": int(1), "tmp": int(1) }] }),
                &json!({ "_id": int(1), "items": [{ "price": int(2), "tmp": int(2) }] }),
                &options(&["items.tmp"], true, true),
            );
            assert_eq!(rows, json!([{ "path": "items.0.price", "left": int(1), "right": int(2) }]));
        }

        #[test]
        fn sums_up_6_differing_fields_as_a_b_c_d_2() {
            let left = json!({ "a": int(1), "b": int(1), "c": int(1), "d": int(1), "e": int(1), "f": int(1) });
            let right = json!({ "a": int(2), "b": int(2), "c": int(2), "d": int(2), "e": int(2), "f": int(2) });
            assert_eq!(field_diff(&left, &right, &defaults()).summary, "a, b, c, d (+2)");
        }

        #[test]
        fn shows_a_field_only_on_the_left_with_on_the_right_and_the_tooltip_the_field_is_missing() {
            let difference = field_diff(&json!({ "_id": int(1), "a": int(1) }), &json!({ "_id": int(1) }), &defaults());
            assert_eq!(to_json(&difference.rows), json!([{ "path": "a", "left": int(1) }]));
            let shown = shown_rows(&different(difference));
            assert_eq!(
                shown[0],
                json!({
                    "kind": "field",
                    "path": "a",
                    "left": { "text": "1" },
                    "right": { "text": "—", "hint": "The field is missing" },
                })
            );
        }

        #[test]
        fn returns_200_rows_of_two_documents_that_differ_in_250_fields() {
            let left: JsonObject = (0..250).map(|index| (format!("f{index}"), int(1))).collect();
            let right: JsonObject = (0..250).map(|index| (format!("f{index}"), int(2))).collect();
            assert_eq!(field_diff(&Json::Object(left), &Json::Object(right), &defaults()).rows.len(), 200);
        }

        #[test]
        fn gives_no_row_for_1_against_1_0_with_compare_numbers_by_value() {
            assert!(field_diff(&json!({ "n": int(1) }), &json!({ "n": double("1.0") }), &defaults()).rows.is_empty());
        }

        #[test]
        fn shows_the_row_field_order_as_one_sentence_across_the_two_value_columns() {
            let difference = field_diff(
                &json!({ "a": int(1), "b": int(2) }),
                &json!({ "b": int(2), "a": int(1) }),
                &options(&[], false, true),
            );
            assert_eq!(
                shown_rows(&different(difference)),
                json!([{ "kind": "field-order", "path": "(field order)", "text": "Same fields and values in a different order" }])
            );
        }

        #[test]
        fn shows_the_bson_types_beside_values_that_look_the_same() {
            let difference = field_diff(&json!({ "n": int(1) }), &json!({ "n": double("1.0") }), &by_type());
            assert_eq!(
                shown_rows(&different(difference))[0],
                json!({
                    "kind": "field",
                    "path": "n",
                    "left": { "text": "1", "type": "int" },
                    "right": { "text": "1", "type": "double" },
                })
            );
        }
    }
}
