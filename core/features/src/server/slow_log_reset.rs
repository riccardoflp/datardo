//! Ported from `src/features/server/slow-log-reset.ts`
//! Feature: server.slow-log-reset
//!
//! Empties the server's slow log, to see what is slow from now on: one step, `SLOWLOG RESET`, after a confirmation
//! that says how many entries are removed, for every client and every tool. The threshold is not changed. It cannot
//! be undone: the entries are kept nowhere else. Built as Mongoster's **Clear** of the profiler (`src/monitor.ts ›
//! clearProfile`). It is not offered to an AI assistant.

use super::text;
use super::types::{PartRead, connection_target, server_command};
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::EngineRequest;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, EngineStep, Failure, Level, Outcome, Plan, Step, Undo, need_read, refuse,
    run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// The number of entries the read of `SLOWLOG LEN` gave under `length`; `None` until it is read.
fn length_of(answers: &Answers) -> Decided<Option<f64>> {
    let Some(read) = answers.get("length").filter(|read| read.is_object()) else {
        return Ok(None);
    };
    match PartRead::from_json(read.get("length")) {
        Some(PartRead::Unavailable(unavailable)) => Err(Failure::new(unavailable.sentence)),
        Some(PartRead::Read(value)) => Ok(value.as_f64()),
        None => Ok(None),
    }
}

/// Feature: server.slow-log-reset — on the connection of the target: reads `SLOWLOG LEN`, then the plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = context.target.connection().and_then(|id| saved_connection(&context.state.connections, id))
    else {
        return Err(Failure::new("server.slow-log-reset needs a Redis connection."));
    };
    let name = &connection.saved.name;
    if connection.saved.read_only {
        return Ok(refuse("server.slow-log-reset/read-only", crate::runner::text::read_only(name)));
    }
    let id = &connection.saved.id;
    let Some(length) = length_of(answers)? else {
        return Ok(need_read("length", "server.read-slow-log", json!({ "connection": id, "part": "length" })));
    };
    if length == 0.0 {
        return Ok(refuse("server.slow-log-reset/empty", text::reset::empty(name)));
    }
    let request = EngineRequest::Redis(server_command(&["SLOWLOG", "RESET"]));
    let step = EngineStep {
        text: step_text(StepToWrite::Engine(&request), None),
        on_failure: None,
        group: None,
        connection: id.clone(),
        request,
        writes: true,
        fed: None,
    };
    Ok(run(Plan {
        title: text::reset::title(name),
        steps: vec![Step::Engine(step)],
        danger: Danger::Confirm { text: text::reset::removed(length), button: text::reset::BUTTON.to_owned() },
        touches: Some(text::reset::touches(length)),
        undo: Undo::Cannot { cannot: text::reset::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![
            After::Notify {
                level: Level::Success,
                text: text::reset::cleared(name),
                actions: None,
                details: None,
                element: None,
            },
            After::Start {
                feature: FeatureId::from("server.read-slow-log"),
                target: connection_target(id),
                args: Some(json!({ "connection": id, "part": "entries" })),
            },
        ],
    }))
}

/// What a step of the plan is, for the tests.
#[cfg(test)]
fn first_step(plan: &Plan) -> Option<&EngineStep> {
    match plan.steps.first() {
        Some(Step::Engine(step)) => Some(step),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    mod server_slow_log_reset {
        use super::super::*;
        use crate::server::read_slow_log::parse;
        use crate::server::testing::{
            cache_local, cache_production, command_text, context_on, context_on_local, json_of, plan_of, server_state,
        };
        use datardo_shared::engine_request::RedisReply;
        use datardo_shared::feature::{Reply, first_answers};
        use datardo_shared::json::Json;

        fn length(count: f64) -> Answers {
            let mut answers = first_answers(Json::Null);
            let read = parse(&[Reply::Redis(RedisReply::Number(count))], &json!({ "part": "length" })).unwrap();
            answers.insert("length".to_owned(), read);
            answers
        }

        fn planned(answers: &Answers) -> Decided<Outcome> {
            plan(&context_on_local("server.slow-log-reset"), answers)
        }

        #[test]
        fn reads_slowlog_len_first_for_the_number_of_entries_the_confirmation_says() {
            assert_eq!(
                json_of(&planned(&first_answers(Json::Null)).unwrap()),
                json!({ "kind": "read", "need": { "key": "length", "read": "server.read-slow-log",
                        "args": { "connection": cache_local().saved.id, "part": "length" } } })
            );
        }

        #[test]
        fn clear_with_128_entries_shows_its_title_128_entries_the_step_slowlog_reset_and_the_button_clear() {
            let outcome = planned(&length(128.0));
            let shown = plan_of(&outcome);
            assert_eq!(shown.title, "Clear the slow log of Cache local?");
            assert_eq!(shown.touches.as_deref(), Some("128 entries"));
            assert_eq!(
                json_of(&shown.danger),
                json!({ "kind": "confirm",
                        "text": "The 128 entries are removed from the server, for every client and every tool that reads them. The server goes on logging with the same threshold.",
                        "button": "Clear" })
            );
            let step = first_step(shown).unwrap();
            let EngineRequest::Redis(request) = &step.request else { panic!("not a Redis request") };
            assert_eq!(command_text(request), "SLOWLOG RESET");
            assert!(step.writes);
            assert_eq!(step.text, "SLOWLOG RESET");
        }

        #[test]
        fn the_plan_changes_nothing_but_the_slow_log_no_config_set_of_the_threshold() {
            assert_eq!(plan_of(&planned(&length(128.0))).steps.len(), 1);
        }

        #[test]
        fn after_clear_it_notifies_and_reads_the_slow_log_again() {
            let id = cache_local().saved.id;
            assert_eq!(
                json_of(&plan_of(&planned(&length(5.0))).after),
                json!([
                    { "kind": "notify", "level": "success", "text": "Cleared the slow log of Cache local." },
                    { "kind": "start", "feature": "server.read-slow-log",
                      "target": { "kind": "connection", "connection": id },
                      "args": { "connection": id, "part": "entries" } },
                ])
            );
        }

        #[test]
        fn the_confirmation_says_that_it_cannot_be_undone() {
            assert_eq!(
                json_of(&plan_of(&planned(&length(1.0))).undo),
                json!({ "cannot": "The entries are kept nowhere else." })
            );
        }

        #[test]
        fn on_cache_production_nothing_is_sent_and_the_refusal_is_server_slow_log_reset_read_only() {
            let context = context_on("server.slow-log-reset", &cache_production(), server_state());
            assert_eq!(
                json_of(&plan(&context, &first_answers(Json::Null)).unwrap()),
                json!({ "kind": "refuse", "code": "server.slow-log-reset/read-only",
                        "message": "The connection Cache production is read-only." })
            );
        }

        #[test]
        fn with_no_entry_the_refusal_is_server_slow_log_reset_empty_and_no_confirmation_opens() {
            assert_eq!(
                json_of(&planned(&length(0.0)).unwrap()),
                json!({ "kind": "refuse", "code": "server.slow-log-reset/empty",
                        "message": "The slow log of Cache local is already empty." })
            );
        }
    }
}
