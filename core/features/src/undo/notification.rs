//! Ported from `src/features/undo/notification.ts`
//! Feature: undo.notification — the notification that reports a recorded write has an **Undo** button, for undoing
//! it at once. The notification itself is drawn by `runner.notify`.

use super::text::revert_text;
use super::types::{UndoEntry, entry_target};
use datardo_shared::feature::{Level, NotificationAction};
use datardo_shared::ids::FeatureId;
use serde::Serialize;
use serde_json::json;

/// What the notification of a write is drawn from: its result, and the operation it recorded, when it did.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationState {
    /// The result of the write.
    pub text: String,
    /// Its level.
    pub level: Level,
    /// The operation the write recorded; none when it recorded nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<UndoEntry>,
    /// A restore of several collections, which records one operation per collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub several_operations: Option<bool>,
}

/// The notification of a write.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct NotificationView {
    /// Its level.
    pub level: Level,
    /// Its text.
    pub text: String,
    /// Its buttons.
    pub actions: Vec<NotificationAction>,
    /// The element of the notification when it has **Undo**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// **Undo** in the notification of a write: `undo.revert` on that operation.
#[must_use]
pub fn undo_action(entry: &UndoEntry) -> NotificationAction {
    NotificationAction {
        label: revert_text::UNDO.to_owned(),
        element: Some("undo.revert@notification".to_owned()),
        feature: FeatureId::from("undo.revert"),
        target: entry_target(entry),
        args: Some(json!({ "operation": entry.id })),
    }
}

/// Feature: undo.notification. The result with **Undo** when the write recorded an operation, without it otherwise.
#[must_use]
pub fn view(state: &NotificationState) -> NotificationView {
    if state.several_operations == Some(true) {
        return NotificationView {
            level: state.level,
            text: format!("{} {}", state.text, revert_text::SEVERAL_COLLECTIONS),
            actions: vec![],
            element: None,
        };
    }
    match &state.recorded {
        None => NotificationView { level: state.level, text: state.text.clone(), actions: vec![], element: None },
        Some(recorded) => NotificationView {
            level: state.level,
            text: state.text.clone(),
            actions: vec![undo_action(recorded)],
            element: Some("undo.notification@notification".to_owned()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::testing::{assert_json, entry};

    mod undo_notification {
        use super::*;

        #[test]
        fn shows_undo_for_a_write_that_recorded_an_operation_and_none_for_one_that_recorded_nothing() {
            let shown = view(&NotificationState {
                level: Level::Success,
                text: "Updated 3 documents.".into(),
                recorded: Some(entry(&json!({}))),
                several_operations: None,
            });
            assert_json(
                &shown.actions,
                &json!([{
                    "label": "Undo",
                    "element": "undo.revert@notification",
                    "feature": "undo.revert",
                    "target": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                    "args": { "operation": "op-1" },
                }]),
            );
            assert_eq!(shown.element.as_deref(), Some("undo.notification@notification"));
            let nothing = view(&NotificationState {
                level: Level::Success,
                text: "Nothing changed.".into(),
                recorded: None,
                several_operations: None,
            });
            assert!(nothing.actions.is_empty());
            assert_eq!(nothing.element, None);
        }

        #[test]
        fn shows_no_undo_for_a_restore_of_several_collections_and_says_where_to_undo_it() {
            let shown = view(&NotificationState {
                level: Level::Success,
                text: "Restored 3 collections.".into(),
                recorded: Some(entry(&json!({}))),
                several_operations: Some(true),
            });
            assert!(shown.actions.is_empty());
            assert!(shown.text.contains("Undo from the Undo history, one operation per collection"));
        }
    }
}
