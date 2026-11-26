//! Ported from `src/features/document/write/undo-note.ts`
//! Whether a write of the document area will be recorded in the undo history, known before its confirmation, and the
//! `undo` of its plan. The rules are those of `undo.note` (M11), which is written beside this area: until the two are
//! merged this module applies them itself, and is then replaced by a call to `undo_note`.
//!
//! A write that will not be recorded says why in its `undo` (`{ cannot: <the line> }`), so that its confirmation
//! carries the line of `undo.note` and nothing is kept for it; one that will be recorded names what to keep.

use super::super::text;
use super::super::types::{DocumentPlace, KeptCollection, KeptDocuments, kept_collection};
use crate::settings::read::setting;
use datardo_shared::feature::{Failure, Undo};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::settings::SettingsState;
use serde::{Deserialize, Serialize};

/// Why a write will not be recorded, as `undo.note` names it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotRecordedReason {
    /// The undo history is off.
    Off,
    /// The undo history is off for the connection.
    OffForConnection,
    /// The write keeps more documents than the undo history keeps for one operation.
    OverLimit,
}

/// Whether a write will be recorded, why not, and the line its confirmation shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct UndoNote {
    /// Whether it will be recorded.
    pub recorded: bool,
    /// Why not, when it will not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<NotRecordedReason>,
    /// The line its confirmation shows.
    pub line: String,
}

/// The number of documents what is kept announces.
#[must_use]
pub fn kept_count(kept: &KeptDocuments) -> f64 {
    match kept {
        KeptDocuments::Filter { count, .. }
        | KeptDocuments::Ids { count, .. }
        | KeptDocuments::Inserted { count, .. } => *count,
    }
}

/// What the undo history keeps of a write to documents with given `_id`s: `{ kind: 'ids', ...keptCollection(place),
/// ids, count }`.
#[must_use]
pub fn kept_ids(place: &DocumentPlace, ids: Vec<Json>, count: f64) -> KeptDocuments {
    let KeptCollection { connection, database, collection } = kept_collection(place);
    KeptDocuments::Ids { connection, database, collection, ids, count }
}

/// What the undo history keeps of a write to the documents matching a filter: `{ kind: 'filter',
/// ...keptCollection(place), filter, count }`.
#[must_use]
pub fn kept_filter(place: &DocumentPlace, filter: Json, count: f64) -> KeptDocuments {
    let KeptCollection { connection, database, collection } = kept_collection(place);
    KeptDocuments::Filter { connection, database, collection, filter, written: None, count }
}

/// What the undo history keeps of an insert: `{ kind: 'inserted', ...keptCollection(place), ids, count }`.
#[must_use]
pub fn kept_inserted(place: &DocumentPlace, ids: Vec<Json>, count: f64) -> KeptDocuments {
    let KeptCollection { connection, database, collection } = kept_collection(place);
    KeptDocuments::Inserted { connection, database, collection, ids, count }
}

/// The note of a write that keeps `kept`, through the connection of `place`, with the settings as they are.
///
/// # Errors
/// When a setting of the undo history is not declared, which the schema Datardo is built with rules out.
pub fn undo_note_of(
    place: &DocumentPlace,
    settings: &SettingsState,
    kept: &KeptDocuments,
) -> Result<UndoNote, Failure> {
    let not_recorded = |why: NotRecordedReason, line: String| UndoNote { recorded: false, why: Some(why), line };
    if setting(settings, "datardo.undo.enabled")?.as_bool() != Some(true) {
        return Ok(not_recorded(NotRecordedReason::Off, text::undo::OFF.to_owned()));
    }
    if !place.keeps_undo {
        return Ok(not_recorded(NotRecordedReason::OffForConnection, text::undo::OFF.to_owned()));
    }
    let most = setting(settings, "datardo.undo.maxDocumentsPerOperation")?.as_number().unwrap_or(f64::INFINITY);
    if kept_count(kept) > most {
        return Ok(not_recorded(NotRecordedReason::OverLimit, text::undo::over_limit(most)));
    }
    Ok(UndoNote { recorded: true, why: None, line: text::undo::RECORDED.to_owned() })
}

/// The `undo` of a plan: what to keep when the write will be recorded, otherwise the line that says why not.
#[must_use]
pub fn undo_of(note: &UndoNote, kept: &KeptDocuments) -> Undo {
    if note.recorded { Undo::Keeps { keeps: to_json(kept) } } else { Undo::Cannot { cannot: note.line.clone() } }
}
