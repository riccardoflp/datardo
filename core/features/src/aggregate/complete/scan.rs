//! Ported from `src/features/aggregate/complete/scan.ts`
//! The text read up to the cursor: the objects, arrays and calls still open around it, and where the word at the cursor
//! starts. Nothing is evaluated (D10). Ported from Mongoster's `src/shared/complete.ts` (`scan`).
//!
//! The text is read by UTF-16 code units, as the window's editor counts the cursor.

use datardo_shared::text_units::is_js_space;

/// What a container is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameType {
    /// `{`.
    Object,
    /// `[`.
    Array,
    /// `(`.
    Call,
}

/// In an object: a key is expected, then a colon, then a value, then a comma.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameState {
    /// A key.
    Key,
    /// A colon.
    Colon,
    /// A value.
    Value,
    /// A comma.
    After,
}

/// An object, an array or a call still open at the cursor.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    /// What it is.
    pub type_: FrameType,
    /// The key this container is the value of; `None` for an element of an array or the root.
    pub key: Option<String>,
    /// What is expected next.
    pub state: FrameState,
    /// In an object, the key read last.
    pub current_key: Option<String>,
}

/// What the text is at the cursor.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Scan {
    /// The containers open, the outermost first.
    pub frames: Vec<Frame>,
    /// The root value is complete: the cursor is after it.
    pub done: bool,
    /// Where the word at the cursor starts, in UTF-16 units.
    pub token_start: usize,
    /// The quote of the string the cursor is in, or `//`, `/*` or `/` inside a comment or a regex.
    pub quote: Option<String>,
}

/// A character of a word: a key, a number, `$field`, `true` (`[\w$.]`).
#[must_use]
pub fn is_word_character(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | b'.'))
}

fn is_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_js_space)
}

fn is(unit: Option<u16>, character: u8) -> bool {
    unit == Some(u16::from(character))
}

struct Scanner {
    text: Vec<u16>,
    cursor: usize,
    frames: Vec<Frame>,
    done: bool,
    root_after: bool,
    index: usize,
}

impl Scanner {
    fn at(&self, index: usize) -> Option<u16> {
        self.text.get(index).copied()
    }

    /// A whole value or key was read.
    fn token(&mut self, value: Option<String>) {
        let Some(frame) = self.frames.last_mut() else {
            self.root_after = true;
            return;
        };
        if frame.type_ != FrameType::Object {
            return;
        }
        if frame.state == FrameState::Key {
            frame.current_key = value;
            frame.state = FrameState::Colon;
        } else if frame.state == FrameState::Value {
            frame.state = FrameState::After;
        }
    }

    fn stop(&self, token_start: usize, quote: Option<&str>) -> Scan {
        Scan { frames: self.frames.clone(), done: self.done, token_start, quote: quote.map(str::to_owned) }
    }

    fn index_of(&self, needle: &[u16], from: usize) -> Option<usize> {
        let rest = self.text.get(from..)?;
        rest.windows(needle.len()).position(|window| window == needle).map(|index| index + from)
    }

    fn comment(&mut self, close: &[u16], quote: &str) -> Option<Scan> {
        match self.index_of(close, self.index + 2) {
            Some(end) if end + close.len() <= self.cursor => {
                self.index = end + close.len();
                None
            }
            _ => Some(self.stop(self.cursor, Some(quote))),
        }
    }

    fn string(&mut self, quote: u16) -> Option<Scan> {
        let mut end = self.index + 1;
        let mut value: Vec<u16> = Vec::new();
        while end < self.text.len() && self.at(end) != Some(quote) {
            let character = self.at(end);
            let escaped = is(character, b'\\');
            if escaped {
                value.extend(self.at(end + 1));
            } else {
                value.extend(character);
            }
            end += if escaped { 2 } else { 1 };
        }
        if end >= self.cursor {
            let quote = String::from_utf16_lossy(&[quote]);
            return Some(self.stop(self.index + 1, Some(&quote)));
        }
        self.token(Some(String::from_utf16_lossy(&value)));
        self.index = end + 1;
        None
    }

    fn regex(&mut self) -> Option<Scan> {
        let mut end = self.index + 1;
        while end < self.text.len() && !is(self.at(end), b'/') && !is(self.at(end), b'\n') {
            end += if is(self.at(end), b'\\') { 2 } else { 1 };
        }
        if end >= self.cursor {
            return Some(self.stop(self.cursor, Some("/")));
        }
        end += 1;
        while end < self.text.len()
            && self.at(end).is_some_and(|each| (u16::from(b'a')..=u16::from(b'z')).contains(&each))
        {
            end += 1;
        }
        self.token(None);
        self.index = end;
        None
    }

    fn word(&mut self) -> Option<Scan> {
        let mut end = self.index;
        while end < self.text.len() && self.at(end).is_some_and(is_word_character) {
            end += 1;
        }
        if end >= self.cursor {
            return Some(self.stop(self.index, None));
        }
        let word = String::from_utf16_lossy(&self.text[self.index..end]);
        let mut next = end;
        while next < self.text.len() && self.at(next).is_some_and(is_space) {
            next += 1;
        }
        // A call such as ObjectId(…) or new Date(…) ends with its closing parenthesis.
        if !is(self.at(next), b'(') && word != "new" {
            self.token(Some(word));
        }
        self.index = end;
        None
    }

    fn open(&mut self, type_: FrameType) {
        let key = match self.frames.last() {
            Some(parent) if parent.type_ == FrameType::Object => parent.current_key.clone(),
            Some(parent) if parent.type_ == FrameType::Call => parent.key.clone(),
            _ => None,
        };
        self.frames.push(Frame { type_, key, state: FrameState::Key, current_key: None });
    }

    fn close(&mut self, character: u16) {
        self.frames.pop();
        self.token(None);
        if self.frames.is_empty() && character != u16::from(b')') {
            self.done = true;
        }
    }

    fn punctuation(&mut self, character: u16) {
        let Some(frame) = self.frames.last_mut().filter(|frame| frame.type_ == FrameType::Object) else {
            return;
        };
        if character == u16::from(b':') {
            frame.state = FrameState::Value;
        } else if character == u16::from(b',') {
            frame.state = FrameState::Key;
            frame.current_key = None;
        }
    }

    fn structure(&mut self, character: u16) {
        match u8::try_from(character).ok() {
            Some(b'{') => self.open(FrameType::Object),
            Some(b'[') => self.open(FrameType::Array),
            Some(b'(') => self.open(FrameType::Call),
            Some(b'}' | b']' | b')') => self.close(character),
            _ => self.punctuation(character),
        }
        self.index += 1;
    }

    /// Reads one token; a scan when the cursor is inside it.
    fn step(&mut self) -> Option<Scan> {
        let Some(character) = self.at(self.index) else {
            // Past the end of the text: an empty character, which is punctuation of nothing.
            self.index += 1;
            return None;
        };
        let next = self.at(self.index + 1);
        if is_space(character) {
            self.index += 1;
            return None;
        }
        let slash = character == u16::from(b'/');
        if slash && (is(next, b'/') || is(next, b'*')) {
            let newline = [u16::from(b'\n')];
            let star = [u16::from(b'*'), u16::from(b'/')];
            return if is(next, b'/') { self.comment(&newline, "//") } else { self.comment(&star, "/*") };
        }
        if matches!(u8::try_from(character), Ok(b'"' | b'\'' | b'`')) {
            return self.string(character);
        }
        if slash && self.frames.last().is_none_or(|frame| frame.state != FrameState::Key) {
            return self.regex();
        }
        if is_word_character(character) {
            return self.word();
        }
        self.structure(character);
        None
    }

    fn run(mut self) -> Scan {
        while self.index < self.cursor {
            if let Some(stopped) = self.step() {
                return stopped;
            }
        }
        if self.frames.is_empty() && self.root_after {
            self.done = true;
        }
        self.stop(self.cursor, None)
    }
}

/// What `text` is at `cursor`, a place in UTF-16 units.
#[must_use]
pub fn scan(text: &str, cursor: usize) -> Scan {
    Scanner { text: text.encode_utf16().collect(), cursor, frames: vec![], done: false, root_after: false, index: 0 }
        .run()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::{Json, JsonObject};
    use serde_json::json;

    /// The scans of `scripts/fixtures/aggregate.ts`, made by TypeScript.
    const SCANS: &str = include_str!("../../../tests/fixtures/aggregate/complete-scan.json");

    /// A scan as the TypeScript `Scan` writes it.
    fn scan_json(scan: &Scan) -> Json {
        let frames: Vec<Json> = scan
            .frames
            .iter()
            .map(|frame| {
                let mut object = JsonObject::new();
                let type_ = match frame.type_ {
                    FrameType::Object => "{",
                    FrameType::Array => "[",
                    FrameType::Call => "(",
                };
                let state = match frame.state {
                    FrameState::Key => "key",
                    FrameState::Colon => "colon",
                    FrameState::Value => "value",
                    FrameState::After => "after",
                };
                object.insert("type".to_owned(), json!(type_));
                object.insert("key".to_owned(), json!(frame.key));
                object.insert("state".to_owned(), json!(state));
                if let Some(key) = &frame.current_key {
                    object.insert("currentKey".to_owned(), json!(key));
                }
                Json::Object(object)
            })
            .collect();
        let mut object = JsonObject::new();
        object.insert("frames".to_owned(), Json::Array(frames));
        object.insert("done".to_owned(), json!(scan.done));
        object.insert("tokenStart".to_owned(), json!(scan.token_start));
        if let Some(quote) = &scan.quote {
            object.insert("quote".to_owned(), json!(quote));
        }
        Json::Object(object)
    }

    #[test]
    fn scans_the_texts_as_typescript_does() {
        let cases: Vec<Json> = serde_json::from_str(SCANS).unwrap();
        for case in cases {
            let text = case["text"].as_str().unwrap();
            let cursor = usize::try_from(case["cursor"].as_u64().unwrap()).unwrap();
            assert_eq!(scan_json(&scan(text, cursor)), case["scan"], "{text} at {cursor}");
        }
    }
}
