//! Ported from `src/main/compare-reads.ts`
//!
//! The read of a comparison the page starts (`compare.read`, the app action `compare.compare`): the documents of the
//! left side, then of the right side, each through a kept cursor of `db.orders.find(<filter>)` read 1,000 at a time as
//! stored, into the pairing, which runs on a blocking thread of the runtime (the worker thread of the TypeScript).
//! Only the `_id`s and the hashes of the left side are kept, so that 1,000,000 documents a side take memory
//! proportional to their number (QA11). No sort, no projection, no time limit; the progress reaches the work in
//! progress at most every 200 ms; a cancelled read closes its cursor and drops its pairing.

use crate::app_reads::{context, send, send_to_close};
use crate::services::Services;
use datardo_engines::mongodb::document_of_bytes;
use datardo_features::compare::pairing::pairing::{
    Pairing, PairingStep, add_left, add_right, finish_pairing, start_pairing,
};
use datardo_features::compare::read::{FilterOf, filter_of, pairing_input, read_args};
use datardo_features::compare::text;
use datardo_features::compare::types::{BATCH_SIZE, Side, SideRef};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, Progress};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::runner::WorkChange;
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::Mutex;

/// How often the progress reaches the page at most, in milliseconds (`compare.read`, rule 5).
pub const PROGRESS_EVERY_MS: f64 = 200.0;

/// Says the progress, at most every 200 ms.
struct Throttled<'a> {
    services: &'a Services,
    progress: Option<Progress>,
    last: Mutex<f64>,
}

impl Throttled<'_> {
    fn say(&self, detail: String) {
        let now = self.services.now();
        let Some(progress) = &self.progress else { return };
        let mut last = self.last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if now - *last >= PROGRESS_EVERY_MS {
            *last = now;
            progress(WorkChange { detail: Some(detail), ..WorkChange::default() });
        }
    }
}

fn on(side: &SideRef, method: &str, arguments: Vec<Json>) -> ConnectionRequest {
    ConnectionRequest {
        connection: side.connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: side.database.clone(),
            collection: Some(side.collection.clone()),
            method: method.to_owned(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    }
}

/// The bytes of the documents of a `cursorNextBytes`, and whether the cursor has more.
fn batch_of(read: &Json) -> (Vec<Vec<u8>>, bool) {
    let documents = read
        .get("documents")
        .and_then(Json::as_array)
        .map(|documents| {
            documents
                .iter()
                .map(|each| {
                    let base64 = each.pointer("/$binary/base64").and_then(Json::as_str).unwrap_or_default();
                    datardo_shared::js::base64_decode(base64).unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    (documents, read.get("exhausted") == Some(&Json::Bool(false)))
}

/// Takes a batch of a side on a blocking thread: the documents read from their bytes with their BSON types (R5.5),
/// then paired; a document that cannot be read ends the comparison with its message.
async fn add(pairing: Pairing, side: Side, batch: Vec<Vec<u8>>) -> Result<(Pairing, PairingStep), Thrown> {
    let work = move || {
        let mut pairing = pairing;
        let documents: Result<Vec<Json>, Thrown> = batch
            .iter()
            .map(|bytes| document_of_bytes(bytes).map_err(|error| Thrown::message(error.message)))
            .collect();
        let documents = documents?;
        let step = match side {
            Side::Left => add_left(&mut pairing, &documents),
            Side::Right => add_right(&mut pairing, &documents),
        };
        Ok((pairing, step))
    };
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => {
            runtime.spawn_blocking(work).await.unwrap_or_else(|error| Err(Thrown::message(error.to_string())))
        }
        Err(_) => work(),
    }
}

/// What reading a side ended with: the pairing to go on with, or the refusal that ends the read.
enum SideRead {
    Going(Box<Pairing>),
    Refused(PairingStep),
}

/// The batches of a side's cursor, into the pairing.
async fn read_batches(
    services: &Services,
    reading: &Reading<'_>,
    on_side: &SideRef,
    cursor: &Json,
    mut pairing: Pairing,
    side: Side,
) -> Result<SideRead, Thrown> {
    loop {
        if reading.cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let asked =
            on(on_side, "cursorNextBytes", vec![cursor.clone(), json!({ "$numberInt": BATCH_SIZE.to_string() })]);
        let read = send(services, &asked, reading.cancel).await?;
        let (batch, more) = batch_of(&read);
        if batch.is_empty() {
            return Ok(SideRead::Going(Box::new(pairing)));
        }
        if reading.cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let (paired, step) = add(pairing, side, batch).await?;
        pairing = paired;
        match step {
            PairingStep::Refuse { .. } => return Ok(SideRead::Refused(step)),
            PairingStep::Going { progress } => reading.say.say(progress),
        }
        if !more {
            return Ok(SideRead::Going(Box::new(pairing)));
        }
    }
}

struct Reading<'a> {
    filter: Json,
    say: Throttled<'a>,
    cancel: &'a CancellationToken,
}

/// Reads one side into the pairing through a kept cursor, closed however the read ends.
async fn read_side(
    services: &Services,
    reading: &Reading<'_>,
    side: Side,
    on_side: &SideRef,
    pairing: Pairing,
) -> Result<SideRead, Thrown> {
    let open = on(on_side, "openCursor", vec![json!("find"), json!([reading.filter, { "raw": true }]), json!([])]);
    let opened = send(services, &open, reading.cancel).await?;
    let cursor = opened.get("cursor").cloned().unwrap_or(Json::Null);
    let read = read_batches(services, reading, on_side, &cursor, pairing, side).await;
    send_to_close(services, &on(on_side, "closeCursor", vec![cursor])).await;
    let read = read?;
    if reading.cancel.is_cancelled() {
        return Err(Thrown::cancelled());
    }
    Ok(read)
}

/// Compares the two sides: the result of `compare.read` (counts and every difference), or the refusal of the filter or
/// of a side with more than 1,000,000 documents, as data the page shows in its error line.
///
/// # Errors
/// Arguments without the two sides, [`Thrown::Cancelled`], or the error of a side's read.
pub async fn compare_sides(
    services: &Services,
    args: &Json,
    cancel: &CancellationToken,
    progress: Option<Progress>,
) -> Result<Json, Thrown> {
    let context = context(services, "compare.read", Target::App);
    let asked = read_args(args).map_err(|failure| Thrown::message(failure.message))?;
    let filter = match filter_of(&asked.options, context.now) {
        FilterOf::Refused(outcome) => return Ok(to_json(&outcome)),
        FilterOf::Filter(filter) => filter,
    };
    if let Some(progress) = &progress {
        let title = text::title(&asked.left.collection, Some(&asked.right.collection));
        progress(WorkChange { title: Some(title), ..WorkChange::default() });
    }
    let pairing = start_pairing(pairing_input(&context, &asked));
    let reading = Reading { filter, say: Throttled { services, progress, last: Mutex::new(0.0) }, cancel };
    reading.say.say(text::read::reading_left("0"));
    let pairing = match read_side(services, &reading, Side::Left, &asked.left, pairing).await? {
        SideRead::Refused(step) => return Ok(to_json(&step)),
        SideRead::Going(pairing) => *pairing,
    };
    match read_side(services, &reading, Side::Right, &asked.right, pairing).await? {
        SideRead::Refused(step) => Ok(to_json(&step)),
        SideRead::Going(pairing) => Ok(to_json(&finish_pairing(&pairing))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod compare_read {
        use super::*;

        #[test]
        fn reads_the_bytes_of_a_batch_and_whether_the_cursor_has_more() {
            let read = json!({ "documents": [{ "$binary": { "base64": "BQAAAAA=", "subType": "00" } }],
                "exhausted": false });
            assert_eq!(batch_of(&read), (vec![vec![5, 0, 0, 0, 0]], true));
            assert_eq!(batch_of(&json!({ "documents": [], "exhausted": true })), (Vec::new(), false));
            assert_eq!(batch_of(&Json::Null), (Vec::new(), false));
        }
    }
}
