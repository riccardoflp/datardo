//! Ported from `src/features/oplog/message.ts`
//! Feature: oplog.message. What is sent for one document changed: the message redis-oplog expects, on the
//! collection's channel, on its namespaces and on the document's dedicated channel.

use super::types::{OplogEvent, OplogSettings};
use crate::js_like::{is_whole_number_text, json_text, number_of_text};
use datardo_shared::json::{Json, js_number};
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// An `_id` as Meteor reads it: a string, a number, or an `ObjectId` as `{ $type: 'oid', $value }`.
#[derive(Clone, PartialEq, Debug)]
pub enum MeteorId {
    /// A string.
    Text(String),
    /// A finite number.
    Number(f64),
    /// An `ObjectId`, its 24 hexadecimal digits in lower case.
    Oid(String),
}

impl MeteorId {
    /// The id as JSON: `"a"`, `7`, `{ "$type": "oid", "$value": "…" }`.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Text(text) => Json::String(text.clone()),
            Self::Number(number) => js_number(*number),
            Self::Oid(value) => json!({ "$type": "oid", "$value": value }),
        }
    }
}

/// The channels of an event and its message.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OplogMessage {
    /// The channels, the prefix before each.
    pub channels: Vec<String>,
    /// The message, as JSON.
    pub message: String,
}

/// The largest whole number a double holds exactly: `Number.MAX_SAFE_INTEGER`.
const LARGEST: i128 = 9_007_199_254_740_991;

fn finite(value: f64) -> Option<MeteorId> {
    value.is_finite().then_some(MeteorId::Number(value))
}

fn is_object_id_text(value: &str, any_case: bool) -> bool {
    value.len() == 24
        && value.bytes().all(|byte| {
            byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || (any_case && (b'A'..=b'F').contains(&byte))
        })
}

fn typed_id(fields: &serde_json::Map<String, Json>) -> Option<MeteorId> {
    if fields.len() != 1 {
        return None;
    }
    let (key, value) = fields.iter().next()?;
    let value = value.as_str()?;
    match key.as_str() {
        "$oid" => is_object_id_text(value, true).then(|| MeteorId::Oid(value.to_ascii_lowercase())),
        "$numberInt" | "$numberDouble" => finite(number_of_text(value)),
        "$numberLong" => {
            if !is_whole_number_text(value, true) {
                return None;
            }
            let big = value.parse::<i128>().ok()?;
            #[allow(clippy::cast_precision_loss)]
            (-LARGEST..=LARGEST).contains(&big).then_some(MeteorId::Number(big as f64))
        }
        _ => None,
    }
}

/// The Meteor id of an `_id` given as canonical EJSON: a string, or a finite number, as it is; an `Int32` or a
/// `Double` as a number; a `Long` as a number when it is a safe integer; an `ObjectId` as `{ $type: 'oid', $value }`.
/// Any other `_id` has none.
#[must_use]
pub fn meteor_id(id: &Json) -> Option<MeteorId> {
    match id {
        Json::String(text) => Some(MeteorId::Text(text.clone())),
        Json::Number(number) => finite(number.as_f64().unwrap_or(f64::NAN)),
        Json::Object(fields) => typed_id(fields),
        _ => None,
    }
}

/// Meteor's `MongoID.idStringify`: the suffix of the document's dedicated channel.
#[must_use]
pub fn id_stringify(id: &MeteorId) -> String {
    match id {
        MeteorId::Oid(value) => value.clone(),
        MeteorId::Text(text) => {
            let marked = text.starts_with(['-', '~', '{']) || is_object_id_text(text, false);
            if !text.is_empty() && marked { format!("-{text}") } else { text.clone() }
        }
        MeteorId::Number(number) => format!("~{}", js_number_text(*number)),
    }
}

/// Feature: oplog.message. The channels, in order: the collection's, one per namespace, the document's; the prefix
/// before each. Nothing when the `_id` can't be a Meteor id.
#[must_use]
pub fn oplog_message(settings: &OplogSettings, collection: &str, event: &OplogEvent) -> Option<OplogMessage> {
    let id = meteor_id(event.id())?;
    let mut channels = vec![collection.to_owned()];
    channels.extend(settings.namespaces.iter().map(|namespace| format!("{namespace}::{collection}")));
    channels.push(format!("{collection}::{}", id_stringify(&id)));
    let message = match event {
        OplogEvent::Updated { fields, .. } => json!({ "e": "u", "d": { "_id": id.to_json() }, "f": fields }),
        other => json!({ "e": other.e(), "d": { "_id": id.to_json() } }),
    };
    Some(OplogMessage {
        channels: channels.into_iter().map(|channel| format!("{}{channel}", settings.prefix)).collect(),
        message: json_text(&message),
    })
}
