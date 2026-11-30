//! Ported from Mongoster 0.11.0's `src/queryRunner.ts › QueryRun.cancel`, `killOperations`
//! Feature: runner.cancel, on the server
//!
//! Every operation a query of a collection tab sends to MongoDB (the find or the pipeline, its count, the explain, the
//! analysis of a schema, the pipeline of a chart, a pipeline that writes) carries a comment of its own,
//! `datardo:<uuid>`. The feature puts the mark [`RUN_COMMENT`] where the comment goes ([`with_run_comment`]); the
//! runner, which alone can make an id, writes the comment of the run in its place as it sends the request
//! ([`commented`]). Cancelling the run then lists the user's own operations that carry that comment
//! ([`current_operations_request`]) and sends `killOp` for each ([`kill_request`]). Listing and killing one's own
//! operations needs no role; an operation that already ended, or is not the user's, is passed over.

use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::json::{Json, JsonObject};
use serde_json::json;

/// The mark a feature puts in place of the comment of its run, which the runner replaces with `datardo:<uuid>`.
pub const RUN_COMMENT: &str = "datardo:run";

/// How long the server may take to list the operations of a cancelled run, and to kill each, in milliseconds.
pub const KILL_TIME_LIMIT_MS: u64 = 5_000;

/// Marks the options of a find, a count or a pipeline, or a command, as carrying the comment of its run.
pub fn with_run_comment(options: &mut JsonObject) {
    options.insert("comment".to_owned(), Json::from(RUN_COMMENT));
}

/// The comment of a run, from the id the runner made for it: `datardo:3f2c…`.
#[must_use]
pub fn run_comment(id: &str) -> String {
    format!("datardo:{id}")
}

/// Whether an object's `comment` is the mark; then it holds `comment` in its place.
fn replace_mark(object: &mut JsonObject, comment: &str) -> bool {
    if object.get("comment").and_then(Json::as_str) != Some(RUN_COMMENT) {
        return false;
    }
    object.insert("comment".to_owned(), Json::from(comment));
    true
}

/// The request with the comment of its run in place of the mark, when it carries one: in the options of `find`,
/// `aggregate`, `countDocuments` and `estimatedDocumentCount` (their last argument), or in a command and in the
/// command it explains (`runCommand`). `None` for a request without the mark, which is sent as it is.
#[must_use]
pub fn commented(request: &MongoRequest, comment: &str) -> Option<MongoRequest> {
    let mut stamped = request.clone();
    let marked = match stamped.method.as_str() {
        "find" | "aggregate" | "countDocuments" | "estimatedDocumentCount" => {
            // The options come after the filter or the pipeline; `estimatedDocumentCount` has only them.
            let at = usize::from(stamped.method != "estimatedDocumentCount");
            stamped
                .arguments
                .get_mut(at)
                .and_then(Json::as_object_mut)
                .is_some_and(|options| replace_mark(options, comment))
        }
        "runCommand" => stamped.arguments.first_mut().and_then(Json::as_object_mut).is_some_and(|command| {
            let top = replace_mark(command, comment);
            let explained = command
                .get_mut("explain")
                .and_then(Json::as_object_mut)
                .is_some_and(|inner| replace_mark(inner, comment));
            top || explained
        }),
        _ => false,
    };
    marked.then_some(stamped)
}

/// Whether a request carries the mark of the comment of its run: one the runner can stop on the server, a step of a
/// plan too (a pipeline that writes, whose output MongoDB puts in place only at its end).
#[must_use]
pub fn carries_run_comment(request: &EngineRequest) -> bool {
    match request {
        EngineRequest::Mongodb(request) => commented(request, RUN_COMMENT).is_some(),
        EngineRequest::Redis(_) => false,
    }
}

/// The request without the mark, as the Log and a confirmation show it.
#[must_use]
pub fn without_run_comment(request: &MongoRequest) -> MongoRequest {
    let mut shown = request.clone();
    let remove = |object: &mut JsonObject| {
        if object.get("comment").and_then(Json::as_str) == Some(RUN_COMMENT) {
            object.remove("comment");
        }
    };
    for each in shown.arguments.iter_mut().filter_map(Json::as_object_mut) {
        remove(each);
        if let Some(explained) = each.get_mut("explain").and_then(Json::as_object_mut) {
            remove(explained);
        }
    }
    shown
}

/// The request that lists the user's own operations that carry a comment: `$currentOp` with `allUsers: false` and
/// `idleCursors: false`, matched by `command.comment`, by the comment of an explained command, or by
/// `cursor.originatingCommand.comment` for the `getMore` of a cursor.
#[must_use]
pub fn current_operations_request(comment: &str) -> MongoRequest {
    let command = json!({
        "aggregate": { "$numberInt": "1" },
        "pipeline": [
            { "$currentOp": { "allUsers": false, "idleCursors": false } },
            { "$match": { "$or": [
                { "command.comment": comment },
                { "command.explain.comment": comment },
                { "cursor.originatingCommand.comment": comment },
            ] } },
            { "$project": { "opid": { "$numberInt": "1" } } },
        ],
        "cursor": {},
    });
    admin_command(command)
}

/// The opids of the operations a reply of [`current_operations_request`] lists, as the server gave them (a number,
/// or the text of a mongos).
#[must_use]
pub fn operations_of(reply: &Json) -> Vec<Json> {
    reply
        .get("cursor")
        .and_then(|cursor| cursor.get("firstBatch"))
        .and_then(Json::as_array)
        .map(|batch| batch.iter().filter_map(|each| each.get("opid")).cloned().collect())
        .unwrap_or_default()
}

/// `db.adminCommand({ killOp: 1, op: <opid> })`.
#[must_use]
pub fn kill_request(opid: &Json) -> MongoRequest {
    admin_command(json!({ "killOp": { "$numberInt": "1" }, "op": opid }))
}

fn admin_command(command: Json) -> MongoRequest {
    MongoRequest {
        database: "admin".to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![command],
        limit: None,
        time_limit_ms: Some(KILL_TIME_LIMIT_MS),
        session: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(options: Json) -> MongoRequest {
        MongoRequest {
            database: "shop".to_owned(),
            collection: Some("orders".to_owned()),
            method: "find".to_owned(),
            arguments: vec![json!({ "comment": RUN_COMMENT }), options],
            limit: Some(50),
            time_limit_ms: None,
            session: None,
        }
    }

    mod runner_cancel {
        use super::*;

        #[test]
        fn writes_the_comment_of_the_run_in_place_of_the_mark_of_a_find_and_leaves_its_filter() {
            let stamped = commented(&find(json!({ "limit": 50, "comment": RUN_COMMENT })), "datardo:abc");
            let arguments = stamped.map(|request| request.arguments);
            assert_eq!(
                arguments,
                Some(vec![json!({ "comment": RUN_COMMENT }), json!({ "limit": 50, "comment": "datardo:abc" })])
            );
        }

        #[test]
        fn leaves_a_request_without_the_mark_as_it_is() {
            assert_eq!(commented(&find(json!({ "limit": 50 })), "datardo:abc"), None);
            assert_eq!(commented(&find(json!({ "comment": "mine" })), "datardo:abc"), None);
        }

        #[test]
        fn writes_the_comment_in_an_explained_command() {
            let explain = admin_command(json!({ "explain": { "find": "orders", "comment": RUN_COMMENT } }));
            let stamped = commented(&explain, &run_comment("abc")).map(|request| request.arguments);
            assert_eq!(stamped, Some(vec![json!({ "explain": { "find": "orders", "comment": "datardo:abc" } })]));
        }

        #[test]
        fn lists_the_users_own_operations_with_the_comment_and_kills_each() {
            let listed = current_operations_request("datardo:abc");
            assert_eq!(listed.database, "admin");
            assert_eq!(
                listed.arguments[0]["pipeline"][0],
                json!({ "$currentOp": { "allUsers": false, "idleCursors": false } })
            );
            assert_eq!(
                listed.arguments[0]["pipeline"][1]["$match"]["$or"][2],
                json!({ "cursor.originatingCommand.comment": "datardo:abc" })
            );
            let reply = json!({ "cursor": { "firstBatch": [{ "opid": { "$numberInt": "4721" } }, { "opid": "sh1:12" }] }, "ok": 1 });
            let opids = operations_of(&reply);
            assert_eq!(opids, vec![json!({ "$numberInt": "4721" }), json!("sh1:12")]);
            assert_eq!(
                kill_request(&opids[1]).arguments,
                vec![json!({ "killOp": { "$numberInt": "1" }, "op": "sh1:12" })]
            );
            assert!(operations_of(&json!({ "ok": 0 })).is_empty());
        }
    }
}
