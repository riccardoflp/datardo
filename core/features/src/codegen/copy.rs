//! Ported from `src/features/codegen/copy.ts`
//! Feature: codegen.copy
//!
//! Copies the code the Code section shows, exactly as shown: in the language chosen, with its line breaks, its tabs
//! in Go and one line break at the end. It changes only the clipboard; the status line then says *Copied to the
//! clipboard*, as for the other copies of a collection tab.

use super::text;
use super::types::{CODE_LANGUAGES, CodeLanguage, language_label};
use crate::nav::types::start_args;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The app action that puts a text on the clipboard.
pub const COPY_ACTION: &str = "nav.copy";

/// What **Copy** is started with: the code shown, its language, and the collection of the tab.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CopyArgs {
    /// The code shown.
    pub code: String,
    /// Its language.
    pub language: CodeLanguage,
    /// The collection of the tab.
    pub collection: String,
}

fn copy_args(answers: &Answers) -> Option<CopyArgs> {
    let args = start_args(answers);
    let code = args.get("code").and_then(Json::as_str).filter(|code| !code.is_empty())?;
    let collection = args.get("collection").and_then(Json::as_str)?;
    let language = args.get("language")?;
    let known = CODE_LANGUAGES.iter().find(|each| &to_json(&each.language) == language)?.language;
    Some(CopyArgs { code: code.to_owned(), language: known, collection: collection.to_owned() })
}

/// Feature: codegen.copy — the code shown, to the clipboard; nothing when the section shows no code.
///
/// # Errors
/// Never: without code shown, nothing is copied.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let steps = match copy_args(answers) {
        None => Vec::new(),
        Some(args) => vec![Step::App(AppStep {
            text: text::copy_step(language_label(args.language), &args.collection),
            on_failure: None,
            group: None,
            action: COPY_ACTION.to_owned(),
            args: json!({ "text": args.code }),
        })],
    };
    Ok(run(Plan {
        title: text::COPY_PLAN.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        // The status line says *Copied to the clipboard* once the window learns that the copy is done.
        after: Vec::new(),
    }))
}

/// The feature, as the runner starts it.
pub const COPY: OperationFeature = OperationFeature { id: "codegen.copy", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::codegen::go::go_code;
    use crate::codegen::python::python_code;
    use crate::codegen::testing::{find_example, lines, program};
    use datardo_shared::feature::{Platform, StartedBy, first_answers};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::state::initial_state;
    use datardo_shared::target::Target;
    use std::sync::Arc;

    fn context() -> Context {
        Context {
            feature: FeatureId::from("codegen.copy"),
            now: 1_763_400_000_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(initial_state()),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    fn planned(args: Json) -> Plan {
        match plan(&context(), &first_answers(args)).unwrap() {
            Outcome::Run { plan } => *plan,
            other => panic!("Expected a plan, got {}", to_json(&other)),
        }
    }

    mod codegen_copy {
        use super::*;

        #[test]
        fn copies_exactly_the_code_shown_with_its_tabs_in_go_and_one_line_break_at_the_end() {
            let code = go_code(&find_example(), &lines());
            let planned = planned(json!({ "code": code, "language": "go", "collection": "orders" }));
            assert_eq!(
                to_json(&planned.steps),
                json!([{
                    "kind": "app",
                    "text": "copy the Go code of orders to the clipboard",
                    "action": "nav.copy",
                    "args": { "text": code },
                }])
            );
            assert_eq!(to_json(&planned.danger), json!({ "kind": "none" }));
            assert!(code.contains("\t{Key:"));
            assert!(code.ends_with("}\n"));
        }

        #[test]
        fn copies_the_whole_program_when_full_program_is_on() {
            let code = python_code(&find_example(), &program());
            let planned = planned(json!({ "code": code, "language": "python", "collection": "orders" }));
            let step = to_json(&planned.steps[0]);
            assert_eq!(step["text"], json!("copy the Python code of orders to the clipboard"));
            assert_eq!(step["args"], json!({ "text": code }));
        }

        #[test]
        fn sends_no_notification_the_status_line_says_copied_to_the_clipboard_once_the_window_learns_it_is_done() {
            let planned = planned(json!({ "code": "x\n", "language": "nodejs", "collection": "orders" }));
            assert!(planned.after.is_empty());
        }

        #[test]
        fn copies_nothing_when_the_section_shows_no_code() {
            let planned = planned(json!({ "code": "", "language": "nodejs", "collection": "orders" }));
            assert!(planned.steps.is_empty());
        }

        #[test]
        fn copies_no_connection_string_and_no_password_and_works_on_any_connection() {
            let code = python_code(&find_example(), &program());
            let planned = planned(json!({ "code": code, "language": "python", "collection": "orders" }));
            let written = to_json(&planned).to_string().to_lowercase();
            assert!(!written.contains("password"));
            let at_host = regex_like_at_host(&written);
            assert!(!at_host, "{written}");
            assert!(planned.steps.iter().all(|step| matches!(step, Step::App(_))));
        }
    }

    /// Whether a text has `@host:port`, as `/@[a-z0-9.-]+:\d+/iu` finds it.
    fn regex_like_at_host(text: &str) -> bool {
        text.match_indices('@').any(|(at, _)| {
            let rest = &text[at + 1..];
            let host = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).unwrap_or(rest.len());
            host > 0
                && rest[host..].strip_prefix(':').is_some_and(|port| port.starts_with(|c: char| c.is_ascii_digit()))
        })
    }
}
