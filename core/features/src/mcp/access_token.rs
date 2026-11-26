//! Ported from `src/features/mcp/access-token.ts`
//! Feature: mcp.access-token — the AI clients authenticate with a bearer token that Datardo creates and keeps in the
//! secret storage; a new one replaces it when the old one may have leaked. The plan is one app step, `store a new
//! access token of the MCP server`: the application draws 32 random bytes, writes them as base64url ([`token_text`])
//! in the secret storage, and from then on the old token gets 401; it writes `New access token: the old one no longer
//! works` under the source **MCP** of the Log (`mcp.log`). The token never goes to the settings, the Log, the window,
//! or a tool's answer.

use super::text;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use serde_json::json;

/// The app action that stores a new token: 32 random bytes drawn by the application.
pub const NEW_TOKEN_ACTION: &str = "mcp.new-token";

/// How many random bytes a token has.
pub const TOKEN_BYTES: u32 = 32;

/// Feature: mcp.access-token — store a new token; the notification and the Log line say so.
///
/// # Errors
/// None: it always plans.
pub fn plan(_context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(run(Plan {
        title: text::token::TITLE.to_owned(),
        steps: vec![Step::App(AppStep {
            text: text::token::TITLE.to_owned(),
            on_failure: None,
            group: None,
            action: NEW_TOKEN_ACTION.to_owned(),
            args: json!({ "bytes": TOKEN_BYTES }),
        })],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::token::CANNOT.to_owned() },
        publishes: false,
        after: vec![After::Notify {
            level: Level::Info,
            text: text::token::NOTIFICATION.to_owned(),
            actions: None,
            details: None,
            element: None,
        }],
    }))
}

/// Feature: mcp.access-token.
pub const ACCESS_TOKEN: OperationFeature = OperationFeature { id: "mcp.access-token", plan };

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Bytes in base64url without padding: 32 bytes give 43 characters.
#[must_use]
pub fn token_text(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (at, chunk) in bytes.chunks(3).enumerate() {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let value = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        let left = bytes.len() - at * 3;
        let characters = (left * 8).div_ceil(6).min(4);
        for index in 0..characters {
            let position = (value >> (18 - index * 6)) & 63;
            if let Some(character) = ALPHABET.get(position as usize) {
                out.push(char::from(*character));
            }
        }
    }
    out
}

/// Whether a token given is the token, compared in a time that does not depend on where they differ. The texts are
/// compared by their UTF-16 code units, as JavaScript's `charCodeAt` reads them.
#[must_use]
pub fn same_token(given: &str, token: &str) -> bool {
    let given: Vec<u16> = given.encode_utf16().collect();
    let token: Vec<u16> = token.encode_utf16().collect();
    let length = given.len().max(token.len());
    let mut difference = given.len() ^ token.len();
    for index in 0..length {
        let one = given.get(index).copied().unwrap_or(0);
        let other = token.get(index).copied().unwrap_or(0);
        difference |= usize::from(one ^ other);
    }
    difference == 0 && !token.is_empty()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_access_token {
        use super::super::*;
        use datardo_shared::feature::{Platform, StartedBy};
        use datardo_shared::ids::FeatureId;
        use datardo_shared::json::to_json;
        use datardo_shared::state::initial_state;
        use datardo_shared::target::Target;
        use std::sync::Arc;

        fn context() -> Context {
            Context {
                feature: FeatureId::from("mcp.access-token"),
                now: 1_763_400_000_000.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(initial_state()),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        #[test]
        fn stores_a_new_token_of_32_bytes_and_says_so_the_main_process_writes_the_line_of_the_log_under_mcp() {
            let made = plan_of(plan(&context(), &Answers::new()).unwrap());
            assert_eq!(made.title, "store a new access token of the MCP server");
            assert_eq!(
                to_json(&made.steps),
                json!([{
                    "kind": "app",
                    "action": NEW_TOKEN_ACTION,
                    "args": { "bytes": TOKEN_BYTES },
                    "text": "store a new access token of the MCP server",
                }])
            );
            assert_eq!(
                to_json(&made.after),
                json!([{
                    "kind": "notify",
                    "level": "info",
                    "text": "Datardo's MCP server has a new access token: copy the configuration again.",
                }])
            );
            assert!(matches!(&made.undo, Undo::Cannot { cannot } if cannot.contains("Cannot be undone")));
        }

        #[test]
        fn starts_nothing_also_with_the_server_off() {
            let made = plan_of(plan(&context(), &Answers::new()).unwrap());
            let actions: Vec<&str> = made
                .steps
                .iter()
                .map(|step| match step {
                    Step::App(step) => step.action.as_str(),
                    _ => "other",
                })
                .collect();
            assert_eq!(actions, vec!["mcp.new-token"]);
        }

        #[test]
        fn writes_32_bytes_as_43_characters_of_base64url() {
            let bytes: Vec<u8> = (0..32u32).map(|index| ((index * 37 + 251) % 256) as u8).collect();
            let written = token_text(&bytes);
            assert_eq!(written.len(), 43);
            assert!(written.chars().all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '-'));
            assert_eq!(token_text(&[0xfb, 0xff]), "-_8");
            assert_eq!(token_text(b"Man"), "TWFu");
        }

        #[test]
        fn compares_tokens_whole() {
            assert!(same_token("abc", "abc"));
            assert!(!same_token("abd", "abc"));
            assert!(!same_token("ab", "abc"));
            assert!(!same_token("abcd", "abc"));
            assert!(!same_token("", ""));
        }
    }
}
