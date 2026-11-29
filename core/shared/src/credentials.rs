//! A text without the user and the password of the connection strings it quotes (R14.1; `runner.error`,
//! `connection.secrets`). An error can quote the connection string it was given: a driver's does, for one it cannot
//! read, which is also when the password is where no parser would look for it (a `/`, an `@` or a `:` in it, no host
//! after it). So everything between the scheme's `//` and the last `@` of the connection string goes, whatever it is.
//! Ported from Mongoster 0.11.0's `src/shared/plainText.ts › noCredentials`.

use crate::js::is_js_space;

/// What takes the place of the user and the password.
pub const ELIDED: &str = "…";

/// A letter of `[a-z]` as a regular expression with `iu` reads it: either case, and `ſ` and `K` (the Kelvin sign).
fn folded(character: char) -> char {
    match character {
        'ſ' => 's',
        '\u{212A}' => 'k',
        _ => character.to_ascii_lowercase(),
    }
}

fn is_scheme_character(character: char) -> bool {
    let character = folded(character);
    character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '+' | '.' | '-')
}

/// Where a connection string quoted in a text ends: at a space, a quote, `<` or `>`.
fn ends_quote(character: char) -> bool {
    is_js_space(character) || matches!(character, '"' | '\'' | '`' | '<' | '>')
}

/// The index of the last `@` of the connection string whose credentials start at `start`: before the next space,
/// quote, `<` or `>`.
fn last_at(characters: &[char], start: usize) -> Option<usize> {
    let mut found = None;
    let mut index = start;
    while let Some(character) = characters.get(index).filter(|character| !ends_quote(**character)) {
        if *character == '@' {
            found = Some(index);
        }
        index += 1;
    }
    found
}

/// The text with every connection string in it (a scheme, then `://`) written without its user and its password:
/// everything between `//` and the last `@` before the next space, quote, `<` or `>` goes, and `…` takes its place,
/// as `/([a-z][a-z0-9+.-]*:\/\/)[^\s"'`<>]*@/giu` written as `$1…@` does. A connection string without an `@` is left
/// as it is.
#[must_use]
pub fn without_credentials(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut written = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(character) = characters.get(at) {
        if !is_scheme_character(*character) {
            written.push(*character);
            at += 1;
            continue;
        }
        // A run of the characters of a scheme is one when it has a letter and `://` follows it.
        let mut end = at;
        while characters.get(end).is_some_and(|each| is_scheme_character(*each)) {
            end += 1;
        }
        let run = characters.get(at..end).unwrap_or_default();
        let scheme = run.iter().any(|each| folded(*each).is_ascii_lowercase())
            && characters.get(end..end + 3) == Some(&[':', '/', '/'][..]);
        match scheme.then(|| last_at(&characters, end + 3)).flatten() {
            Some(sign) => {
                written.extend(characters.get(at..end + 3).unwrap_or_default());
                written.push_str(ELIDED);
                written.push('@');
                at = sign + 1;
            }
            None => {
                written.extend(run);
                at = end;
            }
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_connection_strings_of_a_text_without_their_credentials {
        use super::*;

        #[test]
        fn takes_out_everything_up_to_the_last_at_whatever_the_password_holds() {
            assert_eq!(without_credentials("failed for mongodb://app:s3cret@host"), "failed for mongodb://…@host");
            assert_eq!(
                without_credentials("Invalid connection string mongodb://ada:pa/ss@db1:27017/app"),
                "Invalid connection string mongodb://…@db1:27017/app"
            );
            assert_eq!(
                without_credentials("can't reach redis://:p@ss@cache:6379 nor rediss://u:p@h"),
                "can't reach redis://…@cache:6379 nor rediss://…@h"
            );
            assert_eq!(without_credentials("mongodb://ada@db1"), "mongodb://…@db1");
        }

        #[test]
        fn stops_at_a_quote_a_space_or_an_angle_bracket() {
            assert_eq!(
                without_credentials("Invalid connection string \"mongodb://ada:s3cret@/db\""),
                "Invalid connection string \"mongodb://…@/db\""
            );
            assert_eq!(
                without_credentials("Protocol and host list are required in \"mongodb+srv://ada:pa/ss@host/?a=1\""),
                "Protocol and host list are required in \"mongodb+srv://…@host/?a=1\""
            );
            assert_eq!(without_credentials("<MONGODB://u:p@h> and 'x@y'"), "<MONGODB://…@h> and 'x@y'");
        }

        #[test]
        fn leaves_a_text_with_no_credentials_as_it_is() {
            for text in [
                "connect ECONNREFUSED 127.0.0.1:27017",
                "mongodb://db1:27017,db2:27017/app?replicaSet=rs0",
                "mail ada@example.com about mongodb://h/",
            ] {
                assert_eq!(without_credentials(text), text);
            }
        }
    }
}
