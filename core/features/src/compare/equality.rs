//! Ported from `src/features/compare/equality.ts`
//! Feature: compare.equality
//!
//! When two documents with the same `_id` are identical: the text [`comparable`] gives is the same exactly when they
//! compare equal under **Ignore**, **Ignore field order** and **Compare numbers by value**; `compare.read` hashes it
//! with SHA-1, one hash per `_id`. Every other BSON type is compared with its type: the string `"1"` is never the
//! number `1`, a date never its number of milliseconds, a `Decimal128` never another type of number.

use super::types::EqualityOptions;
use crate::javascript::number_of_text;
use crate::js_like::{is_whole_number_text, js_entries, json_text};
use crate::query::mongosh::ejson::{BsonType, wrapper_type};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use std::cmp::Ordering;

/// The paths **Ignore** names: split on commas, spaces and new lines, without blanks or duplicates, in their order.
#[must_use]
pub fn ignored_paths(text: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for path in text.split(|character: char| character == ',' || is_js_space(character)) {
        if !path.is_empty() && !paths.iter().any(|kept| kept == path) {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// Whether a character is matched by `\s` of a JavaScript regular expression.
fn is_js_space(character: char) -> bool {
    matches!(character, '\u{feff}' | '\u{a0}' | '\u{1680}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}')
        || matches!(character, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{3000}')
        || ('\u{2000}'..='\u{200a}').contains(&character)
}

/// The path of a field under `path`: the path of the fields of array elements has no index (`items.price`).
#[must_use]
pub fn child_path(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_owned() } else { format!("{path}.{name}") }
}

fn is_number_type(kind: BsonType) -> bool {
    matches!(kind, BsonType::Int | BsonType::Long | BsonType::Double)
}

/// `BigInt(digits).toString()` of digits with an optional minus: no leading zeros, no `-0`.
fn big_int_of_digits(written: &str) -> String {
    let (minus, digits) = match written.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, written),
    };
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        "0".to_owned()
    } else if minus {
        format!("-{digits}")
    } else {
        digits.to_owned()
    }
}

/// `BigInt(value).toString()` of a whole, finite number: its exact digits, `0` for `-0`.
fn big_int_of_number(value: f64) -> String {
    if value == 0.0 { "0".to_owned() } else { format!("{value:.0}") }
}

/// The value of an `Int32`, an `Int64` or a `Double` as text that is the same for equal values of the three types:
/// longs exactly beyond the 53 bits of a double, `-0` as `0`, `NaN` as itself, the two infinities apart.
fn number_key(kind: BsonType, written: &str) -> String {
    if kind == BsonType::Long {
        return if is_whole_number_text(written, true) { big_int_of_digits(written) } else { written.to_owned() };
    }
    let value = number_of_text(written);
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value.fract() == 0.0 { big_int_of_number(value) } else { js_number_text(value) }
}

fn typed_text(value: &JsonObject, kind: BsonType, options: &EqualityOptions) -> String {
    if options.numbers_by_value && is_number_type(kind) {
        let written = js_entries(value).first().and_then(|(_, item)| item.as_str()).unwrap_or_default();
        return format!("{{\"$number\":{}}}", json_text(&Json::String(number_key(kind, written))));
    }
    json_text(&Json::Object(value.clone()))
}

/// The order of `<` between two texts of JavaScript: by their UTF-16 code units.
fn by_code_units(first: &str, second: &str) -> Ordering {
    first.encode_utf16().cmp(second.encode_utf16())
}

fn document_text(value: &JsonObject, options: &EqualityOptions, path: &str) -> String {
    let mut kept: Vec<(&String, &Json)> =
        js_entries(value).into_iter().filter(|(name, _)| !options.ignore.contains(&child_path(path, name))).collect();
    if options.ignore_order {
        kept.sort_by(|first, second| by_code_units(first.0, second.0));
    }
    let fields: Vec<String> = kept
        .into_iter()
        .map(|(name, item)| {
            format!(
                "{}:{}",
                json_text(&Json::String(name.clone())),
                compared_text(item, options, &child_path(path, name))
            )
        })
        .collect();
    format!("{{{}}}", fields.join(","))
}

/// The text of a value as it is compared, at `path` of its document: the fields **Ignore** names left out, numbers by
/// value and fields sorted by name as the options say. Two values compare equal when their texts are the same.
#[must_use]
pub fn compared_text(value: &Json, options: &EqualityOptions, path: &str) -> String {
    match value {
        Json::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| compared_text(item, options, path)).collect();
            format!("[{}]", items.join(","))
        }
        Json::Object(object) => match wrapper_type(object) {
            None => document_text(object, options, path),
            Some(kind) => typed_text(object, kind, options),
        },
        _ => json_text(value),
    }
}

/// Feature: compare.equality — the text that is the same exactly when two documents compare equal.
#[must_use]
pub fn comparable(document: &Json, options: &EqualityOptions) -> String {
    compared_text(document, options, "")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// `Int32`.
    pub(crate) fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// `Double`.
    pub(crate) fn double(written: &str) -> Json {
        json!({ "$numberDouble": written })
    }

    /// `Int64`.
    pub(crate) fn long(written: &str) -> Json {
        json!({ "$numberLong": written })
    }

    /// `Decimal128`.
    pub(crate) fn decimal(written: &str) -> Json {
        json!({ "$numberDecimal": written })
    }

    fn options(ignore: &[&str], ignore_order: bool, numbers_by_value: bool) -> EqualityOptions {
        EqualityOptions {
            ignore: ignore.iter().map(|path| (*path).to_owned()).collect(),
            ignore_order,
            numbers_by_value,
        }
    }

    fn result(left: &Json, right: &Json, given: &EqualityOptions) -> &'static str {
        if comparable(left, given) == comparable(right, given) { "identical" } else { "different" }
    }

    mod compare_equality {
        use super::*;

        fn both() -> EqualityOptions {
            options(&[], true, true)
        }

        #[test]
        fn field_order_counts() {
            let given = options(&[], false, false);
            assert_eq!(
                result(&json!({ "a": int(1), "b": int(2) }), &json!({ "b": int(2), "a": int(1) }), &given),
                "different"
            );
        }

        #[test]
        fn ignore_field_order() {
            let given = options(&[], true, false);
            assert_eq!(
                result(&json!({ "a": int(1), "b": int(2) }), &json!({ "b": int(2), "a": int(1) }), &given),
                "identical"
            );
        }

        #[test]
        fn ignore_field_order_inside_arrays() {
            let given = options(&[], true, false);
            let left = json!({ "x": [{ "a": int(1), "b": int(2) }] });
            let right = json!({ "x": [{ "b": int(2), "a": int(1) }] });
            assert_eq!(result(&left, &right, &given), "identical");
        }

        #[test]
        fn the_order_of_array_elements() {
            assert_eq!(
                result(&json!({ "a": [int(1), int(2)] }), &json!({ "a": [int(2), int(1)] }), &both()),
                "different"
            );
        }

        #[test]
        fn numbers_by_type() {
            let given = options(&[], false, false);
            assert_eq!(result(&json!({ "n": int(1) }), &json!({ "n": double("1.0") }), &given), "different");
        }

        #[test]
        fn an_int_and_a_long_by_value() {
            let given = options(&[], false, true);
            assert_eq!(result(&json!({ "n": int(1) }), &json!({ "n": long("1") }), &given), "identical");
        }

        #[test]
        fn one_point_five_and_1_by_value() {
            let given = options(&[], false, true);
            assert_eq!(result(&json!({ "n": double("1.5") }), &json!({ "n": int(1) }), &given), "different");
        }

        #[test]
        fn a_long_beyond_53_bits() {
            let given = options(&[], false, true);
            let left = json!({ "n": long("9007199254740993") });
            assert_eq!(result(&left, &json!({ "n": double("9007199254740992.0") }), &given), "different");
        }

        #[test]
        fn a_long_at_53_bits() {
            let given = options(&[], false, true);
            let left = json!({ "n": long("9007199254740992") });
            assert_eq!(result(&left, &json!({ "n": double("9007199254740992.0") }), &given), "identical");
        }

        #[test]
        fn ignored_paths_at_any_depth() {
            let given = options(&["updatedAt", "meta.rev", "items.tmp"], false, false);
            let left = json!({ "updatedAt": int(1), "meta": { "rev": int(1), "v": int(1) }, "items": [{ "a": int(1), "tmp": int(1) }] });
            let right = json!({ "updatedAt": int(2), "meta": { "rev": int(2), "v": int(1) }, "items": [{ "a": int(1), "tmp": int(2) }] });
            assert_eq!(result(&left, &right, &given), "identical");
        }

        #[test]
        fn only_the_exact_path() {
            let given = options(&["b"], false, false);
            assert_eq!(result(&json!({ "a": { "b": int(1) } }), &json!({ "a": { "b": int(2) } }), &given), "different");
        }

        #[test]
        fn counts_0_0_and_0_equal_by_value_and_never_a_decimal128_and_an_int() {
            assert_eq!(result(&json!({ "n": double("-0.0") }), &json!({ "n": int(0) }), &both()), "identical");
            assert_eq!(result(&json!({ "n": decimal("1") }), &json!({ "n": int(1) }), &both()), "different");
        }

        #[test]
        fn counts_nan_equal_to_nan_and_the_two_infinities_apart() {
            assert_eq!(result(&json!({ "n": double("NaN") }), &json!({ "n": double("NaN") }), &both()), "identical");
            let right = json!({ "n": double("-Infinity") });
            assert_eq!(result(&json!({ "n": double("Infinity") }), &right, &both()), "different");
        }

        #[test]
        fn compares_every_other_value_with_its_bson_type() {
            assert_eq!(result(&json!({ "v": "1" }), &json!({ "v": int(1) }), &both()), "different");
            let date = json!({ "at": { "$date": { "$numberLong": "0" } } });
            assert_eq!(result(&date, &json!({ "at": long("0") }), &both()), "different");
        }

        #[test]
        fn splits_ignore_on_commas_spaces_and_new_lines_without_blanks_or_duplicates() {
            assert_eq!(ignored_paths(" a, b.c  a\n,d ,"), vec!["a", "b.c", "d"]);
        }

        #[test]
        fn writes_numbers_by_value_as_their_exact_digits() {
            assert_eq!(comparable(&double("1e21"), &both()), r#"{"$number":"1000000000000000000000"}"#);
            assert_eq!(comparable(&long("-007"), &both()), r#"{"$number":"-7"}"#);
            assert_eq!(comparable(&double("2.5"), &both()), r#"{"$number":"2.5"}"#);
        }
    }
}
