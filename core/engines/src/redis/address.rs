//! Where a `redis://` or `rediss://` connection string leads, and with whom. Ported from `redisAddress`
//! (`src/engines/redis/index.ts`), which read the string as a WHATWG URL.

use crate::error::EngineError;

/// Where a Redis connection string leads, and with whom.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RedisAddress {
    /// The host, without the brackets of an IPv6 address.
    pub host: String,
    /// The port: 6379 when the string names none.
    pub port: u16,
    /// The user, decoded; empty for none.
    pub username: String,
    /// The password, decoded; empty for none.
    pub password: String,
    /// The database of the path; 0 when it names none.
    pub database: u32,
    /// Whether the scheme is `rediss:`.
    pub tls: bool,
}

/// The message names no part of the string: it may hold the password.
fn invalid() -> EngineError {
    EngineError::new("Invalid Redis connection string")
}

/// `decodeURIComponent`, or the text itself when it is not percent-encoded.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%'
            && let Some(value) = bytes
                .get(index + 1..index + 3)
                .and_then(|pair| std::str::from_utf8(pair).ok())
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        {
            out.push(value);
            index += 3;
            continue;
        }
        if byte == b'%' {
            return text.to_owned();
        }
        out.push(byte);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The characters a host of a URL may not hold.
fn is_forbidden_in_host(character: char) -> bool {
    character.is_control() || " #/:<>?@[\\]^|".contains(character)
}

/// `parseInt` of the leading digits; `None` when there are none.
fn leading_integer(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits.find(|each: char| !each.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse::<i64>().ok().map(|value| sign * value)
}

/// The address of a `redis://` or `rediss://` connection string.
///
/// # Errors
/// *Invalid Redis connection string*, which names no part of it, when it is not a URL.
pub fn redis_address(connection_string: &str) -> Result<RedisAddress, EngineError> {
    let (scheme, rest) = connection_string.trim().split_once("://").ok_or_else(invalid)?;
    let mut scheme_chars = scheme.chars();
    if !scheme_chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        || !scheme_chars.all(|each| each.is_ascii_alphanumeric() || "+.-".contains(each))
    {
        return Err(invalid());
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(authority_end);
    let path = &after[..after.find(['?', '#']).unwrap_or(after.len())];
    let (userinfo, host_port) = match authority.rfind('@') {
        Some(at) => (&authority[..at], &authority[at + 1..]),
        None => ("", authority),
    };
    let (username, password) = userinfo.split_once(':').unwrap_or((userinfo, ""));
    let (host, port) = if let Some(bracketed) = host_port.strip_prefix('[') {
        let (inside, outside) = bracketed.split_once(']').ok_or_else(invalid)?;
        if inside.is_empty() || !inside.chars().all(|each| each.is_ascii_hexdigit() || ":.".contains(each)) {
            return Err(invalid());
        }
        let port = match outside {
            "" => "",
            _ => outside.strip_prefix(':').ok_or_else(invalid)?,
        };
        (inside, port)
    } else {
        let (host, port) = host_port.rsplit_once(':').unwrap_or((host_port, ""));
        if host.chars().any(is_forbidden_in_host) {
            return Err(invalid());
        }
        (host, port)
    };
    let port = if port.is_empty() {
        6379
    } else if port.chars().all(|each| each.is_ascii_digit()) {
        port.parse::<u16>().map_err(|_| invalid())?
    } else {
        return Err(invalid());
    };
    let database = leading_integer(path.strip_prefix('/').unwrap_or(path)).unwrap_or(0);
    Ok(RedisAddress {
        host: host.to_owned(),
        port,
        username: decoded(username),
        password: decoded(password),
        database: u32::try_from(database).unwrap_or(0),
        tls: scheme.eq_ignore_ascii_case("rediss"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_redis_engine {
        use super::*;

        #[test]
        fn reads_the_address_of_a_connection_string_its_password_decoded() {
            assert_eq!(
                redis_address("rediss://ada:p%40ss@cache:6390/3").ok(),
                Some(RedisAddress {
                    host: "cache".into(),
                    port: 6390,
                    username: "ada".into(),
                    password: "p@ss".into(),
                    database: 3,
                    tls: true,
                })
            );
            let local = redis_address("redis://[::1]").ok();
            assert_eq!(local.as_ref().map(|address| address.host.as_str()), Some("::1"));
            assert_eq!(
                local.as_ref().map(|address| (address.port, address.database, address.tls)),
                Some((6379, 0, false))
            );
        }

        #[test]
        fn says_nothing_of_the_string_when_it_cannot_be_read() {
            let error = redis_address("redis://:secret@ho st:x").err();
            assert_eq!(error.map(|error| error.message), Some("Invalid Redis connection string".to_owned()));
        }
    }
}
