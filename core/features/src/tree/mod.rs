//! Ported from `src/features/tree/index.ts`
//! The tree area (`src/features/tree`): the reads of the tree of a connection (its databases, collections, counts,
//! Redis databases and scans, and the refresh of them all), the colors of databases and collections, their exclusions
//! from searches, and what the tree island keeps. Derivations and views are not listed in [`features`].

pub mod color_of;
pub mod commands;
pub mod copy;
pub mod count;
pub mod cut;
pub mod exclude_from_searches;
pub mod excluded;
pub mod list_collections;
pub mod list_databases;
pub mod parts;
pub mod paste_plan;
pub mod redis_databases;
pub mod refresh;
pub mod scan_namespaces;
pub mod set_collection_color;
pub mod set_database_color;
pub mod text;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Read(list_databases::LIST_DATABASES),
        RunnableFeature::Read(list_collections::LIST_COLLECTIONS),
        RunnableFeature::Read(count::COUNT),
        RunnableFeature::Read(redis_databases::REDIS_DATABASES),
        RunnableFeature::Continuing(scan_namespaces::SCAN_NAMESPACES),
        RunnableFeature::Continuing(refresh::REFRESH),
        RunnableFeature::Operation(set_collection_color::FEATURE),
        RunnableFeature::Operation(set_database_color::FEATURE),
        RunnableFeature::Operation(exclude_from_searches::FEATURE),
        RunnableFeature::Operation(copy::FEATURE),
        RunnableFeature::Operation(cut::FEATURE),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    use datardo_shared::connection::{ConnectionView, SavedConnection, SecretsSaved};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::engine_request::RedisReply;
    use datardo_shared::feature::{Context, Platform, Reply, StartedBy};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::json::{Bytes, Json, bytes_json};
    use datardo_shared::state::AppState;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    fn merged(mut base: Json, overrides: Json) -> Json {
        if let (Some(fields), Json::Object(more)) = (base.as_object_mut(), overrides) {
            fields.extend(more);
        }
        base
    }

    /// A connection from its JSON; a JSON that is not one gives a connection no test names, which fails the test.
    fn view(value: Json) -> ConnectionView {
        let unnamed = ConnectionView {
            saved: SavedConnection {
                id: "c-not-a-connection".into(),
                name: String::new(),
                engine: EngineName::Mongodb,
                hosts: String::new(),
                folder: None,
                color: None,
                database_colors: None,
                collection_colors: None,
                excluded: None,
                exclusions: None,
                read_only: false,
                keeps_undo: false,
                tls: None,
                ssh: None,
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: None,
            secrets: SecretsSaved::default(),
        };
        serde_json::from_value(value).unwrap_or(unnamed)
    }

    /// A saved MongoDB connection named Local, with its password saved, changed by `overrides`.
    pub(crate) fn mongo_connection(overrides: Json) -> ConnectionView {
        view(merged(
            json!({
                "id": "c-local", "name": "Local", "engine": "mongodb", "hosts": "db1:27017", "readOnly": false,
                "keepsUndo": true, "address": "mongodb://ada@db1:27017/app",
                "secrets": { "connectionString": true, "password": true, "secretOptions": [], "keyPassword": false,
                             "sshPassword": false, "passphrase": false },
            }),
            overrides,
        ))
    }

    /// A saved Redis connection named Cache local, changed by `overrides`.
    pub(crate) fn redis_connection(overrides: Json) -> ConnectionView {
        view(merged(
            json!({
                "id": "c-cache", "name": "Cache local", "engine": "redis", "hosts": "cache:6379", "readOnly": false,
                "keepsUndo": true, "address": "redis://cache",
                "secrets": { "connectionString": true, "password": false, "secretOptions": [], "keyPassword": false,
                             "sshPassword": false, "passphrase": false },
            }),
            overrides,
        ))
    }

    /// The app's state with the connections, the first one current and in `state` (`connected` in the tests).
    pub(crate) fn state_of(connections: &[ConnectionView], state: &str) -> AppState {
        let mut app = AppState::default();
        app.connections.loaded = true;
        app.connections.saved = connections.to_vec();
        if let Some(current) = connections.first() {
            let live = json!({ current.saved.id.as_str(): { "state": state } });
            app.connections.live = serde_json::from_value(live).unwrap_or_default();
            app.nav.current = Some(current.saved.id.clone());
        }
        app
    }

    /// The state of the tests: Local, current and connected.
    pub(crate) fn default_state() -> AppState {
        state_of(&[mongo_connection(json!({}))], "connected")
    }

    /// A context of a feature on the state.
    pub(crate) fn context_of(feature: &str, state: AppState) -> Context {
        Context {
            feature: FeatureId::from(feature),
            now: 10_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// A recorded reply of JSON: canonical Extended JSON for MongoDB, given as a reply of MongoDB.
    pub(crate) fn recorded(text: &str) -> Reply {
        Reply::Mongo(serde_json::from_str(text).unwrap_or(Json::Null))
    }

    fn redis_of(value: &Json) -> RedisReply {
        if let Some(items) = value.as_array() {
            return RedisReply::Array(items.iter().map(redis_of).collect());
        }
        if let Some(text) = value.get("$bytes").and_then(Json::as_str) {
            return serde_json::from_value(json!({ "__datardo_bytes": text })).unwrap_or(RedisReply::Null);
        }
        if let Some(entries) = value.get("$map").and_then(Json::as_array) {
            let entries = entries
                .iter()
                .map(|pair| {
                    let at = |index: usize| pair.get(index).map_or(RedisReply::Null, redis_of);
                    (at(0), at(1))
                })
                .collect();
            return RedisReply::Map { kind: datardo_shared::engine_request::MapTag::Map, entries };
        }
        serde_json::from_value(value.clone()).unwrap_or(RedisReply::Null)
    }

    /// A recorded reply of Redis written as JSON (`$bytes`, `$map`), as the engine gives it back.
    pub(crate) fn recorded_redis(text: &str) -> Reply {
        Reply::Redis(redis_of(&serde_json::from_str(text).unwrap_or(Json::Null)))
    }

    /// A recorded text reply of Redis, as its bytes.
    pub(crate) fn recorded_bytes(bytes: &[u8]) -> Reply {
        Reply::Redis(RedisReply::Bytes(Bytes(bytes.to_vec())))
    }

    /// A reply of Redis of text, as bytes.
    pub(crate) fn redis_text(text: &str) -> Reply {
        recorded_bytes(text.as_bytes())
    }

    /// Text as bytes.
    pub(crate) fn bytes(names: &[&str]) -> Vec<Bytes> {
        names.iter().map(|name| Bytes::from_text(name)).collect()
    }

    /// Text as bytes in their JSON form.
    pub(crate) fn bytes_value(name: &str) -> Json {
        bytes_json(name.as_bytes())
    }

    /// The app's state with the connection, current and connected, and a tab of it showing `shows` active.
    pub(crate) fn state_with_tab(
        connection: &ConnectionView,
        shows: Option<datardo_shared::state::tabs::TabShows>,
    ) -> AppState {
        let mut state = state_of(std::slice::from_ref(connection), "connected");
        if let Some(shows) = shows {
            let id = datardo_shared::ids::TabId::from("t-1");
            state.tabs.tabs = vec![datardo_shared::state::tabs::Tab {
                id: id.clone(),
                shows,
                section: None,
                memory: None,
                last_active: 0.0,
                loaded: true,
                unsaved: None,
                draft: None,
            }];
            state.tabs.active = Some(id);
        }
        state
    }

    /// The failure a request gave, as the runner gives it to `parse`.
    pub(crate) fn failed(message: &str) -> Reply {
        Reply::Failed { message: message.to_owned(), code: None }
    }
}
