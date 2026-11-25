//! Ported from `src/features/key/pattern.ts`
//! Feature: key.pattern. Turns the text of the pattern field, or a namespace, into the pattern `SCAN … MATCH` receives,
//! so that a plain word finds the keys that contain it.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// What the pattern is made from: the text typed, or a namespace with its separator (`orders:`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PatternInput {
    /// The text typed.
    Typed {
        /// The text.
        text: String,
    },
    /// A namespace with its separator.
    Namespace {
        /// The namespace.
        namespace: String,
    },
}

/// The pattern sent, and whether the text was plain (a word, not a glob).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeyPattern {
    /// The pattern.
    pub pattern: String,
    /// Whether the text was plain.
    pub plain: bool,
}

/// The pattern of every key.
pub const EVERY_KEY: &str = "*";

/// A namespace's name with `\` before each `*`, `?`, `[`, `]` and `\`, so that `MATCH` reads it as itself.
#[must_use]
pub fn escaped_for_match(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if matches!(character, '*' | '?' | '[' | ']' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Whether a text is a glob: it holds `*`, `?`, `[` or `\`.
#[must_use]
pub fn is_glob(typed: &str) -> bool {
    typed.contains(['*', '?', '[', '\\'])
}

/// Feature: key.pattern — the pattern: a namespace gives its escaped name and `*`; an empty text `*`; a glob as it is;
/// any other text `*<text>*`, plain. Nothing is trimmed and no letter changes case.
#[must_use]
pub fn pattern(input: &PatternInput) -> KeyPattern {
    match input {
        PatternInput::Namespace { namespace } => {
            KeyPattern { pattern: format!("{}*", escaped_for_match(namespace)), plain: false }
        }
        PatternInput::Typed { text } if text.is_empty() => KeyPattern { pattern: EVERY_KEY.to_owned(), plain: false },
        PatternInput::Typed { text } if is_glob(text) => KeyPattern { pattern: text.clone(), plain: false },
        PatternInput::Typed { text } => KeyPattern { pattern: format!("*{text}*"), plain: true },
    }
}

/// Whether a name matches a pattern as `MATCH` reads it (Redis's `stringmatchlen`): `*`, `?`, sets with ranges and
/// `^`, and `\` that takes the next character literally. Compared character by character, with case.
#[must_use]
pub fn matches(glob_pattern: &str, name: &str) -> bool {
    let glob: Vec<char> = glob_pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    match_from(&glob, 0, &name, 0)
}

fn match_from(glob: &[char], at: usize, name: &[char], from: usize) -> bool {
    let mut g = at;
    let mut n = from;
    while let Some(character) = glob.get(g) {
        if *character == '*' {
            return (n..=name.len()).any(|next| match_from(glob, g + 1, name, next));
        }
        let Some(current) = name.get(n) else {
            return false;
        };
        let Some(step) = match_one(glob, g, *current) else {
            return false;
        };
        g = step;
        n += 1;
    }
    n == name.len()
}

/// Matches one character of the name at `g` of the pattern; the place after the part of the pattern, or none.
fn match_one(glob: &[char], g: usize, character: char) -> Option<usize> {
    match glob.get(g) {
        Some('?') => Some(g + 1),
        Some('[') => match_set(glob, g + 1, character),
        Some('\\') if g + 1 < glob.len() => (glob.get(g + 1) == Some(&character)).then_some(g + 2),
        part => (part == Some(&character)).then_some(g + 1),
    }
}

/// Two characters compared as JavaScript compares strings: by their UTF-16 code units.
fn compare(left: char, right: char) -> Ordering {
    let mut left_units = [0; 2];
    let mut right_units = [0; 2];
    let left = left.encode_utf16(&mut left_units);
    let right = right.encode_utf16(&mut right_units);
    (*left).cmp(&*right)
}

fn match_set(glob: &[char], start: usize, character: char) -> Option<usize> {
    let mut g = start;
    let negated = glob.get(g) == Some(&'^');
    if negated {
        g += 1;
    }
    let mut found = false;
    while g < glob.len() && glob.get(g) != Some(&']') {
        if glob.get(g) == Some(&'\\') {
            g += 1;
        }
        // An escaping `\` at the end reads as the empty text, which no character equals.
        let low = glob.get(g).copied();
        if glob.get(g + 1) == Some(&'-') && g + 2 < glob.len() && glob.get(g + 2) != Some(&']') {
            if let (Some(low), Some(high)) = (low, glob.get(g + 2).copied()) {
                let (from, to) = if compare(low, high) == Ordering::Greater { (high, low) } else { (low, high) };
                found = found
                    || (compare(character, from) != Ordering::Less && compare(character, to) != Ordering::Greater);
            }
            g += 3;
        } else {
            found = found || low == Some(character);
            g += 1;
        }
    }
    (found != negated).then_some(g + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod key_pattern {
        use super::*;

        fn typed(text: &str) -> KeyPattern {
            pattern(&PatternInput::Typed { text: text.to_owned() })
        }

        fn namespace(namespace: &str) -> KeyPattern {
            pattern(&PatternInput::Namespace { namespace: namespace.to_owned() })
        }

        #[test]
        fn gives_the_typed_text_the_pattern() {
            let cases = [
                ("", "*", false),
                ("orders", "*orders*", true),
                ("orders:", "*orders:*", true),
                ("orders:*", "orders:*", false),
                ("user:?", "user:?", false),
                ("user:[0-9]*", "user:[0-9]*", false),
                ("50%", "*50%*", true),
                ("what\\?", "what\\?", false),
                ("a b", "*a b*", true),
                ("Orders", "*Orders*", true),
            ];
            for (text, expected, plain) in cases {
                assert_eq!(typed(text), KeyPattern { pattern: expected.to_owned(), plain }, "{text}");
            }
        }

        #[test]
        fn gives_the_namespaces_orders_and_a_1_the_patterns_orders_and_a_1() {
            assert_eq!(namespace("orders:"), KeyPattern { pattern: "orders:*".to_owned(), plain: false });
            assert_eq!(namespace("a[1]:"), KeyPattern { pattern: "a\\[1\\]:*".to_owned(), plain: false });
        }

        #[test]
        fn makes_from_a_namespace_a_pattern_that_matches_every_key_starting_with_it_and_no_other() {
            for name in ["orders:", "a[1]:", "what?:", "x*y\\:"] {
                let made = namespace(name).pattern;
                assert!(matches(&made, &format!("{name}42")), "{name}");
                assert!(matches(&made, name), "{name}");
                assert!(!matches(&made, &format!("z{name}42")), "{name}");
                let shorter: String = name.chars().take(name.chars().count() - 1).collect();
                assert!(!matches(&made, &shorter), "{name}");
            }
            assert!(!matches("*Orders*", "orders:1"));
            assert!(matches("what\\?", "what?"));
            assert!(!matches("what\\?", "whatx"));
        }

        #[test]
        fn keeps_a_leading_space_in_the_pattern() {
            assert_eq!(typed(" orders"), KeyPattern { pattern: "* orders*".to_owned(), plain: true });
        }

        #[test]
        fn reads_sets_with_ranges_and_negation() {
            assert!(matches("user:[0-9]", "user:7"));
            assert!(matches("user:[9-0]", "user:7"));
            assert!(!matches("user:[^0-9]", "user:7"));
            assert!(matches("[a\\]]", "]"));
        }
    }
}
