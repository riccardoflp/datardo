//! What the unit tests of the backup area start from (`test/unit/transfer/harness.ts` and the helpers of
//! `test/unit/backup/archive.test.ts`): the saved MongoDB connections Local, Production (read-only) and Staging, a
//! context on a target, the outcome's next question, and the bytes of documents and archives as the TypeScript wrote
//! them, recorded once before that TypeScript was removed (`core/features/tests/fixtures/backup/archive.json`).

#![allow(clippy::panic, clippy::unwrap_used, reason = "what a test does not expect fails it")]

use super::archive_read::{ArchiveSource, Chunks, HeaderField, header_fields, read_archive};
use super::archive_write::{archive_prelude, collection_section, join_bytes};
use super::folder_layout::collection_metadata;
use super::types::{ArchiveCollection, ArchiveItem, CollectionInfo};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Context, Decided, Failure, Outcome, Plan, Platform, StartedBy};
use datardo_shared::ids::FeatureId;
use datardo_shared::js::base64_decode;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use datardo_shared::text_units::js_number_text;
use std::sync::Arc;

/// The fixture of the archives, as the TypeScript wrote it.
pub(crate) fn archive_fixture() -> Json {
    serde_json::from_str(include_str!("../../tests/fixtures/backup/archive.json")).unwrap()
}

/// The bytes of a fixture's base64.
fn bytes_of(value: &Json) -> Vec<u8> {
    base64_decode(value.as_str().unwrap()).unwrap()
}

/// The bytes of the fixture under `key`.
pub(crate) fn fixture_bytes(key: &str) -> Vec<u8> {
    bytes_of(&archive_fixture()[key])
}

/// The byte strings of the fixture under `key`.
pub(crate) fn fixture_list(key: &str) -> Vec<Vec<u8>> {
    archive_fixture()[key].as_array().unwrap().iter().map(bytes_of).collect()
}

/// A collection of the description `listCollections` gives.
pub(crate) fn collection_info(name: &str, type_: &str, options: Option<Json>, uuid: Option<&str>) -> CollectionInfo {
    CollectionInfo {
        name: name.to_owned(),
        type_: type_.to_owned(),
        options: options.map(|options| options.as_object().cloned().unwrap()),
        uuid: uuid.map(str::to_owned),
    }
}

/// A collection of the list of an archive, its metadata as `backup.create` writes it.
pub(crate) fn entry(database: &str, collection: &str, type_: &str) -> ArchiveCollection {
    ArchiveCollection {
        database: database.to_owned(),
        collection: collection.to_owned(),
        type_: type_.to_owned(),
        metadata: collection_metadata(&collection_info(collection, type_, None, None), &[]),
    }
}

/// An archive of `shop.things` (3 documents) then the view `shop.recent`, as `backup.create` writes it.
pub(crate) fn things_archive() -> Vec<u8> {
    let mut pieces =
        vec![archive_prelude("8.2.0", &[entry("shop", "things", "collection"), entry("shop", "recent", "view")])];
    pieces.extend(collection_section("shop", "things", &fixture_list("things")));
    pieces.extend(collection_section::<&[u8]>("shop", "recent", &[]));
    join_bytes(&pieces)
}

/// The bytes given in pieces of `size` bytes, as a file is read.
pub(crate) fn in_pieces(bytes: Vec<u8>, size: usize) -> Chunks<'static> {
    let pieces: Vec<Decided<Vec<u8>>> = bytes.chunks(size).map(|piece| Ok(piece.to_vec())).collect();
    Box::new(pieces.into_iter())
}

/// Gunzips the archives of the fixture gzipped by the TypeScript; any other bytes are not gzip.
fn gunzip(chunks: Chunks<'static>) -> Chunks<'static> {
    let joined: Decided<Vec<Vec<u8>>> = chunks.collect();
    let gunzipped = joined.and_then(|pieces| {
        let bytes = join_bytes(&pieces);
        if bytes == fixture_bytes("thingsArchiveGzip") {
            Ok(fixture_bytes("thingsArchive"))
        } else if bytes == fixture_bytes("thingsBsonGzip") {
            Ok(join_bytes(&fixture_list("things")))
        } else {
            Err(Failure::new("incorrect header check"))
        }
    });
    Box::new(std::iter::once(gunzipped))
}

/// A file of these bytes, read in pieces of `size` bytes (1 MB when `None`).
pub(crate) fn source(bytes: Vec<u8>, name: &str, size: Option<usize>) -> ArchiveSource<'static> {
    ArchiveSource {
        name: name.to_owned(),
        chunks: in_pieces(bytes, size.unwrap_or(1 << 20)),
        gunzip: Box::new(gunzip),
        on_bytes: None,
    }
}

/// Everything an archive gives, or its first failure.
pub(crate) fn items(from: ArchiveSource<'static>) -> Decided<Vec<ArchiveItem>> {
    read_archive(from).collect()
}

/// What each item is: `things:1` for a document, `end things` for the end of a collection.
pub(crate) fn said(items: &[ArchiveItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            ArchiveItem::End { collection, .. } => format!("end {collection}"),
            ArchiveItem::Document { collection, bytes, .. } => {
                let id = match header_fields(&bytes.0).unwrap().get("_id") {
                    Some(HeaderField::Number(number)) => js_number_text(*number),
                    Some(HeaderField::Text(text)) => text.clone(),
                    other => panic!("an _id of the tests: {other:?}"),
                };
                format!("{collection}:{id}")
            }
        })
        .collect()
}

/// A saved MongoDB connection.
fn connection(id: &str, name: &str, read_only: bool) -> ConnectionView {
    crate::task::testing::connection(id, name, |connection| connection.saved.read_only = read_only)
}

/// Local.
pub(crate) fn local() -> ConnectionView {
    connection("c-local", "Local", false)
}

/// Production, read-only.
pub(crate) fn production() -> ConnectionView {
    connection("c-prod", "Production", true)
}

/// Staging.
pub(crate) fn staging() -> ConnectionView {
    connection("c-staging", "Staging", false)
}

/// The app's state with the connections saved, each connected but those in `offline`.
pub(crate) fn state_with(saved: &[ConnectionView], offline: &[&str]) -> AppState {
    let connected: Vec<(&str, &str)> = saved
        .iter()
        .map(|each| each.saved.id.as_str())
        .filter(|id| !offline.contains(id))
        .map(|id| (id, "connected"))
        .collect();
    crate::connection::testing::state_with(saved, &connected, true)
}

/// The app's state with Local, Production and Staging, all connected.
pub(crate) fn default_state() -> AppState {
    state_with(&[local(), production(), staging()], &[])
}

/// A context on a target, at a fixed time, on Windows.
pub(crate) fn context_on(target: Target, feature: &str, state: AppState) -> Context {
    Context {
        feature: FeatureId::from(feature),
        now: 1_793_000_000_000.0,
        platform: Platform::Windows,
        started_by: StartedBy::User,
        place: None,
        target,
        state: Arc::new(state),
        zone: datardo_shared::zone::LocalZone::UTC,
    }
}

/// The outcome's question: its first field's key, or the read's key, the refusal's code, `run`.
pub(crate) fn next(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Ask { question } => question.fields.first().map_or_else(String::new, |field| match field {
            datardo_shared::question::Field::Text(field) => field.key.clone(),
            datardo_shared::question::Field::PickOne(field) => field.key.clone(),
            datardo_shared::question::Field::PickMany(field) => field.key.clone(),
        }),
        Outcome::Read { need } => format!("read:{}", need.key),
        Outcome::Refuse { code, .. } => format!("refuse:{}", code.as_str()),
        Outcome::Run { .. } => "run".to_owned(),
    }
}

/// The plan of an outcome that runs, or a failure that shows what it was.
pub(crate) fn plan_of(outcome: Decided<Outcome>) -> Plan {
    match outcome {
        Ok(Outcome::Run { plan }) => *plan,
        other => panic!("Expected a plan, got {other:?}"),
    }
}
