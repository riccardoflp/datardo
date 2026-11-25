//! The reducers of the app's state, ported from the unit tests whose subject they are (`test/unit/<area>`): one test
//! per `it`, in a module named after its `describe`. Where the TypeScript test built a value with a function of an
//! area (a change event's summary, a list of messages, a search's head), the value is written here as that function
//! gives it, and where it checked a view as well, only what it checked of the state is ported.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::Json;
use datardo_shared::state::{AppEvent, AppState, initial_state, reduce};
use serde_json::json;

fn connection(id: &str) -> ConnectionId {
    ConnectionId::from(id)
}

fn tab(id: &str) -> TabId {
    TabId::from(id)
}

/// An event of the app, from its JSON.
fn event(value: Json) -> AppEvent {
    serde_json::from_value(value).unwrap()
}

/// Reduces events, from their JSON, into a state.
fn reduced(state: AppState, events: &[Json]) -> AppState {
    events.iter().fold(state, |state, each| reduce(state, &event(each.clone())))
}

// test/unit/connection/state.test.ts
mod connection_state {
    use super::*;
    use datardo_shared::connection::ConnectionStateName;
    use datardo_shared::state::connections::{
        ConnectionsEvent, LiveConnection, connection_state, initial_connections_state, reduce_connections,
    };

    #[test]
    fn a_failed_connection_keeps_its_reason_a_connection_nothing_is_known_of_is_not_connected() {
        let local = connection("c-local");
        let failed = reduce_connections(
            initial_connections_state(),
            &ConnectionsEvent::State {
                connection: local.clone(),
                state: ConnectionStateName::Failed,
                reason: Some("connect ECONNREFUSED 127.0.0.1:27017".to_owned()),
                server: None,
            },
        );
        assert_eq!(
            failed.live.get(local.as_str()),
            Some(&LiveConnection {
                state: ConnectionStateName::Failed,
                reason: Some("connect ECONNREFUSED 127.0.0.1:27017".to_owned()),
                server: None,
                latency_ms: None,
            })
        );
        assert_eq!(connection_state(&initial_connections_state(), &local), ConnectionStateName::NotConnected);
    }

    #[test]
    fn the_latency_is_kept_only_for_a_connected_connection() {
        let local = connection("c-local");
        let connected = reduce_connections(
            initial_connections_state(),
            &ConnectionsEvent::State {
                connection: local.clone(),
                state: ConnectionStateName::Connected,
                reason: None,
                server: None,
            },
        );
        let latency = ConnectionsEvent::Latency { connection: local.clone(), ms: 4.0 };
        assert_eq!(reduce_connections(connected, &latency).live.get(local.as_str()).unwrap().latency_ms, Some(4.0));
        assert_eq!(reduce_connections(initial_connections_state(), &latency), initial_connections_state());
    }
}

// test/unit/console/consoles-state.test.ts
mod consoles {
    use super::*;
    use datardo_shared::state::consoles::{
        ConsoleChange, ConsoleSession, ConsoleState, ConsoleStatus, ConsolesEvent, ConsolesState, OutputEntry,
        Protocol, reduce_consoles,
    };
    use datardo_shared::state::record::Record;
    use datardo_shared::typed_reply::TypedReply;

    pub(super) fn cache() -> ConnectionId {
        connection("c-cache")
    }

    pub(super) fn fresh() -> ConsoleState {
        ConsoleState {
            connection: cache(),
            status: ConsoleStatus::Ready,
            running: None,
            session: ConsoleSession { database: 0, transaction: None, watching: false, protocol: Protocol::Resp3 },
            opened: 1,
            entries: Vec::new(),
            history: Vec::new(),
            last_reply_ms: None,
        }
    }

    pub(super) fn entry(id: u64, done: bool) -> OutputEntry {
        OutputEntry {
            id,
            prompt: "db0>".to_owned(),
            line: format!("GET k{id}"),
            sent_at: 0.0,
            took_ms: done.then_some(1.0),
            reply: done.then_some(TypedReply::Null),
            protocol: Protocol::Resp3,
            refusal: None,
            failure: None,
            notes: Vec::new(),
        }
    }

    pub(super) fn with_entries(entries: Vec<OutputEntry>) -> ConsolesState {
        let opened = reduce_consoles(Record::new(), &ConsolesEvent::Opened { console: fresh() });
        entries.into_iter().fold(opened, |state, each| {
            reduce_consoles(state, &ConsolesEvent::Entry { connection: cache(), entry: each })
        })
    }

    pub(super) fn changed(change: ConsoleChange) -> ConsolesEvent {
        ConsolesEvent::Changed { connection: cache(), change }
    }

    // describe('console.output')
    mod console_output {
        use super::*;

        #[test]
        fn drops_the_first_command_from_the_output_with_the_501st() {
            let state = with_entries((1..=501).map(|id| entry(id, true)).collect());
            let entries = &state.get(cache().as_str()).unwrap().entries;
            assert_eq!(entries.len(), 500);
            assert_eq!(entries[0].id, 2);
        }

        #[test]
        fn puts_the_reply_under_the_command_it_answers_in_its_place() {
            let state = with_entries(vec![entry(1, false), entry(2, true), entry(1, true)]);
            let entries: Vec<(u64, Option<TypedReply>)> =
                state.get(cache().as_str()).unwrap().entries.iter().map(|each| (each.id, each.reply.clone())).collect();
            assert_eq!(entries, [(1, Some(TypedReply::Null)), (2, Some(TypedReply::Null))]);
        }
    }

    // describe('console.clear')
    mod console_clear {
        use super::*;

        #[test]
        fn keeps_the_command_still_running_with_its_reply_when_it_arrives() {
            let cleared = reduce_consoles(
                with_entries(vec![entry(1, true), entry(2, false)]),
                &ConsolesEvent::Cleared { connection: cache() },
            );
            let ids: Vec<u64> = cleared.get(cache().as_str()).unwrap().entries.iter().map(|each| each.id).collect();
            assert_eq!(ids, [2]);
            let answered =
                reduce_consoles(cleared, &ConsolesEvent::Entry { connection: cache(), entry: entry(2, true) });
            assert_eq!(answered.get(cache().as_str()).unwrap().entries[0].reply, Some(TypedReply::Null));
        }

        #[test]
        fn leaves_the_history_and_the_session_as_they_are() {
            let mut console = fresh();
            console.history = vec!["GET a".to_owned()];
            console.session.database = 3;
            let state = reduce_consoles(
                Record::new().with(cache().as_str(), console),
                &ConsolesEvent::Cleared { connection: cache() },
            );
            let console = state.get(cache().as_str()).unwrap();
            assert_eq!(console.history, ["GET a"]);
            assert_eq!(console.session.database, 3);
        }
    }

    // describe('console.connect')
    mod console_connect {
        use super::*;

        #[test]
        fn forgets_the_console_when_its_tab_is_closed_and_says_nothing_runs_once_a_reply_arrived() {
            let running = reduce_consoles(
                with_entries(Vec::new()),
                &changed(ConsoleChange {
                    status: Some(ConsoleStatus::Running),
                    running: Some(Some("BLPOP".to_owned())),
                    ..ConsoleChange::default()
                }),
            );
            assert_eq!(running.get(cache().as_str()).unwrap().running.as_deref(), Some("BLPOP"));
            let done = reduce_consoles(
                running,
                &changed(ConsoleChange {
                    status: Some(ConsoleStatus::Ready),
                    running: Some(None),
                    ..ConsoleChange::default()
                }),
            );
            assert_eq!(done.get(cache().as_str()).unwrap().running, None);
            let forgotten = reduce_consoles(done, &ConsolesEvent::Forgotten { connection: cache() });
            assert!(forgotten.get(cache().as_str()).is_none());
        }
    }
}

// test/unit/playground/state.test.ts
mod playgrounds {
    use super::*;
    use datardo_shared::state::playgrounds::{
        PlaygroundRun, PlaygroundState, PlaygroundsEvent, PlaygroundsState, ResultLayout, RunError, RunResult,
        RunValue, TextRange, reduce_playgrounds,
    };
    use datardo_shared::state::record::Record;

    pub(super) fn first_tab() -> TabId {
        tab("t1")
    }

    fn result(error: Option<RunError>, stopped: Option<bool>) -> RunResult {
        RunResult {
            title: "Playground 1".to_owned(),
            connection_name: "Local".to_owned(),
            database: "shop".to_owned(),
            duration_ms: 3.0,
            value: RunValue::None,
            output: Vec::new(),
            error,
            stopped,
        }
    }

    fn run() -> PlaygroundRun {
        PlaygroundRun {
            tab: first_tab(),
            title: "Playground 1".to_owned(),
            connection: connection("local"),
            connection_name: "Local".to_owned(),
            database: "shop".to_owned(),
            started_at: 0.0,
            first_line: 1,
            waiting_for_drop: None,
        }
    }

    fn playground_of(text: &str) -> PlaygroundState {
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

    fn opened() -> PlaygroundsState {
        reduce_playgrounds(
            Record::new(),
            &PlaygroundsEvent::Opened { playground: Box::new(playground_of("db.orders.find()")) },
        )
    }

    fn started(state: PlaygroundsState) -> PlaygroundsState {
        reduce_playgrounds(state, &PlaygroundsEvent::RunStarted { run: run() })
    }

    fn line(line: u64) -> Option<RunError> {
        Some(RunError { message: "x is not defined".to_owned(), line: Some(line) })
    }

    fn of(state: &PlaygroundsState) -> &PlaygroundState {
        state.get(first_tab().as_str()).unwrap()
    }

    // describe('playground.show')
    mod playground_show {
        use super::*;

        #[test]
        fn marks_the_line_a_run_failed_on_until_the_text_changes_or_another_run_starts() {
            let state = reduce_playgrounds(
                started(opened()),
                &PlaygroundsEvent::RunEnded { tab: first_tab(), result: result(line(2), None) },
            );
            assert_eq!(of(&state).failed_line, Some(2));
            assert_eq!(of(&state).run, None);
            let same_text = reduce_playgrounds(
                state.clone(),
                &PlaygroundsEvent::Edited {
                    tab: first_tab(),
                    text: "db.orders.find()".to_owned(),
                    selection: Some(TextRange { from: 0, to: 2 }),
                },
            );
            assert_eq!(of(&same_text).failed_line, Some(2));
            let typed = reduce_playgrounds(
                state.clone(),
                &PlaygroundsEvent::Edited { tab: first_tab(), text: "db.x".to_owned(), selection: None },
            );
            assert_eq!(of(&typed).failed_line, None);
            let again = started(state);
            assert_eq!(of(&again).failed_line, None);
        }

        #[test]
        fn marks_no_line_after_a_run_that_was_stopped() {
            let stopped = reduce_playgrounds(
                started(opened()),
                &PlaygroundsEvent::RunEnded {
                    tab: first_tab(),
                    result: result(Some(RunError { message: "Cancelled.".to_owned(), line: Some(1) }), Some(true)),
                },
            );
            assert_eq!(of(&stopped).failed_line, None);
            assert_eq!(of(&stopped).result.as_ref().unwrap().stopped, Some(true));
        }

        #[test]
        fn keeps_a_playground_whose_tab_closed_while_it_ran_until_its_run_ends_then_forgets_it() {
            let closed = reduce_playgrounds(started(opened()), &PlaygroundsEvent::Closed { tab: first_tab() });
            assert_eq!(of(&closed).closed, Some(true));
            let ended = reduce_playgrounds(
                closed,
                &PlaygroundsEvent::RunEnded { tab: first_tab(), result: result(None, None) },
            );
            assert!(ended.is_empty());
        }

        #[test]
        fn forgets_a_playground_whose_tab_closed_when_it_was_not_running() {
            assert!(reduce_playgrounds(opened(), &PlaygroundsEvent::Closed { tab: first_tab() }).is_empty());
        }
    }

    // describe('playground.target')
    mod playground_target {
        use super::*;
        use datardo_shared::state::tabs::{Tab, TabShows, TabsEvent};

        fn playground_tab(id: &str, title: &str, on: &str) -> Tab {
            Tab {
                id: tab(id),
                shows: TabShows::Playground { connection: connection(on), title: title.to_owned(), file: None },
                section: None,
                memory: None,
                last_active: 1.0,
                loaded: true,
                unsaved: None,
                draft: None,
            }
        }

        #[test]
        fn moves_a_tab_whose_connection_changed_to_the_end_of_the_group_of_its_new_connection() {
            let mut state = initial_state();
            state.tabs.tabs = vec![
                playground_tab("t1", "Playground 1", "local"),
                playground_tab("t2", "Playground 1", "c-other"),
                playground_tab("t3", "Playground 2", "c-other"),
            ];
            state.tabs.active = Some(first_tab());
            state.tabs.next_id = 4;
            let shows = TabShows::Playground {
                connection: connection("c-other"),
                title: "Playground 3".to_owned(),
                file: None,
            };
            let moved =
                reduce(state, &AppEvent::Tabs(TabsEvent::ShowsChanged { tab: first_tab(), shows: shows.clone() }));
            let ids: Vec<&str> = moved.tabs.tabs.iter().map(|each| each.id.as_str()).collect();
            assert_eq!(ids, ["t2", "t3", "t1"]);
            assert_eq!(moved.tabs.tabs[2].shows, shows);
        }
    }
}

// test/unit/schema/batches.test.ts, describe('schema.sample')
mod schema_sample {
    use super::*;
    use datardo_shared::state::schema::{
        SampleEnd, SampleFailure, SchemaEvent, SchemaState, TabSample, initial_schema_state, reduce_schema,
    };

    fn started(state: SchemaState) -> SchemaState {
        reduce_schema(state, &SchemaEvent::SampleStarted { tab: tab("t1") })
    }

    fn ended(state: SchemaState, number: u64, end: SampleEnd) -> SchemaState {
        reduce_schema(state, &SchemaEvent::SampleEnded { tab: tab("t1"), number, end })
    }

    #[test]
    fn keeps_the_result_of_the_tab_and_keeps_it_while_a_newer_sample_runs() {
        let read = ended(started(initial_schema_state()), 1, SampleEnd::Read { result: json!({ "outOf": 4 }) });
        assert_eq!(
            read.samples.get("t1"),
            Some(&TabSample { number: 1, running: false, result: Some(json!({ "outOf": 4 })), ended: None })
        );
        assert_eq!(
            started(read).samples.get("t1"),
            Some(&TabSample { number: 2, running: true, result: Some(json!({ "outOf": 4 })), ended: None })
        );
    }

    #[test]
    fn ignores_the_end_of_a_sample_that_a_newer_one_replaced() {
        let twice = started(started(initial_schema_state()));
        let late = ended(twice.clone(), 1, SampleEnd::Cancelled);
        assert_eq!(late, twice);
    }

    #[test]
    fn says_it_was_cancelled_or_failed_and_a_newer_read_forgets_it() {
        let cancelled = ended(started(initial_schema_state()), 1, SampleEnd::Cancelled);
        assert_eq!(
            cancelled.samples.get("t1"),
            Some(&TabSample { number: 1, running: false, result: None, ended: Some(SampleFailure::Cancelled) })
        );
        let read = ended(started(cancelled), 2, SampleEnd::Read { result: json!({}) });
        assert_eq!(read.samples.get("t1").unwrap().ended, None);
    }

    #[test]
    fn numbers_each_filter_set_and_drops_what_it_keeps_for_the_tabs_closed() {
        let set = reduce_schema(
            started(initial_schema_state()),
            &SchemaEvent::FilterSet { tab: tab("t2"), filter: "{ a: 1 }".to_owned() },
        );
        assert_eq!(serde_json::to_value(set.filters.get("t2")).unwrap(), json!({ "number": 2, "filter": "{ a: 1 }" }));
        let kept = reduce_schema(set, &SchemaEvent::KeptFor { tabs: vec![tab("t1")] });
        assert_eq!(kept.samples.keys().collect::<Vec<_>>(), ["t1"]);
        assert!(kept.filters.is_empty());
    }
}

// test/unit/search/page.test.ts, describe('search.show')
mod search_show {
    use super::*;
    use datardo_shared::state::search::{SearchStateEvent, initial_search_state, reduce_search};

    #[test]
    fn keeps_the_search_of_a_tab_in_the_app_state_a_collection_apart_until_the_tab_closes() {
        let t1 = tab("t1");
        // The head and the scan of `runAfter(startRun(1, mario, 1000), listed)`, as `headOf` and `scanJson` write them.
        let head = json!({ "search": 1, "text": "mario", "database": "shop", "read": 1000, "startedAt": 1000 });
        let scan = json!({ "database": "shop", "collection": "orders", "view": false, "read": 0, "found": 0 });
        let mut state = reduce_search(
            initial_search_state(),
            &SearchStateEvent::Run { tab: t1.clone(), run: head, scans: Some(vec![scan]) },
        );
        let news = json!({ "database": "shop", "collection": "orders", "view": false, "read": 300, "found": 2 });
        state = reduce_search(state, &SearchStateEvent::Scan { tab: t1.clone(), index: 0, scan: news });
        let kept = state.tabs.get("t1").unwrap();
        assert_eq!(kept.scans[0]["read"], json!(300));
        assert_eq!(kept.scans[0]["found"], json!(2));
        assert_eq!(kept.run.as_ref().unwrap()["text"], json!("mario"));
        for database in ["shop", "crm"] {
            let ask = json!({ "scope": { "database": database } });
            state = reduce_search(state, &SearchStateEvent::Asked { tab: t1.clone(), ask });
        }
        assert_eq!(state.tabs.get("t1").unwrap().ask.as_ref().unwrap().number, 2);
        state = reduce_search(state, &SearchStateEvent::Forgotten { tab: t1 });
        assert!(state.tabs.get("t1").is_none());
    }
}

// test/unit/relation/page.test.ts, describe('relation.diagram')
mod relation_diagram {
    use super::*;
    use datardo_shared::state::relation::{
        DiagramReading, DiagramSelect, RelationStateEvent, initial_relation_state, reduce_relation,
    };

    #[test]
    fn keeps_what_the_diagram_tab_reads_and_the_box_asked_to_be_selected_until_the_tab_closes() {
        let t1 = tab("t1");
        let select = Some(DiagramSelect { number: 1, collection: "orders".to_owned() });
        let mut state = reduce_relation(
            initial_relation_state(),
            &RelationStateEvent::Select { tab: t1.clone(), collection: "orders".to_owned() },
        );
        state = reduce_relation(
            state,
            &RelationStateEvent::DiagramRead {
                tab: t1.clone(),
                progress: Some("Sampling 3 collections…".to_owned()),
                error: None,
            },
        );
        assert_eq!(
            state.diagrams.get("t1"),
            Some(&DiagramReading {
                progress: Some("Sampling 3 collections…".to_owned()),
                error: None,
                select: select.clone(),
            })
        );
        state = reduce_relation(
            state,
            &RelationStateEvent::DiagramRead {
                tab: t1.clone(),
                progress: None,
                error: Some("not authorized".to_owned()),
            },
        );
        assert_eq!(
            state.diagrams.get("t1"),
            Some(&DiagramReading { progress: None, error: Some("not authorized".to_owned()), select })
        );
        state = reduce_relation(state, &RelationStateEvent::DiagramClosed { tab: t1 });
        assert!(state.diagrams.get("t1").is_none());
    }
}

// test/unit/pubsub/restore.test.ts, describe('pubsub.keep')
mod pubsub_keep {
    use super::*;
    use datardo_shared::json::Bytes;
    use datardo_shared::state::pubsub::{
        Kept, Message, MessageFilter, NameKind, PageConnection, PageFields, PubSubEvent, PubSubPage, Row, kept_after,
        kept_change, rows_change,
    };

    fn arrived(channel: &str, message: &str, number: u64) -> Row {
        Row::Message(Message {
            number,
            received_at: 1_763_400_000_000.0,
            channel: Bytes::from(channel),
            pattern: None,
            message: Bytes::from(message),
        })
    }

    /// The list with messages added, the oldest dropped beyond `most`, as `messagesAfter` of the pubsub area gives it.
    fn messages_after(kept: &Kept, messages: &[&str], most: usize) -> Kept {
        let mut after = kept.clone();
        for each in messages {
            let row = arrived("orders", each, after.next);
            if after.paused {
                after.held.push(row)
            } else {
                after.listed.push(row)
            }
            after.next += 1;
        }
        let over = after.listed.len().saturating_sub(most);
        after.listed.drain(..over);
        after.dropped += over as u64;
        after
    }

    fn kept_with(messages: &[&str]) -> Kept {
        messages_after(&Kept { next: 1, ..Kept::default() }, messages, 1000)
    }

    fn paused(kept: &Kept) -> Kept {
        Kept { paused: true, ..kept.clone() }
    }

    fn resumed(kept: &Kept) -> Kept {
        let mut listed = kept.listed.clone();
        listed.extend(kept.held.iter().cloned());
        Kept { listed, held: Vec::new(), paused: false, ..kept.clone() }
    }

    fn page(kept: Kept) -> PubSubPage {
        PubSubPage {
            fields: PageFields {
                connection: connection("c-cache"),
                page_connection: PageConnection::Open,
                subscriptions: Vec::new(),
                filter: MessageFilter { text: String::new(), subscription: None },
                name_kind: NameKind::Auto,
                events_of: None,
                last_channel: None,
                disconnected_at: None,
                tries: 0,
                retry_at: None,
                retry_error: None,
                field_error: None,
                selected: Vec::new(),
                inspected: None,
                offset_minutes: 60,
            },
            kept,
        }
    }

    /// What the window's list is after the change of the main process's list crossed.
    fn sent(before: &Kept, after: &Kept) -> Kept {
        let mut state = initial_state();
        state.pubsub_pages.insert("c-cache", page(before.clone()));
        let change = kept_change(before, after);
        let state = reduce(state, &AppEvent::PubSub(PubSubEvent::Kept { connection: connection("c-cache"), change }));
        state.pubsub_pages.get("c-cache").unwrap().kept.clone()
    }

    #[test]
    fn sends_only_the_rows_added_and_the_windows_list_ends_equal_to_the_main_processs() {
        let before = kept_with(&["1", "2"]);
        let after = messages_after(&before, &["3"], 1000);
        let change = rows_change(&before.listed, &after.listed);
        assert_eq!(change.drop, 0);
        assert_eq!(change.added.iter().map(Row::number).collect::<Vec<_>>(), [3]);
        assert_eq!(sent(&before, &after), after);
    }

    #[test]
    fn sends_the_rows_dropped_by_the_limit_as_a_count_and_a_pause_and_a_resume_as_they_are() {
        let before = kept_with(&["1", "2", "3"]);
        let after = messages_after(&before, &["4"], 3);
        let change = rows_change(&before.listed, &after.listed);
        assert_eq!(change.drop, 1);
        assert!(change.replaced.is_empty());
        assert_eq!(sent(&before, &after), after);
        let held = messages_after(&paused(&after), &["5"], 3);
        assert_eq!(sent(&after, &held), held);
        assert_eq!(sent(&held, &resumed(&held)), resumed(&held));
        assert_eq!(kept_after(held.clone(), &kept_change(&held, &resumed(&held))), resumed(&held));
    }
}

// test/unit/runner/work.test.ts
mod runner {
    use super::*;
    use datardo_shared::ids::{FeatureId, WorkId};
    use datardo_shared::state::runner::{LogKind, NewLogLine, RunnerEvent, Work, WorkChange};

    fn work() -> Work {
        Work {
            id: WorkId::from("w1"),
            feature: FeatureId::from("test.count"),
            title: "Count documents".to_owned(),
            started: 0.0,
            connection: None,
            done: None,
            total: None,
            unit: None,
            detail: None,
            cannot_cancel: None,
            cancelled: None,
            error: None,
        }
    }

    fn line(time: f64, source: &str, text: &str) -> NewLogLine {
        NewLogLine { time, source: source.to_owned(), connection: None, kind: LogKind::Info, text: text.to_owned() }
    }

    fn runner(state: AppState, event: RunnerEvent) -> AppState {
        reduce(state, &AppEvent::Runner(event))
    }

    // describe('runner.progress')
    mod runner_progress {
        use super::*;

        #[test]
        fn keeps_an_item_that_failed_with_its_error_until_it_is_dismissed() {
            let mut state = runner(initial_state(), RunnerEvent::WorkStarted { work: work() });
            state = runner(
                state,
                RunnerEvent::WorkChanged {
                    id: WorkId::from("w1"),
                    work: WorkChange { error: Some("The disk is full.".to_owned()), ..WorkChange::default() },
                },
            );
            assert_eq!(state.runner.work[0].error.as_deref(), Some("The disk is full."));
            assert_eq!(state.runner.work[0].cannot_cancel, None);
            state = runner(state, RunnerEvent::WorkEnded { id: WorkId::from("w1") });
            assert!(state.runner.work.is_empty());
        }
    }

    // describe('runner.log')
    mod runner_log {
        use super::*;

        #[test]
        fn keeps_the_last_5000_lines() {
            let lines = (0..5003).map(|index| line(f64::from(index), "test.feature", &index.to_string())).collect();
            let state = runner(initial_state(), RunnerEvent::Logged { lines });
            assert_eq!(state.runner.log.len(), 5000);
            assert_eq!(state.runner.log[0].id, 4);
        }

        #[test]
        fn empties_the_log_with_clear_and_goes_on_numbering_the_lines() {
            let mut state = runner(initial_state(), RunnerEvent::Logged { lines: vec![line(0.0, "a", "a")] });
            state = runner(state, RunnerEvent::LogCleared);
            assert!(state.runner.log.is_empty());
            state = runner(state, RunnerEvent::Logged { lines: vec![line(0.0, "a", "b")] });
            assert_eq!(state.runner.log[0].id, 2);
        }
    }
}

// test/unit/watch/*.test.ts
mod watch {
    use super::*;
    use datardo_shared::state::watch::{
        PageMessage, StreamStatus, WatchEvent, WatchMemoryChange, WatchPageEvent, WatchPages, Watched, end_pause,
        reduce_watch_pages,
    };

    const TAB: &str = "t-watch";

    fn orders() -> Watched {
        Watched {
            connection: "c-local".to_owned(),
            database: Some("shop".to_owned()),
            collection: Some("orders".to_owned()),
        }
    }

    /// A change event of the type, numbered, as `eventSummary` of the watch area gives it.
    fn change_event(number: u64, kind: &str) -> WatchEvent {
        let token = json!({ "_data": format!("token-{number}") });
        let mut event = json!({
            "_id": token,
            "operationType": kind,
            "ns": { "db": "shop", "coll": "orders" },
            "documentKey": { "_id": { "$numberInt": number.to_string() } },
        });
        let after = (kind == "insert").then(|| {
            let document = json!({ "_id": { "$numberInt": number.to_string() }, "status": "new" });
            event["fullDocument"] = document.clone();
            document.as_object().unwrap().clone()
        });
        WatchEvent {
            number,
            time: 1_763_400_000_000.0 + number as f64,
            r#type: kind.to_owned(),
            namespace: "shop.orders".to_owned(),
            id: number.to_string(),
            changes: String::new(),
            updated: None,
            removed: None,
            truncated: None,
            after,
            before: None,
            token: Some(token),
            event: event.as_object().unwrap().clone(),
        }
    }

    fn opened() -> WatchPages {
        reduce_watch_pages(
            WatchPages::new(),
            &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
        )
    }

    fn on(pages: WatchPages, event: WatchPageEvent) -> WatchPages {
        reduce_watch_pages(pages, &event)
    }

    fn watching() -> WatchPages {
        let starting = on(opened(), WatchPageEvent::Starting { tab: TAB.to_owned() });
        on(
            starting,
            WatchPageEvent::Received {
                tab: TAB.to_owned(),
                events: Vec::new(),
                resume_token: Some(json!({ "_data": "a" })),
                invalidated: false,
            },
        )
    }

    fn received(pages: WatchPages, numbers: impl IntoIterator<Item = u64>) -> WatchPages {
        let events = numbers.into_iter().map(|number| change_event(number, "insert")).collect();
        on(pages, WatchPageEvent::Received { tab: TAB.to_owned(), events, resume_token: None, invalidated: false })
    }

    fn paused(pages: WatchPages, paused: bool) -> WatchPages {
        on(pages, WatchPageEvent::Paused { tab: TAB.to_owned(), paused })
    }

    fn numbers(pages: &WatchPages) -> Vec<u64> {
        pages.get(TAB).unwrap().events.iter().map(|event| event.number).collect()
    }

    // describe('watch.stream')
    mod watch_stream {
        use super::*;

        #[test]
        fn says_starting_until_the_first_answer_then_watching_an_invalidate_stops_it_with_its_message() {
            let mut pages = on(opened(), WatchPageEvent::Starting { tab: TAB.to_owned() });
            assert_eq!(pages.get(TAB).unwrap().status, StreamStatus::Starting);
            pages = on(
                pages,
                WatchPageEvent::Received {
                    tab: TAB.to_owned(),
                    events: Vec::new(),
                    resume_token: Some(json!({ "_data": "a" })),
                    invalidated: false,
                },
            );
            let page = pages.get(TAB).unwrap();
            assert_eq!(page.status, StreamStatus::Watching);
            assert_eq!(page.resume_token, Some(json!({ "_data": "a" })));
            pages = on(
                pages,
                WatchPageEvent::Received {
                    tab: TAB.to_owned(),
                    events: vec![change_event(1, "insert"), change_event(2, "invalidate")],
                    resume_token: None,
                    invalidated: true,
                },
            );
            let page = pages.get(TAB).unwrap();
            assert_eq!(page.status, StreamStatus::Stopped);
            assert_eq!(page.message, Some(PageMessage::Invalidated));
            assert_eq!(page.next_number, 3);
            assert_eq!(page.after_invalidate, Some(true));
            assert_eq!(page.events.len(), 2);
        }

        #[test]
        fn keeps_the_change_events_received_before_an_error() {
            let mut pages = received(opened(), [1]);
            pages = on(
                pages,
                WatchPageEvent::Failed {
                    tab: TAB.to_owned(),
                    message: PageMessage::Error { text: "not authorized".to_owned() },
                },
            );
            let page = pages.get(TAB).unwrap();
            assert_eq!(page.status, StreamStatus::Error);
            assert_eq!(page.message, Some(PageMessage::Error { text: "not authorized".to_owned() }));
            assert_eq!(page.events.len(), 1);
            assert_eq!(&end_pause(page.clone()), page);
        }
    }

    // describe('watch.visible-events')
    mod watch_visible_events {
        use super::*;

        #[test]
        fn applies_what_was_remembered_to_the_page() {
            let pages = on(
                opened(),
                WatchPageEvent::Remembered {
                    tab: TAB.to_owned(),
                    memory: WatchMemoryChange { search: Some("paid".to_owned()), ..WatchMemoryChange::default() },
                },
            );
            assert_eq!(pages.get(TAB).unwrap().search, "paid");
        }
    }

    // describe('watch.show')
    mod watch_show {
        use super::*;

        #[test]
        fn keeps_the_version_of_the_server_the_page_was_opened_on() {
            let pages =
                on(opened(), WatchPageEvent::ServerVersion { tab: TAB.to_owned(), version: "8.2.1".to_owned() });
            assert_eq!(pages.get(TAB).unwrap().server_version.as_deref(), Some("8.2.1"));
        }
    }

    // describe('watch.pause')
    mod watch_pause {
        use super::*;

        #[test]
        fn holds_the_new_change_events_out_of_the_list_then_adds_them_in_order() {
            let mut pages = received(paused(watching(), true), [1, 2, 3]);
            assert!(pages.get(TAB).unwrap().events.is_empty());
            assert_eq!(pages.get(TAB).unwrap().held.len(), 3);
            pages = paused(pages, false);
            assert_eq!(numbers(&pages), [1, 2, 3]);
            let page = pages.get(TAB).unwrap();
            assert!(!page.paused);
            assert_eq!(page.status, StreamStatus::Watching);
            assert!(page.held.is_empty());
        }

        #[test]
        fn ends_the_pause_when_the_stream_stops_or_fails_and_clear_empties_what_is_held() {
            let held = received(paused(watching(), true), [1]);
            let stopped = on(held.clone(), WatchPageEvent::Stopped { tab: TAB.to_owned() });
            assert!(!stopped.get(TAB).unwrap().paused);
            assert_eq!(numbers(&stopped), [1]);
            let failed = on(
                held.clone(),
                WatchPageEvent::Failed { tab: TAB.to_owned(), message: PageMessage::Error { text: "x".to_owned() } },
            );
            assert_eq!(failed.get(TAB).unwrap().events.len(), 1);
            let cleared = on(held, WatchPageEvent::Cleared { tab: TAB.to_owned() });
            let page = cleared.get(TAB).unwrap();
            assert!(page.held.is_empty());
            assert!(page.events.is_empty());
            assert_eq!(page.dropped, 0);
        }

        #[test]
        fn paused_for_1500_change_events_shows_the_newest_1000_and_counts_the_others() {
            let pages = paused(received(paused(watching(), true), 1..=1500), false);
            let page = pages.get(TAB).unwrap();
            assert_eq!(page.events.len(), 1000);
            assert_eq!(page.events[0].number, 501);
            assert_eq!(page.dropped, 500);
        }
    }

    // describe('watch.stop')
    mod watch_stop {
        use super::*;

        #[test]
        fn leaves_the_list_as_it_is_and_a_stopped_empty_page_says_to_press_start() {
            let pages = on(received(watching(), [1]), WatchPageEvent::Stopped { tab: TAB.to_owned() });
            assert_eq!(pages.get(TAB).unwrap().status, StreamStatus::Stopped);
            assert_eq!(numbers(&pages), [1]);
        }
    }

    // describe('watch.resume')
    mod watch_resume {
        use super::*;

        #[test]
        fn is_not_forgotten_by_clear() {
            let cleared = on(watching(), WatchPageEvent::Cleared { tab: TAB.to_owned() });
            assert_eq!(cleared.get(TAB).unwrap().resume_token, Some(json!({ "_data": "a" })));
        }
    }

    // describe('watch.clear')
    mod watch_clear {
        use super::*;

        #[test]
        fn empties_the_list_with_an_app_step_the_next_change_event_has_the_next_number() {
            let selected =
                on(received(watching(), [1, 2]), WatchPageEvent::Selected { tab: TAB.to_owned(), number: Some(2) });
            let pages = on(selected, WatchPageEvent::Cleared { tab: TAB.to_owned() });
            let page = pages.get(TAB).unwrap();
            assert!(page.events.is_empty());
            assert_eq!(page.dropped, 0);
            assert_eq!(page.next_number, 3);
            assert_eq!(page.selected, None);
        }
    }
}

// test/unit/undo/remove.test.ts and forget-connection.test.ts
mod undo {
    use super::*;
    use datardo_shared::state::undo::{
        OperationId, UndoEntry, UndoEvent, UndoPlace, UndoState, initial_undo_state, reduce_undo,
    };

    fn entry(id: &str) -> UndoEntry {
        UndoEntry {
            id: OperationId::from(id),
            time: 1_763_560_000_000.0,
            connection: connection("c-local"),
            connection_name: "Local".to_owned(),
            title: "Update many in shop.orders".to_owned(),
            inserted: 0,
            updated: 3,
            deleted: 0,
            size: 2048,
            undone: None,
            undo_of: None,
            place: UndoPlace::Mongodb { database: "shop".to_owned(), collection: "orders".to_owned() },
        }
    }

    fn key_entry() -> UndoEntry {
        UndoEntry {
            id: OperationId::from("op-k"),
            connection: connection("c-cache"),
            connection_name: "Cache local".to_owned(),
            title: "Delete key".to_owned(),
            place: UndoPlace::Redis { database: 0 },
            ..entry("op-k")
        }
    }

    fn undo_with(entries: Vec<UndoEntry>) -> UndoState {
        UndoState { entries, ..initial_undo_state() }
    }

    // describe('undo.remove')
    mod undo_remove {
        use super::*;

        #[test]
        fn closes_the_details_of_the_expanded_row_it_removes() {
            let undo = UndoState { expanded: Some(OperationId::from("op-1")), ..undo_with(vec![entry("op-1")]) };
            let after = reduce_undo(undo, &UndoEvent::Removed { operations: vec![OperationId::from("op-1")] });
            assert_eq!(after.expanded, None);
            assert!(after.entries.is_empty());
        }
    }

    // describe('undo.forget-connection')
    mod undo_forget_connection {
        use super::*;

        #[test]
        fn deletes_every_operation_of_the_removed_connection_and_keeps_those_of_the_others() {
            let twelve: Vec<UndoEntry> = (0..12).map(|index| entry(&format!("op-{index}"))).collect();
            let mut entries = twelve.clone();
            entries.push(key_entry());
            let left = reduce_undo(
                undo_with(entries),
                &UndoEvent::Removed { operations: twelve.iter().map(|each| each.id.clone()).collect() },
            );
            assert_eq!(left.entries, [key_entry()]);
        }
    }
}

// test/unit/saved-query/wiring.test.ts, describe('the saved-query part of the state')
mod the_saved_query_part_of_the_state {
    use super::*;
    use datardo_shared::state::saved_query::revision_of;

    #[test]
    fn keeps_the_query_loaded_into_each_tab_with_a_new_number_each_time_and_counts_the_changes_of_a_connection() {
        let loaded = json!({ "slice": "saved-query", "type": "loaded", "tab": "t1", "query": { "kind": "find" } });
        let first = reduced(initial_state(), std::slice::from_ref(&loaded));
        let second = reduced(first.clone(), &[loaded]);
        assert_eq!(first.saved_query.loads.get("t1").unwrap().number, 1);
        assert_eq!(second.saved_query.loads.get("t1").unwrap().number, 2);
        let changed = reduced(second, &[json!({ "slice": "saved-query", "type": "changed", "connection": "c-local" })]);
        assert_eq!(revision_of(&changed.saved_query, "c-local"), 1);
        assert_eq!(revision_of(&changed.saved_query, "c-other"), 0);
    }
}

// test/unit/oplog/publish-error.test.ts, describe('oplog.publish-error')
mod oplog_publish_error {
    use super::*;
    use datardo_shared::state::oplog::{OplogStateEvent, PublishFailure, initial_oplog_state, reduce_oplog};

    #[test]
    fn forgets_the_errors_of_a_connection_once_it_is_removed_so_the_next_failure_warns_again() {
        // The event `view` of `oplog.publish-error` gives for a first failure: kept, and warned.
        let failed = OplogStateEvent::Failed {
            connection: connection("c-local"),
            failure: PublishFailure { time: 0.0, message: "No answer from cache:6379.".to_owned() },
            warned: true,
        };
        let oplog = reduce_oplog(initial_oplog_state(), &failed);
        assert!(oplog.warned_at.get("c-local").is_some());
        let forgotten = reduce_oplog(oplog, &OplogStateEvent::Forgotten { connection: connection("c-local") });
        assert_eq!(forgotten, initial_oplog_state());
    }
}

// test/unit/task/show.test.ts, describe('task.show')
mod task_show {
    use datardo_shared::state::tasks::{TasksEvent, initial_tasks_state, reduce_tasks, task_id};

    #[test]
    fn keeps_the_details_open_in_the_state_of_the_session_and_closes_them_on_a_second_toggle() {
        let toggled = TasksEvent::DetailsToggled { task: task_id("t-1") };
        let opened = reduce_tasks(initial_tasks_state(), &toggled);
        assert_eq!(opened.open, [task_id("t-1")]);
        let closed = reduce_tasks(opened, &toggled);
        assert!(closed.open.is_empty());
    }
}
