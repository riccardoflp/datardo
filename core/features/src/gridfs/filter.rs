//! Ported from `src/features/gridfs/filter.ts`
//! Feature: gridfs.filter
//!
//! What the text of the filter of a bucket's page means, on the text without the spaces around it: empty is `{}`;
//! starting with `{` it is a MongoDB filter on the files documents in mongosh syntax (`query.parse`), and a text that
//! cannot be read is an error that starts with `Filter:`; anything else finds the files whose name contains it,
//! whatever the case, the text being taken as it is and not as a regular expression. Ported from Mongoster's
//! `filesFilter`.

use super::text::filter_error;
use crate::query::parse::{id_of_time, parsed_value};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::json;

/// The filter of a text, or the message that takes the place of the table: `{ ok: true, filter }` or
/// `{ ok: false, message }`.
#[derive(Clone, PartialEq, Debug)]
pub enum FilesFilter {
    /// The filter.
    Filter(Json),
    /// The message, `Filter: …`.
    Problem(String),
}

impl Serialize for FilesFilter {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        match self {
            Self::Filter(filter) => {
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("filter", filter)?;
            }
            Self::Problem(message) => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("message", message)?;
            }
        }
        map.end()
    }
}

/// The text with a `\` before each of `. * + ? ^ $ { } ( ) | [ ] \`, so that a regular expression finds it as it is.
#[must_use]
pub fn escaped_for_regex(typed: &str) -> String {
    let mut escaped = String::with_capacity(typed.len());
    for character in typed.chars() {
        if matches!(character, '.' | '*' | '+' | '?' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Feature: gridfs.filter — the filter of the files a text means, read at `now` (`ISODate()` in it).
#[must_use]
pub fn files_filter(typed: &str, now: f64) -> FilesFilter {
    let trimmed = js_trim(typed);
    if trimmed.is_empty() {
        return FilesFilter::Filter(json!({}));
    }
    if trimmed.starts_with('{') {
        return match parsed_value(trimmed, now, &|| id_of_time(now)) {
            Ok(value) => FilesFilter::Filter(value),
            Err(error) => FilesFilter::Problem(filter_error(&error.message)),
        };
    }
    FilesFilter::Filter(json!({ "filename": { "$regex": escaped_for_regex(trimmed), "$options": "i" } }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;

    /// `Date.UTC(2026, 10, 18, 13, 2, 11)`.
    const NOW: f64 = 1_795_006_931_000.0;

    mod gridfs_filter {
        use super::*;

        fn reads(typed: &str, filter: &Json) {
            assert_eq!(to_json(&files_filter(typed, NOW)), json!({ "ok": true, "filter": filter }), "{typed}");
        }

        #[test]
        fn reads_s_as_its_filter() {
            reads("", &json!({}));
            reads("logo", &json!({ "filename": { "$regex": "logo", "$options": "i" } }));
            reads("logo.png", &json!({ "filename": { "$regex": "logo\\.png", "$options": "i" } }));
            reads("a+b (1)", &json!({ "filename": { "$regex": "a\\+b \\(1\\)", "$options": "i" } }));
            reads("{ \"metadata.contentType\": \"image/png\" }", &json!({ "metadata.contentType": "image/png" }));
            reads("{ length: { $gt: 1048576 } }", &json!({ "length": { "$gt": { "$numberInt": "1048576" } } }));
            reads(
                "{ uploadDate: { $gte: ISODate(\"2026-11-01\") } }",
                &json!({ "uploadDate": { "$gte": { "$date": { "$numberLong": "1793491200000" } } } }),
            );
        }

        #[test]
        fn gives_filter_and_the_error_of_the_parser_for_a_text_that_cannot_be_read() {
            let FilesFilter::Problem(message) = files_filter("{ length: ", NOW) else {
                panic!("not a problem");
            };
            assert!(message.starts_with("Filter: ") && message.chars().count() > "Filter: ".len());
        }

        #[test]
        fn finds_logo_png_and_logo_old_png_with_logo_and_not_logoxpng_with_logo_png() {
            let regex = |typed: &str| {
                let FilesFilter::Filter(filter) = files_filter(typed, NOW) else {
                    panic!("not a filter");
                };
                let source = filter["filename"]["$regex"].as_str().unwrap_or_default().to_owned();
                regress::Regex::with_flags(&source, "i").unwrap()
            };
            let logo = regex("LOGO");
            let found: Vec<&str> = ["logo.png", "Logo-old.png", "other.png"]
                .into_iter()
                .filter(|name| logo.find(name).is_some())
                .collect();
            assert_eq!(found, vec!["logo.png", "Logo-old.png"]);
            assert!(regex("logo.png").find("logoXpng").is_none());
        }
    }
}
