//! `connections.json`: the saved connections, with nothing secret (data.md; connection.secrets). A field Datardo does
//! not know is kept and written back, on each connection and at the top of the file. The color is a preset's name or a
//! custom `#rrggbb`, and `databaseColors` and `collectionColors` keep only their valid entries (`tree.color-of`): all
//! three are optional fields of version 1, absent when empty, so a file of an earlier Datardo reads as nothing colored.
//! So are `excluded` and `exclusions` (`tree.excluded`): a file without them reads as nothing excluded from searches.
//!
//! Ported from `src/storage/connections.ts`.

use crate::js;
use crate::store::{StoredFile, Unreadable};
use datardo_shared::color::{ColorMapKeys, color_map_of, color_of_value};
use datardo_shared::connection::{SavedConnection, SshAuthentication, SshSettings, TlsSettings};
use datardo_shared::engine_request::EngineName;
use datardo_shared::exclusion::{exclusion_fields, exclusions_of};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use std::collections::{BTreeMap, BTreeSet};

/// What `connections.json` holds: the connections, and what Datardo does not know in it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ConnectionsFile {
    /// The connections, in order.
    pub connections: Vec<SavedConnection>,
    /// The fields of each connection that this version does not know, by id.
    pub unknown: BTreeMap<ConnectionId, JsonObject>,
    /// The fields at the top of the file that this version does not know.
    pub rest: JsonObject,
}

/// The fields of a connection, in the order TypeScript reads them and so writes them back.
const KNOWN_FIELDS: [&str; 17] = [
    "id",
    "name",
    "engine",
    "hosts",
    "readOnly",
    "keepsUndo",
    "folder",
    "color",
    "databaseColors",
    "collectionColors",
    "excluded",
    "exclusions",
    "tls",
    "ssh",
    "queriesFolder",
    "publishesTo",
    "oplog",
];

fn required<'a>(object: &'a JsonObject, field: &str) -> Result<&'a str, Unreadable> {
    js::text(object, field).ok_or_else(|| Unreadable(format!("A connection has no {field}.")))
}

fn optional_text(object: &JsonObject, field: &str) -> Option<String> {
    js::text(object, field).map(str::to_owned)
}

fn tls_of(value: Option<&Json>) -> Option<TlsSettings> {
    let object = js::as_object(value)?;
    Some(TlsSettings {
        ca_file: optional_text(object, "caFile"),
        certificate_key_file: optional_text(object, "certificateKeyFile"),
        allow_invalid_certificates: js::flag(object, "allowInvalidCertificates"),
        allow_invalid_hostnames: js::flag(object, "allowInvalidHostnames"),
    })
}

fn ssh_of(value: Option<&Json>) -> Result<Option<SshSettings>, Unreadable> {
    let Some(object) = js::as_object(value) else {
        return Ok(None);
    };
    let authentication = match js::text(object, "authentication") {
        Some("private-key") => SshAuthentication::PrivateKey,
        Some("agent") => SshAuthentication::Agent,
        _ => SshAuthentication::Password,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let port = js::number(object, "port").map_or(22, |port| port as u32);
    Ok(Some(SshSettings {
        host: required(object, "host")?.to_owned(),
        port,
        username: required(object, "username")?.to_owned(),
        authentication,
        private_key_file: optional_text(object, "privateKeyFile"),
    }))
}

/// One connection of the file.
///
/// # Errors
/// When it has no id, name or engine.
pub fn connection_of(object: &JsonObject) -> Result<SavedConnection, Unreadable> {
    let engine = match required(object, "engine")? {
        "mongodb" => EngineName::Mongodb,
        "redis" => EngineName::Redis,
        other => return Err(Unreadable(format!("A connection has the engine {other}."))),
    };
    let null = Json::Null;
    let field = |name: &str| object.get(name).unwrap_or(&null);
    let exclusions = exclusions_of(field("exclusions"));
    let exclusion =
        exclusion_fields(Some(object.get("excluded") == Some(&Json::Bool(true))), exclusions.as_deref(), engine);
    Ok(SavedConnection {
        id: ConnectionId::from(required(object, "id")?),
        name: required(object, "name")?.to_owned(),
        engine,
        hosts: js::text(object, "hosts").unwrap_or_default().to_owned(),
        read_only: js::flag(object, "readOnly").unwrap_or(false),
        keeps_undo: js::flag(object, "keepsUndo").unwrap_or(true),
        folder: optional_text(object, "folder"),
        color: color_of_value(field("color")),
        database_colors: color_map_of(field("databaseColors"), ColorMapKeys::Databases),
        collection_colors: color_map_of(field("collectionColors"), ColorMapKeys::Collections),
        excluded: exclusion.excluded,
        exclusions: exclusion.exclusions,
        tls: tls_of(object.get("tls")),
        ssh: ssh_of(object.get("ssh"))?,
        queries_folder: optional_text(object, "queriesFolder"),
        publishes_to: js::text(object, "publishesTo").map(ConnectionId::from),
        oplog: object.get("oplog").cloned(),
    })
}

/// A connection as the file writes it, with the fields this version did not know before its own.
#[must_use]
pub fn connection_json(connection: &SavedConnection, unknown: &JsonObject) -> JsonObject {
    let written = js::object_of(connection);
    let ordered: JsonObject = KNOWN_FIELDS
        .iter()
        .filter_map(|field| written.get(*field).map(|value| ((*field).to_owned(), value.clone())))
        .collect();
    js::spread(unknown, &ordered)
}

fn read_connections(object: &JsonObject) -> Result<ConnectionsFile, Unreadable> {
    let list = match object.get("connections") {
        None => &Vec::new(),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(Unreadable::new("connections is not a list.")),
    };
    let mut file =
        ConnectionsFile { rest: js::without(object, &["connections", "version"]), ..ConnectionsFile::default() };
    for each in list.iter().filter_map(Json::as_object) {
        let connection = connection_of(each)?;
        file.unknown.insert(connection.id.clone(), js::without(each, &KNOWN_FIELDS));
        file.connections.push(connection);
    }
    Ok(file)
}

/// The kind of file `connections.json` is.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConnectionsFileKind;

impl StoredFile for ConnectionsFileKind {
    type Value = ConnectionsFile;

    fn path(&self) -> String {
        "connections.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The connections"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> ConnectionsFile {
        ConnectionsFile::default()
    }

    fn read(&self, object: &JsonObject) -> Result<ConnectionsFile, Unreadable> {
        read_connections(object)
    }

    fn write(&self, value: &ConnectionsFile) -> JsonObject {
        let empty = JsonObject::new();
        let connections = value
            .connections
            .iter()
            .map(|each| Json::Object(connection_json(each, value.unknown.get(&each.id).unwrap_or(&empty))))
            .collect();
        let mut object = value.rest.clone();
        object.insert("connections".to_owned(), Json::Array(connections));
        object
    }
}

/// The file with the connections changed, keeping what this version does not know of those that stay.
#[must_use]
pub fn with_connections(file: &ConnectionsFile, connections: Vec<SavedConnection>) -> ConnectionsFile {
    let ids: BTreeSet<&ConnectionId> = connections.iter().map(|each| &each.id).collect();
    let unknown = file.unknown.iter().filter(|(id, _)| ids.contains(id)).map(|(k, v)| (k.clone(), v.clone())).collect();
    ConnectionsFile { connections, unknown, rest: file.rest.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testing::*;
    use crate::store::{Found, Store};
    use datardo_shared::color::{ConnectionColor, OwnColor, color_of_text, own_color_of_text};
    use datardo_shared::exclusion::True;
    use serde_json::json;

    fn local() -> SavedConnection {
        SavedConnection {
            id: ConnectionId::from("c-1"),
            name: "Local".to_owned(),
            engine: EngineName::Mongodb,
            hosts: "db1:27017".to_owned(),
            folder: None,
            color: color_of_text("blue"),
            database_colors: None,
            collection_colors: None,
            excluded: None,
            exclusions: None,
            read_only: true,
            keeps_undo: true,
            tls: Some(TlsSettings {
                ca_file: Some("ca.pem".to_owned()),
                certificate_key_file: None,
                allow_invalid_certificates: None,
                allow_invalid_hostnames: Some(true),
            }),
            ssh: Some(SshSettings {
                host: "bastion".to_owned(),
                port: 22,
                username: "ada".to_owned(),
                authentication: SshAuthentication::PrivateKey,
                private_key_file: Some("id_ed25519".to_owned()),
            }),
            queries_folder: None,
            publishes_to: Some(ConnectionId::from("c-2")),
            oplog: Some(json!({ "channelPrefix": "app" })),
        }
    }

    fn color(text: &str) -> Option<ConnectionColor> {
        color_of_text(text)
    }

    fn own(text: &str) -> OwnColor {
        own_color_of_text(text).unwrap()
    }

    fn colors(entries: &[(&str, &str)]) -> Option<datardo_shared::color::ColorMap> {
        Some(entries.iter().map(|(key, value)| ((*key).to_owned(), own(value))).collect())
    }

    fn path(folder: &tempfile::TempDir) -> std::path::PathBuf {
        folder.path().join("connections.json")
    }

    mod the_connections_file {
        use super::*;

        #[test]
        fn writes_the_connections_at_version_1_and_reads_them_back() {
            let folder = folder();
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            store.load().unwrap();
            store.set(with_connections(store.get(), vec![local()]));
            store.flush().unwrap();
            let object = json(&path(&folder));
            assert_eq!(object.as_object().unwrap().keys().next().map(String::as_str), Some("version"));
            let mut again = Store::new(folder.path(), ConnectionsFileKind);
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(again.get().connections, [local()]);
        }

        #[test]
        fn keeps_the_fields_it_does_not_know_on_a_connection_and_at_the_top() {
            let folder = folder();
            put(
                &path(&folder),
                json!({
                    "version": 1,
                    "later": { "a": 1 },
                    "connections": [{ "id": "c-1", "name": "Local", "engine": "redis", "hosts": "cache:6379", "future": true }]
                })
                .to_string(),
            );
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            store.load().unwrap();
            let connection = &store.get().connections[0];
            assert_eq!(
                (connection.id.as_str(), connection.engine, connection.read_only, connection.keeps_undo),
                ("c-1", EngineName::Redis, false, true)
            );
            let renamed = store
                .get()
                .connections
                .iter()
                .map(|each| SavedConnection { name: "Cache".to_owned(), ..each.clone() })
                .collect();
            store.set(with_connections(store.get(), renamed));
            store.flush().unwrap();
            assert_eq!(
                json(&path(&folder)),
                json!({
                    "version": 1,
                    "later": { "a": 1 },
                    "connections": [{
                        "future": true, "id": "c-1", "name": "Cache", "engine": "redis", "hosts": "cache:6379",
                        "readOnly": false, "keepsUndo": true
                    }]
                })
            );
            assert_eq!(
                read(&path(&folder)),
                "{\n  \"version\": 1,\n  \"later\": {\n    \"a\": 1\n  },\n  \"connections\": [\n    {\n      \"future\": true,\n      \"id\": \"c-1\",\n      \"name\": \"Cache\",\n      \"engine\": \"redis\",\n      \"hosts\": \"cache:6379\",\n      \"readOnly\": false,\n      \"keepsUndo\": true\n    }\n  ]\n}\n"
            );
        }

        #[test]
        fn a_connection_with_no_id_or_no_engine_sets_the_file_aside() {
            let folder = folder();
            put(&path(&folder), json!({ "version": 1, "connections": [{ "name": "x" }] }).to_string());
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            assert!(matches!(store.load().unwrap(), Found::Damaged { .. }));
            assert!(store.get().connections.is_empty());
        }

        #[test]
        fn holds_nothing_secret_no_field_of_a_connection_is_a_password() {
            let kind = ConnectionsFileKind;
            let written =
                Json::Object(kind.write(&with_connections(&kind.empty(), vec![local()]))).to_string().to_lowercase();
            for word in ["password", "passphrase", "connectionstring"] {
                assert!(!written.contains(word), "{word}");
            }
        }

        #[test]
        fn reads_the_colors_of_the_connections_databases_and_collections_recorded_at_version_1_and_writes_them_back() {
            let recorded = fixture("stored/connections/v1/connections.json");
            let folder = folder();
            put(&path(&folder), read(&recorded));
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            assert_eq!(store.load().unwrap(), Found::Current);
            let [local, cache, plain] = store.get().connections.as_slice() else { panic!("three connections") };
            assert_eq!(local.color, color("#1e90ff"));
            assert_eq!(local.database_colors, colors(&[("shop", "teal"), ("archive", "none")]));
            assert_eq!(
                local.collection_colors,
                colors(&[("shop.orders", "none"), ("shop.logs", "#12abef"), ("media.fs.files", "pink")])
            );
            assert_eq!(cache.color, color("gray"));
            assert_eq!(cache.database_colors, colors(&[("3", "green")]));
            assert_eq!(
                local.exclusions,
                Some(vec!["archive".to_owned(), "media.fs.files".to_owned(), "shop.logs".to_owned()])
            );
            assert_eq!(local.excluded, None);
            assert_eq!(cache.excluded, Some(True));
            assert_eq!((&plain.excluded, &plain.exclusions), (&None, &None));
            assert_eq!((&plain.database_colors, &plain.collection_colors), (&None, &None));
            store.set(with_connections(store.get(), store.get().connections.clone()));
            store.flush().unwrap();
            assert_eq!(json(&path(&folder)), json(&recorded));
        }

        #[test]
        fn keeps_only_the_colors_it_can_read_a_valid_color_none_and_a_key_of_the_right_form() {
            let folder = folder();
            let connection = json!({
                "id": "c-1", "name": "Local", "engine": "mongodb", "hosts": "db1", "color": "chartreuse",
                "databaseColors": { "a.b": "red", "shop": "lime" },
                "collectionColors": { "orders": "red", "shop.orders": "#ABC" }
            });
            put(&path(&folder), json!({ "version": 1, "connections": [connection] }).to_string());
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            store.load().unwrap();
            let read = &store.get().connections[0];
            assert_eq!(read.color, None);
            assert_eq!(read.database_colors, None);
            assert_eq!(read.collection_colors, colors(&[("shop.orders", "#aabbcc")]));
        }
    }

    mod connection_secrets {
        use super::*;

        #[test]
        fn keeps_whether_a_connection_is_excluded_from_searches_and_which_of_its_databases_and_collections_are() {
            let folder = folder();
            let excluded = SavedConnection {
                excluded: Some(True),
                exclusions: Some(vec!["archive".to_owned(), "shop.logs".to_owned()]),
                ..local()
            };
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            store.load().unwrap();
            store.set(with_connections(store.get(), vec![excluded]));
            store.flush().unwrap();
            let mut again = Store::new(folder.path(), ConnectionsFileKind);
            again.load().unwrap();
            let read = &again.get().connections[0];
            assert_eq!(read.excluded, Some(True));
            assert_eq!(read.exclusions, Some(vec!["archive".to_owned(), "shop.logs".to_owned()]));
        }

        #[test]
        fn reads_only_true_for_excluded_and_only_the_keys_of_databases_and_collections_sorted_for_exclusions() {
            let folder = folder();
            let connection = json!({
                "id": "c-1", "name": "Local", "engine": "mongodb", "hosts": "db1", "excluded": "yes",
                "exclusions": ["shop.logs", 3, "shop.logs", ".x", "archive"]
            });
            put(&path(&folder), json!({ "version": 1, "connections": [connection] }).to_string());
            let mut store = Store::new(folder.path(), ConnectionsFileKind);
            store.load().unwrap();
            let read = &store.get().connections[0];
            assert_eq!(read.excluded, None);
            assert_eq!(read.exclusions, Some(vec!["archive".to_owned(), "shop.logs".to_owned()]));
        }
    }
}
