//! Ported from `src/features/undo/note.ts`
//! Feature: undo.note — whether a write will be recorded in the undo history, and why not, known before its
//! confirmation: the line every confirmation of a write carries about undo.

use super::text::record_text;
use super::types::{NotRecording, UndoSettings, unit_of, why_not_recording};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::Undo;
use serde::Serialize;

/// Why a write will not be recorded.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotRecorded {
    /// The plan cannot be undone.
    Cannot,
    /// The history is off.
    Off,
    /// It is off for the connection, or the connection is read-only.
    OffForConnection,
    /// The plan announces more than the history keeps.
    OverLimit,
}

/// Whether a write will be recorded, why not, and the line its confirmation shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct UndoNote {
    /// Whether it will be recorded.
    pub recorded: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<NotRecorded>,
    /// The line of the confirmation.
    pub line: String,
}

/// Feature: undo.note. `count` is the number of documents or keys the plan announces; a read-only connection records
/// nothing, as one that does not keep its undo history.
#[must_use]
pub fn undo_note(connection: &ConnectionView, undo: &Undo, count: f64, settings: &UndoSettings) -> UndoNote {
    if let Undo::Cannot { cannot } = undo {
        return UndoNote { recorded: false, why: Some(NotRecorded::Cannot), line: cannot.clone() };
    }
    if let Some(off) = why_not_recording(connection, settings) {
        let why = match off {
            NotRecording::Off => NotRecorded::Off,
            NotRecording::OffForConnection => NotRecorded::OffForConnection,
        };
        return UndoNote { recorded: false, why: Some(why), line: record_text::OFF.to_owned() };
    }
    if count > settings.max_documents_per_operation {
        return UndoNote {
            recorded: false,
            why: Some(NotRecorded::OverLimit),
            line: record_text::over_limit(settings.max_documents_per_operation, unit_of(connection.saved.engine)),
        };
    }
    UndoNote { recorded: true, why: None, line: record_text::CAN_BE_UNDONE.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::testing::{cache, changed, default_undo, local};
    use serde_json::json;

    const OFF_LINE: &str = "The undo history is off for this connection: this can't be undone.";

    fn keeps() -> Undo {
        Undo::Keeps { keeps: json!({ "kind": "ids", "database": "shop", "collection": "orders", "ids": [] }) }
    }

    fn row(
        connection: &ConnectionView,
        undo: &Undo,
        count: f64,
        settings: &UndoSettings,
        why: Option<NotRecorded>,
        line: &str,
    ) {
        let note = undo_note(connection, undo, count, settings);
        assert_eq!(note.recorded, why.is_none());
        assert_eq!(note.why, why);
        assert_eq!(note.line, line);
        assert_eq!(note.recorded, note.line == record_text::CAN_BE_UNDONE);
    }

    mod undo_note {
        use super::*;

        #[test]
        fn three_documents() {
            row(&local(), &keeps(), 3.0, &default_undo(), None, "It can be undone from the Undo history.");
        }

        #[test]
        fn twenty_thousand_documents() {
            row(
                &local(),
                &keeps(),
                20_000.0,
                &default_undo(),
                Some(NotRecorded::OverLimit),
                "This can't be undone: the undo history keeps operations of up to 10,000 documents.",
            );
        }

        #[test]
        fn five_hundred_and_one_keys_with_the_limit_set_to_500() {
            let settings = UndoSettings { max_documents_per_operation: 500.0, ..default_undo() };
            row(
                &cache(),
                &keeps(),
                501.0,
                &settings,
                Some(NotRecorded::OverLimit),
                "This can't be undone: the undo history keeps operations of up to 500 keys.",
            );
        }

        #[test]
        fn stop_keeping_undo_history_on() {
            let connection = changed(&local(), &json!({ "keepsUndo": false }));
            row(&connection, &keeps(), 1.0, &default_undo(), Some(NotRecorded::OffForConnection), OFF_LINE);
        }

        #[test]
        fn datardo_undo_enabled_off() {
            let settings = UndoSettings { enabled: false, ..default_undo() };
            row(&local(), &keeps(), 1.0, &settings, Some(NotRecorded::Off), OFF_LINE);
        }

        #[test]
        fn a_plan_that_cannot_be_undone() {
            let undo = Undo::Cannot { cannot: "Dropping the destination can't be undone.".into() };
            row(
                &local(),
                &undo,
                1.0,
                &default_undo(),
                Some(NotRecorded::Cannot),
                "Dropping the destination can't be undone.",
            );
        }

        #[test]
        fn says_the_undo_history_is_off_in_every_confirmation_that_keeps_something_when_it_is_off() {
            for connection in [local(), cache()] {
                let settings = UndoSettings { enabled: false, ..default_undo() };
                assert_eq!(undo_note(&connection, &keeps(), 1.0, &settings).line, OFF_LINE);
            }
        }

        #[test]
        fn says_a_limit_of_1_in_the_singular() {
            let settings = UndoSettings { max_documents_per_operation: 1.0, ..default_undo() };
            assert_eq!(
                undo_note(&local(), &keeps(), 2.0, &settings).line,
                "This can't be undone: the undo history keeps operations of up to 1 document."
            );
        }

        #[test]
        fn records_nothing_through_a_read_only_connection() {
            let connection = changed(&local(), &json!({ "readOnly": true }));
            assert!(!undo_note(&connection, &keeps(), 1.0, &default_undo()).recorded);
        }
    }
}
