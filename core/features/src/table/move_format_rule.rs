//! Ported from `src/features/table/move-format-rule.ts`
//! Feature: table.move-format-rule
//!
//! Makes a rule apply to a whole database, a whole connection or everywhere, or to one collection again, so that a
//! rule on `status` or `deleted` is written once: a rule's line dragged into another section, or **Move to** and
//! **Copy to** in its `…` menu. A moved rule keeps its id; a copy gets a new one and the first stays. Either goes
//! beside the rule it is dropped on, or last. One app step saves the two sections that change. Nothing is written to
//! a deployment.

use super::format_scopes::{RulesByScope, place_of_scope, rules_by_scope, scope_of_rule};
use super::formatting_file::with_id;
use super::parts::formatting_plan::{
    ScopeSave, SectionNames, connection_name, new_rule_ids, place_label, save_scopes_step, section_title,
};
use super::text;
use super::types::{collection_of, start_args, table_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::formatting_rules::{FormatRule, FormatScope, MOST_FORMATTING_RULES};
use datardo_shared::json::Json;

/// Where a moved or copied rule goes in its new section: beside a rule, before or after it, or last.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct MovePlace {
    /// The rule it goes beside.
    pub beside: Option<String>,
    /// After that rule, not before it.
    pub after: bool,
    /// The id of the copy, when the rule is copied.
    pub copy_id: Option<String>,
}

/// The sections a move changes, with their rules after it, in the order they change.
pub type MovedRules = Vec<(FormatScope, Vec<FormatRule>)>;

/// What a move does.
#[derive(Clone, PartialEq, Debug)]
pub enum Moved {
    /// The sections it changes.
    Rules(MovedRules),
    /// The other section already has 100 rules.
    Full,
}

fn place_in(target: &[FormatRule], place: &MovePlace) -> usize {
    let beside = place.beside.as_deref().and_then(|beside| target.iter().position(|rule| rule.id() == beside));
    beside.map_or(target.len(), |at| at + usize::from(place.after))
}

/// Whether a list holds the same rules in the same order; the ids of a section are its own, so a rule is known by its
/// id.
fn is_same_order(next: &[FormatRule], before: &[FormatRule]) -> bool {
    next.len() == before.len() && next.iter().zip(before).all(|(rule, other)| rule.id() == other.id())
}

/// Feature: table.move-format-rule
///
/// The sections after the rule `id` is moved (or copied, with `copy_id`) to the section `to`, beside the rule
/// `beside` or last; `Full` when that other section already has 100 rules; nothing when the rule is not there or
/// would not move. A rule moved within its own section is reordered, which no limit refuses.
#[must_use]
pub fn moved_rules(by_scope: &RulesByScope, id: &str, to: FormatScope, place: &MovePlace) -> Option<Moved> {
    let from = scope_of_rule(by_scope, id)?;
    let rule = by_scope.of(from).iter().find(|each| each.id() == id)?;
    if place.beside.as_deref() == Some(id) {
        return None;
    }
    let copy = place.copy_id.is_some();
    let moving = place.copy_id.as_ref().map_or_else(|| rule.clone(), |copy_id| with_id(rule, copy_id.clone()));
    let source: Vec<FormatRule> = if copy {
        by_scope.of(from).to_vec()
    } else {
        by_scope.of(from).iter().filter(|each| each.id() != id).cloned().collect()
    };
    let target: &[FormatRule] = if from == to { &source } else { by_scope.of(to) };
    if (from != to || copy) && target.len() >= MOST_FORMATTING_RULES {
        return Some(Moved::Full);
    }
    let at = place_in(target, place);
    let mut next = target.to_vec();
    next.insert(at.min(next.len()), moving);
    if from == to {
        return if is_same_order(&next, by_scope.of(to)) { None } else { Some(Moved::Rules(vec![(to, next)])) };
    }
    Some(Moved::Rules(if copy { vec![(to, next)] } else { vec![(from, source), (to, next)] }))
}

/// Feature: table.move-format-rule
///
/// One app step for the rule `args.id` moved, or copied with `args.copy`, to the section `args.to`, beside
/// `args.beside` (after it with `args.after`) or last: `move a formatting rule from Local / shop / orders to the
/// database Local / shop`, `copy a formatting rule from Local / shop / orders to everywhere`; it saves the sections
/// that change. Refused when that section has 100 rules (`/too-many`), with its name.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let copy = args.get("copy") == Some(&Json::Bool(true));
    let title = if copy { text::moves::COPY_TITLE } else { text::moves::MOVE_TITLE };
    let by_scope = rules_by_scope(&context.state.table.formatting.kept, &place);
    let id = args.get("id").and_then(Json::as_str);
    let from = id.and_then(|id| scope_of_rule(&by_scope, id));
    let to = args.get("to").and_then(Json::as_str).and_then(FormatScope::from_name);
    let (Some(id), Some(from), Some(to)) = (id, from, to) else {
        return Ok(run(table_plan(title, vec![], vec![])));
    };
    let copy_id = if copy { new_rule_ids(context, 1).into_iter().next() } else { None };
    let move_place = MovePlace {
        beside: args.get("beside").and_then(Json::as_str).map(str::to_owned),
        after: args.get("after") == Some(&Json::Bool(true)),
        copy_id,
    };
    let moved = match moved_rules(&by_scope, id, to, &move_place) {
        None => return Ok(run(table_plan(title, vec![], vec![]))),
        Some(Moved::Full) => {
            let connection = connection_name(context, &place.connection);
            let names = SectionNames { database: &place.database, connection: &connection };
            return Ok(refuse("table.move-format-rule/too-many", text::sections::full(&section_title(to, names))));
        }
        Some(Moved::Rules(moved)) => moved,
    };
    let from_label = place_label(context, &place_of_scope(from, &place));
    let to_label = place_label(context, &place_of_scope(to, &place));
    let step_text = if copy {
        text::moves::copy_step(&from_label, &to_label)
    } else {
        text::moves::move_step(&from_label, &to_label)
    };
    let saves: Vec<ScopeSave> =
        moved.into_iter().map(|(scope, rules)| ScopeSave { place: place_of_scope(scope, &place), rules }).collect();
    Ok(run(table_plan(title, vec![save_scopes_step(&step_text, &saves)], vec![])))
}

/// Feature: table.move-format-rule.
pub const MOVE_FORMAT_RULE: OperationFeature = OperationFeature { id: "table.move-format-rule", plan };

#[cfg(test)]
mod tests {
    mod table_move_format_rule {
        use super::super::*;
        use crate::table::format_transfer::{
            Scopes, after_steps, answers, context_of, decided, ids, kept_with, place, state_of, steps_of,
        };
        use crate::table::testing::condition;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn cond(id: &str, written: &str, color: &str) -> FormatRule {
            FormatRule::Condition(condition(id, written, color, None))
        }

        fn section(moved: Option<&Moved>, scope: FormatScope) -> Vec<String> {
            match moved {
                Some(Moved::Rules(moved)) => moved
                    .iter()
                    .find(|(each, _)| *each == scope)
                    .map(|(_, rules)| rules.iter().map(|rule| rule.id().to_owned()).collect())
                    .unwrap_or_default(),
                _ => vec![],
            }
        }

        #[test]
        fn moving_a_to_everywhere_leaves_the_collection_b_and_makes_everywhere_g_a_dropped_before_g_a_g() {
            let (a, b, g) =
                (cond("a", "{ a: 1 }", "red"), cond("b", "{ b: 1 }", "blue"), cond("g", "{ g: 1 }", "green"));
            let kept = kept_with(Scopes { collection: vec![a, b], global: vec![g], ..Scopes::default() }, &[]);
            let by_scope = rules_by_scope(&kept, &place());
            let last = moved_rules(&by_scope, "a", FormatScope::Global, &MovePlace::default());
            assert_eq!(section(last.as_ref(), FormatScope::Collection), ["b"]);
            assert_eq!(section(last.as_ref(), FormatScope::Global), ["g", "a"]);
            let beside = MovePlace { beside: Some("g".into()), ..MovePlace::default() };
            let before = moved_rules(&by_scope, "a", FormatScope::Global, &beside);
            assert_eq!(section(before.as_ref(), FormatScope::Global), ["a", "g"]);
            let outcome = decided(plan(
                &context_of("table.move-format-rule", state_of(kept.clone())),
                &answers(json!({ "args": { "id": "a", "to": "global" } })),
            ));
            let steps = steps_of(&outcome);
            assert_eq!(steps[0].text, "move a formatting rule from Local / shop / orders to everywhere");
            let after = rules_by_scope(&after_steps(&kept, &steps), &place());
            assert_eq!(ids(&after.collection), ["b"]);
            assert_eq!(ids(&after.global), ["g", "a"]);
        }

        #[test]
        fn copy_to_this_connection_leaves_the_collection_as_it_was_and_adds_a_rule_with_a_new_id_to_the_connection() {
            let (a, b) = (cond("a", "{ a: 1 }", "red"), cond("b", "{ b: 1 }", "blue"));
            let kept = kept_with(Scopes { collection: vec![a, b], ..Scopes::default() }, &[]);
            let outcome = decided(plan(
                &context_of("table.move-format-rule", state_of(kept.clone())),
                &answers(json!({ "args": { "id": "a", "to": "connection", "copy": true } })),
            ));
            let steps = steps_of(&outcome);
            assert_eq!(steps[0].text, "copy a formatting rule from Local / shop / orders to the connection Local");
            let after = rules_by_scope(&after_steps(&kept, &steps), &place());
            assert_eq!(ids(&after.collection), ["a", "b"]);
            assert_eq!(after.connection.len(), 1);
            assert_ne!(after.connection[0].id(), "a");
            let copy = to_json(&after.connection[0]);
            assert_eq!((&copy["condition"], &copy["color"]), (&json!("{ a: 1 }"), &json!("red")));
        }

        #[test]
        fn moving_a_rule_to_everywhere_colors_at_once_another_collection_s_table_that_has_its_field() {
            use crate::table::format_scopes::rules_in_order;
            use crate::table::format_table::table_format;
            use crate::table::format_transfer::NOW;
            use crate::table::testing::documents;
            use crate::table::types::TableCollection;
            let rule = cond("s", "{ status: \"failed\" }", "red");
            let kept = kept_with(Scopes { collection: vec![rule], ..Scopes::default() }, &[]);
            let outcome = decided(plan(
                &context_of("table.move-format-rule", state_of(kept.clone())),
                &answers(json!({ "args": { "id": "s", "to": "global" } })),
            ));
            let customers = TableCollection { collection: "customers".into(), ..place() };
            let in_order: Vec<FormatRule> = rules_in_order(&after_steps(&kept, &steps_of(&outcome)), &customers)
                .rules
                .into_iter()
                .map(|each| each.rule)
                .collect();
            let format = table_format(&in_order, &documents(&["{ status: \"failed\" }"]), false, NOW);
            assert_eq!(format.documents[0].row.as_ref().map(|row| row.color.name()), Some("red"));
        }

        #[test]
        fn moving_into_a_section_that_has_100_rules_is_refused_with_its_message_reordering_within_it_is_not() {
            let full: Vec<FormatRule> = (0..100).map(|index| cond(&format!("g{index}"), "{}", "gray")).collect();
            let kept = kept_with(
                Scopes { collection: vec![cond("a", "{ a: 1 }", "red")], global: full, ..Scopes::default() },
                &[],
            );
            let context = context_of("table.move-format-rule", state_of(kept));
            assert_eq!(
                to_json(&decided(plan(&context, &answers(json!({ "args": { "id": "a", "to": "global" } }))))),
                json!({
                    "kind": "refuse",
                    "code": "table.move-format-rule/too-many",
                    "message": "Everywhere keeps at most 100 formatting rules.",
                })
            );
            // The TypeScript reorders with `table.edit-format-rule`, not ported yet; a reorder within the full section
            // by this feature is not refused either.
            let reorder =
                decided(plan(&context, &answers(json!({ "args": { "id": "g5", "to": "global", "beside": "g3" } }))));
            assert_eq!(steps_of(&reorder)[0].text, "move a formatting rule from everywhere to everywhere");
        }
    }
}
