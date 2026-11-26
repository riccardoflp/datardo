//! Ported from `src/features/runner/log.ts`
//! Feature: runner.log. Everything Datardo did, in order: every step sent and its outcome, every refusal, every
//! notification. `view` says which lines show for the filters of the toolbar; [`OPEN`] is what **Show log** and
//! **Show in log** start.
//!
//! The core reads no time zone (it is pure): a time is written in the local time zone it is given, the system's,
//! which the TypeScript's `Date` read from its process.

use datardo_shared::js::{js_number_text, js_trim, string_to_number};
use datardo_shared::zone::LocalZone;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::runner::{LogKind, LogLine};
use serde::{Deserialize, Serialize};

/// The kinds the toolbar filters by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogKindFilter {
    /// The steps and their outcomes.
    Steps,
    /// The refusals.
    Refusals,
    /// The errors.
    Errors,
}

impl LogKindFilter {
    /// The kinds of lines it keeps.
    #[must_use]
    pub fn kinds(self) -> &'static [LogKind] {
        match self {
            Self::Steps => &[LogKind::Step, LogKind::Outcome],
            Self::Refusals => &[LogKind::Refusal],
            Self::Errors => &[LogKind::Error],
        }
    }
}

/// What the toolbar filters by; an absent filter keeps every line.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct LogFilter {
    /// The source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// The kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<LogKindFilter>,
    /// The text typed.
    pub text: String,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LogView {
    /// The lines the filters keep.
    pub lines: Vec<LogLine>,
    /// The sources of the lines, for the menus of the toolbar, in the order they first came.
    pub sources: Vec<String>,
    /// The connections of the lines, in the order they first came.
    pub connections: Vec<String>,
    /// The Log is empty, not only filtered.
    pub empty: bool,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LogState {
    /// The lines of the Log.
    pub log: Vec<LogLine>,
    /// The filters.
    pub filter: LogFilter,
}

fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for name in names {
        if !seen.iter().any(|each| each == name) {
            seen.push(name.to_owned());
        }
    }
    seen
}

/// Feature: runner.log. The lines the filters keep.
#[must_use]
pub fn view(state: &LogState) -> LogView {
    let filter = &state.filter;
    let text = js_trim(&filter.text).to_lowercase();
    let lines = state
        .log
        .iter()
        .filter(|line| {
            filter.source.as_ref().is_none_or(|source| *source == line.source)
                && filter.connection.as_ref().is_none_or(|connection| line.connection.as_ref() == Some(connection))
                && filter.kind.is_none_or(|kind| kind.kinds().contains(&line.kind))
                && (text.is_empty() || line.text.to_lowercase().contains(&text))
        })
        .cloned()
        .collect();
    LogView {
        lines,
        sources: distinct(state.log.iter().map(|line| line.source.as_str())),
        connections: distinct(state.log.iter().filter_map(|line| line.connection.as_deref())),
        empty: state.log.is_empty(),
    }
}

/// The time of a line to the millisecond, in the local time zone: `14:03:27.512`.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn time_text(time: f64, zone: &LocalZone) -> String {
    let of_day = (zone.local_ms(time).floor() as i64).rem_euclid(86_400_000);
    let seconds = of_day / 1000;
    format!("{:02}:{:02}:{:02}.{:03}", seconds / 3600, seconds / 60 % 60, seconds % 60, of_day % 1000)
}

/// Lines as text, for **Copy** and **Export…**: the time, the connection, the source and the text, by tabs.
#[must_use]
pub fn lines_text(lines: &[LogLine], zone: &LocalZone) -> String {
    lines
        .iter()
        .map(|line| {
            [
                time_text(line.time, zone),
                line.connection.clone().unwrap_or_default(),
                line.source.clone(),
                line.text.clone(),
            ]
            .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where the Log opens: at a line (**Show in log**), or filtered to a source (the MCP state of the top bar).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LogPlace {
    /// At a line.
    Line {
        /// The number of the line.
        line: f64,
    },
    /// Filtered to a source.
    Source {
        /// The source.
        source: String,
    },
}

/// The part of the page asked for, as `state.runner.opened.at` holds it: `line:42`, `source:MCP`.
#[must_use]
pub fn log_place(at: Option<&str>) -> Option<LogPlace> {
    let at = at?;
    if let Some(line) = at.strip_prefix("line:") {
        let line = string_to_number(line);
        return (line.is_finite() && line.fract() == 0.0).then_some(LogPlace::Line { line });
    }
    at.strip_prefix("source:").map(|source| LogPlace::Source { source: source.to_owned() })
}

fn place_asked(args: &Json) -> Option<String> {
    let record = args.as_object()?;
    if let Some(line) = record.get("line").and_then(Json::as_f64) {
        return Some(format!("line:{}", js_number_text(line)));
    }
    record.get("source").and_then(Json::as_str).map(|source| format!("source:{source}"))
}

fn open_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let at = place_asked(datardo_shared::feature::args_of(answers));
    Ok(run(Plan {
        title: "Log".to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: "Opening a page writes nothing.".to_owned() },
        publishes: false,
        after: vec![After::Open { page: "log".to_owned(), at }],
    }))
}

/// Feature: runner.log. Opening the Log page: no step; what follows shows it, at a line or for a source.
pub const OPEN: OperationFeature = OperationFeature { id: "runner.log", plan: open_plan };

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use datardo_shared::feature::{Platform, StartedBy, first_answers};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::state::initial_state;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    fn line(id: u64, source: &str, kind: LogKind, connection: Option<&str>, text: Option<&str>) -> LogLine {
        LogLine {
            id,
            time: 0.0,
            source: source.to_owned(),
            connection: connection.map(str::to_owned),
            kind,
            text: text.map_or_else(|| format!("[document.delete] step {id}"), str::to_owned),
        }
    }

    fn lines() -> Vec<LogLine> {
        vec![
            line(1, "document.delete", LogKind::Step, Some("Local"), None),
            line(2, "document.delete", LogKind::Outcome, Some("Local"), None),
            line(3, "MCP", LogKind::Refusal, None, Some("[MCP] refused: find/read-only")),
            line(4, "key.delete", LogKind::Error, Some("Cache"), Some("[key.delete] failed: OOM")),
        ]
    }

    mod runner_log {
        use super::*;

        #[test]
        fn filters_by_source_connection_kind_and_text() {
            let shown = |filter: LogFilter| -> Vec<u64> {
                view(&LogState { log: lines(), filter }).lines.iter().map(|line| line.id).collect()
            };
            let none = LogFilter::default;
            assert_eq!(shown(none()), [1, 2, 3, 4]);
            assert_eq!(shown(LogFilter { source: Some("MCP".to_owned()), ..none() }), [3]);
            assert_eq!(shown(LogFilter { connection: Some("Local".to_owned()), ..none() }), [1, 2]);
            assert_eq!(shown(LogFilter { kind: Some(LogKindFilter::Steps), ..none() }), [1, 2]);
            assert_eq!(shown(LogFilter { kind: Some(LogKindFilter::Refusals), ..none() }), [3]);
            assert_eq!(shown(LogFilter { kind: Some(LogKindFilter::Errors), ..none() }), [4]);
            assert_eq!(shown(LogFilter { text: "oom".to_owned(), ..none() }), [4]);
            let all = view(&LogState { log: lines(), filter: none() });
            assert_eq!(all.sources, ["document.delete", "MCP", "key.delete"]);
            assert_eq!(all.connections, ["Local", "Cache"]);
            assert!(!all.empty);
        }

        #[test]
        fn has_the_time_to_the_millisecond_the_connection_the_source_and_the_text_of_each_line() {
            // 2026-01-02 14:03:27.512 in Rome (UTC+1 in winter).
            let rome = LocalZone::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
            let time = 1_767_359_007_512.0;
            assert_eq!(time_text(time, &rome), "14:03:27.512");
            // 2026-07-02, in summer time (UTC+2).
            assert_eq!(time_text(time + 181.0 * 86_400_000.0, &rome), "15:03:27.512");
            let mut first = line(1, "document.delete", LogKind::Step, Some("Local"), None);
            first.time = time;
            assert_eq!(lines_text(&[first], &rome), "14:03:27.512\tLocal\tdocument.delete\t[document.delete] step 1");
        }

        #[test]
        fn opens_at_a_line_for_show_in_log_and_filtered_to_a_source_for_the_mcp_state() {
            let context = Context {
                feature: FeatureId::from("runner.log"),
                now: 0.0,
                platform: Platform::Windows,
                started_by: StartedBy::User,
                place: None,
                target: Target::App,
                state: Arc::new(initial_state()),
                zone: LocalZone::UTC,
            };
            let after = |args: Json| match (OPEN.plan)(&context, &first_answers(args)) {
                Ok(Outcome::Run { plan }) => plan.after,
                _ => Vec::new(),
            };
            assert_eq!(
                after(json!({ "line": 42 })),
                [After::Open { page: "log".to_owned(), at: Some("line:42".to_owned()) }]
            );
            assert_eq!(log_place(Some("line:42")), Some(LogPlace::Line { line: 42.0 }));
            assert_eq!(
                after(json!({ "source": "MCP" })),
                [After::Open { page: "log".to_owned(), at: Some("source:MCP".to_owned()) }]
            );
            assert_eq!(log_place(Some("source:MCP")), Some(LogPlace::Source { source: "MCP".to_owned() }));
        }
    }
}
