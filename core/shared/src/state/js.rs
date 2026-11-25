//! How the parts of the state cross the bridge as the JSON TypeScript writes: a number as `JSON.stringify` writes it,
//! a JSON value that may be `null` and is still there, and a field that may be `null` to remove what it sets.

use crate::json::{Json, js_number};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Serializes an optional JavaScript number as [`js_number`] writes it; for `#[serde(serialize_with = "...")]` with
/// `skip_serializing_if = "Option::is_none"`.
#[allow(clippy::ref_option)]
pub(crate) fn opt_number<S: Serializer>(number: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match number {
        Some(number) => js_number(*number).serialize(serializer),
        None => serializer.serialize_none(),
    }
}

/// Reads an optional JSON value that is there, `null` included: `{ "result": null }` holds `Some(Json::Null)`, as
/// TypeScript holds `null`, which is not `undefined`. With `#[serde(default)]`, a field left out is `None`.
pub(crate) fn present_json<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Json>, D::Error> {
    Json::deserialize(deserializer).map(Some)
}

/// Reads a field that may be `null`: left out is `None` (with `#[serde(default)]`), `null` is `Some(None)`.
pub(crate) fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// A JavaScript number held in a collection: written as [`js_number`] writes it (`3`, not `3.0`).
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug, Default, Deserialize)]
#[serde(transparent)]
pub struct JsNumber(pub f64);

impl Serialize for JsNumber {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        js_number(self.0).serialize(serializer)
    }
}

impl From<f64> for JsNumber {
    fn from(number: f64) -> Self {
        Self(number)
    }
}
