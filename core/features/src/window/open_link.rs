//! Ported from `src/features/window/open-link.ts`
//! Feature: window.open-link — a link of Datardo opens in the browser of the system. The window itself never shows
//! another site.

use super::text::window_text;
use super::types::{app_step, started_with, window_plan};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::Json;
use datardo_shared::text_units::{is_js_space, js_trim};
use serde_json::json;

/// Whether an address is a web link, the only kind Datardo opens: it starts with `http://` or `https://`. What the
/// pattern `/^https?:\/\/[^\s]+$/iu` of the TypeScript finds: the letters in any case (and `ſ`, which the flags `iu`
/// fold to `s`), then at least one character that is not white space, and nothing else.
#[must_use]
pub fn is_web_link(address: &str) -> bool {
    let mut characters = js_trim(address).chars().peekable();
    let mut letter = |lower: char| characters.next().is_some_and(|each| each.to_ascii_lowercase() == lower);
    if !(letter('h') && letter('t') && letter('t') && letter('p')) {
        return false;
    }
    if characters.peek().is_some_and(|each| matches!(each, 's' | 'S' | 'ſ')) {
        characters.next();
    }
    let rest: String = characters.collect();
    let Some(after) = rest.strip_prefix("://") else {
        return false;
    };
    !after.is_empty() && !after.chars().any(is_js_space)
}

/// The address the feature was started with: a text, or `{ address }`.
fn address_of(value: &Json) -> &str {
    match value {
        Json::String(text) => text,
        Json::Object(record) => record.get("address").and_then(Json::as_str).unwrap_or(""),
        _ => "",
    }
}

/// Feature: window.open-link — one app step, `open <address> in the browser`. Anything but a web link is refused
/// (`/scheme`).
///
/// # Errors
/// None: it always decides.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let address = js_trim(address_of(started_with(answers)));
    if !is_web_link(address) {
        return Ok(refuse("window.open-link/scheme", window_text::ONLY_WEB_LINKS));
    }
    Ok(run(window_plan(
        "Open link",
        vec![app_step(&format!("open {address} in the browser"), "window.open-link", json!({ "address": address }))],
    )))
}

/// Feature: window.open-link.
pub const OPEN_LINK: OperationFeature = OperationFeature { id: "window.open-link", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_open_link {
        use super::super::*;
        use crate::window::testing::{context_for, nothing, started_with, step_texts};

        fn refusal_code(outcome: Outcome) -> String {
            match outcome {
                Outcome::Refuse { code, .. } => code.0,
                other => panic!("Expected a refusal, got {other:?}"),
            }
        }

        #[test]
        fn opens_a_web_link_in_the_browser() {
            let address = "https://github.com/riccardoflp/datardo/issues";
            let outcome = plan(&context_for("window.open-link", nothing), &started_with(json!({ "address": address })));
            assert_eq!(step_texts(outcome.unwrap()), vec![format!("open {address} in the browser")]);
        }

        #[test]
        fn refuses_a_link_to_file_c_windows_win_ini() {
            let outcome = plan(
                &context_for("window.open-link", nothing),
                &started_with(json!({ "address": "file:///C:/Windows/win.ini" })),
            );
            assert_eq!(refusal_code(outcome.unwrap()), "window.open-link/scheme");
        }

        #[test]
        fn refuses_a_link_to_javascript_alert_1() {
            let outcome = plan(&context_for("window.open-link", nothing), &started_with(json!("javascript:alert(1)")));
            assert_eq!(refusal_code(outcome.unwrap()), "window.open-link/scheme");
        }

        #[test]
        fn knows_web_links_from_the_rest() {
            assert!(is_web_link("http://example.com"));
            assert!(is_web_link("HTTPS://example.com/a?b=c"));
            assert!(!is_web_link("mailto:someone@example.com"));
            assert!(!is_web_link("https://"));
            assert!(!is_web_link("https://a b"));
            assert!(is_web_link("  https://example.com\n"));
            assert!(is_web_link("httpſ://example.com"));
        }
    }
}
