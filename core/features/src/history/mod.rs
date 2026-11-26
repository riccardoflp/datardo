//! Ported from `src/features/history/index.ts`
//! The history area: the writes to one document found in the oplog, the versions rebuilt from them, and which were
//! Datardo's. The Operations and the Reads of the area, as the runner starts them, are in [`features`]; Derivations and
//! views are not listed. The writes of a document are read one window of the oplog at a time: what drives the windows
//! is in the app (`history.read-writes`, the action [`read_writes::READ_HISTORY_ACTION`]).

pub mod commands;
pub mod copy_version;
pub mod diff;
pub mod document_writes;
pub mod oplog_window;
pub mod own_writes;
pub mod read_writes;
pub mod rebuild;
pub mod show;
pub mod text;
pub mod time;
pub mod types;
pub mod update_changes;
pub mod version_detail;
pub mod versions;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::feature()),
        RunnableFeature::Read(oplog_window::feature()),
        RunnableFeature::Read(read_writes::feature()),
        RunnableFeature::Operation(copy_version::feature()),
    ]
}

/// What the unit tests of the document history build their inputs from, as `test/unit/history/recorded.ts`: the
/// replies recorded from MongoDB 8.2 (`test/fixtures/replies`), the document they are of, and the app's state with a
/// MongoDB connection; and the writes the tests of the page share.
#[cfg(test)]
#[allow(clippy::panic, reason = "what a test does not expect fails it")]
pub(crate) mod testing {
    use super::document_writes::{document_writes, id_key};
    use super::types::DocumentWrite;
    use crate::connection::testing::{from_json, merged, mongo_connection, state_with};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::json::Json;
    use datardo_shared::state::AppState;
    use datardo_shared::state::connections::LiveConnection;
    use serde_json::json;

    /// A reply recorded from the test replica set, as canonical Extended JSON.
    pub(crate) fn recorded(name: &str) -> Json {
        let text = match name {
            "history-read-writes" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-history-read-writes.json")
            }
            "history-oplog-window" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-history-oplog-window.json")
            }
            "sharded-hello" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-sharded-hello.json"),
            "standalone-hello" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-standalone-hello.json"),
            _ => panic!("no recorded reply {name}"),
        };
        serde_json::from_str(text).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    /// The collection the recorded writes are on.
    pub(crate) const RECORDED_COLLECTION: &str = "history-record.orders";

    /// The `_id` of the recorded document.
    pub(crate) fn recorded_id() -> Json {
        json!({ "$oid": "65f1c0de9a7b4e00012f3a2c" })
    }

    /// The oplog entries of the recorded document, newest first, as `history.read-writes` found them.
    pub(crate) fn recorded_entries() -> Vec<Json> {
        match recorded("history-read-writes") {
            Json::Array(entries) => entries,
            other => panic!("not a list of entries: {other}"),
        }
    }

    /// The writes of the recorded document: insert, 3 updates, a replacement, an update in a transaction, a delete.
    pub(crate) fn recorded_writes() -> Vec<DocumentWrite> {
        let key = id_key(&recorded_id());
        recorded_entries().iter().flat_map(|entry| document_writes(entry, RECORDED_COLLECTION, &key)).collect()
    }

    /// Local, which allows writes.
    pub(crate) fn local() -> ConnectionView {
        mongo_connection(&json!({}))
    }

    /// Production, which is read-only.
    pub(crate) fn production() -> ConnectionView {
        mongo_connection(&json!({ "id": "c-production", "name": "Production", "readOnly": true }))
    }

    /// The app's state with Local and Production connected to a MongoDB server of this topology (`standalone`,
    /// `replica-set`, `sharded`), or not connected (`unknown`).
    pub(crate) fn mongo_state(topology: &str) -> AppState {
        let mut state = state_with(&[local(), production()], &[], true);
        if topology == "unknown" {
            return state;
        }
        let kind = if topology == "replica-set" {
            json!({ "kind": topology, "name": "rs0" })
        } else {
            json!({ "kind": topology })
        };
        let live: LiveConnection = from_json(json!({
            "state": "connected",
            "server": { "engine": "mongodb", "version": "8.2.5", "topology": kind, "hosts": [] },
        }));
        state.connections.live.insert(local().saved.id.as_str(), live.clone());
        state.connections.live.insert(production().saved.id.as_str(), live);
        state
    }

    /// A write at `t` 100, its own oplog entry, with the fields given.
    pub(crate) fn write(fields: Json) -> DocumentWrite {
        from_json(merged(json!({ "t": 100, "i": 1, "position": -1 }), &fields))
    }

    /// The writes of a document inserted and updated twice, the last of them in a transaction.
    pub(crate) fn three_writes() -> Vec<DocumentWrite> {
        let int = |value: i64| json!({ "$numberInt": value.to_string() });
        vec![
            write(
                json!({ "t": 10, "wall": 10_000, "op": "i", "o": { "_id": int(7), "status": "new", "note": "gift" } }),
            ),
            write(json!({
                "t": 20,
                "wall": 20_000,
                "op": "u",
                "o": { "$v": int(2), "diff": { "u": { "status": "paid" }, "d": { "note": false } } },
                "o2": { "_id": int(7) },
            })),
            write(json!({
                "t": 30,
                "position": 0,
                "wall": 30_000,
                "op": "u",
                "o": { "$v": int(2), "diff": { "u": { "status": "shipped" } } },
                "o2": { "_id": int(7) },
                "group": "transaction",
                "session": "UUID(\"6a\")",
                "transactionNumber": "NumberLong(4)",
            })),
        ]
    }
}
