//! Ported from `src/features/playground/rewrite.ts`
//! Feature: playground.rewrite — a script is written like mongosh, without `await`: `db.users.findOne({ … }).name`
//! works. Before it runs, the script is rewritten so that every call is awaited where it is, and the value of its last
//! expression is returned.
//!
//! The rewriting parses JavaScript (with Babel, D87, in `src/shared/playground/rewrite.ts`), which the core does not do
//! (D78, Q150): it is the first thing the playground's process does with the text of a run (`start` carries the text
//! as written; the process rewrites it, and a text that does not parse ends the run at once with its syntax error,
//! [`syntax_error`]). What the core keeps is the shape of the result and the names the runtime defines for the
//! rewritten script.

use super::text::run as text_run;
use datardo_shared::state::playgrounds::RunError;
use serde::{Deserialize, Serialize};

/// The variable that holds the value of the script's last expression.
pub const RESULT_NAME: &str = "__datardoResult";

/// The function every awaited value goes through: it gives back a cursor of the runtime as it is.
pub const RESOLVE_NAME: &str = "__datardoResolve";

/// The function the object of `forEach`, `map`… goes through, which waits for the function given to it, one element
/// after the other.
pub const ITERATE_NAME: &str = "__datardoIterate";

/// The function a call goes through where nothing can wait (a getter, a constructor…), which names the call when it
/// gives a promise.
pub const SYNC_NAME: &str = "__datardoSync";

/// The function that gives what a function of the script that waits by itself returns: its value at once when it met
/// no promise, else the promise of it.
pub const FINISH_NAME: &str = "__datardoFinish";

/// The names of the runtime the rewritten script calls, which a script is not meant to call.
pub const REWRITE_NAMES: [&str; 4] = [RESOLVE_NAME, ITERATE_NAME, SYNC_NAME, FINISH_NAME];

/// A script rewritten: the source of an async function expression that runs it, or the syntax error.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RewrittenScript {
    /// `(async () => { let __datardoResult; <code>\n; return __datardoResult; })()`.
    Rewritten {
        /// The source of the function.
        code: String,
    },
    /// The text does not parse.
    SyntaxError {
        /// The parser's message without its position: `Unexpected token`.
        message: String,
        /// Its line in the text, from 1.
        line: u64,
        /// Its column.
        column: u64,
    },
}

/// The error of a run whose text does not parse: `SyntaxError: <message>`, on the line of the script (the text run
/// starts on `first_line`), as `playground.run` made it before any process started.
#[must_use]
pub fn syntax_error(first_line: u64, message: &str, line_in_text: u64) -> RunError {
    RunError { message: text_run::syntax_error(message), line: Some((first_line + line_in_text).saturating_sub(1)) }
}

#[cfg(test)]
mod tests {
    mod playground_rewrite {
        use super::super::*;
        use serde_json::json;

        #[test]
        fn gives_the_syntax_error_unexpected_token_on_the_line_of_the_script() {
            let error = syntax_error(1, "Unexpected token", 3);
            assert_eq!(error, RunError { message: "SyntaxError: Unexpected token".into(), line: Some(3) });
            assert_eq!(syntax_error(4, "Unexpected token", 2).line, Some(5));
        }

        #[test]
        fn reads_the_result_of_the_rewriting_as_the_process_writes_it() {
            let found: Result<RewrittenScript, _> = serde_json::from_value(
                json!({ "kind": "syntax-error", "message": "Unexpected token", "line": 3, "column": 17 }),
            );
            assert_eq!(
                found.ok(),
                Some(RewrittenScript::SyntaxError { message: "Unexpected token".into(), line: 3, column: 17 })
            );
        }
    }
}
