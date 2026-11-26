//! Ported from `src/features/server/slow-log.ts`
//! Feature: server.slow-log
//!
//! The Slow log section of the Server page: the threshold of the server, the commands that took longer, the newest
//! first, with a filter, **Slower than** and **Clear…**. The commands hold no password: `server.read-slow-log` masked
//! them in the core.

use super::read_slow_log::{SlowLogEntries, SlowLogEntry, SlowLogThreshold, command_line};
use super::show::open_plan;
use super::text;
use super::types::{
    NamedValue, PartRead, ServerControl, ServerSection, StartOn, clock_text, connection_target, copy_control, day_text,
    holds_without_case, is_same_day, number_of_text, sentence_of, start_control, value_of,
};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::js::{js_number_text, js_trim, string_to_number, to_fixed};
use datardo_shared::text_units::{characters, group_thousands};
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A command is cut after 300 characters, as the commands of the Monitor page.
pub const LONGEST_COMMAND: usize = 300;

/// A duration in microseconds: `12.345 ms`; from one second, `1.24 s`.
#[must_use]
pub fn duration_text(microseconds: f64) -> String {
    if microseconds >= 1_000_000.0 {
        format!("{} s", to_fixed(microseconds / 1_000_000.0, 2))
    } else {
        format!("{} ms", to_fixed(microseconds / 1000.0, 3))
    }
}

fn trimmed(value: f64) -> String {
    js_number_text(string_to_number(&to_fixed(value, 3)))
}

/// The threshold as a time: `10 ms`, `1.5 ms`, `2 s`.
#[must_use]
pub fn threshold_time(microseconds: f64) -> String {
    if microseconds >= 1_000_000.0 {
        format!("{} s", trimmed(microseconds / 1_000_000.0))
    } else {
        format!("{} ms", trimmed(microseconds / 1000.0))
    }
}

/// The line of the threshold, or *The threshold is not known:* with the sentence of `server.unavailable`.
#[must_use]
pub fn threshold_line(threshold: Option<&PartRead<Option<SlowLogThreshold>>>) -> Option<String> {
    let microseconds = match threshold? {
        PartRead::Unavailable(unavailable) => return Some(text::slow_log::not_known(&unavailable.sentence)),
        PartRead::Read(value) => value.as_ref()?.microseconds,
    };
    if microseconds < 0.0 {
        return Some(text::slow_log::off(&js_number_text(microseconds)));
    }
    Some(if microseconds == 0.0 {
        text::slow_log::LOGS_EVERY.to_owned()
    } else {
        text::slow_log::logs_slower(&threshold_time(microseconds), &js_number_text(microseconds))
    })
}

/// A command on one line, cut at 300 characters with `…`.
#[must_use]
pub fn cut_command(command: &str) -> String {
    let units = characters(command);
    if units.len() <= LONGEST_COMMAND {
        command.to_owned()
    } else {
        format!("{}…", units.iter().take(LONGEST_COMMAND).map(String::as_str).collect::<String>())
    }
}

/// The time of an entry: `14:05:09`, with the day for another day than now's, `11-16 14:05:09`.
#[must_use]
pub fn entry_time(entry: &SlowLogEntry, now: f64, zone: &LocalZone) -> String {
    let at = entry.time * 1000.0;
    if is_same_day(at, now, zone) {
        clock_text(at, zone)
    } else {
        format!("{} {}", day_text(at, zone), clock_text(at, zone))
    }
}

/// Whether an entry is shown with the filter and **Slower than** (in milliseconds; empty or 0 for every entry).
#[must_use]
pub fn is_entry_shown(entry: &SlowLogEntry, filter: &str, slower_than_ms: &str) -> bool {
    let most = number_of_text(Some(js_trim(slower_than_ms))).unwrap_or(0.0);
    if entry.microseconds <= most * 1000.0 && most > 0.0 {
        return false;
    }
    let needle = js_trim(filter);
    needle.is_empty()
        || [Some(entry.command.as_str()), entry.client.as_deref(), entry.client_name.as_deref()]
            .into_iter()
            .flatten()
            .any(|each| holds_without_case(each, needle))
}

/// The order of the table: the server's (the newest first), or by **Duration**, the slowest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlowLogOrder {
    /// The server's.
    Server,
    /// By **Duration**.
    Duration,
}

/// What the Slow log section is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct SlowLogState {
    /// The connection.
    pub connection: ConnectionView,
    /// The entries read.
    pub entries: Option<PartRead<SlowLogEntries>>,
    /// The threshold read.
    pub threshold: Option<PartRead<Option<SlowLogThreshold>>>,
    /// When they were read.
    pub read_at: Option<f64>,
    /// Now.
    pub now: f64,
    /// The filter.
    pub filter: String,
    /// **Slower than**, in milliseconds, as typed.
    pub slower_than_ms: String,
    /// The order.
    pub order: SlowLogOrder,
    /// The id of the entry selected.
    pub selected: Option<f64>,
    /// Whether **Clear…** runs.
    pub clearing: bool,
}

/// A row of the table.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SlowLogRow {
    /// Its id.
    #[serde(serialize_with = "datardo_shared::json::serialize_js_number")]
    pub id: f64,
    /// **Time**.
    pub time: String,
    /// **Duration**.
    pub duration: String,
    /// **Command**.
    pub command: String,
    /// **Client**.
    pub client: String,
    /// **Name**.
    pub name: String,
    /// Whether it is selected.
    pub selected: bool,
}

/// The threshold's line, how to change it, and **Open console**.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThresholdView {
    /// The line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// How to change it.
    pub to_change: String,
    /// **Open console**.
    pub open_console: ServerControl,
}

/// A field of the toolbar with its placeholder.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FilterView {
    /// Its placeholder.
    pub placeholder: String,
    /// Its value.
    pub value: String,
}

/// A field of the toolbar with its label.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LabeledValue {
    /// Its label.
    pub label: String,
    /// Its value.
    pub value: String,
}

/// The toolbar of the section.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowLogToolbar {
    /// The filter.
    pub filter: FilterView,
    /// **Slower than**.
    pub slower_than: LabeledValue,
    /// The count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
    /// **Clear…**.
    pub clear: ServerControl,
}

/// The table of the entries.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowLogTable {
    /// The headers.
    pub columns: text::slow_log::Columns,
    /// Whether it is sorted by **Duration**.
    pub sorted_by_duration: bool,
    /// The rows.
    pub rows: Vec<SlowLogRow>,
}

/// The inspector island of an entry.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SlowLogInspection {
    /// Its title.
    pub title: String,
    /// The fields.
    pub fields: Vec<NamedValue>,
    /// One argument a line.
    pub lines: Vec<String>,
    /// **Copy command**.
    pub copy: ServerControl,
}

/// What the Slow log section shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SlowLogView {
    /// The threshold.
    pub threshold: ThresholdView,
    /// The toolbar.
    pub toolbar: SlowLogToolbar,
    /// The sentence of `SLOWLOG GET` refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The table.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<SlowLogTable>,
    /// What is shown in place of the table when the slow log is empty, or when no entry matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The note under the table.
    pub note: String,
    /// The inspector island.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspector: Option<SlowLogInspection>,
}

fn empty_text(threshold: Option<&SlowLogThreshold>) -> String {
    match threshold {
        None => text::slow_log::EMPTY_EVERY.to_owned(),
        Some(threshold) if threshold.microseconds == 0.0 => text::slow_log::EMPTY_EVERY.to_owned(),
        Some(threshold) if threshold.microseconds < 0.0 => text::slow_log::NOTHING_LOGGED.to_owned(),
        Some(threshold) => text::slow_log::empty(&threshold_time(threshold.microseconds)),
    }
}

fn count_text(read: &SlowLogEntries, shown: usize, read_at: f64, zone: &LocalZone) -> String {
    let entries = read.entries.len() as f64;
    match read.length {
        Some(length) if length > entries => text::slow_log::count_of_more(shown as f64, entries, length),
        _ => text::slow_log::count(shown as f64, entries, &clock_text(read_at, zone)),
    }
}

fn clear_control(state: &SlowLogState) -> ServerControl {
    let refused = sentence_of(state.entries.as_ref());
    let disabled_because = if state.connection.saved.read_only {
        Some(crate::runner::text::read_only(&state.connection.saved.name))
    } else {
        refused
    };
    start_control(
        text::slow_log::CLEAR,
        Some("server.slow-log-reset@toolbar"),
        "server.slow-log-reset",
        StartOn {
            target: connection_target(&state.connection.saved.id),
            args: None,
            disabled_because,
            busy: state.clearing,
        },
    )
}

fn name_or_missing(name: Option<&str>) -> String {
    match name {
        None | Some("") => text::MISSING.to_owned(),
        Some(name) => name.to_owned(),
    }
}

fn inspection(entry: &SlowLogEntry, zone: &LocalZone) -> SlowLogInspection {
    use text::slow_log::fields;
    let at = entry.time * 1000.0;
    let field = |name: &str, value: String| (name.to_owned(), value);
    SlowLogInspection {
        title: js_number_text(entry.id),
        fields: vec![
            field(fields::ID, js_number_text(entry.id)),
            field(fields::TIME, format!("{} {}", day_text(at, zone), clock_text(at, zone))),
            field(fields::DURATION, text::slow_log::microseconds(&group_thousands(entry.microseconds))),
            field(fields::CLIENT, entry.client.clone().unwrap_or_else(|| text::MISSING.to_owned())),
            field(fields::NAME, name_or_missing(entry.client_name.as_deref())),
        ],
        lines: entry.arguments.iter().map(|argument| command_line(std::slice::from_ref(argument))).collect(),
        copy: copy_control(text::slow_log::COPY_COMMAND, &entry.command),
    }
}

fn row(entry: &SlowLogEntry, state: &SlowLogState, zone: &LocalZone) -> SlowLogRow {
    SlowLogRow {
        id: entry.id,
        time: entry_time(entry, state.now, zone),
        duration: duration_text(entry.microseconds),
        command: cut_command(&entry.command),
        client: entry.client.clone().unwrap_or_else(|| text::MISSING.to_owned()),
        name: name_or_missing(entry.client_name.as_deref()),
        selected: state.selected == Some(entry.id),
    }
}

/// The entries shown, in the order of the table.
#[must_use]
pub fn shown_entries(state: &SlowLogState) -> Vec<SlowLogEntry> {
    let mut entries: Vec<SlowLogEntry> = value_of(state.entries.as_ref())
        .map(|read| {
            read.entries
                .iter()
                .filter(|entry| is_entry_shown(entry, &state.filter, &state.slower_than_ms))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if state.order == SlowLogOrder::Duration {
        entries.sort_by(|one, other| other.microseconds.partial_cmp(&one.microseconds).unwrap_or(Ordering::Equal));
    }
    entries
}

/// Feature: server.slow-log — Go to's **Server: Slow log**: the Server page of the connection, on this section.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    open_plan(context, Some(ServerSection::SlowLog), None)
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "server.slow-log", plan };

/// Feature: server.slow-log — what the Slow log section shows.
#[must_use]
pub fn view(state: &SlowLogState, zone: &LocalZone) -> SlowLogView {
    let read = value_of(state.entries.as_ref());
    let shown = shown_entries(state);
    let selected = read.and_then(|read| read.entries.iter().find(|entry| state.selected == Some(entry.id)));
    let error = sentence_of(state.entries.as_ref());
    let line = threshold_line(state.threshold.as_ref());
    let empty = read.and_then(|read| {
        if read.entries.is_empty() {
            Some(empty_text(value_of(state.threshold.as_ref()).and_then(Option::as_ref)))
        } else if shown.is_empty() {
            Some(text::slow_log::NO_MATCH.to_owned())
        } else {
            None
        }
    });
    let count = match (read, state.read_at) {
        (Some(read), Some(read_at)) => Some(count_text(read, shown.len(), read_at, zone)),
        _ => None,
    };
    SlowLogView {
        threshold: ThresholdView {
            line,
            to_change: text::slow_log::TO_CHANGE.to_owned(),
            open_console: start_control(
                text::slow_log::OPEN_CONSOLE,
                None,
                "console.show",
                StartOn::target(connection_target(&state.connection.saved.id)),
            ),
        },
        toolbar: SlowLogToolbar {
            filter: FilterView { placeholder: text::slow_log::FILTER.to_owned(), value: state.filter.clone() },
            slower_than: LabeledValue {
                label: text::slow_log::SLOWER_THAN.to_owned(),
                value: state.slower_than_ms.clone(),
            },
            count,
            clear: clear_control(state),
        },
        error,
        table: read.filter(|read| !read.entries.is_empty()).map(|_| SlowLogTable {
            columns: text::slow_log::COLUMNS,
            sorted_by_duration: state.order == SlowLogOrder::Duration,
            rows: shown.iter().map(|entry| row(entry, state, zone)).collect(),
        }),
        empty,
        note: text::slow_log::NOTE.to_owned(),
        inspector: selected.map(|entry| inspection(entry, zone)),
    }
}

#[cfg(test)]
mod tests {
    mod server_slow_log {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::server::read_slow_log::{entry_of, parse_read};
        use crate::server::testing::{
            ZONE, at, at_day, cache_local, cache_production, context_on_local, failed, json_of, plan_of,
        };
        use crate::server::types::read_part;
        use datardo_shared::engine_request::RedisReply;
        use datardo_shared::feature::{Reply, first_answers};
        use datardo_shared::json::{Bytes, Json};
        use serde_json::json;

        fn entry(id: f64, microseconds: f64, name: &str, command: &[&str]) -> SlowLogEntry {
            let key = format!("key:{}", js_number_text(id));
            let command: Vec<&str> = if command.is_empty() { vec!["GET", &key] } else { command.to_vec() };
            let word = |value: &str| RedisReply::Bytes(Bytes::from_text(value));
            entry_of(&RedisReply::Array(vec![
                RedisReply::Number(id),
                RedisReply::Number((at(14, 5, 9) / 1000.0).floor()),
                RedisReply::Number(microseconds),
                RedisReply::Array(command.iter().map(|each| word(each)).collect()),
                word("10.0.0.7:52144"),
                word(name),
            ]))
            .unwrap()
        }

        /// 128 entries, the newest first: 3 of them over 100 ms, 2 from orders-api.
        fn entries() -> Vec<SlowLogEntry> {
            (0..128)
                .map(|index| {
                    let id = 128 - index;
                    let microseconds = match id {
                        100 => 250_000.0,
                        50 => 1_240_000.0,
                        10 => 100_001.0,
                        9 => 100_000.0,
                        _ => 12_345.0,
                    };
                    entry(f64::from(id), microseconds, if id == 7 || id == 8 { "orders-api" } else { "worker" }, &[])
                })
                .collect()
        }

        fn state(change: impl FnOnce(&mut SlowLogState)) -> SlowLogState {
            let mut state = SlowLogState {
                connection: cache_local(),
                entries: Some(read_part(SlowLogEntries { entries: entries(), length: Some(128.0) })),
                threshold: Some(read_part(Some(SlowLogThreshold { microseconds: 10000.0 }))),
                read_at: Some(at(14, 2, 11)),
                now: at(14, 30, 0),
                filter: String::new(),
                slower_than_ms: "0".to_owned(),
                order: SlowLogOrder::Server,
                selected: None,
                clearing: false,
            };
            change(&mut state);
            state
        }

        fn shown(state: &SlowLogState) -> SlowLogView {
            view(state, &ZONE)
        }

        fn rows(state: &SlowLogState) -> Vec<SlowLogRow> {
            shown(state).table.map(|table| table.rows).unwrap_or_default()
        }

        fn empty_entries() -> Option<PartRead<SlowLogEntries>> {
            Some(read_part(SlowLogEntries { entries: Vec::new(), length: Some(0.0) }))
        }

        #[test]
        fn microseconds_show_12_345_ms_1_240_000_show_1_24_s() {
            assert_eq!(duration_text(12_345.0), "12.345 ms");
            assert_eq!(duration_text(1_240_000.0), "1.24 s");
        }

        #[test]
        fn with_the_threshold_10000_the_line_reads_its_sentence_then_how_to_change_it_with_open_console() {
            let view = shown(&state(|_| ()));
            assert_eq!(
                view.threshold.line.as_deref(),
                Some("The server logs the commands that take longer than 10 ms (slowlog-log-slower-than 10000).")
            );
            assert_eq!(
                view.threshold.to_change,
                "To change it, run CONFIG SET slowlog-log-slower-than in the console."
            );
            assert_match(
                &view.threshold.open_console,
                &json!({ "kind": "start", "label": "Open console", "feature": "console.show" }),
            );
        }

        #[test]
        fn slower_than_100_shows_only_the_entries_of_more_than_100_ms_and_the_count_reads_3_of_128_entries() {
            let state = state(|state| state.slower_than_ms = "100".to_owned());
            let ids: Vec<f64> = rows(&state).iter().map(|row| row.id).collect();
            assert_eq!(ids, [100.0, 50.0, 10.0]);
            assert_eq!(shown(&state).toolbar.count.as_deref(), Some("3 of 128 entries · 14:02:11"));
        }

        #[test]
        fn the_filter_orders_api_shows_the_entries_of_the_clients_with_that_name() {
            let pairs: Vec<(f64, String)> = rows(&state(|state| state.filter = "orders-API".to_owned()))
                .into_iter()
                .map(|row| (row.id, row.name))
                .collect();
            assert_eq!(pairs, [(8.0, "orders-api".to_owned()), (7.0, "orders-api".to_owned())]);
        }

        #[test]
        fn the_rows_show_the_time_the_day_for_another_day_the_duration_the_command_the_client_and_the_name() {
            assert_match(
                &rows(&state(|_| ()))[0],
                &json!({ "time": "14:05:09", "duration": "12.345 ms", "command": "GET key:128",
                         "client": "10.0.0.7:52144", "name": "worker" }),
            );
            assert_eq!(rows(&state(|state| state.now = at_day(10, 0, 0, 22)))[0].time, "11-19 14:05:09");
            assert_eq!(cut_command(&"x".repeat(301)), format!("{}…", "x".repeat(300)));
        }

        #[test]
        fn an_empty_slow_log_shows_no_slow_commands_none_took_longer_than_10_ms_off_the_line_and_nothing_is_logged() {
            assert_eq!(
                shown(&state(|state| state.entries = empty_entries())).empty.as_deref(),
                Some("No slow commands: none took longer than 10 ms since the log was last cleared.")
            );
            let off = shown(&state(|state| {
                state.entries = empty_entries();
                state.threshold = Some(read_part(Some(SlowLogThreshold { microseconds: -1.0 })));
            }));
            assert_eq!(
                off.threshold.line.as_deref(),
                Some("The slow log is off (slowlog-log-slower-than -1): no command is logged.")
            );
            assert_eq!(off.empty.as_deref(), Some("Nothing is logged."));
            assert!(off.table.is_none());
        }

        #[test]
        fn a_click_on_duration_puts_the_slowest_first_an_automatic_refresh_keeps_that_order() {
            let sorted = shown(&state(|state| state.order = SlowLogOrder::Duration));
            let table = sorted.table.unwrap();
            assert!(table.sorted_by_duration);
            let ids: Vec<f64> = table.rows.iter().take(2).map(|row| row.id).collect();
            assert_eq!(ids, [50.0, 100.0]);
            let refreshed = rows(&state(|state| {
                state.order = SlowLogOrder::Duration;
                state.read_at = Some(at(14, 2, 16));
            }));
            assert_eq!(refreshed[0].id, 50.0);
        }

        #[test]
        fn more_entries_on_the_server_than_were_read_12_of_1_000_entries_the_server_has_4_096() {
            let thousand: Vec<SlowLogEntry> = (0..1000)
                .map(|index| entry(f64::from(4096 - index), if index < 12 { 200_000.0 } else { 1000.0 }, "worker", &[]))
                .collect();
            let view = shown(&state(|state| {
                state.entries = Some(read_part(SlowLogEntries { entries: thousand, length: Some(4096.0) }));
                state.slower_than_ms = "100".to_owned();
            }));
            assert_eq!(view.toolbar.count.as_deref(), Some("12 of 1,000 entries (the server has 4,096)"));
        }

        #[test]
        fn a_managed_server_that_refuses_config_shows_the_entries_and_the_threshold_is_not_known() {
            let read = parse_read(
                &[
                    Reply::Redis(RedisReply::Array(Vec::new())),
                    Reply::Redis(RedisReply::Number(0.0)),
                    failed("ERR unknown command 'CONFIG'"),
                ],
                &json!({ "part": "entries-and-threshold" }),
            );
            let view = shown(&state(|state| {
                if read.threshold.is_some() {
                    state.threshold = read.threshold;
                }
            }));
            assert_eq!(
                view.threshold.line.as_deref(),
                Some("The threshold is not known: This server does not allow CONFIG GET: ERR unknown command 'CONFIG'")
            );
            assert_eq!(view.table.unwrap().rows.len(), 128);
        }

        #[test]
        fn a_user_whose_acl_denies_slowlog_sees_its_sentence_no_table_and_clear_disabled_with_that_sentence() {
            let read = parse_read(&[failed("NOPERM no"), failed("NOPERM no")], &Json::Null);
            let view = shown(&state(|state| {
                if read.entries.is_some() {
                    state.entries = read.entries;
                }
            }));
            assert_eq!(view.error.as_deref(), Some("SLOWLOG GET needs a user that may run it: NOPERM no"));
            assert!(view.table.is_none());
            assert_match(
                &view.toolbar.clear,
                &json!({ "element": "server.slow-log-reset@toolbar", "enabled": false,
                         "disabledBecause": "SLOWLOG GET needs a user that may run it: NOPERM no" }),
            );
        }

        #[test]
        fn clear_is_enabled_on_cache_local_and_disabled_on_cache_production() {
            assert_match(
                &shown(&state(|_| ())).toolbar.clear,
                &json!({ "feature": "server.slow-log-reset", "enabled": true }),
            );
            assert_match(
                &shown(&state(|state| state.connection = cache_production())).toolbar.clear,
                &json!({ "enabled": false, "disabledBecause": "The connection Cache production is read-only." }),
            );
        }

        #[test]
        fn no_command_shown_in_the_section_or_in_the_inspector_island_holds_a_password() {
            let secret = entry(200.0, 50_000.0, "admin", &["CONFIG", "SET", "requirepass", "s3cret"]);
            let view = shown(&state(|state| {
                state.entries = Some(read_part(SlowLogEntries { entries: vec![secret], length: None }));
                state.selected = Some(200.0);
            }));
            assert_eq!(view.table.as_ref().unwrap().rows[0].command, "CONFIG SET requirepass ***");
            let inspector = view.inspector.as_ref().unwrap();
            assert_eq!(inspector.lines, ["CONFIG", "SET", "requirepass", "***"]);
            assert_eq!(
                json_of(&inspector.copy),
                json!({ "kind": "copy", "label": "Copy command", "text": "CONFIG SET requirepass ***" })
            );
            assert!(!json_of(&view).to_string().contains("s3cret"));
        }

        #[test]
        fn the_inspector_island_shows_the_id_the_time_with_the_date_the_duration_in_microseconds_and_the_client() {
            let view = shown(&state(|state| state.selected = Some(128.0)));
            assert_eq!(
                json_of(&view.inspector.unwrap().fields),
                json!([
                    ["ID", "128"],
                    ["Time", "11-19 14:05:09"],
                    ["Duration", "12,345 µs"],
                    ["Client", "10.0.0.7:52144"],
                    ["Name", "worker"]
                ])
            );
            assert_eq!(
                view.note,
                "A duration is the time the server spent running the command. It leaves out the time the command waited for its turn and the time on the network."
            );
        }

        #[test]
        fn go_to_s_server_slow_log_opens_the_server_page_on_the_slow_log_section() {
            let outcome = plan(&context_on_local("server.slow-log"), &first_answers(Json::Null));
            assert!(json_of(plan_of(&outcome)).to_string().contains("slow-log"));
        }
    }
}
