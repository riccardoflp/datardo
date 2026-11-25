//! Ported from `src/features/mcp/log.ts`
//! Feature: mcp.log — what the MCP server writes in the Log, under the source **MCP**, for the user to check: one line
//! for each call of a known tool, with its arguments and its outcome (an error on one line, cut at 300 characters), and
//! one line each time the server's state changes: no line the server writes has a line break. Nothing is written for
//! `initialize`, `tools/list`, `ping`, a call of an unknown or hidden tool, or a request the HTTP checks refused; the
//! access token is never written.

use super::output_limits::js_length;
use super::types::ToolArguments;
use datardo_shared::json::Json;
use datardo_shared::text_units::{is_js_space, js_slice};
use serde::{Deserialize, Serialize};

/// The source of the Log the lines are under.
pub const LOG_SOURCE: &str = "MCP";

/// Characters of the arguments of a call before they are cut with `…`.
pub const LONGEST_ARGUMENTS: usize = 300;

/// How a call of a known tool ended.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CallOutcome {
    /// It answered.
    Ok,
    /// It failed.
    Error {
        /// The sentence it failed with.
        message: String,
    },
    /// Required arguments were missing.
    Missing {
        /// Their keys.
        keys: Vec<String>,
    },
}

/// What the Log is told.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum McpLogEvent {
    /// A call of a known tool.
    Call {
        /// The tool.
        tool: String,
        /// Its arguments.
        arguments: ToolArguments,
        /// How it ended.
        outcome: CallOutcome,
    },
    /// The server listens.
    Listening {
        /// Its address.
        url: String,
    },
    /// The server stopped.
    Stopped,
    /// The server could not start.
    NotStarted {
        /// Why.
        why: String,
    },
    /// A new access token.
    NewToken,
}

/// The arguments of a call as JSON on one line, cut at 300 characters with `…`.
#[must_use]
pub fn arguments_text(args: &ToolArguments) -> String {
    cut_text(&Json::Object(args.clone()).to_string())
}

/// A text cut at 300 characters with `…`.
fn cut_text(text: &str) -> String {
    if js_length(text) > LONGEST_ARGUMENTS {
        format!("{}…", js_slice(text, LONGEST_ARGUMENTS))
    } else {
        text.to_owned()
    }
}

fn is_line_break(character: char) -> bool {
    matches!(character, '\r' | '\n' | '\u{2028}' | '\u{2029}')
}

/// A text on one line: its line breaks, and the spaces around them, become one space (what
/// `/\s*[\r\n  ]\s*/gu` replaces: each run of white space that holds a line break).
fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    let mut breaks = false;
    for character in text.chars() {
        if is_js_space(character) {
            breaks |= is_line_break(character);
            run.push(character);
            continue;
        }
        flush(&mut out, &mut run, &mut breaks);
        out.push(character);
    }
    flush(&mut out, &mut run, &mut breaks);
    out
}

fn flush(out: &mut String, run: &mut String, breaks: &mut bool) {
    if *breaks {
        out.push(' ');
    } else {
        out.push_str(run);
    }
    run.clear();
    *breaks = false;
}

/// The message of an error on one line, cut at 300 characters with `…`, so that a long or many-line error of the
/// server neither floods the Log nor passes for other lines.
#[must_use]
pub fn error_log_text(message: &str) -> String {
    cut_text(&one_line(message))
}

fn outcome_text(outcome: &CallOutcome) -> String {
    match outcome {
        CallOutcome::Ok => "ok".to_owned(),
        CallOutcome::Error { message } => format!("error: {}", error_log_text(message)),
        CallOutcome::Missing { keys } => format!("missing {}", keys.join(", ")),
    }
}

/// Feature: mcp.log — the line of an event: `find_documents {"connection":"Local",…} → ok`, `list_databases {} →
/// missing connection`, `Listening on http://127.0.0.1:37018/mcp`, `Stopped`, `Not started: <why>`, `New access
/// token: the old one no longer works`.
#[must_use]
pub fn log_line(event: &McpLogEvent) -> String {
    match event {
        McpLogEvent::Call { tool, arguments, outcome } => {
            format!("{tool} {} → {}", arguments_text(arguments), outcome_text(outcome))
        }
        McpLogEvent::Listening { url } => format!("Listening on {url}"),
        McpLogEvent::Stopped => "Stopped".to_owned(),
        McpLogEvent::NotStarted { why } => format!("Not started: {}", one_line(why)),
        McpLogEvent::NewToken => "New access token: the old one no longer works".to_owned(),
    }
}

/// The line of a change of the server's state, or `None` when it is the line written last: the server that tries the
/// port again every 3 seconds writes `Not started: …` once.
#[must_use]
pub fn state_line(event: &McpLogEvent, last_state_line: Option<&str>) -> Option<String> {
    let line = log_line(event);
    let is_state = !matches!(event, McpLogEvent::Call { .. } | McpLogEvent::NewToken);
    if is_state && Some(line.as_str()) == last_state_line { None } else { Some(line) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    mod mcp_log {
        use super::super::*;
        use crate::mcp::protocol::tests::fake_tools;
        use crate::mcp::protocol::{ToolCallMessage, call_answer};
        use crate::mcp::types::ToolEnd;
        use serde_json::json;

        fn args(value: Json) -> ToolArguments {
            value.as_object().cloned().unwrap_or_default()
        }

        #[test]
        fn writes_a_call_that_succeeded_with_its_arguments() {
            let line = log_line(&McpLogEvent::Call {
                tool: "find_documents".into(),
                arguments: args(json!({ "connection": "Local", "database": "shop", "collection": "orders" })),
                outcome: CallOutcome::Ok,
            });
            assert_eq!(line, r#"find_documents {"connection":"Local","database":"shop","collection":"orders"} → ok"#);
            assert_eq!(LOG_SOURCE, "MCP");
        }

        #[test]
        fn writes_a_call_with_a_missing_argument() {
            let line = log_line(&McpLogEvent::Call {
                tool: "list_databases".into(),
                arguments: args(json!({})),
                outcome: CallOutcome::Missing { keys: vec!["connection".into()] },
            });
            assert_eq!(line, "list_databases {} → missing connection");
        }

        #[test]
        fn writes_a_call_that_failed_with_its_message() {
            let tools = fake_tools();
            let tool = tools.iter().find(|each| each.name == "aggregate").cloned().unwrap();
            let message = "$out writes to the database: Datardo's MCP server only reads.";
            let call = ToolCallMessage {
                id: crate::mcp::protocol::RpcId::Number(1.0),
                tool,
                arguments: args(json!({ "pipeline": "[{$out:\"x\"}]" })),
            };
            let answered = call_answer(&call, &ToolEnd::Fail { message: message.into() });
            assert_eq!(
                log_line(&answered.log),
                format!(r#"aggregate {{"pipeline":"[{{$out:\"x\"}}]"}} → error: {message}"#)
            );
        }

        #[test]
        fn cuts_arguments_of_500_characters_at_300_with_ellipsis() {
            let given = json!({ "filter": "f".repeat(500) });
            let line = log_line(&McpLogEvent::Call {
                tool: "find_documents".into(),
                arguments: args(given.clone()),
                outcome: CallOutcome::Ok,
            });
            let text = given.to_string();
            assert_eq!(line, format!("find_documents {}… → ok", &text[..300]));
        }

        #[test]
        fn writes_the_servers_states_a_port_still_taken_once() {
            assert_eq!(
                log_line(&McpLogEvent::Listening { url: "http://127.0.0.1:37018/mcp".into() }),
                "Listening on http://127.0.0.1:37018/mcp"
            );
            assert_eq!(log_line(&McpLogEvent::Stopped), "Stopped");
            assert_eq!(log_line(&McpLogEvent::NewToken), "New access token: the old one no longer works");
            let taken = McpLogEvent::NotStarted { why: "Port 37018 is used by another program.".into() };
            let mut last: Option<String> = None;
            let mut written = Vec::new();
            for _ in 0..10 {
                if let Some(line) = state_line(&taken, last.as_deref()) {
                    written.push(line.clone());
                    last = Some(line);
                }
            }
            assert_eq!(written, vec!["Not started: Port 37018 is used by another program.".to_owned()]);
        }

        #[test]
        fn writes_an_error_of_1_000_characters_on_three_lines_on_one_line_cut_at_300_with_ellipsis() {
            let message = format!("{}\n  {}\r\n{}", "a".repeat(400), "b".repeat(300), "c".repeat(296));
            let error = |message: &str| McpLogEvent::Call {
                tool: "count_documents".into(),
                arguments: args(json!({})),
                outcome: CallOutcome::Error { message: message.into() },
            };
            let line = log_line(&error(&message));
            assert_eq!(line, format!("count_documents {{}} → error: {}…", "a".repeat(300)));
            assert!(!line.contains(['\r', '\n', '\u{2028}', '\u{2029}']));
            assert_eq!(
                log_line(&error("first\nsecond\u{2028}third")),
                "count_documents {} → error: first second third"
            );
            assert_eq!(
                log_line(&McpLogEvent::NotStarted { why: "Port 37018\nis taken".into() }),
                "Not started: Port 37018 is taken"
            );
        }
    }

    #[test]
    fn keeps_white_space_without_a_line_break() {
        assert_eq!(one_line("a  b \t\n c\u{00A0}d"), "a  b c\u{00A0}d");
    }
}
