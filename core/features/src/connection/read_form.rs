//! Ported from `src/features/connection/read-form.ts`
//! Feature: connection.read-form — turns the fields of the connection form into the settings of a connection, or into
//! a refusal that names a field. `connection.test` and `connection.save` both start from it, so they refuse the same
//! things with the same words.

use super::read_list::starts_ignoring_case;
use super::redis_string::{
    DEFAULT_REDIS_PORT, RedisFields, RedisStringReason, database_number, port_number, redis_from_string,
    redis_to_string,
};
use super::string_secrets::{
    SECRET_OPTION_NAMES, SecretsMode, decoded, encode_password, hosts_to_show, option_name, option_value,
    split_credentials, uri_parts, without_secrets,
};
use super::text::{form_text, redis_text};
use super::types::FileFacts;
use datardo_shared::connection::{
    ConnectionDraft, ConnectionForm, ConnectionView, FormField, RedisMode, SecretChange, SshAuthentication,
    SshSettings, TlsSettings,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_trim;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A refusal of the form: its code, its text and the field it marks.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "refused")]
pub struct FormRefusal {
    /// The code, written whole where it is raised.
    pub code: String,
    /// What the user is shown.
    pub message: String,
    /// The field it marks.
    pub field: FormField,
}

/// The settings the form says, or the first refusal in the order of the form.
pub type FormResult = Result<ConnectionDraft, FormRefusal>;

/// The address part of the form, read.
struct Address {
    address: String,
    hosts: String,
    password: SecretChange,
    secret_options: BTreeMap<String, SecretChange>,
}

fn replace(value: &str) -> SecretChange {
    SecretChange::Replace { value: value.to_owned() }
}

/// The name of a connection whose connection string has no hosts to show: its engine.
fn engine_name(engine: EngineName) -> &'static str {
    if engine == EngineName::Redis { "Redis" } else { "MongoDB" }
}

fn refused(code: &str, message: impl Into<String>, field: FormField) -> FormRefusal {
    FormRefusal { code: code.to_owned(), message: message.into(), field }
}

/// Who and where a connection string reaches: the user and the hosts (for Redis the user name, host and port).
#[must_use]
pub fn identity_of(engine: EngineName, address: Option<&str>) -> Option<String> {
    let address = address?;
    if engine == EngineName::Redis {
        return redis_from_string(address)
            .ok()
            .map(|fields| format!("{}@{}:{}", fields.username, fields.host, fields.port));
    }
    let uri = uri_parts(address)?;
    let user = split_credentials(uri.credentials.as_deref()).user.unwrap_or_default();
    Some(format!("{user}@{}", uri.hosts))
}

/// The secret options a connection string names, with or without a value, in the order it names them.
fn secret_options_named(address: &str) -> Vec<&'static str> {
    let mut named: Vec<&'static str> = Vec::new();
    let mut add = |name: &'static str| {
        if !named.contains(&name) {
            named.push(name);
        }
    };
    for option in uri_parts(address).map(|uri| uri.options).unwrap_or_default() {
        let name = option_name(&option).to_lowercase();
        if let Some(secret) = SECRET_OPTION_NAMES.into_iter().find(|each| each.to_lowercase() == name) {
            add(secret);
        }
        if name == "authmechanismproperties"
            && decoded(option_value(&option)).split(',').any(|pair| starts_ignoring_case(pair, "AWS_SESSION_TOKEN:"))
        {
            add("AWS_SESSION_TOKEN");
        }
    }
    named
}

fn password_change(in_string: Option<&str>, typed: &str, kept: bool) -> SecretChange {
    if let Some(in_string) = in_string.filter(|value| !value.is_empty()) {
        return replace(in_string);
    }
    if !typed.is_empty() {
        return replace(&encode_password(typed));
    }
    if kept { SecretChange::Keep } else { SecretChange::Drop }
}

fn mongo_address(form: &ConnectionForm, saved: Option<&ConnectionView>) -> Result<Address, FormRefusal> {
    let written = js_trim(&form.connection_string);
    if !(starts_ignoring_case(written, "mongodb://") || starts_ignoring_case(written, "mongodb+srv://")) {
        return Err(refused(
            "connection.read-form/connection-string",
            form_text::MONGO_SCHEME,
            FormField::ConnectionString,
        ));
    }
    let Some(uri) = uri_parts(written).filter(|uri| !uri.hosts.is_empty()) else {
        return Err(refused("connection.read-form/connection-string", form_text::NO_HOST, FormField::ConnectionString));
    };
    let without = without_secrets(written, SecretsMode::Shown);
    let address = without.connection_string;
    let secrets = without.secrets;
    let user = split_credentials(uri.credentials.as_deref()).user.unwrap_or_default();
    let typed = js_trim(&form.password);
    if user.is_empty() && (secrets.password.is_some() || !typed.is_empty()) {
        return Err(refused("connection.read-form/no-user", form_text::NO_USER, FormField::Password));
    }
    let same = saved.filter(|saved| {
        identity_of(EngineName::Mongodb, saved.address.as_deref()) == identity_of(EngineName::Mongodb, Some(&address))
    });
    let mut secret_options = BTreeMap::new();
    for name in secret_options_named(&address) {
        let change = match secrets.options.get(name) {
            Some(value) => replace(value),
            None if same.is_some_and(|saved| saved.secrets.secret_options.iter().any(|each| each == name)) => {
                SecretChange::Keep
            }
            None => SecretChange::Drop,
        };
        secret_options.insert(name.to_owned(), change);
    }
    Ok(Address {
        password: password_change(secrets.password.as_deref(), typed, same.is_some_and(|saved| saved.secrets.password)),
        address,
        hosts: hosts_to_show(written),
        secret_options,
    })
}

fn redis_fields_of(form: &ConnectionForm) -> Result<RedisFields, FormRefusal> {
    if form.redis_mode == RedisMode::ConnectionString {
        return redis_from_string(&form.connection_string).map_err(|read| {
            let code = match read.reason {
                RedisStringReason::ConnectionString => "connection.read-form/connection-string",
                RedisStringReason::Port => "connection.read-form/port",
                RedisStringReason::Database => "connection.read-form/database",
            };
            refused(code, read.message, FormField::ConnectionString)
        });
    }
    let host = js_trim(&form.host);
    if host.is_empty() {
        return Err(refused("connection.read-form/host", form_text::HOST_MISSING, FormField::Host));
    }
    let port_text = js_trim(&form.port);
    let port = if port_text.is_empty() { Some(DEFAULT_REDIS_PORT) } else { port_number(port_text) };
    let Some(port) = port else {
        return Err(refused("connection.read-form/port", form_text::PORT, FormField::Port));
    };
    let database_text = js_trim(&form.database);
    let database = if database_text.is_empty() { Some(0) } else { database_number(database_text) };
    let Some(database) = database else {
        return Err(refused("connection.read-form/database", redis_text::database(database_text), FormField::Database));
    };
    Ok(RedisFields {
        host: host.to_owned(),
        port,
        username: js_trim(&form.username).to_owned(),
        password: String::new(),
        database,
        tls: false,
    })
}

fn redis_address(form: &ConnectionForm, saved: Option<&ConnectionView>) -> Result<Address, FormRefusal> {
    let fields = redis_fields_of(form)?;
    let address = redis_to_string(&RedisFields { password: String::new(), tls: form.tls.on, ..fields.clone() });
    let same = saved.is_some_and(|saved| {
        identity_of(EngineName::Redis, saved.address.as_deref()) == identity_of(EngineName::Redis, Some(&address))
            && saved.secrets.password
    });
    let host = if fields.host.contains(':') { format!("[{}]", fields.host) } else { fields.host.clone() };
    let in_string = (!fields.password.is_empty()).then(|| encode_password(&fields.password));
    Ok(Address {
        address,
        hosts: format!("{host}:{}", fields.port),
        password: password_change(in_string.as_deref(), js_trim(&form.password), same),
        secret_options: BTreeMap::new(),
    })
}

fn is_missing(files: &FileFacts, path: &str) -> bool {
    !path.is_empty() && files.missing.iter().any(|each| each == path)
}

struct ReadTls {
    tls: Option<TlsSettings>,
    key_password: SecretChange,
}

fn read_tls(form: &ConnectionForm, saved: Option<&ConnectionView>, files: &FileFacts) -> Result<ReadTls, FormRefusal> {
    if !form.tls.on {
        return Ok(ReadTls { tls: None, key_password: SecretChange::Drop });
    }
    let ca_file = js_trim(&form.tls.ca_file);
    let certificate_key_file = js_trim(&form.tls.certificate_key_file);
    if is_missing(files, ca_file) {
        return Err(refused(
            "connection.read-form/file-missing",
            form_text::ca_file_missing(ca_file),
            FormField::CaFile,
        ));
    }
    if is_missing(files, certificate_key_file) {
        return Err(refused(
            "connection.read-form/file-missing",
            form_text::certificate_missing(certificate_key_file),
            FormField::CertificateKeyFile,
        ));
    }
    let typed = js_trim(&form.tls.key_password);
    let key_password = if certificate_key_file.is_empty() {
        SecretChange::Drop
    } else if !typed.is_empty() {
        replace(typed)
    } else if saved.is_some_and(|saved| saved.secrets.key_password) {
        SecretChange::Keep
    } else {
        SecretChange::Drop
    };
    let text = |value: &str| (!value.is_empty()).then(|| value.to_owned());
    Ok(ReadTls {
        tls: Some(TlsSettings {
            ca_file: text(ca_file),
            certificate_key_file: text(certificate_key_file),
            allow_invalid_certificates: form.tls.allow_invalid_certificates.then_some(true),
            allow_invalid_hostnames: form.tls.allow_invalid_hostnames.then_some(true),
        }),
        key_password,
    })
}

/// The SSH section, read; its secrets follow in [`ssh_secrets`].
fn read_ssh(form: &ConnectionForm, files: &FileFacts) -> Result<Option<SshSettings>, FormRefusal> {
    if !form.ssh.on {
        return Ok(None);
    }
    let host = js_trim(&form.ssh.host);
    if host.is_empty() {
        return Err(refused("connection.read-form/ssh-host", form_text::SSH_HOST, FormField::SshHost));
    }
    let port_text = js_trim(&form.ssh.port);
    let port = if port_text.is_empty() { Some(22) } else { port_number(port_text) };
    let Some(port) = port else {
        return Err(refused("connection.read-form/ssh-port", form_text::SSH_PORT, FormField::SshPort));
    };
    let username = js_trim(&form.ssh.username);
    if username.is_empty() {
        return Err(refused("connection.read-form/ssh-username", form_text::SSH_USERNAME, FormField::SshUsername));
    }
    let private_key_file = js_trim(&form.ssh.private_key_file);
    let private_key = form.ssh.authentication == SshAuthentication::PrivateKey;
    if private_key && private_key_file.is_empty() {
        return Err(refused("connection.read-form/ssh-key", form_text::SSH_KEY, FormField::SshPrivateKey));
    }
    if private_key && is_missing(files, private_key_file) {
        return Err(refused(
            "connection.read-form/file-missing",
            form_text::private_key_missing(private_key_file),
            FormField::SshPrivateKey,
        ));
    }
    if form.engine == EngineName::Mongodb && starts_ignoring_case(js_trim(&form.connection_string), "mongodb+srv://") {
        return Err(refused(
            "connection.read-form/srv-through-ssh",
            form_text::SRV_THROUGH_SSH,
            FormField::ConnectionString,
        ));
    }
    Ok(Some(SshSettings {
        host: host.to_owned(),
        port,
        username: username.to_owned(),
        authentication: form.ssh.authentication,
        private_key_file: private_key.then(|| private_key_file.to_owned()),
    }))
}

struct SshSecrets {
    ssh_password: SecretChange,
    passphrase: SecretChange,
}

fn ssh_secrets(form: &ConnectionForm, ssh: Option<&SshSettings>, saved: Option<&ConnectionView>) -> SshSecrets {
    let before = saved.and_then(|saved| saved.saved.ssh.as_ref());
    let same = match (ssh, before) {
        (Some(ssh), Some(before)) => {
            before.host == ssh.host && before.port == ssh.port && before.username == ssh.username
        }
        _ => false,
    };
    let password = js_trim(&form.ssh.password);
    let passphrase = js_trim(&form.ssh.passphrase);
    let kept_password =
        if same && saved.is_some_and(|saved| saved.secrets.ssh_password) { SecretChange::Keep } else { replace("") };
    let kept_passphrase = if same && saved.is_some_and(|saved| saved.secrets.passphrase) {
        SecretChange::Keep
    } else {
        SecretChange::Drop
    };
    let authentication = ssh.map(|ssh| ssh.authentication);
    SshSecrets {
        ssh_password: if authentication != Some(SshAuthentication::Password) {
            SecretChange::Drop
        } else if !password.is_empty() {
            replace(password)
        } else {
            kept_password
        },
        passphrase: if authentication != Some(SshAuthentication::PrivateKey) {
            SecretChange::Drop
        } else if !passphrase.is_empty() {
            replace(passphrase)
        } else {
            kept_passphrase
        },
    }
}

/// Feature: connection.read-form — the settings of a connection from the form, the saved connection (with which
/// secrets it has) and what is known of the files the form names; or the first refusal in the order of the form.
///
/// # Errors
///
/// The first refusal in the order of the form.
pub fn connection_from_form(form: &ConnectionForm, saved: Option<&ConnectionView>, files: &FileFacts) -> FormResult {
    let address =
        if form.engine == EngineName::Mongodb { mongo_address(form, saved)? } else { redis_address(form, saved)? };
    let mongo = form.engine == EngineName::Mongodb;
    let queries_folder = if mongo { js_trim(&form.queries_folder) } else { "" };
    if is_missing(files, queries_folder) {
        return Err(refused(
            "connection.read-form/file-missing",
            form_text::queries_folder_missing(queries_folder),
            FormField::QueriesFolder,
        ));
    }
    let tls = read_tls(form, saved, files)?;
    let ssh = read_ssh(form, files)?;
    let linked = if mongo && form.oplog.on { js_trim(&form.oplog.connection) } else { "" };
    if mongo && form.oplog.on && linked.is_empty() {
        return Err(refused(
            "connection.read-form/no-linked-connection",
            form_text::NO_LINKED_CONNECTION,
            FormField::LinkedConnection,
        ));
    }
    let folder = js_trim(&form.folder);
    let SshSecrets { ssh_password, passphrase } = ssh_secrets(form, ssh.as_ref(), saved);
    let name = js_trim(&form.name);
    Ok(ConnectionDraft {
        name: if !name.is_empty() {
            name.to_owned()
        } else if address.hosts.is_empty() {
            engine_name(form.engine).to_owned()
        } else {
            address.hosts.clone()
        },
        engine: form.engine,
        address: address.address,
        hosts: address.hosts,
        password: address.password,
        secret_options: address.secret_options,
        key_password: tls.key_password,
        ssh_password,
        passphrase,
        tls: tls.tls,
        ssh,
        folder: (!folder.is_empty()).then(|| folder.to_owned()),
        color: form.color.clone(),
        read_only: form.read_only,
        queries_folder: (!queries_folder.is_empty()).then(|| queries_folder.to_owned()),
        publishes_to: (!linked.is_empty()).then(|| ConnectionId::from(linked)),
        oplog: if mongo { form.oplog.settings.clone() } else { None },
    })
}

#[cfg(test)]
mod connection_read_form {
    use super::*;
    use crate::connection::testing::{
        assert_json, assert_match, form_json, form_of, merged, mongo_connection, redis_connection, secrets,
    };
    use crate::connection::types::{FileFacts, no_file_missing};
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;

    fn form(engine: &str, overrides: Json) -> ConnectionForm {
        form_of(engine, &overrides)
    }

    fn read(form: &ConnectionForm, saved: Option<&ConnectionView>, facts: &FileFacts) -> Json {
        match connection_from_form(form, saved, facts) {
            Ok(draft) => json!({ "kind": "read", "draft": to_json(&draft) }),
            Err(refusal) => to_json(&refusal),
        }
    }

    #[track_caller]
    fn draft_of(form: &ConnectionForm, saved: Option<&ConnectionView>) -> Json {
        let read = read(form, saved, &no_file_missing());
        assert_eq!(read["kind"], "read", "{read}");
        read["draft"].clone()
    }

    fn ssh_on(more: Json) -> Json {
        let ssh = form_json(&form_of("mongodb", &json!({})))["ssh"].clone();
        merged(merged(ssh, &json!({ "on": true, "host": "bastion", "username": "me" })), &more)
    }

    fn tls_of(more: Json) -> Json {
        merged(form_json(&form_of("mongodb", &json!({})))["tls"].clone(), &more)
    }

    fn missing(path: &str) -> FileFacts {
        FileFacts { missing: vec![path.to_owned()] }
    }

    #[test]
    fn names_a_new_mongodb_connection_after_its_hosts_and_takes_the_password_out_of_the_string() {
        let draft = draft_of(&form("mongodb", json!({ "connectionString": " mongodb://u:p@a:1,b:2/db " })), None);
        assert_eq!(draft["name"], "a:1,b:2");
        assert_eq!(draft["address"], "mongodb://u@a:1,b:2/db");
        assert_json(&draft["password"], &json!({ "kind": "replace", "value": "p" }));
    }

    #[test]
    fn names_a_connection_after_its_hosts_whatever_the_password_holds() {
        let slash = draft_of(&form("mongodb", json!({ "connectionString": "mongodb://u:pa/ss@h:27017" })), None);
        assert_eq!(slash["name"], "h:27017");
        assert_eq!(slash["hosts"], "h:27017");
        assert_eq!(slash["address"], "mongodb://u@h:27017");
        assert_json(&slash["password"], &json!({ "kind": "replace", "value": "pa/ss" }));
        let redis = draft_of(
            &form("redis", json!({ "redisMode": "connection-string", "connectionString": "redis://:p@ss@cache:6379" })),
            None,
        );
        assert_eq!(redis["name"], "cache:6379");
        assert_eq!(redis["address"], "redis://cache");
        assert_json(&redis["password"], &json!({ "kind": "replace", "value": "p%40ss" }));
    }

    #[test]
    fn names_a_connection_after_its_engine_when_it_has_no_hosts_to_show() {
        let draft = draft_of(&form("mongodb", json!({ "connectionString": "mongodb://u:p@h:port" })), None);
        assert_eq!(draft["name"], "MongoDB");
        assert_eq!(draft["hosts"], "");
    }

    #[test]
    fn keeps_the_saved_password_while_the_user_and_the_hosts_are_those_saved() {
        let saved = mongo_connection(&json!({}));
        let same = form("mongodb", json!({ "name": "Local", "connectionString": "mongodb://ada@db1:27017/app" }));
        assert_json(&draft_of(&same, Some(&saved))["password"], &json!({ "kind": "keep" }));
        let other = form("mongodb", json!({ "name": "Local", "connectionString": "mongodb://ada@db1:27017/other" }));
        assert_json(&draft_of(&other, Some(&saved))["password"], &json!({ "kind": "keep" }));
    }

    #[test]
    fn drops_the_saved_password_when_a_host_changes_and_replaces_it_when_one_is_typed() {
        let saved = mongo_connection(&json!({}));
        let moved = form("mongodb", json!({ "connectionString": "mongodb://ada@db2:27017/app" }));
        assert_json(&draft_of(&moved, Some(&saved))["password"], &json!({ "kind": "drop" }));
        let typed = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app", "password": "n3w" }));
        assert_json(&draft_of(&typed, Some(&saved))["password"], &json!({ "kind": "replace", "value": "n3w" }));
        let encoded = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app", "password": "p@ss" }));
        assert_json(&draft_of(&encoded, Some(&saved))["password"], &json!({ "kind": "replace", "value": "p%40ss" }));
    }

    #[test]
    fn keeps_a_secret_option_left_empty_and_drops_one_that_is_removed() {
        let with_proxy = mongo_connection(&json!({
            "address": "mongodb://ada@db1:27017/app?proxyPassword=",
            "secrets": secrets(&json!({ "connectionString": true, "password": true, "secretOptions": ["proxyPassword"] })),
        }));
        let kept = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app?proxyPassword=" }));
        assert_json(
            &draft_of(&kept, Some(&with_proxy))["secretOptions"],
            &json!({ "proxyPassword": { "kind": "keep" } }),
        );
        let removed = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app" }));
        assert_json(&draft_of(&removed, Some(&with_proxy))["secretOptions"], &json!({}));
        let typed = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app?proxyPassword=pp" }));
        let draft = draft_of(&typed, Some(&with_proxy));
        assert_json(&draft["secretOptions"], &json!({ "proxyPassword": { "kind": "replace", "value": "pp" } }));
        assert_eq!(draft["address"], "mongodb://ada@db1:27017/app?proxyPassword=");
    }

    #[test]
    fn refuses_what_is_not_a_mongodb_connection_string() {
        assert_json(
            &read(&form("mongodb", json!({ "connectionString": "localhost:27017" })), None, &no_file_missing()),
            &json!({
                "kind": "refused",
                "code": "connection.read-form/connection-string",
                "message": "The connection string must start with mongodb:// or mongodb+srv://",
                "field": "connection-string",
            }),
        );
        assert_match(
            &read(&form("mongodb", json!({ "connectionString": "mongodb:///db" })), None, &no_file_missing()),
            &json!({ "code": "connection.read-form/connection-string", "message": "The connection string has no host" }),
        );
    }

    #[test]
    fn refuses_a_password_with_no_user() {
        let form = form("mongodb", json!({ "connectionString": "mongodb://db1/app", "password": "x" }));
        assert_json(
            &read(&form, None, &no_file_missing()),
            &json!({
                "kind": "refused",
                "code": "connection.read-form/no-user",
                "message": "Write the user in the connection string: mongodb://user@host",
                "field": "password",
            }),
        );
    }

    #[test]
    fn refuses_a_mongodb_srv_string_through_an_ssh_tunnel() {
        let form = form(
            "mongodb",
            json!({ "connectionString": "mongodb+srv://c0.example.net/app", "ssh": ssh_on(json!({})) }),
        );
        assert_match(
            &read(&form, None, &no_file_missing()),
            &json!({
                "code": "connection.read-form/srv-through-ssh",
                "message": "A mongodb+srv:// connection string can not go through an SSH tunnel: use the mongodb://host:port form of one of the servers.",
                "field": "connection-string",
            }),
        );
    }

    #[test]
    fn writes_the_redis_connection_string_from_the_fields_tls_from_the_checkbox() {
        let form = form(
            "redis",
            json!({ "host": "cache", "port": "6379", "password": "s3cret", "database": "2", "tls": tls_of(json!({ "on": true })) }),
        );
        let draft = draft_of(&form, None);
        assert_eq!(draft["address"], "rediss://cache/2");
        assert_json(&draft["password"], &json!({ "kind": "replace", "value": "s3cret" }));
        assert_eq!(draft["name"], "cache:6379");
        assert_json(&draft["tls"], &json!({}));
    }

    #[test]
    fn reads_a_redis_connection_string_its_password_included_with_tls_from_the_checkbox() {
        let form = form(
            "redis",
            json!({ "redisMode": "connection-string", "connectionString": "rediss://:s3cret@cache:6380/2" }),
        );
        let draft = draft_of(&form, None);
        assert_eq!(draft["address"], "redis://cache:6380/2");
        assert_json(&draft["password"], &json!({ "kind": "replace", "value": "s3cret" }));
    }

    #[test]
    fn keeps_the_saved_redis_password_while_the_user_name_host_and_port_stay_and_drops_it_otherwise() {
        let cache =
            redis_connection(&json!({ "secrets": secrets(&json!({ "connectionString": true, "password": true })) }));
        let same = form("redis", json!({ "host": "cache", "port": "6379" }));
        assert_json(&draft_of(&same, Some(&cache))["password"], &json!({ "kind": "keep" }));
        let other_port = form("redis", json!({ "host": "cache", "port": "6380" }));
        assert_json(&draft_of(&other_port, Some(&cache))["password"], &json!({ "kind": "drop" }));
    }

    #[test]
    fn refuses_the_redis_fields_that_are_not_numbers_or_are_missing() {
        let facts = no_file_missing();
        assert_match(
            &read(&form("redis", json!({ "port": "0" })), None, &facts),
            &json!({ "code": "connection.read-form/port", "message": "The port must be a number from 1 to 65535", "field": "port" }),
        );
        assert_match(
            &read(&form("redis", json!({ "database": "a" })), None, &facts),
            &json!({ "code": "connection.read-form/database", "message": "The database must be a number from 0: a", "field": "database" }),
        );
        assert_match(
            &read(&form("redis", json!({ "host": " " })), None, &facts),
            &json!({ "code": "connection.read-form/host", "message": "The host is missing", "field": "host" }),
        );
        let bad_string = form("redis", json!({ "redisMode": "connection-string", "connectionString": "http://cache" }));
        assert_match(
            &read(&bad_string, None, &facts),
            &json!({ "code": "connection.read-form/connection-string", "field": "connection-string" }),
        );
    }

    #[test]
    fn asks_for_the_private_key_file_of_an_ssh_tunnel_with_port_22_when_it_is_empty() {
        let ssh = ssh_on(json!({ "port": "", "authentication": "private-key" }));
        assert_match(
            &read(&form("mongodb", json!({ "ssh": ssh })), None, &no_file_missing()),
            &json!({ "code": "connection.read-form/ssh-key", "message": "Choose the private key file", "field": "ssh-private-key" }),
        );
        let with_key = form("mongodb", json!({ "ssh": merged(ssh, &json!({ "privateKeyFile": "C:\\keys\\id" })) }));
        assert_json(
            &draft_of(&with_key, None)["ssh"],
            &json!({ "host": "bastion", "port": 22, "username": "me", "authentication": "private-key", "privateKeyFile": "C:\\keys\\id" }),
        );
    }

    #[test]
    fn refuses_ssh_fields_that_are_missing_in_the_order_of_the_form() {
        let facts = no_file_missing();
        let missing_host = form("mongodb", json!({ "ssh": ssh_on(json!({ "host": "" })) }));
        assert_match(&read(&missing_host, None, &facts), &json!({ "code": "connection.read-form/ssh-host" }));
        let bad_port = form("mongodb", json!({ "ssh": ssh_on(json!({ "port": "99999" })) }));
        assert_match(&read(&bad_port, None, &facts), &json!({ "code": "connection.read-form/ssh-port" }));
        let no_user = form("mongodb", json!({ "ssh": ssh_on(json!({ "username": "" })) }));
        assert_match(&read(&no_user, None, &facts), &json!({ "code": "connection.read-form/ssh-username" }));
    }

    #[test]
    fn drops_the_ssh_password_for_another_server_saving_it_as_empty() {
        let tunnel = mongo_connection(&json!({
            "ssh": { "host": "bastion", "port": 22, "username": "me", "authentication": "password" },
            "secrets": secrets(&json!({ "connectionString": true, "password": true, "sshPassword": true })),
        }));
        let same =
            form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app", "ssh": ssh_on(json!({})) }));
        assert_json(&draft_of(&same, Some(&tunnel))["sshPassword"], &json!({ "kind": "keep" }));
        let other = form(
            "mongodb",
            json!({ "connectionString": "mongodb://ada@db1:27017/app", "ssh": ssh_on(json!({ "host": "bastion2" })) }),
        );
        assert_json(&draft_of(&other, Some(&tunnel))["sshPassword"], &json!({ "kind": "replace", "value": "" }));
        let off = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app" }));
        let draft = draft_of(&off, Some(&tunnel));
        assert_json(&draft["sshPassword"], &json!({ "kind": "drop" }));
        assert!(draft.get("ssh").is_none());
    }

    #[test]
    fn gives_no_tls_settings_and_no_refusal_while_tls_is_off() {
        let form = form("mongodb", json!({ "tls": tls_of(json!({ "caFile": "C:\\missing.pem" })) }));
        let read = read(&form, None, &missing("C:\\missing.pem"));
        assert_eq!(read["kind"], "read");
        assert!(read["draft"].get("tls").is_none());
        assert_json(&read["draft"]["keyPassword"], &json!({ "kind": "drop" }));
    }

    #[test]
    fn keeps_tls_on_without_any_file_and_refuses_a_file_that_does_not_exist() {
        let on = tls_of(json!({ "on": true }));
        assert_json(&draft_of(&form("mongodb", json!({ "tls": on })), None)["tls"], &json!({}));
        let absent = form("mongodb", json!({ "tls": merged(on, &json!({ "caFile": "C:\\missing.pem" })) }));
        assert_json(
            &read(&absent, None, &missing("C:\\missing.pem")),
            &json!({
                "kind": "refused",
                "code": "connection.read-form/file-missing",
                "message": "The CA certificate file does not exist: C:\\missing.pem",
                "field": "ca-file",
            }),
        );
    }

    #[test]
    fn keeps_the_key_password_while_a_client_certificate_is_set_and_drops_it_without_one() {
        let with_key = mongo_connection(&json!({
            "secrets": secrets(&json!({ "connectionString": true, "password": true, "keyPassword": true })),
        }));
        let tls = tls_of(json!({ "on": true, "certificateKeyFile": "client.pem" }));
        let kept = form("mongodb", json!({ "connectionString": "mongodb://ada@db1:27017/app", "tls": tls }));
        assert_json(&draft_of(&kept, Some(&with_key))["keyPassword"], &json!({ "kind": "keep" }));
        let no_certificate = form(
            "mongodb",
            json!({
                "connectionString": "mongodb://ada@db1:27017/app",
                "tls": merged(tls, &json!({ "certificateKeyFile": "", "keyPassword": "kp" })),
            }),
        );
        assert_json(&draft_of(&no_certificate, Some(&with_key))["keyPassword"], &json!({ "kind": "drop" }));
    }

    #[test]
    fn asks_for_the_redis_connection_when_redis_oplog_is_on_and_keeps_what_is_published() {
        let settings = json!({ "channelPrefix": "app" });
        let none = form("mongodb", json!({ "oplog": { "on": true, "connection": "", "settings": settings } }));
        assert_match(
            &read(&none, None, &no_file_missing()),
            &json!({ "code": "connection.read-form/no-linked-connection", "message": "Choose the Redis connection", "field": "linked-connection" }),
        );
        let off = form("mongodb", json!({ "oplog": { "on": false, "connection": "c-cache", "settings": settings } }));
        let draft = draft_of(&off, None);
        assert!(draft.get("publishesTo").is_none());
        assert_json(&draft["oplog"], &settings);
    }

    #[test]
    fn refuses_a_queries_folder_that_does_not_exist_and_trims_every_text() {
        let form = form(
            "mongodb",
            json!({ "queriesFolder": " D:\\queries ", "folder": " Work ", "name": " Local ", "color": "red" }),
        );
        assert_match(
            &read(&form, None, &missing("D:\\queries")),
            &json!({
                "code": "connection.read-form/file-missing",
                "message": "The queries folder does not exist: D:\\queries",
                "field": "queries-folder",
            }),
        );
        assert_match(
            &draft_of(&form, None),
            &json!({ "name": "Local", "folder": "Work", "queriesFolder": "D:\\queries", "color": "red" }),
        );
    }
}
