//! Ported from `src/features/oplog/text.ts`
//! The text of the interface of redis-oplog, word for word from its cards (R10.1).

use datardo_shared::text_units::js_number_text;

/// `Publish the writes of ${database}.${collection} for redis-oplog`
#[must_use]
pub fn publish_title(database: &str, collection: &str) -> String {
    format!("Publish the writes of {database}.{collection} for redis-oplog")
}

/// *An event sent can't be withdrawn: undoing the write publishes the events of the undo.*
pub const CANNOT_UNDO: &str = "An event sent can't be withdrawn: undoing the write publishes the events of the undo.";

/// `The change was saved, but couldn't be published to Redis for redis-oplog (${connection}): ${error}`
#[must_use]
pub fn warning(connection: &str, error: &str) -> String {
    format!("The change was saved, but couldn't be published to Redis for redis-oplog ({connection}): {error}")
}

/// `Redis ${host}:${String(port)} didn't answer in 5 seconds`
#[must_use]
pub fn no_answer(host: &str, port: f64) -> String {
    format!("Redis {host}:{} didn't answer in 5 seconds", js_number_text(port))
}

/// *The linked connection is missing: choose it again in the connection.*
pub const MISSING_LINK: &str = "The linked connection is missing: choose it again in the connection.";
