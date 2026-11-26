//! Ported from `src/features/connection/types.ts`
//! What the cards of the connection area share: where the connections are in the app's state, the form as the window
//! sends it, what is known of the files the form names, and the connection a feature was started on.

use super::redis_string::redis_from_string;
use super::string_secrets::uri_parts;
use super::tls_in_uri::UriTls;
use datardo_shared::js::locale_compare;
use datardo_shared::color::{ColorMap, ColorMapKeys, OwnColor, color_of_value};
use datardo_shared::connection::{
    ConnectionColor, ConnectionForm, ConnectionView, FormOplog, FormSsh, FormTls, RedisMode, SavedConnection,
    SshAuthentication, SshSettings,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::exclusion::{Exclusions, True, exclusion_fields};
use datardo_shared::feature::{Answers, AppStep, Context, NO_DANGER, Outcome, Plan, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::{ConnectionsState, saved_connection};
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;
use std::fmt;

/// The connections part of the app's state.
#[must_use]
pub fn connections_of(state: &AppState) -> &ConnectionsState {
    &state.connections
}

/// The saved connection a feature was started on, when it was started on one that exists.
#[must_use]
pub fn target_connection(context: &Context) -> Option<&ConnectionView> {
    let connection = context.target.connection()?;
    saved_connection(connections_of(&context.state), connection)
}

/// The connection a feature was started on or, from Go to, the current connection.
#[must_use]
pub fn target_or_current(context: &Context) -> Option<&ConnectionView> {
    target_connection(context)
        .or_else(|| context.state.nav.current.as_ref().and_then(|current| connection_by_id(context, current)))
}

/// The folders in use, sorted by name.
#[must_use]
pub fn folders_in_use(state: &AppState) -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    for folder in connections_of(state).saved.iter().filter_map(|each| each.saved.folder.as_ref()) {
        if !folders.contains(folder) {
            folders.push(folder.clone());
        }
    }
    folders.sort_by(|a, b| locale_compare(a, b));
    folders
}

/// `name (2)`, or `name (3)`… when it is taken: the name of a copy.
#[must_use]
pub fn numbered_name(name: &str, taken: &HashSet<String>) -> String {
    (2_u64..)
        .map(|number| format!("{name} ({number})"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| format!("{name} (2)"))
}

/// A saved connection by its id, in the context's state.
#[must_use]
pub fn connection_by_id<'a>(context: &'a Context, id: &ConnectionId) -> Option<&'a ConnectionView> {
    saved_connection(connections_of(&context.state), id)
}

/// What is known of the files the form names: those that do not exist. A file not listed is taken as there.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct FileFacts {
    /// The files that do not exist.
    pub missing: Vec<String>,
}

/// No file known to be missing: what a pure plan knows before the main process looks.
#[must_use]
pub fn no_file_missing() -> FileFacts {
    FileFacts::default()
}

fn text(fields: &JsonObject, name: &str, fallback: &str) -> String {
    fields.get(name).and_then(Json::as_str).unwrap_or(fallback).to_owned()
}

fn flag(fields: &JsonObject, name: &str) -> bool {
    fields.get(name) == Some(&Json::Bool(true))
}

fn empty_object() -> &'static JsonObject {
    static EMPTY: std::sync::OnceLock<JsonObject> = std::sync::OnceLock::new();
    EMPTY.get_or_init(JsonObject::new)
}

fn section<'a>(fields: &'a JsonObject, name: &str) -> &'a JsonObject {
    fields.get(name).and_then(Json::as_object).unwrap_or_else(|| empty_object())
}

fn ssh_of(fields: &JsonObject) -> FormSsh {
    let authentication = match fields.get("authentication").and_then(Json::as_str) {
        Some("private-key") => SshAuthentication::PrivateKey,
        Some("agent") => SshAuthentication::Agent,
        _ => SshAuthentication::Password,
    };
    FormSsh {
        on: flag(fields, "on"),
        host: text(fields, "host", ""),
        port: text(fields, "port", "22"),
        username: text(fields, "username", ""),
        authentication,
        password: text(fields, "password", ""),
        private_key_file: text(fields, "privateKeyFile", ""),
        passphrase: text(fields, "passphrase", ""),
    }
}

fn tls_of(fields: &JsonObject) -> FormTls {
    FormTls {
        on: flag(fields, "on"),
        ca_file: text(fields, "caFile", ""),
        certificate_key_file: text(fields, "certificateKeyFile", ""),
        key_password: text(fields, "keyPassword", ""),
        allow_invalid_certificates: flag(fields, "allowInvalidCertificates"),
        allow_invalid_hostnames: flag(fields, "allowInvalidHostnames"),
    }
}

fn oplog_of(fields: &JsonObject) -> FormOplog {
    FormOplog {
        on: flag(fields, "on"),
        connection: text(fields, "connection", ""),
        settings: fields.get("settings").cloned(),
    }
}

/// The form from what the window sent, or `None` when it is not one; a field left out is empty.
#[must_use]
pub fn form_from_json(value: &Json) -> Option<ConnectionForm> {
    let fields = value.as_object()?;
    let engine = match fields.get("engine").and_then(Json::as_str) {
        Some("mongodb") => EngineName::Mongodb,
        Some("redis") => EngineName::Redis,
        _ => return None,
    };
    let redis_mode = if fields.get("redisMode").and_then(Json::as_str) == Some("connection-string") {
        RedisMode::ConnectionString
    } else {
        RedisMode::Fields
    };
    Some(ConnectionForm {
        engine,
        name: text(fields, "name", ""),
        connection_string: text(fields, "connectionString", ""),
        password: text(fields, "password", ""),
        redis_mode,
        host: text(fields, "host", ""),
        port: text(fields, "port", ""),
        username: text(fields, "username", ""),
        database: text(fields, "database", ""),
        folder: text(fields, "folder", ""),
        color: fields.get("color").and_then(color_of_value),
        read_only: flag(fields, "readOnly"),
        queries_folder: text(fields, "queriesFolder", ""),
        tls: tls_of(section(fields, "tls")),
        ssh: ssh_of(section(fields, "ssh")),
        oplog: oplog_of(section(fields, "oplog")),
    })
}

/// The arguments a feature was started with, as an object; empty when there are none.
#[must_use]
pub fn arguments_of(answers: &Answers) -> &JsonObject {
    answers.get("args").and_then(Json::as_object).unwrap_or_else(|| empty_object())
}

/// An app step: the action the main process carries out, its arguments, and its text as the Log writes it.
#[must_use]
pub fn app_step(action: &str, args: Json, text: impl Into<String>) -> AppStep {
    AppStep { text: text.into(), on_failure: None, group: None, action: action.to_owned(), args }
}

/// A plan of steps that cannot be undone, for the reason given, that publishes nothing and has nothing after it.
#[must_use]
pub fn plan_that_cannot_undo(
    title: impl Into<String>,
    steps: Vec<datardo_shared::feature::Step>,
    danger: datardo_shared::feature::Danger,
    cannot: &str,
) -> Outcome {
    run(Plan {
        title: title.into(),
        steps,
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// A plan with nothing to do: the connection is already as the feature would leave it.
#[must_use]
pub fn nothing_to_do(title: &str, cannot: &str) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// How an SSH tunnel authenticates, as the files write it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileAuth {
    /// A password.
    Password,
    /// A private key.
    PrivateKey,
    /// The SSH agent.
    Agent,
}

impl FileAuth {
    /// As a saved connection keeps it.
    #[must_use]
    pub fn authentication(self) -> SshAuthentication {
        match self {
            Self::Password => SshAuthentication::Password,
            Self::PrivateKey => SshAuthentication::PrivateKey,
            Self::Agent => SshAuthentication::Agent,
        }
    }

    /// As a file writes it.
    #[must_use]
    pub fn of(authentication: SshAuthentication) -> Self {
        match authentication {
            SshAuthentication::Password => Self::Password,
            SshAuthentication::PrivateKey => Self::PrivateKey,
            SshAuthentication::Agent => Self::Agent,
        }
    }
}

/// The SSH tunnel of a connection in a file, as the files write it: port 22 left out, the secrets included.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSsh {
    /// The SSH server.
    pub host: String,
    /// Its port, when not 22.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u32>,
    /// The user.
    pub username: String,
    /// How it authenticates.
    pub auth: FileAuth,
    /// The password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The private key file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_key_file: Option<String>,
    /// The passphrase of the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
}

/// The TLS settings of a connection in a file, the key password included.
pub type FileTls = UriTls;

/// The redis-oplog link of a MongoDB connection in a file: the Redis entry of the file, or Mongoster's address.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOplog {
    /// Datardo's files: the `id` of a Redis entry of the same file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// Mongoster's files: the Redis connection string, with its password when the file has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What `oplog.publish` keeps: `prefix`, `namespaces`, `scope`.
    pub settings: JsonObject,
}

/// The formats of a file of connections.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileFormat {
    /// Compass's export.
    Compass,
    /// Datardo's export.
    Datardo,
    /// Mongoster's export.
    Mongoster,
    /// A list of connection strings.
    List,
}

/// The own colors of the databases or the collections of a connection in a file, in the order the file gives them
/// (the shared [`ColorMap`] sorts its keys; a file read and written again keeps its order).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FileColors(pub Vec<(String, OwnColor)>);

impl FileColors {
    /// The valid entries of a map of colors read from a file, in its order: a key that names a database or a
    /// collection, and an own color; `None` when none is left, or when the value is not an object.
    #[must_use]
    pub fn of_json(value: &Json, keys: ColorMapKeys) -> Option<Self> {
        let object = value.as_object()?;
        let entries: Vec<(String, OwnColor)> = object
            .iter()
            .filter(|(key, _)| keys.accepts(key))
            .filter_map(|(key, color)| datardo_shared::color::own_color_of_value(color).map(|own| (key.clone(), own)))
            .collect();
        if entries.is_empty() { None } else { Some(Self(entries)) }
    }

    /// As a saved connection keeps them.
    #[must_use]
    pub fn to_map(&self) -> ColorMap {
        self.0.iter().cloned().collect()
    }

    /// The colors a saved connection keeps.
    #[must_use]
    pub fn of_map(map: &ColorMap) -> Self {
        Self(map.iter().map(|(key, color)| (key.clone(), color.clone())).collect())
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for FileColors {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, color) in &self.0 {
            map.serialize_entry(key, color)?;
        }
        map.end()
    }
}

struct FileColorsVisitor;

impl<'de> Visitor<'de> for FileColorsVisitor {
    type Value = FileColors;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object of colors")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<FileColors, A::Error> {
        let mut entries = Vec::new();
        while let Some((key, color)) = access.next_entry::<String, OwnColor>()? {
            entries.push((key, color));
        }
        Ok(FileColors(entries))
    }
}

impl<'de> Deserialize<'de> for FileColors {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(FileColorsVisitor)
    }
}

/// A connection as a file holds it, its secrets in place (connection.read-file, connection.write-file).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileConnection {
    /// Its id in a Datardo file, which a redis-oplog link names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its name.
    pub name: String,
    /// Its engine.
    pub engine: EngineName,
    /// The connection string, with the secrets the file gave.
    pub connection_string: String,
    /// Its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Its color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// The own colors of its databases (`tree.color-of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_colors: Option<FileColors>,
    /// On a MongoDB connection, the own colors of its collections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_colors: Option<FileColors>,
    /// Whether it is excluded from searches (`tree.excluded`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<True>,
    /// Which of its databases and collections are excluded from searches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusions: Option<Exclusions>,
    /// Whether it is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether its changes stay out of the undo history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_history: Option<bool>,
    /// Its queries folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queries_folder: Option<String>,
    /// Its TLS settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<FileTls>,
    /// Its SSH tunnel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<FileSsh>,
    /// Its redis-oplog link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oplog: Option<FileOplog>,
    /// What the import says about it: **no password**, **passwords not imported (encrypted)**…
    pub notes: Vec<String>,
}

impl FileConnection {
    /// A connection of a file with its name, engine and connection string, and nothing else.
    #[must_use]
    pub fn new(name: &str, engine: EngineName, connection_string: &str) -> Self {
        Self {
            id: None,
            name: name.to_owned(),
            engine,
            connection_string: connection_string.to_owned(),
            folder: None,
            color: None,
            database_colors: None,
            collection_colors: None,
            excluded: None,
            exclusions: None,
            read_only: None,
            no_history: None,
            queries_folder: None,
            tls: None,
            ssh: None,
            oplog: None,
            notes: Vec::new(),
        }
    }
}

/// The connections of a file, and how many of its entries were not one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FileConnections {
    /// The format of the file.
    pub format: FileFormat,
    /// Its connections.
    pub connections: Vec<FileConnection>,
    /// How many entries were not a connection.
    pub skipped: usize,
}

/// A file that cannot be read, and why; a wrong passphrase is told apart, so that it can be asked again.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "problem", rename_all = "camelCase")]
pub struct FileProblem {
    /// Why.
    pub problem: String,
    /// Whether the passphrase was wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_passphrase: Option<bool>,
}

/// Whether reading or writing a file failed.
#[must_use]
pub fn is_file_problem(value: &Json) -> bool {
    value.get("kind").and_then(Json::as_str) == Some("problem")
}

/// A file problem with its message.
#[must_use]
pub fn file_problem(problem: &str, wrong_passphrase: bool) -> FileProblem {
    FileProblem { problem: problem.to_owned(), wrong_passphrase: wrong_passphrase.then_some(true) }
}

/// A value read from a file, as an object; `None` when it is not one.
#[must_use]
pub fn object_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// A value read from a file, as a string that is not empty; `None` otherwise.
#[must_use]
pub fn text_of(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str).filter(|text| !text.is_empty())
}

/// The fields of a JSON object; empty for any other value.
#[must_use]
pub fn json_fields(value: Option<&Json>) -> &JsonObject {
    value.and_then(Json::as_object).unwrap_or_else(|| empty_object())
}

/// The secrets of a connection that are not in its connection string, as the secret storage keeps them.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionSecrets {
    /// The password of the client key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_password: Option<String>,
    /// The SSH password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_password: Option<String>,
    /// The passphrase of the SSH key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
}

/// What a connection is saved as: its settings, its connection string with its secrets, and its other secrets.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionToSave {
    /// Its settings.
    pub saved: SavedConnection,
    /// Its connection string with its secrets.
    pub connection_string: String,
    /// Its other secrets.
    pub secrets: OptionSecrets,
}

/// The hosts of a connection string as a saved connection shows them: `db1:27017,db2`, `cache:6379`.
#[must_use]
pub fn hosts_of(engine: EngineName, connection_string: &str) -> String {
    if engine == EngineName::Mongodb {
        return uri_parts(connection_string).map(|uri| uri.hosts).unwrap_or_default();
    }
    redis_from_string(connection_string)
        .map_or_else(|_| String::new(), |fields| format!("{}:{}", fields.host, fields.port))
}

fn ssh_of_file(ssh: &FileSsh) -> SshSettings {
    let authentication = ssh.auth.authentication();
    SshSettings {
        host: ssh.host.clone(),
        port: ssh.port.unwrap_or(22),
        username: ssh.username.clone(),
        authentication,
        private_key_file: ssh.private_key_file.clone().filter(|_| authentication == SshAuthentication::PrivateKey),
    }
}

fn with_value(value: Option<&String>) -> Option<String> {
    value.filter(|value| !value.is_empty()).cloned()
}

/// The id, the name and the folder a connection of a file is given.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Given {
    /// The id.
    pub id: ConnectionId,
    /// The name.
    pub name: String,
    /// The folder.
    pub folder: Option<String>,
}

/// A connection of a file as Datardo saves it, with the id, the name and the folder it is given; what it replaces
/// keeps its read-only (D14), its undo setting and its link when the file has none, and the colors of its databases
/// and of its collections and what of it is excluded from searches, each when the file has none; it stays excluded
/// from searches if it was.
#[must_use]
pub fn connection_of_file(file: &FileConnection, given: &Given, before: Option<&SavedConnection>) -> ConnectionToSave {
    let key_password = file.tls.as_ref().and_then(|tls| tls.certificate_key_file_password.as_ref());
    let oplog = match &file.oplog {
        None => before.and_then(|before| before.oplog.clone()),
        Some(oplog) => Some(Json::Object(oplog.settings.clone())),
    };
    let database_colors = file
        .database_colors
        .as_ref()
        .map(FileColors::to_map)
        .or_else(|| before.and_then(|b| b.database_colors.clone()));
    let collection_colors = file
        .collection_colors
        .as_ref()
        .map(FileColors::to_map)
        .or_else(|| before.and_then(|b| b.collection_colors.clone()));
    let excluded = before.and_then(|b| b.excluded).or(file.excluded).map(|True| true);
    let exclusions = file.exclusions.clone().or_else(|| before.and_then(|b| b.exclusions.clone()));
    let exclusion = exclusion_fields(excluded, exclusions.as_deref(), file.engine);
    let saved = SavedConnection {
        id: given.id.clone(),
        name: given.name.clone(),
        engine: file.engine,
        hosts: hosts_of(file.engine, &file.connection_string),
        folder: given.folder.clone(),
        color: file.color.clone(),
        database_colors,
        collection_colors,
        excluded: exclusion.excluded,
        exclusions: exclusion.exclusions,
        read_only: before.is_some_and(|b| b.read_only) || file.read_only == Some(true),
        keeps_undo: if file.no_history == Some(true) { false } else { before.is_none_or(|b| b.keeps_undo) },
        tls: file.tls.as_ref().map(UriTls::settings),
        ssh: file.ssh.as_ref().map(ssh_of_file),
        queries_folder: file.queries_folder.clone(),
        publishes_to: before.and_then(|b| b.publishes_to.clone()),
        oplog,
    };
    let secrets = OptionSecrets {
        key_password: with_value(key_password),
        ssh_password: with_value(file.ssh.as_ref().and_then(|ssh| ssh.password.as_ref())),
        passphrase: with_value(file.ssh.as_ref().and_then(|ssh| ssh.passphrase.as_ref())),
    };
    ConnectionToSave { saved, connection_string: file.connection_string.clone(), secrets }
}

/// A saved connection as a file writes it, with its connection string and its secrets when they are given.
#[must_use]
pub fn file_of_connection(saved: &SavedConnection, connection_string: &str, secrets: &OptionSecrets) -> FileConnection {
    let exclusion = exclusion_fields(saved.excluded.map(|True| true), saved.exclusions.as_deref(), saved.engine);
    let ssh = saved.ssh.as_ref().map(|ssh| {
        let private_key = ssh.authentication == SshAuthentication::PrivateKey;
        FileSsh {
            host: ssh.host.clone(),
            port: (ssh.port != 22).then_some(ssh.port),
            username: ssh.username.clone(),
            auth: FileAuth::of(ssh.authentication),
            password: (ssh.authentication == SshAuthentication::Password)
                .then(|| secrets.ssh_password.clone().unwrap_or_default()),
            private_key_file: ssh.private_key_file.clone().filter(|_| private_key),
            passphrase: with_value(secrets.passphrase.as_ref()).filter(|_| private_key),
        }
    });
    let oplog = match (&saved.publishes_to, saved.engine) {
        (Some(publishes_to), EngineName::Mongodb) => Some(FileOplog {
            connection: Some(publishes_to.as_str().to_owned()),
            url: None,
            settings: json_fields(saved.oplog.as_ref()).clone(),
        }),
        _ => None,
    };
    FileConnection {
        id: Some(saved.id.as_str().to_owned()),
        name: saved.name.clone(),
        engine: saved.engine,
        connection_string: connection_string.to_owned(),
        folder: saved.folder.clone(),
        color: saved.color.clone(),
        database_colors: saved.database_colors.as_ref().map(FileColors::of_map),
        collection_colors: saved.collection_colors.as_ref().map(FileColors::of_map),
        excluded: exclusion.excluded,
        exclusions: exclusion.exclusions,
        read_only: saved.read_only.then_some(true),
        no_history: (!saved.keeps_undo).then_some(true),
        queries_folder: saved.queries_folder.clone(),
        tls: saved.tls.as_ref().map(|tls| UriTls::of_settings(tls, with_value(secrets.key_password.as_ref()))),
        ssh,
        oplog,
        notes: Vec::new(),
    }
}
