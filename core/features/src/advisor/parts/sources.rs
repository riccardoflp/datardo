//! Ported from `src/features/advisor/parts/sources.ts`
//! What `advisor.show` says of what it analyzed: the summary of the collections, the indexes and the suggestions, and
//! where the slow operations come from, with **Turn on…** for the databases whose profiler is off.

use super::words::{AdvisorControl, StartGiven, ago_text, start_control};
use crate::advisor::read_indexes::ScopeIndexes;
use crate::advisor::read_slow_operations::{LogSource, ScopeSlowOperations};
use crate::advisor::text;
use crate::connection::overview::size_text;
use datardo_shared::ids::ConnectionId;
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;

/// The databases whose profiler is off that get a **Turn on for shop…** button, at most.
pub const TURN_ON_BUTTONS: usize = 8;

/// The threshold when no profiler said it.
const DEFAULT_THRESHOLD: f64 = 100.0;

/// A line under the sources, with its buttons.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SourceNote {
    /// What it says.
    pub text: String,
    /// Its buttons.
    pub buttons: Vec<AdvisorControl>,
}

/// Where the slow operations come from.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SourcesView {
    /// The line.
    pub line: String,
    /// The lines under it.
    pub notes: Vec<SourceNote>,
}

/// A count as the texts take it.
fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

/// `12 collections · 34 indexes · 1.2 GB of indexes · 5 suggestions`, or `… · nothing to suggest`.
#[must_use]
pub fn summary_text(indexes: &ScopeIndexes, suggestions: usize) -> String {
    let all: Vec<_> = indexes.collections.iter().flat_map(|collection| &collection.indexes).collect();
    let bytes = all.iter().fold(0.0, |total, index| total + index.size.unwrap_or(0.0));
    [
        text::summary::collections(count(indexes.collections.len())),
        text::summary::indexes(count(all.len())),
        text::summary::size(&size_text(bytes)),
        if suggestions == 0 {
            text::summary::NOTHING.to_owned()
        } else {
            text::summary::suggestions(count(suggestions))
        },
    ]
    .join(" · ")
}

fn line_of(slow: &ScopeSlowOperations, now: f64) -> String {
    let threshold = slow.threshold.unwrap_or(DEFAULT_THRESHOLD);
    let giving: Vec<_> = slow.profilers.iter().filter(|each| each.operations > 0).collect();
    let from_profiler: u64 = giving.iter().map(|each| each.operations).sum();
    let from_log = match &slow.log {
        LogSource::Read { operations } => *operations,
        _ => 0,
    };
    let Some(oldest) = slow.oldest.filter(|_| from_profiler + from_log != 0) else {
        return text::sources::none(threshold);
    };
    let named = match giving.as_slice() {
        [only] if from_log == 0 => Some(only.database.as_str()),
        _ => None,
    };
    let parts: Vec<String> = [
        (from_profiler > 0).then(|| text::sources::from_profiler(from_profiler, named)),
        (from_log > 0).then(|| text::sources::from_log(from_log)),
    ]
    .into_iter()
    .flatten()
    .collect();
    text::sources::line(threshold, &parts.join(", "), &ago_text(now - oldest))
}

/// What the sources show, for a connection that may write or not.
#[derive(Clone, PartialEq, Debug)]
pub struct SourcesInput {
    /// The connection.
    pub connection: ConnectionId,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The time, in milliseconds since 1970.
    pub now: f64,
}

fn turn_on(input: &SourcesInput, database: &str, label: String, threshold: f64) -> AdvisorControl {
    start_control(StartGiven {
        label,
        element: Some("advisor.turn-on-profiler@toolbar".to_owned()),
        feature: "advisor.turn-on-profiler".to_owned(),
        target: Target::Database { connection: input.connection.clone(), database: database.to_owned() },
        args: json!({ "connection": input.connection, "database": database }),
        tooltip: Some(text::sources::turn_on_tooltip(database, threshold)),
        read_only: false,
    })
}

#[allow(clippy::float_cmp)]
fn profiler_off_notes(input: &SourcesInput, slow: &ScopeSlowOperations) -> Vec<SourceNote> {
    let threshold = slow.threshold.unwrap_or(DEFAULT_THRESHOLD);
    let off: Vec<&str> = slow
        .profilers
        .iter()
        .filter(|each| each.level == Some(0.0) && each.operations == 0)
        .map(|each| each.database.as_str())
        .collect();
    match off.as_slice() {
        [] => vec![],
        [only] => {
            let buttons = if input.read_only {
                vec![]
            } else {
                vec![turn_on(input, only, text::sources::TURN_ON.to_owned(), threshold)]
            };
            vec![SourceNote { text: text::sources::profiler_off(only), buttons }]
        }
        _ => {
            let buttons = if input.read_only {
                vec![]
            } else {
                off.iter()
                    .take(TURN_ON_BUTTONS)
                    .map(|database| turn_on(input, database, text::sources::turn_on_for(database), threshold))
                    .collect()
            };
            vec![SourceNote { text: text::sources::profilers_off(count(off.len())), buttons }]
        }
    }
}

/// Where the slow operations come from, and the lines under it.
#[must_use]
pub fn sources_view(input: &SourcesInput, indexes: &ScopeIndexes, slow: &ScopeSlowOperations) -> SourcesView {
    let failures = slow
        .profilers
        .iter()
        .filter_map(|each| each.error.as_ref().map(|error| text::sources::failed(&each.database, error)))
        .chain(indexes.failed.iter().map(|each| text::sources::failed(&each.namespace, &each.message)));
    let mut notes = Vec::new();
    if let LogSource::Failed { message } = &slow.log {
        notes.push(SourceNote { text: text::sources::log_unreadable(message), buttons: vec![] });
    }
    notes.extend(profiler_off_notes(input, slow));
    notes.extend(failures.map(|each| SourceNote { text: each, buttons: vec![] }));
    SourcesView { line: line_of(slow, input.now), notes }
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/show.test.ts` whose subject is the summary and the sources.

    mod advisor_show {
        use super::super::*;
        use crate::advisor::testing::{
            HOUR, OperationGiven, collection_of, index, indexes_of, orders, profiler, slow_of, times,
        };
        use crate::connection::testing::assert_json;
        use crate::monitor::testing::{NOW, local};

        fn input() -> SourcesInput {
            SourcesInput { connection: local().saved.id, read_only: false, now: NOW }
        }

        #[test]
        fn _12_collections_34_indexes_of_1_288_490_189_bytes_and_5_advices_with_no_advice_nothing_to_suggest() {
            // The first collection has 23 indexes, one of them nearly all the bytes; the 11 others one index of 1 byte.
            let first: Vec<_> = (0..23)
                .map(|at| {
                    let size = if at == 0 { 1_288_490_189.0 - 33.0 } else { 1.0 };
                    index(&format!("i{at}"), &json!({ format!("f{at}"): 1 }), &json!({ "size": size }))
                })
                .collect();
            let collections: Vec<_> = (0..12)
                .map(|at| {
                    let indexes = if at == 0 {
                        first.clone()
                    } else {
                        vec![index("i", &json!({ "f": 1 }), &json!({ "size": 1 }))]
                    };
                    collection_of(&format!("shop.c{at}"), indexes)
                })
                .collect();
            assert_eq!(
                summary_text(&indexes_of(collections.clone(), vec![]), 5),
                "12 collections · 34 indexes · 1.2 GB of indexes · 5 suggestions"
            );
            assert_eq!(
                summary_text(&indexes_of(collections, vec![]), 0),
                "12 collections · 34 indexes · 1.2 GB of indexes · nothing to suggest"
            );
        }

        #[test]
        fn with_the_profiler_of_shop_off_and_nothing_from_it_turn_on_with_10_such_databases_8_buttons() {
            let off = ScopeSlowOperations { profilers: vec![profiler("shop", 0.0, 0)], ..slow_of() };
            let one = sources_view(&input(), &indexes_of(vec![orders()], vec![]), &off);
            assert_json(
                &one.notes,
                &json!([{
                    "text": "The profiler of shop is off: only the slow operations still in the server log are seen.",
                    "buttons": [{
                        "kind": "start",
                        "label": "Turn on…",
                        "element": "advisor.turn-on-profiler@toolbar",
                        "feature": "advisor.turn-on-profiler",
                        "target": { "kind": "database", "connection": local().saved.id, "database": "shop" },
                        "args": { "connection": local().saved.id, "database": "shop" },
                        "tooltip": "Record the operations on shop slower than 100 ms",
                        "enabled": true,
                    }],
                }]),
            );
            let ten = (0..10).map(|at| profiler(&format!("db{at}"), 0.0, 0)).collect();
            let many = sources_view(
                &input(),
                &indexes_of(vec![orders()], vec![]),
                &ScopeSlowOperations { profilers: ten, ..slow_of() },
            );
            assert_eq!(
                many.notes[0].text,
                "The profiler is off on 10 databases: only the slow operations still in the server log are seen."
            );
            let labels: Vec<String> = many.notes[0]
                .buttons
                .iter()
                .map(|each| match each {
                    AdvisorControl::Start { label, .. } => label.clone(),
                    _ => String::new(),
                })
                .collect();
            assert_eq!(labels, (0..8).map(|at| format!("Turn on for db{at}…")).collect::<Vec<_>>());
        }

        #[test]
        fn where_the_slow_operations_come_from_naming_the_database_only_when_its_profiler_gave_them_all() {
            let operations = times(2, &OperationGiven { time: Some(NOW - 3.0 * HOUR), ..OperationGiven::default() });
            let both = ScopeSlowOperations {
                operations,
                profilers: vec![profiler("shop", 1.0, 240)],
                log: LogSource::Read { operations: 12 },
                oldest: Some(NOW - 3.0 * HOUR),
                ..slow_of()
            };
            let indexes = indexes_of(vec![orders()], vec![]);
            assert_eq!(
                sources_view(&input(), &indexes, &both).line,
                "Slow operations (slower than 100 ms): 240 operations from the profiler, 12 operations from the server log, since 3 hours ago."
            );
            let profiler_only = ScopeSlowOperations { log: LogSource::Read { operations: 0 }, ..both };
            assert_eq!(
                sources_view(&input(), &indexes, &profiler_only).line,
                "Slow operations (slower than 100 ms): 240 operations from the profiler of shop, since 3 hours ago."
            );
            assert_eq!(
                sources_view(&input(), &indexes, &slow_of()).line,
                "Slow operations (slower than 100 ms): none."
            );
        }

        #[test]
        fn when_the_server_log_cannot_be_read_it_says_so_under_the_sources() {
            let shown = sources_view(
                &input(),
                &indexes_of(vec![orders()], vec![]),
                &ScopeSlowOperations { log: LogSource::Failed { message: "not authorized".to_owned() }, ..slow_of() },
            );
            assert_json(
                &shown.notes[0],
                &json!({ "text": "The server log can't be read: not authorized", "buttons": [] }),
            );
        }
    }
}
