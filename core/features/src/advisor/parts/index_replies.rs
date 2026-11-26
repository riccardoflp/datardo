//! Ported from `src/features/advisor/parts/index-replies.ts`
//! The reading of the four replies of one collection for `advisor.read-indexes`: `getIndexes` (sent as
//! `listIndexes`), `$indexStats`, `$collStats` and `estimatedDocumentCount`. When one of the last three failed, the
//! indexes have no uses, no sizes, or the collection no number of documents; only a failure of the first fails the
//! collection, and the caller says so.

use crate::advisor::types::{AdvisorCollection, AdvisorIndex};
use crate::monitor::parts::ejson::{
    JsonRecord, date_of, list_of, number_field, number_of, plain_numbers, record_of, text_field, text_of,
};
use crate::monitor::parts::failure::failure_of;
use crate::monitor::types::index_key_of;
use datardo_shared::json::Json;
use std::collections::HashMap;

/// What `$indexStats` says of one index: its uses, their start, whether it is being built.
struct IndexUsage {
    uses: Option<f64>,
    since: Option<f64>,
    building: bool,
}

/// The usage of each index, from the first document `$indexStats` returns for it.
fn usages_of(reply: &Json) -> HashMap<String, IndexUsage> {
    let mut usages = HashMap::new();
    if failure_of(reply).is_some() {
        return usages;
    }
    for each in list_of(reply) {
        let Some(name) = text_field(each, "name") else {
            continue;
        };
        if usages.contains_key(name) {
            continue;
        }
        let accesses = record_of(record_of(each).and_then(|record| record.get("accesses")));
        let usage = IndexUsage {
            uses: number_of(accesses.and_then(|accesses| accesses.get("ops"))),
            since: date_of(accesses.and_then(|accesses| accesses.get("since"))),
            building: record_of(each).and_then(|record| record.get("building")) == Some(&Json::Bool(true)),
        };
        usages.insert(name.to_owned(), usage);
    }
    usages
}

/// The size of each index, from `storageStats.indexSizes` of the first document of `$collStats`.
fn sizes_of(reply: &Json) -> JsonRecord {
    if failure_of(reply).is_some() {
        return JsonRecord::new();
    }
    let first = list_of(reply).first();
    let stats = record_of(first).and_then(|record| record.get("storageStats"));
    record_of(record_of(stats).and_then(|stats| stats.get("indexSizes"))).cloned().unwrap_or_default()
}

/// One index of `getIndexes`, with its usage and its size.
fn index_of(definition: &Json, usages: &HashMap<String, IndexUsage>, sizes: &JsonRecord) -> AdvisorIndex {
    let fields = record_of(definition);
    let field = |name: &str| fields.and_then(|fields| fields.get(name));
    let is_true = |name: &str| field(name) == Some(&Json::Bool(true));
    let name = text_of(field("name")).unwrap_or_default().to_owned();
    let usage = usages.get(&name);
    AdvisorIndex {
        key: index_key_of(field("key").unwrap_or(&Json::Null)),
        unique: is_true("unique"),
        sparse: is_true("sparse"),
        hidden: is_true("hidden"),
        expire_after_seconds: number_field(definition, "expireAfterSeconds"),
        partial_filter_expression: field("partialFilterExpression").map(plain_numbers),
        collation: text_field(field("collation"), "locale").map(str::to_owned),
        size: number_of(sizes.get(&name)),
        uses: usage.and_then(|usage| usage.uses),
        since: usage.and_then(|usage| usage.since),
        building: usage.is_some_and(|usage| usage.building),
        name,
    }
}

/// A collection from its four replies; the reply of `getIndexes` has not failed.
#[must_use]
pub fn read_indexes_of(database: &str, collection: &str, replies: &[Json]) -> AdvisorCollection {
    let reply = |at: usize| replies.get(at).unwrap_or(&Json::Null);
    let usages = usages_of(reply(1));
    let sizes = sizes_of(reply(2));
    let count = reply(3);
    let documents = if failure_of(count).is_none() { number_of(count) } else { None };
    AdvisorCollection {
        database: database.to_owned(),
        collection: collection.to_owned(),
        indexes: list_of(reply(0)).iter().map(|each| index_of(each, &usages, &sizes)).collect(),
        documents,
    }
}
