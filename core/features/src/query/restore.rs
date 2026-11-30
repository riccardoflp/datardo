//! Ported from `src/features/query/restore.ts`
//! Feature: query.restore
//!
//! A collection tab comes back as it was left: its mode, its query as last run with its collation and hint, its page
//! and page size, whether the builder was open and whether **Options** had opened the row of **Collation** and
//! **Hint**. What is kept may be missing or partly unusable; each part then takes its default: what a tab kept before
//! the collation and the hint existed reads as with both empty and their row closed.

use super::types::{
    DEFAULT_PAGE_SIZE, PageSize, QUERY_FIELDS, QueryMode, QueryState, QueryTexts, empty_texts, page_size_of,
};
use crate::table::types::empty_selection;
use datardo_shared::js::{is_integer, json_text};
use datardo_shared::json::{Json, JsonObject, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// What a tab keeps of its query (`TabMemory.query`, as JSON text).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptQuery {
    /// The mode.
    pub mode: QueryMode,
    /// The texts as last run.
    pub texts: QueryTexts,
    /// The page, from 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
    /// The page size.
    pub page_size: PageSize,
    /// Whether the builder was open.
    pub builder_open: bool,
    /// Whether **Options** had opened the row of **Collation** and **Hint**.
    pub options_open: bool,
}

fn fields_of(kept: Option<&Json>) -> JsonObject {
    match kept {
        // Kept text that is not JSON is unusable: every part takes its default, as the card says.
        Some(Json::String(text)) => {
            serde_json::from_str::<Json>(text).map(|parsed| fields_of(Some(&parsed))).unwrap_or_default()
        }
        Some(Json::Object(fields)) => fields.clone(),
        _ => JsonObject::new(),
    }
}

fn texts_of(value: Option<&Json>) -> QueryTexts {
    let fields = fields_of(value);
    QUERY_FIELDS.into_iter().fold(empty_texts(), |texts, field| match fields.get(field.as_str()) {
        Some(Json::String(text)) => texts.with(field, text),
        _ => texts,
    })
}

/// The page of what is kept: a whole number, 1 or more; 1 otherwise.
pub(crate) fn page_of(value: Option<&Json>) -> f64 {
    match value.and_then(Json::as_f64) {
        Some(page) if is_integer(page) && page >= 1.0 => page,
        _ => 1.0,
    }
}

/// Feature: query.restore
///
/// The query a tab restores from what was kept for it (an object, or its JSON text): the mode `find`, empty texts,
/// page 1, page size 50 and the builder closed where a part is missing or unusable; a page size that is not one of
/// the list becomes 50.
#[must_use]
pub fn restored_query(kept: Option<&Json>) -> KeptQuery {
    let fields = fields_of(kept);
    KeptQuery {
        mode: if fields.get("mode").and_then(Json::as_str) == Some("aggregate") {
            QueryMode::Aggregate
        } else {
            QueryMode::Find
        },
        texts: texts_of(fields.get("texts")),
        page: page_of(fields.get("page")),
        page_size: page_size_of(fields.get("pageSize")).unwrap_or(DEFAULT_PAGE_SIZE),
        builder_open: fields.get("builderOpen") == Some(&Json::Bool(true)),
        options_open: fields.get("optionsOpen") == Some(&Json::Bool(true)),
    }
}

/// What a tab keeps of its state: the query as it was last run, never a text typed and not run.
#[must_use]
pub fn kept_query(state: &QueryState) -> KeptQuery {
    KeptQuery {
        mode: state.mode,
        texts: state.ran.clone().unwrap_or_default(),
        page: state.page,
        page_size: state.page_size,
        builder_open: state.builder_open,
        options_open: state.options_open,
    }
}

/// The kept query as the text `TabMemory.query` holds.
#[must_use]
pub fn kept_text(kept: &KeptQuery) -> String {
    json_text(&to_json(kept))
}

/// The state of a restored tab, which runs its query at once.
#[must_use]
pub fn restored_state(kept: &KeptQuery) -> QueryState {
    QueryState {
        mode: kept.mode,
        texts: kept.texts.clone(),
        ran: Some(kept.texts.clone()),
        page: kept.page,
        page_size: kept.page_size,
        builder_open: kept.builder_open,
        options_open: kept.options_open,
        error: None,
        invalid: Vec::new(),
        selection: empty_selection(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::types::{ErrorLine, QueryField, initial_query};
    use crate::table::types::Selection;
    use serde_json::json;

    fn paid_texts() -> QueryTexts {
        empty_texts().with(QueryField::Filter, "{ status: \"paid\" }").with(QueryField::Sort, "{ total: -1 }")
    }

    fn paid() -> QueryState {
        QueryState {
            texts: paid_texts(),
            ran: Some(paid_texts()),
            page: 3.0,
            page_size: 100,
            error: Some(ErrorLine {
                message: "unknown operator: $foo".to_owned(),
                details: Some("unknown operator: $foo".to_owned()),
                run_again: true,
            }),
            invalid: vec![QueryField::Filter],
            selection: Selection { keys: vec!["id:1".to_owned()], anchor: Some("id:1".to_owned()) },
            ..initial_query()
        }
    }

    fn restored_of_text(text: &str) -> KeptQuery {
        restored_query(Some(&Json::String(text.to_owned())))
    }

    fn defaults() -> KeptQuery {
        KeptQuery {
            mode: QueryMode::Find,
            texts: empty_texts(),
            page: 1.0,
            page_size: 50,
            builder_open: false,
            options_open: false,
        }
    }

    mod query_restore {
        use super::*;

        #[test]
        fn restores_the_texts_the_page_and_the_page_size_of_a_tab() {
            let kept = restored_of_text(&kept_text(&kept_query(&paid())));
            assert_eq!(
                kept,
                KeptQuery {
                    mode: QueryMode::Find,
                    texts: paid_texts(),
                    page: 3.0,
                    page_size: 100,
                    builder_open: false,
                    options_open: false,
                }
            );
            assert_eq!(restored_state(&kept).ran, Some(paid_texts()));
        }

        #[test]
        fn keeps_the_filter_last_run_not_a_text_typed_and_never_run() {
            let typed = QueryState { texts: paid().texts.with(QueryField::Filter, "{ status: "), ..paid() };
            assert_eq!(restored_of_text(&kept_text(&kept_query(&typed))).texts.filter, "{ status: \"paid\" }");
        }

        #[test]
        fn opens_a_tab_with_nothing_kept_in_find_with_empty_fields_page_1_and_page_size_50() {
            assert_eq!(restored_query(None), defaults());
            for kept in [json!(null), json!(""), json!("not json"), json!("[]"), json!({})] {
                assert_eq!(restored_query(Some(&kept)), defaults(), "{kept}");
            }
        }

        #[test]
        fn opens_kept_data_with_a_page_size_of_37_with_page_size_50() {
            let kept = restored_query(Some(&json!({ "pageSize": 37, "page": 2 })));
            assert_eq!((kept.page_size, kept.page), (50, 2.0));
        }

        #[test]
        fn gives_each_unusable_part_its_default() {
            let kept = json!({ "mode": "chart", "texts": { "filter": 7, "sort": "{ a: 1 }" }, "page": -2, "builderOpen": "yes" });
            assert_eq!(
                restored_query(Some(&kept)),
                KeptQuery { texts: empty_texts().with(QueryField::Sort, "{ a: 1 }"), ..defaults() }
            );
        }

        #[test]
        fn keeps_whether_the_builder_was_open() {
            let open = QueryState { builder_open: true, ..paid() };
            assert!(restored_of_text(&kept_text(&kept_query(&open))).builder_open);
        }

        #[test]
        fn restores_the_collation_the_hint_and_the_row_of_the_options_of_a_tab() {
            let texts = empty_texts()
                .with(QueryField::Filter, "{ name: \"mario\" }")
                .with(QueryField::Collation, "{ locale: \"it\", strength: 1 }")
                .with(QueryField::Hint, "by_city");
            let state = QueryState { texts: texts.clone(), ran: Some(texts.clone()), options_open: true, ..paid() };
            let kept = restored_of_text(&kept_text(&kept_query(&state)));
            assert_eq!((kept.texts.clone(), kept.options_open), (texts.clone(), true));
            let restored = restored_state(&kept);
            assert_eq!((restored.ran, restored.options_open), (Some(texts), true));
        }

        #[test]
        fn reads_a_tab_kept_without_a_collation_and_a_hint_with_both_empty_and_their_row_closed() {
            let kept = restored_of_text(
                "{\"mode\":\"find\",\"texts\":{\"filter\":\"{ a: 1 }\",\"sort\":\"\",\"project\":\"\",\"skip\":\"\",\"limit\":\"\"},\"page\":1,\"pageSize\":50,\"builderOpen\":false}",
            );
            assert_eq!((kept.texts.collation.as_str(), kept.texts.hint.as_str(), kept.options_open), ("", "", false));
            assert_eq!(kept.texts.filter, "{ a: 1 }");
        }

        #[test]
        fn writes_the_kept_query_as_json_stringify_does() {
            let kept = KeptQuery {
                texts: empty_texts().with(QueryField::Filter, "{ status: \"paid\" }"),
                page: 3.0,
                page_size: 100,
                ..defaults()
            };
            assert_eq!(
                kept_text(&kept),
                r#"{"mode":"find","texts":{"filter":"{ status: \"paid\" }","sort":"","project":"","skip":"","limit":"","collation":"","hint":""},"page":3,"pageSize":100,"builderOpen":false,"optionsOpen":false}"#
            );
        }
    }
}
