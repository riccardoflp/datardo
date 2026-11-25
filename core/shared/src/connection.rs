//! A saved connection, as the parts of Datardo share it: what `connections.json` keeps, what the app's state shows, what
//! the connection form sends, and what the server says it is. Nothing here holds a secret except what the form sends
//! to the core (a typed password goes from the window to the core, never back: R14.3). Ported from
//! `src/shared/connection.ts`.

use crate::color::ColorMap;
pub use crate::color::ConnectionColor;
use crate::engine_request::EngineName;
use crate::exclusion::{Exclusions, True};
use crate::ids::ConnectionId;
use crate::json::Json;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The TLS settings of a connection that are not secret: the files and the two exceptions (connection.secrets).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TlsSettings {
    /// The file of the certificate authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    /// The file of the client's certificate and key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate_key_file: Option<String>,
    /// Whether an invalid certificate is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_invalid_certificates: Option<bool>,
    /// Whether a host name that does not match the certificate is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_invalid_hostnames: Option<bool>,
}

/// How the SSH tunnel authenticates.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum SshAuthentication {
    Password,
    PrivateKey,
    Agent,
}

/// The SSH tunnel of a connection, without its password or passphrase.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshSettings {
    /// The SSH server.
    pub host: String,
    /// Its port.
    pub port: u32,
    /// The user on the SSH server.
    pub username: String,
    /// How the tunnel authenticates.
    pub authentication: SshAuthentication,
    /// The file of the private key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_file: Option<String>,
}

/// A saved connection as `connections.json` keeps it: nothing secret (data.md; connection.secrets).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Its engine.
    pub engine: EngineName,
    /// The hosts as shown, without credentials: `db1:27017,db2:27017`, `cache:6379`.
    pub hosts: String,
    /// The folder it is shown in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// The own colors of its databases, a MongoDB database by its name, a Redis one by its number (`tree.color-of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_colors: Option<ColorMap>,
    /// The own colors of its collections, views and buckets, by `<database>.<collection>`; MongoDB only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_colors: Option<ColorMap>,
    /// Whether the whole connection is excluded from searches (`tree.excluded`); absent when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<True>,
    /// Its databases and collections excluded from searches, by their keys; MongoDB only (`tree.excluded`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<Exclusions>,
    /// Whether it is read-only.
    pub read_only: bool,
    /// Whether the undo history is kept for writes through it (`undo.record`).
    pub keeps_undo: bool,
    /// Its TLS settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<TlsSettings>,
    /// Its SSH tunnel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<SshSettings>,
    /// The folder of its saved queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queries_folder: Option<String>,
    /// The linked connection, for redis-oplog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publishes_to: Option<ConnectionId>,
    /// What `oplog.publish` keeps about what is published, kept even while no connection is linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oplog: Option<Json>,
}

/// Which secrets of a connection are saved, never their values: what the form and the plans may know (R14.3). Its
/// default is no secret saved.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretsSaved {
    /// The connection string.
    pub connection_string: bool,
    /// The password of the connection string.
    pub password: bool,
    /// The secret options of the connection string that have a saved value: `proxyPassword`, `AWS_SESSION_TOKEN`.
    pub secret_options: Vec<String>,
    /// The password of the client's key.
    pub key_password: bool,
    /// The password of the SSH tunnel.
    pub ssh_password: bool,
    /// The passphrase of the SSH key.
    pub passphrase: bool,
}

/// No secret saved.
#[must_use]
pub fn no_secrets_saved() -> SecretsSaved {
    SecretsSaved::default()
}

/// A saved connection as the app's state shows it: its settings, its address without secrets, which secrets it has.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    /// Its settings.
    #[serde(flatten)]
    pub saved: SavedConnection,
    /// The connection string without its secrets, as the form shows it; unknown while its secret cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Which secrets it has.
    pub secrets: SecretsSaved,
}

/// The state of a connection (connection.state).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ConnectionStateName {
    NotConnected,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

/// The topology of a MongoDB deployment.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum MongoTopology {
    /// One server.
    Standalone,
    /// A replica set.
    ReplicaSet {
        /// Its name.
        name: String,
    },
    /// A sharded cluster.
    Sharded,
}

/// The role of a host of a MongoDB deployment.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum MongoHostRole {
    Primary,
    Secondary,
    Arbiter,
    Mongos,
    Standalone,
}

/// A host of a MongoDB deployment and its role.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MongoHost {
    /// `<host>:<port>`.
    pub host: String,
    /// Its role.
    pub role: MongoHostRole,
}

/// What a MongoDB server is (connection.server-info). In JSON, with `"engine": "mongodb"` (see [`ServerInfo`]).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MongoServerInfo {
    /// Its version.
    pub version: String,
    /// Its topology.
    pub topology: MongoTopology,
    /// Its hosts.
    pub hosts: Vec<MongoHost>,
}

/// The replication role of a Redis server.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum RedisRole {
    /// A master.
    Master,
    /// A replica of a master.
    Replica {
        /// The master's host.
        master_host: String,
        /// The master's port, as the server writes it.
        master_port: String,
    },
}

/// **Redis** or **Valkey**, as the server is shown.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum RedisProduct {
    Redis,
    Valkey,
}

/// The memory of a Redis server, in bytes.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RedisMemory {
    /// `used_memory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    /// `used_memory_peak`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak: Option<u64>,
    /// `maxmemory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// `maxmemory_policy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<String>,
}

/// The clients of a Redis server.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct RedisClients {
    /// `connected_clients`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<u64>,
    /// `blocked_clients`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<u64>,
    /// `maxclients`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// What a Redis server is (connection.server-info); the numbers of the Overview page when they were read. In JSON,
/// with `"engine": "redis"` (see [`ServerInfo`]).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisServerInfo {
    /// **Redis** or **Valkey**, as the server is shown.
    pub product: RedisProduct,
    /// The version as shown: `valkey_version` for Valkey, `redis_version` otherwise.
    pub version: String,
    /// `redis_version`, which decides what is accepted.
    pub redis_version: String,
    /// `redis_mode`: `standalone`, `cluster`, `sentinel`; absent when the server does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Its replication role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RedisRole>,
    /// How long it has run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_seconds: Option<u64>,
    /// Its memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<RedisMemory>,
    /// Its clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clients: Option<RedisClients>,
}

/// What a server is. In JSON, the field `engine` says which.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "engine", rename_all = "lowercase")]
pub enum ServerInfo {
    /// A MongoDB server.
    Mongodb(MongoServerInfo),
    /// A Redis server.
    Redis(RedisServerInfo),
}

/// The fields of the connection form that can be marked by a refusal (connection.read-form).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum FormField {
    ConnectionString,
    Password,
    Host,
    Port,
    Database,
    CaFile,
    CertificateKeyFile,
    SshHost,
    SshPort,
    SshUsername,
    SshPrivateKey,
    QueriesFolder,
    LinkedConnection,
}

/// How a Redis connection is given in the form: **Fields** or **Connection string**.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum RedisMode {
    Fields,
    ConnectionString,
}

/// The TLS part of the connection form.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormTls {
    /// Whether TLS is on.
    pub on: bool,
    /// The file of the certificate authority.
    pub ca_file: String,
    /// The file of the client's certificate and key.
    pub certificate_key_file: String,
    /// The password of the client's key.
    pub key_password: String,
    /// Whether an invalid certificate is accepted.
    pub allow_invalid_certificates: bool,
    /// Whether a host name that does not match the certificate is accepted.
    pub allow_invalid_hostnames: bool,
}

/// The SSH part of the connection form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormSsh {
    /// Whether the tunnel is on.
    pub on: bool,
    /// The SSH server.
    pub host: String,
    /// Its port, as typed.
    pub port: String,
    /// The user on the SSH server.
    pub username: String,
    /// How the tunnel authenticates.
    pub authentication: SshAuthentication,
    /// The password.
    pub password: String,
    /// The file of the private key.
    pub private_key_file: String,
    /// The passphrase of the key.
    pub passphrase: String,
}

/// The redis-oplog part of the connection form.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormOplog {
    /// Whether a connection is linked.
    pub on: bool,
    /// The linked connection.
    pub connection: String,
    /// What `oplog.publish` keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Json>,
}

/// What the connection form says, as the window sends it to the core (connection.form).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionForm {
    /// The engine.
    pub engine: EngineName,
    /// The name.
    pub name: String,
    /// MongoDB: the connection string. Redis: the one of **Connection string**.
    pub connection_string: String,
    /// The password.
    pub password: String,
    /// Redis: **Fields** or **Connection string**.
    pub redis_mode: RedisMode,
    /// The host.
    pub host: String,
    /// The port, as typed.
    pub port: String,
    /// The user.
    pub username: String,
    /// The database.
    pub database: String,
    /// The folder.
    pub folder: String,
    /// The color; `""` in JSON when there is none.
    #[serde(with = "empty_or_color")]
    pub color: Option<ConnectionColor>,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The folder of its saved queries.
    pub queries_folder: String,
    /// TLS.
    pub tls: FormTls,
    /// The SSH tunnel.
    pub ssh: FormSsh,
    /// redis-oplog.
    pub oplog: FormOplog,
}

/// A color or `""`, as the form holds its color.
mod empty_or_color {
    use super::ConnectionColor;
    use serde::de::{self, Deserializer};
    use serde::{Deserialize, Serializer};

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(color: &Option<ConnectionColor>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(color.as_ref().map_or("", ConnectionColor::as_str))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<ConnectionColor>, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.is_empty() {
            return Ok(None);
        }
        ConnectionColor::from_kept(&text).map(Some).ok_or_else(|| de::Error::custom(format!("not a color: {text:?}")))
    }
}

/// What happens to one secret when the form is saved: kept as saved, replaced, or dropped.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SecretChange {
    /// Kept as saved.
    Keep,
    /// Replaced.
    Replace {
        /// The new value.
        value: String,
    },
    /// Dropped.
    Drop,
}

/// The settings of a connection read from the form, with what to do with each secret (connection.read-form).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDraft {
    /// The name.
    pub name: String,
    /// The engine.
    pub engine: EngineName,
    /// The connection string without its secrets, secret options left with an empty value.
    pub address: String,
    /// The hosts as shown.
    pub hosts: String,
    /// The password of the connection string.
    pub password: SecretChange,
    /// By the name of the secret option: `proxyPassword`, `tlsCertificateKeyFilePassword`, `AWS_SESSION_TOKEN`.
    pub secret_options: BTreeMap<String, SecretChange>,
    /// The password of the client's key.
    pub key_password: SecretChange,
    /// The password of the SSH tunnel.
    pub ssh_password: SecretChange,
    /// The passphrase of the SSH key.
    pub passphrase: SecretChange,
    /// TLS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<TlsSettings>,
    /// The SSH tunnel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<SshSettings>,
    /// The folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The folder of its saved queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queries_folder: Option<String>,
    /// The linked connection, for redis-oplog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publishes_to: Option<ConnectionId>,
    /// What `oplog.publish` keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oplog: Option<Json>,
}

/// The linked connection of a tried form, and why it did not answer when it did not.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TriedLink {
    /// Its host.
    pub host: String,
    /// Why it did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What the core answers when the form is tried (`connection.test`): the replies, or why there are none.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TryReply {
    /// The form was refused.
    Refused {
        /// The refusal's code.
        code: String,
        /// Its message.
        message: String,
        /// The field it marks.
        field: FormField,
    },
    /// The server could not be reached.
    Failed {
        /// Why.
        reason: String,
    },
    /// The server answered.
    Answered {
        /// The engine.
        engine: EngineName,
        /// `<host>` of the connection string for MongoDB, `<host>:<port>` for Redis.
        host: String,
        /// `<user>@<SSH server>` when the tunnel is on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        through: Option<String>,
        /// The replies to the requests of `connection.server-info`, in order.
        replies: Vec<Json>,
        /// For MongoDB with redis-oplog on: the linked connection, and why it did not answer when it did not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linked: Option<TriedLink>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PresetColor;
    use crate::json::to_json;
    use serde_json::json;

    #[test]
    fn a_connection_view_is_the_json_of_the_window() {
        let view = ConnectionView {
            saved: SavedConnection {
                id: "local".into(),
                name: "Local".into(),
                engine: EngineName::Mongodb,
                hosts: "localhost:27017".into(),
                folder: None,
                color: Some(PresetColor::Teal.into()),
                database_colors: None,
                collection_colors: None,
                excluded: Some(True),
                exclusions: Some(vec!["archive".into()]),
                read_only: false,
                keeps_undo: true,
                tls: None,
                ssh: Some(SshSettings {
                    host: "bastion".into(),
                    port: 22,
                    username: "me".into(),
                    authentication: SshAuthentication::PrivateKey,
                    private_key_file: None,
                }),
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: None,
            secrets: no_secrets_saved(),
        };
        let expected = json!({
            "id": "local", "name": "Local", "engine": "mongodb", "hosts": "localhost:27017", "color": "teal",
            "excluded": true, "exclusions": ["archive"], "readOnly": false, "keepsUndo": true,
            "ssh": { "host": "bastion", "port": 22, "username": "me", "authentication": "private-key" },
            "secrets": { "connectionString": false, "password": false, "secretOptions": [], "keyPassword": false,
                         "sshPassword": false, "passphrase": false }
        });
        assert_eq!(to_json(&view), expected);
        let back: Option<ConnectionView> = serde_json::from_value(expected).ok();
        assert_eq!(back, Some(view));
    }

    #[test]
    fn server_infos_and_replies_are_tagged_as_in_typescript() {
        let redis = ServerInfo::Redis(RedisServerInfo {
            product: RedisProduct::Valkey,
            version: "8.0.1".into(),
            redis_version: "7.2.4".into(),
            mode: None,
            role: Some(RedisRole::Replica { master_host: "a".into(), master_port: "6379".into() }),
            uptime_seconds: Some(5),
            memory: None,
            clients: None,
        });
        assert_eq!(
            to_json(&redis),
            json!({ "engine": "redis", "product": "Valkey", "version": "8.0.1", "redisVersion": "7.2.4",
                    "role": { "kind": "replica", "masterHost": "a", "masterPort": "6379" }, "uptimeSeconds": 5 })
        );
        let mongo = ServerInfo::Mongodb(MongoServerInfo {
            version: "8.2.0".into(),
            topology: MongoTopology::ReplicaSet { name: "rs0".into() },
            hosts: vec![MongoHost { host: "a:27017".into(), role: MongoHostRole::Primary }],
        });
        assert_eq!(
            to_json(&mongo),
            json!({ "engine": "mongodb", "version": "8.2.0", "topology": { "kind": "replica-set", "name": "rs0" },
                    "hosts": [{ "host": "a:27017", "role": "primary" }] })
        );
        let refused = TryReply::Refused { code: "c".into(), message: "m".into(), field: FormField::SshPrivateKey };
        assert_eq!(
            to_json(&refused),
            json!({ "kind": "refused", "code": "c", "message": "m", "field": "ssh-private-key" })
        );
        assert_eq!(to_json(&SecretChange::Replace { value: "x".into() }), json!({ "kind": "replace", "value": "x" }));
    }

    #[test]
    fn the_form_holds_no_color_as_an_empty_text() {
        let form = json!({
            "engine": "redis", "name": "Cache", "connectionString": "", "password": "", "redisMode": "fields",
            "host": "localhost", "port": "6379", "username": "", "database": "0", "folder": "", "color": "",
            "readOnly": false, "queriesFolder": "",
            "tls": { "on": false, "caFile": "", "certificateKeyFile": "", "keyPassword": "",
                     "allowInvalidCertificates": false, "allowInvalidHostnames": false },
            "ssh": { "on": false, "host": "", "port": "22", "username": "", "authentication": "password",
                     "password": "", "privateKeyFile": "", "passphrase": "" },
            "oplog": { "on": false, "connection": "" }
        });
        let read: Option<ConnectionForm> = serde_json::from_value(form.clone()).ok();
        assert_eq!(read.as_ref().map(|each| each.color.clone()), Some(None));
        assert_eq!(read.as_ref().map(to_json), Some(form));
    }
}
