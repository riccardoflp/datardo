//! Ported from `src/features/tab/index.ts`
//! The tab strip (`src/features/tab`). [`features`] lists the Operations of the tab area, as the runner starts them;
//! Derivations and views are not listed.

pub mod activate;
pub mod close;
pub mod close_many;
pub mod collapse_group;
pub mod commands;
pub mod connection_gone;
pub mod groups;
pub mod open;
pub mod reopen;
pub mod reorder;
pub mod restore;
pub mod same_target;
pub mod strip;
pub mod text;
pub mod title;
pub mod types;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(activate::FEATURE),
        RunnableFeature::Operation(restore::FEATURE),
        RunnableFeature::Operation(open::FEATURE),
        RunnableFeature::Operation(reorder::FEATURE),
        RunnableFeature::Operation(collapse_group::FEATURE),
        RunnableFeature::Operation(close::FEATURE),
        RunnableFeature::Operation(reopen::FEATURE),
        RunnableFeature::Operation(close_many::FEATURE),
    ]
}

/// What the tests of the tab area start from (`test/unit/tab/harness.ts`): the saved connections Local (MongoDB) and
/// Cache local (Redis), what tabs show, and the app's state with tabs opened, made active and closed through the
/// events of the strip, as the area's app actions would after `tab.open`, `tab.activate` and `tab.close`.
#[cfg(test)]
pub(crate) mod testing {
    use super::groups::{GroupLabel, GroupOptions, group_connections, groups};
    use super::open::draft_of;
    use super::restore::{Session, restored_session, session_of};
    use super::same_target::target_key;
    use super::strip::path_of;
    use super::title::{no_names, titled_tabs};
    use super::types::{connection_name, read_memory, read_tab_shows};
    use crate::nav::back::visit;
    use datardo_shared::color::ConnectionColor;
    use datardo_shared::connection::{ConnectionStateName, ConnectionView, SavedConnection, no_secrets_saved};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::{
        Answers, Context, OperationFeature, Outcome, Platform, StartedBy, Step, first_answers,
    };
    use datardo_shared::ids::FeatureId;
    use datardo_shared::ids::{ConnectionId, TabId};
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::connections::LiveConnection;
    use datardo_shared::state::nav::{NavHistory, NavPlace};
    use datardo_shared::state::tabs::{Tab, TabSeed, TabShows, TabsEvent, reduce_tabs};
    use datardo_shared::state::tabs::{TabMemory, active_tab_of, tab_connection_of};
    use datardo_shared::state::{AppState, initial_state};
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    /// A saved connection.
    pub(crate) fn saved(id: &str, name: &str, engine: EngineName) -> ConnectionView {
        ConnectionView {
            saved: SavedConnection {
                id: ConnectionId::from(id),
                name: name.to_owned(),
                engine,
                hosts: if engine == EngineName::Mongodb { "localhost:27017" } else { "localhost:6379" }.to_owned(),
                folder: None,
                color: None,
                database_colors: None,
                collection_colors: None,
                excluded: None,
                exclusions: None,
                read_only: false,
                keeps_undo: true,
                tls: None,
                ssh: None,
                queries_folder: None,
                publishes_to: None,
                oplog: None,
            },
            address: None,
            secrets: no_secrets_saved(),
        }
    }

    /// Local, on MongoDB, blue.
    pub(crate) fn local() -> ConnectionView {
        let mut connection = saved("local", "Local", EngineName::Mongodb);
        connection.saved.color = serde_json::from_value(serde_json::json!("blue")).ok();
        connection
    }

    /// Cache local, on Redis, green.
    pub(crate) fn cache_local() -> ConnectionView {
        let mut connection = saved("cache-local", "Cache local", EngineName::Redis);
        connection.saved.color = serde_json::from_value(serde_json::json!("green")).ok();
        connection
    }

    /// Staging, on MongoDB.
    pub(crate) fn staging() -> ConnectionView {
        saved("staging", "Staging", EngineName::Mongodb)
    }

    /// A page of the app.
    pub(crate) fn app_page(page: &str) -> TabShows {
        TabShows::App { page: page.to_owned(), edits: None, engine: None, folder: None }
    }

    /// A collection on a connection, Local when none is given.
    pub(crate) fn collection(name: &str, database: &str, connection: Option<ConnectionId>) -> TabShows {
        TabShows::Collection {
            connection: connection.unwrap_or_else(|| local().saved.id),
            database: database.to_owned(),
            collection: name.to_owned(),
            view: None,
        }
    }

    /// The keys of a Redis database, on Cache local when no connection is given.
    pub(crate) fn keys(database: u32, connection: Option<ConnectionId>) -> TabShows {
        TabShows::Keys {
            connection: connection.unwrap_or_else(|| cache_local().saved.id),
            database,
            namespace: None,
            separator: ":".to_owned(),
        }
    }

    /// A document of `shop.orders` on Local.
    pub(crate) fn document(id: &str, id_json: Option<&str>) -> TabShows {
        TabShows::Document {
            connection: local().saved.id,
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            id: id.to_owned(),
            id_json: id_json.map(str::to_owned),
            new_document: None,
            view: None,
        }
    }

    /// The Home page.
    pub(crate) fn home() -> TabShows {
        app_page("home")
    }

    /// `shop.orders` of Local.
    pub(crate) fn orders() -> TabShows {
        collection("orders", "shop", None)
    }

    /// `shop.users` of Local.
    pub(crate) fn users() -> TabShows {
        collection("users", "shop", None)
    }

    /// The app's state with these connections saved, and nothing open.
    pub(crate) fn harness_of(connections: Vec<ConnectionView>) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.keychain = true;
        state.connections.saved = connections;
        state
    }

    /// The app's state with Local and Cache local saved, and nothing open.
    pub(crate) fn harness() -> AppState {
        harness_of(vec![local(), cache_local()])
    }

    /// What a tab shows as a key of the strip: a closed tab of the same key is forgotten when one opens.
    fn key_of(shows: &TabShows) -> String {
        serde_json::to_string(shows).unwrap()
    }

    /// The state with each of these opened in turn and made active, as `tab.open` does: a tab that shows the same is
    /// made active instead.
    pub(crate) fn open_tabs(mut state: AppState, shown: &[TabShows]) -> AppState {
        for shows in shown {
            let open = state.tabs.tabs.iter().find(|tab| &tab.shows == shows).map(|tab| tab.id.clone());
            let event = match open {
                Some(tab) => TabsEvent::Activated { tab, at: 0.0 },
                None => TabsEvent::Opened {
                    seed: TabSeed { shows: shows.clone(), section: None, memory: None, draft: None },
                    key: key_of(shows),
                    background: false,
                    place: None,
                    at: 0.0,
                },
            };
            state.tabs = reduce_tabs(state.tabs, &event);
        }
        state
    }

    /// The four tabs of the cards: Home, `orders` and `users` of Local, the keys of Cache local, with `users` active.
    pub(crate) fn four_tabs() -> AppState {
        open_tabs(harness(), &[home(), orders(), users(), keys(0, None), users()])
    }

    /// The state with a tab made active.
    pub(crate) fn activate_tab(mut state: AppState, tab: &TabId) -> AppState {
        state.tabs = reduce_tabs(state.tabs, &TabsEvent::Activated { tab: tab.clone(), at: 0.0 });
        state
    }

    /// The state with a tab closed, kept for **Reopen closed tab**.
    pub(crate) fn close_tab(mut state: AppState, tab: &TabId) -> AppState {
        let key = state.tabs.tabs.iter().find(|each| &each.id == tab).map(|each| key_of(&each.shows));
        state.tabs = reduce_tabs(state.tabs, &TabsEvent::Closed { tab: tab.clone(), key, at: 0.0 });
        state
    }

    /// The state with a connection in a state.
    pub(crate) fn set_state(mut state: AppState, connection: &ConnectionId, name: ConnectionStateName) -> AppState {
        let live = LiveConnection { state: name, reason: None, server: None, latency_ms: None };
        state.connections.live.insert(connection.as_str(), live);
        state
    }

    /// The titles of the open tabs, in the order of the strip.
    pub(crate) fn titles(state: &AppState) -> Vec<String> {
        titled_tabs(&state.tabs.tabs, &no_names).into_iter().map(|(_, title)| title).collect()
    }

    /// The open tab of a title.
    pub(crate) fn tab_titled<'a>(state: &'a AppState, title: &str) -> &'a Tab {
        let titled = titled_tabs(&state.tabs.tabs, &no_names);
        let id = titled.iter().find(|(_, each)| each == title).map(|(id, _)| id.clone()).unwrap();
        state.tabs.tabs.iter().find(|tab| tab.id == id).unwrap()
    }

    /// The app's state, the tab actions of the main process carried out on it, and how to start the area's features
    /// (`test/unit/tab/harness.ts`): the plans of the area are carried out as `src/main/actions/tab.ts` does, through
    /// the one reducer; steps of other areas (a recent place of Go to) are recorded and not carried out.
    pub(crate) struct Harness {
        /// The app's state.
        pub(crate) state: AppState,
        /// The features the save of a tab started (`saveDocumentTab`), each with its arguments.
        pub(crate) started: Vec<(String, Json)>,
        /// The steps of other areas that were not carried out.
        pub(crate) skipped: Vec<String>,
    }

    impl Harness {
        /// Local and Cache local saved, and nothing open.
        pub(crate) fn new() -> Self {
            Self::of(vec![local(), cache_local()])
        }

        /// These connections saved, and nothing open.
        pub(crate) fn of(connections: Vec<ConnectionView>) -> Self {
            Self { state: harness_of(connections), started: Vec::new(), skipped: Vec::new() }
        }

        /// The four tabs of the cards: Home, `orders` and `users` of Local, the keys of Cache local, `users` active.
        pub(crate) fn four_tabs() -> Self {
            let mut h = Self::new();
            for shows in [home(), orders(), users(), keys(0, None), users()] {
                h.open(&shows, false);
            }
            h
        }

        /// A context on the state, for a feature.
        pub(crate) fn context(&self, feature: &str) -> Context {
            Context {
                feature: FeatureId::from(feature),
                now: 0.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(self.state.clone()),
                zone: datardo_shared::zone::LocalZone::UTC,
            }
        }

        /// Plans with the feature, started with `args`, and carries out its app steps.
        pub(crate) fn start(&mut self, feature: OperationFeature, args: Json) -> Outcome {
            self.start_with(feature, first_answers(args))
        }

        /// Plans with the feature and these answers, and carries out its app steps.
        pub(crate) fn start_with(&mut self, feature: OperationFeature, answers: Answers) -> Outcome {
            let outcome = (feature.plan)(&self.context(feature.id), &answers).unwrap();
            if let Outcome::Run { plan } = &outcome {
                for step in &plan.steps {
                    let done = match step {
                        Step::App(app) => self.carry_out(&app.action, &app.args),
                        _ => false,
                    };
                    if !done {
                        self.skipped.push(step.text().to_owned());
                    }
                }
            }
            outcome
        }

        /// Opens a tab, as `tab.open` does.
        pub(crate) fn open(&mut self, shows: &TabShows, background: bool) -> Outcome {
            self.start(super::open::FEATURE, json!({ "shows": to_json(shows), "background": background }))
        }

        /// Changes the tabs.
        pub(crate) fn dispatch(&mut self, event: TabsEvent) {
            self.state.tabs = reduce_tabs(std::mem::take(&mut self.state.tabs), &event);
        }

        /// The open tab of a title.
        pub(crate) fn tab(&self, title: &str) -> &Tab {
            tab_titled(&self.state, title)
        }

        /// `{ tab }` of the open tab of a title.
        pub(crate) fn on(&self, title: &str) -> Json {
            json!({ "tab": self.tab(title).id.as_str() })
        }

        /// The titles of the open tabs, in the order of the strip.
        pub(crate) fn titles(&self) -> Vec<String> {
            titles(&self.state)
        }

        /// The title of the active tab.
        pub(crate) fn active(&self) -> Option<String> {
            let active = self.state.tabs.active.as_ref()?;
            let titled = titled_tabs(&self.state.tabs.tabs, &no_names);
            titled.into_iter().find(|(id, _)| id == active).map(|(_, title)| title)
        }

        /// The texts of the steps of a plan.
        pub(crate) fn step_texts(outcome: &Outcome) -> Vec<String> {
            match outcome {
                Outcome::Run { plan } => plan.steps.iter().map(|step| step.text().to_owned()).collect(),
                _ => panic!("not a plan: {outcome:?}"),
            }
        }

        /// The actions of the app steps of a plan.
        pub(crate) fn step_actions(outcome: &Outcome) -> Vec<String> {
            match outcome {
                Outcome::Run { plan } => plan
                    .steps
                    .iter()
                    .filter_map(|step| match step {
                        Step::App(app) => Some(app.action.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => panic!("not a plan: {outcome:?}"),
            }
        }

        /// What `session.json` keeps of the open tabs at quit (`saveTabsNow`).
        pub(crate) fn quit(&self, restore_on: bool) -> Session {
            session_of(&self.state.tabs, restore_on)
        }

        /// A Datardo started with these connections and the saved tabs restored (`openSavedTabs`), the active tab the
        /// first place of **Back**.
        pub(crate) fn started(connections: Vec<ConnectionView>, restore_on: bool, session: &Session) -> Self {
            let mut h = Self::of(connections);
            let saved: Vec<ConnectionId> = h.state.connections.saved.iter().map(|each| each.saved.id.clone()).collect();
            let is_saved = |connection: &ConnectionId| saved.contains(connection);
            let restored = restored_session(session, restore_on, Some(&is_saved));
            h.dispatch(TabsEvent::Restored {
                tabs: restored.tabs,
                active: restored.active,
                collapsed: restored.collapsed,
                at: 0.0,
            });
            if let Some(active) = active_tab_of(&h.state.tabs) {
                let place = place_of(&h.state, active);
                if place.connection.is_some() {
                    h.state.nav.current = place.connection.clone();
                }
                h.state.nav.history = NavHistory { places: vec![place], index: 0 };
            }
            h
        }

        fn tab_of(&self, args: &Json) -> Tab {
            let id = args["tab"].as_str().unwrap();
            self.state.tabs.tabs.iter().find(|tab| tab.id == id).cloned().unwrap()
        }

        /// Makes the window follow the active tab when it changed: its connection becomes current, its place is
        /// visited (`followActive`).
        fn follow_active(&mut self, before: Option<&TabId>) {
            let Some(active) = active_tab_of(&self.state.tabs) else { return };
            if Some(&active.id) == before {
                return;
            }
            let place = place_of(&self.state, active);
            let connection = tab_connection_of(active).cloned();
            self.state.nav.history = visit(&self.state.nav.history, place);
            if connection.is_some() {
                self.state.nav.current = connection;
            }
        }

        fn changed(&mut self, tab: TabId, section: Option<String>, memory: Option<TabMemory>) {
            if section.is_some() || memory.is_some() {
                self.dispatch(TabsEvent::Changed { tab, section, memory, unsaved: None, draft: None });
            }
        }

        /// Carries out an app step of the tab area, as `src/main/actions/tab.ts` does; `false` for another area's.
        pub(crate) fn carry_out(&mut self, action: &str, args: &Json) -> bool {
            let before = self.state.tabs.active.clone();
            match action {
                "tab.open" => self.open_tab(args),
                "tab.activate" => {
                    let tab = self.tab_of(args).id;
                    if let Some(shows) = read_tab_shows(&args["shows"]) {
                        self.dispatch(TabsEvent::ShowsChanged { tab: tab.clone(), shows });
                    }
                    let section = args["section"].as_str().map(str::to_owned);
                    self.changed(tab.clone(), section, read_memory(&args["memory"]));
                    self.dispatch(TabsEvent::Activated { tab, at: 0.0 });
                }
                "tab.close" => {
                    let tab = self.tab_of(args);
                    let never_saved = matches!(tab.shows, TabShows::Playground { file: None, .. });
                    let remembered = args["forget"] != true && !never_saved;
                    let key = remembered.then(|| target_key(&tab.shows, self.state.app.platform));
                    self.dispatch(TabsEvent::Closed { tab: tab.id, key, at: 0.0 });
                }
                "tab.move" => {
                    let tab = self.tab_of(args).id;
                    self.dispatch(TabsEvent::Moved { tab, to: args["to"].as_i64().unwrap_or(0) });
                }
                "tab.collapse" => {
                    let connection = ConnectionId::from(args["connection"].as_str().unwrap());
                    self.dispatch(TabsEvent::Collapsed { connection, collapsed: args["collapsed"] == true });
                }
                "tab.keep-draft" => {
                    let tab = self.tab_of(args).id;
                    let draft = draft_of(args.get("draft"));
                    let unsaved = Some(draft.is_some());
                    self.dispatch(TabsEvent::Changed { tab, section: None, memory: None, unsaved, draft: Some(draft) });
                }
                "tab.save" => self.save_tab(args),
                _ => return false,
            }
            self.follow_active(before.as_ref());
            true
        }

        /// `openTab`: opens a tab, or makes the tab that shows the same thing active and gives it what came with it.
        fn open_tab(&mut self, args: &Json) {
            let seed = TabSeed {
                shows: read_tab_shows(&args["shows"]).unwrap(),
                section: args["section"].as_str().map(str::to_owned),
                memory: read_memory(&args["memory"]),
                draft: draft_of(args.get("draft")),
            };
            let background = args["background"] == true;
            let platform = self.state.app.platform;
            let key = target_key(&seed.shows, platform);
            let open = self.state.tabs.tabs.iter().find(|tab| target_key(&tab.shows, platform) == key);
            match open.map(|tab| tab.id.clone()) {
                None => {
                    let place = args["place"].as_f64().map(|place| place as i64);
                    self.dispatch(TabsEvent::Opened { seed, key, background, place, at: 0.0 });
                }
                Some(tab) => {
                    self.changed(tab.clone(), seed.section, seed.memory);
                    if !background {
                        self.dispatch(TabsEvent::Activated { tab, at: 0.0 });
                    }
                }
            }
        }

        /// `saveDocumentTab`, with the save of the document done.
        fn save_tab(&mut self, args: &Json) {
            let tab = self.tab_of(args);
            let TabShows::Document { new_document, .. } = &tab.shows else { panic!("Datardo cannot save this tab.") };
            let feature = if new_document.is_none() { "document.save" } else { "document.insert-from-tab" };
            self.started.push((feature.to_owned(), json!({ "tab": tab.id.as_str() })));
            let saved = TabsEvent::Changed {
                tab: tab.id,
                section: None,
                memory: None,
                unsaved: Some(false),
                draft: Some(None),
            };
            self.dispatch(saved);
        }
    }

    /// The place of a tab, for **Back** and **Forward** (`placeOf` of `src/main/tabs.ts`).
    pub(crate) fn place_of(state: &AppState, tab: &Tab) -> NavPlace {
        NavPlace {
            shows: target_key(&tab.shows, state.app.platform),
            path: path_of(state, &tab.shows),
            page: match &tab.shows {
                TabShows::App { page, .. } => Some(page.clone()),
                _ => None,
            },
            connection: tab_connection_of(tab).cloned(),
            section: tab.section.clone(),
        }
    }

    /// A tab of a group of the strip, as the tests read it: its title, its color and whether it is active.
    #[derive(Clone, PartialEq, Debug)]
    pub(crate) struct DrawnTab {
        /// Its title, told apart from those of the other tabs.
        pub title: String,
        /// The color of its icon.
        pub color: Option<ConnectionColor>,
        /// Whether it is the active tab.
        pub active: bool,
    }

    /// A group of the strip, as the tests read it.
    #[derive(Clone, PartialEq, Debug)]
    pub(crate) struct DrawnGroup {
        /// The connection; none for the app's group.
        pub connection: Option<ConnectionId>,
        /// Its label; none for the app's group.
        pub label: Option<GroupLabel>,
        /// Whether it is collapsed.
        pub collapsed: bool,
        /// How many tabs it has.
        pub count: usize,
        /// The tabs it draws.
        pub tabs: Vec<DrawnTab>,
    }

    /// The groups of the strip (`tab.groups`) with the options the state gives them, and the tabs each draws.
    pub(crate) fn drawn_groups(state: &AppState) -> Vec<DrawnGroup> {
        let names = |id: &ConnectionId| Some(connection_name(state, id));
        let titles = titled_tabs(&state.tabs.tabs, &names);
        let options = GroupOptions {
            collapsed: state.tabs.collapsed.clone(),
            active: state.tabs.active.clone(),
            current: state.nav.current.clone(),
        };
        groups(&state.tabs.tabs, &group_connections(state), &options)
            .into_iter()
            .map(|group| DrawnGroup {
                connection: group.connection,
                label: group.label,
                collapsed: group.collapsed,
                count: group.tabs.len(),
                tabs: group
                    .shown
                    .iter()
                    .map(|tab| DrawnTab {
                        title: titles
                            .iter()
                            .find(|(id, _)| *id == tab.id)
                            .map(|(_, title)| title.clone())
                            .unwrap_or_default(),
                        color: group.colors.get(tab.id.as_str()).cloned(),
                        active: state.tabs.active.as_ref() == Some(&tab.id),
                    })
                    .collect(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Harness, local, orders};
    use super::*;
    use datardo_shared::feature::{OperationFeature, first_answers};
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::tabs::TabsEvent;
    use serde_json::json;

    /// What the TypeScript gave on the same tabs (scripts/fixtures/tab-plans.ts).
    fn fixtures() -> Json {
        serde_json::from_str(include_str!("../../tests/fixtures/tab/plans.json")).unwrap()
    }

    fn planned(h: &Harness, feature: OperationFeature, args: Json) -> Json {
        to_json(&(feature.plan)(&h.context(feature.id), &first_answers(args)).unwrap())
    }

    #[test]
    fn lists_the_operations_of_the_area_as_the_runner_starts_them() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(
            ids,
            [
                "tab.activate",
                "tab.restore",
                "tab.open",
                "tab.reorder",
                "tab.collapse-group",
                "tab.close",
                "tab.reopen",
                "tab.close-many",
            ]
        );
    }

    #[test]
    fn writes_the_plans_as_the_typescript_does() {
        let expected = fixtures();
        let mut one = Harness::of(vec![local()]);
        let playground = json!({ "kind": "playground", "connection": "local", "title": "" });
        let args = json!({ "shows": playground, "section": "Run", "background": true });
        assert_eq!(planned(&one, open::FEATURE, args), expected["openPlayground"]);
        let asked = json!({ "shows": to_json(&orders()), "memory": { "query": "{}" }, "section": "Indexes" });
        assert_eq!(planned(&one, open::FEATURE, asked.clone()), expected["openNew"]);
        one.open(&orders(), false);
        assert_eq!(planned(&one, open::FEATURE, asked), expected["openSame"]);

        assert_eq!(to_json(&close::changes_question("orders · 7", "changes:tab-1")), expected["question"]);

        let mut closing = Harness::four_tabs();
        let tab = closing.tab("orders").id.clone();
        let section = Some("Indexes".to_owned());
        closing.dispatch(TabsEvent::Changed { tab, section, memory: None, unsaved: None, draft: None });
        let args = json!({ "which": "connection", "connection": "local" });
        assert_eq!(planned(&closing, close_many::FEATURE, args), expected["closeMany"]);
        assert_eq!(planned(&closing, reorder::FEATURE, json!("left")), expected["reorder"]);
        closing.start(close::FEATURE, closing.on("orders"));
        assert_eq!(planned(&closing, reopen::FEATURE, Json::Null), expected["reopen"]);
        let args = json!({ "connection": "local", "collapsed": true });
        assert_eq!(planned(&closing, collapse_group::FEATURE, args), expected["collapse"]);
        let users = closing.tab("users").id.clone();
        let args = json!({ "tab": users.as_str(), "draft": { "text": "a", "original": "b" } });
        assert_eq!(planned(&closing, restore::FEATURE, args), expected["keepDraft"]);
        assert_eq!(planned(&closing, restore::FEATURE, json!("save")), expected["saveSession"]);
    }
}
