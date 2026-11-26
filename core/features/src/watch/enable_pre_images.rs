//! Ported from `src/features/watch/enable-pre-images.ts`
//! Feature: watch.enable-pre-images
//!
//! Turns on, for the watched collection, the option that makes MongoDB keep the document before each change:
//! `db.getSiblingDB("shop").runCommand({ collMod: "orders", changeStreamPreAndPostImages: { enabled: true } })`, after
//! a confirmation. It is refused on a read-only connection. The stream stays open: it already asks for the document
//! before when there is one. An error of the server is shown as *Pre-images not enabled: `<message>`*
//! ([`pre_images_failed`]).

use super::page::state::context_page;
use super::text::pre_images_text;
use crate::history::oplog_window::error_facts;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, EngineStep, Failure, Outcome, Plan, Step, Undo, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;

/// The collection to record pre-images of: that of the page, or the collection the feature was started on.
struct PreImagesPlace {
    connection: ConnectionId,
    database: String,
    collection: String,
}

fn place_of(context: &Context) -> Option<PreImagesPlace> {
    if let Target::Collection { connection, database, collection } = &context.target {
        return Some(PreImagesPlace {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
        });
    }
    let (_, page) = context_page(context)?;
    let watched = &page.watched;
    Some(PreImagesPlace {
        connection: ConnectionId::from(watched.connection.as_str()),
        database: watched.database.clone()?,
        collection: watched.collection.clone()?,
    })
}

/// The command that turns pre-images on.
#[must_use]
pub fn coll_mod_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![json!({ "collMod": collection, "changeStreamPreAndPostImages": { "enabled": true } })],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// What the page says when the server refused: *Pre-images not enabled: `<the server's message>`*. The error is the
/// JSON of what was thrown: `{ code, message }`.
#[must_use]
pub fn pre_images_failed(error: &Json) -> String {
    pre_images_text::failed(&error_facts(error).text)
}

/// Feature: watch.enable-pre-images — `collMod` after a confirmation; refused on a read-only connection.
///
/// # Errors
/// The feature was started neither on a collection nor on the page of one.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let Some(place) = place_of(context) else {
        return Err(Failure::new("watch.enable-pre-images needs one collection."));
    };
    let saved = saved_connection(&context.state.connections, &place.connection);
    if let Some(saved) = saved.filter(|saved| saved.saved.read_only) {
        return Ok(refuse("watch.enable-pre-images/read-only", pre_images_text::read_only(&saved.saved.name)));
    }
    let request = EngineRequest::Mongodb(coll_mod_request(&place.database, &place.collection));
    let step = EngineStep {
        text: step_text(StepToWrite::Engine(&request), Some(&context.target)),
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
        fed: None,
    };
    Ok(run(Plan {
        title: pre_images_text::title(&format!("{}.{}", place.database, place.collection)),
        steps: vec![Step::Engine(step)],
        danger: Danger::Confirm { text: pre_images_text::LINE.to_owned(), button: pre_images_text::BUTTON.to_owned() },
        touches: None,
        undo: Undo::Cannot { cannot: pre_images_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Refresh { connection: Some(place.connection) }],
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    mod watch_enable_pre_images {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of};
        use crate::history::testing::mongo_state;
        use crate::watch::testing::{on_page, orders, outcome_json, page_of_watched, page_with, typescript_outcome};
        use crate::watch::types::Watched;
        use datardo_shared::json::to_json;

        #[test]
        fn runs_coll_mod_after_a_confirmation_with_the_button_enable() {
            let outcome = plan(&on_page("watch.enable-pre-images", page_with(&json!({}))), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("enable pre-images"));
            let Outcome::Run { plan } = outcome else {
                panic!("Expected a plan.");
            };
            assert_eq!(plan.title, "Record pre-images of shop.orders?");
            assert_eq!(
                to_json(&plan.danger),
                json!({
                    "kind": "confirm",
                    "text": "Enables changeStreamPreAndPostImages on the collection (collMod): from now on, the document before each update, replace and delete is stored, so it can be shown here. It uses storage, and is a change to the collection options.",
                    "button": "Enable",
                })
            );
            assert_eq!(plan.steps.len(), 1);
            assert_match(
                &to_json(&plan.steps[0]),
                &json!({
                    "kind": "engine",
                    "writes": true,
                    "request": {
                        "database": "shop",
                        "method": "runCommand",
                        "arguments": [{ "collMod": "orders", "changeStreamPreAndPostImages": { "enabled": true } }],
                    },
                }),
            );
            assert!(to_json(&plan.undo).get("cannot").is_some());
            let on_orders = Target::Collection {
                connection: ConnectionId::from("c-local"),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let context = context_of("watch.enable-pre-images", mongo_state("replica-set"), on_orders);
            assert_eq!(
                outcome_json(&super::super::plan(&context, &Answers::new()).unwrap()),
                typescript_outcome("enable pre-images collection")
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_and_says_the_server_error() {
            let production = Watched { connection: "c-production".to_owned(), ..orders() };
            let page = page_of_watched(&json!({}), production);
            assert_eq!(
                outcome_json(&plan(&on_page("watch.enable-pre-images", page), &Answers::new()).unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "watch.enable-pre-images/read-only",
                    "message": "The connection Production is read-only: the collection options can't be changed.",
                })
            );
            assert_eq!(
                pre_images_failed(
                    &json!({ "code": 13, "message": "not authorized on shop to execute command { collMod" })
                ),
                "Pre-images not enabled: not authorized on shop to execute command { collMod"
            );
        }
    }
}
