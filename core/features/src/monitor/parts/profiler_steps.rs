//! Ported from `src/features/monitor/parts/profiler-steps.ts`
//! What the Operations of the profiler share (`monitor.set-profiler`, `monitor.set-log-threshold`,
//! `monitor.clear-profiler`): the database and the numbers they are started with, the profiler's state they read, the
//! step that sets a profiler, and the slow operations read again once they ran.

use super::ejson::{int, is_record, record_of};
use super::failure::{PartRead, value_of_part};
use super::requests::{WRITE_TIME_LIMIT_MS, database_command, mongo_step};
use super::units::js_round;
use crate::monitor::read_slow_queries::ProfilerState;
use crate::monitor::types::MonitorConnection;
use datardo_shared::feature::{After, Answers, EngineStep, Level};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// A level of the profiler: 0 off, 1 slow operations, 2 every operation.
pub type ProfilerLevel = u8;

/// The milliseconds typed, rounded to a whole number, 0 at least: `12.6` is 13, `-5` is 0.
#[must_use]
pub fn whole_milliseconds(value: Option<&Json>) -> Option<f64> {
    let number = value?.as_f64().filter(|number| number.is_finite())?;
    let rounded = js_round(number);
    Some(if rounded > 0.0 { rounded } else { 0.0 })
}

/// The level of the arguments: 0, 1 or 2; 1 when it is none of them.
#[must_use]
pub fn level_of(value: Option<&Json>) -> ProfilerLevel {
    match value.and_then(Json::as_f64) {
        Some(0.0) => 0,
        Some(2.0) => 2,
        _ => 1,
    }
}

/// The step that sets the profiler of a database: `db.getSiblingDB("shop").runCommand({ profile: 1, slowms: 100 })`.
#[must_use]
pub fn set_profiler_step(
    connection: &MonitorConnection,
    database: &str,
    level: f64,
    slow_ms: Option<f64>,
) -> EngineStep {
    let command = match slow_ms {
        None => json!({ "profile": int(level) }),
        Some(slow_ms) => json!({ "profile": int(level), "slowms": int(slow_ms) }),
    };
    mongo_step(&connection.id, database_command(database, command, Some(WRITE_TIME_LIMIT_MS)), true)
}

/// The arguments of the read of the profiler's state of a database (`monitor.read-slow-queries`).
#[must_use]
pub fn profiler_state_args(connection: &MonitorConnection, database: &str) -> Json {
    json!({ "connection": connection.id, "database": database, "source": "profiler", "only": "profiler" })
}

/// The profiler's state read under `key`, when it was read.
#[must_use]
pub fn profiler_state_read(answers: &Answers, key: &str) -> Option<ProfilerState> {
    let read = answers.get(key).filter(|read| is_record(*read))?;
    let part = record_of(read)?.get("profiler")?;
    let part: PartRead<ProfilerState> = serde_json::from_value(part.clone()).ok()?;
    value_of_part(Some(&part)).copied()
}

/// What follows a change of the profiler: the sentence of the section, and the slow operations read again.
#[must_use]
pub fn after_profiler(connection: &MonitorConnection, sentence: &str, args: Json) -> Vec<After> {
    vec![
        After::Notify { level: Level::Success, text: sentence.to_owned(), actions: None, details: None, element: None },
        After::Start {
            feature: FeatureId::from("monitor.read-slow-queries"),
            target: Target::Connection { connection: connection.id.clone() },
            args: Some(args),
        },
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn rounds_the_milliseconds_and_reads_the_level() {
        assert_eq!(whole_milliseconds(Some(&json!(12.6))), Some(13.0));
        assert_eq!(whole_milliseconds(Some(&json!(-5))), Some(0.0));
        assert_eq!(whole_milliseconds(Some(&json!("5"))), None);
        assert_eq!(level_of(Some(&json!(0))), 0);
        assert_eq!(level_of(Some(&json!(2))), 2);
        assert_eq!(level_of(Some(&json!(7))), 1);
        assert_eq!(level_of(None), 1);
    }
}
