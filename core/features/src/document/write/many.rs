//! Ported from `src/features/document/write/many.ts`
//! What **Update many** and **Delete many** share, and the selected rows with them: the filter of the query bar read
//! as written, its count (`query.count`), the line the form and the confirmation show for it, and whether it is empty
//! (D39: `{}` once parsed, blank text included).

use super::super::text;
use super::super::types::DocumentPlace;
use super::values::{document_value, number_of};
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use datardo_shared::feature::{Answers, Outcome, need_read};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::text_units::{is_js_space, js_trim};
use serde_json::json;

/// The longest title of an operation in the undo history, in characters (the cards' 300).
pub const LONGEST_TITLE: usize = 300;

/// A filter read from the query bar: the text as written, its value, and whether it is empty.
#[derive(Clone, PartialEq, Debug)]
pub struct WrittenFilter {
    /// The text as written.
    pub written: String,
    /// Its value.
    pub value: JsonObject,
    /// Whether it is empty.
    pub empty: bool,
}

/// The filter of a text, blank text being the empty filter; the reader's message when it is not a document.
///
/// # Errors
/// The reader's message, or *A document must be an object { … }*.
pub fn filter_of_text(source: &str, makers: &mut Makers<'_>) -> Result<WrittenFilter, String> {
    if js_trim(source).is_empty() {
        return Ok(WrittenFilter { written: source.to_owned(), value: JsonObject::new(), empty: true });
    }
    let value = value_of(source, makers).map_err(|error| error.message)?;
    let Some(value) = document_value(&value) else {
        return Err(text::refusals::NOT_A_DOCUMENT.to_owned());
    };
    Ok(WrittenFilter { written: source.to_owned(), value: value.clone(), empty: value.is_empty() })
}

/// The line of the filter in the form and the confirmation: as written, or the line that says there is none.
#[must_use]
pub fn filter_line(filter: &WrittenFilter) -> String {
    if filter.empty { text::many::NO_FILTER.to_owned() } else { js_trim(&filter.written).to_owned() }
}

/// A text on one line, its runs of spaces and line breaks made one space: as the undo history shows a filter.
#[must_use]
pub fn one_line(source: &str) -> String {
    let mut line = String::with_capacity(source.len());
    let mut in_space = false;
    for character in source.chars() {
        if is_js_space(character) {
            if !in_space {
                line.push(' ');
            }
            in_space = true;
        } else {
            line.push(character);
            in_space = false;
        }
    }
    js_trim(&line).to_owned()
}

/// A title cut at 300 characters, with `…` when it was longer.
#[must_use]
pub fn cut_title(title: &str) -> String {
    if title.chars().count() <= LONGEST_TITLE {
        return title.to_owned();
    }
    let mut cut: String = title.chars().take(LONGEST_TITLE - 1).collect();
    cut.push('…');
    cut
}

/// The read of how many documents match a filter, exactly (`query.count`), under the key `count`.
#[must_use]
pub fn count_need(place: &DocumentPlace, filter: &WrittenFilter, now: f64) -> Outcome {
    let args = json!({
        "connection": place.connection,
        "database": place.database,
        "collection": place.collection,
        "filter": filter.written,
        "at": js_number(now),
        "kind": if place.view { "view" } else { "collection" },
        "exact": true,
    });
    need_read("count", "query.count", args)
}

/// The count `query.count` answered, a number or `{ count }`; `None` while it was not read.
#[must_use]
pub fn count_of(answers: &Answers) -> Option<f64> {
    match answers.get("count") {
        Some(Json::Number(count)) => count.as_f64(),
        Some(Json::Object(count)) => number_of(count.get("count")),
        _ => None,
    }
}
