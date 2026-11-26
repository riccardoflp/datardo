//! Ported from `src/features/table/add-format-rule.ts`
//! Feature: table.add-format-rule
//!
//! Adds a rule that colors the rows, or one field's cells, of the documents matching a condition. Nothing is asked in a
//! dialog: the window shows the new rule open in the Formatting view (`table.formatting`), proposed by
//! [`new_condition_rule`], and starts this feature once its condition can be used, which saves it last in the
//! collection's rules. Nothing is written to a deployment, so it works on a view, through a read-only connection and
//! in **Aggregate**.

use super::copy_value::copied_value;
use super::format_table::condition_of;
use super::parts::formatting_plan::{own_rules, save_rules_step};
use super::text;
use super::types::{collection_of, start_args, table_plan};
use crate::query::format::key_text;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::formatting_rules::{
    ConditionRule, FormatRule, MOST_FORMATTING_RULES, PRESET_COLORS, PresetColor, read_format_rules,
};
use datardo_shared::json::Json;

/// The color of a new condition rule: the first of the eleven presets, in their order, that no condition rule reaching
/// the collection uses yet; red when all of them are used.
#[must_use]
pub fn unused_color(rules: &[FormatRule]) -> PresetColor {
    let used: Vec<PresetColor> = rules
        .iter()
        .filter_map(|rule| match rule {
            FormatRule::Condition(rule) => Some(rule.color),
            FormatRule::Field(_) => None,
        })
        .collect();
    PRESET_COLORS.into_iter().find(|color| !used.contains(color)).unwrap_or(PresetColor::Red)
}

/// The condition **Format cells…** proposes for a field: `{ <field>: <the value> }` with the value of the selected cell
/// of its column as **Copy value** writes it (`table.copy-value`), else `{ <field>: { $exists: true } }`.
#[must_use]
pub fn proposed_condition(field: &str, value: Option<&Json>) -> String {
    let condition = value.map_or_else(|| "{ $exists: true }".to_owned(), copied_value);
    format!("{{ {}: {condition} }}", key_text(field))
}

/// What **Format cells…** starts from: the column's field, and the value of the selected cell when it is of that column.
#[derive(Clone, PartialEq, Debug)]
pub struct FormatCells {
    /// The field.
    pub field: String,
    /// The value of the selected cell.
    pub value: Option<Json>,
}

/// The new rule the Formatting view opens: a row rule with an empty condition (**Add rule…** › **Condition…**), or the
/// cell of a field with its proposed condition (**Format cells…**), in the first color no rule uses.
#[must_use]
pub fn new_condition_rule(id: &str, rules: &[FormatRule], cells: Option<&FormatCells>) -> ConditionRule {
    let color = unused_color(rules);
    let (condition, field) = match cells {
        None => (String::new(), None),
        Some(cells) => (proposed_condition(&cells.field, cells.value.as_ref()), Some(cells.field.clone())),
    };
    ConditionRule { id: id.to_owned(), kind: None, condition, color, field, name: None, enabled: None }
}

/// Whether a collection keeps as many rules as it may: a rule more is refused (`/too-many`).
#[must_use]
pub fn is_full(rules: &[FormatRule]) -> bool {
    rules.len() >= MOST_FORMATTING_RULES
}

/// The rule of `args.rule`, when it is a condition rule.
fn rule_of(value: Option<&Json>) -> Option<ConditionRule> {
    let listed = Json::Array(value.into_iter().cloned().collect());
    match read_format_rules(Some(&listed)).rules.into_iter().next()? {
        FormatRule::Condition(rule) => Some(rule),
        FormatRule::Field(_) => None,
    }
}

/// Feature: table.add-format-rule
///
/// One app step that saves the collection's rules with `args.rule` last, `save the formatting rules of Local / shop /
/// orders`; the collection is that of `args` or of the target. Refused for the 101st rule (`/too-many`) and for a
/// condition that cannot be used (`/condition`), with the message of `table.format-table`. A rule already there by its
/// id is replaced in its place.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let Some(rule) = rule_of(args.get("rule")) else {
        return Ok(refuse("table.add-format-rule/condition", text::match_::EMPTY));
    };
    let rules = own_rules(context, &place);
    let there = rules.iter().any(|each| each.id() == rule.id);
    if !there && is_full(&rules) {
        return Ok(refuse("table.add-format-rule/too-many", text::formatting::TOO_MANY));
    }
    if let Err(refusal) = condition_of(&rule.condition, context.now) {
        return Ok(refuse("table.add-format-rule/condition", refusal.message));
    }
    let id = rule.id.clone();
    let rule = FormatRule::Condition(rule);
    let saved: Vec<FormatRule> = if there {
        rules.into_iter().map(|each| if each.id() == id { rule.clone() } else { each }).collect()
    } else {
        rules.into_iter().chain([rule]).collect()
    };
    Ok(run(table_plan(text::formatting::ADD_TITLE, vec![save_rules_step(context, &place, &saved)], vec![])))
}

/// Feature: table.add-format-rule.
pub const ADD_FORMAT_RULE: OperationFeature = OperationFeature { id: "table.add-format-rule", plan };

#[cfg(test)]
mod tests {
    mod table_add_format_rule {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::table::testing::{condition, formatting_context, value, written};
        use serde_json::json;

        fn failed() -> FormatRule {
            FormatRule::Condition(condition("r1", "{ status: \"failed\" }", "red", None))
        }

        fn big() -> FormatRule {
            FormatRule::Condition(condition("r2", "{ amount: { $gt: 1000 } }", "orange", Some("amount")))
        }

        fn where_() -> Json {
            json!({ "connection": "c-local", "database": "shop", "collection": "orders" })
        }

        fn with_where(more: Json) -> Json {
            let mut args = where_();
            if let (Some(args), Some(more)) = (args.as_object_mut(), more.as_object()) {
                args.extend(more.clone());
            }
            args
        }

        #[test]
        fn format_cells_on_status_with_failed_selected_proposes_the_cell_of_status_status_failed_red() {
            let cells = FormatCells { field: "status".to_owned(), value: Some(json!("failed")) };
            assert_json(
                &new_condition_rule("n", &[], Some(&cells)),
                &json!({ "id": "n", "field": "status", "condition": "{ status: \"failed\" }", "color": "red" }),
            );
        }

        #[test]
        fn format_cells_on_amount_with_a_cell_of_another_column_selected_proposes_amount_exists_true() {
            assert_eq!(proposed_condition("amount", None), "{ amount: { $exists: true } }");
        }

        #[test]
        fn proposes_address_city_milano_and_n_number_long_1204() {
            assert_eq!(proposed_condition("address.city", Some(&json!("Milano"))), "{ \"address.city\": \"Milano\" }");
            assert_eq!(proposed_condition("n", Some(&value("NumberLong(1204)"))), "{ n: NumberLong(1204) }");
        }

        #[test]
        fn add_rule_condition_with_red_and_orange_there_opens_a_row_rule_in_yellow_with_an_empty_condition() {
            let rule = new_condition_rule("n", &[failed(), big()], None);
            assert_json(&rule, &json!({ "id": "n", "condition": "", "color": "yellow" }));
            assert_eq!(unused_color(&[]), PresetColor::Red);
        }

        #[test]
        fn saves_a_rule_only_once_its_condition_can_be_used_last_in_the_collection_rules() {
            let context = formatting_context("table.add-format-rule", &[failed()]);
            let empty = written(&FormatRule::Condition(condition("n", "", "yellow", None)));
            let refused = plan(&context, &first(with_where(json!({ "rule": empty })))).unwrap();
            assert_match(
                &refused,
                &json!({
                    "kind": "refuse",
                    "code": "table.add-format-rule/condition",
                    "message": "Type a condition, such as { status: \"failed\" }.",
                }),
            );
            let typed = written(&FormatRule::Condition(condition("n", "{ a: 1 }", "yellow", None)));
            let outcome = plan(&context, &first(with_where(json!({ "rule": typed })))).unwrap();
            assert_match(
                &outcome,
                &json!({ "kind": "run", "plan": { "steps": [{
                    "text": "save the formatting rules of Local / shop / orders",
                    "action": "table.save-formatting",
                    "args": with_where(json!({ "rules": [{ "id": "r1" }, { "id": "n", "condition": "{ a: 1 }" }] })),
                }] } }),
            );
        }

        #[test]
        fn with_100_rules_in_shop_orders_adds_none_a_collection_keeps_at_most_100_formatting_rules() {
            let hundred: Vec<FormatRule> = (0..100)
                .map(|index| FormatRule::Condition(condition(&format!("r{index}"), "{ a: 1 }", "red", None)))
                .collect();
            assert!(is_full(&hundred));
            let rule = written(&FormatRule::Condition(condition("n", "{ a: 2 }", "red", None)));
            let context = formatting_context("table.add-format-rule", &hundred);
            assert_match(
                &plan(&context, &first(json!({ "rule": rule }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "table.add-format-rule/too-many",
                    "message": "A collection keeps at most 100 formatting rules.",
                }),
            );
        }

        #[test]
        fn works_through_a_read_only_connection_its_plan_writes_nothing_to_the_deployment() {
            let rule = written(&FormatRule::Condition(condition("n", "{ a: 1 }", "red", None)));
            let outcome = plan(&formatting_context("table.add-format-rule", &[]), &first(json!({ "rule": rule })));
            assert_match(&outcome.unwrap(), &json!({ "kind": "run", "plan": { "steps": [{ "kind": "app" }] } }));
        }

        fn first(args: Json) -> Answers {
            datardo_shared::feature::first_answers(args)
        }
    }
}
