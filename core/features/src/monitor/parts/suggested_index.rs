//! Ported from `src/features/monitor/parts/suggested-index.ts`
//! The index the Explain section suggests for a filter and a sort (`explain.suggest-index`, the rule of equality,
//! sort, range), with its keys as the Monitor page and the Index advisor write them, and the filter and the sort of a
//! slow operation that an index could serve (`monitor.group-slow-queries`, rule 4). Ported from Mongoster's
//! `src/shared/profile.ts › indexableQuery`.

use super::ejson::record_of;
use crate::explain::suggest_index::suggested_index as explain_suggestion;
use crate::monitor::types::{QueryParts, SuggestedIndex, SuggestedIndexField};
use datardo_shared::json::Json;

/// The keys of the index for a filter and a sort, or `None` when nothing in them can use one.
#[must_use]
pub fn suggested_index(filter: Option<&Json>, sort: Option<&Json>) -> Option<SuggestedIndex> {
    explain_suggestion(filter, sort).map(|keys| {
        keys.into_iter()
            .map(|key| SuggestedIndexField { field: key.field, value: if key.direction < 0 { -1 } else { 1 } })
            .collect()
    })
}

/// The filter and the sort of a query that an index could serve.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct IndexableQuery {
    /// The filter.
    pub filter: Option<Json>,
    /// The sort.
    pub sort: Option<Json>,
}

/// The filter and the sort of a query that an index could serve: for an `aggregate`, a leading `$match` and a `$sort`
/// right after it, or a leading `$sort` alone; any other pipeline has none.
#[must_use]
pub fn indexable_query(kind: &str, query: &QueryParts) -> IndexableQuery {
    if kind != "aggregate" {
        return IndexableQuery { filter: query.filter.clone(), sort: query.sort.clone() };
    }
    let pipeline = query.pipeline.as_deref().unwrap_or_default();
    let first_stage = record_of(pipeline.first());
    if let Some(matched) = first_stage.and_then(|stage| stage.get("$match")) {
        let next = record_of(pipeline.get(1));
        return IndexableQuery {
            filter: Some(matched.clone()),
            sort: next.and_then(|stage| stage.get("$sort")).cloned(),
        };
    }
    IndexableQuery { filter: None, sort: first_stage.and_then(|stage| stage.get("$sort")).cloned() }
}
