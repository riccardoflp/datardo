//! Ported from `src/features/playground/complete/receiver.ts`
//! Where the caret is in a playground's script, for autocomplete (`playground.autocomplete`): after `db.`, a
//! collection, a cursor, `db.getMongo().` or a session, or inside the arguments of which call. A variable counts as
//! what it was last declared to be, through up to three variables. The text is scanned, never run (R9.1). Ported from
//! Mongoster's `src/playground/context.ts` (`scan`, `receiverBefore`, `calleeBefore`, `callAt`, `memberAt`).
//!
//! The text is read as JavaScript reads it, in UTF-16 code units: every offset given and returned is one, and the
//! regular expressions of the TypeScript are matched by hand, as JavaScript matches them.

use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The call whose arguments hold the caret.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallAt {
    /// The collection the call is on; absent for a method of `db`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The method called.
    pub method: String,
    /// For a method of a cursor (`sort`, `project`…): the call that made the cursor (`find`, `aggregate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_of: Option<String>,
    /// The argument that holds the caret, from 0.
    pub argument_index: usize,
    /// Where the argument at the caret starts, in UTF-16 code units.
    pub argument_start: usize,
    /// The database named by the receiver (`session.getDatabase("x")`, `db.getSiblingDB("x")`), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

/// A member being typed after an object of the runtime: what was typed of it (`prefix`), and where that starts, in
/// UTF-16 code units.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MemberAt {
    /// After `db.`, or a database the receiver names.
    Db {
        /// What was typed.
        prefix: String,
        /// Where it starts.
        start: usize,
        /// The database named by the receiver, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database: Option<String>,
    },
    /// After a collection.
    Collection {
        /// The collection.
        collection: String,
        /// What was typed.
        prefix: String,
        /// Where it starts.
        start: usize,
        /// The database named by the receiver, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database: Option<String>,
    },
    /// After a cursor.
    Cursor {
        /// What was typed.
        prefix: String,
        /// Where it starts.
        start: usize,
    },
    /// After `db.getMongo()`.
    Mongo {
        /// What was typed.
        prefix: String,
        /// Where it starts.
        start: usize,
    },
    /// After a session.
    Session {
        /// What was typed.
        prefix: String,
        /// Where it starts.
        start: usize,
    },
}

const OPEN_ROUND: u16 = b'(' as u16;
const OPEN_SQUARE: u16 = b'[' as u16;
const OPEN_CURLY: u16 = b'{' as u16;
const CLOSE_ROUND: u16 = b')' as u16;
const CLOSE_SQUARE: u16 = b']' as u16;
const CLOSE_CURLY: u16 = b'}' as u16;
const COMMA: u16 = b',' as u16;
const DOT: u16 = b'.' as u16;
const SLASH: u16 = b'/' as u16;
const STAR: u16 = b'*' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const NEW_LINE: u16 = b'\n' as u16;
const SEMICOLON: u16 = b';' as u16;
const DOUBLE_QUOTE: u16 = b'"' as u16;
const SINGLE_QUOTE: u16 = b'\'' as u16;
const BACKTICK: u16 = b'`' as u16;
const EQUALS: u16 = b'=' as u16;

/// The code unit at `index`, as `text[index]` gives it; `None` past the end.
fn unit(text: &[u16], index: usize) -> Option<u16> {
    text.get(index).copied()
}

/// The code unit before `index` (`text[index - 1]`); `None` at the start.
fn unit_before(text: &[u16], index: usize) -> Option<u16> {
    index.checked_sub(1).and_then(|at| unit(text, at))
}

/// `text.slice(start, end)`, both clamped to the text.
fn slice(text: &[u16], start: usize, end: usize) -> &[u16] {
    let end = end.min(text.len());
    text.get(start.min(end)..end).unwrap_or_default()
}

fn text_of(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn units_of(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `\s`.
fn is_space(unit: u16) -> bool {
    char::from_u32(u32::from(unit)).is_some_and(is_js_space)
}

/// `\w`, without the flag `i`: ASCII letters, digits and `_`.
fn is_word(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `[A-Za-z_$]`.
fn is_name_start(unit: u16) -> bool {
    u8::try_from(unit).is_ok_and(|byte| byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$')
}

/// `[\w$]`.
fn is_name_part(unit: u16) -> bool {
    is_word(unit) || unit == u16::from(b'$')
}

/// `.` with the flag `u`: anything but a line terminator.
fn is_line_terminator(unit: u16) -> bool {
    matches!(unit, 0x000A | 0x000D | 0x2028 | 0x2029)
}

/// `text.indexOf(needle, from)`.
fn index_of(text: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if from > text.len() {
        return None;
    }
    text.get(from..)?.windows(needle.len()).position(|window| window == needle).map(|found| found + from)
}

/// The index after the spaces that start at `from`.
fn after_spaces(text: &[u16], from: usize) -> usize {
    let mut at = from;
    while unit(text, at).is_some_and(is_space) {
        at += 1;
    }
    at
}

/// The index after the `[\w$]*` that starts at `from`.
fn after_name_parts(text: &[u16], from: usize) -> usize {
    let mut at = from;
    while unit(text, at).is_some_and(is_name_part) {
        at += 1;
    }
    at
}

#[derive(Clone, Copy)]
struct Frame {
    character: u16,
    position: usize,
    commas: usize,
    last_comma: Option<usize>,
}

struct Scanned {
    frames: Vec<Frame>,
    /// Each closing bracket's position → its opening bracket's.
    open_of: HashMap<usize, usize>,
    /// The caret is inside a string (`"`, `'`, a backtick), a comment (`//`, `/*`) or a regular expression (`/`).
    literal: Option<String>,
}

fn opening(character: u16) -> Option<u16> {
    match character {
        CLOSE_ROUND => Some(OPEN_ROUND),
        CLOSE_SQUARE => Some(OPEN_SQUARE),
        CLOSE_CURLY => Some(OPEN_CURLY),
        _ => None,
    }
}

/// The end of a comment that starts at `index`, or `None` when it reaches past `offset`.
fn comment_end(text: &[u16], index: usize, offset: usize) -> Option<usize> {
    if unit(text, index + 1) == Some(SLASH) {
        let end = index_of(text, &[NEW_LINE], index)?;
        return if end >= offset { None } else { Some(end + 1) };
    }
    let end = index_of(text, &[STAR, SLASH], index + 2)?;
    if end + 2 > offset { None } else { Some(end + 2) }
}

/// The end of a string or a regular expression that starts at `index` with `quote`.
fn literal_end(text: &[u16], index: usize, quote: u16) -> usize {
    let mut end = index + 1;
    while let Some(character) = unit(text, end) {
        if character == quote || (quote != BACKTICK && character == NEW_LINE) {
            break;
        }
        end += if character == BACKSLASH { 2 } else { 1 };
    }
    end
}

/// `[(,=:[!&|?{};+\-*%<>~^]`: what a regular expression may follow.
fn precedes_expression(character: u16) -> bool {
    u8::try_from(character).is_ok_and(|byte| b"(,=:[!&|?{};+-*%<>~^".contains(&byte))
}

fn opens_literal(character: Option<u16>, next: Option<u16>, previous: Option<u16>) -> bool {
    match character {
        Some(DOUBLE_QUOTE | SINGLE_QUOTE | BACKTICK) => true,
        Some(SLASH) => next != Some(SLASH) && next != Some(STAR) && previous.is_none_or(precedes_expression),
        _ => false,
    }
}

fn close_frame(frames: &mut Vec<Frame>, open_of: &mut HashMap<usize, usize>, character: u16, index: usize) {
    let Some(open) = opening(character) else {
        return;
    };
    if let Some(found) = frames.iter().rposition(|frame| frame.character == open) {
        open_of.insert(index, frames.get(found).map_or(0, |frame| frame.position));
        frames.truncate(found);
    }
}

/// The brackets still open at `offset`, where each bracket closed before it opened, and the literal it is in.
fn scan(text: &[u16], offset: usize) -> Scanned {
    let mut frames: Vec<Frame> = Vec::new();
    let mut open_of = HashMap::new();
    // `None` is JavaScript's `''`: nothing before, or past the end of the text.
    let mut previous: Option<u16> = None;
    let mut index = 0;
    while index < offset {
        let character = unit(text, index);
        let next = unit(text, index + 1);
        if character == Some(SLASH) && (next == Some(SLASH) || next == Some(STAR)) {
            let Some(end) = comment_end(text, index, offset) else {
                return Scanned { frames, open_of, literal: Some(text_of(slice(text, index, index + 2))) };
            };
            index = end;
            continue;
        }
        if let Some(quote) = character.filter(|_| opens_literal(character, next, previous)) {
            let end = literal_end(text, index, quote);
            if end >= offset {
                return Scanned { frames, open_of, literal: Some(text_of(&[quote])) };
            }
            index = end + 1;
            while quote == SLASH
                && unit(text, index).is_some_and(|each| (u16::from(b'a')..=u16::from(b'z')).contains(&each))
            {
                index += 1;
            }
            previous = Some(u16::from(b'x'));
            continue;
        }
        if let Some(character) = character {
            scan_character(&mut frames, &mut open_of, character, index);
        }
        if !character.is_some_and(is_space) {
            previous = character;
        }
        index += 1;
    }
    Scanned { frames, open_of, literal: None }
}

fn scan_character(frames: &mut Vec<Frame>, open_of: &mut HashMap<usize, usize>, character: u16, index: usize) {
    match character {
        OPEN_ROUND | OPEN_SQUARE | OPEN_CURLY => {
            frames.push(Frame { character, position: index, commas: 0, last_comma: None });
        }
        CLOSE_ROUND | CLOSE_SQUARE | CLOSE_CURLY => close_frame(frames, open_of, character, index),
        COMMA => {
            if let Some(frame) = frames.last_mut() {
                frame.commas += 1;
                frame.last_comma = Some(index);
            }
        }
        _ => {}
    }
}

/// An object of the runtime that is not a database.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RuntimeObject {
    Mongo,
    Session,
}

/// What an expression is, as a receiver of a method.
#[derive(Clone, Default, Debug)]
struct Receiver {
    collection: Option<String>,
    cursor_of: Option<String>,
    /// On `db` (or a database of a session) or a collection.
    on_database: bool,
    database: Option<String>,
    /// `db.getMongo()` or a session, which are not databases.
    object: Option<RuntimeObject>,
}

#[derive(Debug)]
struct Callee {
    method: String,
    receiver: Receiver,
}

/// The methods that give a database: `db.getSiblingDB("x")`, `session.getDatabase("x")`, `getMongo().getDB("x")`.
const DATABASE_METHODS: &[&str] = &["getSiblingDB", "getDatabase", "getDB"];

/// The string of a call's only argument: `("x")` → `x`; the regular expression
/// `/^\(\s*(["'`])((?:(?!\1).)+)\1\s*\)$/u`.
fn only_string(arguments: &[u16]) -> Option<String> {
    if unit(arguments, 0) != Some(OPEN_ROUND) {
        return None;
    }
    let open = after_spaces(arguments, 1);
    let quote = unit(arguments, open).filter(|each| matches!(*each, DOUBLE_QUOTE | SINGLE_QUOTE | BACKTICK))?;
    let start = open + 1;
    let mut end = start;
    while unit(arguments, end).is_some_and(|each| each != quote && !is_line_terminator(each)) {
        end += 1;
    }
    if end == start || unit(arguments, end) != Some(quote) {
        return None;
    }
    let close = after_spaces(arguments, end + 1);
    if unit(arguments, close) != Some(CLOSE_ROUND) || close + 1 != arguments.len() {
        return None;
    }
    Some(text_of(slice(arguments, start, end)))
}

/// Where the expression that starts at `from` ends: `;`, a new line or a comma outside brackets and strings.
fn expression_end(text: &[u16], from: usize) -> usize {
    let mut depth: i64 = 0;
    let mut index = from;
    while let Some(character) = unit(text, index) {
        match character {
            DOUBLE_QUOTE | SINGLE_QUOTE | BACKTICK => index = literal_end(text, index, character),
            OPEN_ROUND | OPEN_SQUARE | OPEN_CURLY => depth += 1,
            CLOSE_ROUND | CLOSE_SQUARE | CLOSE_CURLY => {
                depth -= 1;
                if depth < 0 {
                    return index;
                }
            }
            SEMICOLON | NEW_LINE | COMMA if depth == 0 => return index,
            _ => {}
        }
        index += 1;
    }
    text.len()
}

/// The whole script, and where the text being read starts in it: variables are looked up in the script.
#[derive(Clone, Copy)]
struct Source<'a> {
    script: &'a [u16],
    at: usize,
}

/// The deepest variables are followed: a variable holding a variable holding a variable.
const DEEPEST_VARIABLES: usize = 3;

/// Whether the text has the ASCII `word` at `at`.
fn has_word_at(text: &[u16], at: usize, word: &str) -> bool {
    text.get(at..at + word.len())
        .is_some_and(|found| found.iter().zip(word.bytes()).all(|(each, byte)| *each == u16::from(byte)))
}

/// The end of the match of `\b(?:const|let|var)\s+<name>\s*=\s*(?:await\s+)?` at `at`, if it matches there.
fn declaration_at(text: &[u16], at: usize, name: &[u16]) -> Option<usize> {
    if unit_before(text, at).is_some_and(is_word) {
        return None;
    }
    let keyword = ["const", "let", "var"].into_iter().find(|keyword| has_word_at(text, at, keyword))?;
    let spaces = at + keyword.len();
    let named = after_spaces(text, spaces);
    if named == spaces || text.get(named..named + name.len()) != Some(name) {
        return None;
    }
    let equals = after_spaces(text, named + name.len());
    if unit(text, equals) != Some(EQUALS) {
        return None;
    }
    let end = after_spaces(text, equals + 1);
    let awaited = "await".len();
    if has_word_at(text, end, "await") {
        let after = after_spaces(text, end + awaited);
        if after > end + awaited {
            return Some(after);
        }
    }
    Some(end)
}

/// Where the last declaration of `name` in `text` ends, as `matchAll` finds them from the start.
fn last_declaration(text: &[u16], name: &[u16]) -> Option<usize> {
    let mut last = None;
    let mut from = 0;
    while from < text.len() {
        let Some((end, _)) = (from..text.len()).find_map(|at| declaration_at(text, at, name).map(|end| (end, at)))
        else {
            break;
        };
        last = Some(end);
        from = end;
    }
    last
}

/// What a variable holds, from its last `const`, `let` or `var` before `before`: never a cursor or a document.
fn variable_before(source: Source<'_>, name: &[u16], before: usize, depth: usize) -> Option<Receiver> {
    if depth > DEEPEST_VARIABLES {
        return None;
    }
    let start = last_declaration(slice(source.script, 0, before), name)?;
    let expression = slice(source.script, start, expression_end(source.script, start));
    let open_of = scan(expression, expression.len()).open_of;
    let read = Reading { text: expression, open_of: &open_of, depth: depth + 1 };
    let held = receiver_before(&read, expression.len(), Source { script: source.script, at: start })?;
    held.cursor_of.is_none().then_some(held)
}

fn space_before(text: &[u16], index: usize) -> usize {
    let mut at = index;
    while at > 0 && unit(text, at - 1).is_some_and(is_space) {
        at -= 1;
    }
    at
}

/// A text being read, with its brackets and how deep in variables it is.
struct Reading<'a> {
    text: &'a [u16],
    open_of: &'a HashMap<usize, usize>,
    depth: usize,
}

/// What a call's result is as a receiver: a database, the connection, a session, a collection or a cursor.
fn called_receiver(reading: &Reading<'_>, open: usize, end: usize, source: Source<'_>) -> Option<Receiver> {
    let inner = callee_before(reading, open, source)?;
    let method = inner.method.as_str();
    let held = inner.receiver;
    let is_db = held.on_database && held.collection.is_none() && held.cursor_of.is_none();
    let from_object = is_db || held.object.is_some();
    let named = only_string(slice(reading.text, open, end));
    if DATABASE_METHODS.contains(&method) && from_object {
        return Some(Receiver { on_database: true, database: named, ..Receiver::default() });
    }
    if method == "getMongo" && from_object {
        return Some(Receiver { object: Some(RuntimeObject::Mongo), ..Receiver::default() });
    }
    if method == "startSession" && held.object == Some(RuntimeObject::Mongo) {
        return Some(Receiver { object: Some(RuntimeObject::Session), ..Receiver::default() });
    }
    if !held.on_database {
        return None;
    }
    if method == "getCollection" && is_db {
        return named.map(|collection| Receiver {
            collection: Some(collection),
            on_database: true,
            database: held.database,
            ..Receiver::default()
        });
    }
    // A cursor: find(…).sort(…) remembers where it came from.
    Some(Receiver {
        collection: held.collection,
        cursor_of: Some(held.cursor_of.unwrap_or_else(|| method.to_owned())),
        on_database: true,
        database: held.database,
        object: None,
    })
}

/// A name before the end of a text, followed by names: the match of
/// `/\b([A-Za-z_$][\w$]*)((?:\s*\.\s*[A-Za-z_$][\w$]*|\s*\[\s*(["'])[^"'\n]+\3\s*\])*)$/u`.
struct NamesBefore {
    /// Where the match starts.
    start: usize,
    /// The first name.
    root: String,
    /// The names after it, `.name` or `["name"]`.
    parts: Vec<String>,
}

/// The names that follow, from `from` to the end of the text, or `None` when something else is there.
fn path_names(text: &[u16], from: usize) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut at = from;
    while at < text.len() {
        let mark = after_spaces(text, at);
        match unit(text, mark)? {
            DOT => {
                let name = after_spaces(text, mark + 1);
                if !unit(text, name).is_some_and(is_name_start) {
                    return None;
                }
                let end = after_name_parts(text, name + 1);
                parts.push(text_of(slice(text, name, end)));
                at = end;
            }
            OPEN_SQUARE => {
                let open = after_spaces(text, mark + 1);
                let quote = unit(text, open).filter(|each| matches!(*each, DOUBLE_QUOTE | SINGLE_QUOTE))?;
                let start = open + 1;
                let mut end = start;
                while unit(text, end).is_some_and(|each| !matches!(each, DOUBLE_QUOTE | SINGLE_QUOTE | NEW_LINE)) {
                    end += 1;
                }
                if end == start || unit(text, end) != Some(quote) {
                    return None;
                }
                let close = after_spaces(text, end + 1);
                if unit(text, close) != Some(CLOSE_SQUARE) {
                    return None;
                }
                parts.push(text_of(slice(text, start, end)));
                at = close + 1;
            }
            _ => return None,
        }
    }
    Some(parts)
}

fn names_before(text: &[u16]) -> Option<NamesBefore> {
    (0..text.len()).find_map(|start| {
        let first = unit(text, start)?;
        let boundary = unit_before(text, start).is_some_and(is_word) != is_word(first);
        if !boundary || !is_name_start(first) {
            return None;
        }
        let end = after_name_parts(text, start + 1);
        let parts = path_names(text, end)?;
        Some(NamesBefore { start, root: text_of(slice(text, start, end)), parts })
    })
}

/// What the receiver that ends at `end` is: a collection, `db`, a cursor, `db.getMongo()`, a session, a variable.
fn receiver_before(reading: &Reading<'_>, end_at: usize, source: Source<'_>) -> Option<Receiver> {
    let text = reading.text;
    let end = space_before(text, end_at);
    if unit_before(text, end) == Some(CLOSE_ROUND) {
        let open = *reading.open_of.get(&(end - 1))?;
        return called_receiver(reading, open, end, source);
    }
    let window = slice(text, end.saturating_sub(300), end);
    let found = names_before(window)?;
    let whole = window.len() - found.start;
    let root_at = end.saturating_sub(whole);
    let dot = space_before(text, root_at);
    let call = (unit_before(text, dot) == Some(DOT)).then(|| space_before(text, dot - 1));
    let (base, names) = match call {
        Some(call) if call > 0 && unit_before(text, call) == Some(CLOSE_ROUND) => {
            // Names after a call: session.getDatabase("x").users, db.getSiblingDB("x").logs.archive.
            let mut names = vec![found.root];
            names.extend(found.parts);
            (receiver_before(reading, call, source), names)
        }
        _ if found.root == "db" => (Some(Receiver { on_database: true, ..Receiver::default() }), found.parts),
        None => {
            let root = units_of(&found.root);
            (variable_before(source, &root, source.at + root_at, reading.depth), found.parts)
        }
        Some(_) => (None, found.parts),
    };
    with_names(base, &names)
}

/// A receiver followed by names: `db.users`, a collection with a dotted name `db.logs.archive`.
fn with_names(base: Option<Receiver>, names: &[String]) -> Option<Receiver> {
    let base = base?;
    if names.is_empty() {
        return Some(base);
    }
    if base.object.is_some() || base.cursor_of.is_some() {
        return None;
    }
    let mut all: Vec<&str> = base.collection.iter().map(String::as_str).collect();
    all.extend(names.iter().map(String::as_str));
    let collection = all.join(".");
    Some(Receiver { collection: Some(collection), ..base })
}

/// The function called by the bracket at `bracket`.
fn callee_before(reading: &Reading<'_>, bracket: usize, source: Source<'_>) -> Option<Callee> {
    let text = reading.text;
    let end = space_before(text, bracket);
    // `/([A-Za-z_$][\w$]*)$/u` on the 100 code units before: the first start of a name in the name parts at the end.
    let window = slice(text, end.saturating_sub(100), end);
    let mut parts = window.len();
    while parts > 0 && window.get(parts - 1).copied().is_some_and(is_name_part) {
        parts -= 1;
    }
    let start = (parts..window.len()).find(|at| unit(window, *at).is_some_and(is_name_start))?;
    let method_units = slice(window, start, window.len());
    let method = text_of(method_units);
    let dot = space_before(text, end - method_units.len());
    if unit_before(text, dot) != Some(DOT) {
        return Some(Callee { method, receiver: Receiver::default() });
    }
    let receiver = receiver_before(reading, dot - 1, source).unwrap_or_default();
    Some(Callee { method, receiver })
}

/// The call on a database or a collection whose arguments hold `offset` (in UTF-16 code units), if any.
#[must_use]
pub fn call_at(text: &str, offset: usize) -> Option<CallAt> {
    let units = units_of(text);
    let scanned = scan(&units, offset);
    if scanned.literal.as_deref().is_some_and(|literal| !matches!(literal, "\"" | "'" | "`")) {
        return None;
    }
    let reading = Reading { text: &units, open_of: &scanned.open_of, depth: 0 };
    let frame = scanned.frames.iter().rev().find(|frame| frame.character == OPEN_ROUND)?;
    let callee = callee_before(&reading, frame.position, Source { script: &units, at: 0 })?;
    if !callee.receiver.on_database {
        return None;
    }
    Some(CallAt {
        collection: callee.receiver.collection,
        method: callee.method,
        cursor_of: callee.receiver.cursor_of,
        argument_index: frame.commas,
        argument_start: frame.last_comma.unwrap_or(frame.position) + 1,
        database: callee.receiver.database,
    })
}

/// `/\.\s*([A-Za-z_$][\w$]*)?$/u`: where the match starts, and the name typed after the dot.
fn member_before(text: &[u16]) -> Option<(usize, &[u16])> {
    (0..text.len()).find_map(|dot| {
        if unit(text, dot) != Some(DOT) {
            return None;
        }
        let name = after_spaces(text, dot + 1);
        if name == text.len() {
            return Some((dot, slice(text, name, name)));
        }
        let typed = unit(text, name).is_some_and(is_name_start) && after_name_parts(text, name + 1) == text.len();
        typed.then(|| (dot, slice(text, name, text.len())))
    })
}

/// A member being typed after `db.`, a collection, a cursor, `db.getMongo().` or a session, the caret at `offset` (in
/// UTF-16 code units).
#[must_use]
pub fn member_at(text: &str, offset: usize) -> Option<MemberAt> {
    let units = units_of(text);
    let (index, typed) = member_before(slice(&units, 0, offset))?;
    let prefix = text_of(typed);
    let start = offset.saturating_sub(typed.len());
    let scanned = scan(&units, index);
    if scanned.literal.is_some() {
        return None;
    }
    let reading = Reading { text: &units, open_of: &scanned.open_of, depth: 0 };
    let receiver = receiver_before(&reading, index, Source { script: &units, at: 0 })?;
    if let Some(object) = receiver.object {
        return Some(match object {
            RuntimeObject::Mongo => MemberAt::Mongo { prefix, start },
            RuntimeObject::Session => MemberAt::Session { prefix, start },
        });
    }
    if receiver.cursor_of.is_some() {
        return Some(MemberAt::Cursor { prefix, start });
    }
    let database = receiver.database;
    Some(match receiver.collection {
        None => MemberAt::Db { prefix, start, database },
        Some(collection) => MemberAt::Collection { collection, prefix, start, database },
    })
}

/// Whether the caret, at `offset` (in UTF-16 code units), is inside a string, a comment or a regular expression: the
/// quote, `//`, `/*` or `/` it opened with.
#[must_use]
pub fn literal_at(text: &str, offset: usize) -> Option<String> {
    scan(&units_of(text), offset).literal
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use datardo_shared::json::{Json, to_json};
    use serde::Deserialize;
    use serde_json::json;

    /// The text and the caret's offset of a script written with `|` at the caret, the offset in UTF-16 code units.
    fn caret(script: &str) -> (String, usize) {
        let at = script.find('|').unwrap();
        let offset = script[..at].encode_utf16().count();
        (script.replacen('|', "", 1), offset)
    }

    fn member(script: &str) -> Json {
        let (text, offset) = caret(script);
        to_json(&member_at(&text, offset))
    }

    fn call(script: &str) -> Json {
        let (text, offset) = caret(script);
        to_json(&call_at(&text, offset))
    }

    mod playground_autocomplete {
        use super::*;

        #[test]
        fn lists_the_collections_then_the_methods_of_db_after_db() {
            assert_eq!(member("db.|"), json!({ "kind": "db", "prefix": "", "start": 3 }));
        }

        #[test]
        fn lists_the_methods_of_a_collection_that_match_what_was_typed() {
            assert_eq!(
                member("db.orders.fi|"),
                json!({ "kind": "collection", "collection": "orders", "prefix": "fi", "start": 10 })
            );
        }

        #[test]
        fn suggests_the_fields_of_the_sample_in_a_filter() {
            assert_eq!(
                call("db.orders.find({ sta| })"),
                json!({ "collection": "orders", "method": "find", "argumentIndex": 0, "argumentStart": 15 })
            );
        }

        #[test]
        fn lists_the_methods_of_a_cursor_in_order() {
            assert_eq!(
                member(r#"db.orders.find({ status: "paid" }).|"#),
                json!({ "kind": "cursor", "prefix": "", "start": 35 })
            );
        }

        #[test]
        fn suggests_the_fields_as_for_a_sort_in_sort() {
            assert_eq!(
                call("db.orders.find({}).sort({ | })"),
                json!({
                    "collection": "orders",
                    "method": "sort",
                    "cursorOf": "find",
                    "argumentIndex": 0,
                    "argumentStart": 24,
                })
            );
        }

        #[test]
        fn lists_the_methods_of_a_session_held_in_a_variable() {
            assert_eq!(
                member("const s = db.getMongo().startSession(); s.|"),
                json!({ "kind": "session", "prefix": "", "start": 42 })
            );
        }

        #[test]
        fn lists_the_collections_of_the_database_a_session_names() {
            assert_eq!(
                member(r#"const s = db.getMongo().startSession(); s.getDatabase("archive").|"#),
                json!({ "kind": "db", "prefix": "", "start": 65, "database": "archive" })
            );
        }

        #[test]
        fn lists_the_methods_of_the_connection() {
            assert_eq!(member("db.getMongo().|"), json!({ "kind": "mongo", "prefix": "", "start": 14 }));
        }

        #[test]
        fn suggests_nothing_after_a_dot_in_a_comment() {
            assert_eq!(member("// db.|"), Json::Null);
            let (text, offset) = caret("// db.|");
            assert_eq!(literal_at(&text, offset).as_deref(), Some("//"));
        }

        #[test]
        fn lists_the_collections_of_archive_after_use_archive() {
            assert_eq!(member("use(\"archive\")\ndb.|"), json!({ "kind": "db", "prefix": "", "start": 18 }));
        }
    }

    mod receiver {
        use super::*;

        #[derive(Deserialize)]
        struct Fixture {
            receiver: Vec<ScriptCase>,
            offsets: Vec<OffsetCase>,
        }

        #[derive(Deserialize)]
        struct ScriptCase {
            script: String,
            call: Json,
            member: Json,
            literal: Json,
        }

        #[derive(Deserialize)]
        struct OffsetCase {
            text: String,
            offset: usize,
            call: Json,
            member: Json,
            literal: Json,
        }

        fn fixture() -> Fixture {
            serde_json::from_str(include_str!("../../../tests/fixtures/playground/receiver.json")).unwrap()
        }

        #[test]
        fn gives_what_the_typescript_gives_for_every_script_of_the_fixture() {
            for case in fixture().receiver {
                let (text, offset) = caret(&case.script);
                assert_eq!(to_json(&call_at(&text, offset)), case.call, "callAt of {:?}", case.script);
                assert_eq!(to_json(&member_at(&text, offset)), case.member, "memberAt of {:?}", case.script);
                assert_eq!(to_json(&literal_at(&text, offset)), case.literal, "literalAt of {:?}", case.script);
            }
        }

        #[test]
        fn reads_offsets_past_the_text_at_its_start_and_inside_a_character_as_the_typescript_does() {
            for case in fixture().offsets {
                let (text, offset) = (case.text.as_str(), case.offset);
                assert_eq!(to_json(&call_at(text, offset)), case.call, "callAt of {text:?} at {offset}");
                assert_eq!(to_json(&member_at(text, offset)), case.member, "memberAt of {text:?} at {offset}");
                assert_eq!(to_json(&literal_at(text, offset)), case.literal, "literalAt of {text:?} at {offset}");
            }
        }

        #[test]
        fn counts_offsets_in_utf16_code_units() {
            assert_eq!(
                call("😀 db.orders.find({ 😀: 1, | })"),
                json!({ "collection": "orders", "method": "find", "argumentIndex": 0, "argumentStart": 18 })
            );
            assert_eq!(member("\"😀\" + db.|"), json!({ "kind": "db", "prefix": "", "start": 10 }));
        }

        #[test]
        fn follows_three_variables_and_no_more() {
            assert_eq!(
                member("const a = db.orders; const b = a; const c = b; const d = c; d.|"),
                json!({ "kind": "collection", "collection": "orders", "prefix": "", "start": 62 })
            );
            assert_eq!(
                member("const a = db.orders; const b = a; const c = b; const d = c; const e = d; e.|"),
                Json::Null
            );
        }
    }
}
