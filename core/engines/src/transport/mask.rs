//! Errors of the drivers without secrets (R14.1; `connection.secrets`): a driver may quote the connection string, the
//! password or a key password in its message, which then reaches the Log and the window. Ported from
//! `src/engines/transport/mask.ts`.

use crate::error::EngineError;
use crate::settings::ClientSettings;

/// What replaces a secret in a message.
pub const MASKED: &str = "***";

/// `decodeURIComponent`: the text with its `%XX` sequences decoded, or the text itself when they are not valid UTF-8
/// or not well formed.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = bytes.get(index + 1..index + 3).and_then(|pair| std::str::from_utf8(pair).ok());
            match digits.and_then(|pair| u8::from_str_radix(pair, 16).ok()) {
                Some(byte) => {
                    out.push(byte);
                    index += 3;
                }
                // Not percent-encoded: the text itself is the secret.
                None => return text.to_owned(),
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// The password of `scheme://user:password@`, as written.
fn uri_password(text: &str) -> Option<&str> {
    let scheme_end = text.find("://")?;
    let scheme = &text[..scheme_end];
    let mut chars = scheme.chars();
    let first_is_letter = chars.next().is_some_and(|first| first.is_ascii_alphabetic());
    if !first_is_letter || !chars.all(|each| each.is_ascii_alphanumeric() || "+.-".contains(each)) {
        return None;
    }
    let rest = &text[scheme_end + 3..];
    let user_end = rest.find(|each: char| ":@/?#".contains(each))?;
    if !rest[user_end..].starts_with(':') {
        return None;
    }
    let after = &rest[user_end + 1..];
    let password_end = after.find(|each: char| "@/?#".contains(each))?;
    after[password_end..].starts_with('@').then(|| &after[..password_end])
}

/// Every value of `name=` in the text, the name in any case, up to `&` or `#`.
fn option_values<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let lower = text.to_ascii_lowercase();
    let wanted = format!("{}=", name.to_ascii_lowercase());
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&wanted) {
        let start = from + at + wanted.len();
        let end = text[start..].find(['&', '#']).map_or(text.len(), |end| start + end);
        found.push(&text[start..end]);
        from = end.max(start);
    }
    found
}

/// The session token of `AWS_SESSION_TOKEN:` (or `%3A`), up to `&`, `,` or `#`.
fn session_token(text: &str) -> Option<&str> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find("aws_session_token")?;
    let after = at + "aws_session_token".len();
    let start = if lower[after..].starts_with(':') {
        after + 1
    } else if lower[after..].starts_with("%3a") {
        after + 3
    } else {
        return None;
    };
    let end = text[start..].find(['&', ',', '#']).map_or(text.len(), |end| start + end);
    Some(&text[start..end])
}

/// The secrets of the settings, as written and decoded, longest first so that a longer one is masked whole.
#[must_use]
pub fn secrets_of(settings: &ClientSettings) -> Vec<String> {
    let string = settings.connection_string.as_str();
    let mut given: Vec<&str> = Vec::new();
    given.extend(uri_password(string));
    given.extend(option_values(string, "proxyPassword"));
    given.extend(option_values(string, "tlsCertificateKeyFilePassword"));
    given.extend(session_token(string));
    given.extend(settings.tls.as_ref().and_then(|tls| tls.certificate_key_file_password.as_deref()));
    if let Some(ssh) = &settings.ssh {
        given.extend(ssh.password.as_deref());
        given.extend(ssh.passphrase.as_deref());
    }
    let mut found: Vec<String> = Vec::new();
    for each in given.into_iter().filter(|each| !each.is_empty()) {
        for secret in [each.to_owned(), decoded(each)] {
            if !found.contains(&secret) {
                found.push(secret);
            }
        }
    }
    // Stable, as JavaScript's sort: secrets of the same length keep their order.
    found.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    found
}

/// The text with every `//user:password@` written `//user:***@`.
fn mask_uri_passwords(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
            let mut end = index + 2;
            while end < chars.len() && !":/@".contains(chars[end]) && !chars[end].is_whitespace() {
                end += 1;
            }
            if chars.get(end) == Some(&':') {
                let mut after = end + 1;
                while after < chars.len() && !"@/".contains(chars[after]) && !chars[after].is_whitespace() {
                    after += 1;
                }
                if chars.get(after) == Some(&'@') {
                    out.extend(&chars[index..end]);
                    out.push(':');
                    out.push_str(MASKED);
                    out.push('@');
                    index = after + 1;
                    continue;
                }
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

/// A message with every secret replaced by `***`, and any `user:password@` of a URI too.
#[must_use]
pub fn mask_text(text: &str, secrets: &[String]) -> String {
    let mut result = mask_uri_passwords(text);
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        result = result.replace(secret.as_str(), MASKED);
    }
    result
}

/// An error whose message holds no secret; its code and facts are kept.
#[must_use]
pub fn masked_error(error: EngineError, secrets: &[String]) -> EngineError {
    EngineError { message: mask_text(&error.message, secrets), ..error }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{ClientSsh, ClientTls};
    use datardo_shared::connection::{SshAuthentication, SshSettings};
    use datardo_shared::engine_request::EngineName;

    fn settings() -> ClientSettings {
        let mut settings = ClientSettings::new(
            EngineName::Mongodb,
            "mongodb://ada:p%40ss@db1/?proxyPassword=px&authMechanismProperties=AWS_SESSION_TOKEN:tok",
            1000,
        );
        settings.tls = Some(ClientTls { certificate_key_file_password: Some("keypw".into()), ..ClientTls::default() });
        settings.ssh = Some(ClientSsh {
            settings: SshSettings {
                host: "b".into(),
                port: 22,
                username: "u".into(),
                authentication: SshAuthentication::Password,
                private_key_file: None,
            },
            password: Some("sshpw".into()),
            passphrase: None,
        });
        settings
    }

    mod the_masking_of_secrets_in_the_errors_of_the_drivers {
        use super::*;

        #[test]
        fn finds_every_secret_written_and_decoded() {
            let secrets = secrets_of(&settings());
            for each in ["p%40ss", "p@ss", "px", "tok", "keypw", "sshpw"] {
                assert!(secrets.iter().any(|secret| secret == each), "{each} is missing");
            }
        }

        #[test]
        fn replaces_each_secret_and_any_user_password_by_stars() {
            let secrets = secrets_of(&settings());
            let text = mask_text("failed for mongodb://ada:p%40ss@db1 with p@ss, px, tok, keypw and sshpw", &secrets);
            assert_eq!(text, "failed for mongodb://ada:***@db1 with ***, ***, ***, *** and ***");
            assert_eq!(mask_text("redis://:other@cache", &[]), "redis://:***@cache");
        }

        #[test]
        fn keeps_the_code_of_the_driver() {
            let error = EngineError::with_code("WRONGPASS for p@ss", "WRONGPASS");
            let masked = masked_error(error, &["p@ss".to_owned()]);
            assert_eq!(masked.message, "WRONGPASS for ***");
            assert_eq!(masked.code, Some("WRONGPASS".into()));
        }
    }
}
