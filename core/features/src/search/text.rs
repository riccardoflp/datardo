//! Ported from `src/features/search/text.ts`
//! Feature: search.text. What the typed text looks for: the text of the search row, with the mode and **Match case**,
//! turned into a pattern, the same pattern without regard to case, and, in **Contains** mode, the whole text compared
//! with numbers and booleans as whole values. Ported from Mongoster's `src/search.ts › needleOf`, `unwrap`, `escapeRe`.
//! The module also holds the words of the Search documents page (R10.1): the area's text module and the card share the
//! name `text`.

use super::types::{MatchKind, RunState, SearchMode};
use datardo_shared::text_units::{group_thousands, js_trim};
use regress::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// `1 collection`, `14 collections`, `12,400 documents`.
fn count_of(count: f64, noun: &str) -> String {
    if count == 1.0 {
        format!("{} {noun}", group_thousands(count))
    } else {
        format!("{} {noun}s", group_thousands(count))
    }
}

/// *Type something to search.*
pub const BLANK: &str = "Type something to search.";

/// *Search documents*
pub const TITLE: &str = "Search documents";

/// The texts of `placeholder`.
pub mod placeholder {
    /// *Text, _id, number or date to find in any field — Enter searches*
    pub const CONTAINS: &str = "Text, _id, number or date to find in any field  —  Enter searches";

    /// *^mario|rossi$ or /^ma/i — Enter searches*
    pub const REGEX: &str = "^mario|rossi$  or  /^ma/i  —  Enter searches";
}

/// The texts of `mode`.
pub mod mode {
    /// *Mode*
    pub const LABEL: &str = "Mode";

    /// *Contains*
    pub const CONTAINS: &str = "Contains";

    /// *Regex*
    pub const REGEX: &str = "Regex";

    /// *Contains: the text anywhere in a value (an _id, a number or a date as a whole); Regex: a regular expression*
    pub const TOOLTIP: &str =
        "Contains: the text anywhere in a value (an _id, a number or a date as a whole); Regex: a regular expression";
}

/// *Search*
pub const SEARCH: &str = "Search";

/// *Stop*
pub const STOP: &str = "Stop";

/// The texts of `scope`.
pub mod scope {
    /// *In*
    pub const IN: &str = "In";

    /// *Every database*
    pub const EVERY_DATABASE: &str = "Every database";

    /// *Collections*
    pub const COLLECTIONS: &str = "Collections";

    /// *All collections*
    pub const ALL_COLLECTIONS: &str = "All collections";

    /// *view*
    pub const VIEW: &str = "view";
}

/// The texts of `options`.
pub mod options {
    /// *Match case*
    pub const MATCH_CASE: &str = "Match case";

    /// *Field names*
    pub const FIELD_NAMES: &str = "Field names";

    /// *Also find the text in field names*
    pub const FIELD_NAMES_TOOLTIP: &str = "Also find the text in field names";

    /// *Views*
    pub const VIEWS: &str = "Views";

    /// *Views usually show documents of a collection already searched*
    pub const VIEWS_TOOLTIP: &str = "Views usually show documents of a collection already searched";

    /// *Read*
    pub const READ: &str = "Read";

    /// *per collection*
    pub const PER_COLLECTION: &str = "per collection";

    /// The texts of `limits`.
    pub mod limits {
        /// *every document*
        pub const EVERY: &str = "every document";

        /// *the first 1,000*
        pub const FIRST_1000: &str = "the first 1,000";

        /// *the first 10,000*
        pub const FIRST_10000: &str = "the first 10,000";

        /// *the first 100,000*
        pub const FIRST_100000: &str = "the first 100,000";

        /// The words of a choice of **Read**: 0 is every document.
        #[must_use]
        pub fn of(limit: u32) -> &'static str {
            match limit {
                1000 => FIRST_1000,
                10_000 => FIRST_10000,
                100_000 => FIRST_100000,
                _ => EVERY,
            }
        }
    }
}

/// The texts of `summary`.
pub mod summary {
    use crate::search::text::count_of;
    use datardo_shared::text_units::group_thousands;

    /// *Listing the collections…*
    pub const LISTING: &str = "Listing the collections…";

    /// `${groupThousands(read)} of ${countOf(total, 'collection')} read`
    #[must_use]
    pub fn reading(read: f64, total: f64) -> String {
        format!("{} of {} read", group_thousands(read), count_of(total, "collection"))
    }

    /// countOf(total, 'collection')
    #[must_use]
    pub fn collections(total: f64) -> String {
        count_of(total, "collection")
    }

    /// `${countOf(total, 'collection')} (${groupThousands(read)} read)`
    #[must_use]
    pub fn stopped(total: f64, read: f64) -> String {
        format!("{} ({} read)", count_of(total, "collection"), group_thousands(read))
    }

    /// `${countOf(read, 'document')} read`
    #[must_use]
    pub fn documents_read(read: f64) -> String {
        format!("{} read", count_of(read, "document"))
    }

    /// `${countOf(documents, 'document')} found in ${countOf(collections, 'collection')}`
    #[must_use]
    pub fn found(documents: f64, collections: f64) -> String {
        format!("{} found in {}", count_of(documents, "document"), count_of(collections, "collection"))
    }

    /// `${groupThousands(count)} not readable`
    #[must_use]
    pub fn not_readable(count: f64) -> String {
        format!("{} not readable", group_thousands(count))
    }

    /// Databases and collections left out because they are excluded from searches (`search.collections`).
    #[must_use]
    pub fn excluded(count: f64) -> String {
        format!("{} excluded", group_thousands(count))
    }

    /// `2.4 s`: milliseconds as seconds, to a tenth.
    #[must_use]
    pub fn seconds(milliseconds: f64) -> String {
        format!("{} s", crate::js_like::to_fixed(milliseconds / 1000.0, 1))
    }

    /// * · *
    pub const SEPARATOR: &str = " · ";

    /// The texts of `states`.
    pub mod states {
        /// *searching…*
        pub const LISTING: &str = "searching…";

        /// *searching…*
        pub const SEARCHING: &str = "searching…";

        /// *stopped*
        pub const STOPPED: &str = "stopped";

        /// *done*
        pub const DONE: &str = "done";

        /// *error*
        pub const ERROR: &str = "error";

        /// The text of a state of the search: `text.summary.states[state]`.
        #[must_use]
        pub fn of(state: super::super::RunState) -> &'static str {
            use super::super::RunState;
            match state {
                RunState::Listing => LISTING,
                RunState::Searching => SEARCHING,
                RunState::Stopped => STOPPED,
                RunState::Done => DONE,
                RunState::Error => ERROR,
            }
        }
    }
}

/// The texts of `group`.
pub mod group {
    use crate::search::text::count_of;
    use datardo_shared::text_units::group_thousands;

    /// countOf(count, 'document')
    #[must_use]
    pub fn documents(count: f64) -> String {
        count_of(count, "document")
    }

    /// `reading… 1,200 / 52,000`, without the estimate when there is none.
    #[must_use]
    pub fn reading(read: f64, estimate: Option<f64>) -> String {
        match estimate {
            None => format!("reading… {}", group_thousands(read)),
            Some(estimate) => format!("reading… {} / {}", group_thousands(read), group_thousands(estimate)),
        }
    }

    /// `first ${groupThousands(limit)} read`
    #[must_use]
    pub fn first_read(limit: f64) -> String {
        format!("first {} read", group_thousands(limit))
    }

    /// *Open in collection*
    pub const OPEN_IN_COLLECTION: &str = "Open in collection";

    /// `Open ${namespace} filtered on the matching documents (up to ${groupThousands(1000)})`
    #[must_use]
    pub fn open_tooltip(namespace: &str) -> String {
        format!("Open {namespace} filtered on the matching documents (up to {})", group_thousands(1000.0))
    }

    /// `+${groupThousands(count)} more ${count === 1 ? 'document' : 'documents'} — `
    #[must_use]
    pub fn more_documents(count: f64) -> String {
        format!("+{} more {} — ", group_thousands(count), if count == 1.0 { "document" } else { "documents" })
    }

    /// *Copy _id*
    pub const COPY_ID: &str = "Copy _id";

    /// *Open document*
    pub const OPEN_DOCUMENT: &str = "Open document";

    /// `+${groupThousands(count)} more ${count === 1 ? 'match' : 'matches'} in this document`
    #[must_use]
    pub fn more_matches(count: f64) -> String {
        format!("+{} more {} in this document", group_thousands(count), if count == 1.0 { "match" } else { "matches" })
    }
}

/// The texts of `kinds`.
pub mod kinds {
    /// **
    pub const STRING: &str = "";

    /// *number*
    pub const NUMBER: &str = "number";

    /// *boolean*
    pub const BOOLEAN: &str = "boolean";

    /// *date*
    pub const DATE: &str = "date";

    /// *ObjectId*
    pub const OBJECT_ID: &str = "ObjectId";

    /// *UUID*
    pub const UUID: &str = "UUID";

    /// *regex*
    pub const REGEX: &str = "regex";

    /// *code*
    pub const CODE: &str = "code";

    /// *field name*
    pub const FIELD_NAME: &str = "field name";

    /// The text of a kind of match: `text.kinds[kind]`.
    #[must_use]
    pub fn of(kind: super::MatchKind) -> &'static str {
        use super::MatchKind;
        match kind {
            MatchKind::String => STRING,
            MatchKind::Number => NUMBER,
            MatchKind::Boolean => BOOLEAN,
            MatchKind::Date => DATE,
            MatchKind::ObjectId => OBJECT_ID,
            MatchKind::Uuid => UUID,
            MatchKind::Regex => REGEX,
            MatchKind::Code => CODE,
            MatchKind::FieldName => FIELD_NAME,
        }
    }
}

/// The texts of `empty`.
pub mod empty {
    /// `No document contains “${typed}”.`
    #[must_use]
    pub fn done(typed: &str) -> String {
        format!("No document contains “{typed}”.")
    }

    /// `No document contains “${typed}” in the collections read.`
    #[must_use]
    pub fn stopped(typed: &str) -> String {
        format!("No document contains “{typed}” in the collections read.")
    }
}

/// `Searching “${typed}” in ${connection}`
#[must_use]
pub fn progress(typed: &str, connection: &str) -> String {
    format!("Searching “{typed}” in {connection}")
}

/// The texts of `open`.
pub mod open {
    use datardo_shared::text_units::group_thousands;

    /// `Open ${namespace} with the documents found`
    #[must_use]
    pub fn title(namespace: &str) -> String {
        format!("Open {namespace} with the documents found")
    }

    /// `open ${namespace} with the filter ${filter}`
    #[must_use]
    pub fn step(namespace: &str, filter: &str) -> String {
        format!("open {namespace} with the filter {filter}")
    }

    /// `${collection}: the filter has the first ${groupThousands(kept)} of ${groupThousands(found)} matching documents.`
    #[must_use]
    pub fn more(collection: &str, kept: f64, found: f64) -> String {
        format!(
            "{collection}: the filter has the first {} of {} matching documents.",
            group_thousands(kept),
            group_thousands(found)
        )
    }

    /// *Nothing is written; closing the tab is enough.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written; closing the tab is enough.";
}

/// The texts of `copy`.
pub mod copy {
    /// *Copy _id*
    pub const TITLE: &str = "Copy _id";

    /// `copy ${id} to the clipboard`
    #[must_use]
    pub fn step(id: &str) -> String {
        format!("copy {id} to the clipboard")
    }

    /// *Copied to the clipboard*
    pub const COPIED: &str = "Copied to the clipboard";

    /// *Nothing is written to a deployment.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written to a deployment.";
}

/// The texts of `show`.
pub mod show {
    /// *open the Search documents page*
    pub const OPEN_STEP: &str = "open the Search documents page";

    /// `set the scope of the search to ${scope}`
    #[must_use]
    pub fn scope_step(scope: &str) -> String {
        format!("set the scope of the search to {scope}")
    }

    /// `search “${typed}”`
    #[must_use]
    pub fn start_step(typed: &str) -> String {
        format!("search “{typed}”")
    }

    /// *stop the search*
    pub const STOP_STEP: &str = "stop the search";

    /// *Nothing is written; closing the tab is enough.*
    pub const NOTHING_WRITTEN: &str = "Nothing is written; closing the tab is enough.";
}

/// The texts of `commands`.
pub mod commands {
    /// *Search documents*
    pub const SHOW: &str = "Search documents";
}

/// The words of the page the cards do not write: the names of its parts for the accessibility tree.
pub mod window {
    /// *Text to find*
    pub const TEXT: &str = "Text to find";

    /// *Search*
    pub const SEARCH_ROW: &str = "Search";

    /// *Where to search*
    pub const SCOPE_ROW: &str = "Where to search";

    /// *Options*
    pub const OPTIONS_ROW: &str = "Options";

    /// *Documents found*
    pub const RESULTS: &str = "Documents found";

    /// *Document found*
    pub const ITEM_MENU: &str = "Document found";

    /// *Reading the document…*
    pub const READING: &str = "Reading the document…";

    /// *This document is no longer in its collection.*
    pub const GONE: &str = "This document is no longer in its collection.";

    /// *Select a document found to see it whole.*
    pub const NOTHING: &str = "Select a document found to see it whole.";
}

/// A regular expression as JavaScript's `RegExp` holds it: its source and its flags, in the order JavaScript writes
/// them (`dgimsuvy`), compiled with `regress`, which follows ECMAScript's syntax and meaning.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct JsRegExp {
    /// The source, as given.
    pub source: String,
    /// The flags.
    pub flags: String,
}

impl JsRegExp {
    /// The source as JavaScript's `source` writes it: `(?:)` when empty, a `/` outside a class and the line breaks
    /// escaped.
    #[must_use]
    pub fn written_source(&self) -> String {
        if self.source.is_empty() {
            return "(?:)".to_owned();
        }
        let mut written = String::with_capacity(self.source.len());
        let mut escaping = false;
        let mut in_class = false;
        for character in self.source.chars() {
            match character {
                '\n' => written.push_str(if escaping { "n" } else { "\\n" }),
                '\r' => written.push_str(if escaping { "r" } else { "\\r" }),
                '\u{2028}' => written.push_str(if escaping { "u2028" } else { "\\u2028" }),
                '\u{2029}' => written.push_str(if escaping { "u2029" } else { "\\u2029" }),
                '/' if !escaping && !in_class => written.push_str("\\/"),
                _ => written.push(character),
            }
            if !escaping {
                match character {
                    '[' => in_class = true,
                    ']' => in_class = false,
                    _ => {}
                }
            }
            escaping = !escaping && character == '\\';
        }
        written
    }

    /// The expression as a literal: `/^ma/i`.
    #[must_use]
    pub fn literal(&self) -> String {
        format!("/{}/{}", self.written_source(), self.flags)
    }
}

/// What a text looks for, or why it cannot be searched.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Wanted {
    /// What it looks for.
    Wanted {
        /// The mode.
        mode: SearchMode,
        /// Matched anywhere in a value.
        pattern: JsRegExp,
        /// The same pattern with `i`, for ObjectIds, UUIDs and dates, whatever **Match case** says.
        any_case: JsRegExp,
        /// **Contains** only: the text, compared with numbers and booleans as a whole value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        whole: Option<String>,
    },
    /// Why it cannot be searched.
    Error {
        /// The message.
        message: String,
    },
}

/// A regular expression of the module, compiled once; `None` if it could not be (it can: the tests compile each).
fn constant(cell: &'static OnceLock<Option<Regex>>, source: &str, flags: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::with_flags(source, flags).ok()).as_ref()
}

/// The text of a group of a match, `""` when the group took part in nothing.
fn group_text<'a>(text: &'a str, found: &regress::Match, index: usize) -> &'a str {
    found.group(index).and_then(|range| text.get(range)).unwrap_or("")
}

/// The mongosh helpers whose value is unwrapped in **Contains** mode: `ObjectId("…")`, `NumberLong(42)`.
fn helper_call() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    constant(
        &CELL,
        r#"^(?:new\s+)?(?:ObjectId|ISODate|Date|UUID|NumberLong|NumberInt|NumberDecimal|Long|Int32|Double|Decimal128)\(\s*(['"]?)(.*?)\1\s*\)$"#,
        "isu",
    )
}

/// A text between two `"` or two `'`.
fn quoted() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    constant(&CELL, r#"^(['"])(.*)\1$"#, "su")
}

/// The value inside a mongosh helper or quotes, or the text itself.
fn unwrapped(typed: &str) -> &str {
    if let Some(call) = helper_call().and_then(|pattern| pattern.find(typed)) {
        return group_text(typed, &call, 2);
    }
    match quoted().and_then(|pattern| pattern.find(typed)) {
        Some(in_quotes) => group_text(typed, &in_quotes, 2),
        None => typed,
    }
}

/// The text with every character a regular expression gives a meaning to escaped: `a.b` finds `a.b` only.
fn escaped(literal: &str) -> String {
    let mut written = String::with_capacity(literal.len());
    for character in literal.chars() {
        if matches!(character, '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\') {
            written.push('\\');
        }
        written.push(character);
    }
    written
}

/// A text written as `/source/flags`.
fn regex_literal() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    constant(&CELL, r"^\/(.+)\/([a-z]*)$", "su")
}

/// The flags JavaScript knows, in the order it writes them.
const FLAG_ORDER: &str = "dgimsuvy";

/// Whether the parentheses of a source close more groups than it opens, outside classes and escapes.
fn closes_more_than_it_opens(source: &str) -> bool {
    let (mut depth, mut escaping, mut in_class) = (0_i64, false, false);
    for character in source.chars() {
        if escaping {
            escaping = false;
            continue;
        }
        match character {
            '\\' => escaping = true,
            '[' => in_class = true,
            ']' => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The reason V8 gives for an error `regress` words its own way, for the errors met most; the others as `regress`
/// words them.
fn v8_reason(reason: &str, source: &str) -> String {
    match reason {
        "Unbalanced bracket" => "Unterminated character class".to_owned(),
        "Unbalanced parenthesis" if closes_more_than_it_opens(source) => "Unmatched ')'".to_owned(),
        "Unbalanced parenthesis" => "Unterminated group".to_owned(),
        "Quantifier not allowed here" | "Invalid quantifier" => "Nothing to repeat".to_owned(),
        "Incomplete escape" => "\\ at end of pattern".to_owned(),
        "Invalid unicode escape" => "Invalid Unicode escape".to_owned(),
        _ => reason.to_owned(),
    }
}

impl JsRegExp {
    /// The expression compiled as JavaScript's `new RegExp(source, flags)` compiles it, or the message of the error:
    /// `Invalid regular expression: /([/: Unterminated character class`.
    ///
    /// # Errors
    /// The message, when the source is not a valid regular expression with these flags.
    pub fn compiled(&self) -> Result<Regex, String> {
        Regex::with_flags(&self.source, self.flags.as_str()).map_err(|error| {
            format!(
                "Invalid regular expression: /{}/{}: {}",
                self.written_source(),
                self.flags,
                v8_reason(&error.text, &self.source)
            )
        })
    }
}

/// The regular expression, or the message of the error the engine gives for it.
fn compiled(source: &str, flags: &str) -> Result<JsRegExp, String> {
    let known = flags.chars().all(|flag| FLAG_ORDER.contains(flag));
    let repeated = flags.chars().enumerate().any(|(at, flag)| flags.chars().skip(at + 1).any(|other| other == flag));
    if !known || repeated || (flags.contains('u') && flags.contains('v')) {
        return Err(format!("Invalid flags supplied to RegExp constructor '{flags}'"));
    }
    let ordered: String = FLAG_ORDER.chars().filter(|flag| flags.contains(*flag)).collect();
    let expression = JsRegExp { source: source.to_owned(), flags: ordered };
    expression.compiled().map(|_| expression)
}

fn regex_wanted(typed: &str, match_case: bool) -> Wanted {
    let literal = regex_literal().and_then(|pattern| pattern.find(typed));
    let source = literal.as_ref().map_or(typed, |found| group_text(typed, found, 1));
    let typed_flags: String = literal
        .as_ref()
        .map_or("", |found| group_text(typed, found, 2))
        .chars()
        .filter(|flag| !matches!(flag, 'g' | 'y'))
        .collect();
    let flags = if match_case || typed_flags.contains('i') { typed_flags.clone() } else { format!("{typed_flags}i") };
    let pattern = match compiled(source, &flags) {
        Ok(pattern) => pattern,
        Err(message) => {
            // The message names the flags the user typed, not the `i` Datardo adds: */([/: Unterminated character
            // class*.
            let own = compiled(source, &typed_flags);
            return Wanted::Error { message: own.err().unwrap_or(message) };
        }
    };
    let any_case = if flags.contains('i') { Ok(pattern.clone()) } else { compiled(source, &format!("{flags}i")) };
    match any_case {
        Ok(any_case) => Wanted::Wanted { mode: SearchMode::Regex, pattern, any_case, whole: None },
        Err(message) => Wanted::Error { message },
    }
}

/// Feature: search.text — what the typed text looks for, in a mode, with or without **Match case**.
#[must_use]
pub fn wanted(typed: &str, mode: SearchMode, match_case: bool) -> Wanted {
    let trimmed = js_trim(typed);
    if trimmed.is_empty() {
        return Wanted::Error { message: BLANK.to_owned() };
    }
    if mode == SearchMode::Regex {
        return regex_wanted(trimmed, match_case);
    }
    let literal = unwrapped(trimmed);
    if literal.is_empty() {
        return Wanted::Error { message: BLANK.to_owned() };
    }
    let source = escaped(literal);
    Wanted::Wanted {
        mode,
        pattern: JsRegExp { source: source.clone(), flags: if match_case { "u" } else { "iu" }.to_owned() },
        any_case: JsRegExp { source, flags: "iu".to_owned() },
        whole: Some(literal.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::panic, reason = "a test fails on a refusal")]
    fn looking(typed: &str, mode: SearchMode, match_case: bool) -> (JsRegExp, JsRegExp, Option<String>) {
        match wanted(typed, mode, match_case) {
            Wanted::Wanted { pattern, any_case, whole, .. } => (pattern, any_case, whole),
            Wanted::Error { message } => panic!("Expected a pattern, got {message}"),
        }
    }

    /// Whether the text is found in the field `value` of a document.
    fn finds(typed: &str, value: &str, mode: SearchMode, match_case: bool) -> bool {
        let document = serde_json::json!({ "_id": 1, "value": value });
        let Some(document) = document.as_object() else { return false };
        super::super::match_::matches(document, &wanted(typed, mode, match_case), false)
            .is_some_and(|found| found.matches.iter().any(|each| each.path == "value"))
    }

    fn whole(typed: &str) -> Option<String> {
        looking(typed, SearchMode::Contains, false).2
    }

    mod search_text {
        use super::*;

        #[test]
        fn trims_the_text() {
            assert_eq!(whole("  rossi  ").as_deref(), Some("rossi"));
        }

        #[test]
        fn gives_what_is_between_quotes_and_inside_the_mongosh_helpers() {
            assert_eq!(whole("\"mario rossi\"").as_deref(), Some("mario rossi"));
            assert_eq!(whole("ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\")").as_deref(), Some("65f1c0a2b3d4e5f6a7b8c9d0"));
            assert_eq!(whole("new ObjectId('65f1c0a2b3d4e5f6a7b8c9d0')").as_deref(), Some("65f1c0a2b3d4e5f6a7b8c9d0"));
            assert_eq!(whole("ISODate(\"2024-03-15\")").as_deref(), Some("2024-03-15"));
            assert_eq!(whole("NumberLong(42)").as_deref(), Some("42"));
        }

        #[test]
        fn reads_the_name_of_a_helper_in_any_case_and_drops_the_spaces_inside_the_parentheses() {
            assert_eq!(whole("objectid( \"65f1c0a2b3d4e5f6a7b8c9d0\" )").as_deref(), Some("65f1c0a2b3d4e5f6a7b8c9d0"));
        }

        #[test]
        fn says_type_something_to_search_for_empty_quotes_and_for_spaces_alone_in_both_modes() {
            let blank = Wanted::Error { message: "Type something to search.".to_owned() };
            assert_eq!(wanted("\"\"", SearchMode::Contains, false), blank);
            assert_eq!(wanted("   ", SearchMode::Contains, false), blank);
            assert_eq!(wanted("   ", SearchMode::Regex, false), blank);
        }

        #[test]
        fn writes_the_regular_expressions_of_regex_mode_as_the_card_shows_them() {
            let shown = |typed: &str, match_case: bool| looking(typed, SearchMode::Regex, match_case).0.literal();
            assert_eq!(shown("^ma", false), "/^ma/i");
            assert_eq!(shown("^ma", true), "/^ma/");
            assert_eq!(shown("/^Ma/", false), "/^Ma/i");
            assert_eq!(shown("/^ma/gs", true), "/^ma/s");
            assert_eq!(shown("ObjectId(\"65f1\")", false), "/ObjectId(\"65f1\")/i");
            assert_eq!(looking("^ma", SearchMode::Regex, false).2, None);
        }

        #[test]
        fn keeps_the_i_of_abc_i_with_match_case() {
            assert_eq!(looking("/abc/i", SearchMode::Regex, true).0.flags, "i");
        }

        #[test]
        fn gives_the_engine_its_error_for_a_regular_expression_that_is_not_valid() {
            assert_eq!(
                wanted("([", SearchMode::Regex, false),
                Wanted::Error { message: "Invalid regular expression: /([/: Unterminated character class".to_owned() }
            );
        }

        #[test]
        fn gives_a_pattern_without_regard_to_case_for_object_ids_uuids_and_dates() {
            assert!(looking("ABC", SearchMode::Contains, true).1.flags.contains('i'));
            assert!(looking("^ab", SearchMode::Regex, true).1.flags.contains('i'));
        }

        #[test]
        fn finds_mario_anywhere_in_any_case() {
            assert!(finds("mario", "Mario Rossi", SearchMode::Contains, false));
        }

        #[test]
        fn finds_mario_in_that_case_only_with_match_case() {
            assert!(!finds("Mario", "mario rossi", SearchMode::Contains, true));
            assert!(finds("Mario", "Mario rossi", SearchMode::Contains, true));
        }

        #[test]
        fn finds_a_b_literally() {
            assert!(!finds("a.b", "axb", SearchMode::Contains, false));
            assert!(finds("a.b", "xa.by", SearchMode::Contains, false));
        }

        #[test]
        fn finds_the_string_1_1_2_and_not_11_with_1_1_in_contains_mode() {
            assert!(finds("1+1", "1+1=2", SearchMode::Contains, false));
            assert!(!finds("1+1", "11", SearchMode::Contains, false));
        }
    }
}
