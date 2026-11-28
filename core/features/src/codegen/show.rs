//! Ported from `src/features/codegen/show.ts`
//! Feature: codegen.show
//!
//! The Code section: the code of the query in the query bar, of the pipeline, or of a chart, in the language chosen,
//! as the lines of the query or as a full program. Nothing is sent to a server. The window draws the section
//! (`src/features/codegen/show.ts`); [`plan`] is what Go to and the section bar start: the active collection tab shows
//! its Code section.
//! The section starts it again with `{ choices }` when the language or **Full program** changes, so that the tab keeps
//! them.

use super::text;
use super::types::{CODE_LANGUAGES, CodeLanguage};
use crate::nav::types::start_args;
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::record::Record;
use datardo_shared::state::tabs::{TabMemory, TabShows, active_tab_of};
use serde::{Deserialize, Serialize};

/// The section's tab name, as `tab.activate` takes it.
pub const CODE_SECTION: &str = "code";

/// The language and **Full program**, as the section shows them and the tab keeps them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CodeChoices {
    /// The language.
    pub language: CodeLanguage,
    /// **Full program**.
    pub program: bool,
}

/// The state of a section shown for the first time: **Node.js**, **Full program** off.
#[must_use]
pub fn first_choices() -> CodeChoices {
    CodeChoices { language: CodeLanguage::Nodejs, program: false }
}

fn language_name(language: CodeLanguage) -> String {
    to_json(&language).as_str().unwrap_or_default().to_owned()
}

/// The language and **Full program** as the tab keeps them (`TabMemory.choices`), by name.
#[must_use]
pub fn code_choices(choices: &CodeChoices) -> Record<String> {
    Record::new()
        .with("codeLanguage", language_name(choices.language))
        .with("codeProgram", if choices.program { "on" } else { "off" }.to_owned())
}

/// The language and **Full program** the tab kept; each one missing or not valid as at first.
#[must_use]
pub fn choices_of_code(choices: Option<&JsonObject>) -> CodeChoices {
    let kept = |name: &str| choices.and_then(|choices| choices.get(name));
    let language = kept("codeLanguage").and_then(|asked| {
        CODE_LANGUAGES.iter().find(|each| &to_json(&each.language) == asked).map(|each| each.language)
    });
    CodeChoices {
        language: language.unwrap_or(first_choices().language),
        program: kept("codeProgram").and_then(Json::as_str) == Some("on"),
    }
}

/// The memory of the tab with the choices asked to be kept (`args.choices`), when some are.
fn kept_memory(memory: Option<&TabMemory>, answers: &Answers) -> Option<TabMemory> {
    let args = start_args(answers);
    let empty = JsonObject::new();
    // An array is an object to the TypeScript: it holds no choice.
    let asked = match args.get("choices") {
        Some(Json::Object(asked)) => asked,
        Some(Json::Array(_)) => &empty,
        _ => return None,
    };
    let choices = code_choices(&choices_of_code(Some(asked)));
    let mut kept = memory.cloned().unwrap_or_default();
    let mut merged = kept.choices.take().unwrap_or_default();
    for (key, value) in choices {
        merged.insert(key, value);
    }
    kept.choices = Some(merged);
    Some(kept)
}

/// Feature: codegen.show — Go to's **Code**: the active collection tab shows its Code section.
///
/// # Errors
/// Never: without a collection tab, nothing is shown.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let empty = |title: String, steps: Vec<Step>| Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: Vec::new(),
    };
    let Some(tab) = active_tab_of(&context.state.tabs) else {
        return Ok(run(empty(text::SECTION.to_owned(), Vec::new())));
    };
    let TabShows::Collection { collection, .. } = &tab.shows else {
        return Ok(run(empty(text::SECTION.to_owned(), Vec::new())));
    };
    let mut args = JsonObject::new();
    args.insert("tab".to_owned(), to_json(&tab.id));
    args.insert("section".to_owned(), Json::String(CODE_SECTION.to_owned()));
    if let Some(memory) = kept_memory(tab.memory.as_ref(), answers) {
        args.insert("memory".to_owned(), to_json(&memory));
    }
    let step = Step::App(AppStep {
        text: text::show::step(collection),
        on_failure: None,
        group: None,
        action: "tab.activate".to_owned(),
        args: Json::Object(args),
    });
    Ok(run(empty(text::show::plan(collection), vec![step])))
}

/// The feature, as the runner starts it.
pub const SHOW: OperationFeature = OperationFeature { id: "codegen.show", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::codegen::testing::{find_example, lines, program};
    use crate::codegen::types::generated_code;
    use datardo_shared::feature::{Platform, StartedBy, first_answers};
    use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
    use datardo_shared::state::initial_state;
    use datardo_shared::state::tabs::Tab;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    fn collection_tab() -> Tab {
        Tab {
            id: TabId::from("t1"),
            shows: TabShows::Collection {
                connection: ConnectionId::from("c-local"),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: None,
            },
            section: None,
            memory: Some(TabMemory {
                query: Some("{ status: \"paid\" }".to_owned()),
                choices: Some(Record::new().with("chartType", "pie".to_owned())),
                ..TabMemory::default()
            }),
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        }
    }

    fn context() -> Context {
        let mut state = initial_state();
        let tab = collection_tab();
        state.tabs.active = Some(tab.id.clone());
        state.tabs.tabs = vec![tab];
        Context {
            feature: FeatureId::from("codegen.show"),
            now: 1_763_400_000_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    mod codegen_show {
        use super::*;

        #[test]
        fn writes_no_connection_string_user_or_password_in_any_code() {
            for each in CODE_LANGUAGES {
                for target in [lines(), program()] {
                    let code = generated_code(each.language, &find_example(), &target).to_lowercase();
                    assert!(!code.contains("password"), "{code}");
                    let user = code.match_indices("mongodb://").any(|(at, _)| {
                        let rest = &code[at + "mongodb://".len()..];
                        rest.split('"').next().is_some_and(|inside| inside.contains('@'))
                    });
                    assert!(!user, "{code}");
                }
            }
        }

        #[test]
        fn keeps_the_language_and_full_program_with_the_tab_and_reads_them_back() {
            let python = CodeChoices { language: CodeLanguage::Python, program: true };
            assert_eq!(to_json(&code_choices(&python)), json!({ "codeLanguage": "python", "codeProgram": "on" }));
            let kept = json!({ "codeLanguage": "python", "codeProgram": "on" });
            assert_eq!(choices_of_code(kept.as_object()), python);
            assert_eq!(choices_of_code(None), first_choices());
            assert_eq!(choices_of_code(json!({ "codeLanguage": "cobol" }).as_object()), first_choices());
            let answers = first_answers(json!({ "choices": { "codeLanguage": "go", "codeProgram": "on" } }));
            let Outcome::Run { plan: planned } = plan(&context(), &answers).unwrap() else {
                panic!("Expected a plan.")
            };
            let step = to_json(&planned.steps[0]);
            assert_eq!(step["action"], json!("tab.activate"));
            assert_eq!(step["args"]["tab"], json!("t1"));
            assert_eq!(step["args"]["section"], json!("code"));
            assert_eq!(
                step["args"]["memory"],
                json!({
                    "query": "{ status: \"paid\" }",
                    "choices": { "chartType": "pie", "codeLanguage": "go", "codeProgram": "on" },
                })
            );
        }
    }
}
