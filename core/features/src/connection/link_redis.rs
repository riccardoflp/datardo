//! Ported from `src/features/connection/link-redis.ts`
//! Feature: connection.link-redis — chooses the saved Redis connection that receives the writes of a MongoDB
//! connection for redis-oplog. Which databases and collections publish, and how, is `oplog.publish`.

use super::add::open_form;
use super::edit::by_folder;
use super::text::{form_view_text, organize_text, plan_text};
use super::types::{
    app_step, arguments_of, connection_by_id, connections_of, nothing_to_do, plan_that_cannot_undo, target_or_current,
};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step, ask};
use datardo_shared::ids::ConnectionId;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use serde_json::json;

/// The value of **Add Redis connection…** in the list.
const ADD_CHOICE: &str = "add";

fn question(connection: &ConnectionView, redis: &[ConnectionView]) -> Outcome {
    let publishes_to = connection.saved.publishes_to.as_ref();
    let mut choices: Vec<Choice> = by_folder(redis)
        .into_iter()
        .map(|each| Choice {
            value: each.saved.id.as_str().to_owned(),
            label: each.saved.name.clone(),
            description: if Some(&each.saved.id) == publishes_to {
                Some(organize_text::CURRENT.to_owned())
            } else {
                each.saved.folder.clone()
            },
            color: None,
            element: None,
        })
        .collect();
    choices.push(Choice {
        value: ADD_CHOICE.to_owned(),
        label: form_view_text::ADD_REDIS_CONNECTION.to_owned(),
        description: None,
        color: None,
        element: None,
    });
    ask(Question {
        title: organize_text::link_title(&connection.saved.name),
        text: None,
        button: organize_text::LINK_BUTTON.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "redis".to_owned(),
            label: organize_text::link_title(&connection.saved.name),
            choices,
            default: publishes_to.map(|id| id.as_str().to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: connection.link-redis — asks the Redis connection, then `link <name> to <Redis connection>`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context).filter(|each| each.saved.engine == EngineName::Mongodb) else {
        return Ok(nothing_to_do("Link a Redis connection", organize_text::CANNOT_UNDO_LINK));
    };
    let redis: Vec<ConnectionView> = connections_of(&context.state)
        .saved
        .iter()
        .filter(|each| each.saved.engine == EngineName::Redis)
        .cloned()
        .collect();
    let Some(picked) =
        answers.get("redis").filter(|value| !value.is_null()).or_else(|| arguments_of(answers).get("to"))
    else {
        return Ok(question(connection, &redis));
    };
    let title = organize_text::link_title(&connection.saved.name);
    if picked.as_str() == Some(ADD_CHOICE) {
        let mut outcome =
            plan_that_cannot_undo(plan_text::ADD_TITLE, Vec::new(), NO_DANGER, organize_text::CANNOT_UNDO_LINK);
        if let Outcome::Run { plan } = &mut outcome {
            plan.after.push(open_form(EngineName::Redis, None));
        }
        return Ok(outcome);
    }
    let to = picked.as_str().and_then(|picked| connection_by_id(context, &ConnectionId::from(picked)));
    let Some(to) = to.filter(|to| {
        to.saved.engine == EngineName::Redis && Some(&to.saved.id) != connection.saved.publishes_to.as_ref()
    }) else {
        return Ok(nothing_to_do(&title, organize_text::CANNOT_UNDO_LINK));
    };
    let step = app_step(
        "connection.link",
        json!({ "connection": connection.saved.id, "to": to.saved.id }),
        organize_text::link(&connection.saved.name, &to.saved.name),
    );
    Ok(plan_that_cannot_undo(title, vec![Step::App(step)], NO_DANGER, organize_text::CANNOT_UNDO_LINK))
}

/// Feature: connection.link-redis.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.link-redis", plan };

#[cfg(test)]
mod connection_link_redis {
    use super::*;
    use crate::connection::testing::{
        answers, assert_json, assert_match, context_of, decided, mongo_connection, on, plan_of, question_of,
        redis_connection, state_of,
    };
    use serde_json::{Value, json};

    fn outcome(saved: &[ConnectionView], connection: &ConnectionView, given: Value) -> Value {
        decided(plan(&context_of("connection.link-redis", state_of(saved), on(connection)), &answers(given)))
    }

    #[test]
    fn offers_only_the_redis_connections_then_add_redis_connection() {
        let local = mongo_connection(&json!({}));
        let asked = outcome(&[local.clone(), redis_connection(&json!({}))], &local, json!({}));
        let labels: Vec<Value> = question_of(&asked)["fields"][0]["choices"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|each| each["label"].clone())
            .collect();
        assert_eq!(labels, [json!("Cache local"), json!("Add Redis connection…")]);
    }

    #[test]
    fn with_none_saved_add_redis_connection_opens_the_redis_form_and_links_nothing() {
        let local = mongo_connection(&json!({}));
        let plan = plan_of(&outcome(std::slice::from_ref(&local), &local, json!({ "redis": "add" })));
        assert_json(&plan["steps"], &json!([]));
        assert_match(&plan["after"][0], &json!({ "kind": "start", "feature": "tab.open" }));
    }

    #[test]
    fn links_to_the_id_of_the_redis_connection_another_one_replaces_the_link() {
        let linked = mongo_connection(&json!({ "publishesTo": "c-cache" }));
        let other = redis_connection(&json!({ "id": "c-other", "name": "Other" }));
        let plan = plan_of(&outcome(
            &[linked.clone(), redis_connection(&json!({})), other],
            &linked,
            json!({ "redis": "c-other" }),
        ));
        assert_match(
            &plan["steps"][0],
            &json!({ "action": "connection.link", "args": { "connection": "c-local", "to": "c-other" } }),
        );
    }

    #[test]
    fn offers_nothing_on_a_redis_connection() {
        let cache = redis_connection(&json!({}));
        assert_json(&plan_of(&outcome(std::slice::from_ref(&cache), &cache, json!({})))["steps"], &json!([]));
    }
}
