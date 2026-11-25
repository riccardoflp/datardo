//! Ported from `src/features/connection/read-file.ts`
//! Feature: connection.read-file — tells the format of a text to import (a Compass export, a Datardo or Mongoster
//! export, a list of connection strings) and reads Datardo's and Mongoster's own exports. The text comes from outside:
//! its size and its depth are bounded (R14.4), and nothing in it is run.

use super::color_from_compass::{KeepCustom, color_from};
use super::encryption::{Decrypter, FileCrypto};
use super::read_compass::{EntrySecrets, connections_from_compass, entry_secrets, merged_secrets, secret_of, ssh_port};
use super::read_list::{connections_from_list, has_host, host_of, missing_notes, starts_ignoring_case};
use super::string_secrets::{StringSecrets, with_secrets};
use super::text::file_text;
use super::tls_in_uri::UriTls;
use super::types::{
    FileAuth, FileColors, FileConnection, FileConnections, FileFormat, FileOplog, FileProblem, FileSsh, FileTls,
    file_problem, object_of, text_of,
};
use crate::javascript::{json_text, number_of_json, utf16_length};
use datardo_shared::color::ColorMapKeys;
use datardo_shared::engine_request::EngineName;
use datardo_shared::exclusion::{exclusion_fields, exclusions_of};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::js_trim;
use serde_json::json;
use std::collections::HashSet;

/// The largest text read as a file of connections: 10 MB.
pub const LARGEST_FILE: usize = 10 * 1024 * 1024;

/// A kind of file the dialog of **Import connections…** offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ImportFilter {
    /// Its name.
    pub name: &'static str,
    /// Its extensions.
    pub extensions: &'static [&'static str],
}

/// The kinds of files the dialog of **Import connections…** offers.
pub const IMPORT_FILTERS: [ImportFilter; 2] = [
    ImportFilter { name: "Connections", extensions: &["json", "txt", "text", "list", "csv"] },
    ImportFilter { name: "All files", extensions: &["*"] },
];

/// The deepest nesting of a file of connections.
const DEEPEST: usize = 32;

/// Nested deeper than a file of connections is.
struct TooDeep;

/// Canonical Extended JSON numbers as numbers, `$date` and `$oid` as their values; an error when nested too deep.
fn plain(value: &Json, depth: usize) -> Result<Json, TooDeep> {
    if depth > DEEPEST {
        return Err(TooDeep);
    }
    if let Json::Array(items) = value {
        return items.iter().map(|each| plain(each, depth + 1)).collect::<Result<Vec<_>, _>>().map(Json::Array);
    }
    let Json::Object(fields) = value else {
        return Ok(value.clone());
    };
    if fields.len() == 1
        && let Some((key, inner)) = fields.iter().next()
    {
        match key.as_str() {
            "$numberInt" | "$numberLong" | "$numberDouble" => return Ok(js_number(number_of_json(Some(inner)))),
            "$date" => return if inner.is_object() { plain(inner, depth + 1) } else { Ok(inner.clone()) },
            "$oid" => return Ok(inner.clone()),
            _ => {}
        }
    }
    let mut converted = JsonObject::new();
    for (name, each) in fields {
        converted.insert(name.clone(), plain(each, depth + 1)?);
    }
    Ok(Json::Object(converted))
}

/// What a text is: not JSON (a list), a JSON object, or a problem.
enum JsonOf {
    List,
    Object(JsonObject),
}

/// The JSON object of a text, [`JsonOf::List`] when the text is not JSON (a list), or why it cannot be read.
fn json_of(text: &str) -> Result<JsonOf, FileProblem> {
    let trimmed = js_trim(text.strip_prefix('\u{feff}').unwrap_or(text));
    if !trimmed.starts_with('{') {
        return Ok(JsonOf::List);
    }
    let parsed: Json =
        serde_json::from_str(trimmed).map_err(|error| file_problem(&file_text::not_json(&error.to_string()), false))?;
    match plain(&parsed, 0) {
        Err(TooDeep) => Err(file_problem(file_text::TOO_DEEP, false)),
        Ok(value) => Ok(JsonOf::Object(value.as_object().cloned().unwrap_or_default())),
    }
}

fn format_of_type(type_name: &str) -> Option<FileFormat> {
    match type_name {
        "Compass Connections" => Some(FileFormat::Compass),
        "Datardo Connections" => Some(FileFormat::Datardo),
        "Mongoster Connections" => Some(FileFormat::Mongoster),
        _ => None,
    }
}

/// The entries of a JSON file, after its type and its version are checked.
fn entries_of(json: &JsonObject) -> Result<(FileFormat, &Vec<Json>), FileProblem> {
    let Some(format) = json.get("type").and_then(Json::as_str).and_then(format_of_type) else {
        return Err(file_problem(file_text::NEITHER, false));
    };
    let version = json.get("version");
    if version.and_then(Json::as_f64) != Some(1.0) {
        let written = version.map_or_else(|| "undefined".to_owned(), json_text);
        return Err(file_problem(&file_text::version(&written), false));
    }
    match json.get("connections") {
        Some(Json::Array(entries)) => Ok((format, entries)),
        _ => Err(file_problem(file_text::NO_LIST, false)),
    }
}

/// Feature: connection.read-file — whether a file has passwords encrypted with a passphrase.
#[must_use]
pub fn is_encrypted(text: &str) -> bool {
    if utf16_length(text) > LARGEST_FILE {
        return false;
    }
    let Ok(JsonOf::Object(json)) = json_of(text) else {
        return false;
    };
    let Some(Json::Array(entries)) = json.get("connections") else {
        return false;
    };
    entries.iter().any(|entry| {
        let fields = entry.as_object();
        text_of(fields.and_then(|fields| fields.get("connectionSecrets"))).is_some()
            || text_of(fields.and_then(|fields| fields.get("secrets"))).is_some()
    })
}

fn engine_of(fields: &JsonObject, format: FileFormat) -> Option<EngineName> {
    let engine = fields.get("engine");
    if format == FileFormat::Mongoster || engine.is_none() {
        return Some(EngineName::Mongodb);
    }
    match engine.and_then(Json::as_str) {
        Some("mongodb") => Some(EngineName::Mongodb),
        Some("redis") => Some(EngineName::Redis),
        _ => None,
    }
}

fn tls_of(fields: &JsonObject, secrets: &EntrySecrets, rediss: bool) -> Option<FileTls> {
    let Some(tls) = object_of(fields.get("tls")) else {
        return rediss.then(UriTls::default);
    };
    let certificate_key_file = text_of(tls.get("certificateKeyFile")).map(str::to_owned);
    let key_password = secret_of(secrets, "tlsCertificateKeyFilePassword")
        .or_else(|| text_of(tls.get("certificateKeyFilePassword")).map(str::to_owned));
    Some(UriTls {
        ca_file: text_of(tls.get("caFile")).map(str::to_owned),
        certificate_key_file_password: key_password.filter(|_| certificate_key_file.is_some()),
        certificate_key_file,
        allow_invalid_certificates: (tls.get("allowInvalidCertificates") == Some(&Json::Bool(true))).then_some(true),
        allow_invalid_hostnames: (tls.get("allowInvalidHostnames") == Some(&Json::Bool(true))).then_some(true),
    })
}

fn ssh_of(fields: &JsonObject, secrets: &EntrySecrets) -> Option<FileSsh> {
    let ssh = object_of(fields.get("ssh"))?;
    let host = text_of(ssh.get("host"))?.to_owned();
    let auth = match ssh.get("auth").and_then(Json::as_str) {
        Some("privateKey") => FileAuth::PrivateKey,
        Some("agent") => FileAuth::Agent,
        _ => FileAuth::Password,
    };
    let port = ssh_port(ssh.get("port"));
    let common = FileSsh {
        host,
        port: (port != 22).then_some(port),
        username: text_of(ssh.get("username")).unwrap_or("").to_owned(),
        auth,
        password: None,
        private_key_file: None,
        passphrase: None,
    };
    match auth {
        FileAuth::Password => {
            let password = secret_of(secrets, "sshPassword")
                .or_else(|| text_of(ssh.get("password")).map(str::to_owned))
                .unwrap_or_default();
            Some(FileSsh { password: Some(password), ..common })
        }
        FileAuth::Agent => Some(common),
        FileAuth::PrivateKey => {
            let passphrase =
                secret_of(secrets, "sshPassphrase").or_else(|| text_of(ssh.get("passphrase")).map(str::to_owned));
            Some(FileSsh {
                private_key_file: Some(text_of(ssh.get("privateKeyFile")).unwrap_or("").to_owned()),
                passphrase,
                ..common
            })
        }
    }
}

fn trimmed_texts(value: Option<&Json>) -> Vec<String> {
    match value {
        Some(Json::Array(items)) => items
            .iter()
            .filter_map(Json::as_str)
            .map(js_trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn oplog_of(fields: &JsonObject, format: FileFormat, secrets: &EntrySecrets) -> Option<FileOplog> {
    let oplog = object_of(fields.get("redisOplog"))?;
    let namespaces = trimmed_texts(oplog.get("namespaces"));
    let scope = trimmed_texts(oplog.get("scope"));
    let mut settings = JsonObject::new();
    if let Some(prefix) = text_of(oplog.get("prefix")) {
        settings.insert("prefix".to_owned(), json!(prefix));
    }
    if !namespaces.is_empty() {
        settings.insert("namespaces".to_owned(), json!(namespaces));
    }
    if !scope.is_empty() {
        settings.insert("scope".to_owned(), json!(scope));
    }
    if format == FileFormat::Datardo {
        let connection = text_of(oplog.get("connection"))?;
        return Some(FileOplog { connection: Some(connection.to_owned()), url: None, settings });
    }
    let url = text_of(oplog.get("url"))?;
    let url = match secret_of(secrets, "redisPassword") {
        None => url.to_owned(),
        Some(password) => with_secrets(url, &StringSecrets { password: Some(password), options: Default::default() }),
    };
    Some(FileOplog { connection: None, url: Some(url), settings })
}

/// The secrets that go into the connection string: all but the key password, which goes to the TLS settings.
fn string_secrets(secrets: &EntrySecrets) -> EntrySecrets {
    match secrets {
        EntrySecrets::Locked => EntrySecrets::Locked,
        EntrySecrets::Values(values) => {
            let mut others = values.clone();
            others.shift_remove("tlsCertificateKeyFilePassword");
            EntrySecrets::Values(others)
        }
    }
}

/// One entry of a Datardo or Mongoster file, before its redis-oplog link is checked.
fn exported_connection(
    entry: &Json,
    format: FileFormat,
    decrypt: Option<&mut Decrypter<'_>>,
) -> Result<Option<FileConnection>, FileProblem> {
    let Some(fields) = entry.as_object() else {
        return Ok(None);
    };
    let Some(engine) = engine_of(fields, format) else {
        return Ok(None);
    };
    let written = text_of(fields.get("uri")).map_or("", js_trim);
    if !has_host(engine, written) {
        return Ok(None);
    }
    let secrets = entry_secrets(fields.get("secrets"), decrypt)?;
    let connection_string = merged_secrets(written, &string_secrets(&secrets));
    let tls = tls_of(fields, &secrets, engine == EngineName::Redis && starts_ignoring_case(written, "rediss:"));
    let ssh = ssh_of(fields, &secrets);
    let oplog = if engine == EngineName::Mongodb { oplog_of(fields, format, &secrets) } else { None };
    let named = text_of(fields.get("name")).map_or("", js_trim);
    let name = if named.is_empty() { host_of(engine, &connection_string) } else { named.to_owned() };
    let mut connection = FileConnection::new(&name, engine, &connection_string);
    connection.id = text_of(fields.get("id")).map(str::to_owned);
    connection.folder =
        text_of(fields.get("folder")).map(js_trim).filter(|folder| !folder.is_empty()).map(str::to_owned);
    connection.color = color_from(fields.get("color"), KeepCustom::KeepCustom);
    connection.database_colors =
        fields.get("databaseColors").and_then(|value| FileColors::of_json(value, ColorMapKeys::Databases));
    if engine == EngineName::Mongodb {
        connection.collection_colors =
            fields.get("collectionColors").and_then(|value| FileColors::of_json(value, ColorMapKeys::Collections));
    }
    let exclusions = fields.get("exclusions").and_then(exclusions_of);
    let exclusion =
        exclusion_fields(Some(fields.get("excluded") == Some(&Json::Bool(true))), exclusions.as_deref(), engine);
    connection.excluded = exclusion.excluded;
    connection.exclusions = exclusion.exclusions;
    connection.read_only = (fields.get("readOnly") == Some(&Json::Bool(true))).then_some(true);
    connection.no_history = (fields.get("noHistory") == Some(&Json::Bool(true))).then_some(true);
    connection.queries_folder = text_of(fields.get("queriesFolder")).map(str::to_owned);
    connection.tls = tls;
    connection.ssh = ssh;
    connection.oplog = oplog;
    connection.notes = if secrets == EntrySecrets::Locked {
        vec![file_text::ENCRYPTED.to_owned()]
    } else {
        missing_notes(&connection)
    };
    Ok(Some(connection))
}

/// The links of a Datardo file whose Redis entry is not in the file, left out with a note.
fn with_links_checked(connections: Vec<FileConnection>) -> Vec<FileConnection> {
    let redis: HashSet<String> =
        connections.iter().filter(|each| each.engine == EngineName::Redis).filter_map(|each| each.id.clone()).collect();
    connections
        .into_iter()
        .map(|mut each| {
            let missing = each
                .oplog
                .as_ref()
                .and_then(|oplog| oplog.connection.as_ref())
                .is_some_and(|linked| !redis.contains(linked));
            if missing {
                each.oplog = None;
                each.notes.push(file_text::LINK_NOT_IN_FILE.to_owned());
            }
            each
        })
        .collect()
}

fn connections_from_export(
    format: FileFormat,
    entries: &[Json],
    mut decrypt: Option<&mut Decrypter<'_>>,
) -> Result<FileConnections, FileProblem> {
    let mut connections = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        match exported_connection(entry, format, decrypt.as_deref_mut())? {
            None => skipped += 1,
            Some(connection) => connections.push(connection),
        }
    }
    let connections = if format == FileFormat::Datardo { with_links_checked(connections) } else { connections };
    Ok(FileConnections { format, connections, skipped })
}

/// Feature: connection.read-file — the format of the text, its connections and how many entries were not one, or why
/// it cannot be read. Encrypted passwords are decrypted with the passphrase; without one they are left out.
///
/// # Errors
///
/// Why the file cannot be read.
pub fn connections_from_text(
    text: &str,
    passphrase: Option<&str>,
    crypto: &dyn FileCrypto,
) -> Result<FileConnections, FileProblem> {
    if utf16_length(text) > LARGEST_FILE {
        return Err(file_problem(file_text::TOO_LARGE, false));
    }
    let json = match json_of(text)? {
        JsonOf::List => return Ok(connections_from_list(text)),
        JsonOf::Object(json) => json,
    };
    let (format, entries) = entries_of(&json)?;
    let mut decrypt =
        passphrase.filter(|passphrase| !passphrase.is_empty()).map(|passphrase| Decrypter::new(passphrase, crypto));
    if format == FileFormat::Compass {
        let read = connections_from_compass(entries, decrypt.as_mut())?;
        return Ok(FileConnections {
            format: FileFormat::Compass,
            connections: read.connections,
            skipped: read.skipped,
        });
    }
    connections_from_export(format, entries, decrypt.as_mut())
}

#[cfg(test)]
mod connection_read_file {
    use super::*;
    use crate::connection::testing::files::{datardo, encrypted, mongoster, problem, read};
    use crate::connection::testing::{assert_json, assert_match};
    use serde_json::json;

    #[test]
    fn refuses_a_json_file_of_another_kind_invalid_json_and_other_versions() {
        assert_eq!(
            problem(&json!({ "type": "Something" }), None),
            "This JSON file is neither a Compass export (\"Compass Connections\") nor a Datardo or Mongoster export"
        );
        assert!(problem(&json!("{ nope"), None).starts_with("Not a valid JSON file: "));
        assert_eq!(
            problem(&json!({ "type": "Datardo Connections", "version": 2, "connections": [] }), None),
            "Unsupported version of the file: 2 (expected 1)"
        );
        assert_eq!(
            problem(&json!({ "type": "Datardo Connections", "version": 1 }), None),
            "The file has no list of connections"
        );
    }

    #[test]
    fn bounds_the_size_and_the_depth_of_a_file() {
        let large = format!("{{{}}}", " ".repeat(11 * 1024 * 1024));
        assert_eq!(problem(&json!(large), None), "The file is too large: a file of connections has at most 10 MB");
        let mut deep = json!(1);
        for _ in 0..100 {
            deep = json!({ "a": deep });
        }
        assert_eq!(problem(&datardo(json!([deep])), None), "The file is nested too deeply to be a file of connections");
    }

    #[test]
    fn reads_a_mongoster_file_without_passwords() {
        let file = read(
            &mongoster(json!([{
                "name": "Shop",
                "uri": "mongodb://ada@db1:27017/app",
                "ssh": { "host": "jump", "username": "me", "auth": "password" },
                "version": { "$numberInt": "1" },
            }])),
            None,
        );
        assert_json(
            &file.connections,
            &json!([{
                "name": "Shop",
                "engine": "mongodb",
                "connectionString": "mongodb://ada@db1:27017/app",
                "ssh": { "host": "jump", "username": "me", "auth": "password", "password": "" },
                "notes": ["no password", "no SSH password"],
            }]),
        );
    }

    #[test]
    fn reads_a_mongoster_file_with_encrypted_passwords_and_a_redis_address() {
        let entry = json!({
            "name": "Shop",
            "uri": "mongodb://ada@db1:27017,db2:27017/app?replicaSet=rs0",
            "redisOplog": { "url": "redis://cache:6379/0", "prefix": "app:" },
            "secrets": encrypted(&json!({ "password": "pw", "redisPassword": "r3" }), "right"),
        });
        let file = mongoster(json!([entry]));
        assert!(is_encrypted(&file.to_string()));
        assert_match(
            &read(&file, None).connections[0],
            &json!({
                "connectionString": "mongodb://ada@db1:27017,db2:27017/app?replicaSet=rs0",
                "oplog": { "url": "redis://cache:6379/0", "settings": { "prefix": "app:" } },
                "notes": ["passwords not imported (encrypted)"],
            }),
        );
        assert_match(
            &read(&file, Some("right")).connections[0],
            &json!({
                "connectionString": "mongodb://ada:pw@db1:27017,db2:27017/app?replicaSet=rs0",
                "oplog": { "url": "redis://:r3@cache:6379/0" },
                "notes": [],
            }),
        );
    }

    #[test]
    fn notes_no_missing_password_for_x_509() {
        let file = read(&json!("mongodb://CN=me@h/?authMechanism=MONGODB-X509"), None);
        assert_eq!(file.connections[0].notes, Vec::<String>::new());
    }

    #[test]
    fn reads_a_datardo_file_with_a_redis_entry_and_its_link() {
        let file = read(
            &datardo(json!([
                { "id": "a1", "name": "Local", "engine": "mongodb", "uri": "mongodb://db1/shop", "redisOplog": { "connection": "c7", "prefix": "app:" } },
                { "id": "c7", "name": "Cache local", "engine": "redis", "uri": "rediss://cache:6380/1" },
                { "name": "Odd", "engine": "postgres", "uri": "postgres://h" },
                { "name": "Wrong", "engine": "redis", "uri": "mongodb://h" },
            ])),
            None,
        );
        assert_eq!(file.skipped, 2);
        assert_json(
            &file.connections,
            &json!([
                {
                    "id": "a1",
                    "name": "Local",
                    "engine": "mongodb",
                    "connectionString": "mongodb://db1/shop",
                    "oplog": { "connection": "c7", "settings": { "prefix": "app:" } },
                    "notes": [],
                },
                { "id": "c7", "name": "Cache local", "engine": "redis", "connectionString": "rediss://cache:6380/1", "tls": {}, "notes": [] },
            ]),
        );
    }

    #[test]
    fn leaves_out_a_link_whose_redis_connection_is_not_in_the_file() {
        let file = read(
            &datardo(
                json!([{ "id": "a1", "name": "Local", "engine": "mongodb", "uri": "mongodb://db1", "redisOplog": { "connection": "c9" } }]),
            ),
            None,
        );
        assert!(file.connections[0].oplog.is_none());
        assert_eq!(
            file.connections[0].notes,
            ["redis-oplog link not imported: its Redis connection is not in the file"]
        );
    }

    /// The colors in the files of connections (`color-files.test.ts`).
    mod color_files {
        use crate::connection::testing::assert_match;
        use crate::connection::testing::files::read;
        use serde_json::json;

        fn shop_entry() -> serde_json::Value {
            json!({
                "name": "Shop",
                "uri": "mongodb://db1/shop",
                "color": "#1E90FF",
                "databaseColors": { "shop": "teal", "a.b": "red" },
                "collectionColors": { "shop.orders": "none", "shop.fs.files": "pink", "nodot": "red", "shop.logs": "chartreuse" },
            })
        }

        #[test]
        fn reads_the_custom_color_and_the_valid_colors_of_databases_and_collections_of_a_datardo_or_mongoster_entry() {
            for kind in ["Datardo Connections", "Mongoster Connections"] {
                let mut entry = shop_entry();
                if kind == "Datardo Connections"
                    && let Some(fields) = entry.as_object_mut()
                {
                    fields.insert("engine".to_owned(), json!("mongodb"));
                }
                let file = read(&json!({ "type": kind, "version": 1, "connections": [entry] }), None);
                assert_match(
                    &file.connections[0],
                    &json!({
                        "color": "#1e90ff",
                        "databaseColors": { "shop": "teal" },
                        "collectionColors": { "shop.orders": "none", "shop.fs.files": "pink" },
                    }),
                );
            }
        }

        #[test]
        fn reads_a_mongoster_file_of_an_earlier_version_without_these_fields_as_nothing_colored() {
            let file = read(
                &json!({ "type": "Mongoster Connections", "version": 1, "connections": [{ "name": "Old", "uri": "mongodb://h" }] }),
                None,
            );
            assert!(file.connections[0].database_colors.is_none());
            assert!(file.connections[0].collection_colors.is_none());
        }

        #[test]
        fn reads_the_colors_of_the_databases_of_a_redis_entry_by_their_numbers_and_no_colors_of_collections() {
            let entry = json!({
                "name": "Cache",
                "engine": "redis",
                "uri": "redis://cache",
                "databaseColors": { "3": "green" },
                "collectionColors": { "a.b": "red" },
            });
            let file = read(&json!({ "type": "Datardo Connections", "version": 1, "connections": [entry] }), None);
            crate::connection::testing::assert_json(&file.connections[0].database_colors, &json!({ "3": "green" }));
            assert!(file.connections[0].collection_colors.is_none());
        }
    }

    /// What is excluded from searches in the files of connections (`exclusion-files.test.ts`).
    mod exclusion_files {
        use crate::connection::testing::assert_match;
        use crate::connection::testing::files::read;
        use serde_json::json;

        #[test]
        fn reads_excluded_only_when_true_and_the_valid_exclusions_of_a_datardo_or_mongoster_entry_sorted() {
            for kind in ["Datardo Connections", "Mongoster Connections"] {
                let mut entry = json!({
                    "name": "Shop",
                    "uri": "mongodb://db1/shop",
                    "color": "#1E90FF",
                    "databaseColors": { "shop": "teal", "a.b": "red" },
                    "collectionColors": { "shop.orders": "none", "shop.fs.files": "pink", "nodot": "red", "shop.logs": "chartreuse" },
                    "excluded": true,
                    "exclusions": ["shop.logs", "archive", "archive", 7],
                });
                if kind == "Datardo Connections"
                    && let Some(fields) = entry.as_object_mut()
                {
                    fields.insert("engine".to_owned(), json!("mongodb"));
                }
                let file = read(&json!({ "type": kind, "version": 1, "connections": [entry] }), None);
                assert_match(
                    &file.connections[0],
                    &json!({
                        "color": "#1e90ff",
                        "databaseColors": { "shop": "teal" },
                        "collectionColors": { "shop.orders": "none", "shop.fs.files": "pink" },
                        "excluded": true,
                        "exclusions": ["archive", "shop.logs"],
                    }),
                );
            }
        }

        #[test]
        fn reads_a_file_without_these_fields_or_with_excluded_not_true_as_nothing_excluded() {
            let file = read(
                &json!({
                    "type": "Mongoster Connections",
                    "version": 1,
                    "connections": [{ "name": "Old", "uri": "mongodb://h", "excluded": "yes", "exclusions": "archive" }],
                }),
                None,
            );
            assert!(file.connections[0].excluded.is_none());
            assert!(file.connections[0].exclusions.is_none());
        }

        #[test]
        fn reads_excluded_on_a_redis_entry_and_no_exclusions() {
            let entry = json!({ "name": "Cache", "engine": "redis", "uri": "redis://cache", "excluded": true, "exclusions": ["db0"] });
            let file = read(&json!({ "type": "Datardo Connections", "version": 1, "connections": [entry] }), None);
            assert_match(&file.connections[0], &json!({ "excluded": true }));
            assert!(file.connections[0].exclusions.is_none());
        }
    }
}
