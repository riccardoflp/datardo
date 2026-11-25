//! Ported from `src/features/connection/redis-string.ts`
//! Feature: connection.redis-string — how a `redis://` or `rediss://` connection string becomes the fields of a Redis
//! connection, and the fields a connection string.

use super::string_secrets::{decoded, scheme_length};
use super::text::redis_text;
use crate::javascript::{decode_uri_component, encode_uri_component, is_integer, number_of_text};
use datardo_shared::connection::{ConnectionForm, FormTls, RedisMode};
use datardo_shared::text_units::{is_js_space, js_number_text, js_trim};
use serde::{Deserialize, Serialize};

/// The fields of a Redis connection, as the form shows them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisFields {
    /// The host.
    pub host: String,
    /// The port.
    pub port: u32,
    /// The user, empty for the default one.
    pub username: String,
    /// The password, decoded.
    pub password: String,
    /// The number of the database.
    pub database: u32,
    /// Whether the scheme is `rediss`.
    pub tls: bool,
}

/// The field a reading of a Redis connection string refuses.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RedisStringReason {
    /// The connection string.
    ConnectionString,
    /// The port.
    Port,
    /// The database.
    Database,
}

/// Why a Redis connection string cannot be read, with the reason of its refusal.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RedisStringProblem {
    /// The field.
    pub reason: RedisStringReason,
    /// What the user is shown.
    pub message: String,
}

/// The port when the connection string leaves it out.
pub const DEFAULT_REDIS_PORT: u32 = 6379;

fn all_digits(text: &str, most: usize) -> bool {
    !text.is_empty() && text.len() <= most && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A whole number from 1 to 65535, from text; `None` when it is not one.
#[must_use]
pub fn port_number(text: &str) -> Option<u32> {
    if !all_digits(text, 5) {
        return None;
    }
    text.parse::<u32>().ok().filter(|port| (1..=65535).contains(port))
}

/// A whole number from 0, from text; `None` when it is not one.
#[must_use]
pub fn database_number(text: &str) -> Option<u32> {
    if all_digits(text, 9) { text.parse::<u32>().ok() } else { None }
}

fn problem(reason: RedisStringReason, message: impl Into<String>) -> RedisStringProblem {
    RedisStringProblem { reason, message: message.into() }
}

struct Credentials {
    username: String,
    password: String,
}

fn read_credentials(credentials: Option<&str>) -> Result<Credentials, RedisStringProblem> {
    let Some(credentials) = credentials else {
        return Ok(Credentials { username: String::new(), password: String::new() });
    };
    let (username, password) = credentials.split_once(':').unwrap_or((credentials, ""));
    match (decode_uri_component(username), decode_uri_component(password)) {
        (Some(username), Some(password)) => Ok(Credentials { username, password }),
        _ => Err(problem(RedisStringReason::ConnectionString, redis_text::INVALID)),
    }
}

fn port_of(rest: &str) -> Option<Option<&str>> {
    if rest.is_empty() { Some(None) } else { rest.strip_prefix(':').map(Some) }
}

/// The host and the port text of an authority, as `^(?:\[([^\]]*)\]|([^:[\]]*))(?::(.*))?$` reads it: the host in
/// brackets (taken as it is) or not (decoded), and what follows `:`.
fn host_and_port(authority: &str) -> Option<(String, Option<&str>)> {
    if let Some(inside) = authority.strip_prefix('[')
        && let Some((ipv6, rest)) = inside.split_once(']')
        && let Some(port) = port_of(rest)
    {
        return Some((ipv6.to_owned(), port));
    }
    let end = authority.find([':', '[', ']']).unwrap_or(authority.len());
    let (name, rest) = authority.split_at(end);
    port_of(rest).map(|port| (decoded(name), port))
}

struct Address {
    host: String,
    port: u32,
}

fn read_authority(authority: &str) -> Result<Address, RedisStringProblem> {
    let read = if authority.chars().any(is_js_space) { None } else { host_and_port(authority) };
    let Some((host, port_text)) = read else {
        return Err(problem(RedisStringReason::ConnectionString, redis_text::INVALID));
    };
    if host.is_empty() {
        return Err(problem(RedisStringReason::ConnectionString, redis_text::NO_HOST));
    }
    match port_text {
        None | Some("") => Ok(Address { host, port: DEFAULT_REDIS_PORT }),
        Some(text) => port_number(text)
            .map(|port| Address { host, port })
            .ok_or_else(|| problem(RedisStringReason::Port, redis_text::PORT)),
    }
}

fn read_database(path: &str) -> Result<u32, RedisStringProblem> {
    if path.is_empty() || path == "/" {
        return Ok(0);
    }
    let text = decoded(path.get(1..).unwrap_or(""));
    database_number(&text).ok_or_else(|| problem(RedisStringReason::Database, redis_text::database(&text)))
}

/// Feature: connection.redis-string — the fields of a Redis connection string, or why it cannot be read.
///
/// # Errors
///
/// Why it cannot be read.
pub fn redis_from_string(text: &str) -> Result<RedisFields, RedisStringProblem> {
    let trimmed = js_trim(text);
    let written = if scheme_length(trimmed).is_some() { trimmed.to_owned() } else { format!("redis://{trimmed}") };
    let scheme_end = scheme_length(&written).unwrap_or(3);
    let name = written.get(..scheme_end - 3).unwrap_or("").to_lowercase();
    if name != "redis" && name != "rediss" {
        return Err(problem(RedisStringReason::ConnectionString, redis_text::SCHEME));
    }
    let rest = written.get(scheme_end..).unwrap_or("");
    let rest = rest.get(..rest.find(['?', '#']).unwrap_or(rest.len())).unwrap_or("");
    let (authority, path) = rest.find('/').map_or((rest, ""), |slash| rest.split_at(slash));
    let (credentials, address) = authority
        .rfind('@')
        .map_or((None, authority), |at| (authority.get(..at), authority.get(at + 1..).unwrap_or("")));
    let credentials = read_credentials(credentials);
    let address = read_authority(address);
    let database = read_database(path);
    let Credentials { username, password } = credentials?;
    let Address { host, port } = address?;
    let database = database?;
    Ok(RedisFields { host, port, username, password, database, tls: name == "rediss" })
}

fn redis_string(fields: &RedisFields, port: f64, database: f64) -> String {
    let username = encode_uri_component(&fields.username);
    let password = encode_uri_component(&fields.password);
    let credentials = match (username.is_empty(), password.is_empty()) {
        (true, true) => String::new(),
        (_, true) => format!("{username}@"),
        _ => format!("{username}:{password}@"),
    };
    let host = if fields.host.contains(':') { format!("[{}]", fields.host) } else { fields.host.clone() };
    let port = if port == f64::from(DEFAULT_REDIS_PORT) { String::new() } else { format!(":{}", js_number_text(port)) };
    let database = if database == 0.0 { String::new() } else { format!("/{}", js_number_text(database)) };
    format!("{}://{credentials}{host}{port}{database}", if fields.tls { "rediss" } else { "redis" })
}

/// Feature: connection.redis-string — the connection string of the fields; reading it gives the same fields.
#[must_use]
pub fn redis_to_string(fields: &RedisFields) -> String {
    redis_string(fields, f64::from(fields.port), f64::from(fields.database))
}

fn whole_or(text: &str, fallback: f64) -> f64 {
    let value = number_of_text(js_trim(text));
    if is_integer(value) && !js_trim(text).is_empty() { value } else { fallback }
}

/// The Redis connection string the fields write, without a password.
#[must_use]
pub fn redis_string_of_fields(form: &ConnectionForm) -> String {
    let fields = RedisFields {
        host: js_trim(&form.host).to_owned(),
        port: DEFAULT_REDIS_PORT,
        username: js_trim(&form.username).to_owned(),
        password: String::new(),
        database: 0,
        tls: form.tls.on,
    };
    redis_string(&fields, whole_or(&form.port, 6379.0), whole_or(&form.database, 0.0))
}

/// **Fields** or **Connection string** chosen for Redis: the way chosen shows what the other holds.
#[must_use]
pub fn with_redis_mode(form: &ConnectionForm, mode: RedisMode) -> ConnectionForm {
    if mode == form.redis_mode {
        return form.clone();
    }
    if mode == RedisMode::ConnectionString {
        return ConnectionForm { redis_mode: mode, connection_string: redis_string_of_fields(form), ..form.clone() };
    }
    let Ok(read) = redis_from_string(&form.connection_string) else {
        return ConnectionForm { redis_mode: mode, ..form.clone() };
    };
    ConnectionForm {
        redis_mode: mode,
        host: read.host,
        port: read.port.to_string(),
        username: read.username,
        database: read.database.to_string(),
        password: if read.password.is_empty() { form.password.clone() } else { read.password },
        tls: FormTls { on: read.tls, ..form.tls.clone() },
        ..form.clone()
    }
}

#[cfg(test)]
mod connection_redis_string {
    use super::*;

    fn fields(host: &str, port: u32, username: &str, password: &str, database: u32, tls: bool) -> RedisFields {
        RedisFields {
            host: host.to_owned(),
            port,
            username: username.to_owned(),
            password: password.to_owned(),
            database,
            tls,
        }
    }

    #[test]
    fn reads_text() {
        let cases = [
            ("redis://localhost", fields("localhost", 6379, "", "", 0, false)),
            ("rediss://ada:p%40ss@cache.example.com:6380/2", fields("cache.example.com", 6380, "ada", "p@ss", 2, true)),
            ("redis://:s3cret@10.0.0.5/1", fields("10.0.0.5", 6379, "", "s3cret", 1, false)),
            ("redis://ada@cache", fields("cache", 6379, "ada", "", 0, false)),
            ("cache:6379", fields("cache", 6379, "", "", 0, false)),
            ("REDIS://[::1]:7000/", fields("::1", 7000, "", "", 0, false)),
            ("redis://cache/3?timeout=5", fields("cache", 6379, "", "", 3, false)),
            ("  redis://cache#top  ", fields("cache", 6379, "", "", 0, false)),
        ];
        for (text, read) in cases {
            assert_eq!(redis_from_string(text), Ok(read), "{text}");
        }
    }

    #[test]
    fn writes_back_text_as_written() {
        let cases = [
            ("redis://localhost", "redis://localhost"),
            ("cache:6379", "redis://cache"),
            ("REDIS://[::1]:7000/", "redis://[::1]:7000"),
            ("redis://cache/3?timeout=5", "redis://cache/3"),
        ];
        for (text, written) in cases {
            assert_eq!(redis_from_string(text).map(|fields| redis_to_string(&fields)), Ok(written.to_owned()));
        }
    }

    #[test]
    fn refuses_text() {
        use RedisStringReason::{ConnectionString, Database, Port};
        let cases = [
            ("http://cache", ConnectionString, "The connection string must start with redis:// or rediss://"),
            ("redis://", ConnectionString, "The connection string has no host"),
            ("redis://cache/orders", Database, "The database must be a number from 0: orders"),
            ("redis://cache:70000", Port, "The port must be a number from 1 to 65535"),
            ("redis://cache:0", Port, "The port must be a number from 1 to 65535"),
            ("redis://ca che", ConnectionString, "Invalid Redis connection string"),
            ("redis://%zz@cache", ConnectionString, "Invalid Redis connection string"),
        ];
        for (text, reason, message) in cases {
            assert_eq!(
                redis_from_string(text),
                Err(RedisStringProblem { reason, message: message.to_owned() }),
                "{text}"
            );
        }
    }

    #[test]
    fn writes_the_fields() {
        assert_eq!(redis_to_string(&fields("cache", 6379, "", "a b", 3, true)), "rediss://:a%20b@cache/3");
        assert_eq!(redis_to_string(&fields("cache", 6380, "ada", "", 0, false)), "redis://ada@cache:6380");
        assert_eq!(redis_to_string(&fields("cache", 6379, "ada", "p@ss", 0, false)), "redis://ada:p%40ss@cache");
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let written = fields("::1", 7001, "a:b", "p@s:s/", 12, true);
        assert_eq!(redis_from_string(&redis_to_string(&written)), Ok(written));
    }
}
