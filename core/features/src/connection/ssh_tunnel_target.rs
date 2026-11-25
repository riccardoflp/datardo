//! Ported from `src/features/connection/ssh-tunnel-target.ts`
//! Feature: connection.ssh-tunnel-target — the host an SSH tunnel forwards to, and the address the client then uses on
//! the local end of the tunnel.

use super::redis_string::{RedisFields, redis_from_string, redis_to_string};
use super::string_secrets::{UriParts, decoded, join_uri, option_name, uri_parts};
use super::text::form_text;
use datardo_shared::engine_request::EngineName;
use datardo_shared::json::serialize_js_number;
use datardo_shared::text_units::js_trim;
use serde::Serialize;

const SCHEME: &str = "The connection string must start with mongodb://";
const NO_HOST: &str = "Unexpected host in the connection string: (none)";

/// Where the tunnel leads: a host and a port, as the SSH server reaches them.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct TunnelTarget {
    /// The host.
    pub host: String,
    /// The port.
    #[serde(serialize_with = "serialize_js_number")]
    pub port: f64,
}

/// Why a connection string cannot go through a tunnel.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TunnelProblem {
    /// Why.
    pub problem: String,
}

const MONGO_PORT: f64 = 27017.0;
const LOCAL_HOST: &str = "127.0.0.1";

fn problem(text: &str) -> TunnelProblem {
    TunnelProblem { problem: text.to_owned() }
}

fn port_of(rest: &str) -> Option<&str> {
    if rest.is_empty() {
        return Some("");
    }
    rest.strip_prefix(':').filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The host and the port digits of the first host, as `^(?:\[([^\]]*)\]|([^:]*))(?::(\d*))?$` reads it.
fn host_and_port(first: &str) -> Option<(String, &str)> {
    if let Some((ipv6, rest)) = first.strip_prefix('[').and_then(|inside| inside.split_once(']'))
        && let Some(port) = port_of(rest)
    {
        return Some((ipv6.to_owned(), port));
    }
    let (name, rest) = first.split_at(first.find(':').unwrap_or(first.len()));
    port_of(rest).map(|port| (decoded(name), port))
}

fn mongo_target(connection_string: &str) -> Result<TunnelTarget, TunnelProblem> {
    let trimmed = js_trim(connection_string);
    if trimmed.get(..14).is_some_and(|start| start.eq_ignore_ascii_case("mongodb+srv://")) {
        return Err(problem(form_text::SRV_THROUGH_SSH));
    }
    let Some(uri) = uri_parts(trimmed).filter(|uri| uri.scheme.to_lowercase() == "mongodb://") else {
        return Err(problem(SCHEME));
    };
    let first = uri.hosts.split(',').next().unwrap_or("");
    let read = host_and_port(first);
    let host = read.as_ref().map_or_else(String::new, |(host, _)| host.clone());
    if host.is_empty() {
        return Err(problem(NO_HOST));
    }
    let port = match read {
        Some((_, digits)) if !digits.is_empty() => digits.parse::<f64>().unwrap_or(f64::NAN),
        _ => MONGO_PORT,
    };
    Ok(TunnelTarget { host, port })
}

/// Feature: connection.ssh-tunnel-target — the host and the port the tunnel forwards to, or why there is none.
///
/// # Errors
///
/// Why there is none.
pub fn tunnel_target(engine: EngineName, connection_string: &str) -> Result<TunnelTarget, TunnelProblem> {
    if engine == EngineName::Mongodb {
        return mongo_target(connection_string);
    }
    redis_from_string(connection_string)
        .map(|fields| TunnelTarget { host: fields.host, port: f64::from(fields.port) })
        .map_err(|problem| TunnelProblem { problem: problem.message })
}

fn mongo_through_tunnel(connection_string: &str, local_port: u32) -> String {
    let Some(uri) = uri_parts(connection_string) else {
        return connection_string.to_owned();
    };
    let mut options: Vec<String> =
        uri.options.iter().filter(|option| option_name(option).to_lowercase() != "directconnection").cloned().collect();
    options.push("directConnection=true".to_owned());
    let path = if uri.path.is_empty() { "/".to_owned() } else { uri.path.clone() };
    join_uri(&UriParts { hosts: format!("{LOCAL_HOST}:{local_port}"), path, options, ..uri })
}

/// Feature: connection.ssh-tunnel-target — the connection string the client uses on the local end of the tunnel: for
/// MongoDB the hosts replaced by `127.0.0.1:<local port>`, as a direct connection; for Redis `127.0.0.1` and the local
/// port, with the same user name, password and database. TLS is still checked against the real host.
#[must_use]
pub fn through_tunnel(engine: EngineName, connection_string: &str, local_port: u32) -> String {
    if engine == EngineName::Mongodb {
        return mongo_through_tunnel(connection_string, local_port);
    }
    match redis_from_string(connection_string) {
        Err(_) => connection_string.to_owned(),
        Ok(fields) => redis_to_string(&RedisFields { host: LOCAL_HOST.to_owned(), port: local_port, ..fields }),
    }
}

#[cfg(test)]
mod connection_ssh_tunnel_target {
    use super::*;

    fn target(host: &str, port: f64) -> Result<TunnelTarget, TunnelProblem> {
        Ok(TunnelTarget { host: host.to_owned(), port })
    }

    fn problem(problem: &str) -> Result<TunnelTarget, TunnelProblem> {
        Err(TunnelProblem { problem: problem.to_owned() })
    }

    #[test]
    fn leads_to_the_first_host_of_a_mongodb_connection_string_as_a_direct_connection() {
        let text = "mongodb://u:p@db1:27018,db2/app?replicaSet=rs0";
        assert_eq!(tunnel_target(EngineName::Mongodb, text), target("db1", 27018.0));
        assert_eq!(
            through_tunnel(EngineName::Mongodb, text, 50000),
            "mongodb://u:p@127.0.0.1:50000/app?replicaSet=rs0&directConnection=true"
        );
    }

    #[test]
    fn takes_the_brackets_off_an_ipv6_address_and_replaces_direct_connection() {
        let text = "mongodb://[::1]/?directConnection=false&tls=true";
        assert_eq!(tunnel_target(EngineName::Mongodb, text), target("::1", 27017.0));
        assert_eq!(
            through_tunnel(EngineName::Mongodb, text, 50000),
            "mongodb://127.0.0.1:50000/?tls=true&directConnection=true"
        );
        assert_eq!(
            through_tunnel(EngineName::Mongodb, "mongodb://h", 50000),
            "mongodb://127.0.0.1:50000/?directConnection=true"
        );
    }

    #[test]
    fn decodes_the_host_and_keeps_the_credentials_as_written() {
        let text = "mongodb://a%40b@my%2Dhost:1/db";
        assert_eq!(tunnel_target(EngineName::Mongodb, text), target("my-host", 1.0));
        assert_eq!(
            through_tunnel(EngineName::Mongodb, text, 50000),
            "mongodb://a%40b@127.0.0.1:50000/db?directConnection=true"
        );
    }

    #[test]
    fn refuses_what_cannot_go_through_a_tunnel() {
        assert_eq!(
            tunnel_target(EngineName::Mongodb, "mongodb+srv://c.example.net"),
            problem(
                "A mongodb+srv:// connection string can not go through an SSH tunnel: use the mongodb://host:port form of one of the servers."
            )
        );
        assert_eq!(
            tunnel_target(EngineName::Mongodb, "http://h"),
            problem("The connection string must start with mongodb://")
        );
        assert_eq!(
            tunnel_target(EngineName::Mongodb, "mongodb:///db"),
            problem("Unexpected host in the connection string: (none)")
        );
    }

    #[test]
    fn leads_a_redis_connection_to_its_host_and_port_keeping_the_user_and_the_database() {
        let text = "rediss://ada@cache.internal:6380/2";
        assert_eq!(tunnel_target(EngineName::Redis, text), target("cache.internal", 6380.0));
        assert_eq!(through_tunnel(EngineName::Redis, text, 50000), "rediss://ada@127.0.0.1:50000/2");
        assert_eq!(tunnel_target(EngineName::Redis, "redis://cache"), target("cache", 6379.0));
    }
}
