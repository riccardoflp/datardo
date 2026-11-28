//! Ported from `src/features/table/refresh.ts`
//! Feature: table.refresh
//!
//! Reads the page shown again, to see what changed in the database meanwhile: the query as it was last run, not what
//! the bar reads now, and the page shown. The count is read again beside it (`query.count`).

use crate::query::run;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadStart, Reply};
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
    run::call_request(context, args)
}

/// Feature: table.refresh — the documents of the page read again.
///
/// # Errors
/// As `query.run`'s parse.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    run::call_parse(replies, args)
}

/// The page to show after a refresh: the one asked for, or the last that has documents when the result now ends
/// before it.
#[must_use]
pub fn page_after_refresh(page: f64, last_page: Option<f64>) -> f64 {
    last_page.map_or(page, |last_page| math_max(1.0, math_min(page, last_page)))
}

/// The feature, as the runner starts it: as `query.run`, call after call, the page, its count and, when the result now
/// ends before the page, the last page that has documents (D84).
pub const READ: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "table.refresh", request, parse, after: None }, next: run::next };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::run::tests::query_run::call;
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
            // Page 3 of 50 is read again with no document: the count says 60, so the core reads page 2 then ends.
            let args = json!({ "texts": to_json(&empty_texts()), "page": 3, "pageSize": 50, "at": 0, "count": true });
            let (_, count) = call(&json!({ "documents": [] }), &args);
            let (_, last) = call(&json!({ "count": 60, "estimated": true }), &count.unwrap());
            let last = last.unwrap();
            assert_eq!(
                (last["step"].clone(), last["page"].clone(), last["count"].clone()),
                (json!("page"), json!(2), json!(false))
            );
            assert_eq!(sent(request(&context_of("table.refresh"), &last)).arguments[1]["skip"], json!(50));
            let (page, after) = call(&json!({ "documents": [{ "_id": 51 }] }), &last);
            assert_eq!((page["page"].clone(), page["call"].clone(), after), (json!(2), json!(3), None));
            // With 120 documents page 3 still has some: nothing more is read.
            assert_eq!(call(&json!({ "count": 120, "estimated": true }), &count_of_page_3()).1, None);
        }

        fn count_of_page_3() -> Json {
            let args = json!({ "texts": to_json(&empty_texts()), "page": 3, "pageSize": 50, "at": 0, "count": true });
            call(&json!({ "documents": [] }), &args).1.unwrap()
        }
    }
}
