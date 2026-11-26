//! Ported from `src/features/playground/index.ts`
//! The playground (`playground.*`): scripts of mongosh run against a connection, their results and their autocomplete.
//!
//! The core parses no JavaScript (D78, Q150): the rewriting of a script (`playground.rewrite`) and the finding of its
//! statements (`playground.statements`) run in the playground's process, with the TypeScript of
//! `src/shared/playground` bundled into its runtime. [`run`] says what that changes in the plan of a run.

pub mod autocomplete;
pub mod commands;
pub mod complete;
pub mod open;
pub mod open_file;
pub mod plans;
pub mod results;
pub mod rewrite;
pub mod run;
pub mod runtime;
pub mod save;
pub mod sessions;
pub mod show;
pub mod statements;
pub mod stop;
pub mod target;
pub mod text;
pub mod types;
pub mod writes;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start. Derivations and views are not listed: the process of a run and the
/// main process call `playground.rewrite`, `playground.runtime`, `playground.sessions` and `playground.writes`
/// directly.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(open::OPEN),
        RunnableFeature::Operation(open_file::OPEN_FILE),
        RunnableFeature::Operation(save::SAVE),
        RunnableFeature::Operation(target::TARGET),
        RunnableFeature::Operation(run::RUN),
        RunnableFeature::Operation(stop::STOP),
        RunnableFeature::Read(open_file::FILE_READ),
        RunnableFeature::Read(open_file::TEXT_READ),
        RunnableFeature::Read(open_file::REMEMBERED_READ),
        RunnableFeature::Read(save::FILE_READ),
        RunnableFeature::Read(save::WRITABLE_READ),
        RunnableFeature::Read(target::DATABASES_READ),
        RunnableFeature::Read(run::CONNECT_READ),
        RunnableFeature::Read(show::EDIT_READ),
        RunnableFeature::Read(results::LAYOUT_READ),
        RunnableFeature::Read(autocomplete::COLLECTIONS_READ),
        RunnableFeature::Read(autocomplete::SAMPLE_READ),
    ]
}

/// What the tests of the playground operations start from, as `test/unit/playground/context.ts`: Local (connected)
/// and the read-only Production, a playground tab **Playground 1** on Local and `shop` with its state, and the reading
/// of the plans.
#[cfg(test)]
pub(crate) mod testing {
    use datardo_shared::connection::{ConnectionStateName, ConnectionView, SavedConnection, SecretsSaved};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::{Answers, AppStep, Context, Outcome, Plan, Platform, StartedBy, Step};
    use datardo_shared::ids::{ConnectionId, FeatureId, TabId};
    use datardo_shared::json::Json;
    use datardo_shared::question::Question;
    use datardo_shared::state::connections::LiveConnection;
    use datardo_shared::state::playgrounds::{PlaygroundState, PlaygroundsState, ResultLayout};
    use datardo_shared::state::tabs::{Tab, TabShows};
    use datardo_shared::state::{AppState, Record, initial_state};
    use datardo_shared::target::Target;
    use std::sync::Arc;

    /// A saved MongoDB connection.
    pub(crate) fn mongo_connection(id: &str, name: &str, read_only: bool) -> ConnectionView {
        ConnectionView {
            saved: SavedConnection {
                id: ConnectionId::from(id),
                name: name.to_owned(),
                engine: EngineName::Mongodb,
                hosts: "db1:27017".to_owned(),
                folder: None,
                color: None,
                database_colors: None,
                collection_colors: None,
                excluded: None,
                exclusions: None,
                read_only,
                keeps_undo: true,
                tls: None,
                ssh: None,
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: Some("mongodb://ada@db1:27017/app".to_owned()),
            secrets: SecretsSaved { connection_string: true, password: true, ..SecretsSaved::default() },
        }
    }

    /// Local, a MongoDB connection that writes.
    pub(crate) fn local() -> ConnectionView {
        mongo_connection("c-local", "Local", false)
    }

    /// Production, a read-only MongoDB connection.
    pub(crate) fn production() -> ConnectionView {
        mongo_connection("c-prod", "Production", true)
    }

    /// Cache local, a Redis connection.
    pub(crate) fn cache() -> ConnectionView {
        let mut cache = mongo_connection("c-cache", "Cache local", false);
        cache.saved.engine = EngineName::Redis;
        cache.saved.hosts = "cache:6379".to_owned();
        cache.address = Some("redis://cache".to_owned());
        cache.secrets = SecretsSaved { connection_string: true, ..SecretsSaved::default() };
        cache
    }

    /// The tab of **Playground 1**.
    pub(crate) fn first_tab() -> TabId {
        TabId::from("t1")
    }

    /// A playground tab on a connection.
    pub(crate) fn playground_tab_of(id: &str, title: &str, connection: &ConnectionView) -> Tab {
        Tab {
            id: TabId::from(id),
            shows: TabShows::Playground {
                connection: connection.saved.id.clone(),
                title: title.to_owned(),
                file: None,
            },
            section: None,
            memory: None,
            last_active: 1.0,
            loaded: true,
            unsaved: None,
            draft: None,
        }
    }

    /// A playground tab on a connection, with its file.
    pub(crate) fn playground_file_tab_of(id: &str, title: &str, connection: &ConnectionView, file: &str) -> Tab {
        let mut tab = playground_tab_of(id, title, connection);
        if let TabShows::Playground { file: kept, .. } = &mut tab.shows {
            *kept = Some(file.to_owned());
        }
        tab
    }

    /// A playground's state, on `shop`, with this text.
    pub(crate) fn playground_of(text: &str) -> PlaygroundState {
        PlaygroundState {
            tab: first_tab(),
            default_database: "shop".to_owned(),
            text: text.to_owned(),
            saved_text: text.to_owned(),
            selection: None,
            run: None,
            result: None,
            failed_line: None,
            layout: ResultLayout::Table,
            closed: None,
        }
    }

    /// What a state is made of.
    pub(crate) struct Setup {
        /// The saved connections.
        pub(crate) saved: Vec<ConnectionView>,
        /// The connections connected.
        pub(crate) connected: Vec<ConnectionId>,
        /// The tabs.
        pub(crate) tabs: Vec<Tab>,
        /// The active tab; the first when `None`.
        pub(crate) active: Option<TabId>,
        /// The playgrounds.
        pub(crate) playgrounds: PlaygroundsState,
    }

    impl Default for Setup {
        /// Local and Production saved, Local connected, no tab.
        fn default() -> Self {
            Setup {
                saved: vec![local(), production()],
                connected: vec![local().saved.id],
                tabs: Vec::new(),
                active: None,
                playgrounds: Record::new(),
            }
        }
    }

    /// The app's state of a setup.
    pub(crate) fn state_of(setup: Setup) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.keychain = true;
        state.connections.saved = setup.saved;
        for id in setup.connected {
            state.connections.live.insert(
                id.as_str(),
                LiveConnection { state: ConnectionStateName::Connected, reason: None, server: None, latency_ms: None },
            );
        }
        state.tabs.active = setup.active.or_else(|| setup.tabs.first().map(|tab| tab.id.clone()));
        state.tabs.next_id = setup.tabs.len() as u64 + 1;
        state.tabs.tabs = setup.tabs;
        state.playgrounds = setup.playgrounds;
        state
    }

    /// The state with **Playground 1** open and active on Local and `shop`, with this playground.
    pub(crate) fn with_playground_state(playground: PlaygroundState, setup: Setup) -> AppState {
        let mut playgrounds = Record::new();
        playgrounds.insert(first_tab().as_str(), playground);
        state_of(Setup { tabs: vec![playground_tab_of("t1", "Playground 1", &local())], playgrounds, ..setup })
    }

    /// The state with **Playground 1** open and active on Local and `shop`, with this text.
    pub(crate) fn with_playground(text: &str) -> AppState {
        with_playground_state(playground_of(text), Setup::default())
    }

    /// A context of the feature on a state.
    pub(crate) fn context_of(feature: &str, state: AppState) -> Context {
        Context {
            feature: FeatureId::from(feature),
            now: 1_763_400_000_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// Answers from a JSON object.
    pub(crate) fn answers(value: Json) -> Answers {
        match value {
            Json::Object(object) => object,
            _ => Answers::new(),
        }
    }

    /// The plan of an outcome, which must be one.
    pub(crate) fn plan_of(outcome: Outcome) -> Plan {
        match outcome {
            Outcome::Run { plan } => *plan,
            other => panic!("Expected a plan, got {other:?}"),
        }
    }

    /// The question of an outcome, which must be one.
    pub(crate) fn question_of(outcome: Outcome) -> Question {
        match outcome {
            Outcome::Ask { question } => question,
            other => panic!("Expected a question, got {other:?}"),
        }
    }

    /// The app step of a plan with this action.
    pub(crate) fn app_step_of<'a>(plan: &'a Plan, action: &str) -> &'a AppStep {
        plan.steps
            .iter()
            .find_map(|step| match step {
                Step::App(step) if step.action == action => Some(step),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Expected an app step {action}"))
    }

    /// The arguments of the app step of a plan with this action.
    pub(crate) fn args_of(plan: &Plan, action: &str) -> Json {
        app_step_of(plan, action).args.clone()
    }
}
