//! Ported from `src/features/structure/model/apply-plan.ts`
//! What `structure.apply` says before it runs: which steps of the chosen differences run, how many of each command,
//! which collections lose their documents, and the lines of its confirmation. Ported from Mongoster's
//! `src/structurePanel.ts › apply`, `describe` and `src/shared/structure.ts › planSummary`.

use super::commands::{command_request, command_text, operation_type};
use super::order::{difference_name, order_for_script};
use crate::structure::text::apply;
use crate::structure::types::{StructureDifference, StructureOperation, StructureStep};
use datardo_shared::feature::EngineStep;
use datardo_shared::ids::ConnectionId;
use serde::{Deserialize, Serialize};

/// How the steps of the chosen differences divide: those that drop nothing, those that drop something, notes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCounts {
    /// The steps with a command that drop nothing.
    pub changes: u64,
    /// The steps with a command that drop something.
    pub drops: u64,
    /// The differences whose steps are only notes: no command can apply them.
    pub left_out: u64,
}

fn count(items: impl Iterator<Item = bool>) -> u64 {
    items.fold(0, |total, item| total + u64::from(item))
}

/// The counts of the steps of some differences.
#[must_use]
pub fn step_counts(differences: &[StructureDifference]) -> StepCounts {
    let steps = || differences.iter().flat_map(|difference| difference.steps.iter());
    StepCounts {
        changes: count(steps().map(|step| step.operation.is_some() && !step.destructive)),
        drops: count(steps().map(|step| step.operation.is_some() && step.destructive)),
        left_out: count(
            differences.iter().map(|difference| difference.steps.iter().all(|step| step.operation.is_none())),
        ),
    }
}

/// `createIndex ×2, collMod`: the commands of the steps that drop something or not, in the order of the script.
#[must_use]
pub fn commands_text(differences: &[StructureDifference], destructive: bool) -> String {
    let mut counts: Vec<(&'static str, u64)> = Vec::new();
    for step in order_for_script(differences).into_iter().flat_map(|difference| difference.steps.iter()) {
        let Some(operation) = &step.operation else {
            continue;
        };
        if step.destructive != destructive {
            continue;
        }
        let name = operation_type(operation);
        match counts.iter_mut().find(|(command, _)| *command == name) {
            Some((_, count)) => *count += 1,
            None => counts.push((name, 1)),
        }
    }
    counts
        .into_iter()
        .map(|(command, count)| if count == 1 { command.to_owned() } else { format!("{command} ×{count}") })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A step of a difference that runs: its operation, and the difference it belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RunningStep<'a> {
    /// The difference.
    pub difference: &'a StructureDifference,
    /// The operation.
    pub operation: &'a StructureOperation,
}

fn runs(step: &StructureStep, drops: bool) -> Option<&StructureOperation> {
    step.operation.as_ref().filter(|_| drops || !step.destructive)
}

/// The steps that run, in the order of the script, without those that drop something when drops are left out.
#[must_use]
pub fn running_steps(differences: &[StructureDifference], drops: bool) -> Vec<RunningStep<'_>> {
    order_for_script(differences)
        .into_iter()
        .flat_map(|difference| {
            difference
                .steps
                .iter()
                .filter_map(move |step| runs(step, drops).map(|operation| RunningStep { difference, operation }))
        })
        .collect()
}

/// The collections a running step drops with their documents, in order, once each.
#[must_use]
pub fn dropped_collections(steps: &[RunningStep<'_>]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for step in steps {
        if let StructureOperation::Drop { collection, drops_documents: true } = step.operation
            && !names.contains(collection)
        {
            names.push(collection.clone());
        }
    }
    names
}

/// The engine step of a running step on the right database: sent as a command, shown as the script writes it.
#[must_use]
pub fn engine_step(step: &RunningStep<'_>, connection: &ConnectionId, database: &str) -> EngineStep {
    EngineStep {
        text: command_text(step.operation, database),
        on_failure: None,
        // A step that fails stops the remaining steps of its difference only, because they need it (D31).
        group: Some(difference_name(step.difference)),
        connection: connection.clone(),
        request: command_request(step.operation, database),
        writes: true,
        fed: None,
    }
}

/// The lines under the question of the confirmation.
#[must_use]
pub fn confirmation_lines(differences: &[StructureDifference], drops: bool, lost: &[String]) -> Vec<String> {
    let counts = step_counts(differences);
    let mut lines: Vec<String> = Vec::new();
    if counts.changes > 0 {
        lines.push(apply::changes(counts.changes, &commands_text(differences, false)));
    }
    if drops && counts.drops > 0 {
        lines.push(apply::drops(counts.drops, &commands_text(differences, true)));
    }
    if counts.left_out > 0 {
        lines.push(apply::left_out(counts.left_out));
    }
    lines.extend(lost.iter().cloned());
    lines.push(apply::ALWAYS.to_owned());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, case, case_names, differences};
    use datardo_shared::feature::Step;

    #[test]
    fn plans_the_steps_of_apply_as_the_typescript_did() {
        let connection = ConnectionId::from("c-prod");
        for name in case_names() {
            let expected = case(name);
            let differences = differences(name);
            assert_json(&step_counts(&differences), &expected["counts"], name);
            assert_eq!(commands_text(&differences, false), expected["commands"], "{name}");
            assert_eq!(commands_text(&differences, true), expected["drops"], "{name}");
            let lost = dropped_collections(&running_steps(&differences, true));
            assert_json(&lost, &expected["lost"], name);
            assert_json(&confirmation_lines(&differences, false, &[]), &expected["confirmation"], name);
            assert_json(&confirmation_lines(&differences, true, &lost), &expected["confirmationWithDrops"], name);
            for (drops, key) in [(false, "steps"), (true, "stepsWithDrops")] {
                let steps: Vec<Step> = running_steps(&differences, drops)
                    .iter()
                    .map(|step| Step::Engine(engine_step(step, &connection, "shop")))
                    .collect();
                // The fields of an engine step are in the order of the Rust type: compared as values.
                assert_eq!(datardo_shared::json::to_json(&steps), expected[key], "{name} {key}");
            }
        }
    }
}
