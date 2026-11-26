//! `JSON.parse` as V8 (Node.js, Electron) reads a text, with the same messages when it cannot: `Unexpected end of JSON
//! input`, `Expected property name or '}' in JSON at position 2 (line 1 column 3)`, `Unexpected token 'x', "x" is not
//! valid JSON`. Not a port of a TypeScript file: what the TypeScript of the transfer area took from the language, which
//! an import shows after the number of the line (`transfer.import-files`) and a cell of CSV tries (`transfer.csv-read`).
//! It belongs with `datardo_shared::js` once the main session moves it there.
//!
//! What JSON cannot hold in Rust is read as close as it can be: a lone half of a surrogate pair (`"\ud800"`) is U+FFFD,
//! and a number beyond a double (`1e400`, which JavaScript reads as `Infinity`) is the `{ "$numberDouble": "Infinity" }`
//! it becomes in canonical Extended JSON, as `values::mongosh` reads it. Like V8, the reader does not recurse, so any
//! depth is read; what is deeper than [`DEEPEST_KEPT`] levels is checked but kept as `null`, which keeps the values it
//! gives within what Rust drops without running out of stack (an import refuses anything deeper than 100 levels).

use datardo_shared::js::{js_number_text, string_to_number};
use datardo_shared::json::{Json, JsonObject, js_number};
use serde_json::json;

/// The levels of arrays and objects kept; deeper ones are read and checked, and kept as `null`.
pub const DEEPEST_KEPT: usize = 10_000;

/// The characters of context V8 shows each side of an unexpected token in a long text.
const CONTEXT: usize = 10;

/// What a character starts, as V8's `one_char_json_tokens` classes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token {
    End,
    String,
    Number,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Colon,
    Comma,
    True,
    False,
    Null,
    Space,
    Illegal,
}

fn token_of(unit: Option<u16>) -> Token {
    match unit.map(u32::from).and_then(char::from_u32) {
        None => Token::End,
        Some('"') => Token::String,
        Some('-' | '0'..='9') => Token::Number,
        Some('{') => Token::LeftBrace,
        Some('}') => Token::RightBrace,
        Some('[') => Token::LeftBracket,
        Some(']') => Token::RightBracket,
        Some(':') => Token::Colon,
        Some(',') => Token::Comma,
        Some('t') => Token::True,
        Some('f') => Token::False,
        Some('n') => Token::Null,
        Some(' ' | '\t' | '\n' | '\r') => Token::Space,
        Some(_) => Token::Illegal,
    }
}

/// The messages V8 gives with a position, which follows them.
#[derive(Clone, Copy)]
enum Said {
    PropertyNameOrBrace,
    DoubleQuotedPropertyName,
    ColonAfterPropertyName,
    CommaOrBrace,
    CommaOrBracket,
    NonWhiteSpaceAfter,
    UnterminatedString,
    BadControlCharacter,
    BadEscapedCharacter,
    BadUnicodeEscape,
    NoNumberAfterMinus,
    UnterminatedFraction,
    ExponentWithoutNumber,
}

impl Said {
    fn text(self) -> &'static str {
        match self {
            Self::PropertyNameOrBrace => "Expected property name or '}' in JSON",
            Self::DoubleQuotedPropertyName => "Expected double-quoted property name in JSON",
            Self::ColonAfterPropertyName => "Expected ':' after property name in JSON",
            Self::CommaOrBrace => "Expected ',' or '}' after property value in JSON",
            Self::CommaOrBracket => "Expected ',' or ']' after array element in JSON",
            Self::NonWhiteSpaceAfter => "Unexpected non-whitespace character after JSON",
            Self::UnterminatedString => "Unterminated string in JSON",
            Self::BadControlCharacter => "Bad control character in string literal in JSON",
            Self::BadEscapedCharacter => "Bad escaped character in JSON",
            Self::BadUnicodeEscape => "Bad Unicode escape in JSON",
            Self::NoNumberAfterMinus => "No number after minus sign in JSON",
            Self::UnterminatedFraction => "Unterminated fractional number in JSON",
            Self::ExponentWithoutNumber => "Exponent part is missing a number in JSON",
        }
    }
}

/// An array or an object being read, or one deeper than [`DEEPEST_KEPT`].
enum Frame {
    Array(Vec<Json>),
    Object(JsonObject, String),
    Deeper { object: bool },
}

struct Reader {
    units: Vec<u16>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<u16> {
        self.units.get(self.at).copied()
    }

    fn token(&self) -> Token {
        token_of(self.peek())
    }

    fn skip_space(&mut self) {
        while self.token() == Token::Space {
            self.at += 1;
        }
    }

    fn text(&self, from: usize, to: usize) -> String {
        String::from_utf16_lossy(self.units.get(from..to.min(self.units.len())).unwrap_or_default())
    }

    /// The line and the column of the position, `\r\n` counting as one line break, as V8 counts them.
    fn line_and_column(&self) -> (usize, usize) {
        let mut line = 1;
        let mut line_start = 0;
        let mut index = 0;
        while index < self.at {
            let unit = self.units.get(index).copied().unwrap_or(0);
            if unit == 0x0D && index + 1 < self.at && self.units.get(index + 1) == Some(&0x0A) {
                index += 1;
            }
            let unit = self.units.get(index).copied().unwrap_or(unit);
            if unit == 0x0D || unit == 0x0A {
                line += 1;
                line_start = index + 1;
            }
            index += 1;
        }
        (line, 1 + index - line_start)
    }

    fn at_position(&self, what: &str) -> String {
        let (line, column) = self.line_and_column();
        format!("{what} at position {} (line {line} column {column})", self.at)
    }

    /// The error at the position: the message given, or the one V8 looks up for the character there.
    fn fail<T>(&self, said: Option<Said>) -> Result<T, String> {
        if let Some(said) = said {
            return Err(self.at_position(said.text()));
        }
        Err(match self.token() {
            Token::End => "Unexpected end of JSON input".to_owned(),
            Token::Number => self.at_position("Unexpected number in JSON"),
            Token::String => self.at_position("Unexpected string in JSON"),
            _ => self.unexpected_token(),
        })
    }

    fn unexpected_token(&self) -> String {
        let source = self.text(0, self.units.len());
        if ["NaN", "Infinity", "undefined", "[object Object]"].contains(&source.as_str()) {
            return format!("\"{source}\" is not valid JSON");
        }
        let character = self.text(self.at, self.at + 1);
        let length = self.units.len();
        if length <= CONTEXT * 2 {
            return format!("Unexpected token '{character}', \"{source}\" is not valid JSON");
        }
        let position = self.at;
        if position < CONTEXT {
            let shown = self.text(0, position + CONTEXT);
            format!("Unexpected token '{character}', \"{shown}\"... is not valid JSON")
        } else if position < length - CONTEXT {
            let shown = self.text(position - CONTEXT, position + CONTEXT);
            format!("Unexpected token '{character}', ...\"{shown}\"... is not valid JSON")
        } else {
            let shown = self.text(position - CONTEXT, length);
            format!("Unexpected token '{character}', ...\"{shown}\" is not valid JSON")
        }
    }

    /// Past white space, the token expected, or the message given.
    fn expect_next(&mut self, token: Token, said: Said) -> Result<(), String> {
        self.skip_space();
        if self.token() == token {
            self.at += 1;
            return Ok(());
        }
        self.fail(Some(said))
    }

    /// Past white space, whether the token is there, which is then passed.
    fn check(&mut self, token: Token) -> bool {
        self.skip_space();
        if self.token() == token {
            if token != Token::End {
                self.at += 1;
            }
            return true;
        }
        false
    }

    fn literal(&mut self, word: &str) -> Result<(), String> {
        for expected in word.encode_utf16() {
            match self.peek() {
                Some(unit) if unit == expected => self.at += 1,
                _ => return self.fail(None),
            }
        }
        Ok(())
    }

    fn is_digit(&self) -> bool {
        self.peek().is_some_and(|unit| (0x30..=0x39).contains(&unit))
    }

    fn digits(&mut self) {
        while self.is_digit() {
            self.at += 1;
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        if self.peek() == Some(u16::from(b'-')) {
            self.at += 1;
            if !self.is_digit() {
                return self.fail(Some(Said::NoNumberAfterMinus));
            }
        }
        if self.peek() == Some(u16::from(b'0')) {
            self.at += 1;
            if self.is_digit() {
                return self.fail(None);
            }
        } else {
            self.digits();
        }
        if self.peek() == Some(u16::from(b'.')) {
            self.at += 1;
            if !self.is_digit() {
                return self.fail(Some(Said::UnterminatedFraction));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(0x65 | 0x45)) {
            self.at += 1;
            if matches!(self.peek(), Some(0x2B | 0x2D)) {
                self.at += 1;
            }
            if !self.is_digit() {
                return self.fail(Some(Said::ExponentWithoutNumber));
            }
            self.digits();
        }
        let value = string_to_number(&self.text(start, self.at));
        if value.is_finite() {
            return Ok(js_number(value));
        }
        Ok(json!({ "$numberDouble": js_number_text(value) }))
    }

    /// A string, its opening quote passed.
    fn string(&mut self) -> Result<String, String> {
        let mut read: Vec<u16> = Vec::new();
        loop {
            let Some(unit) = self.peek() else {
                return self.fail(Some(Said::UnterminatedString));
            };
            match unit {
                0x22 => {
                    self.at += 1;
                    return Ok(String::from_utf16_lossy(&read));
                }
                0x5C => {
                    self.at += 1;
                    let Some(escaped) = self.peek() else {
                        return self.fail(None);
                    };
                    let written = match escaped {
                        0x22 | 0x5C | 0x2F => escaped,
                        0x62 => 0x08,
                        0x66 => 0x0C,
                        0x6E => 0x0A,
                        0x72 => 0x0D,
                        0x74 => 0x09,
                        0x75 => self.unicode_escape()?,
                        0..=0xFF => return self.fail(Some(Said::BadEscapedCharacter)),
                        _ => return self.fail(None),
                    };
                    read.push(written);
                    self.at += 1;
                }
                0..=0x1F => return self.fail(Some(Said::BadControlCharacter)),
                _ => {
                    read.push(unit);
                    self.at += 1;
                }
            }
        }
    }

    /// The four digits of `\uXXXX`, the `u` at the position; the position ends on the last digit.
    fn unicode_escape(&mut self) -> Result<u16, String> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            self.at += 1;
            let digit = self.peek().and_then(|unit| char::from_u32(u32::from(unit))).and_then(|c| c.to_digit(16));
            let Some(digit) = digit.and_then(|digit| u16::try_from(digit).ok()) else {
                return self.fail(Some(Said::BadUnicodeEscape));
            };
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn read(&mut self) -> Result<Json, String> {
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            // A value.
            self.skip_space();
            let mut value = match self.token() {
                Token::String => {
                    self.at += 1;
                    Json::String(self.string()?)
                }
                Token::Number => self.number()?,
                Token::LeftBrace => {
                    self.at += 1;
                    if self.check(Token::RightBrace) {
                        Json::Object(JsonObject::new())
                    } else {
                        self.expect_next(Token::String, Said::PropertyNameOrBrace)?;
                        let key = self.string()?;
                        self.expect_next(Token::Colon, Said::ColonAfterPropertyName)?;
                        stack.push(if stack.len() < DEEPEST_KEPT {
                            Frame::Object(JsonObject::new(), key)
                        } else {
                            Frame::Deeper { object: true }
                        });
                        continue;
                    }
                }
                Token::LeftBracket => {
                    self.at += 1;
                    if self.check(Token::RightBracket) {
                        Json::Array(Vec::new())
                    } else {
                        stack.push(if stack.len() < DEEPEST_KEPT {
                            Frame::Array(Vec::new())
                        } else {
                            Frame::Deeper { object: false }
                        });
                        continue;
                    }
                }
                Token::True => {
                    self.literal("true")?;
                    Json::Bool(true)
                }
                Token::False => {
                    self.literal("false")?;
                    Json::Bool(false)
                }
                Token::Null => {
                    self.literal("null")?;
                    Json::Null
                }
                _ => return self.fail(None),
            };
            // The value given to what holds it, and each array or object it ends.
            loop {
                match stack.last_mut() {
                    None => {
                        if !self.check(Token::End) {
                            return self.fail(Some(Said::NonWhiteSpaceAfter));
                        }
                        return Ok(value);
                    }
                    Some(Frame::Object(object, key)) => {
                        object.insert(std::mem::take(key), value);
                        if self.check(Token::Comma) {
                            self.expect_next(Token::String, Said::DoubleQuotedPropertyName)?;
                            *key = self.string()?;
                            self.expect_next(Token::Colon, Said::ColonAfterPropertyName)?;
                            break;
                        }
                        self.close(Token::RightBrace, Said::CommaOrBrace)?;
                        value = match stack.pop() {
                            Some(Frame::Object(object, _)) => Json::Object(object),
                            _ => Json::Null,
                        };
                    }
                    Some(Frame::Array(items)) => {
                        items.push(value);
                        if self.check(Token::Comma) {
                            break;
                        }
                        self.close(Token::RightBracket, Said::CommaOrBracket)?;
                        value = match stack.pop() {
                            Some(Frame::Array(items)) => Json::Array(items),
                            _ => Json::Null,
                        };
                    }
                    Some(Frame::Deeper { object }) => {
                        let object = *object;
                        if self.check(Token::Comma) {
                            if object {
                                self.expect_next(Token::String, Said::DoubleQuotedPropertyName)?;
                                self.string()?;
                                self.expect_next(Token::Colon, Said::ColonAfterPropertyName)?;
                            }
                            break;
                        }
                        if object {
                            self.close(Token::RightBrace, Said::CommaOrBrace)?;
                        } else {
                            self.close(Token::RightBracket, Said::CommaOrBracket)?;
                        }
                        stack.pop();
                        value = Json::Null;
                    }
                }
            }
        }
    }

    /// The closing bracket or brace, white space already passed, or the message given.
    fn close(&mut self, token: Token, said: Said) -> Result<(), String> {
        if self.token() == token {
            self.at += 1;
            return Ok(());
        }
        self.fail(Some(said))
    }
}

/// The value of a JSON text as `JSON.parse(text)` gives it, or the message of its `SyntaxError`.
///
/// # Errors
/// The message V8 gives for the first thing in the text that is not JSON.
pub fn json_parse(text: &str) -> Result<Json, String> {
    Reader { units: text.encode_utf16().collect(), at: 0 }.read()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use datardo_shared::js::json_text;

    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../tests/fixtures/transfer/import-files.json")).unwrap()
    }

    #[test]
    fn reads_json_and_says_what_is_wrong_as_v8_does() {
        for case in fixture()["jsonParses"].as_array().unwrap() {
            let text = case["text"].as_str().unwrap();
            let read = json_parse(text);
            match (&read, case.get("json"), case.get("error")) {
                (Ok(value), Some(Json::String(expected)), _) => assert_eq!(&json_text(value), expected, "{text:?}"),
                (Err(message), _, Some(Json::String(expected))) => assert_eq!(message, expected, "{text:?}"),
                _ => panic!("{text:?}: {read:?}, expected {case}"),
            }
        }
    }

    #[test]
    fn reads_any_depth_and_keeps_what_is_not_too_deep() {
        let deep = format!("{}{}", "[".repeat(DEEPEST_KEPT + 5), "]".repeat(DEEPEST_KEPT + 5));
        let mut value = &json_parse(&deep).unwrap();
        let mut levels = 0;
        while let Json::Array(items) = value {
            levels += 1;
            match items.first() {
                Some(item) => value = item,
                None => break,
            }
        }
        assert_eq!(levels, DEEPEST_KEPT);
        assert_eq!(value, &Json::Null);
        let broken = format!("{}1 2{}", "[".repeat(DEEPEST_KEPT + 5), "]".repeat(DEEPEST_KEPT + 5));
        assert!(json_parse(&broken).unwrap_err().starts_with("Expected ',' or ']' after array element"));
        assert_eq!(json_text(&json_parse("1e400").unwrap()), r#"{"$numberDouble":"Infinity"}"#);
        assert_eq!(json_parse(r#""\ud800""#).unwrap(), Json::String("\u{FFFD}".into()));
        assert_eq!(json_text(&json_parse(r#"{"a":1,"b":2,"a":3}"#).unwrap()), r#"{"a":3,"b":2}"#);
    }
}
