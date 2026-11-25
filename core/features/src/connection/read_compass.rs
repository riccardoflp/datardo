//! Ported from `src/features/connection/read-compass.ts`
//! Feature: connection.read-compass — the connections of the file MongoDB Compass writes with **Export saved
//! connections**, their encrypted secrets put back as Compass's `mergeSecrets` does.

use super::color_from_compass::{KeepCustom, color_from};
use super::encryption::Decrypter;
use super::read_list::{has_host, host_of, missing_notes, starts_ignoring_case};
use super::string_secrets::{StringSecrets, decoded, option_name, option_value, uri_parts, with_secrets};
use super::text::file_text;
use super::tls_in_uri::{set_options, tls_from_uri};
use super::types::{FileAuth, FileConnection, FileProblem, FileSsh, file_problem, object_of, text_of};
use crate::javascript::number_of_json;
use datardo_shared::engine_request::EngineName;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// The secrets of an entry: none, those decrypted, or `locked` when they are encrypted and there is no passphrase.
#[derive(Clone, PartialEq, Debug)]
pub enum EntrySecrets {
    /// The secrets, by their names.
    Values(JsonObject),
    /// Encrypted, and no passphrase.
    Locked,
}

/// The secrets of an entry, decrypted; a wrong passphrase or unreadable secrets are a problem of the whole file.
///
/// # Errors
///
/// A wrong passphrase, or secrets that cannot be read.
pub fn entry_secrets(
    encrypted: Option<&Json>,
    decrypt: Option<&mut Decrypter<'_>>,
) -> Result<EntrySecrets, FileProblem> {
    let Some(data) = text_of(encrypted) else {
        return Ok(EntrySecrets::Values(JsonObject::new()));
    };
    let Some(decrypt) = decrypt else {
        return Ok(EntrySecrets::Locked);
    };
    let text = decrypt.decrypt(data)?;
    match serde_json::from_str::<Json>(&text) {
        Err(error) => Err(file_problem(&file_text::unreadable_secrets(&error.to_string()), false)),
        Ok(value) => {
            let secrets = object_of(object_of(Some(&value)).and_then(|fields| fields.get("secrets")));
            Ok(EntrySecrets::Values(secrets.cloned().unwrap_or_default()))
        }
    }
}

/// A secret of the entry, as a string; `None` when there is none.
#[must_use]
pub fn secret_of(secrets: &EntrySecrets, name: &str) -> Option<String> {
    match secrets {
        EntrySecrets::Locked => None,
        EntrySecrets::Values(values) => text_of(values.get(name)).map(str::to_owned),
    }
}

/// `authMechanismProperties` with the session token replaced, as Compass's `mergeSecrets` writes it.
fn with_session_token(connection_string: &str, token: &str) -> String {
    let option = uri_parts(connection_string).and_then(|uri| {
        uri.options.into_iter().find(|each| option_name(each).to_lowercase() == "authmechanismproperties")
    });
    let value = decoded(option_value(option.as_deref().unwrap_or("")));
    let mut pairs: Vec<String> = value
        .split(',')
        .filter(|pair| !pair.is_empty() && !pair.starts_with("AWS_SESSION_TOKEN:"))
        .map(str::to_owned)
        .collect();
    pairs.push(format!("AWS_SESSION_TOKEN:{token}"));
    set_options(connection_string, &[("authMechanismProperties", Some(pairs.join(",")))])
}

/// The connection string with the secrets of Compass put back: the password, then the secret options.
#[must_use]
pub fn merged_secrets(connection_string: &str, secrets: &EntrySecrets) -> String {
    let mut merged = match secret_of(secrets, "password") {
        None => connection_string.to_owned(),
        Some(password) => {
            with_secrets(connection_string, &StringSecrets { password: Some(password), options: Default::default() })
        }
    };
    for name in ["tlsCertificateKeyFilePassword", "proxyPassword"] {
        if let Some(value) = secret_of(secrets, name) {
            merged = set_options(&merged, &[(name, Some(value))]);
        }
    }
    match secret_of(secrets, "awsSessionToken") {
        None => merged,
        Some(token) => with_session_token(&merged, &token),
    }
}

/// The port of an SSH tunnel in a file, as `Number(port) || 22` reads it; a port that is not a whole number from 1
/// to 4294967295 is taken as 22.
pub(crate) fn ssh_port(value: Option<&Json>) -> u32 {
    let number = number_of_json(value);
    if number.is_finite() && number.fract() == 0.0 && number >= 1.0 && number <= f64::from(u32::MAX) {
        // The value is a whole number within the range of u32.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let port = number as u32;
        port
    } else {
        22
    }
}

fn tunnel_of(tunnel: &JsonObject, secrets: &EntrySecrets) -> FileSsh {
    let key_files = tunnel.get("identityKeyFile");
    let key_file = match key_files {
        Some(Json::Array(files)) => text_of(files.first()),
        other => text_of(other),
    };
    let port = ssh_port(tunnel.get("port"));
    let host = text_of(tunnel.get("host")).unwrap_or("").to_owned();
    let username = text_of(tunnel.get("username")).unwrap_or("").to_owned();
    let port = (port != 22).then_some(port);
    if let Some(key_file) = key_file {
        let passphrase = secret_of(secrets, "sshTunnelPassphrase")
            .or_else(|| text_of(tunnel.get("identityKeyPassphrase")).map(str::to_owned));
        return FileSsh {
            host,
            port,
            username,
            auth: FileAuth::PrivateKey,
            password: None,
            private_key_file: Some(key_file.to_owned()),
            passphrase,
        };
    }
    let password = secret_of(secrets, "sshTunnelPassword")
        .or_else(|| text_of(tunnel.get("password")).map(str::to_owned))
        .unwrap_or_default();
    FileSsh {
        host,
        port,
        username,
        auth: FileAuth::Password,
        password: Some(password),
        private_key_file: None,
        passphrase: None,
    }
}

fn ssh_and_notes(
    options: &JsonObject,
    connection_string: &str,
    secrets: &EntrySecrets,
) -> (Option<FileSsh>, Vec<String>) {
    let tunnel = object_of(options.get("sshTunnel"));
    let mut notes = Vec::new();
    let mut ssh = None;
    if let Some(tunnel) = tunnel.filter(|tunnel| text_of(tunnel.get("host")).is_some()) {
        if starts_ignoring_case(connection_string, "mongodb+srv:") {
            notes.push(file_text::SRV_TUNNEL.to_owned());
        } else {
            ssh = Some(tunnel_of(tunnel, secrets));
            if host_of(EngineName::Mongodb, connection_string).contains(',') {
                notes.push(file_text::FIRST_HOST_ONLY.to_owned());
            }
        }
    }
    let encryption = object_of(object_of(options.get("fleOptions")).and_then(|fle| fle.get("autoEncryption")));
    if encryption.is_some_and(|encryption| !encryption.is_empty()) {
        notes.push(file_text::IN_USE_ENCRYPTION.to_owned());
    }
    if options.get("useApplicationLevelProxy") == Some(&Json::Bool(true)) {
        notes.push(file_text::APPLICATION_PROXY.to_owned());
    }
    (ssh, notes)
}

/// One entry of a Compass file: a connection, `None` when it is not one.
///
/// # Errors
///
/// A problem of the whole file: a wrong passphrase, or secrets that cannot be read.
pub fn compass_connection(
    entry: &Json,
    decrypt: Option<&mut Decrypter<'_>>,
) -> Result<Option<FileConnection>, FileProblem> {
    let Some(fields) = entry.as_object() else {
        return Ok(None);
    };
    let empty = JsonObject::new();
    let options = object_of(fields.get("connectionOptions")).unwrap_or(&empty);
    let written = text_of(options.get("connectionString")).map_or("", js_trim);
    if !has_host(EngineName::Mongodb, written) {
        return Ok(None);
    }
    let secrets = entry_secrets(fields.get("connectionSecrets"), decrypt)?;
    let out = tls_from_uri(&merged_secrets(written, &secrets));
    let favorite = object_of(fields.get("favorite"));
    let color = color_from(favorite.and_then(|favorite| favorite.get("color")), KeepCustom::NearestPreset);
    let (ssh, notes) = ssh_and_notes(options, &out.connection_string, &secrets);
    let named = text_of(favorite.and_then(|favorite| favorite.get("name"))).map_or("", js_trim);
    let name = if named.is_empty() { host_of(EngineName::Mongodb, &out.connection_string) } else { named.to_owned() };
    let mut connection = FileConnection::new(&name, EngineName::Mongodb, &out.connection_string);
    connection.color = color;
    connection.tls = out.tls;
    connection.ssh = ssh;
    connection.notes = if secrets == EntrySecrets::Locked {
        std::iter::once(file_text::ENCRYPTED.to_owned()).chain(notes).collect()
    } else {
        let missing = missing_notes(&connection);
        notes.into_iter().chain(missing).collect()
    };
    Ok(Some(connection))
}

/// The connections of a Compass file, and how many entries were not one.
#[derive(Clone, PartialEq, Debug)]
pub struct CompassConnections {
    /// The connections.
    pub connections: Vec<FileConnection>,
    /// How many entries were not one.
    pub skipped: usize,
}

/// Feature: connection.read-compass — the connections of the entries of a Compass file, and how many were not one.
///
/// # Errors
///
/// A problem of the whole file.
pub fn connections_from_compass(
    entries: &[Json],
    mut decrypt: Option<&mut Decrypter<'_>>,
) -> Result<CompassConnections, FileProblem> {
    let mut connections = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        match compass_connection(entry, decrypt.as_deref_mut())? {
            None => skipped += 1,
            Some(connection) => connections.push(connection),
        }
    }
    Ok(CompassConnections { connections, skipped })
}

#[cfg(test)]
mod connection_read_compass {
    use crate::connection::testing::files::{compass, encrypted, problem, read};
    use crate::connection::testing::{assert_json, assert_match};
    use crate::connection::types::FileFormat;
    use serde_json::json;

    #[test]
    fn reads_the_name_the_color_the_tls_files_the_tunnel_and_the_notes() {
        let file = read(
            &compass(json!([{
                "id": "x",
                "favorite": { "name": " Prod ", "color": "color3" },
                "connectionOptions": {
                    "connectionString": "mongodb://admin:secret@db1:27017,db2:27017/?replicaSet=rs0&tls=true&tlsCAFile=%2Fca.pem",
                    "sshTunnel": {
                        "host": "bastion",
                        "port": 2222,
                        "username": "ubuntu",
                        "identityKeyFile": ["/id_rsa"],
                        "identityKeyPassphrase": "kp",
                    },
                    "fleOptions": { "autoEncryption": { "keyVaultNamespace": "a.b" } },
                },
            }])),
            None,
        );
        assert_eq!(file.format, FileFormat::Compass);
        assert_json(
            &file.connections,
            &json!([{
                "name": "Prod",
                "engine": "mongodb",
                "connectionString": "mongodb://admin:secret@db1:27017,db2:27017/?replicaSet=rs0",
                "tls": { "caFile": "/ca.pem" },
                "color": "blue",
                "ssh": {
                    "host": "bastion",
                    "port": 2222,
                    "username": "ubuntu",
                    "auth": "privateKey",
                    "privateKeyFile": "/id_rsa",
                    "passphrase": "kp",
                },
                "notes": ["the SSH tunnel goes to the first host only", "In-Use Encryption settings not imported"],
            }]),
        );
    }

    #[test]
    fn puts_the_decrypted_secrets_back_or_notes_they_are_encrypted() {
        let entry = json!({
            "favorite": { "name": "K" },
            "connectionOptions": {
                "connectionString": "mongodb://admin@h:27017/?authSource=admin&tlsCertificateKeyFile=%2Fk.pem",
                "sshTunnel": { "host": "jump", "username": "me" },
            },
            "connectionSecrets": encrypted(
                &json!({ "password": "p%40ss", "sshTunnelPassword": "sshpw", "tlsCertificateKeyFilePassword": "kp" }),
                "right",
            ),
        });
        let file = compass(json!([entry]));
        assert_match(
            &read(&file, Some("right")).connections[0],
            &json!({
                "connectionString": "mongodb://admin:p%40ss@h:27017/?authSource=admin",
                "tls": { "certificateKeyFile": "/k.pem", "certificateKeyFilePassword": "kp" },
                "ssh": { "password": "sshpw" },
                "notes": [],
            }),
        );
        assert_match(
            &read(&file, None).connections[0],
            &json!({
                "connectionString": "mongodb://admin@h:27017/?authSource=admin",
                "ssh": { "password": "" },
                "notes": ["passwords not imported (encrypted)"],
            }),
        );
        assert_eq!(problem(&file, Some("wrong")), "Wrong passphrase, or the file is damaged");
    }

    #[test]
    fn replaces_the_aws_session_token() {
        let file = read(
            &compass(json!([{
                "connectionOptions": {
                    "connectionString": "mongodb://key@h/?authMechanism=MONGODB-AWS&authMechanismProperties=AWS_SESSION_TOKEN:old",
                },
                "connectionSecrets": encrypted(&json!({ "awsSessionToken": "tok" }), "p"),
            }])),
            Some("p"),
        );
        assert_eq!(
            file.connections[0].connection_string,
            "mongodb://key@h/?authMechanism=MONGODB-AWS&authMechanismProperties=AWS_SESSION_TOKEN%3Atok"
        );
    }

    #[test]
    fn skips_an_entry_without_a_connection_string() {
        assert_eq!(read(&compass(json!([{ "connectionOptions": {} }, 3])), None).skipped, 2);
    }
}
