//! Ported from `src/features/key/switch-database.ts`
//! Feature: key.switch-database
//!
//! Shows the keys of another database of the same server: the keys tab of that database, opened or made active. It
//! reads nothing of its own: the databases and their numbers of keys are those the tree last read (`INFO keyspace`,
//! `CONFIG GET databases`), given in `args.databases`. The tab of the other database has a client of its own, which
//! sends `SELECT <n>` once; no command is sent on the tabs that are open.

use super::text;
use super::types::{KeysPlace, args_of, database_name, fields_of, needs, place_of, separator_of};
use crate::nav::types::app_plan;
use crate::tab::open::same_tab;
use datardo_shared::feature::{Answers, AppStep, Context, Decided, OperationFeature, Outcome, ask, refuse, run};
use datardo_shared::js::{is_integer, json_to_number, string_of};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::tabs::TabShows;
use serde::Serialize;
use serde_json::json;

/// How many databases a server has when the tree has not said (Redis's default).
pub const DEFAULT_DATABASES: u32 = 16;

/// A database of the list, as Go to shows it: `db0 · 1,204 keys`, `db3 · empty`.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DatabaseChoice {
    /// Its number.
    pub database: u32,
    /// What the list shows.
    pub label: String,
    /// Whether it is the database the feature was started on.
    pub present: bool,
}

/// How many databases `args.databases.count` says: a positive number, as `Array.from({ length })` reads it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn count_of(databases: &JsonObject) -> u32 {
    match databases.get("count").and_then(Json::as_f64) {
        // `Array.from` cuts the length down to a whole number; a count the list cannot hold is saturated.
        Some(count) if count > 0.0 => count.floor().min(f64::from(u32::MAX)) as u32,
        _ => DEFAULT_DATABASES,
    }
}

/// The databases of the server, from `args.databases`: `{ count, keys: { "0": 1204, "3": 5 } }`.
#[must_use]
pub fn database_list(args: &JsonObject, present: u32) -> Vec<DatabaseChoice> {
    let databases = fields_of(args.get("databases"));
    let keys = fields_of(databases.get("keys"));
    (0..count_of(databases))
        .map(|database| {
            let number = keys.get(&database.to_string()).and_then(Json::as_f64).unwrap_or(0.0);
            DatabaseChoice {
                database,
                label: text::switch_database::choice(&database_name(database), number),
                present: database == present,
            }
        })
        .collect()
}

/// What the keys tab of a database shows: no namespace, so an empty pattern and **All types**.
///
/// # Errors
/// When the setting of the separator is not declared.
pub fn keys_tab_shows(context: &Context, place: &KeysPlace, database: u32) -> Decided<TabShows> {
    Ok(TabShows::Keys {
        connection: place.connection_id().clone(),
        database,
        namespace: None,
        separator: separator_of(context)?,
    })
}

/// The step that opens the keys tab of a database, or makes its open tab active as it is.
///
/// # Errors
/// When the setting of the separator is not declared.
pub fn open_keys_step(context: &Context, place: &KeysPlace, database: u32) -> Decided<AppStep> {
    let shows = keys_tab_shows(context, place, database)?;
    let open = same_tab(&context.state, &shows);
    let (database, connection) = (database_name(database), &place.connection.saved.name);
    Ok(match open {
        None => AppStep {
            text: text::switch_database::step(&database, connection),
            on_failure: None,
            group: None,
            action: "tab.open".to_owned(),
            args: json!({ "shows": to_json(&shows), "background": false }),
        },
        Some(open) => AppStep {
            text: text::switch_database::activate(&database, connection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": open.id }),
        },
    })
}

/// The question of the database, the present one marked **current**.
fn database_question(list: &[DatabaseChoice], present: u32) -> Outcome {
    ask(Question {
        title: text::switch_database::TITLE.to_owned(),
        text: None,
        button: text::switch_database::BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "database".to_owned(),
            label: text::switch_database::ASK.to_owned(),
            choices: list
                .iter()
                .map(|each| Choice {
                    value: each.database.to_string(),
                    label: each.label.clone(),
                    description: each.present.then(|| text::switch_database::CURRENT.to_owned()),
                    color: None,
                    element: None,
                })
                .collect(),
            default: Some(present.to_string()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: key.switch-database — `args.database`, or the database picked in Go to's list, then `open the keys tab of
/// db3 on Cache local`. A database the server does not have is refused (`/out-of-range`).
///
/// # Errors
/// When it was not started on a Redis connection, or the setting of the separator is not declared.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context, answers) else {
        return Err(needs("key.switch-database needs a Redis connection."));
    };
    let args = args_of(answers);
    let list = database_list(args, place.database);
    // `args.database ?? answers.database`: a null argument gives way to the answer.
    let chosen = args.get("database").filter(|chosen| !chosen.is_null()).or_else(|| answers.get("database"));
    let Some(chosen) = chosen else {
        return Ok(database_question(&list, place.database));
    };
    let database = json_to_number(Some(chosen));
    #[allow(clippy::cast_precision_loss)]
    if !is_integer(database) || database < 0.0 || database >= list.len() as f64 {
        let named = if chosen.is_string() || chosen.is_number() { string_of(Some(chosen)) } else { "?".to_owned() };
        #[allow(clippy::cast_precision_loss)]
        return Ok(refuse(
            "key.switch-database/out-of-range",
            text::switch_database::out_of_range(&format!("db{named}"), list.len() as f64),
        ));
    }
    let step = open_keys_step(context, &place, database as u32)?;
    Ok(run(app_plan(text::switch_database::TITLE, vec![datardo_shared::feature::Step::App(step)], Vec::new())))
}

/// key.switch-database.
pub const SWITCH_DATABASE: OperationFeature = OperationFeature { id: "key.switch-database", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::scan::request;
    use crate::key::testing::{answers, cache, connected, key_context, key_context_in, on_database, plan_of, sent};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::{ReadRequest, ReadStart, Step};

    fn databases() -> Json {
        json!({ "count": 16, "keys": { "0": 1204, "3": 7 } })
    }

    fn context() -> Context {
        key_context("key.switch-database", on_database(0))
    }

    mod key_switch_database {
        use super::*;

        #[test]
        fn lists_db0_to_db15_with_db0_1_204_keys_and_db1_empty_and_sends_nothing() {
            let list = database_list(&answers(json!({ "databases": databases() })), 0);
            assert_eq!(list.len(), 16);
            assert_eq!(
                list[..2].iter().map(|each| each.label.as_str()).collect::<Vec<_>>(),
                ["db0 · 1,204 keys", "db1 · empty"]
            );
            assert!(list[0].present);
            let asked = plan(&context(), &answers(json!({ "args": { "databases": databases() } }))).unwrap();
            assert_match(&asked, &json!({ "kind": "ask", "question": { "title": "Switch database" } }));
        }

        #[test]
        fn opens_a_keys_tab_of_db3_whose_scan_is_that_of_database_3() {
            let switched = plan_of(
                &plan(&context(), &answers(json!({ "args": { "databases": databases() }, "database": "3" }))).unwrap(),
            );
            assert_json(
                &switched.steps,
                &json!([{
                    "kind": "app",
                    "action": "tab.open",
                    "args": {
                        "shows": { "kind": "keys", "connection": cache().saved.id, "database": 3, "separator": ":" },
                        "background": false,
                    },
                    "text": "open the keys tab of db3 on Cache local",
                }]),
            );
            let read = request(
                &key_context("key.scan", on_database(3)),
                &json!({ "connection": cache().saved.id, "database": 3, "pattern": "*", "type": "all", "cursor": "0" }),
            )
            .unwrap();
            assert_eq!(sent(&read), ["SCAN 0 COUNT 500", "DBSIZE"]);
            let ReadStart::Request(ReadRequest::Engine { requests, .. }) = &read else {
                panic!("Expected an engine read")
            };
            assert!(
                requests.iter().all(|each| matches!(&each.request, EngineRequest::Redis(redis) if redis.database == 3))
            );
        }

        #[test]
        fn leaves_the_tab_of_db0_on_database_0_no_command_is_sent_to_the_open_tabs() {
            let switched = plan_of(
                &plan(&context(), &answers(json!({ "args": { "databases": databases() }, "database": "3" }))).unwrap(),
            );
            assert!(switched.steps.iter().all(|step| matches!(step, Step::App(_))));
        }

        #[test]
        fn says_this_server_has_no_db16_for_a_database_it_does_not_have() {
            assert_json(
                &plan(&context(), &answers(json!({ "args": { "databases": databases() }, "database": "16" }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.switch-database/out-of-range",
                    "message": "This server has no db16: it has 16 databases, db0 to db15.",
                }),
            );
        }

        #[test]
        fn makes_the_keys_tab_of_db3_active_when_it_is_open() {
            let open = TabShows::Keys {
                connection: cache().saved.id,
                database: 3,
                namespace: None,
                separator: ":".to_owned(),
            };
            let with_tab =
                key_context_in("key.switch-database", on_database(0), connected(&cache(), "7.4.1", vec![open]));
            let switched = plan_of(
                &plan(&with_tab, &answers(json!({ "args": { "databases": databases() }, "database": "3" }))).unwrap(),
            );
            assert_match(&switched.steps, &json!([{ "action": "tab.activate", "args": { "tab": "t1" } }]));
            assert_eq!(switched.steps.len(), 1);
        }
    }
}
