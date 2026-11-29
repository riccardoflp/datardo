//! Ported from `src/features/connection/write-file.ts`
//! Feature: connection.write-file — the text of an exported file: Datardo's format, Compass's, or a list of connection
//! strings, with the secrets removed, included as they are, or encrypted with a passphrase.

use super::color_from_compass::compass_color;
use super::encryption::{FileCrypto, encrypt_secrets};
use super::parts::exclusion_text::{Organized, exclusion_text, has_exclusions};
use super::string_secrets::{SecretsMode, StringSecrets, decoded, without_secrets};
use super::text::file_text;
use super::tls_in_uri::{KeyPasswordIn, UriTls, tls_into_uri};
use super::types::{FileAuth, FileConnection, FileProblem, file_problem};
use datardo_shared::engine_request::EngineName;
use datardo_shared::exclusion::{True, exclusion_fields};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The formats an export writes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    /// Datardo's format.
    Datardo,
    /// Compass's format.
    Compass,
    /// A list of connection strings.
    List,
}

/// What happens to the secrets: dropped, written as they are, or encrypted with a passphrase.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportSecrets {
    /// Dropped.
    Remove,
    /// Written as they are.
    Include,
    /// Encrypted with a passphrase.
    Encrypt,
}

/// The text of the file, ending with a new line, and what the format left out.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExportedText {
    /// The text.
    pub text: String,
    /// What the format left out.
    pub notes: Vec<String>,
}

/// An entry of a file, its keys in the order they are written.
type Entry = JsonObject;

/// The secrets of one entry as the files name them; only those with a value, in their order.
type Secrets = JsonObject;

fn string_secrets_of(found: &StringSecrets) -> Secrets {
    let option = |name: &str| found.options.get(name).filter(|value| !value.is_empty()).map(|value| decoded(value));
    let named = [
        ("password", found.password.clone()),
        ("tlsCertificateKeyFilePassword", option("tlsCertificateKeyFilePassword")),
        ("proxyPassword", option("proxyPassword")),
        ("awsSessionToken", option("AWS_SESSION_TOKEN")),
    ];
    named
        .into_iter()
        .filter_map(|(name, value)| {
            value.filter(|value| !value.is_empty()).map(|value| (name.to_owned(), json!(value)))
        })
        .collect()
}

fn with_value(mut secrets: Secrets, name: &str, value: Option<&String>) -> Secrets {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        secrets.insert(name.to_owned(), json!(value));
    }
    secrets
}

fn put(entry: &mut Entry, key: &str, value: Option<Json>) {
    if let Some(value) = value {
        entry.insert(key.to_owned(), value);
    }
}

pub(crate) fn organized(connection: &FileConnection) -> Organized {
    Organized {
        database_colors: connection.database_colors.as_ref().map_or(0, |colors| colors.len()),
        collection_colors: connection.collection_colors.as_ref().map_or(0, |colors| colors.len()),
        excluded: connection.excluded.is_some(),
        exclusions: connection.exclusions.as_ref().map_or(0, Vec::len),
    }
}

/// The maps of colors of an entry, as `tree.color-of` keeps them: `collectionColors` on a MongoDB entry only.
fn put_color_maps(entry: &mut Entry, connection: &FileConnection) {
    put(entry, "databaseColors", connection.database_colors.as_ref().map(to_json));
    if connection.engine == EngineName::Mongodb {
        put(entry, "collectionColors", connection.collection_colors.as_ref().map(to_json));
    }
}

/// Whether a connection has colors of its databases or collections.
fn has_color_maps(connection: &FileConnection) -> bool {
    connection.database_colors.is_some() || connection.collection_colors.is_some()
}

/// An entry and its secrets.
struct Built {
    entry: Entry,
    secrets: Secrets,
}

fn tls_without_password(tls: &UriTls) -> Entry {
    match to_json(&UriTls { certificate_key_file_password: None, ..tls.clone() }) {
        Json::Object(fields) => fields,
        _ => Entry::new(),
    }
}

fn datardo_entry(connection: &FileConnection, secrets: ExportSecrets) -> Built {
    let removed = without_secrets(&connection.connection_string, SecretsMode::Removed);
    let key_password = connection.tls.as_ref().and_then(|tls| tls.certificate_key_file_password.as_ref());
    let ssh_password = connection.ssh.as_ref().and_then(|ssh| ssh.password.as_ref());
    let passphrase = connection.ssh.as_ref().and_then(|ssh| ssh.passphrase.as_ref());
    let mut found = with_value(string_secrets_of(&removed.secrets), "tlsCertificateKeyFilePassword", key_password);
    found = with_value(with_value(found, "sshPassword", ssh_password), "sshPassphrase", passphrase);
    let include = secrets == ExportSecrets::Include;
    let mut entry = Entry::new();
    entry.insert("id".to_owned(), json!(connection.id.clone().unwrap_or_default()));
    entry.insert("name".to_owned(), json!(connection.name));
    entry.insert("engine".to_owned(), to_json(&connection.engine));
    let uri = if include { &connection.connection_string } else { &removed.connection_string };
    entry.insert("uri".to_owned(), json!(uri));
    put(&mut entry, "folder", connection.folder.as_ref().map(|folder| json!(folder)));
    put(&mut entry, "color", connection.color.as_ref().map(to_json));
    put_color_maps(&mut entry, connection);
    let exclusion =
        exclusion_fields(connection.excluded.map(|True| true), connection.exclusions.as_deref(), connection.engine);
    put(&mut entry, "excluded", exclusion.excluded.map(|_| json!(true)));
    put(&mut entry, "exclusions", exclusion.exclusions.map(|keys| json!(keys)));
    put(&mut entry, "readOnly", (connection.read_only == Some(true)).then(|| json!(true)));
    put(&mut entry, "noHistory", (connection.no_history == Some(true)).then(|| json!(true)));
    put(&mut entry, "queriesFolder", connection.queries_folder.as_ref().map(|folder| json!(folder)));
    if let Some(tls) = connection.tls.as_ref().filter(|tls| **tls != UriTls::default()) {
        let mut written = tls_without_password(tls);
        if let Some(key_password) = key_password.filter(|_| include) {
            written.insert("certificateKeyFilePassword".to_owned(), json!(key_password));
        }
        entry.insert("tls".to_owned(), Json::Object(written));
    }
    if let Some(ssh) = &connection.ssh {
        let mut written = Entry::new();
        written.insert("host".to_owned(), json!(ssh.host));
        put(&mut written, "port", ssh.port.map(|port| json!(port)));
        written.insert("username".to_owned(), json!(ssh.username));
        written.insert("auth".to_owned(), to_json(&ssh.auth));
        put(&mut written, "privateKeyFile", ssh.private_key_file.as_ref().map(|file| json!(file)));
        put(
            &mut written,
            "password",
            ssh_password.filter(|password| include && !password.is_empty()).map(|password| json!(password)),
        );
        put(&mut written, "passphrase", passphrase.filter(|_| include).map(|passphrase| json!(passphrase)));
        entry.insert("ssh".to_owned(), Json::Object(written));
    }
    if let Some(oplog) = &connection.oplog
        && let Some(linked) = &oplog.connection
    {
        let mut written = Entry::new();
        written.insert("connection".to_owned(), json!(linked));
        for (key, value) in &oplog.settings {
            written.insert(key.clone(), value.clone());
        }
        entry.insert("redisOplog".to_owned(), Json::Object(written));
    }
    Built { entry, secrets: found }
}

fn compass_tunnel(connection: &FileConnection, include: bool) -> Option<Entry> {
    let ssh = connection.ssh.as_ref()?;
    let mut tunnel = Entry::new();
    tunnel.insert("host".to_owned(), json!(ssh.host));
    tunnel.insert("port".to_owned(), json!(ssh.port.unwrap_or(22)));
    tunnel.insert("username".to_owned(), json!(ssh.username));
    if ssh.auth == FileAuth::PrivateKey {
        put(&mut tunnel, "identityKeyFile", ssh.private_key_file.as_ref().map(|file| json!(file)));
    }
    let password = ssh.password.clone().unwrap_or_default();
    if include && ssh.auth == FileAuth::Password && !password.is_empty() {
        tunnel.insert("password".to_owned(), json!(password));
    }
    if include && ssh.auth == FileAuth::PrivateKey {
        put(&mut tunnel, "identityKeyPassphrase", ssh.passphrase.as_ref().map(|passphrase| json!(passphrase)));
    }
    Some(tunnel)
}

/// A new random id, as Compass gives each connection: a version 4 UUID from the random bytes given.
fn random_id(crypto: &dyn FileCrypto) -> String {
    let mut bytes = crypto.random(16);
    bytes.resize(16, 0);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn compass_entry(connection: &FileConnection, secrets: ExportSecrets, crypto: &dyn FileCrypto) -> Built {
    let full = tls_into_uri(&connection.connection_string, connection.tls.as_ref(), KeyPasswordIn::WithSecrets);
    let removed = without_secrets(&full, SecretsMode::Removed);
    let ssh = connection.ssh.as_ref();
    let mut found = string_secrets_of(&removed.secrets);
    let ssh_password = ssh.filter(|ssh| ssh.auth == FileAuth::Password).and_then(|ssh| ssh.password.as_ref());
    found = with_value(found, "sshTunnelPassword", ssh_password);
    let passphrase = ssh.filter(|ssh| ssh.auth == FileAuth::PrivateKey).and_then(|ssh| ssh.passphrase.as_ref());
    found = with_value(found, "sshTunnelPassphrase", passphrase);
    let tunnel = compass_tunnel(connection, secrets == ExportSecrets::Include);
    let mut favorite = Entry::new();
    favorite.insert("name".to_owned(), json!(connection.name));
    put(&mut favorite, "color", connection.color.as_ref().map(|color| json!(compass_color(color))));
    let mut options = Entry::new();
    let written = if secrets == ExportSecrets::Include { full } else { removed.connection_string };
    options.insert("connectionString".to_owned(), json!(written));
    put(&mut options, "sshTunnel", tunnel.map(Json::Object));
    let mut entry = Entry::new();
    entry.insert("id".to_owned(), json!(random_id(crypto)));
    entry.insert("favorite".to_owned(), Json::Object(favorite));
    entry.insert("savedConnectionType".to_owned(), json!("favorite"));
    entry.insert("connectionOptions".to_owned(), Json::Object(options));
    Built { entry, secrets: found }
}

/// Feature: connection.write-file — what the format leaves out of these connections, as the notes say it.
#[must_use]
pub fn export_notes(connections: &[FileConnection], format: ExportFormat) -> Vec<String> {
    let mut notes = Vec::new();
    match format {
        ExportFormat::Datardo => {}
        ExportFormat::Compass => {
            let mongo: Vec<&FileConnection> =
                connections.iter().filter(|each| each.engine == EngineName::Mongodb).collect();
            let redis = connections.len() - mongo.len();
            if mongo.iter().any(|each| each.ssh.as_ref().is_some_and(|ssh| ssh.auth == FileAuth::Agent)) {
                notes.push(file_text::AGENT.to_owned());
            }
            if mongo.iter().any(|each| each.folder.is_some() || each.read_only == Some(true) || each.oplog.is_some()) {
                notes.push(file_text::COMPASS_LEFT_OUT.to_owned());
            }
            if mongo.iter().any(|each| has_color_maps(each)) {
                notes.push(file_text::COLORS_LEFT_OUT.to_owned());
            }
            if mongo.iter().any(|each| has_exclusions(&organized(each))) {
                notes.push(exclusion_text::COMPASS_LEFT_OUT.to_owned());
            }
            if redis > 0 {
                notes.push(file_text::redis_left_out(redis));
            }
        }
        ExportFormat::List => {
            let ssh = connections.iter().filter(|each| each.ssh.is_some()).count();
            let files = connections
                .iter()
                .filter(|each| {
                    each.engine == EngineName::Redis
                        && each
                            .tls
                            .as_ref()
                            .is_some_and(|tls| tls.ca_file.is_some() || tls.certificate_key_file.is_some())
                })
                .count();
            if ssh > 0 {
                notes.push(file_text::ssh_left_out(ssh));
            }
            if connections.iter().any(|each| {
                each.folder.is_some()
                    || each.color.is_some()
                    || has_color_maps(each)
                    || each.read_only == Some(true)
                    || each.oplog.is_some()
            }) {
                notes.push(file_text::LIST_LEFT_OUT.to_owned());
            }
            if connections.iter().any(|each| has_exclusions(&organized(each))) {
                notes.push(exclusion_text::LIST_LEFT_OUT.to_owned());
            }
            if files > 0 {
                notes.push(file_text::redis_files_left_out(files));
            }
        }
    }
    notes
}

/// The name as a line of a list writes it: each run of `\r`, `\n` and `=` a space, trimmed.
fn list_name(name: &str) -> String {
    let mut written = String::new();
    let mut in_run = false;
    for character in name.chars() {
        if matches!(character, '\r' | '\n' | '=') {
            if !in_run {
                written.push(' ');
            }
            in_run = true;
        } else {
            written.push(character);
            in_run = false;
        }
    }
    js_trim(&written).to_owned()
}

fn list_line(connection: &FileConnection, secrets: ExportSecrets) -> String {
    let name = list_name(&connection.name);
    let written = if connection.engine == EngineName::Mongodb {
        let key_password =
            if secrets == ExportSecrets::Include { KeyPasswordIn::WithSecrets } else { KeyPasswordIn::WithoutSecrets };
        tls_into_uri(&connection.connection_string, connection.tls.as_ref(), key_password)
    } else {
        connection.connection_string.clone()
    };
    let uri = if secrets == ExportSecrets::Remove {
        without_secrets(&written, SecretsMode::Removed).connection_string
    } else {
        written
    };
    format!("{name} = {uri}")
}

fn with_encrypted(built: Vec<Built>, name: &str, passphrase: &str, crypto: &dyn FileCrypto) -> Vec<Entry> {
    let holding: Vec<String> = built
        .iter()
        .filter(|each| !each.secrets.is_empty())
        .map(|each| json!({ "secrets": each.secrets }).to_string())
        .collect();
    let mut texts = encrypt_secrets(&holding, passphrase, crypto).into_iter();
    built
        .into_iter()
        .map(|each| {
            let mut entry = each.entry;
            if !each.secrets.is_empty() {
                entry.insert(name.to_owned(), json!(texts.next().unwrap_or_default()));
            }
            entry
        })
        .collect()
}

fn json_text(value: &Json) -> String {
    format!("{}\n", serde_json::to_string_pretty(value).unwrap_or_default())
}

/// What the export is asked to write: the format, the mode of the secrets and the passphrase.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExportOptions {
    /// The format.
    pub format: ExportFormat,
    /// The mode of the secrets.
    pub secrets: ExportSecrets,
    /// The passphrase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
}

/// Feature: connection.write-file — the text of the file and the notes on what the format left out, or why it cannot
/// be written. The randomness of the encryption and of Compass's ids comes from `crypto`.
///
/// # Errors
///
/// Why it cannot be written: no passphrase to encrypt with, or a list asked to be encrypted.
pub fn connections_to_text(
    connections: &[FileConnection],
    options: &ExportOptions,
    crypto: &dyn FileCrypto,
) -> Result<ExportedText, FileProblem> {
    let ExportOptions { format, secrets, .. } = *options;
    let passphrase = options.passphrase.clone().unwrap_or_default();
    if secrets == ExportSecrets::Encrypt && passphrase.is_empty() {
        return Err(file_problem(file_text::NEED_PASSPHRASE, false));
    }
    if format == ExportFormat::List {
        if secrets == ExportSecrets::Encrypt {
            return Err(file_problem(file_text::LIST_CANNOT_ENCRYPT, false));
        }
        let header = format!(
            "{}{}",
            file_text::LIST_HEADER,
            if secrets == ExportSecrets::Remove { file_text::WITHOUT_PASSWORDS } else { "" }
        );
        let lines: Vec<String> =
            std::iter::once(header).chain(connections.iter().map(|each| list_line(each, secrets))).collect();
        return Ok(ExportedText { text: format!("{}\n", lines.join("\n")), notes: export_notes(connections, format) });
    }
    let built: Vec<Built> = if format == ExportFormat::Datardo {
        connections.iter().map(|each| datardo_entry(each, secrets)).collect()
    } else {
        connections
            .iter()
            .filter(|each| each.engine == EngineName::Mongodb)
            .map(|each| compass_entry(each, secrets, crypto))
            .collect()
    };
    let name = if format == ExportFormat::Datardo { "secrets" } else { "connectionSecrets" };
    let entries: Vec<Entry> = if secrets == ExportSecrets::Encrypt {
        with_encrypted(built, name, &passphrase, crypto)
    } else {
        built.into_iter().map(|each| each.entry).collect()
    };
    let text = if format == ExportFormat::Datardo {
        let mode = match secrets {
            ExportSecrets::Include => "included",
            ExportSecrets::Encrypt => "encrypted",
            ExportSecrets::Remove => "removed",
        };
        json_text(&json!({ "type": "Datardo Connections", "version": 1, "secrets": mode, "connections": entries }))
    } else {
        json_text(&json!({ "type": "Compass Connections", "version": 1, "connections": entries }))
    };
    Ok(ExportedText { text, notes: export_notes(connections, format) })
}

#[cfg(test)]
mod connection_write_file {
    use super::*;
    use crate::connection::encryption::fake::FakeCrypto;
    use crate::connection::testing::files::read;
    use crate::connection::testing::{assert_json, assert_match, from_json, merged};
    use datardo_shared::json::to_json;

    fn full() -> FileConnection {
        from_json(json!({
            "id": "c-full",
            "name": "Full",
            "engine": "mongodb",
            "connectionString": "mongodb://ada:p%40ss@db1:27017/app",
            "folder": "Work",
            "color": "orange",
            "readOnly": true,
            "tls": { "caFile": "/ca.pem", "certificateKeyFile": "/k.pem", "certificateKeyFilePassword": "kp" },
            "ssh": { "host": "jump", "port": 2200, "username": "me", "auth": "password", "password": "sshpw" },
            "oplog": { "connection": "c-cache", "settings": { "prefix": "app:" } },
            "notes": [],
        }))
    }

    fn cache() -> FileConnection {
        from_json(
            json!({ "id": "c-cache", "name": "Cache", "engine": "redis", "connectionString": "redis://:r3dis@cache", "notes": [] }),
        )
    }

    fn options(format: ExportFormat, secrets: ExportSecrets, passphrase: Option<&str>) -> ExportOptions {
        ExportOptions { format, secrets, passphrase: passphrase.map(str::to_owned) }
    }

    #[track_caller]
    fn written(
        connections: &[FileConnection],
        format: ExportFormat,
        secrets: ExportSecrets,
        passphrase: Option<&str>,
    ) -> ExportedText {
        match connections_to_text(connections, &options(format, secrets, passphrase), &FakeCrypto::new()) {
            Ok(written) => written,
            Err(problem) => panic!("{}", problem.problem),
        }
    }

    fn parsed(text: &str) -> Json {
        serde_json::from_str(text).unwrap_or(Json::Null)
    }

    #[test]
    fn writes_datardo_s_format_without_the_secrets() {
        let text = written(&[full(), cache()], ExportFormat::Datardo, ExportSecrets::Remove, None).text;
        assert!(text.ends_with("}\n"));
        let file = parsed(&text);
        assert_eq!(file["secrets"], "removed");
        assert_json(
            &file["connections"],
            &json!([
                {
                    "id": "c-full",
                    "name": "Full",
                    "engine": "mongodb",
                    "uri": "mongodb://ada@db1:27017/app",
                    "folder": "Work",
                    "color": "orange",
                    "readOnly": true,
                    "tls": { "caFile": "/ca.pem", "certificateKeyFile": "/k.pem" },
                    "ssh": { "host": "jump", "port": 2200, "username": "me", "auth": "password" },
                    "redisOplog": { "connection": "c-cache", "prefix": "app:" },
                },
                { "id": "c-cache", "name": "Cache", "engine": "redis", "uri": "redis://cache" },
            ]),
        );
        for secret in ["p%40ss", "kp\"", "sshpw", "r3dis"] {
            assert!(!text.contains(secret), "{secret}");
        }
    }

    #[test]
    fn writes_compass_s_format_with_the_tls_settings_in_the_connection_string() {
        let ExportedText { text, notes } =
            written(&[full(), cache()], ExportFormat::Compass, ExportSecrets::Remove, None);
        let file = parsed(&text);
        assert_eq!(file["connections"].as_array().map(Vec::len), Some(1));
        assert_match(
            &file["connections"][0],
            &json!({
                "favorite": { "name": "Full", "color": "color8" },
                "savedConnectionType": "favorite",
                "connectionOptions": {
                    "connectionString": "mongodb://ada@db1:27017/app?tls=true&tlsCAFile=%2Fca.pem&tlsCertificateKeyFile=%2Fk.pem",
                    "sshTunnel": { "host": "jump", "port": 2200, "username": "me" },
                },
            }),
        );
        assert_eq!(
            notes,
            [
                "folders, read-only and redis-oplog were left out (Compass doesn't have them)",
                "1 Redis connection was left out (Compass doesn't have them)",
            ]
        );
    }

    #[test]
    fn writes_a_list() {
        let removed = written(&[full(), cache()], ExportFormat::List, ExportSecrets::Remove, None);
        assert_eq!(
            removed.text,
            [
                "# Connections exported from Datardo: name = connection string (without passwords)",
                "Full = mongodb://ada@db1:27017/app?tls=true&tlsCAFile=%2Fca.pem&tlsCertificateKeyFile=%2Fk.pem",
                "Cache = redis://cache",
                "",
            ]
            .join("\n")
        );
        assert_eq!(
            removed.notes,
            [
                "1 SSH tunnel was left out (a connection string can't hold one)",
                "folders, colors, read-only and redis-oplog were left out"
            ]
        );
        assert!(
            written(&[cache()], ExportFormat::List, ExportSecrets::Include, None)
                .text
                .contains("Cache = redis://:r3dis@cache")
        );
    }

    #[test]
    fn takes_a_password_with_an_at_or_a_slash_out_whole() {
        let at: FileConnection = from_json(json!({
            "id": "c-at", "name": "Cache", "engine": "redis", "connectionString": "redis://:p@ss@cache:6379", "notes": [],
        }));
        let slash: FileConnection = from_json(json!({
            "id": "c-slash", "name": "Shop", "engine": "mongodb", "connectionString": "mongodb://ada:pa/ss@db1:27017/app",
            "notes": [],
        }));
        let removed = written(std::slice::from_ref(&at), ExportFormat::Datardo, ExportSecrets::Remove, None);
        assert_eq!(parsed(&removed.text)["connections"][0]["uri"], "redis://cache:6379");
        let encrypted =
            written(std::slice::from_ref(&at), ExportFormat::Datardo, ExportSecrets::Encrypt, Some("passphrase"));
        assert_eq!(parsed(&encrypted.text)["connections"][0]["uri"], "redis://cache:6379");
        let list = written(&[at], ExportFormat::List, ExportSecrets::Remove, None);
        assert!(list.text.contains("Cache = redis://cache:6379\n"));
        for format in [ExportFormat::Datardo, ExportFormat::Compass, ExportFormat::List] {
            let text = written(std::slice::from_ref(&slash), format, ExportSecrets::Remove, None).text;
            assert!(text.contains("mongodb://ada@db1:27017/app"), "{text}");
            assert!(!text.contains("pa/ss") && !text.contains("ss@"), "{text}");
        }
        for text in [removed.text, encrypted.text, list.text] {
            assert!(!text.contains("p@ss") && !text.contains("ss@"), "{text}");
        }
    }

    #[test]
    fn removes_the_secret_options_too() {
        let proxy: FileConnection = from_json(json!({
            "id": "p",
            "name": "P",
            "engine": "mongodb",
            "connectionString": "mongodb://ada:pw@h/?proxyHost=p&proxyPassword=pp",
            "notes": [],
        }));
        let file = parsed(&written(&[proxy], ExportFormat::Datardo, ExportSecrets::Remove, None).text);
        assert_eq!(file["connections"][0]["uri"], "mongodb://ada@h/?proxyHost=p");
    }

    #[test]
    fn refuses_encryption_without_a_passphrase_and_for_a_list() {
        let refused = |format, passphrase: Option<&str>| {
            connections_to_text(&[full()], &options(format, ExportSecrets::Encrypt, passphrase), &FakeCrypto::new())
                .err()
                .map(|problem| problem.problem)
        };
        assert_eq!(
            refused(ExportFormat::Datardo, None).as_deref(),
            Some("A passphrase is needed to encrypt the passwords")
        );
        assert_eq!(
            refused(ExportFormat::List, Some("p")).as_deref(),
            Some("A list of connection strings can't be encrypted")
        );
    }

    #[test]
    fn reads_back_every_format_as_the_same_connections_less_what_it_leaves_out() {
        let without_notes = |connection: &FileConnection| {
            let mut json = to_json(connection);
            if let Some(fields) = json.as_object_mut() {
                fields.remove("notes");
            }
            json
        };
        for secrets in [ExportSecrets::Include, ExportSecrets::Encrypt] {
            let text = written(&[full(), cache()], ExportFormat::Datardo, secrets, Some("passphrase")).text;
            let back = read(&json!(text), Some("passphrase"));
            let back: Vec<Json> = back.connections.iter().map(without_notes).collect();
            let expected = vec![
                merged(
                    without_notes(&full()),
                    &json!({ "ssh": { "host": "jump", "port": 2200, "username": "me", "auth": "password", "password": "sshpw" } }),
                ),
                without_notes(&cache()),
            ];
            assert_eq!(back, expected);
        }
        let compass = written(&[full()], ExportFormat::Compass, ExportSecrets::Encrypt, Some("passphrase")).text;
        assert_match(
            &read(&json!(compass), Some("passphrase")).connections[0],
            &json!({
                "name": "Full",
                "color": "orange",
                "connectionString": "mongodb://ada:p%40ss@db1:27017/app",
                "tls": to_json(&full().tls),
                "ssh": { "host": "jump", "port": 2200, "password": "sshpw" },
            }),
        );
        let list = written(&[full(), cache()], ExportFormat::List, ExportSecrets::Include, None).text;
        let strings: Vec<String> =
            read(&json!(list), None).connections.into_iter().map(|each| each.connection_string).collect();
        assert_eq!(strings, ["mongodb://ada:p%40ss@db1:27017/app", "redis://:r3dis@cache"]);
    }

    /// The colors in the files of connections (`color-files.test.ts`).
    mod color_files {
        use crate::connection::testing::files::written;
        use crate::connection::testing::{assert_match, from_json};
        use crate::connection::types::FileConnection;
        use crate::connection::write_file::ExportFormat;
        use serde_json::{Value, json};

        pub(super) fn shop() -> Value {
            json!({
                "id": "c-shop",
                "name": "Shop",
                "engine": "mongodb",
                "connectionString": "mongodb://db1/shop",
                "color": "#1e90ff",
                "databaseColors": { "shop": "teal" },
                "collectionColors": { "shop.orders": "none" },
                "notes": [],
            })
        }

        fn parsed(text: &str) -> Value {
            serde_json::from_str(text).unwrap_or(Value::Null)
        }

        #[test]
        fn writes_the_custom_color_and_the_colors_of_databases_and_collections_of_shop_in_datardo_s_format() {
            let file = parsed(&written(&[from_json(shop())], ExportFormat::Datardo).text);
            assert_match(
                &file["connections"][0],
                &json!({ "color": "#1e90ff", "databaseColors": { "shop": "teal" }, "collectionColors": { "shop.orders": "none" } }),
            );
        }

        #[test]
        fn writes_shop_to_compass_with_the_code_of_its_nearest_preset_and_notes_the_colors_left_out() {
            let shown = written(&[from_json(shop())], ExportFormat::Compass);
            let file = parsed(&shown.text);
            assert_eq!(file["connections"][0]["favorite"], json!({ "name": "Shop", "color": "color3" }));
            assert!(
                shown.notes.contains(
                    &"colors of databases and collections were left out (Compass doesn't have them)".to_owned()
                ),
                "{:?}",
                shown.notes
            );
        }

        #[test]
        fn writes_shop_to_a_list_and_counts_its_colors_in_the_note_of_what_was_left_out() {
            let mut plain = shop();
            if let Some(fields) = plain.as_object_mut() {
                fields.remove("color");
            }
            let plain: FileConnection = from_json(plain);
            let shown = written(&[plain], ExportFormat::List);
            assert_eq!(shown.text.split('\n').nth(1), Some("Shop = mongodb://db1/shop"));
            assert!(
                shown.notes.contains(&"folders, colors, read-only and redis-oplog were left out".to_owned()),
                "{:?}",
                shown.notes
            );
        }
    }

    /// What is excluded from searches in the files of connections (`exclusion-files.test.ts`).
    mod exclusion_files {
        use crate::connection::testing::files::{read, written};
        use crate::connection::testing::{assert_match, from_json, merged};
        use crate::connection::types::FileConnection;
        use crate::connection::write_file::ExportFormat;
        use serde_json::{Value, json};

        pub(super) fn shop() -> Value {
            merged(super::color_files::shop(), &json!({ "excluded": true, "exclusions": ["shop.logs"] }))
        }

        fn has(notes: &[String], note: &str) -> bool {
            notes.iter().any(|each| each == note)
        }

        #[test]
        fn writes_excluded_and_exclusions_of_shop_in_datardo_s_format_and_reads_them_back() {
            let shown = written(&[from_json(shop())], ExportFormat::Datardo);
            let file: Value = serde_json::from_str(&shown.text).unwrap_or(Value::Null);
            assert_match(
                &file["connections"][0],
                &json!({
                    "color": "#1e90ff",
                    "databaseColors": { "shop": "teal" },
                    "collectionColors": { "shop.orders": "none" },
                    "excluded": true,
                    "exclusions": ["shop.logs"],
                }),
            );
            assert!(shown.notes.is_empty(), "{:?}", shown.notes);
            let again = read(&json!(shown.text), None);
            assert_match(&again.connections[0], &json!({ "excluded": true, "exclusions": ["shop.logs"] }));
        }

        #[test]
        fn writes_shop_to_compass_with_the_notes_of_the_colors_and_of_the_exclusions_left_out() {
            let shown = written(&[from_json(shop())], ExportFormat::Compass);
            let file: Value = serde_json::from_str(&shown.text).unwrap_or(Value::Null);
            assert_eq!(file["connections"][0]["favorite"], json!({ "name": "Shop", "color": "color3" }));
            assert!(has(&shown.notes, "colors of databases and collections were left out (Compass doesn't have them)"));
            assert!(has(&shown.notes, "exclusions from searches were left out (Compass doesn't have them)"));
        }

        #[test]
        fn writes_shop_to_a_list_with_the_notes_of_what_was_left_out() {
            let shown = written(&[from_json(shop())], ExportFormat::List);
            assert_eq!(shown.text.split('\n').nth(1), Some("Shop = mongodb://db1/shop"));
            assert_eq!(
                shown.notes,
                ["folders, colors, read-only and redis-oplog were left out", "exclusions from searches were left out"]
            );
        }

        #[test]
        fn writes_no_note_of_exclusions_for_a_connection_that_has_none() {
            let plain: FileConnection = from_json(super::color_files::shop());
            assert!(!has(
                &written(std::slice::from_ref(&plain), ExportFormat::Compass).notes,
                "exclusions from searches were left out (Compass doesn't have them)"
            ));
            assert!(!has(&written(&[plain], ExportFormat::List).notes, "exclusions from searches were left out"));
        }
    }
}
