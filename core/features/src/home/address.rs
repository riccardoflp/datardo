//! Ported from `src/features/home/address.ts`
//! Feature: home.address. What a card shows for where a connection leads: enough to tell two connections apart, and
//! nothing that is secret. It is made from what the connection area keeps beside the connection for showing it (its
//! hosts as written, whether it is an SRV name, the host of its SSH tunnel), never from the connection string: this
//! never reads the secret storage.

use datardo_shared::connection::{ConnectionView, SshSettings};
use datardo_shared::js::js_trim;

/// What the address is made from. `address` is the connection string without secrets, read only for its scheme.
#[derive(Clone, PartialEq, Debug)]
pub struct AddressInput<'a> {
    /// The hosts as written.
    pub hosts: &'a str,
    /// The SSH tunnel.
    pub ssh: Option<&'a SshSettings>,
    /// The connection string without secrets.
    pub address: Option<&'a str>,
}

impl<'a> From<&'a ConnectionView> for AddressInput<'a> {
    fn from(connection: &'a ConnectionView) -> Self {
        Self {
            hosts: &connection.saved.hosts,
            ssh: connection.saved.ssh.as_ref(),
            address: connection.address.as_deref(),
        }
    }
}

/// What follows the last `@`, or the whole text.
fn after_last_at(text: &str) -> &str {
    text.rfind('@').map_or(text, |at| &text[at + 1..])
}

/// A host as written, without anything a careless string could carry around it: a user, a path, options.
fn bare_host(written: &str) -> &str {
    js_trim(after_last_at(written).split(['/', '?']).next().unwrap_or_default())
}

/// A letter of `[a-z]` as a regular expression with `iu` reads it: either case, and `ſ` and `K` (the Kelvin sign).
fn folded(character: char) -> char {
    match character {
        'ſ' => 's',
        '\u{212A}' => 'k',
        _ => character.to_ascii_lowercase(),
    }
}

/// The text without a scheme at its start: `/^[a-z][a-z0-9+.-]*:\/\//iu`.
fn without_scheme(text: &str) -> &str {
    let mut characters = text.char_indices();
    if !characters.next().is_some_and(|(_, first)| folded(first).is_ascii_lowercase()) {
        return text;
    }
    for (at, character) in characters {
        let folded = folded(character);
        if folded.is_ascii_lowercase() || folded.is_ascii_digit() || matches!(folded, '+' | '.' | '-') {
            continue;
        }
        return text[at..].strip_prefix("://").unwrap_or(text);
    }
    text
}

/// Every host, as written, one for each line of the tooltip; a scheme, a user and what follows the hosts are left
/// out.
#[must_use]
pub fn address_hosts(connection: &AddressInput<'_>) -> Vec<String> {
    after_last_at(without_scheme(connection.hosts))
        .split(',')
        .map(bare_host)
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether the connection string is an SRV name (`mongodb+srv://`).
fn is_srv(connection: &AddressInput<'_>) -> bool {
    connection.address.is_some_and(|address| address.to_lowercase().starts_with("mongodb+srv:"))
}

/// The host of the SSH server, without its user or its port.
fn ssh_host(host: &str) -> &str {
    let after_user = after_last_at(host);
    if after_user.starts_with('[') {
        return after_user.find(']').map_or("", |end| &after_user[..=end]);
    }
    after_user.split(':').next().unwrap_or(after_user)
}

/// The one line of a card: the first host as written, `+<n>` for the others; an SRV name alone; ` via ` and the SSH
/// server when there is a tunnel. Never a scheme, a user, a password, a database or an option.
#[must_use]
pub fn address(connection: &AddressInput<'_>) -> String {
    let all = address_hosts(connection);
    let first = all.first().cloned().unwrap_or_default();
    let others = all.len().saturating_sub(1);
    let hosts = if is_srv(connection) || others == 0 { first } else { format!("{first} +{others}") };
    match connection.ssh {
        // No hosts to show: no address, also with a tunnel.
        Some(ssh) if !hosts.is_empty() => format!("{hosts} via {}", ssh_host(&ssh.host)),
        _ => hosts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::string_secrets::{SecretsMode, without_secrets};
    use crate::connection::types::hosts_of;
    use datardo_shared::connection::SshAuthentication;
    use datardo_shared::engine_request::EngineName;

    /// What the connection area keeps beside a connection, from the connection string the user typed: its hosts as
    /// `connection.save` keeps them, and the connection string without its secrets.
    fn typed(connection_string: &str, ssh: Option<&str>) -> String {
        let engine = if connection_string.starts_with("redis") { EngineName::Redis } else { EngineName::Mongodb };
        let hosts = hosts_of(engine, connection_string);
        let lead = without_secrets(connection_string, SecretsMode::Shown).connection_string;
        let tunnel = ssh.map(|host| SshSettings {
            host: host.to_owned(),
            port: 22,
            username: "deploy".to_owned(),
            authentication: SshAuthentication::Agent,
            private_key_file: None,
        });
        let input = AddressInput { hosts: &hosts, address: Some(&lead), ssh: tunnel.as_ref() };
        address(&input)
    }

    mod home_address {
        use super::*;

        #[test]
        fn each_worked_example_gives_exactly_that_line() {
            assert_eq!(
                typed(
                    "mongodb://app:s3cret@db1.example.com:27017,db2.example.com:27017,db3.example.com:27017/shop?replicaSet=rs0",
                    None
                ),
                "db1.example.com:27017 +2"
            );
            assert_eq!(
                typed("mongodb+srv://app:s3cret@cluster0.ab12c.mongodb.net/shop", None),
                "cluster0.ab12c.mongodb.net"
            );
            assert_eq!(typed("mongodb://localhost", None), "localhost");
            assert_eq!(typed("mongodb://[::1]:27017", None), "[::1]:27017");
            assert_eq!(typed("redis://:s3cret@localhost:6379/2", None), "localhost:6379");
            assert_eq!(typed("rediss://default:s3cret@cache.example.com:6380", None), "cache.example.com:6380");
            assert_eq!(
                typed("mongodb://10.0.0.5:27017", Some("deploy@bastion.example.com:2222")),
                "10.0.0.5:27017 via bastion.example.com"
            );
            assert_eq!(typed("mongodb://u:pa/ss@h:27017", None), "h:27017");
            assert_eq!(typed("mongodb://ada:p@ss@db1:27017,db2:27017/app", None), "db1:27017 +1");
            assert_eq!(typed("redis://:p@ss@cache:6379", None), "cache:6379");
            assert_eq!(typed("mongodb://u:p@h:port", None), "");
            assert_eq!(typed("mongodb://u:p@h:port", Some("deploy@bastion.example.com")), "");
        }

        #[test]
        fn no_card_shows_a_character_of_a_password_whatever_it_holds() {
            let hosts = hosts_of(EngineName::Mongodb, "mongodb://u:pa/ss@h:27017");
            let input = AddressInput { hosts: &hosts, ssh: None, address: Some("mongodb://u@h:27017") };
            assert_eq!(address(&input), "h:27017");
            assert_eq!(address_hosts(&input), ["h:27017"]);
            for shown in [address(&input), address_hosts(&input).join("\n")] {
                assert!(!shown.contains("pa") && !shown.contains("ss"), "{shown}");
            }
        }

        #[test]
        fn resting_the_pointer_on_the_address_shows_the_three_hosts_one_for_each_line_and_nothing_else() {
            let hosts = "app:s3cret@db1.example.com:27017,db2.example.com:27017,db3.example.com:27017/shop";
            assert_eq!(
                address_hosts(&AddressInput { hosts, ssh: None, address: None }),
                ["db1.example.com:27017", "db2.example.com:27017", "db3.example.com:27017"]
            );
        }

        #[test]
        fn two_connections_to_localhost_27017_with_different_users_show_the_same_address() {
            assert_eq!(typed("mongodb://ann:a@localhost:27017", None), typed("mongodb://bob:b@localhost:27017", None));
        }

        #[test]
        fn leaves_out_a_scheme_written_in_the_hosts() {
            let input = AddressInput { hosts: "MongoDB://localhost:27017", ssh: None, address: None };
            assert_eq!(address(&input), "localhost:27017");
        }
    }
}
