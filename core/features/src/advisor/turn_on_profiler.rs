//! Ported from `src/features/advisor/turn-on-profiler.ts`
//! Feature: advisor.turn-on-profiler
//!
//! Makes a database record its slow operations, so that the advisor has more than the last lines of the server log
//! to work on: reads the threshold with `{ profile: -1 }` (`advisor.read-slow-operations` with `log: false`), then one
//! step, `db.getSiblingDB("shop").runCommand({ profile: 1, slowms: 100 })` with the threshold just read, after a
//! confirmation. Started with `{ connection, database }`. Ported from Mongoster's `src/advisor.ts › enableProfiler`.

use super::text;
use super::types::{advisor_connection, start_args, text_arg};
use crate::monitor::parts::ejson::{int, record_of};
use crate::monitor::parts::requests::{database_command, mongo_step};
use crate::monitor::read_slow_queries::DEFAULT_SLOW_MS;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, need_read,
    refuse, run,
};
use datardo_shared::js::{math_max, math_round};
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// The threshold the read under `profile` gave; 100 ms when the server reports none or the read failed.
fn threshold_of(answers: &Answers) -> f64 {
    record_of(answers.get("profile"))
        .and_then(|read| read.get("threshold"))
        .and_then(Json::as_f64)
        .unwrap_or(DEFAULT_SLOW_MS)
}

/// Feature: advisor.turn-on-profiler — reads the threshold, then the plan that turns the profiler on.
///
/// # Errors
/// When it is started without a database of a connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = advisor_connection(context, &args);
    let database = text_arg(&args, "database").or(match &context.target {
        Target::Database { database, .. } => Some(database.as_str()),
        _ => None,
    });
    let (Some(connection), Some(database)) = (connection, database) else {
        return Err(Failure::new("advisor.turn-on-profiler is started on a database of a connection."));
    };
    if connection.read_only {
        return Ok(refuse("advisor.turn-on-profiler/read-only", text::turn_on::read_only(&connection.name)));
    }
    if !answers.contains_key("profile") {
        return Ok(need_read(
            "profile",
            "advisor.read-slow-operations",
            json!({ "connection": connection.id, "databases": [database], "profiled": [], "collections": [],
                "log": false }),
        ));
    }
    let threshold = math_max(0.0, math_round(threshold_of(answers)));
    let request = database_command(database, json!({ "profile": int(1.0), "slowms": int(threshold) }), None);
    Ok(run(Plan {
        title: text::turn_on::title(database),
        steps: vec![Step::Engine(mongo_step(&connection.id, request, true))],
        danger: Danger::Confirm {
            text: format!("{} {}", text::turn_on::question(database), text::turn_on::says(database, threshold)),
            button: text::turn_on::BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::turn_on::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: text::turn_on::done(database, threshold),
                actions: None,
                details: None,
                element: None,
            },
            After::Refresh { connection: Some(connection.id) },
        ],
    }))
}

/// What the section says when the step failed: *Profiler not changed: <the server's message>*.
#[must_use]
pub fn failure_text(message: &str) -> String {
    text::turn_on::failed(message)
}

/// Feature: advisor.turn-on-profiler.
pub const TURN_ON_PROFILER: OperationFeature = OperationFeature { id: "advisor.turn-on-profiler", plan };

#[cfg(test)]
mod tests {
    mod advisor_turn_on_profiler {
        use super::super::*;
        use crate::advisor::read_slow_operations::scope_slow_operations;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{cluster, context_on, local, monitor_state, plan_of, production};
        use datardo_shared::connection::ConnectionView;
        use datardo_shared::json::to_json;

        fn int(value: i64) -> Json {
            crate::monitor::testing::int(value)
        }

        fn on_shop(connection: &ConnectionView) -> Context {
            let mut context = context_on("advisor.turn-on-profiler", connection, monitor_state());
            context.target = Target::Database { connection: connection.saved.id.clone(), database: "shop".to_owned() };
            context
        }

        fn started(connection: &ConnectionView) -> Answers {
            let mut answers = Answers::new();
            answers.insert("args".to_owned(), json!({ "connection": connection.saved.id, "database": "shop" }));
            answers
        }

        /// The answers once `{ profile: -1 }` gave a threshold.
        fn with_threshold(slowms: Option<i64>, connection: &ConnectionView) -> Answers {
            let reply = match slowms {
                None => json!({ "was": int(0), "ok": int(1) }),
                Some(slowms) => json!({ "was": int(0), "slowms": int(slowms), "ok": int(1) }),
            };
            let read = scope_slow_operations(
                &[reply],
                &json!({ "databases": ["shop"], "profiled": [], "collections": [], "log": false }),
            );
            let mut answers = started(connection);
            answers.insert("profile".to_owned(), to_json(&read));
            answers
        }

        #[test]
        fn reads_profile_1_of_shop_first_for_the_threshold_and_nothing_else() {
            assert_json(
                &plan(&on_shop(&local()), &started(&local())).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "profile",
                        "read": "advisor.read-slow-operations",
                        "args": { "connection": local().saved.id, "databases": ["shop"], "profiled": [],
                            "collections": [], "log": false },
                    },
                }),
            );
        }

        #[test]
        fn turn_on_for_shop_with_a_threshold_of_250_ms_asks_turn_on_the_profiler_of_shop_and_sends_profile_1_slowms_250()
         {
            let shown = plan_of(plan(&on_shop(&local()), &with_threshold(Some(250), &local())));
            assert_eq!(shown.title, "Turn on the profiler of shop");
            assert_json(
                &shown.danger,
                &json!({
                    "kind": "confirm",
                    "text": "Turn on the profiler of shop? Operations on shop slower than 250 ms will be recorded in shop.system.profile (a small capped collection), so the advisor can see which queries need an index. Profiling adds a little work to slow operations; it can be turned off from the Monitor page.",
                    "button": "Turn on",
                }),
            );
            assert_eq!(shown.steps.len(), 1);
            assert_match(
                &shown.steps[0],
                &json!({
                    "kind": "engine",
                    "writes": true,
                    "request": { "database": "shop", "method": "runCommand",
                        "arguments": [{ "profile": int(1), "slowms": int(250) }] },
                    "text": "db.getSiblingDB(\"shop\").runCommand({ profile: 1, slowms: 250 })",
                }),
            );
        }

        #[test]
        fn with_no_threshold_from_the_server_100_ms() {
            let shown = plan_of(plan(&on_shop(&local()), &with_threshold(None, &local())));
            assert_match(
                &shown.steps[0],
                &json!({ "text": "db.getSiblingDB(\"shop\").runCommand({ profile: 1, slowms: 100 })" }),
            );
        }

        #[test]
        fn after_it_ran_it_notifies_and_the_page_reads_and_analyzes_again() {
            let shown = plan_of(plan(&on_shop(&local()), &with_threshold(Some(250), &local())));
            assert_json(
                &shown.after,
                &json!([
                    {
                        "kind": "notify",
                        "level": "success",
                        "text": "The profiler of shop records operations slower than 250 ms. Use the application for a while, then refresh.",
                    },
                    { "kind": "refresh", "connection": local().saved.id },
                ]),
            );
        }

        #[test]
        fn it_cannot_be_undone_from_the_undo_history() {
            let shown = plan_of(plan(&on_shop(&local()), &with_threshold(Some(250), &local())));
            assert_json(
                &shown.undo,
                &json!({ "cannot": "It changes a setting of the server, not documents. The Slow queries section of the Monitor page turns the profiler off again." }),
            );
        }

        #[test]
        fn only_shop_is_changed_the_plan_has_one_step_on_shop() {
            let shown = plan_of(plan(&on_shop(&local()), &with_threshold(Some(250), &local())));
            assert_eq!(shown.steps.len(), 1);
            assert_match(&shown.steps[0], &json!({ "request": { "database": "shop" } }));
        }

        #[test]
        fn on_production_the_command_is_refused_with_advisor_turn_on_profiler_read_only_and_no_turn_on_is_shown() {
            assert_json(
                &plan(&on_shop(&production()), &started(&production())).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "advisor.turn-on-profiler/read-only",
                    "message": "The connection Production is read-only: the profiler can't be changed.",
                }),
            );
        }

        #[test]
        fn through_a_mongos_the_server_s_error_is_shown_as_profiler_not_changed() {
            let shown = plan_of(plan(&on_shop(&cluster()), &with_threshold(Some(100), &cluster())));
            assert_eq!(shown.steps.len(), 1);
            assert_eq!(
                failure_text("profile is not supported on mongos"),
                "Profiler not changed: profile is not supported on mongos"
            );
        }
    }
}
