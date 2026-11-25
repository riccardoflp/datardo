//! Ported from `src/features/manage/name-rules.ts`
//! Feature: manage.name-rules. The names of databases and collections Datardo refuses while they are typed, before
//! asking MongoDB, whose messages say less. The rules are checked in order, and the first that fails decides; the
//! checks against existing names come after them, in the features that use them.

use super::text::names;
use datardo_shared::question::TextRule;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

/// What a name is of.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NameKind {
    /// A database.
    Database,
    /// A collection.
    Collection,
}

/// The longest name of a database, in bytes of UTF-8.
pub const LONGEST_DATABASE_NAME: usize = 63;

/// The characters a database name cannot hold: `/[ /\\."$*<>:|?]/u`, and NUL.
fn is_database_character(character: char) -> bool {
    matches!(character, ' ' | '/' | '\\' | '.' | '"' | '$' | '*' | '<' | '>' | ':' | '|' | '?' | '\u{0}')
}

fn database_error(name: &str) -> Option<String> {
    if name.chars().any(is_database_character) {
        return Some(names::DATABASE_CHARACTERS.to_owned());
    }
    (name.len() > LONGEST_DATABASE_NAME).then(|| names::DATABASE_LENGTH.to_owned())
}

fn collection_error(name: &str) -> Option<String> {
    if name.contains(['$', '\u{0}']) {
        return Some(names::COLLECTION_DOLLAR.to_owned());
    }
    if name.starts_with("system.") {
        return Some(names::COLLECTION_SYSTEM.to_owned());
    }
    (name.starts_with('.') || name.ends_with('.')).then(|| names::COLLECTION_DOT.to_owned())
}

/// Feature: manage.name-rules — the message shown under the field for `name`, trimmed; `None` when it is valid.
#[must_use]
pub fn name_error(kind: NameKind, name: &str) -> Option<String> {
    let trimmed = js_trim(name);
    if trimmed.is_empty() {
        return Some(names::EMPTY.to_owned());
    }
    match kind {
        NameKind::Database => database_error(trimmed),
        NameKind::Collection => collection_error(trimmed),
    }
}

/// The rules of a field that takes a name, as the dialog checks them while typing: those a pattern can say, in the
/// order of [`name_error`]. The length in bytes is checked by [`name_error`] when the form is answered.
#[must_use]
pub fn name_rules(kind: NameKind) -> Vec<TextRule> {
    let empty = TextRule::NotEmpty { message: names::EMPTY.to_owned() };
    let pattern =
        |pattern: &str, message: &str| TextRule::Pattern { pattern: pattern.to_owned(), message: message.to_owned() };
    match kind {
        NameKind::Database => vec![empty, pattern("^\\s*[^ /\\\\.\"$*<>:|?\\u0000]*\\s*$", names::DATABASE_CHARACTERS)],
        NameKind::Collection => vec![
            empty,
            pattern("^[^$\\u0000]*$", names::COLLECTION_DOLLAR),
            pattern("^(?!\\s*system\\.)", names::COLLECTION_SYSTEM),
            pattern("^\\s*(?!\\.)(?:.*[^.\\s])?\\s*$", names::COLLECTION_DOT),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHARACTERS: &str = "A database name cannot contain spaces or / \\ . \" $ * < > : | ?";

    fn error(kind: NameKind, name: &str) -> Option<String> {
        name_error(kind, name)
    }

    mod manage_name_rules {
        use super::*;

        #[test]
        fn gives_each_name_of_the_examples_its_message() {
            assert_eq!(error(NameKind::Database, "shop"), None);
            assert_eq!(error(NameKind::Database, "my shop").as_deref(), Some(CHARACTERS));
            assert_eq!(
                error(NameKind::Database, &"a".repeat(64)).as_deref(),
                Some("A database name is at most 63 bytes")
            );
            assert_eq!(
                error(NameKind::Database, &"é".repeat(32)).as_deref(),
                Some("A database name is at most 63 bytes")
            );
            assert_eq!(error(NameKind::Collection, "orders.2024"), None);
            assert_eq!(
                error(NameKind::Collection, "system.users").as_deref(),
                Some("Names starting with \"system.\" are reserved")
            );
            assert_eq!(
                error(NameKind::Collection, "orders.").as_deref(),
                Some("A collection name cannot start or end with a dot")
            );
            assert_eq!(error(NameKind::Collection, "$orders").as_deref(), Some("A collection name cannot contain $"));
            assert_eq!(error(NameKind::Database, "").as_deref(), Some("Enter a name"));
            assert_eq!(error(NameKind::Collection, "").as_deref(), Some("Enter a name"));
        }

        #[test]
        fn decides_by_the_first_rule_that_fails_system_users_with_a_dollar_is_refused_for_its_dollar() {
            assert_eq!(
                error(NameKind::Collection, "$system.users").as_deref(),
                Some("A collection name cannot contain $")
            );
        }

        #[test]
        fn refuses_each_character_of_a_database_name_and_nul() {
            for character in ['/', '\\', '.', '"', '$', '*', '<', '>', ':', '|', '?', '\u{0}'] {
                assert_eq!(error(NameKind::Database, &format!("a{character}b")).as_deref(), Some(CHARACTERS));
            }
            assert_eq!(error(NameKind::Collection, "a\u{0}b").as_deref(), Some("A collection name cannot contain $"));
            assert_eq!(error(NameKind::Database, &"a".repeat(63)), None);
        }

        #[test]
        fn checks_the_name_trimmed() {
            assert_eq!(error(NameKind::Database, " shop "), None);
            assert_eq!(error(NameKind::Collection, "  ").as_deref(), Some("Enter a name"));
        }

        #[test]
        fn gives_the_dialog_the_rules_in_the_order_of_name_error() {
            let messages = |kind| -> Vec<String> {
                name_rules(kind)
                    .into_iter()
                    .map(|rule| match rule {
                        TextRule::NotEmpty { message } | TextRule::Pattern { message, .. } => message,
                        _ => String::new(),
                    })
                    .collect()
            };
            assert_eq!(messages(NameKind::Database), ["Enter a name", CHARACTERS]);
            assert_eq!(
                messages(NameKind::Collection),
                [
                    "Enter a name",
                    "A collection name cannot contain $",
                    "Names starting with \"system.\" are reserved",
                    "A collection name cannot start or end with a dot",
                ]
            );
        }
    }
}
