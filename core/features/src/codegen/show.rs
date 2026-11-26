//! Ported from `src/features/codegen/show.ts`
//! Feature: codegen.show
//!
//! The Code section: the code of the query in the query bar, of the pipeline, or of a chart, in the language chosen,
//! as the lines of the query or as a full program. Nothing is sent to a server. [`view`] says what the section shows
//! from its state; [`plan`] is what Go to and the section bar start: the active collection tab shows its Code section.
//! The section starts it again with `{ choices }` when the language or **Full program** changes, so that the tab keeps
//! them.

use super::source::{CodeResult, CodeSource, CodeSourceKind, CodeTarget, code_query};
use super::text;
use super::types::{CODE_LANGUAGES, CodeLanguage, generated_code};
use crate::aggregate::mongosh::helpers::Makers;
use crate::chart::draw::{DrawArgs, editor_stages, parsed_text, source_of};
use crate::chart::options::first_input;
use crate::chart::types::ChartOptions;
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

/// What the section is drawn from: the query as it was taken, and the choices kept with the tab.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CodeSectionState {
    /// `codegen.source` of the query when the section was shown or **Code** was last pressed.
    pub source: CodeResult,
    /// The collection, or the view, of the tab.
    pub collection: String,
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

/// What the aggregation of a chart is made of: the filter of the query bar, or the pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartData {
    /// The filter of the query bar.
    Filter,
    /// The pipeline of the tab.
    Pipeline,
}

/// What the code is asked of: the query bar or the pipeline of the tab, or the aggregation of a chart.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CodeAsk {
    /// The query bar or the pipeline of the tab.
    Query,
    /// The aggregation of a chart.
    Chart {
        /// The options of the chart.
        options: ChartOptions,
        /// What its data is.
        mode: ChartData,
    },
}

/// The mode of a collection tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabMode {
    /// The query bar.
    Find,
    /// The pipeline.
    Aggregate,
}

/// The texts of the query bar of a tab, as typed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TabTexts {
    /// The filter.
    pub filter: String,
    /// The sort.
    pub sort: String,
    /// The projection.
    pub project: String,
}

/// What a collection tab holds now: its names, its mode, the texts of its bar as typed, and its pipeline.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TabQuery {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The mode.
    pub mode: TabMode,
    /// The texts of the query bar.
    pub texts: TabTexts,
    /// The pipeline of the editor, as `editorJson` gives it.
    pub pipeline: Json,
}

/// The query the section writes as code, taken when it is shown or **Code** is pressed (`codegen.source`): the texts
/// are read as `query.parse` reads them; every enabled stage of the pipeline; the stages of a chart after its data.
#[must_use]
pub fn code_of_tab(ask: &CodeAsk, tab: &TabQuery, makers: &mut Makers<'_>) -> CodeResult {
    let source = |shown: CodeSourceKind| CodeSource {
        database: tab.database.clone(),
        collection: tab.collection.clone(),
        shown,
    };
    if let CodeAsk::Chart { options, mode } = ask {
        let draw = DrawArgs {
            connection: String::new(),
            database: tab.database.clone(),
            collection: tab.collection.clone(),
            tab: None,
            input: first_input(),
            source: None,
            data: Some(
                match mode {
                    ChartData::Filter => "filter",
                    ChartData::Pipeline => "pipeline",
                }
                .to_owned(),
            ),
            filter: Some(tab.texts.filter.clone()),
            pipeline: Some(tab.pipeline.clone()),
        };
        return match source_of(&draw, makers) {
            Err(invalid) => CodeResult::Invalid { message: text::invalid(&invalid) },
            Ok(read) => code_query(&source(CodeSourceKind::Chart { chart: options.clone(), source: read })),
        };
    }
    if tab.mode == TabMode::Aggregate {
        return match editor_stages(Some(&tab.pipeline), makers) {
            Err(invalid) => CodeResult::Invalid { message: text::invalid(&invalid) },
            Ok(read) => code_query(&source(CodeSourceKind::Aggregate { stages: read.stages })),
        };
    }
    let filter = parsed_text(&tab.texts.filter, makers);
    let projection = parsed_text(&tab.texts.project, makers);
    let sort = parsed_text(&tab.texts.sort, makers);
    code_query(&source(CodeSourceKind::Find { filter, projection, sort }))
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

/// A tab of the languages.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LanguageTab {
    /// The language.
    pub language: CodeLanguage,
    /// Its name.
    pub label: String,
    /// Whether it is the one chosen.
    pub selected: bool,
}

/// The tabs of the languages, with their label.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LanguageTabs {
    /// *Language*.
    pub label: String,
    /// The tabs, in order.
    pub tabs: Vec<LanguageTab>,
}

/// **Full program**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ProgramControl {
    /// Its label.
    pub label: String,
    /// Its explanation.
    pub hint: String,
    /// Whether it is on.
    pub checked: bool,
}

/// **Copy**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CopyControl {
    /// Its label.
    pub label: String,
    /// Whether it can be pressed: when there is code.
    pub enabled: bool,
    /// Its identifier, `codegen.copy@toolbar`.
    pub element: String,
}

/// What the Code section shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CodeSectionView {
    /// Its title.
    pub title: String,
    /// The tabs of the languages.
    pub languages: LanguageTabs,
    /// **Full program**.
    pub program: ProgramControl,
    /// **Copy**.
    pub copy: CopyControl,
    /// The code, when the query can be written as code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The message said in place of the code: *Invalid query: Filter must be an object*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The code the section shows, or `None` when the query cannot be written as code.
#[must_use]
pub fn shown_code(state: &CodeSectionState) -> Option<String> {
    match &state.source {
        CodeResult::Invalid { .. } => None,
        CodeResult::Code { query, database, collection, .. } => Some(generated_code(
            state.language,
            query,
            &CodeTarget { database: database.clone(), collection: collection.clone(), program: state.program },
        )),
    }
}

/// Feature: codegen.show — what the Code section shows.
#[must_use]
pub fn view(state: &CodeSectionState) -> CodeSectionView {
    let code = shown_code(state);
    let (title, message) = match &state.source {
        CodeResult::Code { title, .. } => (text::title(&state.collection, title), None),
        CodeResult::Invalid { message } => (text::SECTION.to_owned(), Some(message.clone())),
    };
    CodeSectionView {
        title,
        languages: LanguageTabs {
            label: text::LANGUAGES.to_owned(),
            tabs: CODE_LANGUAGES
                .iter()
                .map(|each| LanguageTab {
                    language: each.language,
                    label: each.label.to_owned(),
                    selected: each.language == state.language,
                })
                .collect(),
        },
        program: ProgramControl {
            label: text::program::LABEL.to_owned(),
            hint: text::program::HINT.to_owned(),
            checked: state.program,
        },
        copy: CopyControl {
            label: text::COPY.to_owned(),
            enabled: code.is_some(),
            element: "codegen.copy@toolbar".to_owned(),
        },
        code,
        message,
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
    use crate::aggregate::mongosh::helpers::no_makers;
    use crate::chart::pipeline::chart_stages;
    use crate::chart::types::{ChartSource, ChartType, ChartValue, EditorStage, ParsedText};
    use crate::codegen::nodejs::nodejs_code;
    use crate::codegen::python::python_code;
    use crate::codegen::source::CodeQuery;
    use crate::codegen::testing::{find_example, find_filter, int, lines, pipeline_stages, program};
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

    fn find_source() -> CodeResult {
        CodeResult::Code {
            query: Box::new(find_example()),
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            title: "find".to_owned(),
        }
    }

    fn state(source: CodeResult, language: CodeLanguage, program: bool) -> CodeSectionState {
        CodeSectionState { source, collection: "orders".to_owned(), language, program }
    }

    fn first_state() -> CodeSectionState {
        let first = first_choices();
        state(find_source(), first.language, first.program)
    }

    fn shop_orders(shown: CodeSourceKind) -> CodeResult {
        code_query(&CodeSource { database: "shop".to_owned(), collection: "orders".to_owned(), shown })
    }

    fn bar() -> ChartOptions {
        ChartOptions {
            type_: ChartType::Bar,
            first: "status".to_owned(),
            second: None,
            value: ChartValue::Count,
            series: None,
            unit: None,
            limit: 20.0,
        }
    }

    fn pipeline_of(result: &CodeResult) -> Vec<Json> {
        match result {
            CodeResult::Code { query, .. } => match query.as_ref() {
                CodeQuery::Aggregate { pipeline } => pipeline.clone(),
                other => panic!("Expected an aggregate, got {other:?}"),
            },
            CodeResult::Invalid { message } => panic!("{message}"),
        }
    }

    fn title_of(result: &CodeResult) -> &str {
        match result {
            CodeResult::Code { title, .. } => title,
            CodeResult::Invalid { message } => panic!("{message}"),
        }
    }

    fn chart_json(options: &ChartOptions) -> Vec<Json> {
        chart_stages(options).into_iter().map(Json::Object).collect()
    }

    mod codegen_show {
        use super::*;

        #[test]
        fn shows_code_orders_find_and_the_node_js_lines_of_the_find_example_at_first() {
            let shown = view(&first_state());
            assert_eq!(shown.title, "Code · orders · find");
            assert_eq!(shown.code, Some(nodejs_code(&find_example(), &lines())));
            assert!(!shown.program.checked);
            assert_eq!(
                shown.languages.tabs.iter().find(|tab| tab.selected).map(|tab| tab.label.as_str()),
                Some("Node.js")
            );
        }

        #[test]
        fn shows_the_python_lines_then_its_program_when_they_are_chosen() {
            assert_eq!(
                view(&state(find_source(), CodeLanguage::Python, false)).code,
                Some(python_code(&find_example(), &lines()))
            );
            assert_eq!(
                view(&state(find_source(), CodeLanguage::Python, true)).code,
                Some(python_code(&find_example(), &program()))
            );
        }

        #[test]
        fn lists_the_languages_in_order_with_full_program_and_its_explanation() {
            let shown = view(&first_state());
            let labels: Vec<&str> = shown.languages.tabs.iter().map(|tab| tab.label.as_str()).collect();
            assert_eq!(labels, ["mongosh", "Node.js", "Python", "Java", "C#", "Go"]);
            assert_eq!(shown.program.label, "Full program");
            assert_eq!(shown.program.hint, "Imports, connection (MONGODB_URI) and printing the results");
        }

        #[test]
        fn titles_a_pipeline_by_its_enabled_stages() {
            let stages = pipeline_stages()
                .into_iter()
                .enumerate()
                .map(|(index, stage)| {
                    let (name, body) = stage.as_object().unwrap().iter().next().unwrap();
                    EditorStage {
                        name: name.clone(),
                        body: ParsedText::Value { value: body.clone() },
                        enabled: index != 2,
                    }
                })
                .collect();
            let source = shop_orders(CodeSourceKind::Aggregate { stages });
            assert_eq!(view(&state(source, CodeLanguage::Nodejs, false)).title, "Code · orders · aggregate (3 stages)");
        }

        #[test]
        fn shows_code_orders_bar_chart_with_a_pipeline_that_ends_with_the_stages_of_the_chart() {
            let source = shop_orders(CodeSourceKind::Chart {
                chart: bar(),
                source: ChartSource::Filter { filter: ParsedText::Empty },
            });
            let shown = view(&state(source.clone(), CodeLanguage::Mongosh, false));
            assert_eq!(shown.title, "Code · orders · bar chart");
            assert!(shown.code.unwrap().contains("{ $limit: 20 }\n]);"));
            assert_eq!(pipeline_of(&source), chart_json(&bar()));
        }

        #[test]
        fn shows_the_message_no_code_and_copy_disabled_for_the_filter_1() {
            let source = shop_orders(CodeSourceKind::Find {
                filter: ParsedText::Value { value: json!([{ "$numberInt": "1" }]) },
                projection: ParsedText::Empty,
                sort: ParsedText::Empty,
            });
            let shown = view(&state(source, CodeLanguage::Nodejs, false));
            assert_eq!(shown.message.as_deref(), Some("Invalid query: Filter must be an object"));
            assert_eq!(shown.code, None);
            assert!(!shown.copy.enabled);
        }

        #[test]
        fn carries_the_identifier_of_copy() {
            assert_eq!(
                to_json(&view(&first_state()).copy),
                json!({ "label": "Copy", "enabled": true, "element": "codegen.copy@toolbar" })
            );
        }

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
        fn takes_the_query_of_the_bar_as_typed_the_enabled_stages_of_the_editor_or_the_aggregation_of_a_chart() {
            let tab = TabQuery {
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                mode: TabMode::Find,
                texts: TabTexts {
                    filter: "{ status: 'paid', customer: ObjectId('65f1c0de9a1b2c3d4e5f6a7b') }".to_owned(),
                    sort: "{ createdAt: -1 }".to_owned(),
                    project: String::new(),
                },
                pipeline: json!({
                    "stages": [
                        { "name": "$match", "body": "{ status: 'paid' }", "enabled": true },
                        { "name": "$sort", "body": "{ total: -1 }", "enabled": false },
                        { "name": "$limit", "body": "10", "enabled": true },
                    ],
                }),
            };
            let find = code_of_tab(&CodeAsk::Query, &tab, &mut no_makers());
            assert_eq!(title_of(&find), "find");
            let CodeResult::Code { query, .. } = &find else { panic!("Expected code.") };
            assert_eq!(
                to_json(query),
                json!({
                    "kind": "find",
                    "filter": { "status": "paid", "customer": find_filter()["customer"] },
                    "sort": { "createdAt": int(-1) },
                })
            );
            let aggregate =
                code_of_tab(&CodeAsk::Query, &TabQuery { mode: TabMode::Aggregate, ..tab.clone() }, &mut no_makers());
            assert_eq!(title_of(&aggregate), "aggregate (2 stages)");
            let charted =
                code_of_tab(&CodeAsk::Chart { options: bar(), mode: ChartData::Filter }, &tab, &mut no_makers());
            assert_eq!(title_of(&charted), "bar chart");
            assert_eq!(pipeline_of(&charted)[1..], chart_json(&bar())[..]);
            let invalid_tab = TabQuery { texts: TabTexts { filter: "[1]".to_owned(), ..tab.texts.clone() }, ..tab };
            let invalid = code_of_tab(&CodeAsk::Query, &invalid_tab, &mut no_makers());
            assert_eq!(
                to_json(&invalid),
                json!({ "kind": "invalid", "message": "Invalid query: Filter must be an object" })
            );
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
