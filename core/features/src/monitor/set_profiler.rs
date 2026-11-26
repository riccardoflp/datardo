//! Ported from `src/features/monitor/set-profiler.ts`
//! Feature: monitor.set-profiler
//!
//! Turns the profiler of one database on or off, and sets the time over which it records an operation:
//! `db.getSiblingDB("shop").runCommand({ profile: 1, slowms: 100 })`. Started with `{ connection, database, level,
//! slowMs }`, the values of the section's controls (`level` 0 **Off**, 1 **Slow operations**, 2 **All operations**).
//! It runs at once: it is a server setting, and `slowms` is the threshold of the whole server. Ported from
//! Mongoster's `src/monitor.ts › setProfile`.

use super::parts::profiler_steps::{ProfilerLevel, after_profiler, level_of, set_profiler_step, whole_milliseconds};
use super::read_slow_queries::DEFAULT_SLOW_MS;
use super::text;
use super::types::{required_connection, start_args};
use datardo_shared::feature::{
    Answers, Context, Decided, Failure, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde_json::json;

/// What the section says once the profiler of a database is set.
#[must_use]
pub fn profiler_sentence(database: &str, level: ProfilerLevel, slow_ms: f64) -> String {
    match level {
        0 => text::slow::profile::is_off(database),
        2 => text::slow::profile::records_every(database),
        _ => text::slow::profile::records_slower(database, &js_number_text(slow_ms)),
    }
}

/// What a failure says: *Profiler not changed: <the server's message>*.
#[must_use]
pub fn failure_text(message: &str) -> String {
    text::slow::profile::not_changed(message)
}

/// Feature: monitor.set-profiler — refused on a read-only connection and through a mongos; otherwise one step.
///
/// # Errors
/// When it is started without a connection or a database.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    if connection.read_only {
        return Ok(refuse("monitor.set-profiler/read-only", text::slow::profile::read_only(&connection.name)));
    }
    if connection.mongos {
        return Ok(refuse("monitor.set-profiler/unsupported", text::slow::MONGOS));
    }
    let Some(database) = super::types::text_arg(&args, "database") else {
        return Err(Failure::new("monitor.set-profiler is started on a database."));
    };
    let level = level_of(args.get("level"));
    let slow_ms = whole_milliseconds(args.get("slowMs")).unwrap_or(DEFAULT_SLOW_MS);
    let after = after_profiler(
        &connection,
        &profiler_sentence(database, level, slow_ms),
        json!({ "connection": connection.id, "source": "profiler", "database": database }),
    );
    Ok(run(Plan {
        title: text::slow::profile::title(database),
        steps: vec![Step::Engine(set_profiler_step(&connection, database, f64::from(level), Some(slow_ms)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::slow::profile::CANNOT_UNDO.to_owned() },
        publishes: false,
        after,
    }))
}

/// Feature: monitor.set-profiler.
pub const SET_PROFILER: OperationFeature = OperationFeature { id: "monitor.set-profiler", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_set_profiler {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{
            cluster, context_of, context_on, local, monitor_state, plan_of, production, started_with,
        };
        use datardo_shared::feature::Danger;

        fn plan_with(more: &Json) -> Decided<Outcome> {
            let mut args = json!({ "connection": local().saved.id, "database": "shop" });
            for (key, value) in more.as_object().unwrap() {
                args[key] = value.clone();
            }
            plan(&context_of("monitor.set-profiler"), &started_with(args))
        }

        fn texts(plan: &Plan) -> Vec<&str> {
            plan.steps.iter().map(Step::text).collect()
        }

        #[test]
        fn sends_profile_1_slowms_250_on_shop_and_says_what_the_profiler_records() {
            let shown = plan_of(plan_with(&json!({ "level": 1, "slowMs": 250 })));
            assert_eq!(shown.title, "Set the profiler of shop");
            assert_eq!(texts(&shown), vec!["db.getSiblingDB(\"shop\").runCommand({ profile: 1, slowms: 250 })"]);
            assert_eq!(shown.danger, Danger::None);
            assert_json(
                &shown.after[0],
                &json!({ "kind": "notify", "level": "success",
                    "text": "The profiler of shop records operations slower than 250 ms." }),
            );
            assert_match(
                &shown.after[1],
                &json!({ "kind": "start", "feature": "monitor.read-slow-queries",
                    "args": { "connection": local().saved.id, "source": "profiler", "database": "shop" } }),
            );
            assert_eq!(shown.after.len(), 2);
        }

        #[test]
        fn sends_profile_0_for_off_and_profile_2_for_all_operations() {
            let off = plan_of(plan_with(&json!({ "level": 0, "slowMs": 250 })));
            assert_eq!(off.steps[0].text(), "db.getSiblingDB(\"shop\").runCommand({ profile: 0, slowms: 250 })");
            assert_match(&off.after[0], &json!({ "text": "The profiler of shop is off." }));
            let every = plan_of(plan_with(&json!({ "level": 2, "slowMs": 100 })));
            assert_eq!(every.steps[0].text(), "db.getSiblingDB(\"shop\").runCommand({ profile: 2, slowms: 100 })");
            assert_match(&every.after[0], &json!({ "text": "The profiler of shop records every operation." }));
        }

        #[test]
        fn sends_12_6_as_13_and_5_as_0() {
            assert!(plan_of(plan_with(&json!({ "level": 1, "slowMs": 12.6 }))).steps[0].text().contains("slowms: 13"));
            assert!(plan_of(plan_with(&json!({ "level": 1, "slowMs": -5 }))).steps[0].text().contains("slowms: 0"));
        }

        #[test]
        fn refuses_on_a_read_only_connection_and_through_a_mongos() {
            let read_only = plan(
                &context_on("monitor.set-profiler", &production(), monitor_state()),
                &started_with(json!({ "connection": production().saved.id, "database": "shop" })),
            );
            assert_json(
                &read_only.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.set-profiler/read-only",
                    "message": "The connection Production is read-only: the profiler can't be changed." }),
            );
            let mongos = plan(
                &context_on("monitor.set-profiler", &cluster(), monitor_state()),
                &started_with(json!({ "connection": cluster().saved.id, "database": "shop" })),
            );
            assert_match(&mongos.unwrap(), &json!({ "kind": "refuse", "code": "monitor.set-profiler/unsupported" }));
        }

        #[test]
        fn says_profiler_not_changed_with_the_server_s_message() {
            assert_eq!(failure_text("not authorized"), "Profiler not changed: not authorized");
        }
    }
}
