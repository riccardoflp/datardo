//! What passes between the process of a run and the core (`playground.run`, D40, T6), as
//! `src/features/playground/runtime/calls.ts` writes it: the script's calls to the database, each answered by the core,
//! the lines it prints, and how it ends. Every value crosses as canonical Extended JSON. On the pipes each message is
//! one line of JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A value of Extended JSON, the order of its keys kept.
pub type Json = Value;

/// The first message of a run, from the core: what to run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStart {
    /// The rewritten text (`playground.rewrite`): `(async () => { let __datardoResult; … })()`.
    pub code: String,
    /// The playground's default database, or the one of the last `use("…")` before a selection or a statement.
    pub database: String,
    /// The line of the script on which the text run starts, from 1: errors are reported on the script's lines.
    pub first_line: u32,
}

/// An error of a run: its message, and its line in the script when it is known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunError {
    /// The message, its name first when it is not a plain `Error`: *TypeError: u is null*.
    pub message: String,
    /// The line of the script, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// What the core sends to the process of a run (`ToRun`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ToRun {
    /// What to run; the first message, and the only one of its kind.
    Start(RunStart),
    /// The answer to the call `id`: its value.
    Reply {
        /// The number of the call.
        id: u64,
        /// What the call gives the script.
        value: Json,
    },
    /// The answer to the call `id`: the error the script gets.
    Throw {
        /// The number of the call.
        id: u64,
        /// The error, with the line of the call when the core knows it.
        error: RunError,
        /// The server's error labels (`TransientTransactionError`), which `withTransaction` reads.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<Vec<String>>,
    },
}

/// What the process of a run sends to the core (`FromRun`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FromRun {
    /// A call of the script to the database, which the core checks (`playground.writes`) and answers with `id`.
    Call {
        /// The number of the call in the run, from 1.
        id: u64,
        /// The `PlaygroundCall`: `{ on, database, collection?, method, arguments, scriptDatabase, line?, session?,
        /// cursor? }`.
        call: Json,
    },
    /// A line the script printed.
    Print {
        /// The line, as `print`, `printjson` or `console` wrote it.
        line: String,
    },
    /// The script ended with a value (`RunValue`).
    Done {
        /// The value of its last expression: `{ kind: "none" | "text" | "value" | "documents", … }`.
        value: Json,
        /// The script's current database at its end.
        database: String,
    },
    /// The script ended with an error.
    Failed {
        /// The error and its line.
        error: RunError,
        /// The script's current database at its end.
        database: String,
    },
}

impl FromRun {
    /// Whether the message is the last of a run: `done` or `failed`.
    pub fn is_last(&self) -> bool {
        matches!(self, FromRun::Done { .. } | FromRun::Failed { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_start_with_first_line_in_camel_case() -> Result<(), serde_json::Error> {
        let start = ToRun::Start(RunStart { code: "1".into(), database: "shop".into(), first_line: 3 });
        assert_eq!(
            serde_json::to_value(&start)?,
            json!({ "kind": "start", "code": "1", "database": "shop", "firstLine": 3 })
        );
        Ok(())
    }

    #[test]
    fn leaves_out_the_labels_and_the_line_that_are_absent() -> Result<(), serde_json::Error> {
        let throw = ToRun::Throw { id: 2, error: RunError { message: "E".into(), line: None }, labels: None };
        assert_eq!(serde_json::to_value(&throw)?, json!({ "kind": "throw", "id": 2, "error": { "message": "E" } }));
        Ok(())
    }

    #[test]
    fn reads_what_the_runtime_posts() -> Result<(), serde_json::Error> {
        let done: FromRun =
            serde_json::from_str(r#"{"kind":"done","value":{"kind":"text","text":"shop"},"database":"shop"}"#)?;
        assert!(done.is_last());
        let failed: FromRun =
            serde_json::from_str(r#"{"kind":"failed","error":{"message":"x","line":2},"database":"shop"}"#)?;
        assert_eq!(
            failed,
            FromRun::Failed { error: RunError { message: "x".into(), line: Some(2) }, database: "shop".into() }
        );
        Ok(())
    }
}
