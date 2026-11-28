//! Ported from `src/features/saved-query/show.ts`
//! Feature: saved-query.show
//!
//! The queries list: the saved and the recent queries of the collection, under the **Queries** button of the query bar
//! and of the pipeline editor, to run one again, save, rename, move or delete one. It is drawn from what
//! `saved-query.list` read; the main process reads it again while the list is open when the queries folder changes. The
//! window draws it (`src/features/saved-query/show.ts`); what stays here is the line of a query the other features
//! write.

use super::text;
use super::types::QueryText;
use crate::aggregate::to_text::pipeline_summary;
use datardo_shared::js::{is_js_space, js_trim};

/// `source.replace(/\s+/gu, ' ').trim()`.
fn one_line(source: &str) -> String {
    let mut line = String::new();
    let mut in_space = false;
    for character in source.chars() {
        if is_js_space(character) {
            if !in_space {
                line.push(' ');
            }
            in_space = true;
        } else {
            line.push(character);
            in_space = false;
        }
    }
    js_trim(&line).to_owned()
}

/// The query on one line: for a find, the filter with its line breaks and runs of spaces as one space (`{}` when it
/// is empty), then ` sort ` and the sort, ` project ` and the projection when they are not empty; for a pipeline,
/// `aggregate` and the names of its enabled stages joined by ` → `.
#[must_use]
pub fn query_line(query: &QueryText) -> String {
    match query {
        QueryText::Pipeline(pipeline) => {
            if pipeline.stages.iter().any(|stage| stage.enabled) {
                format!("{} {}", text::show::AGGREGATE, pipeline_summary(&pipeline.stages))
            } else {
                text::show::EMPTY_PIPELINE.to_owned()
            }
        }
        QueryText::Find(find) => {
            let filter = one_line(&find.filter);
            let sort = one_line(&find.sort);
            let projection = one_line(&find.projection);
            let mut line = if filter.is_empty() { "{}".to_owned() } else { filter };
            if !sort.is_empty() {
                line.push_str(&format!(" {} {sort}", text::show::SORT));
            }
            if !projection.is_empty() {
                line.push_str(&format!(" {} {projection}", text::show::PROJECT));
            }
            line
        }
    }
}

#[cfg(test)]
mod tests {
    mod saved_query_show {
        use super::super::*;
        use crate::saved_query::testing::{find, pipeline};
        use serde_json::json;

        #[test]
        fn writes_a_find_on_one_line_with_its_sort_and_its_projection() {
            assert_eq!(
                query_line(&find("{ status: \"paid\" }", "{ createdAt: -1 }", "")),
                "{ status: \"paid\" } sort { createdAt: -1 }"
            );
            assert_eq!(query_line(&find("", "", "{ total: 1 }")), "{} project { total: 1 }");
            assert_eq!(query_line(&find("{\n  a:   1\n}", "", "")), "{ a: 1 }");
        }

        #[test]
        fn writes_a_pipeline_of_match_a_disabled_sort_and_group_as_aggregate_match_group() {
            assert_eq!(
                query_line(&pipeline(&[
                    ("$match", "{}", true),
                    ("$sort", "{ a: 1 }", false),
                    ("$group", "{ _id: 1 }", true)
                ])),
                "aggregate $match → $group"
            );
            assert_eq!(query_line(&pipeline(&[("$match", "{}", false)])), "aggregate empty pipeline");
        }

        #[test]
        fn offers_queries_save_query_and_clear_recent_queries_in_go_to_on_a_collection_tab_only() {
            use crate::connection::testing::from_json;
            use crate::palette::run_command::is_offered;
            use crate::saved_query::testing::app_state;
            use datardo_shared::state::tabs::Tab;
            let tab: Tab = from_json(json!({
                "id": "t1",
                "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                "lastActive": 0,
                "loaded": true,
            }));
            let mut base = app_state();
            base.connections.live = from_json(json!({ "c-local": { "state": "connected" } }));
            base.nav.current = Some("c-local".into());
            let mut with_tab = base.clone();
            with_tab.tabs.active = Some(tab.id.clone());
            with_tab.tabs.tabs = vec![tab];
            for id in ["saved-query.show", "saved-query.save", "saved-query.save:folder", "saved-query.clear-recent"] {
                assert!(is_offered(&with_tab, id), "{id}");
                assert!(!is_offered(&base, id), "{id}");
            }
            assert!(is_offered(&base, "saved-query.choose-folder"));
        }
    }
}
