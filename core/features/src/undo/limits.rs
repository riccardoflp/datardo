//! Ported from `src/features/undo/limits.ts`
//! Feature: undo.limits — the undo history keeps at most a size, an age and a number of operations, deleting the
//! oldest first, so that its folder stays small. It runs when Datardo starts, after each operation is saved and when
//! a `datardo.undo` setting changes.

use super::prune_order::{DAY_MS, kept_operations};
use super::record::entry_file_name;
use super::state::history::undo_of;
use super::text::remove_text;
use super::types::{UndoEntry, app_step, arguments_of, fields_of, undo_settings};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

/// How `undo/index.json` was found at start, as the storage tells it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IndexFound {
    /// There was none.
    Missing,
    /// Of this version.
    Current,
    /// Of an older version.
    Older,
    /// Written by a newer Datardo.
    Newer,
    /// It could not be read.
    Damaged,
}

/// A file of the folder of the undo history, as the main process lists it at start.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FolderFile {
    /// Its name.
    pub name: String,
    /// When it was last written, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
}

/// What the main process looked up at start, given as `answers.start` or as `start` of the arguments it starts the
/// feature with: how the index was found, the files of the folder, and whether an index set aside as damaged is still
/// in the folder.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartFacts {
    /// How the index was found.
    pub index: IndexFound,
    /// The files of the folder.
    pub files: Vec<FolderFile>,
    /// Whether an index set aside as damaged is still in the folder.
    pub damaged_before: bool,
}

/// The facts at start from what the main process gave; none when it is not the start.
#[must_use]
pub fn start_facts_of(value: &Json) -> Option<StartFacts> {
    let fields = fields_of(value);
    let index = match fields.get("index").and_then(Json::as_str)? {
        "missing" => IndexFound::Missing,
        "current" => IndexFound::Current,
        "older" => IndexFound::Older,
        "newer" => IndexFound::Newer,
        "damaged" => IndexFound::Damaged,
        _ => return None,
    };
    let files = fields
        .get("files")
        .and_then(Json::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(|each| {
                    let file = fields_of(each);
                    Some(FolderFile { name: file.get("name")?.as_str()?.to_owned(), time: file.get("time")?.as_f64()? })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(StartFacts { index, files, damaged_before: fields.get("damagedBefore") == Some(&Json::Bool(true)) })
}

/// Whether an operation has a file: one not undone, with a size.
fn has_file(entry: &UndoEntry) -> bool {
    entry.undone.is_none() && entry.size > 0
}

/// The operations whose file is missing at start; undone ones have no file and stay.
#[must_use]
pub fn missing_files<'a>(entries: &'a [UndoEntry], files: &[FolderFile]) -> Vec<&'a UndoEntry> {
    let names: HashSet<&str> = files.iter().map(|each| each.name.as_str()).collect();
    entries.iter().filter(|entry| has_file(entry) && !names.contains(entry_file_name(&entry.id).as_str())).collect()
}

/// The files of the folder that belong to no operation. After an index was set aside as damaged, only those older
/// than `datardo.undo.maxDays` are, so that an index put back by hand finds its files (data.md, "Versions"; RS4).
#[must_use]
pub fn orphan_files<'a>(entries: &[UndoEntry], start: &'a StartFacts, now: f64, max_days: f64) -> Vec<&'a FolderFile> {
    let known: HashSet<String> = entries.iter().map(|each| entry_file_name(&each.id)).collect();
    let cutoff = now - max_days * DAY_MS;
    start
        .files
        .iter()
        .filter(|file| {
            file.name.ends_with(".json.gz")
                && !known.contains(&file.name)
                && (!start.damaged_before || file.time < cutoff)
        })
        .collect()
}

/// Feature: undo.limits — the operations beyond the limits, and at start those whose file is missing and the files
/// that belong to no operation. An index that could not be read, or was written by a newer Datardo, deletes nothing
/// (RS4).
///
/// # Errors
/// When a `datardo.undo` setting is not declared, which a test rules out.
#[allow(clippy::cast_precision_loss)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let undo = undo_of(&context.state);
    let start = answers.get("start").or_else(|| arguments_of(answers).get("start")).and_then(start_facts_of);
    let settings = undo_settings(&context.state.settings)?;
    let mut steps: Vec<Step> = Vec::new();
    let index = start.as_ref().map(|start| start.index);
    if !undo.writable || index == Some(IndexFound::Damaged) || index == Some(IndexFound::Newer) {
        return Ok(run(limits_plan(steps)));
    }
    let missing = start.as_ref().map(|start| missing_files(&undo.entries, &start.files)).unwrap_or_default();
    if !missing.is_empty() {
        let ids: Vec<_> = missing.iter().map(|each| each.id.clone()).collect();
        let count = ids.len() as f64;
        steps.push(app_step("undo.prune", json!({ "operations": ids }), remove_text::missing_file_step(count)));
    }
    let gone: HashSet<_> = missing.iter().map(|each| each.id.clone()).collect();
    let left: Vec<UndoEntry> = undo.entries.iter().filter(|each| !gone.contains(&each.id)).cloned().collect();
    let kept: HashSet<_> =
        kept_operations(&left, context.now, &settings.prune_limits()).into_iter().map(|each| each.id).collect();
    let beyond: Vec<_> = left.iter().filter(|each| !kept.contains(&each.id)).map(|each| each.id.clone()).collect();
    if !beyond.is_empty() {
        let count = beyond.len() as f64;
        steps.push(app_step("undo.prune", json!({ "operations": beyond }), remove_text::prune_step(count)));
    }
    let orphans = start
        .as_ref()
        .map(|start| orphan_files(&undo.entries, start, context.now, settings.max_days))
        .unwrap_or_default();
    if !orphans.is_empty() {
        let files: Vec<&str> = orphans.iter().map(|each| each.name.as_str()).collect();
        let count = files.len() as f64;
        steps.push(app_step("undo.delete-files", json!({ "files": files }), remove_text::orphan_step(count)));
    }
    Ok(run(limits_plan(steps)))
}

/// Feature: undo.limits.
pub const LIMITS: OperationFeature = OperationFeature { id: "undo.limits", plan };

fn limits_plan(steps: Vec<Step>) -> Plan {
    Plan {
        title: remove_text::LIMITS_TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: remove_text::CANNOT_UNDO_CLEAR.to_owned() },
        publishes: false,
        after: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::testing::{
        NOW, app_state_with, cache, context_of, entry, key_entry, local, plan_of, undo_with, with_settings,
    };
    use crate::undo::types::MEGABYTE;
    use datardo_shared::state::undo::initial_undo_state;
    use datardo_shared::target::Target;

    fn operations(count: usize, make: fn(&Json) -> UndoEntry, from: usize) -> Vec<UndoEntry> {
        (0..count)
            .map(|index| {
                #[allow(clippy::cast_precision_loss)]
                let time = NOW - ((from + index + 1) as f64) * 1000.0;
                make(&json!({ "id": format!("op-{}", from + index), "time": time, "size": 1024 }))
            })
            .collect()
    }

    fn limits(entries: Vec<UndoEntry>, stored: &Json, start: Option<Json>) -> Decided<Outcome> {
        let state = with_settings(app_state_with(undo_with(entries), &[local(), cache()]), stored);
        let mut answers = Answers::new();
        if let Some(start) = start {
            answers.insert("start".to_owned(), start);
        }
        plan(&context_of("undo.limits", state, NOW, Target::App), &answers)
    }

    /// The app steps of the plan, as `{ action, args }`.
    fn actions(outcome: Decided<Outcome>) -> Json {
        let steps: Vec<Json> = plan_of(outcome)
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::App(step) => Some(json!({ "action": step.action, "args": step.args })),
                _ => None,
            })
            .collect();
        Json::Array(steps)
    }

    mod undo_limits {
        use super::*;

        #[test]
        fn drops_the_oldest_with_the_201st_operation() {
            assert_eq!(
                actions(limits(operations(201, entry, 0), &json!({}), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-200"] } }])
            );
        }

        #[test]
        fn drops_an_operation_older_than_7_days() {
            let old = entry(&json!({ "id": "op-old", "time": NOW - 8.0 * DAY_MS }));
            assert_eq!(
                actions(limits(vec![entry(&json!({})), old], &json!({}), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-old"] } }])
            );
        }

        #[test]
        fn keeps_the_newest_10_at_once_when_datardo_undo_max_operations_is_lowered_to_10() {
            assert_eq!(
                actions(limits(operations(12, entry, 0), &json!({ "datardo.undo.maxOperations": 10 }), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-10", "op-11"] } }])
            );
        }

        #[test]
        fn drops_at_start_the_operations_whose_file_is_missing_keeps_undone_ones_and_deletes_files_with_no_operation() {
            let present = entry(&json!({ "id": "op-a" }));
            let lost = entry(&json!({ "id": "op-b" }));
            let undone = entry(&json!({ "id": "op-c", "undone": NOW - 10.0, "size": 0 }));
            let start = json!({
                "index": "current",
                "damagedBefore": false,
                "files": [
                    { "name": "op-a.json.gz", "time": NOW - DAY_MS },
                    { "name": "op-z.json.gz", "time": NOW - DAY_MS },
                ],
            });
            assert_eq!(
                actions(limits(vec![present, lost, undone], &json!({}), Some(start))),
                json!([
                    { "action": "undo.prune", "args": { "operations": ["op-b"] } },
                    { "action": "undo.delete-files", "args": { "files": ["op-z.json.gz"] } },
                ])
            );
        }

        #[test]
        fn deletes_nothing_at_start_when_the_index_was_damaged_or_newer_and_only_old_orphans_after_a_damaged_one_rs4() {
            let files = json!([
                { "name": "op-new.json.gz", "time": NOW - DAY_MS },
                { "name": "op-old.json.gz", "time": NOW - 8.0 * DAY_MS },
            ]);
            let damaged = json!({ "index": "damaged", "damagedBefore": true, "files": files });
            assert!(plan_of(limits(vec![], &json!({}), Some(damaged))).steps.is_empty());
            let newer = json!({ "index": "newer", "damagedBefore": false, "files": files });
            assert!(plan_of(limits(vec![entry(&json!({}))], &json!({}), Some(newer))).steps.is_empty());
            let current = json!({ "index": "current", "damagedBefore": true, "files": files });
            assert_eq!(
                actions(limits(vec![], &json!({}), Some(current))),
                json!([{ "action": "undo.delete-files", "args": { "files": ["op-old.json.gz"] } }])
            );
        }

        #[test]
        fn counts_undone_operations_towards_the_number_and_the_days_with_no_size() {
            let mut all = operations(199, entry, 0);
            all.push(entry(&json!({ "id": "op-u", "time": NOW - 500_000.0, "undone": NOW, "size": 0 })));
            all.push(entry(&json!({ "id": "op-x", "time": NOW - 600_000.0 })));
            assert_eq!(
                actions(limits(all, &json!({}), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-x"] } }])
            );
        }

        #[test]
        fn drops_alone_an_operation_whose_file_is_larger_than_datardo_undo_max_size_mb_and_keeps_the_older_ones() {
            let mut all = vec![entry(&json!({ "id": "op-big", "time": NOW - 10.0, "size": 2 * 1024 * 1024 }))];
            all.extend(operations(3, entry, 0));
            assert_eq!(
                actions(limits(all, &json!({ "datardo.undo.maxSizeMb": 1 }), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-big"] } }])
            );
        }

        #[test]
        fn counts_datardo_undo_max_size_mb_set_to_5_or_to_text_as_100() {
            for value in [json!(-5), json!("ten")] {
                let state = with_settings(
                    app_state_with(initial_undo_state(), &[local()]),
                    &json!({ "datardo.undo.maxSizeMb": value }),
                );
                assert_eq!(undo_settings(&state.settings).map(|settings| settings.max_bytes), Ok(100.0 * MEGABYTE));
            }
        }

        #[test]
        fn shares_the_limits_between_documents_and_keys_150_and_51_drop_the_oldest_of_the_201() {
            let mut all = operations(150, entry, 0);
            all.extend(operations(51, key_entry, 150));
            assert_eq!(
                actions(limits(all, &json!({}), None)),
                json!([{ "action": "undo.prune", "args": { "operations": ["op-200"] } }])
            );
        }
    }
}
