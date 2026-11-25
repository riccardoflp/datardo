//! Ported from `src/features/connection/importing/notes.ts`
//! What a connection read from a file does beyond its name and its host (`connection.import`): which safeguards it
//! turns off and where else it connects. The import shows these before anything is saved, since the file may come
//! from someone else (T5). No password is ever part of them.

use crate::connection::redis_string::redis_from_string;
use crate::connection::string_secrets::{decoded, option_name, option_value, uri_parts};
use crate::connection::text::{InvalidWhat, transfer_text};
use crate::connection::types::FileConnection;
use datardo_shared::engine_request::EngineName;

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
/// connection string; **proxy <host>[:<port>]**; **SSH <user>@<host>[:<port>]**, the port only when it is not 22;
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
