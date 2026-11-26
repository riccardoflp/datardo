//! Ported from `src/features/table/refresh.ts`
//! Feature: table.refresh
//!
//! Reads the page shown again, to see what changed in the database meanwhile: the query as it was last run, not what
//! the bar reads now, and the page shown. The count is read again beside it (`query.count`).

use crate::query::run;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::js::{math_max, math_min};
use datardo_shared::json::Json;

/// Feature: table.refresh
///
/// The `find` of `query.run` with the texts last run (`args.texts` holds them, as `TabMemory.query` keeps them) and
/// the page shown, `args.page`; refused as `query.run` refuses, which a query that ran cannot be.
///
/// # Errors
/// As `query.run`'s request.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    run::request(context, args)
}

/// Feature: table.refresh — the documents of the page read again.
///
/// # Errors
/// As `query.run`'s parse.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    run::parse(replies, args)
}

/// The page to show after a refresh: the one asked for, or the last that has documents when the result now ends
/// before it.
#[must_use]
pub fn page_after_refresh(page: f64, last_page: Option<f64>) -> f64 {
    last_page.map_or(page, |last_page| math_max(1.0, math_min(page, last_page)))
}

/// The feature, as the runner starts it (`table/index.ts` lists it so).
pub const READ: ReadFeature = ReadFeature { id: "table.refresh", request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::run::tests::sent;
    use crate::query::testing::context_of;
    use crate::query::types::{QueryField, empty_texts};
    use datardo_shared::json::to_json;
    use serde_json::json;

    mod table_refresh {
        use super::*;

        #[test]
        fn reads_the_query_as_last_run_on_the_page_shown() {
            let texts = empty_texts().with(QueryField::Filter, "{ status: \"paid\" }");
            let asked = sent(request(
                &context_of("table.refresh"),
                &json!({ "texts": to_json(&texts), "page": 3, "pageSize": 50 }),
            ));
            assert_eq!(asked.method, "find");
            assert_eq!(asked.arguments.len(), 2);
            assert_eq!(asked.arguments[0], json!({ "status": "paid" }));
            assert_eq!(asked.arguments[1]["skip"], json!(100));
        }

        #[test]
        fn shows_the_last_page_that_has_documents_when_the_result_now_ends_before() {
            assert_eq!(page_after_refresh(3.0, Some(2.0)), 2.0);
            assert_eq!(page_after_refresh(3.0, None), 3.0);
        }
    }
}
