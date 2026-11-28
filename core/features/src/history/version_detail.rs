//! Ported from `src/features/history/version-detail.ts`
//! Feature: history.version-detail
//!
//! Shows, in the inspector island, the write selected on the document history page: its time, the buttons that restore
//! or copy its version, the notes that apply, the difference from the version before (`history.diff`) as a table
//! **field**, **before**, **after**, and the document after the write in mongosh syntax with `?` for its unknown
//! values. Nothing in it can be edited. `Enter` on the selected write shows the island and moves the focus into it.

use super::types::DocumentVersion;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// A control of the detail: its text, its identifier with its place, and the feature it starts with what.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DetailControl {
    /// Its text.
    pub label: String,
    /// Its identifier with its place.
    pub element: String,
    /// The feature it starts.
    pub feature: String,
    /// With what.
    pub args: Json,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Whether it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

/// The text of an oplog timestamp, as mongosh writes it.
#[must_use]
pub fn timestamp_text(t: f64, i: f64) -> String {
    format!("Timestamp({{ t: {}, i: {} }})", js_number_text(t), js_number_text(i))
}

/// The time of a write: its wall clock time, or the seconds of its oplog timestamp.
#[must_use]
pub fn write_time(version: &DocumentVersion) -> f64 {
    version.write.wall.unwrap_or(version.write.t * 1000.0)
}
