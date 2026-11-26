//! Ported from `src/features/compare/writes/steps.ts`
//! What the two writes of the compare area share: how they are started, the guard of the side they write, their steps
//! on that side (`bulkWrite` of `replaceOne` with `upsert`, `deleteMany` by `_id`, 500 documents a step), what the undo
//! history keeps, and what follows from the replies of the steps.

use crate::compare::text;
use crate::compare::types::{
    IDS_PER_QUERY, ReadOnlyWhy, Side, SideInfo, SideRef, id_key, id_of_document, other_side, read_side, side_info,
    side_target, side_text,
};
use crate::document::types::{DocumentPlace, KeptDocuments};
use crate::document::write::steps::MANY_WRITE_TIME_LIMIT_MS;
use crate::document::write::values::reply_count;
use crate::runner::step_text::{StepToWrite, step_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{After, Answers, Context, Decided, EngineStep, Failure, Level, Outcome, Step, refuse};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::saved_connection;
use serde_json::json;
use std::collections::HashMap;

/// How a write of the comparison page is started: the two sides, the side written, and whether a comparison runs.
#[derive(Clone, PartialEq, Debug)]
pub struct WriteStart {
    /// The left side.
    pub left: SideRef,
    /// The right side.
    pub right: SideRef,
    /// The side made like the other.
    pub to: Side,
    /// Whether a comparison runs.
    pub comparing: bool,
    /// The arguments the write was started with.
    pub args: JsonObject,
}

/// The two sides as the connections are now: the one written and the one it is made like.
#[derive(Clone, PartialEq, Debug)]
pub struct WriteSides {
    /// The side written.
    pub target: SideInfo,
    /// The side it is made like.
    pub source: SideInfo,
}

/// The start of a write.
///
/// # Errors
/// A start without its sides, or without the side to write, is a fault of the caller.
pub fn write_start(context: &Context, answers: &Answers) -> Decided<WriteStart> {
    let fields = answers.get("args").and_then(Json::as_object).cloned().unwrap_or_default();
    let side = |key: &str| fields.get(key).and_then(read_side);
    let to = match fields.get("to").and_then(Json::as_str) {
        Some("left") => Some(Side::Left),
        Some("right") => Some(Side::Right),
        _ => None,
    };
    let (Some(left), Some(right), Some(to)) = (side("left"), side("right"), to) else {
        return Err(Failure::new(format!("{} is started with the two sides and the side to write.", context.feature)));
    };
    let comparing = fields.get("comparing") == Some(&Json::Bool(true));
    Ok(WriteStart { left, right, to, comparing, args: fields })
}

/// The sides of a write, by what it was started with.
#[must_use]
pub fn write_sides(context: &Context, start: &WriteStart) -> WriteSides {
    let of = |side: Side| match side {
        Side::Left => &start.left,
        Side::Right => &start.right,
    };
    WriteSides { target: side_info(context, of(start.to)), source: side_info(context, of(other_side(start.to))) }
}

/// The refusal of a write to a side whose connection is read-only or that is a view, with the codes of its card.
#[must_use]
pub fn refused_target(target: &SideInfo, read_only_code: &str, view_code: &str) -> Option<Outcome> {
    match target.read_only_why {
        Some(ReadOnlyWhy::ReadOnly) => Some(refuse(read_only_code, text::refusals::read_only(&target.connection_name))),
        Some(ReadOnlyWhy::View) => Some(refuse(view_code, text::refusals::view(&target.side.collection))),
        None => None,
    }
}

/// The side written, as the rules of the undo history name a collection (`undo.note`).
#[must_use]
pub fn target_place(context: &Context, target: &SideInfo) -> DocumentPlace {
    let saved = saved_connection(&context.state.connections, &target.side.connection);
    DocumentPlace {
        connection: target.side.connection.clone(),
        database: target.side.database.clone(),
        collection: target.side.collection.clone(),
        view: target.side.view,
        tab: None,
        connection_name: target.connection_name.clone(),
        saved: saved.is_some(),
        read_only: target.read_only_why == Some(ReadOnlyWhy::ReadOnly),
        keeps_undo: saved.is_none_or(|saved| saved.saved.keeps_undo),
    }
}

/// What the undo history keeps: the documents of the side written with these `_id`s, as they are before the steps.
#[must_use]
pub fn kept_of(target: &SideRef, ids: &[Json]) -> KeptDocuments {
    #[allow(clippy::cast_precision_loss)]
    let count = ids.len() as f64;
    KeptDocuments::Ids {
        connection: target.connection.clone(),
        database: target.database.clone(),
        collection: target.collection.clone(),
        ids: ids.to_vec(),
        count,
    }
}

fn step(target: &SideRef, method: &str, args: Vec<Json>) -> Step {
    let request = EngineRequest::Mongodb(MongoRequest {
        database: target.database.clone(),
        collection: Some(target.collection.clone()),
        method: method.to_owned(),
        arguments: args,
        limit: None,
        time_limit_ms: Some(MANY_WRITE_TIME_LIMIT_MS),
        session: None,
    });
    let text = step_text(StepToWrite::Engine(&request), Some(&side_target(target)));
    Step::Engine(EngineStep {
        text,
        on_failure: None,
        group: None,
        connection: target.connection.clone(),
        request,
        writes: true,
        fed: None,
    })
}

/// The steps that write the documents whole on the side, 500 `replaceOne`s with `upsert` a `bulkWrite`.
#[must_use]
pub fn copy_steps(target: &SideRef, documents: &[Json]) -> Vec<Step> {
    documents
        .chunks(IDS_PER_QUERY)
        .map(|group| {
            let operations: Vec<Json> = group
                .iter()
                .map(|document| {
                    json!({
                        "replaceOne": { "filter": { "_id": id_of_document(document) }, "replacement": document, "upsert": true },
                    })
                })
                .collect();
            step(target, "bulkWrite", vec![Json::Array(operations), json!({ "ordered": false })])
        })
        .collect()
}

/// The steps that delete documents of the side by `_id`, 500 a `deleteMany`.
#[must_use]
pub fn delete_steps(target: &SideRef, ids: &[Json]) -> Vec<Step> {
    ids.chunks(IDS_PER_QUERY)
        .map(|group| step(target, "deleteMany", vec![json!({ "_id": { "$in": group } })]))
        .collect()
}

/// The documents a read gave, in the order of `ids`; those no longer there are left out.
#[must_use]
pub fn documents_in_order(read: Option<&Json>, ids: &[Json]) -> Vec<Json> {
    let mut found: HashMap<String, &Json> = HashMap::new();
    for document in read.and_then(Json::as_array).into_iter().flatten() {
        found.insert(id_key(&id_of_document(document)), document);
    }
    ids.iter().filter_map(|id| found.get(&id_key(id)).map(|document| (*document).clone())).collect()
}

/// What follows a write: the open tabs of the side written read again, and the tree is refreshed.
#[must_use]
pub fn refresh_after(target: &SideRef) -> After {
    After::Refresh { connection: Some(target.connection.clone()) }
}

/// What a write says once its steps have run, from what it plans (the runner does not give a plan the replies of its
/// steps, Q58): *Wrote 5 documents, deleted 4 in Production › shop.orders.*, and the pages read again.
#[must_use]
pub fn planned_after(target: &SideInfo, written: u64, deleted: u64) -> Vec<After> {
    vec![
        After::Notify {
            level: Level::Success,
            text: text::writes::wrote(written, deleted, &side_text(target)),
            actions: None,
            details: None,
            element: None,
        },
        refresh_after(&target.side),
    ]
}

/// What a write says once its steps have run, from their replies: *Wrote 5 documents, deleted 4 in Production ›
/// shop.orders.*, and the pages read again. A document written is one the server inserted or matched.
///
/// # Errors
/// When the write was started without its sides.
pub fn after_replies(context: &Context, answers: &Answers, replies: &[Json]) -> Decided<Vec<After>> {
    let WriteSides { target, .. } = write_sides(context, &write_start(context, answers)?);
    let written: f64 = replies
        .iter()
        .map(|reply| reply_count(Some(reply), "upsertedCount") + reply_count(Some(reply), "matchedCount"))
        .sum();
    let deleted: f64 = replies.iter().map(|reply| reply_count(Some(reply), "deletedCount")).sum();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (written, deleted) = (written as u64, deleted as u64);
    Ok(planned_after(&target, written, deleted))
}
