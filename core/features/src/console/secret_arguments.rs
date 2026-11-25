//! Ported from `src/features/console/secret-arguments.ts`
//! Feature: console.secret-arguments
//!
//! Marks the arguments of a command that hold a password, so that the output, the confirmation, the Log and the
//! history never show one. Names and option words are compared without case; a script is not read, so a password
//! written inside the text of `EVAL` is not found.

use super::parse_line::{ReadLine, command_arguments};
use super::types::{CommandArguments, upper_words};
use datardo_shared::json::Bytes;

/// What a secret argument is written as.
pub const MASKED_ARGUMENT: &str = "***";

/// The parameters of `CONFIG SET` whose value is a secret: `requirepass`, and names ending as a password's do.
#[must_use]
pub fn is_secret_parameter(parameter: &str) -> bool {
    let lower = parameter.to_lowercase();
    ["pass", "password", "auth", "secret"].iter().any(|ending| lower.ends_with(ending))
}

fn auth_secrets(words: &[String]) -> Vec<usize> {
    match words.len() {
        2 => vec![1],
        length if length >= 3 => vec![2],
        _ => vec![],
    }
}

fn word(words: &[String], index: usize) -> Option<&str> {
    words.get(index).map(String::as_str)
}

/// `HELLO <version> [AUTH <username> <password>] [SETNAME <name>]`: the second argument after `AUTH`.
fn hello_secrets(words: &[String]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut index = 2;
    while index < words.len() {
        if word(words, index) == Some("AUTH") {
            if index + 2 < words.len() {
                found.push(index + 2);
            }
            index += 3;
        } else {
            index += if word(words, index) == Some("SETNAME") { 2 } else { 1 };
        }
    }
    found
}

/// `MIGRATE <host> <port> <key> <db> <timeout> …`: after `AUTH` and the second after `AUTH2`, before `KEYS`.
fn migrate_secrets(words: &[String]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut index = 6;
    while index < words.len() && word(words, index) != Some("KEYS") {
        let secret = match word(words, index) {
            Some("AUTH") => Some(index + 1),
            Some("AUTH2") => Some(index + 2),
            _ => None,
        };
        if let Some(secret) = secret.filter(|secret| *secret < words.len()) {
            found.push(secret);
        }
        index = secret.map_or(index + 1, |secret| secret + 1);
    }
    found
}

/// `CONFIG SET <parameter> <value> …`: the value of every parameter that is a secret.
fn config_set_secrets(words: &[String]) -> Vec<usize> {
    (2..words.len().saturating_sub(1))
        .step_by(2)
        .filter(|index| is_secret_parameter(word(words, *index).unwrap_or("")))
        .map(|index| index + 1)
        .collect()
}

/// `ACL SETUSER <username> <rule> …`: every rule that adds or removes a password or its hash.
fn acl_set_user_secrets(command: &[Bytes]) -> Vec<usize> {
    command
        .iter()
        .enumerate()
        .filter(|(index, argument)| *index >= 3 && matches!(argument.0.first(), Some(b'>' | b'<' | b'#' | b'!')))
        .map(|(index, _)| index)
        .collect()
}

/// Feature: console.secret-arguments — the positions (from 0, the name being 0) of the secret arguments.
#[must_use]
pub fn secret_arguments(command: &[Bytes]) -> Vec<usize> {
    let words = upper_words(command);
    let second = word(&words, 1);
    match word(&words, 0).unwrap_or("") {
        "AUTH" => auth_secrets(&words),
        "HELLO" => hello_secrets(&words),
        "MIGRATE" => migrate_secrets(&words),
        "CONFIG" if second == Some("SET") => config_set_secrets(&words),
        "ACL" if second == Some("SETUSER") => acl_set_user_secrets(command),
        _ => vec![],
    }
}

/// The arguments with each secret replaced by the bytes of `***`, as the step's text and the Log write them.
#[must_use]
pub fn masked_arguments(command: &[Bytes]) -> CommandArguments {
    let secrets = secret_arguments(command);
    command
        .iter()
        .enumerate()
        .map(
            |(index, argument)| {
                if secrets.contains(&index) { Bytes::from_text(MASKED_ARGUMENT) } else { argument.clone() }
            },
        )
        .collect()
}

/// A line as typed, each secret argument replaced by `***`, as the output and **Copy command** show it. A line that
/// cannot be read has no argument to mask and is given back as it is.
#[must_use]
pub fn masked_line(line: &str) -> String {
    let ReadLine::Arguments { arguments, spans } = command_arguments(line) else {
        return line.to_owned();
    };
    let mut secrets = secret_arguments(&arguments);
    secrets.sort_unstable_by(|first, second| second.cmp(first));
    let mut masked: Vec<u16> = line.encode_utf16().collect();
    for position in secrets {
        if let Some(span) = spans.get(position) {
            let before = masked.get(..span.start).unwrap_or_default();
            let after = masked.get(span.end..).unwrap_or_default();
            masked = [before, &MASKED_ARGUMENT.encode_utf16().collect::<Vec<u16>>(), after].concat();
        }
    }
    String::from_utf16_lossy(&masked)
}

/// Whether a line holds a secret argument, or is an `AUTH`, or a `HELLO` with the word `AUTH`: never kept.
#[must_use]
pub fn holds_secret(command: &[Bytes]) -> bool {
    let words = upper_words(command);
    let name = word(&words, 0);
    !secret_arguments(command).is_empty()
        || name == Some("AUTH")
        || (name == Some("HELLO") && words.iter().skip(1).any(|each| each == "AUTH"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::parse_line::arguments_or_none;

    const ROWS: &[(&str, &[usize], &str)] = &[
        ("AUTH s3cret", &[1], "AUTH ***"),
        ("auth app s3cret", &[2], "auth app ***"),
        ("HELLO 3 AUTH app s3cret SETNAME cli", &[4], "HELLO 3 AUTH app *** SETNAME cli"),
        (
            "MIGRATE 10.0.0.5 6379 \"\" 0 5000 AUTH2 app s3cret KEYS orders:1 AUTH",
            &[8],
            "MIGRATE 10.0.0.5 6379 \"\" 0 5000 AUTH2 app *** KEYS orders:1 AUTH",
        ),
        ("CONFIG SET requirepass s3cret", &[3], "CONFIG SET requirepass ***"),
        ("CONFIG SET maxmemory 1gb masterauth s3cret", &[5], "CONFIG SET maxmemory 1gb masterauth ***"),
        ("CONFIG SET maxmemory 1gb", &[], "CONFIG SET maxmemory 1gb"),
        ("ACL SETUSER app on >s3cret ~orders:* +get", &[4], "ACL SETUSER app on *** ~orders:* +get"),
        ("GET AUTH", &[], "GET AUTH"),
        ("AUTH", &[], "AUTH"),
    ];

    mod console_secret_arguments {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_positions_and_its_text() {
            for (line, positions, shown) in ROWS {
                assert_eq!(secret_arguments(&arguments_or_none(line)), positions.to_vec(), "{line}");
                assert_eq!(masked_line(line), *shown, "{line}");
            }
        }

        /// The TypeScript reads the text of the step through `runner.step-text`, not ported yet: here, the masked
        /// arguments themselves.
        #[test]
        fn never_leaves_s3cret_in_the_text_of_the_step_the_confirmation_and_the_log_show() {
            for (line, _, _) in ROWS {
                let masked = masked_arguments(&arguments_or_none(line));
                assert!(masked.iter().all(|each| each.as_text() != Some("s3cret")), "{line}");
            }
            assert_eq!(masked_arguments(&arguments_or_none("auth app s3cret")), arguments_or_none("auth app ***"));
        }

        #[test]
        fn does_not_mask_the_key_auth_of_the_migrate_example_after_keys_and_it_masks_nothing() {
            let line = "MIGRATE 10.0.0.5 6379 \"\" 0 5000 KEYS orders:1 AUTH";
            assert_eq!(secret_arguments(&arguments_or_none(line)), Vec::<usize>::new());
            assert_eq!(secret_arguments(&arguments_or_none("MIGRATE h 6379 \"\" 0 5000 AUTH pw KEYS AUTH x")), vec![7]);
        }

        #[test]
        fn marks_the_values_of_every_parameter_that_ends_as_a_password_and_the_rules_of_a_password_of_acl_setuser() {
            assert_eq!(
                secret_arguments(&arguments_or_none(
                    "CONFIG SET tls-key-file-pass a tls-client-key-file-pass b x-secret c"
                )),
                vec![3, 5, 7]
            );
            assert_eq!(secret_arguments(&arguments_or_none("acl setuser app <old #abc !def on")), vec![3, 4, 5]);
        }

        #[test]
        fn finds_no_secret_at_a_position_the_command_does_not_have() {
            assert_eq!(secret_arguments(&arguments_or_none("HELLO 3 AUTH app")), Vec::<usize>::new());
            assert_eq!(secret_arguments(&arguments_or_none("CONFIG SET requirepass")), Vec::<usize>::new());
            assert_eq!(
                secret_arguments(&arguments_or_none("EVAL \"redis.call('AUTH', 's3cret')\" 0")),
                Vec::<usize>::new()
            );
        }
    }
}
