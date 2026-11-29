//! Ported from `src/features/connection/read-list.ts`
//! Feature: connection.read-list — a text with one connection string per line, of either engine, with or without a
//! name: `Production = mongodb+srv://…`, `"Cache": rediss://…`, `mongodb://localhost:27017/app`.

use super::redis_string::redis_from_string;
use super::string_secrets::{decoded, option_name, option_value, split_credentials, uri_parts};
use super::text::file_text;
use super::tls_in_uri::{UriTls, tls_from_uri};
use super::types::{FileAuth, FileConnection, FileConnections, FileFormat, hosts_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::js::{is_js_space, js_trim};

const MECHANISMS_WITHOUT_PASSWORD: [&str; 4] = ["MONGODB-X509", "GSSAPI", "MONGODB-AWS", "MONGODB-OIDC"];

/// Whether a text starts with a prefix, ignoring the case of ASCII letters.
pub(crate) fn starts_ignoring_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// The engine of a connection string by its scheme, in any case; `None` for another scheme.
#[must_use]
pub fn engine_of_string(connection_string: &str) -> Option<EngineName> {
    if starts_ignoring_case(connection_string, "mongodb://")
        || starts_ignoring_case(connection_string, "mongodb+srv://")
    {
        return Some(EngineName::Mongodb);
    }
    (starts_ignoring_case(connection_string, "redis://") || starts_ignoring_case(connection_string, "rediss://"))
        .then_some(EngineName::Redis)
}

/// Whether a connection string of the engine has a host right after its scheme.
#[must_use]
pub fn has_host(engine: EngineName, connection_string: &str) -> bool {
    if engine_of_string(connection_string) != Some(engine) {
        return false;
    }
    if engine == EngineName::Redis {
        return redis_from_string(connection_string).is_ok();
    }
    let hosts = uri_parts(connection_string).map(|uri| uri.hosts).unwrap_or_default();
    !hosts.is_empty() && !hosts.starts_with([',', ':'])
}

/// The name of a connection that has none: the host part of its connection string, credentials left out, as
/// `connection.string-secrets` reads it (for Redis the host and the port, `cache:6379`); `MongoDB` or `Redis` when it
/// has no hosts to show.
#[must_use]
pub fn host_of(engine: EngineName, connection_string: &str) -> String {
    let hosts = hosts_of(engine, connection_string);
    if !hosts.is_empty() {
        return hosts;
    }
    if engine == EngineName::Redis { "Redis" } else { "MongoDB" }.to_owned()
}

/// Whether a connection string has a user without a password, and needs one.
#[must_use]
pub fn lacks_password(engine: EngineName, connection_string: &str) -> bool {
    if engine == EngineName::Redis {
        return redis_from_string(connection_string)
            .is_ok_and(|fields| !fields.username.is_empty() && fields.password.is_empty());
    }
    let uri = uri_parts(connection_string);
    let credentials = split_credentials(uri.as_ref().and_then(|uri| uri.credentials.as_deref()));
    let has_user = credentials.user.as_ref().is_some_and(|user| !user.is_empty());
    let has_password = credentials.password.as_ref().is_some_and(|password| !password.is_empty());
    if !has_user || has_password {
        return false;
    }
    let mechanism = uri
        .as_ref()
        .and_then(|uri| uri.options.iter().find(|option| option_name(option).to_lowercase() == "authmechanism"))
        .map_or("", String::as_str);
    !MECHANISMS_WITHOUT_PASSWORD.contains(&decoded(option_value(mechanism)).to_uppercase().as_str())
}

/// The notes about what is missing: **no password**, **no SSH password**.
#[must_use]
pub fn missing_notes(connection: &FileConnection) -> Vec<String> {
    let mut notes = Vec::new();
    if lacks_password(connection.engine, &connection.connection_string) {
        notes.push(file_text::NO_PASSWORD.to_owned());
    }
    if connection
        .ssh
        .as_ref()
        .is_some_and(|ssh| ssh.auth == FileAuth::Password && ssh.password.as_deref().unwrap_or("").is_empty())
    {
        notes.push(file_text::NO_SSH_PASSWORD.to_owned());
    }
    notes
}

/// Where the first scheme of a line starts, as `line.search(/(mongodb(\+srv)?|rediss?):\/\//i)` finds it.
fn scheme_at(line: &str) -> Option<usize> {
    line.char_indices().map(|(at, _)| at).find(|at| {
        let rest = line.get(*at..).unwrap_or("");
        ["mongodb://", "mongodb+srv://", "redis://", "rediss://"]
            .iter()
            .any(|scheme| starts_ignoring_case(rest, scheme))
    })
}

fn connection_of_line(line: &str, comment: Option<&str>) -> Option<FileConnection> {
    let at = scheme_at(line)?;
    let rest = line.get(at..).unwrap_or("");
    let first = rest.split(is_js_space).next().unwrap_or("");
    let written = first.trim_end_matches(['"', '\'', '`', ',', ';']);
    let engine = engine_of_string(written)?;
    if !has_host(engine, written) {
        return None;
    }
    let before = line.get(..at).unwrap_or("");
    let named = before
        .trim_end_matches(|character: char| is_js_space(character) || "=:,;|\"'`".contains(character))
        .trim_start_matches(['"', '\'', '`']);
    let named = js_trim(named);
    let name = if named.is_empty() {
        comment.map_or_else(|| host_of(engine, written), str::to_owned)
    } else {
        named.to_owned()
    };
    let mut connection = if engine == EngineName::Redis {
        let mut connection = FileConnection::new(&name, engine, written);
        if starts_ignoring_case(written, "rediss:") {
            connection.tls = Some(UriTls::default());
        }
        connection
    } else {
        let out = tls_from_uri(written);
        let mut connection = FileConnection::new(&name, engine, &out.connection_string);
        connection.tls = out.tls;
        connection
    };
    connection.notes = missing_notes(&connection);
    Some(connection)
}

/// The name a `//` comment gives the line right below it: its text, trimmed; none when it is empty.
fn comment_name(line: &str) -> Option<String> {
    let named = js_trim(line.get(2..).unwrap_or(""));
    (!named.is_empty()).then(|| named.to_owned())
}

/// Feature: connection.read-list — the connections of the lines, and how many lines were not one. A `//` comment
/// names the line right below it when that line has no name of its own; anything else in between forgets it.
#[must_use]
pub fn connections_from_list(text: &str) -> FileConnections {
    let mut connections = Vec::new();
    let mut skipped = 0;
    let mut comment: Option<String> = None;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let line = js_trim(raw);
        let above = comment.take();
        if line.starts_with("//") {
            comment = comment_name(line);
        }
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        match connection_of_line(line, above.as_deref()) {
            None => skipped += 1,
            Some(connection) => connections.push(connection),
        }
    }
    FileConnections { format: FileFormat::List, connections, skipped }
}

#[cfg(test)]
mod connection_read_list {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;

    fn names(lines: &[&str]) -> Vec<String> {
        connections_from_list(&lines.join("\n")).connections.into_iter().map(|each| each.name).collect()
    }

    #[test]
    fn reads_names_quotes_and_separators() {
        let read = connections_from_list(
            &[
                "\u{feff}mongodb://localhost:27017/app",
                "Production = mongodb+srv://ada:pw@cluster0.x.mongodb.net/shop?retryWrites=true",
                "\"Quoted Name\" = \"mongodb://h1:27017/db\",",
                "'Single': mongodb://h2/db;",
                "Tabbed\tmongodb://h3/db",
                "# a comment",
                "",
                "// another",
            ]
            .join("\r\n"),
        );
        assert_eq!(read.skipped, 0);
        let read: Vec<(String, EngineName, String)> =
            read.connections.into_iter().map(|each| (each.name, each.engine, each.connection_string)).collect();
        let expected = [
            ("localhost:27017", "mongodb://localhost:27017/app"),
            ("Production", "mongodb+srv://ada:pw@cluster0.x.mongodb.net/shop?retryWrites=true"),
            ("Quoted Name", "mongodb://h1:27017/db"),
            ("Single", "mongodb://h2/db"),
            ("Tabbed", "mongodb://h3/db"),
        ]
        .map(|(name, text)| (name.to_owned(), EngineName::Mongodb, text.to_owned()));
        assert_eq!(read, expected);
    }

    #[test]
    fn names_a_line_after_the_comment_right_above_it_and_only_that_line() {
        assert_eq!(names(&["// Production", "mongodb+srv://ada@cluster0.x.mongodb.net/shop"]), ["Production"]);
        let sessions = connections_from_list("// Sessions\nrediss://cache.example.com:6380/2").connections;
        assert_eq!(
            sessions.first().map(|each| (each.engine, each.name.as_str())),
            Some((EngineName::Redis, "Sessions"))
        );
        assert_eq!(names(&["// Reports", "Main = mongodb://r1/db"]), ["Main"]);
        assert_eq!(names(&["// Old", "", "mongodb://h1/db"]), ["h1"]);
        assert_eq!(names(&["//", "mongodb://h2/db"]), ["h2"]);
        assert_eq!(names(&["// A", "// B", "mongodb://h3/db"]), ["B"]);
        assert_eq!(names(&["// A", "# note", "mongodb://h4/db"]), ["h4"]);
        assert_eq!(names(&["// A", "not a connection", "mongodb://h5/db"]), ["h5"]);
    }

    #[test]
    fn skips_and_counts_what_is_not_a_connection() {
        assert_eq!(connections_from_list("not a connection\nmongodb:// broken").skipped, 2);
        assert_match(&connections_from_list("redis://cache/orders"), &json!({ "connections": [], "skipped": 1 }));
    }

    #[test]
    fn moves_the_tls_files_out_and_notes_a_missing_password() {
        assert_json(
            &connections_from_list("Secure = mongodb://ada@h/db?tls=true&tlsCAFile=%2Fca.pem").connections,
            &json!([{
                "name": "Secure",
                "engine": "mongodb",
                "connectionString": "mongodb://ada@h/db",
                "tls": { "caFile": "/ca.pem" },
                "notes": ["no password"],
            }]),
        );
        let x509 = connections_from_list("X = mongodb://CN=me@h/?authMechanism=MONGODB-X509").connections;
        assert_eq!(x509.first().map(|each| each.notes.clone()), Some(Vec::new()));
    }

    #[test]
    fn reads_redis_lines() {
        let read = connections_from_list("Cache = redis://:s3cret@cache:6379/2\nrediss://ada@cache.example.com:6380");
        let read: Json = to_json(&read.connections);
        assert_json(
            &read,
            &json!([
                { "name": "Cache", "engine": "redis", "connectionString": "redis://:s3cret@cache:6379/2", "notes": [] },
                {
                    "name": "cache.example.com:6380",
                    "engine": "redis",
                    "connectionString": "rediss://ada@cache.example.com:6380",
                    "tls": {},
                    "notes": ["no password"],
                },
            ]),
        );
    }
}
