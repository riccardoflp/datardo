//! Values as they cross the bridge and as features hold them (architecture, "Values").
//!
//! A JSON value is [`serde_json::Value`], with the order of an object's keys kept, so that a MongoDB document keeps
//! the order of its fields. MongoDB values inside it are canonical Extended JSON.
//!
//! What JSON has no form for travels as a tagged object that the window's bridge turns back into its JavaScript form
//! (`src/ui/bridge/codec.ts`):
//!
//! - bytes (a `Uint8Array` in the window) as `{ "__datardo_bytes": "<base64>" }`, see [`Bytes`];
//! - a whole number beyond JavaScript's safe range (a `bigint`) as `{ "__datardo_bigint": "<digits>" }`, see
//!   [`BigInt`].

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// A JSON value.
pub type Json = serde_json::Value;

/// A JSON object, its keys in order.
pub type JsonObject = serde_json::Map<String, Json>;

/// The key of the tagged object that carries bytes.
pub const BYTES_TAG: &str = "__datardo_bytes";

/// The key of the tagged object that carries a `bigint`.
pub const BIGINT_TAG: &str = "__datardo_bigint";

/// Bytes: a Redis key or value, a command's argument. In the window, a `Uint8Array`.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    /// The bytes of a text, in UTF-8.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        Self(text.as_bytes().to_vec())
    }

    /// The bytes as a slice.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    /// The bytes as text when they are valid UTF-8.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    /// The bytes as JSON, in their tagged form.
    #[must_use]
    pub fn to_json(&self) -> Json {
        bytes_json(&self.0)
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.as_text() {
            Some(text) => write!(f, "b{text:?}"),
            None => write!(f, "Bytes({:?})", self.0),
        }
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl From<&[u8]> for Bytes {
    fn from(bytes: &[u8]) -> Self {
        Self(bytes.to_vec())
    }
}

impl From<&str> for Bytes {
    fn from(text: &str) -> Self {
        Self::from_text(text)
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(BYTES_TAG, &STANDARD.encode(&self.0))?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_map(TaggedVisitor { tag: BYTES_TAG })
            .and_then(|text| STANDARD.decode(text.as_bytes()).map(Bytes).map_err(de::Error::custom))
    }
}

/// A whole number that JavaScript holds as a `bigint`: a Redis integer of the console's typed replies.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct BigInt(pub i128);

impl Serialize for BigInt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(BIGINT_TAG, &self.0.to_string())?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for BigInt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_map(TaggedVisitor { tag: BIGINT_TAG })
            .and_then(|digits| digits.parse::<i128>().map(BigInt).map_err(de::Error::custom))
    }
}

/// Reads a tagged object of one entry, `{ "<tag>": "<text>" }`, and gives its text.
struct TaggedVisitor {
    tag: &'static str,
}

impl<'de> Visitor<'de> for TaggedVisitor {
    type Value = String;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "an object {{ \"{}\": text }}", self.tag)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<String, A::Error> {
        let mut text = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == self.tag {
                text = Some(map.next_value::<String>()?);
            } else {
                map.next_value::<de::IgnoredAny>()?;
            }
        }
        text.ok_or_else(|| de::Error::missing_field(self.tag))
    }
}

/// Bytes as JSON, in their tagged form.
#[must_use]
pub fn bytes_json(bytes: &[u8]) -> Json {
    let mut object = JsonObject::new();
    object.insert(BYTES_TAG.to_owned(), Json::String(STANDARD.encode(bytes)));
    Json::Object(object)
}

/// The bytes a JSON value carries in its tagged form, or `None` when it carries none.
#[must_use]
pub fn json_bytes(value: &Json) -> Option<Vec<u8>> {
    let object = value.as_object()?;
    if object.len() != 1 {
        return None;
    }
    STANDARD.decode(object.get(BYTES_TAG)?.as_str()?.as_bytes()).ok()
}

/// A JavaScript number as JSON: a whole number as an integer (`3`, not `3.0`), as `JSON.stringify` writes it, so that
/// values the core makes equal those the window made. `NaN` and the infinities become `null`, as in JavaScript.
#[must_use]
pub fn js_number(number: f64) -> Json {
    if number.is_finite() && number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
        #[allow(clippy::cast_possible_truncation)]
        return Json::from(number as i64);
    }
    serde_json::Number::from_f64(number).map_or(Json::Null, Json::Number)
}

/// Serializes an `f64` as [`js_number`] writes it; for `#[serde(serialize_with = "...")]`.
///
/// # Errors
/// The serializer's.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub fn serialize_js_number<S: Serializer>(number: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    js_number(*number).serialize(serializer)
}

/// Any serializable value as JSON. A value that cannot be JSON (a map whose keys are not text) becomes `null`, which
/// the types of the core never make.
pub fn to_json<T: Serialize + ?Sized>(value: &T) -> Json {
    serde_json::to_value(value).unwrap_or(Json::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_cross_as_a_tagged_object_and_come_back() {
        let bytes = Bytes(vec![0, 159, 146, 150]);
        let json = serde_json::to_value(&bytes).unwrap_or_default();
        assert_eq!(json, serde_json::json!({ "__datardo_bytes": "AJ+Slg==" }));
        assert_eq!(json_bytes(&json), Some(bytes.0.clone()));
        let back: Bytes = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, bytes);
    }

    #[test]
    fn a_bigint_crosses_as_its_digits() {
        let json = serde_json::to_value(BigInt(-9_007_199_254_740_993)).unwrap_or_default();
        assert_eq!(json, serde_json::json!({ "__datardo_bigint": "-9007199254740993" }));
        let back: BigInt = serde_json::from_value(json).unwrap_or_default();
        assert_eq!(back, BigInt(-9_007_199_254_740_993));
    }

    #[test]
    fn an_object_keeps_the_order_of_its_keys() {
        let text = r#"{"z":1,"a":2,"m":3}"#;
        let value: Json = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(value.to_string(), text);
    }
}
