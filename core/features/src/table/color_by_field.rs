//! Ported from `src/features/table/color-by-field.ts`
//! Feature: table.color-by-field
//!
//! Adds a field rule that colors the table by the values of one field, with no condition to write: **Color by this
//! field** in the menu of a column header, **Add rule…** › **By field…** in the Formatting view, and Go to on the column
//! of the selected cell. Nothing is asked: the window shows the new rule open in the Formatting view, proposed by
//! [`new_field_rule`], and starts this feature once the rule has a field, which saves it last in the collection's
//! rules. Nothing is written to a deployment, so it works on a view, through a read-only connection and in
//! **Aggregate**.

use super::add_format_rule::is_full;
use super::format_field::field_on_page;
use super::parts::formatting_plan::{own_rules, save_rules_step};
use super::text;
use super::types::{Document, collection_of, start_args, table_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::formatting_rules::{FieldMode, FieldRule, FieldTarget, FormatRule, read_format_rules};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;

/// Why the field of a field rule is refused: empty, or starting with `$` (`/field`); none when it can be used.
#[must_use]
pub fn field_rule_problem(field: &str) -> Option<&'static str> {
    let trimmed = js_trim(field);
    if trimmed.is_empty() {
        return Some(text::field_rule::FIELD_EMPTY);
    }
    trimmed.starts_with('$').then_some(text::formatting::FIELD_DOLLAR)
}

/// A field rule whose ends it does not have are taken from the page when the page makes it a scale, so that a value
/// keeps its color on the next page; any other rule as it is.
#[must_use]
pub fn with_page_ends(rule: FieldRule, documents: &[Document]) -> FieldRule {
    if js_trim(&rule.field).is_empty() || (rule.min.is_some() && rule.max.is_some()) {
        return rule;
    }
    let page = field_on_page(&rule, documents);
    match (page.mode, page.min, page.max) {
        (FieldMode::Scale, Some(min), Some(max)) => {
            FieldRule { min: rule.min.or(Some(min)), max: rule.max.or(Some(max)), ..rule }
        }
        _ => rule,
    }
}

/// The new field rule the Formatting view opens: `auto`, for the field given (empty with **By field…**); the first
/// field rule of the collection's rules colors the row, the next ones their cell; a scale takes its ends from the page.
#[must_use]
pub fn new_field_rule(id: &str, rules: &[FormatRule], field: &str, documents: &[Document]) -> FieldRule {
    let target = if rules.iter().any(|rule| matches!(rule, FormatRule::Field(_))) {
        FieldTarget::Cell
    } else {
        FieldTarget::Row
    };
    with_page_ends(FieldRule { target, ..FieldRule::new(id, field) }, documents)
}

/// The rule of `args.rule`, when it is a field rule.
fn rule_of(value: Option<&Json>) -> Option<FieldRule> {
    let listed = Json::Array(value.into_iter().cloned().collect());
    match read_format_rules(Some(&listed)).rules.into_iter().next()? {
        FormatRule::Field(rule) => Some(rule),
        FormatRule::Condition(_) => None,
    }
}

/// Feature: table.color-by-field
///
/// One app step that saves the collection's rules with the field rule `args.rule` last, `save the formatting rules of
/// Local / shop / orders`; the collection is that of `args` or of the target. Refused for the 101st rule (`/too-many`)
/// and for a field that is empty or starts with `$` (`/field`). A rule already there by its id is replaced in its
/// place.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    // A field rule whose field is empty is not read at all: it is refused as one.
    let rule = rule_of(args.get("rule"));
    let problem = field_rule_problem(rule.as_ref().map_or("", |rule| rule.field.as_str()));
    let (Some(rule), None) = (rule, problem) else {
        return Ok(refuse("table.color-by-field/field", problem.unwrap_or(text::field_rule::FIELD_EMPTY)));
    };
    let rules = own_rules(context, &place);
    let there = rules.iter().any(|each| each.id() == rule.id);
    if !there && is_full(&rules) {
        return Ok(refuse("table.color-by-field/too-many", text::formatting::TOO_MANY));
    }
    let id = rule.id.clone();
    let rule = FormatRule::Field(rule);
    let saved: Vec<FormatRule> = if there {
        rules.into_iter().map(|each| if each.id() == id { rule.clone() } else { each }).collect()
    } else {
        rules.into_iter().chain([rule]).collect()
    };
    Ok(run(table_plan(text::field_rule::ADD_TITLE, vec![save_rules_step(context, &place, &saved)], vec![])))
}

/// Feature: table.color-by-field.
pub const COLOR_BY_FIELD: OperationFeature = OperationFeature { id: "table.color-by-field", plan };

#[cfg(test)]
mod tests {
    mod table_color_by_field {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::query::testing::NOW;
        use crate::table::format_field::{color_of_value, value_colors};
        use crate::table::format_table::table_format;
        use crate::table::parts::rule_summary::rule_summary;
        use crate::table::testing::{by_field, condition, documents, formatting_context, written};
        use datardo_shared::feature::first_answers;
        use datardo_shared::formatting_rules::PresetColor;
        use serde_json::json;

        fn orders() -> Vec<Document> {
            documents(&[
                "{ _id: 1, status: \"ok\", amount: 12 }",
                "{ _id: 2, status: \"failed\", amount: 480 }",
                "{ _id: 3, status: \"ok\", amount: 50 }",
                "{ _id: 4, amount: 7 }",
            ])
        }

        fn row_colors(rules: &[FormatRule], page: &[Document]) -> Vec<Option<PresetColor>> {
            table_format(rules, page, false, NOW)
                .documents
                .iter()
                .map(|each| each.row.as_ref().map(|row| row.color))
                .collect()
        }

        /// What the view of `table.formatting` and the open rule show is drawn by the window: of them, this `it`
        /// checks here the summary of the rule's line, which `rule_summary` gives the view.
        #[test]
        fn color_by_this_field_on_status_adds_the_row_rule_by_status_in_automatic_a_color_per_value() {
            let rule = new_field_rule("s", &[], "status", &orders());
            assert_json(
                &rule,
                &json!({ "id": "s", "kind": "field", "field": "status", "target": "row", "mode": "auto" }),
            );
            let rows = row_colors(&[FormatRule::Field(rule.clone())], &orders());
            assert!(rows[0].is_some());
            assert!(rows[1].is_some());
            assert_ne!(rows[0], rows[1]);
            assert_eq!(rows[2], rows[0]);
            assert_eq!(rows[3], None);
            assert!(rows[0].is_some_and(|color| value_colors().contains(&color)));
            assert!(rows[1].is_some_and(|color| value_colors().contains(&color)));
            assert_eq!(rule_summary(&FormatRule::Field(rule.clone())), "by status");
            let saved = plan(
                &formatting_context("table.color-by-field", &[]),
                &first_answers(json!({ "rule": written(&FormatRule::Field(rule)) })),
            );
            assert_match(
                &saved.unwrap(),
                &json!({ "kind": "run", "plan": { "steps": [{ "text": "save the formatting rules of Local / shop / orders" }] } }),
            );
        }

        #[test]
        fn color_by_this_field_on_amount_next_adds_a_cell_rule_a_scale_of_blue_between_the_ends_of_the_page() {
            let status = FormatRule::Field(new_field_rule("s", &[], "status", &orders()));
            let amount = FormatRule::Field(new_field_rule("a", std::slice::from_ref(&status), "amount", &orders()));
            assert_match(&amount, &json!({ "target": "cell", "mode": "auto", "min": 7, "max": 480 }));
            let format = table_format(&[status, amount], &orders(), false, NOW).documents;
            assert_match(&format[0].cells.get("amount"), &json!({ "color": "blue", "percent": 6 }));
            assert_match(&format[1].cells.get("amount"), &json!({ "color": "blue", "percent": 45 }));
        }

        #[test]
        fn a_field_rule_wins_over_a_later_condition_rule_and_a_condition_rule_before_it_wins_over_it() {
            let page = documents(&["{ status: \"ok\", n: 1 }", "{ n: 2 }", "{ status: \"failed\" }"]);
            let by_status = by_field("s", "status", &json!({ "target": "row" }));
            let rules = [
                FormatRule::Field(by_status.clone()),
                FormatRule::Condition(condition("p", "{ n: 2 }", "purple", None)),
            ];
            let rows = row_colors(&rules, &page);
            let ok = color_of_value(&by_status, &field_on_page(&by_status, &page), Some(&json!("ok")));
            assert_eq!(rows[0], ok.map(|paint| paint.color));
            assert_eq!(rows[1], Some(PresetColor::Purple));
            let cells = table_format(
                &[
                    FormatRule::Condition(condition("f", "{ status: \"failed\" }", "red", Some("status"))),
                    FormatRule::Field(by_field("c", "status", &json!({}))),
                ],
                &page,
                false,
                NOW,
            )
            .documents;
            assert_eq!(cells[2].cells.get("status").map(|cell| cell.color), Some(PresetColor::Red));
        }

        #[test]
        fn by_items_qty_colors_element_0_at_the_faint_end_of_the_scale_and_element_1_at_the_strong_end() {
            let page = documents(&["{ items: [ { qty: 0 }, { qty: 10 } ] }"]);
            let rule = FieldRule { target: FieldTarget::Cell, ..new_field_rule("q", &[], "items.qty", &page) };
            let format = table_format(&[FormatRule::Field(rule)], &page, false, NOW).documents.remove(0);
            let percents: Vec<Option<f64>> =
                format.elements["items.qty"].iter().map(|color| color.as_ref().map(|color| color.percent)).collect();
            assert_eq!(percents, [Some(6.0), Some(45.0)]);
        }

        #[test]
        fn color_by_this_field_on_flag_colors_true_green_and_false_red() {
            let page = documents(&["{ flag: true }", "{ flag: false }"]);
            let rule = FormatRule::Field(new_field_rule("f", &[], "flag", &page));
            assert_eq!(row_colors(&[rule], &page), [Some(PresetColor::Green), Some(PresetColor::Red)]);
        }

        #[test]
        fn by_field_with_the_field_left_empty_adds_nothing_the_rule_is_refused_as_field() {
            let empty = FormatRule::Field(new_field_rule("e", &[], "", &orders()));
            let refused = plan(
                &formatting_context("table.color-by-field", &[]),
                &first_answers(json!({ "rule": written(&empty) })),
            );
            assert_match(&refused.unwrap(), &json!({ "kind": "refuse", "code": "table.color-by-field/field" }));
        }

        #[test]
        fn the_101st_rule_of_the_collection_is_refused() {
            let rules: Vec<FormatRule> = (0..100)
                .map(|index| FormatRule::Condition(condition(&format!("r{index}"), "{}", "red", None)))
                .collect();
            let rule = written(&FormatRule::Field(by_field("n", "status", &json!({}))));
            let refused =
                plan(&formatting_context("table.color-by-field", &rules), &first_answers(json!({ "rule": rule })));
            assert_match(&refused.unwrap(), &json!({ "kind": "refuse", "code": "table.color-by-field/too-many" }));
        }
    }
}
