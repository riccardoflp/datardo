//! The error of an engine: its message already without secrets, with the code the server or the driver gave, and for
//! MongoDB the facts the runner acts on. Ported from `EngineError` (`src/engines/engine.ts`) and `MongoEngineError`
//! (`src/engines/mongodb/errors.ts`).

use datardo_shared::feature::Failure;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The code of an error: a number from MongoDB, a word from Redis or the system (`ECONNREFUSED`), a refusal's code
/// (`connection.connect/host-key`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ErrorCode {
    /// A number, as MongoDB gives it.
    Number(i64),
    /// A word.
    Text(String),
}

impl From<i64> for ErrorCode {
    fn from(number: i64) -> Self {
        Self::Number(number)
    }
}

impl From<i32> for ErrorCode {
    fn from(number: i32) -> Self {
        Self::Number(i64::from(number))
    }
}

impl From<&str> for ErrorCode {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

/// What an error of MongoDB says besides its message and code: none of these holds a secret.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MongoErrorFacts {
    /// The name of the code: `WriteConflict`, `NamespaceExists`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_name: Option<String>,
    /// The error labels: `TransientTransactionError`, `UnknownTransactionCommitResult`.
    pub labels: Vec<String>,
    /// The indexes of the operations of an `insertMany` or a `bulkWrite` that failed, in order.
    pub failed_operations: Vec<u64>,
    /// The code of each operation that failed, in the order of `failed_operations`: 11000 for an `_id` that exists.
    pub failed_codes: Vec<i64>,
}

/// An error of an engine, its message without secrets.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineError {
    /// What failed, without secrets.
    pub message: String,
    /// The error's code, from the server or the driver.
    pub code: Option<ErrorCode>,
    /// For an error of MongoDB, the facts the runner acts on.
    pub mongo: Option<Box<MongoErrorFacts>>,
}

impl EngineError {
    /// An error with a message that holds no secret.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: None, mongo: None }
    }

    /// An error with a message that holds no secret, and its code.
    #[must_use]
    pub fn with_code(message: impl Into<String>, code: impl Into<ErrorCode>) -> Self {
        Self { message: message.into(), code: Some(code.into()), mongo: None }
    }

    /// The name the TypeScript error had: `MongoEngineError` with the facts of MongoDB, `EngineError` otherwise.
    #[must_use]
    pub fn name(&self) -> &'static str {
        if self.mongo.is_some() { "MongoEngineError" } else { "EngineError" }
    }

    /// The code as a number, when it is one.
    #[must_use]
    pub fn code_number(&self) -> Option<i64> {
        match self.code {
            Some(ErrorCode::Number(number)) => Some(number),
            _ => None,
        }
    }

    /// The error as the fields the TypeScript error carried: `name`, `message`, `code`, and for MongoDB `codeName`,
    /// `labels`, `failedOperations` and `failedCodes`.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let mut object = JsonObject::new();
        object.insert("name".into(), Json::from(self.name()));
        object.insert("message".into(), Json::from(self.message.clone()));
        if let Some(code) = &self.code {
            object.insert("code".into(), datardo_shared::json::to_json(code));
        }
        if let Some(Json::Object(facts)) = self.mongo.as_ref().map(datardo_shared::json::to_json) {
            object.extend(facts);
        }
        Json::Object(object)
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for EngineError {}

impl From<EngineError> for Failure {
    fn from(error: EngineError) -> Self {
        Failure::new(error.message)
    }
}

/// The message of a request cancelled by its token.
pub const CANCELLED: &str = "Cancelled.";

/// The error of a request cancelled by its token.
#[must_use]
pub fn cancelled() -> EngineError {
    EngineError::new(CANCELLED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_error_is_the_json_of_the_typescript_error() {
        let mut error = EngineError::with_code("conflict", 112);
        error.mongo = Some(Box::new(MongoErrorFacts {
            code_name: Some("WriteConflict".into()),
            labels: vec!["TransientTransactionError".into()],
            failed_operations: vec![],
            failed_codes: vec![],
        }));
        assert_eq!(
            error.to_json(),
            json!({ "name": "MongoEngineError", "message": "conflict", "code": 112, "codeName": "WriteConflict",
                    "labels": ["TransientTransactionError"], "failedOperations": [], "failedCodes": [] })
        );
        assert_eq!(
            EngineError::with_code("WRONGPASS", "WRONGPASS").to_json(),
            json!({ "name": "EngineError", "message": "WRONGPASS", "code": "WRONGPASS" })
        );
    }
}
