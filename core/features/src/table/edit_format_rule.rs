//! Ported from `src/features/table/edit-format-rule.ts`
//! Feature: table.edit-format-rule
//!
//! Changes the rules of a collection in the Formatting view, in place, while the table shows what each change does:
//! the name, the field whose cell is colored, the condition and the color of a rule; turning it off and on; moving it
//! among the collection's rules; removing it. Each change is one app step that saves the collection's rules. Nothing is
//! written to a deployment.

use super::format_scopes::{place_of_scope, rules_by_scope, scope_of_rule, scopes_off};
use super::format_table::condition_of;
use super::parts::formatting_plan::{self, save_scope_step, scopes_off_step};
use super::text;
use super::types::{TableCollection, collection_of, start_args, table_plan};
use crate::query::mongosh::ejson::json_object;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::formatting_rules::{False, FormatRule, FormatRuleId, FormatScope, read_format_rules};
use datardo_shared::js::{js_trim, math_max, math_min};
use datardo_shared::json::Json;

/// A change of the rules of a section, the section the rule of that id is in.
#[derive(Clone, PartialEq, Debug)]
pub enum ListChange {
    /// The rule of that id takes these properties: its name, its field, its condition, its color.
    Set {
        /// The rule as it now is.
        rule: FormatRule,
    },
    /// The rule is turned on or off.
    Enable {
        /// The rule.
        id: FormatRuleId,
        /// On or off.
        enabled: bool,
    },
    /// Moves the rule to the place `to` of the list, from 0.
    Move {
        /// The rule.
        id: FormatRuleId,
        /// The place.
        to: f64,
    },
    /// One place up or down: **Move up**, **Move down**, `Alt+Up`, `Alt+Down`.
    Step {
        /// The rule.
        id: FormatRuleId,
        /// `-1` or `1`.
        by: i64,
    },
    /// The rule is removed.
    Remove {
        /// The rule.
        id: FormatRuleId,
    },
}

impl ListChange {
    /// The id of the rule it changes.
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Set { rule } => rule.id(),
            Self::Enable { id, .. } | Self::Move { id, .. } | Self::Step { id, .. } | Self::Remove { id } => id,
        }
    }
}

/// A section's checkbox: the collection leaves the rules of a scope out of its table, or takes them again.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OffChange {
    /// The scope of the section.
    pub scope: FormatScope,
    /// Whether it is left out.
    pub left_out: bool,
}

/// A change made in the Formatting view: of a rule in its section, or of what the collection leaves out.
#[derive(Clone, PartialEq, Debug)]
pub enum RuleChange {
    /// Of a rule in its section.
    List(ListChange),
    /// Of what the collection leaves out.
    Off(OffChange),
}

fn moved(rules: &[FormatRule], from: usize, to: f64) -> Option<Vec<FormatRule>> {
    #[allow(clippy::cast_precision_loss)]
    let place = math_max(0.0, math_min(rules.len() as f64 - 1.0, to));
    let rule = rules.get(from)?;
    #[allow(clippy::cast_precision_loss)]
    if place == from as f64 {
        return None;
    }
    let mut rest: Vec<FormatRule> =
        rules.iter().enumerate().filter(|(index, _)| *index != from).map(|(_, each)| each.clone()).collect();
    // `slice(0, place)` of a place that is not whole takes the whole part; the place is never negative here.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = (place.trunc() as usize).min(rest.len());
    rest.insert(at, rule.clone());
    Some(rest)
}

/// A rule turned on (its `enabled` left out) or off.
fn with_enabled(rule: &FormatRule, enabled: bool) -> FormatRule {
    let enabled = if enabled { None } else { Some(False) };
    match rule {
        FormatRule::Field(rule) => {
            FormatRule::Field(datardo_shared::formatting_rules::FieldRule { enabled, ..rule.clone() })
        }
        FormatRule::Condition(rule) => {
            FormatRule::Condition(datardo_shared::formatting_rules::ConditionRule { enabled, ..rule.clone() })
        }
    }
}

/// The rules after a change, or `None` when it changes nothing (an unknown id, the first rule moved up).
#[must_use]
pub fn edited_rules(rules: &[FormatRule], change: &ListChange) -> Option<Vec<FormatRule>> {
    let index = rules.iter().position(|rule| rule.id() == change.id())?;
    let rule = &rules[index];
    match change {
        ListChange::Set { rule: set } => Some(
            rules.iter().enumerate().map(|(at, each)| if at == index { set.clone() } else { each.clone() }).collect(),
        ),
        ListChange::Enable { enabled, .. } => {
            if rule.is_enabled() == *enabled {
                None
            } else {
                Some(
                    rules
                        .iter()
                        .enumerate()
                        .map(|(at, each)| if at == index { with_enabled(each, *enabled) } else { each.clone() })
                        .collect(),
                )
            }
        }
        ListChange::Move { to, .. } => moved(rules, index, *to),
        ListChange::Step { by, .. } => {
            let target = i64::try_from(index).ok()?.checked_add(*by)?;
            let length = i64::try_from(rules.len()).ok()?;
            if target < 0 || target >= length {
                return None;
            }
            #[allow(clippy::cast_precision_loss)]
            moved(rules, index, target as f64)
        }
        ListChange::Remove { .. } => {
            Some(rules.iter().enumerate().filter(|(at, _)| *at != index).map(|(_, each)| each.clone()).collect())
        }
    }
}

/// Why a field typed in **Color the cell of** is refused: one that starts with `$`.
#[must_use]
pub fn field_problem(field: Option<&str>) -> Option<&'static str> {
    field.is_some_and(|field| js_trim(field).starts_with('$')).then_some(text::formatting::FIELD_DOLLAR)
}

/// The change of `args.change`. What the window sends is trusted by its kind; a change whose kind is unknown, or
/// whose properties are not of their types, changes nothing.
fn change_of(value: Option<&Json>) -> Option<RuleChange> {
    let given = json_object(value)?;
    let id = || given.get("id").and_then(Json::as_str).map(str::to_owned);
    let list = match given.get("kind").and_then(Json::as_str)? {
        "off" => {
            let scope = given.get("scope").and_then(Json::as_str).and_then(FormatScope::from_name)?;
            let left_out = given.get("leftOut") == Some(&Json::Bool(true));
            return Some(RuleChange::Off(OffChange { scope, left_out }));
        }
        "set" => {
            let listed = Json::Array(vec![given.get("rule").cloned().unwrap_or(Json::Null)]);
            let rule = read_format_rules(Some(&listed)).rules.into_iter().next()?;
            ListChange::Set { rule }
        }
        "enable" => ListChange::Enable { id: id()?, enabled: given.get("enabled").and_then(Json::as_bool)? },
        "move" => ListChange::Move { id: id()?, to: given.get("to").and_then(Json::as_f64)? },
        "step" => ListChange::Step { id: id()?, by: given.get("by").and_then(Json::as_i64)? },
        "remove" => ListChange::Remove { id: id()? },
        _ => return None,
    };
    Some(RuleChange::List(list))
}

/// The refusal of a rule set with a field that starts with `$`, or a condition that cannot be used.
fn refusal_of(change: &ListChange, now: f64) -> Option<Outcome> {
    let ListChange::Set { rule } = change else {
        return None;
    };
    match rule {
        FormatRule::Field(rule) => {
            let field = js_trim(&rule.field);
            if field.is_empty() {
                Some(refuse("table.edit-format-rule/field", text::field_rule::FIELD_EMPTY))
            } else if field.starts_with('$') {
                Some(refuse("table.edit-format-rule/field", text::formatting::FIELD_DOLLAR))
            } else {
                None
            }
        }
        FormatRule::Condition(rule) => {
            if field_problem(rule.field.as_deref()).is_some() {
                return Some(refuse("table.edit-format-rule/field", text::formatting::FIELD_DOLLAR));
            }
            condition_of(&rule.condition, now)
                .err()
                .map(|refusal| refuse("table.edit-format-rule/condition", refusal.message))
        }
    }
}

/// The step of a section's checkbox, or none when the collection already leaves that scope out, or takes it.
fn off_plan(context: &Context, place: &TableCollection, change: OffChange) -> Outcome {
    let off = scopes_off(&context.state.table.formatting.kept, place);
    let changed = off.contains(&change.scope) != change.left_out;
    let next: Vec<FormatScope> = if change.left_out {
        off.iter().copied().chain([change.scope]).collect()
    } else {
        off.iter().copied().filter(|scope| *scope != change.scope).collect()
    };
    let steps = if changed {
        let planned = formatting_plan::OffChange { scope: change.scope, left_out: change.left_out, off: next };
        vec![scopes_off_step(context, place, &planned)]
    } else {
        vec![]
    };
    run(table_plan(text::formatting::EDIT_TITLE, steps, vec![]))
}

/// Feature: table.edit-format-rule
///
/// One app step for the change `args.change` of the collection of `args` or of the target: it saves the section the
/// rule is in, `save the formatting rules of Local / shop / orders` (or of the database, of the connection, for
/// everywhere); a section's checkbox leaves its rules out of the collection, or takes them again. None when it changes
/// nothing. A condition that cannot be used is refused (`/condition`), and so is a field that starts with `$`
/// (`/field`): the rule keeps what it had.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let change = match change_of(args.get("change")) {
        None => return Ok(run(table_plan(text::formatting::EDIT_TITLE, vec![], vec![]))),
        Some(RuleChange::Off(change)) => return Ok(off_plan(context, &place, change)),
        Some(RuleChange::List(change)) => change,
    };
    if let Some(refusal) = refusal_of(&change, context.now) {
        return Ok(refusal);
    }
    let by_scope = rules_by_scope(&context.state.table.formatting.kept, &place);
    let scope = scope_of_rule(&by_scope, change.id()).unwrap_or(FormatScope::Collection);
    let steps = match edited_rules(by_scope.of(scope), &change) {
        None => vec![],
        Some(rules) => vec![save_scope_step(context, &place_of_scope(scope, &place), &rules)],
    };
    Ok(run(table_plan(text::formatting::EDIT_TITLE, steps, vec![])))
}

/// Feature: table.edit-format-rule.
pub const EDIT_FORMAT_RULE: OperationFeature = OperationFeature { id: "table.edit-format-rule", plan };

#[cfg(test)]
mod tests {
    mod table_edit_format_rule {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::table::testing::{condition, formatting_context, formatting_context_on, written};
        use datardo_shared::feature::first_answers;
        use datardo_shared::ids::ConnectionId;
        use datardo_shared::target::Target;
        use serde_json::json;

        fn cond(id: &str, written: &str, color: &str, field: Option<&str>) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, field))
        }

        fn failed() -> FormatRule {
            cond("r1", "{ status: \"failed\" }", "red", None)
        }

        fn big() -> FormatRule {
            cond("r2", "{ amount: { $gt: 1000 } }", "orange", Some("amount"))
        }

        fn third() -> FormatRule {
            cond("r3", "{ a: 1 }", "teal", None)
        }

        /// `failed` with some of its properties changed.
        fn failed_with(more: &Json) -> Json {
            let mut rule = written(&failed());
            if let (Some(rule), Some(more)) = (rule.as_object_mut(), more.as_object()) {
                rule.extend(more.clone());
            }
            rule
        }

        fn ids(rules: Option<Vec<FormatRule>>) -> Option<Vec<String>> {
            rules.map(|rules| rules.iter().map(|rule| rule.id().to_owned()).collect())
        }

        fn edit(rules: &[FormatRule], change: Json) -> Outcome {
            let context = formatting_context("table.edit-format-rule", rules);
            plan(&context, &first_answers(json!({ "change": change }))).unwrap()
        }

        #[test]
        fn dragging_the_third_rule_above_the_first_makes_it_the_first_alt_up_on_the_first_changes_nothing() {
            let moved = edited_rules(&[failed(), big(), third()], &ListChange::Move { id: "r3".into(), to: 0.0 });
            assert_eq!(ids(moved), Some(vec!["r3".to_owned(), "r1".to_owned(), "r2".to_owned()]));
            assert_eq!(edited_rules(&[failed(), big()], &ListChange::Step { id: "r1".into(), by: -1 }), None);
        }

        #[test]
        fn unticking_a_rule_keeps_it_in_the_list_turned_off() {
            let edited = edited_rules(&[failed()], &ListChange::Enable { id: "r1".into(), enabled: false });
            assert_json(&edited, &json!([failed_with(&json!({ "enabled": false }))]));
        }

        #[test]
        fn remove_rule_removes_the_rule_at_once_without_asking() {
            let outcome = edit(&[failed(), big()], json!({ "kind": "remove", "id": "r1" }));
            assert_match(
                &outcome,
                &json!({ "kind": "run", "plan": { "steps": [{ "args": { "rules": [{ "id": "r2" }] } }] } }),
            );
        }

        #[test]
        fn the_condition_a_where_1_reads_where_is_not_supported_in_a_formatting_rule() {
            let rule = failed_with(&json!({ "condition": "{ a: { $where: 1 } }" }));
            assert_match(
                &edit(&[failed()], json!({ "kind": "set", "rule": rule })),
                &json!({
                    "kind": "refuse",
                    "code": "table.edit-format-rule/condition",
                    "message": "$where is not supported in a formatting rule.",
                }),
            );
        }

        #[test]
        fn color_the_cell_of_a_is_refused_and_the_rule_left_as_it_was() {
            assert_eq!(field_problem(Some("$a")), Some("A field can not start with $."));
            let rule = failed_with(&json!({ "field": "$a" }));
            assert_match(
                &edit(&[failed()], json!({ "kind": "set", "rule": rule })),
                &json!({ "kind": "refuse", "code": "table.edit-format-rule/field" }),
            );
        }

        #[test]
        fn changing_the_color_to_teal_saves_it() {
            let rule = failed_with(&json!({ "color": "teal" }));
            assert_match(
                &edit(&[failed()], json!({ "kind": "set", "rule": rule })),
                &json!({ "plan": { "steps": [{ "args": { "rules": [{ "id": "r1", "color": "teal" }] } }] } }),
            );
        }

        #[test]
        fn the_rules_of_shop_orders_on_local_are_not_those_of_shop_orders_on_another_connection() {
            let other = Target::Collection {
                connection: ConnectionId::from("c-other"),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let context = formatting_context_on("table.edit-format-rule", &[failed()], other);
            let outcome =
                plan(&context, &first_answers(json!({ "change": { "kind": "remove", "id": "r1" } }))).unwrap();
            assert_match(&outcome, &json!({ "kind": "run", "plan": { "steps": [] } }));
        }
    }

    mod table_formatting {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::table::format_transfer::{Scopes, answers, context_of, decided, kept_with, state_of, steps_of};
        use crate::table::testing::condition;
        use serde_json::json;

        /// The half of the `it` that `table.edit-format-rule` decides: the change the section's checkbox carries
        /// saved; the checkbox itself is the view of `table.formatting`, which the window draws.
        #[test]
        fn a_section_s_checkbox_leaves_its_rules_out_of_this_collection_saved_by_table_edit_format_rule() {
            let global = vec![FormatRule::Condition(condition("g", "{}", "gray", None))];
            let kept = kept_with(Scopes { global, ..Scopes::default() }, &[]);
            let change = json!({ "kind": "off", "scope": "global", "leftOut": true });
            let outcome = decided(plan(
                &context_of("table.edit-format-rule", state_of(kept)),
                &answers(json!({ "args": { "change": change } })),
            ));
            let steps = steps_of(&outcome);
            assert_match(&steps[0], &json!({ "action": "table.set-formatting-off", "args": { "off": ["global"] } }));
        }
    }
}
