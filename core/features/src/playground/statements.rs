//! Ported from `src/features/playground/statements.ts`
//! Feature: playground.statements — where the statements of a script start and end: what each **Run** button runs,
//! and on which database.
//!
//! Finding the statements needs a parser of JavaScript, which the core does not have (D78, Q150): the script is parsed
//! in the playground's process, by the same code of `src/shared/playground` the TypeScript used, and the core is given
//! the statements as data (the read `playground.run:statements` of [`super::run`]). What needs no parser is here: the
//! lines of a text, the statement at a line or at the caret among the statements found, and the database of the last
//! `use("…")` before a part (ported from `src/shared/playground/statements.ts`, itself from Mongoster's
//! `src/playground/context.ts`). Offsets are in UTF-16 code units, as the editor and the parser count them.

use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};

/// A statement of the script, or several that start on the same line: one **Run** button.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    /// Its first line, from 1: the line of its **Run** button.
    pub first_line: u64,
    /// Its last line.
    pub last_line: u64,
    /// Where it starts in the text, as an offset: **Run** runs the text between `start` and `end`.
    pub start: u64,
    /// Where it ends.
    pub end: u64,
}

/// The offset at which each line starts, the first line's at 0.
#[must_use]
pub fn line_starts(source: &str) -> Vec<u64> {
    let mut starts = vec![0];
    for (index, unit) in source.encode_utf16().enumerate() {
        if unit == u16::from(b'\n') {
            starts.push(index as u64 + 1);
        }
    }
    starts
}

/// The line, from 1, of an offset of the text whose lines start at `starts`.
#[must_use]
pub fn line_of(starts: &[u64], offset: f64) -> u64 {
    let mut low = 0;
    let mut high = starts.len().saturating_sub(1);
    while low < high {
        let middle = (low + high).div_ceil(2);
        #[allow(clippy::cast_precision_loss)]
        let start = starts.get(middle).copied().unwrap_or(0) as f64;
        if start <= offset {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low as u64 + 1
}

/// The text between two offsets in UTF-16 code units, as JavaScript's `slice(from, to)` gives it (an offset is clamped
/// to the text; a negative one counts from its end). A character split by an offset becomes U+FFFD.
#[must_use]
pub fn js_slice_range(source: &str, from: f64, to: f64) -> String {
    let units: Vec<u16> = source.encode_utf16().collect();
    let length = units.len();
    let clamp = |offset: f64| -> usize {
        let whole = if offset.is_nan() { 0.0 } else { offset.trunc() };
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = if whole < 0.0 { (length as f64 + whole).max(0.0) } else { whole.min(length as f64) };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let at = at as usize;
        at
    };
    let (from, to) = (clamp(from), clamp(to));
    units.get(from..to.max(from)).map(String::from_utf16_lossy).unwrap_or_default()
}

/// The statement at the caret's line: the one whose lines hold it, else the first that starts after it, else the last.
#[must_use]
pub fn statement_at_line(statements: &[Statement], line: u64) -> Option<&Statement> {
    statements
        .iter()
        .find(|each| each.first_line <= line && line <= each.last_line)
        .or_else(|| statements.iter().find(|each| each.first_line > line))
        .or_else(|| statements.last())
}

/// The database of the last `use("…")` before `offset`, with a name in quotes, at the start of the text or after a
/// space or a `;`: what `/(?:^|[;\s])use\(\s*(["'`])([^"'`\n]+)\1\s*\)/gu` finds; `None` when there is none.
#[must_use]
pub fn database_at(source: &str, offset: f64) -> Option<String> {
    let before: Vec<char> = js_slice_range(source, 0.0, offset).chars().collect();
    let mut database = None;
    let mut at = 0;
    while at < before.len() {
        // `^` is tried first, then `[;\s]`; a match goes on after its end.
        let found = if at == 0 { use_call(&before, 0) } else { None }.or_else(|| {
            before.get(at).filter(|each| **each == ';' || is_js_space(**each)).and_then(|_| use_call(&before, at + 1))
        });
        match found {
            Some((name, end)) => {
                database = Some(name);
                at = end.max(at + 1);
            }
            None => at += 1,
        }
    }
    database
}

/// The name and the end of `use(\s*(["'`])([^"'`\n]+)\1\s*\)` at `at`.
fn use_call(text: &[char], at: usize) -> Option<(String, usize)> {
    let word = ['u', 's', 'e', '('];
    if text.get(at..at + word.len())? != word {
        return None;
    }
    let mut index = at + word.len();
    while text.get(index).is_some_and(|each| is_js_space(*each)) {
        index += 1;
    }
    let quote = *text.get(index).filter(|each| matches!(**each, '"' | '\'' | '`'))?;
    index += 1;
    let name_start = index;
    while text.get(index).is_some_and(|each| !matches!(*each, '"' | '\'' | '`' | '\n')) {
        index += 1;
    }
    if index == name_start || *text.get(index)? != quote {
        return None;
    }
    let name: String = text.get(name_start..index)?.iter().collect();
    index += 1;
    while text.get(index).is_some_and(|each| is_js_space(*each)) {
        index += 1;
    }
    (*text.get(index)? == ')').then_some((name, index + 1))
}

/// The database a part of the script that starts at `offset` runs on: the last `use("…")` before it, else `fallback`.
#[must_use]
pub fn database_of_part(source: &str, offset: f64, fallback: &str) -> String {
    database_at(source, offset).unwrap_or_else(|| fallback.to_owned())
}

/// The text a statement's **Run** button runs: from its start to its end, alone.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn statement_text(source: &str, statement: &Statement) -> String {
    js_slice_range(source, statement.start as f64, statement.end as f64)
}

/// The statement whose **Run** button is on `line`, when one is, among the statements of the script.
#[must_use]
pub fn statement_on_line(statements: &[Statement], line: u64) -> Option<&Statement> {
    statements.iter().find(|each| each.first_line == line)
}

/// The statement at the caret, for **Run statement** (`Ctrl+Shift+Enter`), among the statements of the script.
#[must_use]
pub fn statement_at_caret(statements: &[Statement], caret_line: u64) -> Option<&Statement> {
    statement_at_line(statements, caret_line)
}

#[cfg(test)]
mod tests {
    mod playground_statements {
        use super::super::*;

        const EXAMPLE: &str = "use(\"shop\");                                    // line 1\n\n// paid orders\nconst paid = db.orders                          // line 4\n  .find({ status: \"paid\" })\n  .toArray();                                   // line 6\nprint(paid.length); db.orders.countDocuments(); // line 7\nfunction total(o) { return o.total }            // line 8\ndb.orders.find({}).limit(20)                    // line 9";

        /// The statements of the example, as the parser of the playground's process finds them.
        const STATEMENTS: [Statement; 4] = [
            Statement { first_line: 1, last_line: 1, start: 0, end: 12 },
            Statement { first_line: 4, last_line: 6, start: 74, end: 173 },
            Statement { first_line: 7, last_line: 7, start: 218, end: 265 },
            Statement { first_line: 9, last_line: 9, start: 334, end: 362 },
        ];

        #[allow(clippy::cast_precision_loss)]
        fn line_start(source: &str, line: usize) -> f64 {
            let before: Vec<&str> = source.split('\n').take(line - 1).collect();
            (before.join("\n").encode_utf16().count() + usize::from(line > 1)) as f64
        }

        #[allow(clippy::cast_precision_loss)]
        fn index_of(source: &str, part: &str) -> f64 {
            source.find(part).map_or(-1.0, |at| source.get(..at).unwrap_or("").encode_utf16().count() as f64)
        }

        #[test]
        fn runs_the_two_statements_of_line_7_as_one_on_shop() {
            let item = statement_on_line(&STATEMENTS, 7);
            assert!(item.is_some());
            let Some(item) = item else { return };
            assert_eq!(statement_text(EXAMPLE, item), "print(paid.length); db.orders.countDocuments();");
            #[allow(clippy::cast_precision_loss)]
            let start = item.start as f64;
            assert_eq!(database_of_part(EXAMPLE, start, "test"), "shop");
            assert_eq!(statement_on_line(&STATEMENTS, 8), None);
        }

        #[test]
        fn finds_the_database_of_the_last_use_before_an_offset() {
            assert_eq!(database_at(EXAMPLE, line_start(EXAMPLE, 4)).as_deref(), Some("shop"));
            assert_eq!(database_at(EXAMPLE, line_start(EXAMPLE, 1)), None);
        }

        #[test]
        fn finds_the_statement_at_the_caret() {
            let first = |line| statement_at_caret(&STATEMENTS, line).map(|each| each.first_line);
            assert_eq!(first(3), Some(4));
            assert_eq!(first(5), Some(4));
            assert_eq!(first(8), Some(9));
            assert_eq!(first(20), Some(9));
        }

        #[test]
        fn runs_a_statement_after_use_a_use_b_on_b() {
            let source = "use(\"a\"); use('b')\ndb.orders.find()";
            assert_eq!(database_of_part(source, index_of(source, "db."), "test"), "b");
        }

        #[test]
        fn does_not_see_use_name_with_a_variable() {
            let source = "const name = \"shop\"; use(name)\ndb.orders.find()";
            assert_eq!(database_of_part(source, index_of(source, "db."), "test"), "test");
        }

        #[test]
        fn counts_lines_and_offsets_in_utf_16_code_units() {
            let source = "use(\"😀\")\nx";
            assert_eq!(line_starts(source), vec![0, 10]);
            assert_eq!(line_of(&line_starts(source), 10.0), 2);
            assert_eq!(js_slice_range(source, 4.0, 8.0), "\"😀\"");
            assert_eq!(database_at(source, 10.0).as_deref(), Some("😀"));
        }
    }
}
