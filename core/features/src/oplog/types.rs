//! Ported from `src/features/oplog/types.ts`
//! What the cards of redis-oplog share: the options a MongoDB connection keeps about what it publishes, an event, the
//! linked connection of a connection, and the part of the app's state that remembers the last error of each, which is
//! in `datardo_shared::state::oplog`.

use crate::js_like::{json_text_of, number_of_text};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

pub use datardo_shared::state::oplog::{
    OplogState, OplogStateEvent, PublishFailure, initial_oplog_state, reduce_oplog,
};

/// The redis-oplog options of a MongoDB connection, as `SavedConnection.oplog` keeps them (Mongoster's names): the
/// **Channel prefix**, the **Namespaces** and the **Databases and collections**, one pattern each.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct OplogSettings {
    /// The **Channel prefix**.
    pub prefix: String,
    /// The **Namespaces**.
    pub namespaces: Vec<String>,
    /// The **Databases and collections**.
    pub scope: Vec<String>,
}

/// No prefix, no namespace, every database and collection.
#[must_use]
pub fn default_oplog_settings() -> OplogSettings {
    OplogSettings::default()
}

/// A list of names: an array of texts, or one text of several lines or separated by commas; trimmed, none empty.
fn names_of(value: Option<&Json>) -> Vec<String> {
    let items: Vec<&str> = match value {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_str).collect(),
        Some(Json::String(text)) => text.split(['\n', ',']).collect(),
        _ => Vec::new(),
    };
    items.into_iter().map(js_trim).filter(|each| !each.is_empty()).map(str::to_owned).collect()
}

/// The options of a connection from what it keeps; the defaults for what is missing.
#[must_use]
pub fn oplog_settings_of(value: Option<&Json>) -> OplogSettings {
    let fields = value.and_then(Json::as_object);
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    OplogSettings {
        prefix: field("prefix").and_then(Json::as_str).unwrap_or_default().to_owned(),
        namespaces: names_of(field("namespaces")),
        scope: names_of(field("scope")),
    }
}

/// The event of one document: inserted, removed, or updated in some fields. `id` is the `_id` as canonical EJSON.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "e")]
pub enum OplogEvent {
    /// `{ e: "i", id }`.
    #[serde(rename = "i")]
    Inserted {
        /// The `_id`.
        id: Json,
    },
    /// `{ e: "r", id }`.
    #[serde(rename = "r")]
    Removed {
        /// The `_id`.
        id: Json,
    },
    /// `{ e: "u", id, fields }`.
    #[serde(rename = "u")]
    Updated {
        /// The `_id`.
        id: Json,
        /// The fields updated.
        fields: Vec<String>,
    },
}

impl OplogEvent {
    /// The `_id` of the document.
    #[must_use]
    pub fn id(&self) -> &Json {
        match self {
            Self::Inserted { id } | Self::Removed { id } | Self::Updated { id, .. } => id,
        }
    }

    /// `i`, `r` or `u`.
    #[must_use]
    pub fn e(&self) -> &'static str {
        match self {
            Self::Inserted { .. } => "i",
            Self::Removed { .. } => "r",
            Self::Updated { .. } => "u",
        }
    }
}

/// Where the events of a MongoDB connection go: nowhere, a linked connection that was removed, or a Redis connection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Publishing {
    /// Nowhere.
    None,
    /// A linked connection that was removed.
    MissingLink,
    /// A Redis connection.
    Publishes {
        /// The linked connection.
        linked: Box<ConnectionView>,
        /// The options of the MongoDB connection.
        settings: OplogSettings,
    },
}

/// Where the writes through a MongoDB connection are published.
#[must_use]
pub fn publishing_of(state: &AppState, connection: &ConnectionId) -> Publishing {
    let Some(mongo) = saved_connection(&state.connections, connection) else {
        return Publishing::None;
    };
    let Some(publishes_to) = mongo.saved.publishes_to.as_ref().filter(|_| mongo.saved.engine == EngineName::Mongodb)
    else {
        return Publishing::None;
    };
    match saved_connection(&state.connections, publishes_to) {
        Some(linked) if linked.saved.engine == EngineName::Redis => Publishing::Publishes {
            linked: Box::new(linked.clone()),
            settings: oplog_settings_of(mongo.saved.oplog.as_ref()),
        },
        _ => Publishing::MissingLink,
    }
}

/// The publishing part of the app's state.
#[must_use]
pub fn oplog_of(state: &AppState) -> &OplogState {
    &state.oplog
}

/// A number of a reply as canonical or relaxed EJSON: `3`, `{ $numberInt: "3" }`, `{ $numberLong: "3" }`.
#[must_use]
pub fn number_of(value: Option<&Json>) -> Option<f64> {
    let value = value?;
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    let fields = value.as_object()?;
    let text = ["$numberInt", "$numberLong", "$numberDouble"]
        .iter()
        .find_map(|name| fields.get(*name).filter(|each| !each.is_null()))?;
    text.as_str().map(number_of_text)
}

/// The text that names a value whatever its type: to compare `_id`s and values with their type.
#[must_use]
pub fn same_value_key(value: Option<&Json>) -> String {
    json_text_of(value)
}
