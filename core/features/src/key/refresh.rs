//! Ported from `src/features/key/refresh.ts`
//! Feature: key.refresh
//!
//! Scans again from the start with the same pattern and type, and forgets what was read of each key: no step on the
//! deployment; the keys tab drops its rows, its cursor and what `key.details` read, keeps its sort, its pattern and its
//! type, clears the selection, and calls `key.scan` from cursor 0 (with `DBSIZE`).

use super::text;
use super::types::{needs, place_of, refresh_after};
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, Outcome, Plan, Undo, run};

/// Feature: key.refresh — a plan with no step, whose `refresh` makes the keys tab scan again from cursor 0.
///
/// # Errors
/// When it was not started on a keys tab, a database or a key of a Redis connection.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers).ok_or_else(|| needs("key.refresh needs a keys tab."))?;
    Ok(run(Plan {
        title: text::refresh::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::undo::NOTHING.to_owned() },
        publishes: false,
        after: vec![refresh_after(&place)],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::key::scan::{ScanRun, ScanState, request};
    use crate::key::select::no_selection;
    use crate::key::show::{KeysPageState, LastScan, PageConnection, scan_args_of, starting_scan, view};
    use crate::key::sort::{KeySort, SortColumn, SortDirection};
    use crate::key::testing::{
        cache, cache_read_only, connected, key_context, key_context_in, on_database, on_database_of, plan_of, sent,
    };
    use crate::key::types::{KnownType, TypeFilter};
    use datardo_shared::ids::TabId;
    use datardo_shared::state::tabs::TabShows;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::collections::BTreeMap;

    /// A keys page of db0 of Cache local, connected, with nothing scanned yet.
    fn page(now: f64) -> KeysPageState {
        let cache = cache();
        KeysPageState {
            connection: PageConnection {
                id: cache.saved.id,
                name: cache.saved.name,
                read_only: false,
                connected: true,
            },
            database: 0,
            namespace: None,
            field: String::new(),
            last: starting_scan(None, TypeFilter::All),
            scan: None,
            previous: None,
            error: None,
            details: BTreeMap::new(),
            sizes_refused: false,
            sort: None,
            selection: no_selection(),
            now,
        }
    }

    mod key_refresh {
        use super::*;

        #[test]
        fn scans_again_dbsize_and_scan_0_with_the_pattern_and_the_type_of_the_last_scan() {
            let keys_tab = TabShows::Keys {
                connection: cache().saved.id,
                database: 0,
                namespace: None,
                separator: ":".to_owned(),
            };
            let context = key_context_in(
                "key.refresh",
                Target::Tab { tab: TabId::from("t1") },
                connected(&cache(), "7.4.1", vec![keys_tab]),
            );
            let refreshed = plan_of(&plan(&context, &Answers::new()).unwrap());
            assert!(refreshed.steps.is_empty());
            assert_json(&refreshed.after, &json!([{ "kind": "refresh", "connection": "c-cache" }]));
            let last =
                LastScan { type_: TypeFilter::Of(KnownType::Hash), ..starting_scan(Some("orders:"), TypeFilter::All) };
            let page = KeysPageState { last, ..page(0.0) };
            let read = request(&key_context("key.scan", on_database(0)), &scan_args_of(&page, "0")).unwrap();
            assert_eq!(sent(&read), ["SCAN 0 MATCH orders:* TYPE hash COUNT 500", "DBSIZE"]);
        }

        #[test]
        fn reads_again_the_size_of_a_row_read_before_what_was_read_is_dropped() {
            let state = KeysPageState {
                sort: Some(KeySort { column: SortColumn::Size, direction: SortDirection::Descending }),
                scan: Some(ScanState {
                    rows: vec![],
                    cursor: "0".to_owned(),
                    total: None,
                    calls: 0,
                    run: ScanRun { calls: 0, found: 0 },
                    ended: None,
                }),
                ..page(0.0)
            };
            let shown = view(&state);
            let size = shown.columns.iter().find(|column| column.column == SortColumn::Size);
            assert_json(
                &size.and_then(|column| column.sorted),
                &json!({ "column": "size", "direction": "descending" }),
            );
        }

        #[test]
        fn is_allowed_on_a_read_only_connection_and_cannot_be_undone() {
            let read_only = cache_read_only();
            let context =
                key_context_in("key.refresh", on_database_of(0, &read_only), connected(&read_only, "7.4.1", vec![]));
            assert_json(
                &plan_of(&plan(&context, &Answers::new()).unwrap()).undo,
                &json!({ "cannot": "Cannot be undone: there is nothing to undo." }),
            );
        }
    }
}
