//! Feature: transfer.paste
//!
//! Copies what the tree clipboard holds, or what was dragged (`tree.drag`), to where it is pasted: a database to a
//! connection, collections, views and GridFS buckets to a database, on the same connection or on another. Each
//! collection is copied as `transfer.copy-collection` copies it, with its indexes and options, in a group of its own
//! (D31). Ported from Mongoster 0.12.0's `src/paste.ts › TreeClipboard.paste` and `src/copy.ts › pasteCollections`.

pub mod prepare;
pub mod reads;
pub mod steps;
pub mod summary;
pub mod text;

use self::prepare::{Prepared, Refusals, dragged_refusal, prepare, remaining};
use self::steps::{Pasting, paste_steps};
use crate::transfer::text::counted;
use crate::transfer::types::{BatchKind, insert_undo};
use crate::tree::paste_plan::PasteAction;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use serde_json::json;

fn refusals() -> Refusals {
    Refusals {
        verb: text::PASTE_BUTTON,
        empty: || refuse("transfer.paste/empty", text::EMPTY),
        source_removed: || refuse("transfer.paste/source-removed", text::SOURCE_REMOVED),
        no_destination: || refuse("transfer.paste/no-destination", text::NO_DESTINATION),
        read_only: |name| refuse("transfer.paste/read-only", text::read_only(name)),
        not_connected: |message| refuse("transfer.paste/not-connected", message),
        empty_database: |database| refuse("transfer.paste/empty-database", text::empty_database(database)),
        nothing_left: |place| refuse("transfer.paste/nothing-left", text::nothing_left_at(place)),
    }
}

/// The paste of a prepared paste, as `steps` plans it.
#[must_use]
pub fn pasting(prepared: &Prepared, whole: bool) -> Pasting<'_> {
    Pasting {
        source: prepared.source.saved.id.clone(),
        source_database: prepared.source_database.clone(),
        destination: prepared.destination.saved.id.clone(),
        destination_name: prepared.destination.saved.name.clone(),
        database: prepared.database.clone(),
        listed: &prepared.listed,
        details: &prepared.details,
        items: prepared.items.clone(),
        whole,
    }
}

/// The lines of the confirmation: the names, the collections, the views, what is skipped, the mode, what is dropped.
#[must_use]
pub fn confirmation_lines(prepared: &Prepared, pasting: &Pasting<'_>) -> Vec<String> {
    let written = pasting.written();
    let pairs: Vec<(String, String)> = written.iter().map(|item| (item.source.clone(), item.target.clone())).collect();
    let collections: Vec<_> = written.iter().filter(|item| !item.view).collect();
    let views = written.len() - collections.len();
    let documents: f64 = collections.iter().map(|item| pasting.count_of(item)).sum();
    let mut lines = vec![text::names_line(&pairs)];
    if !collections.is_empty() {
        lines.push(text::collections_line(collections.len(), documents));
    }
    if views > 0 {
        lines.push(text::views_line(views));
    }
    let skipped = prepared.items.iter().filter(|item| matches!(item.action, PasteAction::Skip { .. })).count();
    if skipped > 0 {
        lines.push(text::skipped_line(skipped));
    }
    if written.iter().any(|item| item.action == PasteAction::Append) {
        lines.push(text::APPEND_LINE.to_owned());
    }
    if written.iter().any(|item| item.action == PasteAction::Replace) {
        lines.push(text::REPLACE_LINE.to_owned());
    }
    let dropped: Vec<String> =
        written.iter().filter(|item| item.action == PasteAction::Drop).map(|item| item.target.clone()).collect();
    if !dropped.is_empty() {
        lines.push(text::dropped_line(&dropped));
    }
    lines
}

/// One operation of the undo history per collection created or appended to; none for a dropped or replaced one, nor
/// for a view.
fn paste_undo(context: &Context, prepared: &Prepared, pasting: &Pasting<'_>) -> Decided<Undo> {
    let mut kept: Vec<Json> = Vec::new();
    let mut cannot: Option<String> = None;
    for item in pasting.written().into_iter().filter(|item| !item.view) {
        let kind = match item.action {
            PasteAction::Create | PasteAction::Append => BatchKind::Inserted,
            PasteAction::Replace => BatchKind::Replaced,
            PasteAction::Drop | PasteAction::Skip { .. } => continue,
        };
        let title = text::undo_title(&prepared.source.saved.name, &prepared.source_database, &item.source);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = pasting.count_of(item) as usize;
        match insert_undo(context, &prepared.destination, count, &pasting.to(item), &title, Some(kind))? {
            Undo::Keeps { keeps } => kept.push(keeps),
            Undo::Cannot { cannot: why } => cannot = cannot.or(Some(why)),
        }
    }
    if kept.is_empty() {
        return Ok(Undo::Cannot { cannot: cannot.unwrap_or_else(|| text::CANNOT_UNDO.to_owned()) });
    }
    Ok(Undo::Keeps { keeps: json!({ "kind": "per-collection", "operations": kept }) })
}

/// The next copied database, asked for once this one is pasted.
#[must_use]
pub fn next_database(context: &Context, prepared: &Prepared, feature: &str) -> Option<After> {
    remaining(&prepared.clipboard).map(|rest| After::Start {
        feature: FeatureId::from(feature),
        target: context.target.clone(),
        args: Some(json!({ "dragged": rest })),
    })
}

fn paste_plan(context: &Context, prepared: &Prepared) -> Decided<Plan> {
    let pasting = pasting(prepared, false);
    let place = format!("{} › {}", prepared.destination.saved.name, prepared.database);
    let written = pasting.written();
    let names: Vec<String> = written.iter().map(|item| item.source.clone()).collect();
    let what = text::what(&prepared.source_database, &names, prepared.whole);
    let mut lines = vec![text::confirm(text::PASTE_BUTTON, &what, &prepared.source.saved.name, &place)];
    lines.extend(confirmation_lines(prepared, &pasting));
    let undo = paste_undo(context, prepared, &pasting)?;
    if let Undo::Cannot { cannot } = &undo {
        lines.push(cannot.clone());
    }
    let drops = written.iter().any(|item| item.action == PasteAction::Drop);
    let danger = if drops {
        Danger::Destructive {
            text: lines.join("\n"),
            button: text::PASTE_BUTTON.to_owned(),
            name: prepared.database.clone(),
        }
    } else {
        Danger::Confirm { text: lines.join("\n"), button: text::PASTE_BUTTON.to_owned() }
    };
    let documents: f64 = written.iter().filter(|item| !item.view).map(|item| pasting.count_of(item)).sum();
    let mut after = vec![After::Refresh { connection: Some(prepared.destination.saved.id.clone()) }];
    after.extend(next_database(context, prepared, "transfer.paste"));
    Ok(Plan {
        title: text::confirm(text::PASTE_BUTTON, &what, &prepared.source.saved.name, &place).replace('?', ""),
        steps: paste_steps(context, &pasting),
        danger,
        touches: Some(counted(documents, "document", None)),
        undo,
        publishes: true,
        after,
    })
}

/// Feature: transfer.paste — what the tree clipboard holds, or what was dragged, pasted where the target is.
///
/// # Errors
/// When a setting of the undo history is not declared, which the schema rules out.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(refused) = dragged_refusal(answers) {
        return Ok(refused);
    }
    match prepare(context, answers, &refusals()) {
        Err(outcome) => Ok(outcome),
        Ok(prepared) => Ok(run(paste_plan(context, &prepared)?)),
    }
}

/// `transfer.paste`.
pub const FEATURE: OperationFeature = OperationFeature { id: "transfer.paste", plan };

#[cfg(test)]
pub(crate) mod tests;
