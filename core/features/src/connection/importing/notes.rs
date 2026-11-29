//! Ported from `src/features/connection/importing/notes.ts`
//! What a connection read from a file does beyond its name and its host (`connection.import`): which safeguards it
//! turns off and where else it connects. The import shows these before anything is saved, since the file may come
//! from someone else (T5). No password is ever part of them.

use crate::connection::redis_string::redis_from_string;
use crate::connection::string_secrets::{decoded, option_name, option_value, uri_parts};
use crate::connection::text::{InvalidWhat, transfer_text};
use crate::connection::types::FileConnection;
use datardo_shared::engine_request::EngineName;
use datardo_shared::js::decode_uri_component;

/// The value of an option of a connection string, decoded; `None` when the string does not have it.
fn option_of(connection_string: &str, name: &str) -> Option<String> {
    let uri = uri_parts(connection_string)?;
    let option = uri.options.iter().find(|each| option_name(each).to_lowercase() == name)?;
    Some(decoded(option_value(option)))
}

fn is_true(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.to_lowercase() == "true")
}

/// The proxy a MongoDB connection string goes through, as `<host>[:<port>]`.
fn proxy_of(connection: &FileConnection) -> Option<String> {
    if connection.engine != EngineName::Mongodb {
        return None;
    }
    let host = option_of(&connection.connection_string, "proxyhost").filter(|host| !host.is_empty())?;
    let port = option_of(&connection.connection_string, "proxyport").filter(|port| !port.is_empty());
    Some(port.map_or_else(|| host.clone(), |port| format!("{host}:{port}")))
}

/// The ways to sign in that send the password as it is, or the machine's own credentials (cloud credentials, a
/// ticket), to the host of the file.
const MECHANISMS_SAID: [&str; 4] = ["PLAIN", "MONGODB-AWS", "MONGODB-OIDC", "GSSAPI"];

/// The way a MongoDB connection string signs in, when it is one of [`MECHANISMS_SAID`], in capitals.
fn mechanism_said(connection: &FileConnection) -> Option<String> {
    if connection.engine != EngineName::Mongodb {
        return None;
    }
    let mechanism = option_of(&connection.connection_string, "authmechanism")?.to_uppercase();
    MECHANISMS_SAID.contains(&mechanism.as_str()).then_some(mechanism)
}

/// Whether a path, percent-decoded, is a file on another machine (`\\server\share\…`, `//server/share/…`): reading it
/// signs in to that machine on Windows.
fn is_network_path(path: &str) -> bool {
    let rest = path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//"));
    rest.and_then(|rest| rest.chars().next()).is_some_and(|first| first != '\\' && first != '/')
}

/// The key files of a connection that are on another machine, percent-decoded, each once: the CA certificate and the
/// client certificate of the TLS settings, `tlsCAFile` and `tlsCertificateKeyFile` left in the connection string, and
/// the private key of the SSH tunnel.
fn network_files(connection: &FileConnection) -> Vec<String> {
    let tls = connection.tls.as_ref();
    let in_string = |name: &str| {
        if connection.engine == EngineName::Mongodb { option_of(&connection.connection_string, name) } else { None }
    };
    let path = |written: &str| decode_uri_component(written).unwrap_or_else(|| written.to_owned());
    let files = [
        tls.and_then(|tls| tls.ca_file.as_deref()).map(path),
        tls.and_then(|tls| tls.certificate_key_file.as_deref()).map(path),
        in_string("tlscafile"),
        in_string("tlscertificatekeyfile"),
        connection.ssh.as_ref().and_then(|ssh| ssh.private_key_file.as_deref()).map(path),
    ];
    let mut found: Vec<String> = Vec::new();
    for file in files.into_iter().flatten().filter(|file| is_network_path(file)) {
        if !found.contains(&file) {
            found.push(file);
        }
    }
    found
}

/// The Redis server the writes of a MongoDB connection would be published to, as `<host>:<port>`; `None` when
/// unread.
fn oplog_host(connection: &FileConnection, all: &[FileConnection]) -> Option<String> {
    let oplog = connection.oplog.as_ref()?;
    let linked = oplog.connection.as_ref().and_then(|id| all.iter().find(|each| each.id.as_ref() == Some(id)));
    let address = linked.map(|linked| &linked.connection_string).or(oplog.url.as_ref())?;
    let fields = redis_from_string(address).ok().filter(|fields| !fields.host.is_empty())?;
    Some(format!("{}:{}", fields.host, fields.port))
}

/// What the connection does beyond its host, in this order and each only when it applies: **TLS**; **invalid
/// certificates allowed** and **invalid host names allowed**, from the TLS settings or from the options left in the
/// connection string; **proxy <host>[:<port>]**; **signs in with <mechanism>** for `PLAIN`, `MONGODB-AWS`,
/// `MONGODB-OIDC` and `GSSAPI`; **reads <path>** for each key file on another machine; **SSH <user>@<host>[:<port>]**,
/// the port only when it is not 22;
/// **redis-oplog → <host>:<port>**; **no undo history**; **queries folder <path>**.
#[must_use]
pub fn security_notes(connection: &FileConnection, all: &[FileConnection]) -> Vec<String> {
    let option = |name: &str| is_true(option_of(&connection.connection_string, name).as_deref());
    let insecure = connection.engine == EngineName::Mongodb && option("tlsinsecure");
    let tls = connection.tls.as_ref();
    let certificates = tls.is_some_and(|tls| tls.allow_invalid_certificates == Some(true))
        || insecure
        || option("tlsallowinvalidcertificates");
    let host_names = tls.is_some_and(|tls| tls.allow_invalid_hostnames == Some(true))
        || insecure
        || option("tlsallowinvalidhostnames");
    let mut notes = Vec::new();
    if tls.is_some() {
        notes.push(transfer_text::TLS.to_owned());
    }
    if certificates {
        notes.push(transfer_text::invalid_allowed(InvalidWhat::Certificates));
    }
    if host_names {
        notes.push(transfer_text::invalid_allowed(InvalidWhat::HostNames));
    }
    if let Some(proxy) = proxy_of(connection) {
        notes.push(transfer_text::proxy(&proxy));
    }
    if let Some(mechanism) = mechanism_said(connection) {
        notes.push(transfer_text::signs_in_with(&mechanism));
    }
    notes.extend(network_files(connection).iter().map(|file| transfer_text::reads(file)));
    if let Some(ssh) = &connection.ssh {
        let port = match ssh.port {
            None | Some(22) => String::new(),
            Some(port) => format!(":{port}"),
        };
        notes.push(transfer_text::ssh(&ssh.username, &format!("{}{port}", ssh.host)));
    }
    if connection.oplog.is_some() {
        notes.push(transfer_text::redis_oplog(oplog_host(connection, all).as_deref()));
    }
    if connection.no_history == Some(true) {
        notes.push(transfer_text::NO_UNDO_HISTORY.to_owned());
    }
    if let Some(folder) = &connection.queries_folder {
        notes.push(transfer_text::queries_folder(folder));
    }
    notes
}
