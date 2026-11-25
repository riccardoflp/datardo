//! The messages between the window and the core (R6.5). Everything the window does goes through `start`: an intent
//! names a feature and what it was started on, and the runner carries it out. The core sends back the events that
//! change the app's state, which the window reduces into its mirror of it.

use crate::feature::Answers;
use crate::ids::{FeatureId, Place, QuestionId, RefusalCode};
use crate::json::Json;
use crate::target::Target;
use serde::{Deserialize, Serialize};

/// What the core answers to a ping: that it runs, and which Datardo it is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PingReply {
    /// Always `Datardo`.
    pub name: String,
    /// The version.
    pub version: String,
}

/// A feature to start, what it was started on, and from where.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Intent {
    /// The feature.
    pub feature: FeatureId,
    /// What it is started on.
    pub target: Target,
    /// Where the control is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// The arguments of a Read, or what an Operation is started with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Json>,
}

/// How a feature that was started ended, as the control that started it learns it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum IntentResult {
    /// It ran.
    Done,
    /// A read's result.
    Read {
        /// The result.
        result: Json,
    },
    /// It was cancelled.
    Cancelled,
    /// It was refused.
    Refused {
        /// The code.
        code: RefusalCode,
        /// The message.
        message: String,
    },
    /// It failed.
    Failed {
        /// The message.
        message: String,
        /// The details.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
    },
}

/// The answer to a question or a confirmation the runner opened; `None` cancels it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DialogAnswer {
    /// The question.
    pub id: QuestionId,
    /// The answers, or `None` when cancelled.
    #[serde(default)]
    pub answers: Option<Answers>,
}

/// What a [`Dismissal`] closes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DismissalKind {
    /// A notification.
    Notification,
    /// An item of work that failed.
    Work,
}

/// Something the window closes for good: a notification, or an item of work that failed (`runner.progress`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Dismissal {
    /// What it closes.
    pub kind: DismissalKind,
    /// Its identifier.
    pub id: String,
}

/// How **Export…** of the Log ended: written to a file, or the user chose none.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ExportResult {
    /// Written.
    Written {
        /// Where.
        path: String,
    },
    /// No file was chosen.
    Cancelled,
}
