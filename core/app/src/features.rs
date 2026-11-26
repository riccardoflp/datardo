//! The features the runner starts: those of the registry of `datardo_features`, then, until their areas list them
//! there, the features of the areas this application carries out that are ported but not listed yet (connections,
//! window, playground), and `tab.open`, which every page that opens a tab starts and whose feature is not ported yet.
//! A feature the registry has is always the registry's: this list only fills what it lacks, and goes once it has them.

use crate::tab_rules::{is_saved, step_name, target_key};
use crate::tabs::{draft_of, read_memory, read_tab_shows};
use datardo_features::connection as c;
use datardo_features::console as k;
use datardo_features::playground as p;
use datardo_features::tab::text as tab_text;
use datardo_features::window as w;
use datardo_runner::ports::{Catalog, Features};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Danger, Decided, Failure, OperationFeature, Outcome, Plan, RunnableFeature, Step,
    Undo, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::tabs::connection_of_shows;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::HashMap;
use std::sync::OnceLock;

/// What a plan of the tabs records: nothing.
const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

fn app_step(text: String, action: &str, args: Json) -> Step {
    Step::App(AppStep { text, on_failure: None, group: None, action: action.to_owned(), args })
}

/// `tab.open`: shows what `args.shows` names in a tab, or makes the tab that shows it active and gives it what came
/// with the request; connects the connection of a tab opened in front when it is not connected (`src/features/tab/open.ts`,
/// with the playground titles left to `playground.open`).
fn tab_open(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = answers.get("args").and_then(Json::as_object).cloned().unwrap_or_default();
    let shows = read_tab_shows(args.get("shows")).ok_or_else(|| Failure::new("tab.open needs what to show."))?;
    let state = &context.state;
    if let Some(connection) = connection_of_shows(&shows)
        && !is_saved(state, connection)
    {
        return Ok(refuse("tab.open/no-connection", tab_text::refusals::NO_CONNECTION));
    }
    let background = args.get("background") == Some(&Json::Bool(true));
    let mut given = serde_json::Map::new();
    if let Some(section) = args.get("section").filter(|section| section.is_string()) {
        given.insert("section".to_owned(), section.clone());
    }
    if let Some(memory) = read_memory(args.get("memory")) {
        given.insert("memory".to_owned(), json!(memory));
    }
    let key = target_key(&shows, state.app.platform);
    let open = state.tabs.tabs.iter().find(|tab| target_key(&tab.shows, state.app.platform) == key);
    let plan = |steps: Vec<Step>, after: Vec<After>| Plan {
        title: tab_text::plans::OPEN.to_owned(),
        steps,
        danger: Danger::None,
        touches: None,
        undo: Undo::Cannot { cannot: NOTHING_RECORDED.to_owned() },
        publishes: false,
        after,
    };
    if let Some(open) = open {
        given.insert("tab".to_owned(), json!(open.id));
        let step =
            app_step(tab_text::steps::activate(&step_name(state, &open.shows)), "tab.activate", Json::Object(given));
        return Ok(run(plan(vec![step], Vec::new())));
    }
    let name = step_name(state, &shows);
    let mut step_args = serde_json::Map::new();
    step_args.insert("shows".to_owned(), json!(shows));
    step_args.insert("background".to_owned(), Json::Bool(background));
    step_args.extend(given);
    if let Some(draft) = draft_of(args.get("draft")) {
        step_args.insert("draft".to_owned(), json!(draft));
    }
    let connecting = connection_of_shows(&shows)
        .filter(|connection| {
            !background && connection_state(&state.connections, connection) == ConnectionStateName::NotConnected
        })
        .map(|connection| After::Start {
            feature: "connection.connect".into(),
            target: Target::Connection { connection: connection.clone() },
            args: None,
        });
    let step = app_step(tab_text::steps::open(&name), "tab.open", Json::Object(step_args));
    Ok(run(plan(vec![step], connecting.into_iter().collect())))
}

/// The features ported whose areas do not list them in the registry yet.
fn unlisted() -> Vec<RunnableFeature> {
    use RunnableFeature::{Operation, Read};
    vec![
        Operation(OperationFeature { id: "tab.open", plan: tab_open }),
        Operation(c::add::FEATURE),
        Operation(c::allow_changes::FEATURE),
        Operation(c::connect::FEATURE),
        Read(c::copy_string::FEATURE),
        Operation(c::disconnect::FEATURE),
        Operation(c::duplicate::FEATURE),
        Operation(c::edit::FEATURE),
        Operation(c::export::FEATURE),
        Read(c::form::FEATURE),
        Operation(c::import::FEATURE),
        Operation(c::link_redis::FEATURE),
        Operation(c::move_to_folder::FEATURE),
        Operation(c::read_only::FEATURE),
        Operation(c::reconnect::FEATURE),
        Operation(c::remove_folder::FEATURE),
        Operation(c::rename_folder::FEATURE),
        Operation(c::save::FEATURE),
        Operation(c::secrets::FEATURE),
        Read(c::server_info::FEATURE),
        Operation(c::set_color::FEATURE),
        Read(c::state::FEATURE),
        Read(c::test::FEATURE),
        Operation(c::trust_host_key::FEATURE),
        Operation(c::unlink_redis::FEATURE),
        Read(w::check_update::CHECK_UPDATE),
        Operation(w::close::CLOSE),
        Operation(w::full_screen::FULL_SCREEN),
        Operation(w::open_data_folder::OPEN_DATA_FOLDER),
        Operation(w::open_link::OPEN_LINK),
        Operation(w::quit::QUIT),
        Operation(w::remember::REMEMBER),
        Operation(w::single_instance::SINGLE_INSTANCE),
        Operation(w::size::SIZE),
        Operation(p::run::RUN),
        Read(p::run::CONNECT_READ),
        Read(p::run::STATEMENTS_READ),
        Operation(p::stop::STOP),
        Read(p::target::DATABASES_READ),
        Operation(p::target::TARGET),
        Operation(k::connect::CONNECT),
        Operation(k::show::SHOW),
        Operation(k::stop::STOP),
        Operation(k::clear::CLEAR),
        Operation(k::clear_history::CLEAR_HISTORY),
        Operation(k::copy_reply::COPY_REPLY),
        Read(k::command_flags::COMMAND_FLAGS),
        Read(k::command_docs::COMMAND_DOCS),
    ]
}

/// The registry's features, and those it does not list yet.
pub struct AppFeatures;

impl Features for AppFeatures {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        static UNLISTED: OnceLock<HashMap<&'static str, RunnableFeature>> = OnceLock::new();
        Catalog.get(id).or_else(|| {
            UNLISTED
                .get_or_init(|| unlisted().into_iter().map(|feature| (feature.id(), feature)).collect())
                .get(id)
                .copied()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_features {
        use super::*;

        #[test]
        fn are_the_registry_s_first() {
            assert!(AppFeatures.get("settings.change").is_some());
            assert!(AppFeatures.get("connection.save").is_some());
            assert!(AppFeatures.get("tab.open").is_some());
            assert!(AppFeatures.get("nothing.at-all").is_none());
        }

        #[test]
        fn are_listed_once() {
            let all = unlisted();
            let ids: std::collections::HashSet<&str> = all.iter().map(RunnableFeature::id).collect();
            assert_eq!(ids.len(), all.len());
        }
    }
}
