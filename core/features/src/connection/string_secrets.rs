//! Ported from `src/features/connection/string-secrets.ts`
//! Feature: connection.string-secrets — takes the secrets out of a connection string, so that it can be shown, logged
//! or exported, and puts them back before it is used. Also the reading of a connection string's parts that the other
//! cards of the area share.

use crate::javascript::{decode_uri_component, encode_uri_component};
use datardo_shared::text_units::js_trim;
use std::collections::BTreeMap;

/// The parts of a connection string: scheme with its `//`, the credentials, the hosts, then the path and options.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct UriParts {
    /// `mongodb://`, as written.
    pub scheme: String,
    /// Before `@`, as written; `None` when there is no `@`.
    pub credentials: Option<String>,
    /// The hosts, as written.
    pub hosts: String,
    /// The path, without the options: `/app`, `/`, or empty.
    pub path: String,
    /// The options as written, `name=value`, in order.
    pub options: Vec<String>,
}

/// The secrets of a connection string, each as written (percent-encoded).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StringSecrets {
    /// The password.
    pub password: Option<String>,
    /// By the name of the secret option, as [`SECRET_OPTION_NAMES`] spells it.
    pub options: BTreeMap<String, String>,
}

/// How the secrets are taken out: left as empty values (*shown*), or removed with their option (*removed*).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SecretsMode {
    /// Each secret option stays with an empty value.
    Shown,
    /// Each secret option goes.
    Removed,
}

/// The options of a MongoDB connection string whose values are secret, and the pair of `authMechanismProperties`.
pub const SECRET_OPTION_NAMES: [&str; 3] = ["tlsCertificateKeyFilePassword", "proxyPassword", "AWS_SESSION_TOKEN"];

const SESSION_TOKEN: &str = "AWS_SESSION_TOKEN";
const MECHANISM_PROPERTIES: &str = "authmechanismproperties";

/// The length of the scheme at the start of a text, `://` included: a letter, then letters, digits, `+`, `.`, `-`.
pub(crate) fn scheme_length(text: &str) -> Option<usize> {
    let mut characters = text.char_indices();
    let (_, first) = characters.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let end = text
        .char_indices()
        .skip(1)
        .find(|(_, character)| !(character.is_ascii_alphanumeric() || matches!(character, '+' | '.' | '-')))
        .map_or(text.len(), |(at, _)| at);
    text.get(end..)?.starts_with("://").then_some(end + 3)
}

/// The parts of a connection string, or `None` when it has no scheme.
#[must_use]
pub fn uri_parts(connection_string: &str) -> Option<UriParts> {
    let text = js_trim(connection_string);
    let scheme_end = scheme_length(text)?;
    let (scheme, rest) = text.split_at(scheme_end);
    let run = rest.find(['@', '/', '?', '#']).unwrap_or(rest.len());
    let (credentials, rest) = match rest.get(run..) {
        Some(after) if after.starts_with('@') => (Some(rest.get(..run).unwrap_or("").to_owned()), &after[1..]),
        _ => (None, rest),
    };
    let hosts_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (hosts, rest) = rest.split_at(hosts_end);
    let path_end = rest.find(['?', '#']).unwrap_or(rest.len());
    let (path, rest) = rest.split_at(path_end);
    let options = match rest.strip_prefix('?') {
        Some(query) => {
            let query = query.split('#').next().unwrap_or("");
            query.split('&').filter(|option| !option.is_empty()).map(str::to_owned).collect()
        }
        None => Vec::new(),
    };
    Some(UriParts { scheme: scheme.to_owned(), credentials, hosts: hosts.to_owned(), path: path.to_owned(), options })
}

/// A connection string from its parts.
#[must_use]
pub fn join_uri(uri: &UriParts) -> String {
    let credentials = uri.credentials.as_ref().map_or_else(String::new, |credentials| format!("{credentials}@"));
    let query = if uri.options.is_empty() {
        String::new()
    } else {
        format!("{}?{}", if uri.path.is_empty() { "/" } else { &uri.path }, uri.options.join("&"))
    };
    let tail = if query.is_empty() { uri.path.clone() } else { query };
    format!("{}{credentials}{}{tail}", uri.scheme, uri.hosts)
}

/// Text percent-decoded, or as it is when it cannot be.
#[must_use]
pub fn decoded(text: &str) -> String {
    decode_uri_component(&text.replace('+', " ")).unwrap_or_else(|| text.to_owned())
}

/// The name of an option as written, decoded.
#[must_use]
pub fn option_name(option: &str) -> String {
    decoded(option.split_once('=').map_or(option, |(name, _)| name))
}

/// The value of an option as written (not decoded).
#[must_use]
pub fn option_value(option: &str) -> &str {
    option.split_once('=').map_or("", |(_, value)| value)
}

/// What is before the first `=` of an option, as `option.slice(0, option.indexOf('='))` cuts it: all but the last
/// character when there is no `=`.
fn before_equals(option: &str) -> &str {
    match option.find('=') {
        Some(at) => option.get(..at).unwrap_or(""),
        None => option.char_indices().last().map_or("", |(at, _)| option.get(..at).unwrap_or("")),
    }
}

/// The user and the password of credentials, as written.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Credentials {
    /// The user, when there are credentials.
    pub user: Option<String>,
    /// The password, when there is a `:`.
    pub password: Option<String>,
}

/// The user and the password of the credentials, as written.
#[must_use]
pub fn split_credentials(credentials: Option<&str>) -> Credentials {
    match credentials {
        None => Credentials::default(),
        Some(credentials) => match credentials.split_once(':') {
            None => Credentials { user: Some(credentials.to_owned()), password: None },
            Some((user, password)) => Credentials { user: Some(user.to_owned()), password: Some(password.to_owned()) },
        },
    }
}

/// A password typed in the form, percent-encoded to be put in a connection string.
#[must_use]
pub fn encode_password(typed: &str) -> String {
    encode_uri_component(typed)
}

fn is_mongo(uri: &UriParts) -> bool {
    let scheme = uri.scheme.to_lowercase();
    scheme == "mongodb://" || scheme == "mongodb+srv://"
}

fn secret_option_of(option: &str) -> Option<&'static str> {
    let name = option_name(option).to_lowercase();
    SECRET_OPTION_NAMES.into_iter().find(|secret| secret.to_lowercase() == name && *secret != SESSION_TOKEN)
}

/// The pairs of `authMechanismProperties`, as written, the session token, and the index of its pair.
struct PropertyPairs {
    pairs: Vec<String>,
    token: Option<String>,
    at: Option<usize>,
}

/// Splits `authMechanismProperties` into its pairs, as written, and finds the session token.
fn property_pairs(value: &str) -> PropertyPairs {
    let pairs: Vec<String> = value.split(',').filter(|pair| !pair.is_empty()).map(str::to_owned).collect();
    let prefix = format!("{SESSION_TOKEN}:");
    let at = pairs.iter().position(|pair| decoded(pair).to_uppercase().starts_with(&prefix));
    let Some(index) = at else {
        return PropertyPairs { pairs, token: None, at: None };
    };
    let pair = pairs.get(index).map_or("", String::as_str);
    let colon = pair.find(':');
    let escaped = pair.to_ascii_lowercase().find("%3a");
    let token = match (colon, escaped) {
        (Some(colon), Some(escaped)) if escaped < colon => pair.get(escaped + 3..),
        (Some(colon), _) => pair.get(colon + 1..),
        (None, Some(escaped)) => pair.get(escaped + 3..),
        (None, None) => pair.get(2..),
    };
    PropertyPairs { token: Some(token.unwrap_or("").to_owned()), pairs, at }
}

/// The options without their secrets, and the secrets found.
fn options_without(options: &[String], mode: SecretsMode) -> (Vec<String>, BTreeMap<String, String>) {
    let mut found = BTreeMap::new();
    let mut kept = Vec::new();
    for option in options {
        if let Some(secret) = secret_option_of(option) {
            if !option_value(option).is_empty() {
                found.insert(secret.to_owned(), option_value(option).to_owned());
            }
            if mode == SecretsMode::Shown {
                kept.push(format!("{}=", option.split_once('=').map_or(option.as_str(), |(name, _)| name)));
            }
            continue;
        }
        kept.extend(properties_without(option, mode, &mut found));
    }
    (kept, found)
}

fn properties_without(option: &str, mode: SecretsMode, found: &mut BTreeMap<String, String>) -> Vec<String> {
    if option_name(option).to_lowercase() != MECHANISM_PROPERTIES {
        return vec![option.to_owned()];
    }
    let name = before_equals(option);
    let PropertyPairs { pairs, token, at } = property_pairs(option_value(option));
    let Some(token) = token else {
        return vec![option.to_owned()];
    };
    if !token.is_empty() {
        found.insert(SESSION_TOKEN.to_owned(), token);
    }
    let left: Vec<String> = match mode {
        SecretsMode::Shown => pairs
            .into_iter()
            .enumerate()
            .map(|(index, pair)| if Some(index) == at { format!("{SESSION_TOKEN}:") } else { pair })
            .collect(),
        SecretsMode::Removed => {
            pairs.into_iter().enumerate().filter(|(index, _)| Some(*index) != at).map(|(_, pair)| pair).collect()
        }
    };
    if left.is_empty() { Vec::new() } else { vec![format!("{name}={}", left.join(","))] }
}

/// A connection string without its secrets, and the secrets.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WithoutSecrets {
    /// The connection string without its secrets.
    pub connection_string: String,
    /// The secrets taken out.
    pub secrets: StringSecrets,
}

/// Feature: connection.string-secrets — the connection string without its secrets, and the secrets: the password and
/// its `:` go; in mode *shown* each secret option stays with an empty value, in mode *removed* it goes.
#[must_use]
pub fn without_secrets(connection_string: &str, mode: SecretsMode) -> WithoutSecrets {
    let unchanged =
        || WithoutSecrets { connection_string: connection_string.to_owned(), secrets: StringSecrets::default() };
    let Some(uri) = uri_parts(connection_string) else {
        return unchanged();
    };
    let Credentials { user, password } = split_credentials(uri.credentials.as_deref());
    let (options, found) =
        if is_mongo(&uri) { options_without(&uri.options, mode) } else { (uri.options.clone(), BTreeMap::new()) };
    let changed = password.is_some() || options.join("&") != uri.options.join("&");
    if !changed {
        return unchanged();
    }
    let credentials = user.filter(|user| !user.is_empty());
    let without = UriParts { options, credentials, ..uri };
    WithoutSecrets {
        connection_string: join_uri(&without),
        secrets: StringSecrets { password: password.filter(|password| !password.is_empty()), options: found },
    }
}

/// The options with the secret options set: in their place when they are there, else added at the end.
fn options_with(options: &[String], secrets: &BTreeMap<String, String>) -> Vec<String> {
    let mut result = options.to_vec();
    for name in SECRET_OPTION_NAMES {
        let Some(value) = secrets.get(name) else {
            continue;
        };
        if name == SESSION_TOKEN {
            set_session_token(&mut result, value);
            continue;
        }
        let lowered = name.to_lowercase();
        let at = result.iter().position(|option| option_name(option).to_lowercase() == lowered);
        match at.and_then(|at| result.get_mut(at)) {
            None => result.push(format!("{name}={value}")),
            Some(option) => {
                let written = option.split('=').next().unwrap_or(name).to_owned();
                *option = format!("{written}={value}");
            }
        }
    }
    result
}

fn set_session_token(options: &mut Vec<String>, token: &str) {
    let at = options.iter().position(|option| option_name(option).to_lowercase() == MECHANISM_PROPERTIES);
    let Some(option) = at.and_then(|at| options.get_mut(at)) else {
        options.push(format!("authMechanismProperties={SESSION_TOKEN}:{token}"));
        return;
    };
    let PropertyPairs { pairs, at: pair_at, .. } = property_pairs(option_value(option));
    let pair = format!("{SESSION_TOKEN}:{token}");
    let next: Vec<String> = match pair_at {
        None => pairs.into_iter().chain(std::iter::once(pair)).collect(),
        Some(pair_at) => pairs
            .into_iter()
            .enumerate()
            .map(|(index, each)| if index == pair_at { pair.clone() } else { each })
            .collect(),
    };
    *option = format!("{}={}", before_equals(option), next.join(","));
}

/// Feature: connection.string-secrets — the secrets put back: the password after the user as `:password` (for Redis
/// with no user name, as `:password@` before the host); a secret option set to its value.
#[must_use]
pub fn with_secrets(connection_string: &str, secrets: &StringSecrets) -> String {
    let Some(uri) = uri_parts(connection_string) else {
        return connection_string.to_owned();
    };
    let user = split_credentials(uri.credentials.as_deref()).user;
    let credentials = match &secrets.password {
        None => uri.credentials.clone(),
        Some(password) => Some(format!("{}:{password}", user.unwrap_or_default())),
    };
    let options = if is_mongo(&uri) { options_with(&uri.options, &secrets.options) } else { uri.options.clone() };
    join_uri(&UriParts { options, credentials, ..uri })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets(password: Option<&str>, options: &[(&str, &str)]) -> StringSecrets {
        StringSecrets {
            password: password.map(str::to_owned),
            options: options.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
        }
    }

    fn without(text: &str, mode: SecretsMode) -> (String, StringSecrets) {
        let found = without_secrets(text, mode);
        (found.connection_string, found.secrets)
    }

    mod connection_string_secrets {
        use super::*;

        #[test]
        fn takes_the_password_out() {
            assert_eq!(
                without("mongodb://ada:p%40ss@db1:27017/app", SecretsMode::Shown),
                ("mongodb://ada@db1:27017/app".to_owned(), secrets(Some("p%40ss"), &[]))
            );
            assert_eq!(
                without("redis://:s3cret@cache/1", SecretsMode::Shown),
                ("redis://cache/1".to_owned(), secrets(Some("s3cret"), &[]))
            );
        }

        #[test]
        fn leaves_a_secret_option_empty_when_shown_and_removes_it_when_removed() {
            let text = "mongodb://ada@h/?proxyHost=p&proxyPassword=pp&appName=x";
            assert_eq!(
                without(text, SecretsMode::Shown),
                (
                    "mongodb://ada@h/?proxyHost=p&proxyPassword=&appName=x".to_owned(),
                    secrets(None, &[("proxyPassword", "pp")])
                )
            );
            assert_eq!(without(text, SecretsMode::Removed).0, "mongodb://ada@h/?proxyHost=p&appName=x");
        }

        #[test]
        fn takes_the_session_token_out_of_auth_mechanism_properties() {
            let text = "mongodb://k:s@h/?authMechanism=MONGODB-AWS&authMechanismProperties=AWS_SESSION_TOKEN:tok";
            assert_eq!(
                without(text, SecretsMode::Shown),
                (
                    "mongodb://k@h/?authMechanism=MONGODB-AWS&authMechanismProperties=AWS_SESSION_TOKEN:".to_owned(),
                    secrets(Some("s"), &[("AWS_SESSION_TOKEN", "tok")])
                )
            );
            assert_eq!(without(text, SecretsMode::Removed).0, "mongodb://k@h/?authMechanism=MONGODB-AWS");
            assert_eq!(
                without(
                    "mongodb://h/?authMechanismProperties=SERVICE_NAME:x,AWS_SESSION_TOKEN:tok",
                    SecretsMode::Removed
                )
                .0,
                "mongodb://h/?authMechanismProperties=SERVICE_NAME:x"
            );
        }

        #[test]
        fn compares_option_names_ignoring_case_and_keeps_the_spelling_of_the_others() {
            assert_eq!(
                without("mongodb://h/?ProxyPassword=pp&APPNAME=x", SecretsMode::Shown),
                ("mongodb://h/?ProxyPassword=&APPNAME=x".to_owned(), secrets(None, &[("proxyPassword", "pp")]))
            );
        }

        #[test]
        fn leaves_a_connection_string_with_no_secret_unchanged() {
            let text = "mongodb://CN=me@h/?authMechanism=MONGODB-X509";
            assert_eq!(without(text, SecretsMode::Shown), (text.to_owned(), secrets(None, &[])));
            assert_eq!(
                without("mongodb://a:1,b:2/db?replicaSet=rs0", SecretsMode::Removed).0,
                "mongodb://a:1,b:2/db?replicaSet=rs0"
            );
        }

        #[test]
        fn puts_a_typed_password_back_percent_encoded() {
            assert_eq!(
                with_secrets("mongodb://ada@db1/app", &secrets(Some(&encode_password("p@ss")), &[])),
                "mongodb://ada:p%40ss@db1/app"
            );
            assert_eq!(
                with_secrets("redis://cache/1", &secrets(Some(&encode_password("p@ss")), &[])),
                "redis://:p%40ss@cache/1"
            );
        }

        #[test]
        fn puts_the_secret_options_back_in_their_place_or_at_the_end() {
            assert_eq!(
                with_secrets(
                    "mongodb://ada@h/?proxyHost=p&proxyPassword=&appName=x",
                    &secrets(None, &[("proxyPassword", "pp")])
                ),
                "mongodb://ada@h/?proxyHost=p&proxyPassword=pp&appName=x"
            );
            assert_eq!(
                with_secrets("mongodb://h/db", &secrets(None, &[("tlsCertificateKeyFilePassword", "kp")])),
                "mongodb://h/db?tlsCertificateKeyFilePassword=kp"
            );
            assert_eq!(
                with_secrets(
                    "mongodb://k@h/?authMechanismProperties=SERVICE_NAME:x,AWS_SESSION_TOKEN:",
                    &secrets(None, &[("AWS_SESSION_TOKEN", "new")])
                ),
                "mongodb://k@h/?authMechanismProperties=SERVICE_NAME:x,AWS_SESSION_TOKEN:new"
            );
            assert_eq!(
                with_secrets("mongodb://k@h/", &secrets(None, &[("AWS_SESSION_TOKEN", "t")])),
                "mongodb://k@h/?authMechanismProperties=AWS_SESSION_TOKEN:t"
            );
        }

        #[test]
        fn gives_back_the_connection_string_it_took_the_secrets_from() {
            let text = "mongodb://ada:p%40ss@db1:27017,db2/app?proxyPassword=pp&authMechanismProperties=AWS_SESSION_TOKEN:tok&w=1";
            let found = without_secrets(text, SecretsMode::Shown);
            assert_eq!(with_secrets(&found.connection_string, &found.secrets), text);
        }
    }
}
