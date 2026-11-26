//! Ported from `src/features/table/copy/plain.ts`
//! Values of canonical Extended JSON written for the copy formats (`table.copy-text`): the Extended JSON that reads back
//! with every type and stays readable, and plain JSON for tools that know nothing of BSON.

use crate::javascript::{iso_string, number_of_json, number_of_text};
use crate::js_like::js_entries;
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::{BsonType, bson_type, date_milliseconds, object_field, subdocument, text_of_json};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::js_number_text;
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};

/// The last millisecond of the year 9999, after which a date keeps its canonical form.
const END_OF_9999: f64 = 253_402_300_799_999.0;

/// A value of plain JSON, or a date the YAML writer leaves unquoted.
#[derive(Clone, PartialEq, Debug)]
pub enum Plain {
    /// `null`.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A text.
    String(String),
    /// A date written plainly, which YAML writes as a timestamp without quotes.
    Date(String),
    /// A list.
    Array(Vec<Plain>),
    /// An object, its keys in order.
    Object(Vec<(String, Plain)>),
}

impl Serialize for Plain {
    /// As `JSON.stringify` writes it: a number as JavaScript writes it (`null` when not finite), a date as the object
    /// its class is, `{ "date": "…" }`.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_none(),
            Self::Bool(flag) => serializer.serialize_bool(*flag),
            Self::Number(number) => js_number(*number).serialize(serializer),
            Self::String(text) => serializer.serialize_str(text),
            Self::Date(date) => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("date", date)?;
                map.end()
            }
            Self::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Self::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (key, value) in entries {
                    map.serialize_entry(key, value)?;
                }
                map.end()
            }
        }
    }
}

/// The ISO text of a date, or `None` for one JavaScript cannot hold.
#[must_use]
pub fn iso_of_date(value: &Json) -> Option<String> {
    let milliseconds = date_milliseconds(value)?;
    iso_string(number_of_text(&milliseconds))
}

/// The milliseconds of a date as `Number(dateMilliseconds(value))` reads them: `NaN` when it is not a date.
fn milliseconds_of(value: &Json) -> f64 {
    date_milliseconds(value).map_or(f64::NAN, |digits| number_of_text(&digits))
}

/// A value as the Extended JSON a copy writes: a string, a boolean, null, an `Int32` and a `Double` with a fraction
/// plainly, a date from 1970 to 9999 as `{ "$date": "<ISO>" }`, every other value in its canonical form.
#[must_use]
pub fn copied_extended_json(value: &Json) -> Json {
    if let Json::Array(items) = value {
        return Json::Array(items.iter().map(copied_extended_json).collect());
    }
    if let Some(object) = subdocument(Some(value)) {
        return Json::Object(
            js_entries(object).into_iter().map(|(key, inner)| (key.clone(), copied_extended_json(inner))).collect(),
        );
    }
    match bson_type(value) {
        BsonType::Int if !value.is_number() => js_number(number_of_json(object_field(Some(value), "$numberInt"))),
        BsonType::Double if !value.is_number() => {
            let number = number_of_json(object_field(Some(value), "$numberDouble"));
            if number.is_finite() && number.fract() != 0.0 { js_number(number) } else { value.clone() }
        }
        BsonType::Date => {
            let milliseconds = milliseconds_of(value);
            match iso_of_date(value) {
                Some(iso) if (0.0..=END_OF_9999).contains(&milliseconds) => serde_json::json!({ "$date": iso }),
                _ => value.clone(),
            }
        }
        _ => value.clone(),
    }
}

fn number_or_text(written: &str) -> Plain {
    let number = number_of_text(written);
    if number.is_finite() && js_number_text(number) == written {
        Plain::Number(number)
    } else {
        Plain::String(written.to_owned())
    }
}

/// `UUID("…")` gives the UUID, `BinData(0, "…")` the base64.
fn binary_plain(value: &JsonObject) -> String {
    let written = formatted_value(&Json::Object(value.clone()), Layout::OneLine, None);
    if let Some(uuid) = written.strip_prefix("UUID(\"").and_then(|rest| rest.strip_suffix("\")")) {
        return uuid.to_owned();
    }
    if let Some(rest) = written.strip_prefix("BinData(")
        && let Some((digits, body)) = rest.split_once(", \"")
        && !digits.is_empty()
        && digits.chars().all(|each| each.is_ascii_digit())
        && let Some(base64) = body.strip_suffix("\")")
    {
        return base64.to_owned();
    }
    written
}

fn wrapper_plain(value: &JsonObject, keep_dates: bool) -> Plain {
    let json = Json::Object(value.clone());
    match bson_type(&json) {
        BsonType::ObjectId => Plain::String(text_of_json(value.get("$oid"), "")),
        BsonType::Int | BsonType::Long | BsonType::Decimal => {
            number_or_text(&text_of_json(js_entries(value).first().map(|(_, inner)| *inner), ""))
        }
        BsonType::Double => {
            let number = number_of_json(value.get("$numberDouble"));
            if number.is_finite() {
                Plain::Number(number)
            } else {
                Plain::String(text_of_json(value.get("$numberDouble"), ""))
            }
        }
        BsonType::Date => {
            let iso = iso_of_date(&json)
                .unwrap_or_else(|| date_milliseconds(&json).unwrap_or_else(|| "undefined".to_owned()));
            if keep_dates { Plain::Date(iso) } else { Plain::String(iso) }
        }
        BsonType::BinData => Plain::String(binary_plain(value)),
        BsonType::Regex => Plain::String(formatted_value(&json, Layout::OneLine, None)),
        BsonType::Timestamp => {
            let inner = value.get("$timestamp");
            Plain::Object(vec![
                ("t".to_owned(), Plain::Number(number_of_json(object_field(inner, "t")))),
                ("i".to_owned(), Plain::Number(number_of_json(object_field(inner, "i")))),
            ])
        }
        BsonType::MinKey => Plain::String("MinKey".to_owned()),
        BsonType::MaxKey => Plain::String("MaxKey".to_owned()),
        BsonType::Undefined => Plain::Null,
        BsonType::Symbol => Plain::String(text_of_json(value.get("$symbol"), "")),
        BsonType::Javascript | BsonType::JavascriptWithScope => Plain::String(text_of_json(value.get("$code"), "")),
        BsonType::Array
        | BsonType::Bool
        | BsonType::DbPointer
        | BsonType::Null
        | BsonType::Object
        | BsonType::String => Plain::String(formatted_value(&json, Layout::OneLine, None)),
    }
}

/// A value as plain JSON: ids, UUIDs and dates as their text (dates as markers for YAML with `keep_dates`), an `Int64`
/// or a `Decimal128` as a number when one holds it exactly as written, a `Binary` as its base64, a regular expression
/// as `"/^a/i"`, `MinKey` and `MaxKey` as their names, undefined as null.
#[must_use]
pub fn plain_value(value: &Json, keep_dates: bool) -> Plain {
    if let Json::Array(items) = value {
        return Plain::Array(items.iter().map(|each| plain_value(each, keep_dates)).collect());
    }
    if let Some(object) = subdocument(Some(value)) {
        return Plain::Object(
            js_entries(object).into_iter().map(|(key, inner)| (key.clone(), plain_value(inner, keep_dates))).collect(),
        );
    }
    match value {
        Json::Null => Plain::Null,
        Json::Bool(flag) => Plain::Bool(*flag),
        Json::Number(number) => Plain::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::String(text) => Plain::String(text.clone()),
        Json::Array(_) => Plain::Array(Vec::new()),
        Json::Object(object) => wrapper_plain(object, keep_dates),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    /// The order of `copy.test.ts`, as canonical Extended JSON.
    pub(crate) fn order() -> Json {
        json!({
            "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" },
            "status": "paid",
            "total": { "$numberDouble": "42.5" },
            "createdAt": { "$date": { "$numberLong": "1710498600000" } },
            "tags": ["a", "b"],
        })
    }

    #[test]
    fn writes_the_extended_json_of_a_copy_plainly_where_it_reads_back() {
        assert_eq!(
            copied_extended_json(&order()),
            json!({
                "_id": { "$oid": "65f1c0de65f1c0de65f1c0de" }, "status": "paid", "total": 42.5,
                "createdAt": { "$date": "2024-03-15T10:30:00.000Z" }, "tags": ["a", "b"],
            })
        );
        let numbers = json!({
            "big": { "$numberLong": "9007199254740993" }, "a": { "$numberInt": "5" }, "b": { "$numberLong": "5" },
            "c": { "$numberDouble": "5.0" }, "d": { "$numberDouble": "5.5" },
        });
        assert_eq!(
            copied_extended_json(&numbers),
            json!({
                "big": { "$numberLong": "9007199254740993" }, "a": 5, "b": { "$numberLong": "5" },
                "c": { "$numberDouble": "5.0" }, "d": 5.5,
            })
        );
        let before = json!({ "$date": { "$numberLong": "-1" } });
        assert_eq!(copied_extended_json(&before), before);
    }

    #[test]
    fn writes_plain_json_ids_and_dates_as_texts_and_numbers_held_exactly_as_numbers() {
        assert_eq!(
            to_json(&plain_value(&order(), false)),
            json!({
                "_id": "65f1c0de65f1c0de65f1c0de", "status": "paid", "total": 42.5,
                "createdAt": "2024-03-15T10:30:00.000Z", "tags": ["a", "b"],
            })
        );
        let prices = json!({ "price": { "$numberDecimal": "12.50" }, "n": { "$numberDecimal": "12.5" },
            "big": { "$numberLong": "9007199254740993" } });
        assert_eq!(
            to_json(&plain_value(&prices, false)),
            json!({ "price": "12.50", "n": 12.5, "big": "9007199254740993" })
        );
        let others = json!({
            "uuid": { "$binary": { "base64": "ASNFZ4mrze8BI0VniavN7w==", "subType": "04" } },
            "bin": { "$binary": { "base64": "AQID", "subType": "00" } },
            "re": { "$regularExpression": { "pattern": "^a", "options": "i" } },
            "ts": { "$timestamp": { "t": 1, "i": 2 } }, "min": { "$minKey": 1 }, "undef": { "$undefined": true },
        });
        assert_eq!(
            to_json(&plain_value(&others, false)),
            json!({
                "uuid": "01234567-89ab-cdef-0123-456789abcdef", "bin": "AQID", "re": "/^a/i",
                "ts": { "t": 1, "i": 2 }, "min": "MinKey", "undef": null,
            })
        );
        assert_eq!(
            plain_value(&json!({ "$date": { "$numberLong": "0" } }), true),
            Plain::Date("1970-01-01T00:00:00.000Z".to_owned())
        );
    }
}
