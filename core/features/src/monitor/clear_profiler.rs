//! Ported from `src/features/monitor/clear-profiler.ts`
//! Feature: monitor.clear-profiler
//!
//! Empties `system.profile` of one database and leaves the profiler recording as before: the server drops it only
//! while the profiler is off, so the plan turns it off, drops the collection and sets it back. Started with `{
//! connection, database }`. It reads the profiler's level and threshold (`monitor.read-slow-queries`, `only:
//! "profiler"`) and the collections of the database (`tree.list-collections`) first. Ported from Mongoster's
//! `src/monitor.ts › clearProfile`.

use super::parts::ejson::{list_of, record_of, text_of};
use super::parts::profiler_steps::{after_profiler, profiler_state_args, profiler_state_read, set_profiler_step};
use super::parts::requests::{CollectionCall, WRITE_TIME_LIMIT_MS, collection_call, mongo_step};
use super::read_slow_queries::ProfilerState;
use super::text;
use super::types::{MonitorConnection, required_connection, start_args, text_arg};
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, EngineStep, Failure, OperationFeature, Outcome, Plan, Step, Undo, need_read,
    refuse, run,
};
use datardo_shared::json::Json;
use serde_json::json;

/// Whether the collections read under `collections` hold `system.profile`.
fn has_profile_collection(answers: &Answers) -> bool {
    list_of(record_of(answers.get("collections")).and_then(|record| record.get("entries")))
        .iter()
        .any(|entry| text_of(record_of(entry).and_then(|record| record.get("name"))) == Some("system.profile"))
}

/// The steps: off, drop, back on; the first and the last left out when it is off, the drop when there is nothing.
#[must_use]
pub fn clear_steps(
    connection: &MonitorConnection,
    database: &str,
    state: &ProfilerState,
    has_collection: bool,
) -> Vec<EngineStep> {
    let drop = mongo_step(
        &connection.id,
        collection_call(CollectionCall {
            database: database.to_owned(),
            collection: "system.profile".to_owned(),
            method: "drop".to_owned(),
            arguments: vec![],
            limit: None,
            time_limit_ms: Some(WRITE_TIME_LIMIT_MS),
        }),
        true,
    );
    let dropping: Vec<EngineStep> = if has_collection { vec![drop] } else { vec![] };
    if state.level == 0.0 {
        return dropping;
    }
    let mut steps = vec![set_profiler_step(connection, database, 0.0, None)];
    steps.extend(dropping);
    steps.push(set_profiler_step(connection, database, state.level, Some(state.slow_ms)));
    steps
}

/// Feature: monitor.clear-profiler — refused on a read-only connection and through a mongos; otherwise confirmed.
///
/// # Errors
/// When it is started without a connection or a database.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    if connection.read_only {
        return Ok(refuse("monitor.clear-profiler/read-only", text::read_only(&connection.name)));
    }
    if connection.mongos {
        return Ok(refuse("monitor.clear-profiler/unsupported", text::slow::MONGOS));
    }
    let Some(database) = text_arg(&args, "database") else {
        return Err(Failure::new("monitor.clear-profiler is started on a database."));
    };
    if !answers.contains_key("profiler") {
        return Ok(need_read("profiler", "monitor.read-slow-queries", profiler_state_args(&connection, database)));
    }
    let Some(state) = profiler_state_read(answers, "profiler") else {
        return Ok(refuse("monitor.clear-profiler/not-read", text::slow::clear::not_read(database)));
    };
    if !answers.contains_key("collections") {
        return Ok(need_read(
            "collections",
            "tree.list-collections",
            json!({ "connection": connection.id, "database": database }),
        ));
    }
    let steps = clear_steps(&connection, database, &state, has_profile_collection(answers));
    Ok(run(Plan {
        title: text::slow::clear::title(database),
        steps: steps.into_iter().map(Step::Engine).collect(),
        danger: Danger::Confirm {
            text: format!("{}\n{}", text::slow::clear::question(database), text::slow::clear::WARNING),
            button: text::slow::clear::BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::slow::clear::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_profiler(
            &connection,
            &text::slow::clear::done(database),
            json!({ "connection": connection.id, "source": "profiler", "database": database }),
        ),
    }))
}

/// Feature: monitor.clear-profiler.
pub const CLEAR_PROFILER: OperationFeature = OperationFeature { id: "monitor.clear-profiler", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_clear_profiler {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::read_slow_queries::slow_queries_read;
        use crate::monitor::testing::{
            cluster, context_of, context_on, failed, int, local, monitor_state, plan_of, production, started_with,
        };
        use datardo_shared::json::to_json;

        fn context() -> Context {
            context_of("monitor.clear-profiler")
        }

        fn on() -> Json {
            json!({ "connection": local().saved.id, "database": "shop" })
        }

        fn only() -> Json {
            json!({ "connection": local().saved.id, "database": "shop", "source": "profiler", "only": "profiler" })
        }

        fn with_reads(level: i64, slow_ms: i64, collections: &[&str]) -> Answers {
            let mut answers = started_with(on());
            let status = json!({ "was": int(level), "slowms": int(slow_ms), "ok": 1 });
            answers.insert("profiler".to_owned(), to_json(&slow_queries_read(&[status], &only())));
            let entries: Vec<Json> =
                collections.iter().map(|name| json!({ "name": name, "type": "collection" })).collect();
            answers.insert("collections".to_owned(), json!({ "entries": entries }));
            answers
        }

        fn texts(plan: &Plan) -> Vec<&str> {
            plan.steps.iter().map(Step::text).collect()
        }

        #[test]
        fn reads_the_profiler_s_state_then_the_collections_of_the_database() {
            assert_json(
                &plan(&context(), &started_with(on())).unwrap(),
                &json!({ "kind": "read",
                    "need": { "key": "profiler", "read": "monitor.read-slow-queries", "args": only() } }),
            );
            let mut profiler_only = with_reads(1, 100, &[]);
            profiler_only.remove("collections");
            assert_json(
                &plan(&context(), &profiler_only).unwrap(),
                &json!({ "kind": "read", "need": { "key": "collections", "read": "tree.list-collections", "args": on() } }),
            );
        }

        #[test]
        fn turns_the_profiler_off_drops_system_profile_and_sets_it_back_after_a_confirmation() {
            let shown = plan_of(plan(&context(), &with_reads(1, 100, &["orders", "system.profile"])));
            assert_eq!(shown.title, "Clear the profiler of shop");
            assert_eq!(
                texts(&shown),
                vec![
                    "db.getSiblingDB(\"shop\").runCommand({ profile: 0 })",
                    "db.getSiblingDB(\"shop\").system.profile.drop()",
                    "db.getSiblingDB(\"shop\").runCommand({ profile: 1, slowms: 100 })",
                ]
            );
            assert_json(
                &shown.danger,
                &json!({ "kind": "confirm",
                    "text": "Clear the operations recorded by the profiler of shop?\nThe system.profile collection is emptied; the profiler keeps recording with the same settings.",
                    "button": "Clear" }),
            );
            assert_json(&shown.undo, &json!({ "cannot": "The recorded operations are not kept anywhere else." }));
            assert_json(
                &shown.after[0],
                &json!({ "kind": "notify", "level": "success", "text": "Cleared the profiler of shop." }),
            );
        }

        #[test]
        fn only_drops_system_profile_when_the_profiler_is_off() {
            let shown = plan_of(plan(&context(), &with_reads(0, 100, &["system.profile"])));
            assert_eq!(texts(&shown), vec!["db.getSiblingDB(\"shop\").system.profile.drop()"]);
        }

        #[test]
        fn turns_the_profiler_off_and_back_to_level_2_when_there_is_no_system_profile_yet() {
            let shown = plan_of(plan(&context(), &with_reads(2, 100, &["orders"])));
            assert_eq!(
                texts(&shown),
                vec![
                    "db.getSiblingDB(\"shop\").runCommand({ profile: 0 })",
                    "db.getSiblingDB(\"shop\").runCommand({ profile: 2, slowms: 100 })",
                ]
            );
        }

        #[test]
        fn refuses_when_the_profiler_could_not_be_read() {
            let mut answers = started_with(on());
            answers.insert(
                "profiler".to_owned(),
                to_json(&slow_queries_read(&[failed("not authorized", Some(13))], &only())),
            );
            assert_json(
                &plan(&context(), &answers).unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.clear-profiler/not-read",
                    "message": "The profiler of shop could not be read: nothing was cleared." }),
            );
        }

        #[test]
        fn refuses_on_a_read_only_connection_and_through_a_mongos() {
            let read_only = plan(
                &context_on("monitor.clear-profiler", &production(), monitor_state()),
                &started_with(json!({ "connection": production().saved.id, "database": "shop" })),
            );
            assert_json(
                &read_only.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.clear-profiler/read-only",
                    "message": "The connection Production is read-only." }),
            );
            let mongos = plan(
                &context_on("monitor.clear-profiler", &cluster(), monitor_state()),
                &started_with(json!({ "connection": cluster().saved.id, "database": "shop" })),
            );
            assert_match(&mongos.unwrap(), &json!({ "kind": "refuse", "code": "monitor.clear-profiler/unsupported" }));
        }
    }
}
