//! Ported from `src/features/table/format-table.ts`
//! Feature: table.format-table
//!
//! Which color each row and each cell of the page takes from the formatting rules: the first rule that gives one wins,
//! a cell's color over its row's. A condition rule gives its color to the documents its condition matches
//! (`table.match`); a field rule gives the color of the field's value (`table.format-field`).

use super::format_field::{FormatPaint, color_of_value, field_on_page};
use super::match_::{Matcher, matcher_of_filter};
use super::matching::refusal::FilterRefusal;
use super::parts::values::{MOST_ELEMENTS, value_at};
use super::rows::{Cell, CellContent};
use super::text;
use super::types::Document;
use crate::query::mongosh::ejson::{subdocument, wrapper_type};
use crate::query::parse::{id_of_time, parsed_value};
use datardo_shared::formatting_rules::{FieldTarget, FormatRule, FormatRuleId, PresetColor};
use datardo_shared::js::{js_trim, math_max, math_min, math_round};
use datardo_shared::json::{Json, serialize_js_number};
use serde::Serialize;
use std::collections::BTreeMap;

/// A scale between two presets, as it is drawn: the share of the second mixed into the first, in percent.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct DrawnToward {
    /// The second color.
    pub color: PresetColor,
    /// Its share, in percent.
    #[serde(serialize_with = "serialize_js_number")]
    pub percent: f64,
}

/// How a row or a cell is drawn: the preset's formatting token mixed into the surface of the table.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DrawnColor {
    /// The rule that gave the color, for the tooltip.
    pub rule: FormatRuleId,
    /// The color.
    pub color: PresetColor,
    /// The share of the token in the surface, in percent.
    #[serde(serialize_with = "serialize_js_number")]
    pub percent: f64,
    /// A scale between two presets: the share of the second mixed into the first, in percent, before the surface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toward: Option<DrawnToward>,
    /// A pinned value among the shades of its own color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlined: Option<bool>,
}

/// The colors of one document: of its row, of its cells by column key, and of the cells of an expanded array's
/// elements. The TypeScript's `Map`s are maps by key here; nothing reads their order.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct DocumentFormat {
    /// The color of its row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<DrawnColor>,
    /// The colors of its cells, by column key.
    pub cells: BTreeMap<String, DrawnColor>,
    /// By column key, by the element's index; `None` for an element no rule colors.
    pub elements: BTreeMap<String, Vec<Option<DrawnColor>>>,
}

/// Why a rule colors nothing.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RuleProblem {
    /// The rule.
    pub rule: FormatRuleId,
    /// Why.
    pub message: String,
}

/// The colors of a page, by document in the page's order, and the rules that cannot be used.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct TableFormat {
    /// The colors of each document.
    pub documents: Vec<DocumentFormat>,
    /// The rules that cannot be used.
    pub problems: Vec<RuleProblem>,
}

/// The shares of a color in the surface of a row or of a cell, in percent.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shares {
    /// A color with no strength.
    pub plain: f64,
    /// The faintest.
    pub faintest: f64,
    /// The strongest.
    pub strongest: f64,
}

/// The shares of a row and of a cell.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FormatShares {
    /// Of a row.
    pub row: Shares,
    /// Of a cell.
    pub cell: Shares,
}

/// The shares of a color in the surface, in percent: a row is fainter than a cell, so that a cell reads on a row.
pub const FORMAT_SHARES: FormatShares = FormatShares {
    row: Shares { plain: 12.0, faintest: 4.0, strongest: 22.0 },
    cell: Shares { plain: 28.0, faintest: 6.0, strongest: 45.0 },
};

/// The share of a paint in the surface of a row or a cell, in percent.
#[must_use]
pub fn percent_of(paint: &FormatPaint, target: FieldTarget) -> f64 {
    let Shares { plain, faintest, strongest } = match target {
        FieldTarget::Row => FORMAT_SHARES.row,
        FieldTarget::Cell => FORMAT_SHARES.cell,
    };
    match paint.strength {
        None => plain,
        Some(strength) => math_round(faintest + (strongest - faintest) * math_min(1.0, math_max(0.0, strength))),
    }
}

/// The condition of a rule made into a predicate, or why it cannot be: empty, not mongosh syntax (`query.parse`, with
/// `now` as the time of `ISODate()` and of `ObjectId()`), or refused by `table.match`.
///
/// # Errors
/// Why the condition cannot be used, with the message the user reads.
pub fn condition_of(condition: &str, now: f64) -> Result<Matcher, FilterRefusal> {
    if js_trim(condition).is_empty() {
        return Err(FilterRefusal { message: text::match_::EMPTY.to_owned() });
    }
    match parsed_value(condition, now, &|| id_of_time(now)) {
        Ok(value) => matcher_of_filter(&value),
        Err(error) => Err(FilterRefusal { message: text::match_::syntax(&error.message) }),
    }
}

/// The value at a path from a document (`valueAt` of a document): `None` when a segment is absent or a parent is not
/// a sub-document. A path of no segment, which a field never is (a split gives one at least), gives `None`.
#[must_use]
pub fn value_in<'a>(document: &'a Document, path: &[String]) -> Option<&'a Json> {
    let (first, rest) = path.split_first()?;
    if wrapper_type(document).is_some() {
        return None;
    }
    value_at(document.get(first)?, rest)
}

/// The segments of a dotted field, as `split('.')` gives them.
fn segments(field: &str) -> Vec<String> {
    field.split('.').map(str::to_owned).collect()
}

/// What a rule gives a document, or the document with an array replaced by one of its elements.
type Painter<'a> = Box<dyn Fn(&Document) -> Option<FormatPaint> + 'a>;

/// A rule that can color, with what it gives.
struct Usable<'a> {
    rule: FormatRuleId,
    paint: Painter<'a>,
}

fn painter_of<'a>(rule: &'a FormatRule, documents: &[Document], now: f64) -> Result<Painter<'a>, String> {
    match rule {
        FormatRule::Field(rule) => {
            let page = field_on_page(rule, documents);
            let path = segments(&rule.field);
            Ok(Box::new(move |document| color_of_value(rule, &page, value_in(document, &path))))
        }
        FormatRule::Condition(rule) => {
            let color = rule.color;
            match condition_of(&rule.condition, now) {
                Ok(matcher) => {
                    Ok(Box::new(move |document| matcher.matches(document).then_some(FormatPaint::of(color))))
                }
                Err(refusal) => Err(refusal.message),
            }
        }
    }
}

fn field_of(rule: &FormatRule) -> Option<&str> {
    match rule {
        FormatRule::Field(rule) => (rule.target == FieldTarget::Cell).then_some(rule.field.as_str()),
        FormatRule::Condition(rule) => rule.field.as_deref(),
    }
}

/// A copy of a document whose array at `path` is replaced by its element at `index`.
#[must_use]
pub fn with_element(document: &Document, path: &[String], index: usize) -> Document {
    let Some((segment, rest)) = path.split_first() else {
        return document.clone();
    };
    let Some(inner) = document.get(segment) else {
        return document.clone();
    };
    let replaced = if rest.is_empty() {
        match inner {
            Json::Array(elements) => elements.get(index).cloned().unwrap_or(Json::Null),
            other => other.clone(),
        }
    } else {
        match subdocument(Some(inner)) {
            Some(inner) => Json::Object(with_element(inner, rest, index)),
            None => return document.clone(),
        }
    };
    let mut copy = document.clone();
    copy.insert(segment.clone(), replaced);
    copy
}

fn first_color(rules: &[Usable<'_>], document: &Document, target: FieldTarget) -> Option<DrawnColor> {
    rules.iter().find_map(|usable| {
        let painted = (usable.paint)(document)?;
        Some(DrawnColor {
            rule: usable.rule.clone(),
            color: painted.color,
            percent: percent_of(&painted, target),
            toward: painted
                .toward
                .map(|toward| DrawnToward { color: toward.color, percent: math_round(toward.share * 100.0) }),
            outlined: (painted.outlined == Some(true)).then_some(true),
        })
    })
}

/// The length of the path of the first array on the way to a field in a document, the field itself included, if there
/// is one.
fn array_on_the_way(document: &Document, path: &[String]) -> Option<usize> {
    for length in 1..=path.len() {
        let value = value_in(document, &path[..length]);
        if matches!(value, Some(Json::Array(_))) {
            return Some(length);
        }
        subdocument(value)?;
    }
    None
}

fn element_colors(rules: &[Usable<'_>], document: &Document, array: &[String]) -> Vec<Option<DrawnColor>> {
    let count = match value_in(document, array) {
        Some(Json::Array(elements)) => elements.len().min(MOST_ELEMENTS),
        _ => 0,
    };
    (0..count).map(|index| first_color(rules, &with_element(document, array, index), FieldTarget::Cell)).collect()
}

fn document_format(rows: &[Usable<'_>], cells: &[(String, Vec<Usable<'_>>)], document: &Document) -> DocumentFormat {
    let row = first_color(rows, document, FieldTarget::Row);
    let mut cell_colors = BTreeMap::new();
    let mut elements = BTreeMap::new();
    for (field, rules) in cells {
        let path = segments(field);
        let array = array_on_the_way(document, &path);
        if let Some(own) = first_color(rules, document, FieldTarget::Cell) {
            cell_colors.insert(field.clone(), own);
        }
        if let Some(length) = array {
            elements.insert(field.clone(), element_colors(rules, document, &path[..length]));
        }
    }
    DocumentFormat { row, cells: cell_colors, elements }
}

/// Feature: table.format-table
///
/// The colors of a page from the rules that reach the collection, in the order they are tried: for each document the
/// color of its row and of its cells, each with the rule that gave it, and why each rule that cannot be used colors
/// nothing. Hidden, nothing is colored. `now` is the time of `ISODate()` in a condition: the time the page was read.
#[must_use]
pub fn table_format(rules: &[FormatRule], documents: &[Document], hidden: bool, now: f64) -> TableFormat {
    let mut problems = Vec::new();
    let mut rows: Vec<Usable<'_>> = Vec::new();
    let mut cells: Vec<(String, Vec<Usable<'_>>)> = Vec::new();
    for rule in rules {
        match painter_of(rule, documents, now) {
            Err(message) => problems.push(RuleProblem { rule: rule.id().to_owned(), message }),
            Ok(paint) if rule.is_enabled() => {
                let usable = Usable { rule: rule.id().to_owned(), paint };
                match field_of(rule) {
                    None => rows.push(usable),
                    Some(field) => match cells.iter_mut().find(|(each, _)| each == field) {
                        Some((_, list)) => list.push(usable),
                        None => cells.push((field.to_owned(), vec![usable])),
                    },
                }
            }
            Ok(_) => {}
        }
    }
    let colored = documents
        .iter()
        .map(|document| if hidden { DocumentFormat::default() } else { document_format(&rows, &cells, document) })
        .collect();
    TableFormat { documents: colored, problems }
}

/// The color of a cell of `table.rows` itself, over its row's: an element's by its index, none for the cell of the
/// elements left out and for a cell that fills a group.
#[must_use]
pub fn color_of_cell<'a>(format: &'a DocumentFormat, cell: &Cell) -> Option<&'a DrawnColor> {
    if matches!(cell.content, CellContent::More { .. } | CellContent::Filler) {
        return None;
    }
    match &cell.element {
        None => format.cells.get(&cell.column),
        Some(element) => format.elements.get(&cell.column)?.get(element.index)?.as_ref(),
    }
}

#[cfg(test)]
mod tests {
    mod table_format_table {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::table::detect_columns::columns_of_documents;
        use crate::table::rows::rows_of_documents;
        use crate::table::testing::{by_field, condition, documents};
        use datardo_shared::js::date_utc;
        use serde_json::json;

        fn now() -> f64 {
            date_utc(2026, 10, 24, 0)
        }

        fn cond(id: &str, written: &str, color: &str, field: Option<&str>) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, field))
        }

        fn field(id: &str, field: &str, more: &Json) -> FormatRule {
            FormatRule::Field(by_field(id, field, more))
        }

        /// The color of the row and of the cell of `amount` of one document, by the names of their presets.
        fn colors(rules: &[FormatRule], written: &str) -> (Option<&'static str>, Option<&'static str>) {
            let format = table_format(rules, &documents(&[written]), false, now()).documents.remove(0);
            let row = format.row.as_ref().map(|row| row.color.name());
            (row, format.cells.get("amount").map(|cell| cell.color.name()).or(row))
        }

        #[test]
        fn gives_the_colors_of_each_worked_example() {
            let failed_red = cond("a", "{ status: \"failed\" }", "red", None);
            let over_yellow = cond("b", "{ amount: { $gt: 1000 } }", "yellow", None);
            let both = [failed_red.clone(), over_yellow];
            assert_eq!(colors(&both, "{ status: \"failed\", amount: 5000 }"), (Some("red"), Some("red")));
            assert_eq!(colors(&both, "{ status: \"ok\", amount: 5000 }"), (Some("yellow"), Some("yellow")));
            let over_green = cond("c", "{ amount: { $gt: 1000 } }", "green", Some("amount"));
            assert_eq!(
                colors(&[failed_red, over_green], "{ status: \"failed\", amount: 5000 }"),
                (Some("red"), Some("green"))
            );
            let mut off = condition("d", "{}", "red", None);
            off.enabled = Some(datardo_shared::formatting_rules::False);
            let off = FormatRule::Condition(off);
            assert_eq!(colors(&[off, cond("e", "{}", "blue", None)], "{ a: 1 }"), (Some("blue"), Some("blue")));
            assert_eq!(
                colors(
                    &[cond("f", "{ status: \"failed\" }", "red", Some("amount"))],
                    "{ status: \"failed\", amount: 5 }"
                ),
                (None, Some("red"))
            );
        }

        #[test]
        fn colors_with_the_first_row_rule_that_matches_and_nothing_when_none_does() {
            let rules = [
                cond("a", "{ status: \"failed\" }", "red", None),
                cond("b", "{ amount: { $gt: 1000 } }", "yellow", None),
            ];
            assert_eq!(colors(&rules, "{ status: \"ok\", amount: 5000 }").0, Some("yellow"));
            assert_eq!(colors(&rules, "{ status: \"ok\", amount: 5 }"), (None, None));
        }

        #[test]
        fn colors_a_cell_with_the_first_cell_rule_of_its_field_that_matches() {
            let rules = [
                cond("a", "{ amount: { $gt: 1000 } }", "green", Some("amount")),
                cond("b", "{ amount: { $gt: 0 } }", "blue", Some("amount")),
            ];
            assert_eq!(colors(&rules, "{ amount: 5000 }").1, Some("green"));
            assert_eq!(colors(&rules, "{ amount: 5 }").1, Some("blue"));
        }

        #[test]
        fn matches_a_rule_of_a_field_of_the_elements_against_each_element_of_an_expanded_array() {
            let page = documents(&["{ items: [ { qty: 1 }, { qty: 7 } ] }"]);
            let rules = [cond("a", "{ \"items.qty\": { $gt: 5 } }", "red", Some("items.qty"))];
            let format = table_format(&rules, &page, false, now()).documents.remove(0);
            let row = rows_of_documents(&page, &columns_of_documents(&page, &["items"]), 1, None).remove(0);
            let qty: Vec<Option<&str>> = row
                .cells
                .iter()
                .filter(|cell| cell.column == "items.qty")
                .map(|cell| color_of_cell(&format, cell).map(|color| color.color.name()))
                .collect();
            assert_eq!(qty, [None, Some("red")]);
        }

        #[test]
        fn gives_no_cell_color_to_the_elements_left_out_nor_to_the_cells_that_fill_a_group() {
            let elements: Vec<String> = (0..25).map(|index| format!("{{ qty: {index} }}")).collect();
            let written = format!("{{ items: [ {} ], parts: [ {{ p: 1 }}, {{ p: 2 }} ] }}", elements.join(", "));
            let page = documents(&[&written]);
            let rules = [cond("a", "{}", "red", Some("items")), cond("b", "{}", "red", Some("parts"))];
            let format = table_format(&rules, &page, false, now()).documents.remove(0);
            let row = rows_of_documents(&page, &columns_of_documents(&page, &["items", "parts"]), 1, None).remove(0);
            let kinds: Vec<Json> = row
                .cells
                .iter()
                .filter(|cell| matches!(cell.content, CellContent::More { .. } | CellContent::Filler))
                .map(|cell| {
                    let kind = if cell.content == CellContent::Filler { "filler" } else { "more" };
                    json!([cell.column, kind, color_of_cell(&format, cell)])
                })
                .collect();
            assert_eq!(kinds, [json!(["items", "more", null]), json!(["parts", "filler", null])]);
        }

        #[test]
        fn colors_each_element_by_its_own_value_with_a_field_rule_of_the_elements() {
            let page = documents(&["{ items: [ { qty: 0 }, { qty: 10 } ] }"]);
            let format = table_format(&[field("a", "items.qty", &json!({}))], &page, false, now()).documents.remove(0);
            let percents: Vec<Option<f64>> =
                format.elements["items.qty"].iter().map(|color| color.as_ref().map(|color| color.percent)).collect();
            assert_eq!(percents, [Some(6.0), Some(45.0)]);
        }

        #[test]
        fn says_why_a_rule_cannot_be_used_and_still_applies_the_others() {
            let rules = [
                cond("a", "{ status: ", "red", None),
                cond("b", "{ $expr: { $gt: [\"$a\", \"$b\"] } }", "red", None),
                cond("c", "", "red", None),
                cond("d", "{ status: \"ok\" }", "green", None),
            ];
            let format = table_format(&rules, &documents(&["{ status: \"ok\" }"]), false, now());
            let ids: Vec<&str> = format.problems.iter().map(|problem| problem.rule.as_str()).collect();
            assert_eq!(ids, ["a", "b", "c"]);
            assert!(format.problems[0].message.starts_with("Invalid syntax: "));
            assert_eq!(format.problems[1].message, "$expr is not supported in a formatting rule.");
            assert_eq!(format.problems[2].message, "Type a condition, such as { status: \"failed\" }.");
            let row = format.documents[0].row.as_ref().unwrap();
            assert_eq!((row.rule.as_str(), row.color), ("d", PresetColor::Green));
        }

        #[test]
        fn mixes_a_row_at_12_and_a_cell_at_28_and_colors_nothing_while_hidden() {
            let rules = [cond("a", "{}", "red", None), cond("b", "{}", "blue", Some("amount"))];
            let page = documents(&["{ amount: 1 }"]);
            let format = table_format(&rules, &page, false, now()).documents.remove(0);
            assert_json(&format.row, &json!({ "rule": "a", "color": "red", "percent": 12 }));
            assert_json(&format.cells.get("amount"), &json!({ "rule": "b", "color": "blue", "percent": 28 }));
            let hidden = table_format(&rules, &page, true, now()).documents.remove(0);
            assert_eq!(hidden.row, None);
            assert!(hidden.cells.is_empty());
        }

        #[test]
        fn gives_a_strength_its_share_between_4_and_22_of_a_row_and_a_scale_its_second_color_in_percent() {
            let page = documents(&["{ n: 0 }", "{ n: 100 }", "{ n: 25 }"]);
            let strong = table_format(&[field("a", "n", &json!({ "target": "row" }))], &page, false, now()).documents;
            let percents: Vec<Option<f64>> =
                strong.iter().map(|format| format.row.as_ref().map(|row| row.percent)).collect();
            assert_eq!(percents, [Some(4.0), Some(22.0), Some(9.0)]);
            let scale = field("b", "n", &json!({ "target": "row", "scale": { "from": "red", "to": "green" } }));
            let quarter = table_format(&[scale], &page, false, now()).documents.remove(2);
            assert_json(
                &quarter.row,
                &json!({ "rule": "b", "color": "red", "percent": 15, "toward": { "color": "yellow", "percent": 50 } }),
            );
        }

        #[test]
        fn colors_the_output_of_a_pipeline_and_nothing_by_a_rule_about_a_field_it_does_not_have() {
            let output = documents(&["{ _id: \"failed\", total: 3 }", "{ _id: \"ok\", total: 9 }"]);
            let rules =
                [cond("a", "{ total: { $gt: 5 } }", "green", None), cond("b", "{ status: \"failed\" }", "red", None)];
            let format = table_format(&rules, &output, false, now()).documents;
            let rows: Vec<Option<PresetColor>> =
                format.iter().map(|each| each.row.as_ref().map(|row| row.color)).collect();
            assert_eq!(rows, [None, Some(PresetColor::Green)]);
        }

        #[test]
        fn reads_iso_date_in_a_condition_as_the_time_given() {
            let matcher = condition_of("{ at: { $lt: ISODate() } }", now()).unwrap();
            assert!(matcher.matches(&documents(&["{ at: ISODate(\"2026-01-01\") }"])[0]));
            assert!(!matcher.matches(&documents(&["{ at: ISODate(\"2027-01-01\") }"])[0]));
        }

        #[test]
        fn replaces_an_array_by_one_element_through_sub_documents() {
            let document = documents(&["{ a: { items: [1, 2] }, b: 3 }"]).remove(0);
            let path = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
            assert_eq!(
                with_element(&document, &path(&["a", "items"]), 1),
                documents(&["{ a: { items: 2 }, b: 3 }"])[0]
            );
            assert_eq!(with_element(&document, &path(&["b", "x"]), 0), document);
        }
    }
}
