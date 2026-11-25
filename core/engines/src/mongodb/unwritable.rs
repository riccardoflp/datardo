//! The two values the driver of the TypeScript engine could not write as they are: a BSON undefined, which it wrote
//! as a null, and a date beyond the range of a JavaScript `Date`. A write that carries one fails before anything is
//! sent, as it did, so that the features behave the same whatever engine runs them (R5.5); reading them keeps them.
//! Ported from `src/engines/mongodb/unwritable.ts`.

use crate::error::EngineError;
use datardo_shared::json::Json;

/// The methods that send documents or values to the server.
const WRITE_METHODS: [&str; 8] = [
    "insertOne",
    "insertMany",
    "updateOne",
    "updateMany",
    "replaceOne",
    "bulkWrite",
    "findOneAndUpdate",
    "findOneAndReplace",
];

/// The most milliseconds from 1970 a JavaScript Date holds, on either side.
const MOST_JAVASCRIPT_MILLISECONDS: i128 = 8_640_000_000_000_000;

fn is_far_date(object: &serde_json::Map<String, Json>) -> bool {
    let Some(Json::String(milliseconds)) = object.get("$date").and_then(|date| date.get("$numberLong")) else {
        return false;
    };
    let digits = milliseconds.strip_prefix('-').unwrap_or(milliseconds);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    // Digits beyond any 128-bit number are far too.
    milliseconds.parse::<i128>().map_or(true, |number| number.abs() > MOST_JAVASCRIPT_MILLISECONDS)
}

fn joined(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_owned() } else { format!("{path}.{name}") }
}

/// What the driver cannot write in a value, as `a BSON undefined at a.b`, or nothing.
fn unwritable_in(value: &Json, path: &str) -> Option<String> {
    match value {
        Json::Array(items) => {
            items.iter().enumerate().find_map(|(index, item)| unwritable_in(item, &joined(path, &index.to_string())))
        }
        Json::Object(object) => {
            if object.get("$undefined") == Some(&Json::Bool(true)) {
                return Some(format!("a BSON undefined at {path}"));
            }
            if is_far_date(object) {
                return Some(format!("a date beyond the range of JavaScript at {path}"));
            }
            object.iter().find_map(|(name, item)| unwritable_in(item, &joined(path, name)))
        }
        _ => None,
    }
}

/// Fails before a write that would change the type of a value it carries; anything else passes.
///
/// # Errors
/// When a write carries a BSON undefined or a date beyond the range of JavaScript, with where it is.
pub fn check_writable(method: &str, args: &[Json]) -> Result<(), EngineError> {
    if !WRITE_METHODS.contains(&method) {
        return Ok(());
    }
    match args.iter().find_map(|argument| unwritable_in(argument, "")) {
        Some(found) => Err(EngineError::new(format!(
            "Datardo cannot write {found}: the driver would change its type, so nothing was sent."
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    mod the_values_the_driver_cannot_write {
        use super::*;

        #[test]
        fn stops_a_write_of_a_bson_undefined_and_says_where_it_is() {
            let args = [json!({ "_id": 1 }), json!({ "_id": 1, "a": { "b": [1, { "$undefined": true }] } })];
            assert_eq!(
                check_writable("replaceOne", &args),
                Err(EngineError::new(
                    "Datardo cannot write a BSON undefined at a.b.1: the driver would change its type, so nothing \
                     was sent."
                ))
            );
        }

        #[test]
        fn stops_a_write_of_a_date_beyond_the_range_of_javascript_and_lets_the_dates_within_it_pass() {
            let far = json!({ "at": { "$date": { "$numberLong": "253402300800000000" } } });
            assert!(check_writable("insertOne", &[far]).is_err_and(|error| {
                error.message.starts_with("Datardo cannot write a date beyond the range of JavaScript at at")
            }));
            let within = json!({ "at": { "$date": { "$numberLong": "8640000000000000" } } });
            assert_eq!(check_writable("insertOne", &[within]), Ok(()));
        }

        #[test]
        fn never_stops_a_read() {
            assert_eq!(check_writable("find", &[json!({ "a": { "$undefined": true } })]), Ok(()));
        }
    }
}
