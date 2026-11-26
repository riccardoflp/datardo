//! Ported from `src/features/document/parse-insert-text.ts`
//! Feature: document.parse-insert-text. Turns the text of the insert dialog into the documents to insert, each value
//! with its type: one document, an array of them, one document per line as mongoexport writes them, or a pasted
//! `db.<collection>.insertOne(…)`, `insertMany(…)` or `insert(…)`. The text is read by the mongosh reader of
//! `query.parse` (for now the one of the pipeline editor), and never run.

use super::text;
use super::types::JsonRecord;
use super::write::values::is_document_value;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use datardo_shared::json::Json;
use datardo_shared::text_units::{is_js_space, js_trim};

/// The documents of the text, in order, or the message the dialog shows.
pub type InsertDocuments = Result<Vec<JsonRecord>, String>;

/// Whether a character is one `.` of a regular expression does not match.
fn is_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_' || character == '$'
}

/// The characters of a text read by the rules of a regular expression, from a place.
struct Matcher<'a> {
    characters: &'a [char],
    at: usize,
}

impl Matcher<'_> {
    fn spaces(&mut self) {
        while self.characters.get(self.at).copied().is_some_and(is_js_space) {
            self.at += 1;
        }
    }

    fn literal(&mut self, word: &str) -> bool {
        let length = word.chars().count();
        let matched =
            self.characters.get(self.at..self.at + length).is_some_and(|found| found.iter().copied().eq(word.chars()));
        if matched {
            self.at += length;
        }
        matched
    }

    /// `(["'])(?:(?!\1).)*\1`: a quoted name on one line.
    fn quoted(&mut self) -> bool {
        let Some(quote) = self.characters.get(self.at).copied().filter(|each| *each == '"' || *each == '\'') else {
            return false;
        };
        let mut at = self.at + 1;
        while let Some(&character) = self.characters.get(at) {
            if character == quote {
                self.at = at + 1;
                return true;
            }
            if is_line_terminator(character) {
                return false;
            }
            at += 1;
        }
        false
    }

    /// `\.\s*[A-Za-z_$][\w$]*`
    fn by_name(&mut self) -> bool {
        if !self.literal(".") {
            return false;
        }
        self.spaces();
        let first = self.characters.get(self.at).copied();
        if !first.is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$') {
            return false;
        }
        while self.characters.get(self.at).copied().is_some_and(is_word) {
            self.at += 1;
        }
        true
    }

    /// `\.\s*getCollection\(\s*(["'])(?:(?!\1).)*\1\s*\)`
    fn by_get_collection(&mut self) -> bool {
        if !self.literal(".") {
            return false;
        }
        self.spaces();
        if !self.literal("getCollection(") {
            return false;
        }
        self.spaces();
        if !self.quoted() {
            return false;
        }
        self.spaces();
        self.literal(")")
    }

    /// `\[\s*(["'])(?:(?!\2).)*\2\s*\]`
    fn by_brackets(&mut self) -> bool {
        if !self.literal("[") {
            return false;
        }
        self.spaces();
        if !self.quoted() {
            return false;
        }
        self.spaces();
        self.literal("]")
    }

    /// `\s*\.\s*insert(?:One|Many)?\s*\(`
    fn insert_open(&mut self) -> bool {
        self.spaces();
        if !self.literal(".") {
            return false;
        }
        self.spaces();
        if !self.literal("insert") {
            return false;
        }
        let after_insert = self.at;
        for suffix in ["One", "Many", ""] {
            self.at = after_insert;
            if self.literal(suffix) {
                self.spaces();
                if self.literal("(") {
                    return true;
                }
            }
        }
        false
    }
}

/// The arguments of a whole pasted insert call, with the collection by name, by `getCollection("…")` or by `db["…"]`:
/// the text between the parentheses (`([\s\S]*)\)\s*;?$`).
fn insert_call_arguments(characters: &[char]) -> Option<&[char]> {
    let mut matcher = Matcher { characters, at: 0 };
    if !matcher.literal("db") {
        return None;
    }
    matcher.spaces();
    let start = matcher.at;
    let collection = [Matcher::by_name, Matcher::by_get_collection, Matcher::by_brackets].into_iter().any(|by| {
        matcher.at = start;
        by(&mut matcher) && {
            let after = matcher.at;
            let opened = matcher.insert_open();
            if !opened {
                matcher.at = after;
            }
            opened
        }
    });
    if !collection {
        return None;
    }
    let rest = &characters[matcher.at..];
    let close = rest.iter().rposition(|each| *each == ')')?;
    let tail = &rest[close + 1..];
    let spaces = tail.iter().take_while(|each| is_js_space(**each)).count();
    matches!(&tail[spaces..], [] | [';']).then(|| &rest[..close])
}

/// The index after the bracket that closes the one the text starts with; 0 when it starts with none.
fn matching_close(source: &[char]) -> usize {
    if !matches!(source.first(), Some('{' | '[')) {
        return 0;
    }
    let mut depth: i64 = 0;
    let mut index = 0;
    while let Some(&character) = source.get(index) {
        if character == '"' || character == '\'' {
            index = string_end(source, index);
        } else if "{[(".contains(character) {
            depth += 1;
        } else if "}])".contains(character) {
            depth -= 1;
            if depth == 0 {
                return index + 1;
            }
        }
        index += 1;
    }
    0
}

/// The index of the quote that closes the string opened at `start`.
fn string_end(source: &[char], start: usize) -> usize {
    let quote = source.get(start).copied();
    let mut index = start + 1;
    while index < source.len() && source.get(index).copied() != quote {
        index += if source.get(index) == Some(&'\\') { 2 } else { 1 };
    }
    index
}

/// The first argument of a whole pasted insert call, without the options after it; the text itself otherwise.
fn unwrapped_insert_call(source: &str) -> String {
    let characters: Vec<char> = source.chars().collect();
    let Some(args) = insert_call_arguments(&characters) else {
        return source.to_owned();
    };
    let args: String = args.iter().collect();
    let args: Vec<char> = js_trim(&args).chars().collect();
    let end = matching_close(&args);
    if end > 0 { args[..end].iter().collect() } else { args.iter().collect() }
}

/// `^\s*\{.*\}\s*,?\s*$`: a line of mongoexport's JSON Lines, one document, with an optional final comma.
fn is_document_line(line: &str) -> bool {
    let characters: Vec<char> = line.chars().collect();
    let start = characters.iter().take_while(|each| is_js_space(**each)).count();
    if characters.get(start) != Some(&'{') {
        return false;
    }
    let rest = &characters[start + 1..];
    let Some(close) = rest.iter().rposition(|each| *each == '}') else {
        return false;
    };
    if rest[..close].iter().copied().any(is_line_terminator) {
        return false;
    }
    let tail = &rest[close + 1..];
    let spaces = tail.iter().take_while(|each| is_js_space(**each)).count();
    let tail = match &tail[spaces..] {
        [',', after @ ..] => after,
        other => other,
    };
    tail.iter().copied().all(is_js_space)
}

/// A line without its final comma and the spaces after it (`/,\s*$/u`).
fn without_final_comma(line: &str) -> &str {
    let trimmed = line.trim_end_matches(is_js_space);
    trimmed.strip_suffix(',').unwrap_or(line)
}

/// The value of the text, or of each of its lines when it is mongoexport's JSON Lines.
fn value_of_text(source: &str, makers: &mut Makers<'_>) -> Result<Json, String> {
    let message = match value_of(source, makers) {
        Ok(value) => return Ok(value),
        Err(error) => error.message,
    };
    let lines: Vec<&str> = source.split('\n').filter(|line| !js_trim(line).is_empty()).collect();
    if lines.len() < 2 || !lines.iter().all(|line| is_document_line(line)) {
        return Err(message);
    }
    let mut values = Vec::with_capacity(lines.len());
    for line in lines {
        values.push(value_of(without_final_comma(line), makers).map_err(|error| error.message)?);
    }
    Ok(Json::Array(values))
}

/// Feature: document.parse-insert-text. The documents of the insert dialog's text, or the message it shows instead.
/// `makers` gives the time of the insert to `ISODate()` and new ids to `ObjectId()`; without them (`no_makers()`)
/// those two are not read.
///
/// # Errors
/// The message the dialog shows.
pub fn documents_of_text(source: &str, makers: &mut Makers<'_>) -> InsertDocuments {
    let unwrapped = unwrapped_insert_call(js_trim(source));
    if js_trim(&unwrapped).is_empty() {
        return Err(text::parse::EMPTY.to_owned());
    }
    let items = match value_of_text(&unwrapped, makers)? {
        Json::Array(items) => items,
        value => vec![value],
    };
    if items.is_empty() {
        return Err(text::parse::EMPTY_ARRAY.to_owned());
    }
    if let Some(wrong) = items.iter().position(|item| !is_document_value(item)) {
        #[allow(clippy::cast_precision_loss)]
        let position = (wrong + 1) as f64;
        return Err(if items.len() > 1 { text::parse::item(position) } else { text::parse::NOT_A_DOCUMENT.to_owned() });
    }
    Ok(items
        .into_iter()
        .filter_map(|item| match item {
            Json::Object(document) => Some(document),
            _ => None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aggregate::mongosh::format::{Layout, formatted_value};
    use crate::document::testing::{NOW, double, int, long, makers, object_id};
    use datardo_shared::js::json_text;
    use datardo_shared::json::js_number;
    use serde_json::json;

    fn documents(text: &str) -> Json {
        match documents_of_text(text, &mut makers()) {
            Ok(documents) => Json::Array(documents.into_iter().map(Json::Object).collect()),
            Err(message) => Json::String(message),
        }
    }

    mod document_parse_insert_text {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_result() {
            let rows = [
                ("{ name: \"Ada\" }", json!([{ "name": "Ada" }])),
                ("[ { a: 1 }, { a: 2 } ]", json!([{ "a": int(1) }, { "a": int(2) }])),
                ("{\"a\":1}\n{\"a\":2}", json!([{ "a": int(1) }, { "a": int(2) }])),
                ("db.people.insertMany([ { a: 1 } ], { ordered: false })", json!([{ "a": int(1) }])),
                ("db.getCollection(\"my-people\").insertOne({ a: 1 });", json!([{ "a": int(1) }])),
                ("[ { a: 1 }, 2 ]", json!("Item 2 is not a document: each must be an object { … }")),
                ("{ $oid: \"65a1b2c3d4e5f60718293a4b\" }", json!("A document must be an object { … }")),
                ("[]", json!("The array is empty: add the documents to insert")),
            ];
            for (text, result) in rows {
                assert_eq!(documents(text), result, "{text}");
            }
        }

        #[test]
        fn says_what_to_enter_when_the_text_is_empty() {
            assert_eq!(documents("   \n "), json!("Enter a document, e.g. { name: \"Ada\" }"));
        }

        #[test]
        fn reads_db_insert_and_keeps_the_documents_of_an_insertmany_without_its_options() {
            assert_eq!(documents("db[\"people\"].insert({ a: 1 })"), json!([{ "a": int(1) }]));
            assert_eq!(
                documents("db.people.insertMany([{ s: ')' }, { s: '(' }])"),
                json!([{ "s": ")" }, { "s": "(" }])
            );
        }

        #[test]
        fn reads_back_what_copy_as_writes_as_mongosh_extended_json_json_lines_or_an_insert_command_with_the_same_types()
        {
            let first = json!({
                "_id": object_id("65f1c0de9a7b4e00012f3a2c"),
                "i": int(1),
                "l": long("9007199254740993"),
                "d": { "$numberDecimal": "12.50" },
            });
            let second = json!({ "_id": object_id("65f1c0de9a7b4e00012f3a2d"), "i": int(2), "l": long("5"), "d": double("5.0") });
            let both = json!([first, second]);
            let mongosh = formatted_value(&both, Layout::Pretty { width: 76, level: None });
            assert_eq!(documents(&mongosh), both);
            assert_eq!(documents(&serde_json::to_string_pretty(&both).unwrap_or_default()), both);
            assert_eq!(documents(&format!("{}\n{}", json_text(&first), json_text(&second))), both);
            assert_eq!(documents(&format!("db.people.insertMany({mongosh})")), both);
        }

        #[test]
        fn reads_one_line_a_1_alone_as_the_reader_reads_it_not_as_a_document_the_rule_of_lines_needs_two() {
            let read = documents_of_text("{ a: 1 },", &mut makers());
            assert!(read.is_err_and(|message| message.starts_with("JSON5: invalid character ','")));
        }

        #[test]
        fn reads_isodate_as_the_time_of_the_insert() {
            assert_eq!(
                documents("{ at: ISODate() }"),
                json!([{ "at": { "$date": { "$numberLong": json_text(&js_number(NOW)) } } }])
            );
        }
    }
}
