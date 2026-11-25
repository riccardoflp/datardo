//! What a step, a read, an action of the app or a feature ends with when it does not end well: cancelled, or an error
//! with the fields the TypeScript error carried. The runner tells a cancel from a failure (`runner.cancel`), and gives
//! an error's fields to `runner.error`, which writes it in the product's words.

use datardo_shared::feature::Failure;
use datardo_shared::json::{Json, JsonObject};
use std::fmt;

/// The message of what was cancelled, as the TypeScript `Cancelled` had it.
pub const CANCELLED_MESSAGE: &str = "Cancelled.";

/// A wait that ended without a value: cancelled, or an error.
#[derive(Clone, PartialEq, Debug)]
pub enum Thrown {
    /// The work's token was cancelled. A step whose card says what a cancel of it says (*Download cancelled.*) gives
    /// it as `said`, which the notification shows in place of how far the plan went.
    Cancelled {
        /// What the step says of its cancel.
        said: Option<String>,
    },
    /// An error, as the object of its fields: `message`, and when it has them `name`, `code`, `path`,
    /// `failedOperations` and `failedCodes` (what `EngineError::to_json` of the engines gives).
    Error(Json),
}

impl Thrown {
    /// Cancelled, with nothing of its own to say.
    #[must_use]
    pub fn cancelled() -> Self {
        Self::Cancelled { said: None }
    }

    /// Cancelled, with what the step says of it.
    #[must_use]
    pub fn cancelled_saying(said: impl Into<String>) -> Self {
        Self::Cancelled { said: Some(said.into()) }
    }

    /// An error with a message, as `new Error(message)`.
    #[must_use]
    pub fn message(message: impl Into<String>) -> Self {
        let mut fields = JsonObject::new();
        fields.insert("message".into(), Json::from(message.into()));
        Self::Error(Json::Object(fields))
    }

    /// An error with a message and a code (a number of MongoDB, a word of Redis or of the system).
    #[must_use]
    pub fn with_code(message: impl Into<String>, code: impl Into<Json>) -> Self {
        let mut fields = JsonObject::new();
        fields.insert("message".into(), Json::from(message.into()));
        fields.insert("code".into(), code.into());
        Self::Error(Json::Object(fields))
    }

    /// Whether it was cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled { .. })
    }

    /// Its text, as `error instanceof Error ? error.message : String(error)` gave it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Cancelled { .. } => CANCELLED_MESSAGE.to_owned(),
            Self::Error(Json::String(text)) => text.clone(),
            Self::Error(error) => match error.get("message") {
                Some(Json::String(message)) => message.clone(),
                _ => error.to_string(),
            },
        }
    }

    /// The error as the value `runner.error` reads its facts from.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Cancelled { .. } => {
                let mut fields = JsonObject::new();
                fields.insert("name".into(), Json::from("Cancelled"));
                fields.insert("message".into(), Json::from(CANCELLED_MESSAGE));
                Json::Object(fields)
            }
            Self::Error(error) => error.clone(),
        }
    }

    /// A field of the error.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&Json> {
        match self {
            Self::Error(error) => error.get(name),
            Self::Cancelled { .. } => None,
        }
    }

    /// Its code, when it has one.
    #[must_use]
    pub fn code(&self) -> Option<&Json> {
        self.field("code")
    }

    /// The indexes of the operations of an `insertMany` or a `bulkWrite` the server refused.
    #[must_use]
    pub fn failed_operations(&self) -> Option<Vec<u64>> {
        self.field("failedOperations")
            .and_then(Json::as_array)
            .map(|items| items.iter().filter_map(Json::as_u64).collect())
    }

    /// The code of each operation the server refused, in the order of [`Thrown::failed_operations`].
    #[must_use]
    pub fn failed_codes(&self) -> Vec<i64> {
        self.field("failedCodes")
            .and_then(Json::as_array)
            .map(|items| items.iter().filter_map(Json::as_i64).collect())
            .unwrap_or_default()
    }
}

impl fmt::Display for Thrown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text())
    }
}

impl std::error::Error for Thrown {}

impl From<Failure> for Thrown {
    /// What a feature function returned in place of what threw in TypeScript.
    fn from(failure: Failure) -> Self {
        let mut fields = JsonObject::new();
        fields.insert("message".into(), Json::from(failure.message));
        if let Some(details) = failure.details {
            fields.insert("details".into(), Json::from(details));
        }
        Self::Error(Json::Object(fields))
    }
}
