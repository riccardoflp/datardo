//! Ported from `src/features/table/matching/regex.ts`
//! Regular expressions of a filter (`table.match`): MongoDB's as JavaScript's, with the options JavaScript has (`i`,
//! `m`, `s`) and `x` dropping the pattern's spaces and comments. Run on the strings of the page shown only.
//!
//! JavaScript's engine is `regress`, an ECMAScript one: with the flag `u` a string is matched by code points, without
//! it by UTF-16 code units, as JavaScript does.

use super::order::Found;
use super::refusal::{FilterRefusal, refuse_filter};
use crate::query::mongosh::ejson::{BsonType, json_object, object_field, text_of_json, wrapper_type};
use crate::table::text::match_ as text;
use datardo_shared::json::Json;
use datardo_shared::text_units::is_js_space;

/// A regular expression of JavaScript, compiled.
#[derive(Debug)]
pub struct JsRegex {
    regex: regress::Regex,
    /// Whether it has the flag `u`: it matches code points, not UTF-16 code units.
    unicode: bool,
}

impl JsRegex {
    /// Whether the expression matches somewhere in the text, as `test` says.
    #[must_use]
    pub fn test(&self, text: &str) -> bool {
        if self.unicode {
            self.regex.find(text).is_some()
        } else {
            let units: Vec<u16> = text.encode_utf16().collect();
            self.regex.find_from_ucs2(&units, 0).next().is_some()
        }
    }
}

/// Whether a value of a filter is a regular expression.
#[must_use]
pub fn is_regex_value(value: Option<&Json>) -> bool {
    json_object(value).is_some_and(|object| wrapper_type(object) == Some(BsonType::Regex))
}

/// The length, in bytes, of a class `[…]` at the start of the text, as `\[(?:\\.|[^\]\\])*\]` finds it; `None` when
/// none is there.
fn class_length(text: &str) -> Option<usize> {
    let mut characters = text.char_indices().skip(1).peekable();
    while let Some((at, character)) = characters.next() {
        match character {
            ']' => return Some(at + 1),
            '\\' => match characters.peek() {
                Some((_, next)) if !matches!(next, '\n' | '\r' | '\u{2028}' | '\u{2029}') => {
                    characters.next();
                }
                _ => return None,
            },
            _ => {}
        }
    }
    None
}

/// The pattern without its spaces and its comments from `#` to the end of the line, its escapes and classes kept:
/// what `/\\[\s\S]|\[(?:\\.|[^\]\\])*\]|#[^\n]*|\s+/gu` replaces.
fn without_spaces(pattern: &str) -> String {
    let mut kept = String::with_capacity(pattern.len());
    let mut rest = pattern;
    while let Some(character) = rest.chars().next() {
        let length = match character {
            '\\' => match rest[1..].chars().next() {
                Some(next) => {
                    let escape = 1 + next.len_utf8();
                    kept.push_str(&rest[..escape]);
                    escape
                }
                None => {
                    kept.push('\\');
                    1
                }
            },
            '[' => match class_length(rest) {
                Some(class) => {
                    kept.push_str(&rest[..class]);
                    class
                }
                None => {
                    kept.push('[');
                    1
                }
            },
            '#' => rest.find('\n').unwrap_or(rest.len()),
            _ if is_js_space(character) => {
                rest.char_indices().find(|(_, each)| !is_js_space(*each)).map_or(rest.len(), |(at, _)| at)
            }
            _ => {
                kept.push(character);
                character.len_utf8()
            }
        };
        rest = &rest[length..];
    }
    kept
}

/// `new RegExp(source, flags)`, or the message of the `SyntaxError` it throws.
fn compiled(source: &str, flags: &str) -> Result<JsRegex, String> {
    match regress::Regex::with_flags(source, flags) {
        Ok(regex) => Ok(JsRegex { regex, unicode: flags.contains('u') }),
        // A pattern JavaScript cannot read is the answer: the caller refuses it with the reason.
        Err(error) => Err(format!("Invalid regular expression: /{source}/{flags}: {}", error.text)),
    }
}

/// A pattern of MongoDB with its options as a JavaScript regular expression, or the refusal of the filter.
///
/// # Errors
/// The refusal of the filter, for a pattern JavaScript cannot read.
pub fn regex_of(pattern: &str, options: &str) -> Result<JsRegex, FilterRefusal> {
    let source = if options.contains('x') { without_spaces(pattern) } else { pattern.to_owned() };
    let mut flags = String::new();
    for option in options.chars().filter(|option| matches!(option, 'i' | 'm' | 's')) {
        if !flags.contains(option) {
            flags.push(option);
        }
    }
    // With `u` first, so that code points outside the first plane are one character; without it for the patterns
    // that `u` makes stricter than PCRE (an escaped letter that means nothing).
    if let Ok(unicode) = compiled(&source, &format!("{flags}u")) {
        return Ok(unicode);
    }
    match compiled(&source, &flags) {
        Ok(plain) => Ok(plain),
        Err(message) => refuse_filter(&text::bad_regex(pattern, &message)),
    }
}

/// The regular expression of a value of a filter that is one.
///
/// # Errors
/// The refusal of the filter, for a pattern JavaScript cannot read.
pub fn regex_of_value(value: &Json, options: Option<&str>) -> Result<JsRegex, FilterRefusal> {
    let inner = object_field(Some(value), "$regularExpression");
    let options = options.map_or_else(|| text_of_json(object_field(inner, "options"), ""), str::to_owned);
    regex_of(&text_of_json(object_field(inner, "pattern"), ""), &options)
}

/// Whether a found value is a string, or a symbol, that the expression matches.
#[must_use]
pub fn regex_matches(expression: &JsRegex, value: Found<'_>) -> bool {
    match value {
        Some(Json::String(written)) => expression.test(written),
        Some(value) => match object_field(Some(value), "$symbol") {
            Some(Json::String(written)) => expression.test(written),
            _ => false,
        },
        None => false,
    }
}

/// The expression of `$regex`, with `$options` when given.
///
/// # Errors
/// The refusal of the filter: options that are not a text, an operand that is not a pattern, or a pattern
/// JavaScript cannot read.
pub fn regex_operand(operand: &Json, options: Option<&Json>) -> Result<JsRegex, FilterRefusal> {
    let options = match options {
        None => None,
        Some(Json::String(options)) => Some(options.as_str()),
        Some(_) => return refuse_filter(text::OPTIONS_TEXT),
    };
    if is_regex_value(Some(operand)) {
        return regex_of_value(operand, options);
    }
    match operand {
        Json::String(pattern) => regex_of(pattern, options.unwrap_or_default()),
        _ => refuse_filter(text::REGEX_OPERAND),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tests(pattern: &str, options: &str, text: &str) -> bool {
        regex_of(pattern, options).unwrap().test(text)
    }

    #[test]
    fn matches_with_the_flags_i_m_and_s() {
        assert!(tests("^a", "i", "Ada"));
        assert!(!tests("^a", "", "Ada"));
        assert!(tests("^b$", "m", "a\nb\nc"));
        assert!(!tests("^b$", "", "a\nb\nc"));
        assert!(tests("a.b", "s", "a\nb"));
        assert!(!tests("a.b", "", "a\nb"));
        // Options JavaScript does not have are dropped; `x` drops spaces and comments, not escapes nor classes.
        assert!(tests("a d a # the name", "ix", "Ada"));
        assert!(tests("a\\ b[ ]c", "x", "a b c"));
        assert!(tests("^A$", "iu", "a"));
    }

    #[test]
    fn matches_code_points_with_u_and_code_units_without_it() {
        // With `u`, a code point beyond the first plane is one character.
        assert!(tests("^.$", "", "😀"));
        // `\q` means nothing, which `u` refuses: the expression is then compiled without it, by code units.
        assert!(tests("^\\q..$", "", "q😀"));
        assert!(!tests("^\\q.$", "", "q😀"));
        assert!(tests("\u{fffd}|\u{1f600}", "", "😀"));
    }

    #[test]
    fn refuses_a_pattern_javascript_cannot_read() {
        let refused = regex_of("(", "").map(|_| ()).unwrap_err();
        assert!(refused.message.starts_with("Invalid regular expression /(/: Invalid regular expression: /(/: "));
        let refused = regex_of("a{2,1}", "i").map(|_| ()).unwrap_err();
        assert!(refused.message.starts_with("Invalid regular expression /a{2,1}/: "), "{}", refused.message);
    }

    /// The text of a refusal up to the reason, which JavaScript's engine words in its own way.
    fn before_the_reason(message: &str) -> &str {
        message.rfind(": ").map_or(message, |at| &message[..at])
    }

    #[test]
    fn gives_the_answers_javascript_gives_for_every_option_and_every_pattern_it_cannot_read() {
        let cases: Json = serde_json::from_str(include_str!("../../../tests/fixtures/table/regex.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let (pattern, options) = (case["pattern"].as_str().unwrap(), case["options"].as_str().unwrap());
            match (regex_of(pattern, options), case.get("refused")) {
                (Ok(expression), None) => {
                    for each in case["matches"].as_array().unwrap() {
                        let (text, expected) = (each[0].as_str().unwrap(), each[1].as_bool().unwrap());
                        assert_eq!(expression.test(text), expected, "/{pattern}/{options} on {text:?}");
                    }
                }
                (Err(refusal), Some(Json::String(expected))) => {
                    assert_eq!(before_the_reason(&refusal.message), before_the_reason(expected), "{}", refusal.message);
                }
                (found, expected) => panic!("/{pattern}/{options}: {:?}, expected {expected:?}", found.map(|_| ())),
            }
        }
    }

    #[test]
    fn reads_the_operand_of_regex_and_its_options() {
        let value = json!({ "$regularExpression": { "pattern": "^a", "options": "i" } });
        assert!(regex_matches(&regex_operand(&value, None).unwrap(), Some(&json!("Ada"))));
        assert!(!regex_matches(&regex_operand(&value, Some(&json!(""))).unwrap(), Some(&json!("Ada"))));
        assert!(regex_matches(
            &regex_operand(&json!("^a"), Some(&json!("i"))).unwrap(),
            Some(&json!({ "$symbol": "ab" }))
        ));
        assert!(!regex_matches(&regex_operand(&json!("a"), None).unwrap(), None));
        assert_eq!(regex_operand(&json!("a"), Some(&json!(1))).map(|_| ()).unwrap_err().message, text::OPTIONS_TEXT);
        assert_eq!(regex_operand(&json!(1), None).map(|_| ()).unwrap_err().message, text::REGEX_OPERAND);
    }
}
