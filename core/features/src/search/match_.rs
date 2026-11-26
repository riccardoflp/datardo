//! Ported from `src/features/search/match.ts`
//! Feature: search.match
//!
//! The values of one document in which the text is found (and, with **Field names**, the field names), each with the
//! text around it, as the page lists them. Every field is visited in the order of the document, to any depth: the
//! fields of sub-documents with their dotted path, the elements of arrays with their index. Ported from Mongoster's
//! `src/search.ts › matchDocument`, `leafOf`, `sameNumber`, `hit`.
//!
//! The regular expressions are JavaScript's, compiled with `regress`; the places of a match are counted in UTF-16
//! code units, as JavaScript counts them, so that the 40 characters around it are those the TypeScript showed.

use super::model::leaf::{Leaf, SHORTEST_ID_PART, leaf_of};
use super::text::Wanted;
use super::types::{MatchKind, SearchMatch, SearchResult};
use crate::query::format::{Layout, formatted_value};
use crate::query::mongosh::ejson::{JsonObject, js_entries, js_string_to_number, json_object, wrapper_type};
use datardo_shared::json::Json;
use regress::Regex;

/// The matches of a document that are kept; the others are counted (rule 6).
pub const KEPT_MATCHES: usize = 5;

/// The characters shown before and after a match (rule 5).
pub const AROUND_MATCH: usize = 40;

/// The longest matched text shown before it is cut with `…` (rule 5).
pub const LONGEST_MATCH: usize = 120;

/// What a [`Wanted`] looks for, its regular expressions compiled once for every document of a search.
#[derive(Clone, Debug)]
pub struct Looking {
    pattern: Regex,
    any_case: Regex,
    whole: Option<String>,
}

impl Looking {
    /// What the text looks for; `None` when it is an error, which finds nothing.
    #[must_use]
    pub fn of(wanted: &Wanted) -> Option<Self> {
        match wanted {
            Wanted::Wanted { pattern, any_case, whole, .. } => Some(Self {
                pattern: pattern.compiled().ok()?,
                any_case: any_case.compiled().ok()?,
                whole: whole.clone(),
            }),
            Wanted::Error { .. } => None,
        }
    }
}

/// The matches found so far: the first 5 kept, all counted.
struct Found {
    kept: Vec<SearchMatch>,
    count: usize,
}

/// New lines and tabs as one space, so that a match is shown on one line.
fn one_line(value: &str) -> String {
    let mut written = String::with_capacity(value.len());
    let mut in_run = false;
    for character in value.chars() {
        if matches!(character, '\r' | '\n' | '\t') {
            if !in_run {
                written.push(' ');
            }
            in_run = true;
        } else {
            written.push(character);
            in_run = false;
        }
    }
    written
}

/// The code units from `from` to `to`, as `slice` cuts them.
fn units_text(units: &[u16], from: usize, to: usize) -> String {
    let to = to.min(units.len());
    String::from_utf16_lossy(units.get(from.min(to)..to).unwrap_or_default())
}

/// A match in a value, `where_` its start and end in code units.
fn match_of(path: &str, kind: MatchKind, value: &str, where_: (usize, usize)) -> SearchMatch {
    let units: Vec<u16> = value.encode_utf16().collect();
    let (start, end) = where_;
    let from = start.saturating_sub(AROUND_MATCH);
    let to = units.len().min(end + AROUND_MATCH);
    let matched = units.get(start.min(end)..end.min(units.len())).unwrap_or_default();
    let shown = if matched.len() > LONGEST_MATCH {
        format!("{}…", units_text(matched, 0, LONGEST_MATCH))
    } else {
        String::from_utf16_lossy(matched)
    };
    SearchMatch {
        path: path.to_owned(),
        kind,
        before: format!("{}{}", if from > 0 { "…" } else { "" }, one_line(&units_text(&units, from, start))),
        r#match: one_line(&shown),
        after: format!("{}{}", one_line(&units_text(&units, end, to)), if to < units.len() { "…" } else { "" }),
    }
}

/// The code units of a text before a byte of it.
fn units_before(value: &str, byte: usize) -> usize {
    value.get(..byte).map_or(0, |before| before.encode_utf16().count())
}

/// Where a regular expression first matches a value, in code units.
fn found(pattern: &Regex, value: &str) -> Option<(usize, usize)> {
    let range = pattern.find(value)?.range();
    Some((units_before(value, range.start), units_before(value, range.end)))
}

/// Rule 3: the same text, or two finite numbers of the same value: `42` is `NumberLong(42)` and `42.0`.
fn is_same_value(value: &str, whole: &str) -> bool {
    if value == whole {
        return true;
    }
    let left = js_string_to_number(value);
    let right = js_string_to_number(whole);
    !datardo_shared::text_units::js_trim(whole).is_empty() && left.is_finite() && right.is_finite() && left == right
}

/// Where the text is found in a value, as its type says (the table of the card, rules 3 and 4).
fn found_in_leaf(value: &Leaf, looking: &Looking) -> Option<(usize, usize)> {
    if value.whole
        && let Some(whole) = &looking.whole
    {
        return is_same_value(&value.text, whole).then(|| (0, value.text.encode_utf16().count()));
    }
    let too_short = looking
        .whole
        .as_ref()
        .is_some_and(|whole| whole.encode_utf16().count() < SHORTEST_ID_PART && whole.to_lowercase() != value.text);
    if value.id_like && too_short {
        return None;
    }
    found(if value.any_case { &looking.any_case } else { &looking.pattern }, &value.text)
}

fn add(into: &mut Found, r#match: impl FnOnce() -> SearchMatch) {
    into.count += 1;
    if into.kept.len() < KEPT_MATCHES {
        into.kept.push(r#match());
    }
}

fn subdocument(value: &Json) -> Option<&JsonObject> {
    json_object(Some(value)).filter(|object| wrapper_type(object).is_none())
}

fn joined(path: &str, name: &str) -> String {
    if path.is_empty() { name.to_owned() } else { format!("{path}.{name}") }
}

struct Walk<'a> {
    looking: &'a Looking,
    field_names: bool,
    into: Found,
}

fn visit_fields(document: &JsonObject, path: &str, walk: &mut Walk<'_>) {
    for (name, item) in js_entries(document) {
        let at = joined(path, name);
        let in_name = if walk.field_names { found(&walk.looking.pattern, name) } else { None };
        if let Some(in_name) = in_name {
            add(&mut walk.into, || match_of(&at, MatchKind::FieldName, name, in_name));
        }
        visit(item, &at, walk);
    }
}

fn visit(value: &Json, path: &str, walk: &mut Walk<'_>) {
    if let Json::Array(items) = value {
        for (index, item) in items.iter().enumerate() {
            visit(item, &joined(path, &index.to_string()), walk);
        }
        return;
    }
    if let Some(fields) = subdocument(value) {
        visit_fields(fields, path, walk);
        return;
    }
    if let Some(leaf) = leaf_of(value)
        && let Some(where_) = found_in_leaf(&leaf, walk.looking)
    {
        add(&mut walk.into, || match_of(path, leaf.kind, &leaf.text, where_));
    }
}

/// Feature: search.match — the matches of a document, with its `_id`, for what is already compiled; `None` when it
/// has none.
#[must_use]
pub fn matches_looking(document: &JsonObject, looking: &Looking, field_names: bool) -> Option<SearchResult> {
    let mut walk = Walk { looking, field_names, into: Found { kept: Vec::new(), count: 0 } };
    visit_fields(document, "", &mut walk);
    let Found { kept, count } = walk.into;
    if count == 0 {
        return None;
    }
    let id = document.get("_id").cloned().unwrap_or(Json::Null);
    #[allow(clippy::cast_precision_loss, reason = "a count of matches is far below 2^53")]
    let more = (count - kept.len()) as f64;
    Some(SearchResult { id_text: formatted_value(&id, Layout::OneLine, None), id, matches: kept, more })
}

/// Feature: search.match — the matches of a document, with its `_id`; `None` when it has none. A `wanted` that is an
/// error finds nothing.
#[must_use]
pub fn matches(document: &JsonObject, wanted: &Wanted, field_names: bool) -> Option<SearchResult> {
    matches_looking(document, &Looking::of(wanted)?, field_names)
}

#[cfg(test)]
#[allow(clippy::panic, reason = "a test fails on a document it cannot read")]
mod tests {
    use super::super::testing::{date, decimal, document, int, long, object_id, recorded, uuid};
    use super::super::text::wanted;
    use super::super::types::SearchMode;
    use super::*;
    use datardo_shared::json::to_json;
    use serde_json::json;

    #[derive(Default)]
    struct Search {
        mode: Option<SearchMode>,
        match_case: bool,
        field_names: bool,
    }

    fn found_with(fields: Json, typed: &str, search: &Search) -> Option<SearchResult> {
        matches(
            &document(fields),
            &wanted(typed, search.mode.unwrap_or(SearchMode::Contains), search.match_case),
            search.field_names,
        )
    }

    fn found(fields: Json, typed: &str) -> Option<SearchResult> {
        found_with(fields, typed, &Search::default())
    }

    /// Each match as `path kind: before[match]after`.
    fn shown_with(fields: Json, typed: &str, search: &Search) -> Vec<String> {
        found_with(fields, typed, search)
            .map(|result| result.matches)
            .unwrap_or_default()
            .iter()
            .map(|each| {
                let kind = to_json(&each.kind);
                format!(
                    "{} {}: {}[{}]{}",
                    each.path,
                    kind.as_str().unwrap_or(""),
                    each.before,
                    each.r#match,
                    each.after
                )
            })
            .collect()
    }

    fn shown(fields: Json, typed: &str) -> Vec<String> {
        shown_with(fields, typed, &Search::default())
    }

    fn regex() -> Search {
        Search { mode: Some(SearchMode::Regex), ..Search::default() }
    }

    fn customer() -> Json {
        object_id("65f1c0a2b3d4e5f6a7b8c9d0")
    }

    fn first_word(lines: &[String]) -> Vec<String> {
        lines.iter().map(|line| line.split(' ').next().unwrap_or("").to_owned()).collect()
    }

    mod search_match {
        use super::*;

        #[test]
        fn finds_rossi_in_a_name() {
            assert_eq!(shown(json!({ "_id": int(1), "name": "Mario Rossi" }), "rossi"), ["name string: Mario [Rossi]"]);
        }

        #[test]
        fn finds_b_02_in_the_elements_of_an_array_with_their_index_in_the_path() {
            let fields = json!({ "_id": int(1), "items": [{ "sku": "A-17" }, { "sku": "B-02" }] });
            assert_eq!(shown(fields, "b-02"), ["items.1.sku string: [B-02]"]);
        }

        #[test]
        fn finds_42_in_a_long_and_not_in_420() {
            assert_eq!(
                shown(json!({ "_id": int(1), "qty": long("42"), "total": int(420) }), "42"),
                ["qty number: [42]"]
            );
        }

        #[test]
        fn finds_42_in_a_decimal128_of_42_0() {
            assert_eq!(shown(json!({ "_id": int(1), "price": decimal("42.0") }), "42"), ["price number: [42.0]"]);
        }

        #[test]
        fn finds_42_inside_the_string_a42() {
            assert_eq!(shown(json!({ "_id": int(1), "code": "A42" }), "42"), ["code string: A[42]"]);
        }

        #[test]
        fn finds_true_as_a_boolean_and_inside_a_string() {
            assert_eq!(
                shown(json!({ "_id": int(1), "active": true, "note": "true story" }), "true"),
                ["active boolean: [true]", "note string: [true] story"]
            );
        }

        #[test]
        fn finds_a_date_by_its_iso_text() {
            assert_eq!(
                shown(json!({ "_id": int(1), "at": date("2024-03-15T10:30:00Z") }), "2024-03-15"),
                ["at date: [2024-03-15]T10:30:00.000Z"]
            );
        }

        #[test]
        fn finds_an_object_id_in_upper_case_as_the_id() {
            assert_eq!(
                shown(json!({ "_id": customer() }), "65F1C0A2B3D4E5F6A7B8C9D0"),
                ["_id objectId: [65f1c0a2b3d4e5f6a7b8c9d0]"]
            );
        }

        #[test]
        fn finds_part_of_an_object_id_of_6_characters_or_more_and_not_of_5() {
            assert_eq!(
                shown(json!({ "_id": int(2), "customerId": customer() }), "b3d4e5"),
                ["customerId objectId: 65f1c0a2[b3d4e5]f6a7b8c9d0"]
            );
            assert_eq!(found(json!({ "_id": int(2), "customerId": customer() }), "65f1c"), None);
        }

        #[test]
        fn matches_the_text_of_a_number_with_12_in_regex_mode() {
            assert_eq!(
                shown_with(json!({ "_id": int(3), "total": int(1250) }), "^12", &regex()),
                ["total number: [12]50"]
            );
        }

        #[test]
        fn finds_stat_in_a_field_name_with_field_names() {
            let search = Search { field_names: true, ..Search::default() };
            assert_eq!(
                shown_with(json!({ "_id": int(4), "status": "paid" }), "stat", &search),
                ["status field-name: [stat]us"]
            );
        }

        #[test]
        fn never_finds_null() {
            assert_eq!(found(json!({ "_id": int(5), "deletedAt": null }), "null"), None);
        }

        #[test]
        fn finds_the_object_id_of_a_customer_as_its_id_and_in_the_fields_and_arrays_of_other_documents() {
            let typed = "ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\")";
            assert_eq!(shown(json!({ "_id": customer() }), typed), ["_id objectId: [65f1c0a2b3d4e5f6a7b8c9d0]"]);
            assert_eq!(first_word(&shown(json!({ "_id": int(7), "customerId": customer() }), typed)), ["customerId"]);
            assert_eq!(first_word(&shown(json!({ "_id": int(8), "owners": [customer()] }), typed)), ["owners.0"]);
        }

        #[test]
        fn finds_a_uuid_by_5d4a_4e7b_and_by_3f2b8c1e_and_not_by_5d4a() {
            let fields = json!({ "_id": int(1), "token": uuid("3f2b8c1e-5d4a-4e7b-9c6f-1a2b3c4d5e6f") });
            assert_eq!(shown(fields.clone(), "5d4a-4e7b"), ["token uuid: 3f2b8c1e-[5d4a-4e7b]-9c6f-1a2b3c4d5e6f"]);
            assert_eq!(
                found(fields.clone(), "3F2B8C1E").and_then(|result| result.matches.first().map(|each| each.kind)),
                Some(MatchKind::Uuid)
            );
            assert_eq!(found(fields, "5d4a"), None);
        }

        #[test]
        fn shows_40_characters_on_each_side_of_a_match_in_the_middle_of_500_with_on_both_sides() {
            let value = format!("{}mario{}", "a".repeat(240), "b".repeat(255));
            let result = found(json!({ "_id": int(1), "value": value }), "mario");
            assert_eq!(
                result.and_then(|result| result.matches.first().cloned()),
                Some(SearchMatch {
                    path: "value".to_owned(),
                    kind: MatchKind::String,
                    before: format!("…{}", "a".repeat(40)),
                    r#match: "mario".to_owned(),
                    after: format!("{}…", "b".repeat(40)),
                })
            );
        }

        #[test]
        fn cuts_a_matched_text_longer_than_120_characters() {
            let result = found_with(json!({ "_id": int(1), "value": "x".repeat(200) }), "^x+", &regex());
            assert_eq!(
                result.and_then(|result| result.matches.first().map(|each| each.r#match.clone())),
                Some(format!("{}…", "x".repeat(120)))
            );
        }

        #[test]
        fn shows_a_match_that_spans_a_new_line_on_one_line() {
            assert_eq!(
                shown_with(json!({ "_id": int(1), "value": "Mario\nRossi" }), "o\\sR", &regex()),
                ["value string: Mari[o R]ossi"]
            );
        }

        #[test]
        fn keeps_5_matches_of_a_document_with_8_and_counts_3_more() {
            let mut fields = json!({ "_id": int(1) });
            for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
                fields[name] = json!("mario");
            }
            let Some(result) = found(fields, "mario") else { panic!("no result") };
            let paths: Vec<&str> = result.matches.iter().map(|each| each.path.as_str()).collect();
            assert_eq!(paths, ["a", "b", "c", "d", "e"]);
            assert_eq!(to_json(&result)["more"], json!(3));
        }

        #[test]
        fn respects_match_case_for_strings_and_not_for_object_ids() {
            let search = Search { match_case: true, ..Search::default() };
            assert_eq!(found_with(json!({ "_id": int(1), "name": "mario" }), "Mario", &search), None);
            assert!(found_with(json!({ "_id": customer() }), "65F1C0A2B3D4E5F6A7B8C9D0", &search).is_some());
        }

        #[test]
        fn finds_100_with_1e2_and_not_the_number_1_with_true() {
            assert_eq!(shown(json!({ "_id": int(1), "total": int(100) }), "1e2"), ["total number: [100]"]);
            assert_eq!(found(json!({ "_id": int(2), "flag": int(1) }), "true"), None);
        }

        #[test]
        fn writes_the_id_in_mongosh_syntax() {
            let id_text = |fields: Json| found(fields, "mario").map(|result| result.id_text);
            assert_eq!(
                id_text(json!({ "_id": customer(), "name": "mario" })).as_deref(),
                Some("ObjectId(\"65f1c0a2b3d4e5f6a7b8c9d0\")")
            );
            assert_eq!(id_text(json!({ "_id": int(42), "name": "mario" })).as_deref(), Some("42"));
            assert_eq!(id_text(json!({ "_id": "A-17", "name": "mario" })).as_deref(), Some("\"A-17\""));
            assert_eq!(
                id_text(json!({ "_id": { "a": int(1), "b": int(2) }, "name": "mario" })).as_deref(),
                Some("{ a: 1, b: 2 }")
            );
        }

        #[test]
        fn matches_every_type_of_a_document_recorded_from_mongodb_8_2() {
            let replies = recorded("find-orders");
            let Some(first) = replies.first().and_then(|documents| documents.get(0)).cloned() else {
                panic!("The recorded reply has no document.");
            };
            let kinds = |typed: &str| -> Vec<String> {
                found(first.clone(), typed)
                    .map(|result| result.matches)
                    .unwrap_or_default()
                    .iter()
                    .map(|each| format!("{}:{}", each.path, to_json(&each.kind).as_str().unwrap_or("")))
                    .collect()
            };
            assert_eq!(kinds("42"), ["qty:number", "price:number", "code:code"]);
            assert_eq!(kinds("^ma"), ["pattern:regex"]);
            assert_eq!(kinds("return 42"), ["code:code"]);
            assert_eq!(kinds("3f2b8c1e"), ["token:uuid"]);
            assert_eq!(kinds("1.5"), ["ratio:number"]);
            assert_eq!(kinds("2024-03-15T10:30"), ["at:date"]);
        }
    }
}
