//! Ported from `src/features/advisor/show.ts`
//! Feature: advisor.show
//!
//! The Index advisor page: for a scope (a connection, a database or a collection), the indexes to create, the
//! redundant ones and the unused ones, with what they were computed from, and the buttons that act on an advice.
//! `view` says what the page shows from its state; `plan` is what the tree and Go to start: the tab of the scope, one
//! per scope; `parts/reading.rs` says which reads follow each other. Nothing is read on a timer. Ported from
//! Mongoster's `src/webview/advisor.ts`.
//!
//! The TypeScript wrote the times in the local time of its process; here the zone is given in
//! [`AdvisorPageState::zone`].

use super::analyze::advice;
use super::parts::advice_items::{CreateItem, IndexItem, ItemsInput, create_item, redundant_item, unused_item};
use super::parts::reading::AnalysisRead;
use super::parts::sources::{SourcesInput, SourcesView, sources_view, summary_text};
use super::read_indexes::ScopeIndexes;
use super::read_slow_operations::ScopeSlowOperations;
use super::text;
use super::types::{Advice, AdvisorConnection, Scope, advisor_connection, scope_of, start_args};
use crate::monitor::parts::units::clock_text;
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::TabShows;
use datardo_shared::zone::LocalZone;
use serde::Serialize;

/// The page's name in its path.
pub const ADVISOR_PAGE: &str = "advisor";

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct AdvisorPageState {
    /// The connection.
    pub connection: AdvisorConnection,
    /// The scope.
    pub scope: Scope,
    /// The time it is drawn at, in milliseconds since 1970.
    pub now: f64,
    /// Whether the reads run.
    pub analyzing: bool,
    /// When the last analysis was made.
    pub analyzed_at: Option<f64>,
    /// The last analysis (`parts/reading.rs › analysis_of`); absent the first time, while it is read.
    pub read: Option<AnalysisRead>,
    /// The advices whose queries are all shown.
    pub expanded: Vec<String>,
    /// The local time zone the times are written in.
    pub zone: LocalZone,
}

/// One of the three lists, with the number of its advices and what it says when it is empty.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct AdviceList<T> {
    /// Its heading.
    pub heading: String,
    /// The number of its advices.
    pub count: usize,
    /// Its items.
    pub items: Vec<T>,
    /// What it says when it is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
}

/// The list of the unused indexes, with its note.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct UnusedList {
    /// The list.
    #[serde(flatten)]
    pub list: AdviceList<IndexItem>,
    /// What it says of how use is counted.
    pub note: String,
}

/// The three lists.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct AdviceLists {
    /// The indexes to create.
    pub create: AdviceList<CreateItem>,
    /// The redundant indexes.
    pub redundant: AdviceList<IndexItem>,
    /// The unused and hidden indexes.
    pub unused: UnusedList,
}

/// **Refresh**, or **Analyzing…** while the reads run.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RefreshView {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
    /// Whether it can be clicked.
    pub enabled: bool,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvisorToolbar {
    /// The scope: *every database*, `shop`, `shop.orders`.
    pub scope: String,
    /// *Analyzed at 14:02:11*, once analyzed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyzed_at: Option<String>,
    /// **Refresh**.
    pub refresh: RefreshView,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct AdvisorPageView {
    /// The name of the tab.
    pub title: String,
    /// The toolbar.
    pub toolbar: AdvisorToolbar,
    /// The summary, or *Reading the indexes and the slow operations…* the first time.
    pub summary: String,
    /// Where the slow operations come from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sources: Option<SourcesView>,
    /// The server's message, in place of the lists, when the databases or the collections cannot be listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The three lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lists: Option<AdviceLists>,
    /// **Read-only** in the status line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// The scope as the page writes it: *every database*, `shop`, `shop.orders`.
#[must_use]
pub fn scope_text(scope: &Scope) -> String {
    match scope {
        Scope::Connection => text::toolbar::EVERY_DATABASE.to_owned(),
        Scope::Database { database } => database.clone(),
        Scope::Collection { database, collection } => format!("{database}.{collection}"),
    }
}

/// The name of the tab of a scope: `Index advisor`, `Index advisor · shop`, `Index advisor · shop.orders`.
#[must_use]
pub fn tab_title(scope: &Scope) -> String {
    match scope {
        Scope::Connection => text::tab(None),
        _ => text::tab(Some(&scope_text(scope))),
    }
}

fn list_of<T>(heading: &str, items: Vec<T>, empty: &str) -> AdviceList<T> {
    AdviceList {
        heading: heading.to_owned(),
        count: items.len(),
        empty: items.is_empty().then(|| empty.to_owned()),
        items,
    }
}

fn lists_of(state: &AdvisorPageState, indexes: &ScopeIndexes, slow: &ScopeSlowOperations) -> AdviceLists {
    let result = advice(&indexes.collections, &slow.operations, state.now);
    let input = ItemsInput {
        connection: state.connection.id.clone(),
        read_only: state.connection.read_only,
        scope: state.scope.clone(),
        now: state.now,
        expanded: state.expanded.clone(),
        zone: state.zone,
    };
    let mut create = Vec::new();
    let mut redundant = Vec::new();
    let mut unused = Vec::new();
    for each in &result.advices {
        match each {
            Advice::Create(advice) => create.push(create_item(&input, advice)),
            Advice::Redundant(advice) => redundant.push(redundant_item(&input, advice)),
            Advice::Unused(advice) => unused.push(unused_item(&input, advice)),
        }
    }
    let note = if result.too_recent == 0 {
        text::unused::NOTE.to_owned()
    } else {
        format!("{} {}", text::unused::NOTE, text::unused::too_recent(result.too_recent))
    };
    AdviceLists {
        create: list_of(
            text::lists::CREATE,
            create,
            if slow.operations.is_empty() { text::empty::NO_SLOW_OPERATIONS } else { text::empty::CREATE },
        ),
        redundant: list_of(text::lists::REDUNDANT, redundant, text::empty::REDUNDANT),
        unused: UnusedList {
            list: list_of(
                text::lists::UNUSED,
                unused,
                if result.too_recent > 0 { text::empty::UNUSED_TOO_RECENT } else { text::empty::UNUSED },
            ),
            note,
        },
    }
}

/// The parts of the page that come from the analysis: the summary, the sources, the error, the lists.
struct Analyzed {
    summary: String,
    sources: Option<SourcesView>,
    error: Option<String>,
    lists: Option<AdviceLists>,
}

fn analyzed_parts(state: &AdvisorPageState) -> Analyzed {
    match &state.read {
        None => Analyzed { summary: text::summary::LOADING.to_owned(), sources: None, error: None, lists: None },
        Some(AnalysisRead::Failed { message }) => {
            Analyzed { summary: String::new(), sources: None, error: Some(message.clone()), lists: None }
        }
        Some(AnalysisRead::Read { indexes, slow }) => {
            let lists = lists_of(state, indexes, slow);
            let suggestions = lists.create.count + lists.redundant.count + lists.unused.list.count;
            let input = SourcesInput {
                connection: state.connection.id.clone(),
                read_only: state.connection.read_only,
                now: state.now,
            };
            Analyzed {
                summary: summary_text(indexes, suggestions),
                sources: Some(sources_view(&input, indexes, slow)),
                error: None,
                lists: Some(lists),
            }
        }
    }
}

/// Feature: advisor.show — what the page shows.
#[must_use]
pub fn view(state: &AdvisorPageState) -> AdvisorPageView {
    let analyzed = analyzed_parts(state);
    AdvisorPageView {
        title: tab_title(&state.scope),
        toolbar: AdvisorToolbar {
            scope: scope_text(&state.scope),
            analyzed_at: state.analyzed_at.map(|at| text::toolbar::analyzed_at(&clock_text(at, &state.zone))),
            refresh: RefreshView {
                label: if state.analyzing { text::toolbar::ANALYZING } else { text::toolbar::REFRESH }.to_owned(),
                tooltip: text::toolbar::REFRESH_TOOLTIP.to_owned(),
                enabled: !state.analyzing,
            },
        },
        summary: analyzed.summary,
        sources: analyzed.sources,
        error: analyzed.error,
        lists: analyzed.lists,
        status: state.connection.read_only.then(|| text::READ_ONLY_STATUS.to_owned()),
    }
}

/// Feature: advisor.show — the tree's **Index advisor** and Go to's: the tab of the scope, opened or made active.
///
/// # Errors
/// None: a connection that is not a saved MongoDB one opens nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = advisor_connection(context, &args);
    let saved = connection.as_ref().and_then(|connection| saved_connection(&context.state.connections, &connection.id));
    let Some(connection) = connection.filter(|_| saved.is_some_and(|saved| saved.saved.engine == EngineName::Mongodb))
    else {
        return Ok(run(app_plan(text::OPEN_PLAN, vec![], vec![])));
    };
    let scope = scope_of(context, &args);
    let (database, of) = match &scope {
        Scope::Connection => (None, None),
        Scope::Database { database } => (Some(database.clone()), None),
        Scope::Collection { database, collection } => (Some(database.clone()), Some(vec![collection.clone()])),
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection: connection.id,
                title: tab_title(&scope),
                page: ADVISOR_PAGE.to_owned(),
                database,
                of,
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "advisor.show", plan };

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/show.test.ts` whose subject is the page and its tab.

    mod advisor_show {
        use super::super::*;
        use crate::advisor::parts::reading::{AnalysisInput, NOTHING_READ, next_read};
        use crate::advisor::read_slow_operations::ProfilerSource;
        use crate::advisor::testing::{
            DAY, OperationGiven, by_customer, collection_of, index, indexes_of, operation, orders, shop, slow_of,
            state_of,
        };
        use crate::advisor::types::FailedCollection;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{NOW, context_on, local, monitor_state, plan_of, started_with};
        use datardo_shared::json::to_json;
        use datardo_shared::target::Target;
        use serde_json::json;

        fn with_target(target: Target) -> Context {
            Context { target, ..context_on("advisor.show", &local(), monitor_state()) }
        }

        #[track_caller]
        fn lists_of_view(shown: &AdvisorPageView) -> &AdviceLists {
            match &shown.lists {
                Some(lists) => lists,
                None => panic!("Expected the lists."),
            }
        }

        fn slow_by_customer() -> ScopeSlowOperations {
            ScopeSlowOperations { operations: by_customer(), ..slow_of() }
        }

        #[test]
        fn from_the_pages_of_local_the_page_analyzes_every_database_but_admin_local_and_config_and_names_shop_orders() {
            let input =
                AnalysisInput { connection: local().saved.id, scope: Scope::Connection, fallback: "test".to_owned() };
            assert_match(&next_read(&input, &NOTHING_READ).map(|need| need.args), &json!({ "step": "databases" }));
            let shown =
                view(&state_of(Scope::Connection, indexes_of(vec![orders()], vec![]), slow_by_customer(), false));
            assert_eq!(shown.toolbar.scope, "every database");
            assert_eq!(lists_of_view(&shown).create.items[0].collection, "shop.orders");
            let from_shop = view(&state_of(shop(), indexes_of(vec![orders()], vec![]), slow_by_customer(), false));
            assert_eq!(lists_of_view(&from_shop).create.items[0].collection, "orders");
        }

        #[test]
        fn opens_one_tab_per_scope_named_index_advisor_index_advisor_shop_index_advisor_shop_orders() {
            let connection = local().saved.id;
            let tabs: Vec<_> = [
                Target::Connection { connection: connection.clone() },
                Target::Database { connection: connection.clone(), database: "shop".to_owned() },
                Target::Collection {
                    connection: connection.clone(),
                    database: "shop".to_owned(),
                    collection: "orders".to_owned(),
                },
            ]
            .into_iter()
            .map(|target| to_json(&plan_of(plan(&with_target(target), &started_with(Json::Null))))["steps"][0].clone())
            .collect();
            let shows = |more: Json| {
                let mut shows = json!({ "kind": "page", "connection": connection, "page": "advisor" });
                if let (Some(fields), Json::Object(more)) = (shows.as_object_mut(), more) {
                    fields.extend(more);
                }
                shows
            };
            assert_match(
                &tabs[0],
                &json!({
                    "action": "tab.open",
                    "args": { "shows": shows(json!({ "title": "Index advisor" })), "background": false },
                }),
            );
            assert_match(
                &tabs[1],
                &json!({ "args": { "shows": shows(json!({ "title": "Index advisor · shop", "database": "shop" })) } }),
            );
            assert_match(
                &tabs[2],
                &json!({
                    "args": {
                        "shows": shows(json!({ "title": "Index advisor · shop.orders", "database": "shop", "of": ["orders"] })),
                    },
                }),
            );
            assert_eq!(
                tab_title(&Scope::Collection { database: "shop".to_owned(), collection: "orders".to_owned() }),
                "Index advisor · shop.orders"
            );
        }

        #[test]
        fn when_the_indexes_of_shop_audit_cannot_be_read_shop_audit_message_and_the_advice_for_the_others() {
            let failed = vec![FailedCollection {
                namespace: "shop.audit".to_owned(),
                message: "not authorized on shop to execute command".to_owned(),
            }];
            let shown = view(&state_of(shop(), indexes_of(vec![orders()], failed), slow_by_customer(), false));
            let notes = to_json(&shown.sources.as_ref().map(|sources| &sources.notes));
            let expected = json!({ "text": "shop.audit: not authorized on shop to execute command", "buttons": [] });
            assert!(notes.as_array().is_some_and(|notes| notes.contains(&expected)), "{notes:#}");
            assert_eq!(lists_of_view(&shown).create.count, 1);
        }

        #[test]
        fn on_a_read_only_connection_the_lists_are_complete_the_buttons_that_change_an_index_are_disabled_no_turn_on() {
            let mut indexes = orders().indexes;
            indexes.push(index("note_1", &json!({ "note": 1 }), &json!({ "uses": 0, "since": NOW - 12.0 * DAY })));
            indexes.push(index("status_1_at_1", &json!({ "status": 1, "at": 1 }), &json!({})));
            let collection = collection_of("shop.orders", indexes);
            let off = ScopeSlowOperations {
                profilers: vec![ProfilerSource {
                    database: "shop".to_owned(),
                    level: Some(0.0),
                    operations: 0,
                    error: None,
                }],
                ..slow_by_customer()
            };
            let shown = view(&state_of(shop(), indexes_of(vec![collection], vec![]), off, true));
            let lists = lists_of_view(&shown);
            assert_eq!([lists.create.count, lists.redundant.count, lists.unused.list.count], [1, 1, 1]);
            let changing: Vec<_> = std::iter::once(&lists.create.items[0].create)
                .chain(&lists.redundant.items[0].buttons)
                .chain(&lists.unused.list.items[0].buttons)
                .collect();
            assert_eq!(changing.len(), 5);
            for button in changing {
                assert_match(button, &json!({ "enabled": false, "tooltip": "The connection is read-only" }));
            }
            assert_match(&lists.create.items[0].queries[0].open, &json!({ "enabled": true }));
            let buttons: Vec<_> =
                shown.sources.iter().flat_map(|sources| &sources.notes).flat_map(|each| &each.buttons).collect();
            assert!(buttons.is_empty());
            assert_eq!(shown.status.as_deref(), Some("Read-only"));
        }

        #[test]
        fn the_first_time_it_says_reading_the_indexes_and_the_slow_operations_refresh_reads_analyzing_while_reading() {
            let first = AdvisorPageState {
                read: None,
                analyzed_at: None,
                analyzing: true,
                ..state_of(Scope::Connection, indexes_of(vec![], vec![]), slow_of(), false)
            };
            let shown = view(&first);
            assert_eq!(shown.summary, "Reading the indexes and the slow operations…");
            assert_json(
                &shown.toolbar,
                &json!({
                    "scope": "every database",
                    "refresh": {
                        "label": "Analyzing…",
                        "tooltip": "Read the indexes and the slow operations again",
                        "enabled": false,
                    },
                }),
            );
            let done = view(&state_of(Scope::Connection, indexes_of(vec![], vec![]), slow_of(), false));
            assert_eq!(done.toolbar.analyzed_at, Some(format!("Analyzed at {}", clock_text(NOW, &LocalZone::UTC))));
            assert_match(&done.toolbar.refresh, &json!({ "label": "Refresh", "enabled": true }));
        }

        #[test]
        fn each_list_has_its_own_text_when_it_is_empty() {
            let none = view(&state_of(shop(), indexes_of(vec![orders()], vec![]), slow_of(), false));
            let lists = lists_of_view(&none);
            assert_eq!(
                lists.create.empty.as_deref(),
                Some(
                    "No slow operations recorded yet: turn on the profiler, use the application for a while, then refresh."
                )
            );
            assert_eq!(lists.redundant.empty.as_deref(), Some("No index is the start of another one."));
            assert_eq!(lists.unused.list.empty.as_deref(), Some("Every index was used since the statistics started."));
            let served_operation = operation(&OperationGiven {
                filter: Some(json!({ "status": "a" })),
                plan: Some("IXSCAN { status: 1 }".to_owned()),
                examined: Some(1.0),
                returned: Some(1.0),
                ..OperationGiven::default()
            });
            let served = view(&state_of(
                shop(),
                indexes_of(vec![orders()], vec![]),
                ScopeSlowOperations { operations: vec![served_operation], ..slow_of() },
                false,
            ));
            assert_eq!(lists_of_view(&served).create.empty.as_deref(), Some("No slow operation needs a new index."));
            assert_eq!(served.summary, "1 collection · 2 indexes · 1.0 MB of indexes · nothing to suggest");
        }
    }
}
