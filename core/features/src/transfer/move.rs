//! Feature: transfer.move
//!
//! **Paste** of what was cut (`tree.cut`): collections, views and buckets to another database, a database to another
//! connection or name, leaving nothing where they were. On the same connection the server renames each collection
//! (`renameCollection`), which copies no document; otherwise, and for what the server cannot rename, each is copied as
//! `transfer.paste` copies it, then dropped where it was, only when its copy wrote every document. Ported from Mongoster
//! 0.12.0's `src/paste.ts › TreeClipboard.paste` with a move and `src/copy.ts › pasteCollections` with `MoveOptions`.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use super::paste::prepare::{HIDDEN_DATABASES, Prepared, Refusals, clipboard_of, prepare};
use super::paste::steps::{Pasting, item_steps};
use super::paste::text::{self, move_text};
use super::paste::{confirmation_lines, next_database, pasting};
use super::types::{Namespace, drop_step};
use crate::runner::step_text::{StepToWrite, step_text};
use crate::tree::copy::empty_step;
use crate::tree::paste_plan::{Holds, PasteAction, PasteItem};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Danger, Decided, EngineStep, OperationFeature, Outcome, Plan, Step, Undo, refuse,
    run,
};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;

fn refusals() -> Refusals {
    Refusals {
        verb: text::MOVE_BUTTON,
        empty: || refuse("transfer.move/empty", text::EMPTY),
        source_removed: || refuse("transfer.move/source-removed", text::SOURCE_REMOVED),
        no_destination: || refuse("transfer.move/no-destination", text::NO_DESTINATION),
        read_only: |name| refuse("transfer.move/read-only", move_text::read_only_to(name)),
        not_connected: |message| refuse("transfer.move/not-connected", message),
        empty_database: |database| refuse("transfer.move/empty-database", text::empty_database(database)),
        nothing_left: |place| refuse("transfer.move/nothing-left", text::nothing_left_at(place)),
    }
}

/// What is refused before anything is asked: a read-only source, a database of the server, the same place.
fn refused_first(context: &Context, answers: &Answers) -> Option<Outcome> {
    let clipboard = clipboard_of(context, answers)?;
    let source = saved_connection(&context.state.connections, &clipboard.connection)?;
    if source.saved.read_only {
        return Some(refuse("transfer.move/read-only", move_text::read_only_from(&source.saved.name)));
    }
    match &clipboard.holds {
        Holds::Databases { databases } => databases
            .iter()
            .find(|database| HIDDEN_DATABASES.contains(&database.as_str()))
            .map(|database| refuse("transfer.move/server-database", move_text::server_database(database))),
        Holds::Collections { database, collections } => {
            let on = match &context.target {
                Target::Database { connection, database } | Target::Collection { connection, database, .. } => {
                    (connection, database)
                }
                _ => return None,
            };
            let names: Vec<&str> =
                collections.iter().map(|each| each.bucket.as_deref().unwrap_or(&each.name)).collect();
            let mut names = names;
            names.dedup();
            (*on.0 == clipboard.connection && on.1 == database).then(|| {
                let text = move_text::same_place(&names.join(", "), &source.saved.name, database);
                refuse("transfer.move/same-place", text)
            })
        }
    }
}

fn grouped(step: Step, group: &str) -> Step {
    let mut step = step;
    match &mut step {
        Step::Engine(step) => step.group = Some(group.to_owned()),
        Step::App(step) => step.group = Some(group.to_owned()),
        Step::File(step) => step.group = Some(group.to_owned()),
    }
    step
}

fn app(action: &str, args: serde_json::Value, step_text: String) -> Step {
    Step::App(AppStep { text: step_text, on_failure: None, group: None, action: action.to_owned(), args })
}

/// `db.adminCommand({ renameCollection: "shop.people", to: "crm.people", dropTarget: false })`.
fn rename_step(context: &Context, from: &Namespace, to: &Namespace, drop_target: bool) -> Step {
    let command = json!({
        "renameCollection": format!("{}.{}", from.database, from.collection),
        "to": format!("{}.{}", to.database, to.collection),
        "dropTarget": drop_target,
    });
    let request = EngineRequest::Mongodb(MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![command],
        limit: None,
        time_limit_ms: None,
        session: None,
    });
    let written = step_text(StepToWrite::Engine(&request), Some(&context.target));
    let step_text = written.replacen(r#"db.getSiblingDB("admin").runCommand("#, "db.adminCommand(", 1);
    Step::Engine(EngineStep {
        text: step_text,
        on_failure: None,
        group: None,
        connection: to.connection.clone(),
        request,
        writes: true,
        fed: None,
    })
}

/// Whether the server renames an item: a collection new in the destination or replacing a dropped one, on the same
/// connection, but a time series collection.
fn renamed(prepared: &Prepared, pasting: &Pasting<'_>, item: &PasteItem) -> bool {
    let timeseries = pasting.listed_of(item).is_some_and(|listed| listed.type_ == "timeseries");
    prepared.source.saved.id == prepared.destination.saved.id
        && !item.view
        && !timeseries
        && matches!(item.action, PasteAction::Create | PasteAction::Drop)
}

/// The steps of one item, in its group: renamed by the server, or copied then dropped where it was; then what Datardo
/// keeps for it follows it.
fn item_moves(context: &Context, prepared: &Prepared, pasting: &Pasting<'_>, item: &PasteItem) -> Vec<Step> {
    let (from, to) = (pasting.from(item), pasting.to(item));
    let group = item.target.as_str();
    let mut steps = if renamed(prepared, pasting, item) {
        vec![grouped(rename_step(context, &from, &to, item.action == PasteAction::Drop), group)]
    } else {
        let mut copied = item_steps(context, pasting, item);
        copied.push(grouped(Step::Engine(drop_step(&from, &context.target)), group));
        copied
    };
    if !prepared.whole {
        let args = json!({ "from": from, "to": to });
        let kept = move_text::kept(
            &format!("{}.{}", from.database, from.collection),
            &format!("{}.{}", to.database, to.collection),
        );
        steps.push(grouped(app("transfer.move-kept", args, kept), group));
    }
    steps
}

/// The steps after the items of a database moved whole: dropped when only `system.` collections are left, and what
/// Datardo keeps for it moved.
fn database_steps(prepared: &Prepared) -> Vec<Step> {
    let (source, database) = (&prepared.source.saved.id, &prepared.source_database);
    let to = json!({ "connection": prepared.destination.saved.id, "database": prepared.database });
    vec![
        app(
            "transfer.drop-emptied-database",
            json!({ "connection": source, "database": database }),
            move_text::drop_database(database),
        ),
        app(
            "transfer.move-database-kept",
            json!({ "from": { "connection": source, "database": database }, "to": to }),
            move_text::kept(database, &prepared.database),
        ),
    ]
}

/// The steps of a move: each item renamed or copied then dropped, in its group; then, for a database moved whole, its
/// drop once empty and what Datardo keeps for it (`manage.rename-database` takes them too).
#[must_use]
pub fn move_steps(context: &Context, prepared: &Prepared, pasting: &Pasting<'_>) -> Vec<Step> {
    let mut steps: Vec<Step> =
        pasting.written().iter().flat_map(|item| item_moves(context, prepared, pasting, item)).collect();
    if prepared.whole {
        steps.extend(database_steps(prepared));
    }
    steps
}

/// The documents of the collections moved, as the confirmation counts them.
#[must_use]
pub fn touched(pasting: &Pasting<'_>) -> String {
    let documents: f64 = pasting.written().iter().filter(|item| !item.view).map(|item| pasting.count_of(item)).sum();
    crate::transfer::text::counted(documents, "document", None)
}

fn move_plan(context: &Context, prepared: &Prepared) -> Plan {
    let pasting = pasting(prepared, true);
    let place = format!("{} › {}", prepared.destination.saved.name, prepared.database);
    let written = pasting.written();
    let names: Vec<String> = written.iter().map(|item| item.source.clone()).collect();
    let what = text::what(&prepared.source_database, &names, prepared.whole);
    let question = text::confirm(text::MOVE_BUTTON, &what, &prepared.source.saved.name, &place);
    let mut lines = vec![question.clone()];
    lines.extend(confirmation_lines(prepared, &pasting));
    let same = prepared.source.saved.id == prepared.destination.saved.id;
    lines.push(if same {
        move_text::SAME_CONNECTION.to_owned()
    } else {
        move_text::other_connection(&format!("{} › {}", prepared.source.saved.name, prepared.source_database))
    });
    lines.push(move_text::TABS_CLOSED.to_owned());
    let mut steps = move_steps(context, prepared, &pasting);
    steps.push(empty_step(&prepared.clipboard));
    let danger = if written.iter().any(|item| item.action == PasteAction::Drop) {
        Danger::Destructive {
            text: lines.join("\n"),
            button: text::MOVE_BUTTON.to_owned(),
            name: prepared.database.clone(),
        }
    } else {
        Danger::Confirm { text: lines.join("\n"), button: text::MOVE_BUTTON.to_owned() }
    };
    let mut after = vec![
        After::Refresh { connection: Some(prepared.destination.saved.id.clone()) },
        After::Refresh { connection: Some(prepared.source.saved.id.clone()) },
    ];
    after.extend(next_database(context, prepared, "transfer.move"));
    Plan {
        title: question.replace('?', ""),
        steps,
        danger,
        touches: Some(touched(&pasting)),
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO_MOVE.to_owned() },
        publishes: true,
        after,
    }
}

/// Feature: transfer.move — what was cut moved where the target is.
///
/// # Errors
/// Never: a move records nothing in the undo history.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(refused) = refused_first(context, answers) {
        return Ok(refused);
    }
    let prepared = match prepare(context, answers, &refusals()) {
        Err(outcome) => return Ok(outcome),
        Ok(prepared) => prepared,
    };
    if prepared.source.saved.id == prepared.destination.saved.id && prepared.source_database == prepared.database {
        let names: Vec<String> = prepared.clipboard.names();
        let text = move_text::same_place(&names.join(", "), &prepared.source.saved.name, &prepared.database);
        return Ok(refuse("transfer.move/same-place", text));
    }
    Ok(run(move_plan(context, &prepared)))
}

/// `transfer.move`.
pub const FEATURE: OperationFeature = OperationFeature { id: "transfer.move", plan };

#[cfg(test)]
#[path = "move_tests.rs"]
mod transfer_move;
