//! Ported from `src/features/table/page-window.ts`
//! Feature: table.page-window. Works out the `skip` and the `limit` a page sends, and the total the paging shows, from
//! the page, the page size and the **Skip** and **Limit** of the query bar.

use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};

/// What a page is worked out from.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageAsked {
    /// The page, from 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
    /// The page size.
    #[serde(serialize_with = "serialize_js_number")]
    pub page_size: f64,
    /// **Skip** of the bar, 0 when empty.
    #[serde(serialize_with = "serialize_js_number")]
    pub skip: f64,
    /// **Limit** of the bar, absent when empty.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub limit: Option<f64>,
    /// The count of the filter, absent while unknown or when it could not be counted.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub count: Option<f64>,
    /// How many documents the page received, once it has.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub received: Option<f64>,
}

/// What a page sends and what the paging shows of it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageWindow {
    /// The page, moved back within **Limit** when it would start at or past it.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
    /// The `skip` sent.
    #[serde(serialize_with = "serialize_js_number")]
    pub skip: f64,
    /// The `limit` sent, never 0.
    #[serde(serialize_with = "serialize_js_number")]
    pub limit: f64,
    /// The documents of the result after **Skip** and **Limit**; absent while unknown.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub total: Option<f64>,
    /// The last page that has documents, when the total is known.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub last_page: Option<f64>,
    /// The number of the first row shown, 0 with no document.
    #[serde(serialize_with = "serialize_js_number")]
    pub first: f64,
    /// The number of the last row shown, 0 with no document.
    #[serde(serialize_with = "serialize_js_number")]
    pub last: f64,
    /// Whether there is a page before.
    pub before: bool,
    /// Whether there is a page after.
    pub after: bool,
}

fn total_of(asked: &PageAsked) -> Option<f64> {
    let count = asked.count?;
    let left = (count - asked.skip).max(0.0);
    Some(asked.limit.map_or(left, |limit| left.min(limit)))
}

/// Feature: table.page-window — the `skip` and `limit` a page sends (**Skip** + the pages before; the page size, or
/// what is left of **Limit**), the total (the count less **Skip**, within **Limit**), the first and last rows, and
/// whether there is a page before and after.
#[must_use]
pub fn page_window(asked: &PageAsked) -> PageWindow {
    let size = asked.page_size.max(1.0);
    let last_of_limit = asked.limit.map(|limit| (limit / size).ceil().max(1.0));
    let page = last_of_limit.map_or(asked.page, |last| asked.page.min(last)).max(1.0);
    let before = (page - 1.0) * size;
    let limit = asked.limit.map_or(size, |limit| size.min(limit - before).max(1.0));
    let total = total_of(asked);
    let received = asked.received.unwrap_or(0.0);
    let first = if received == 0.0 { 0.0 } else { before + 1.0 };
    let last = if received == 0.0 { 0.0 } else { before + received };
    let limit_reached = asked.limit.is_some_and(|asked_limit| before + received >= asked_limit);
    let after = match total {
        None => received >= limit && received >= size && !limit_reached,
        Some(total) => last < total && last > 0.0,
    };
    PageWindow {
        page,
        skip: asked.skip + before,
        limit,
        total,
        last_page: total.map(|total| (total / size).ceil().max(1.0)),
        first,
        last,
        before: page > 1.0,
        after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod table_page_window {
        use super::*;

        const COUNT: f64 = 1204.0;

        fn asked(page: f64, skip: f64, limit: Option<f64>, count: Option<f64>, received: Option<f64>) -> PageAsked {
            PageAsked { page, page_size: 50.0, skip, limit, count, received }
        }

        #[test]
        fn gives_the_numbers_of_each_worked_example() {
            let window = page_window(&asked(1.0, 0.0, None, Some(COUNT), Some(50.0)));
            assert_eq!(
                (window.skip, window.limit, window.total, window.first, window.last),
                (0.0, 50.0, Some(1204.0), 1.0, 50.0)
            );
            let window = page_window(&asked(3.0, 0.0, None, Some(COUNT), Some(50.0)));
            assert_eq!((window.skip, window.limit, window.first, window.last), (100.0, 50.0, 101.0, 150.0));
            let window = page_window(&asked(1.0, 1000.0, None, Some(COUNT), Some(50.0)));
            assert_eq!((window.skip, window.limit, window.total), (1000.0, 50.0, Some(204.0)));
            let window = page_window(&asked(3.0, 0.0, Some(120.0), Some(COUNT), Some(20.0)));
            assert_eq!(
                (window.skip, window.limit, window.total, window.first, window.last, window.after),
                (100.0, 20.0, Some(120.0), 101.0, 120.0, false)
            );
            let window = page_window(&asked(2.0, 10.0, Some(500.0), Some(COUNT), Some(50.0)));
            assert_eq!(
                (window.skip, window.limit, window.total, window.first, window.last),
                (60.0, 50.0, Some(500.0), 51.0, 100.0)
            );
            let window = page_window(&asked(1.0, 2000.0, None, Some(COUNT), Some(0.0)));
            assert_eq!((window.total, window.first, window.last), (Some(0.0), 0.0, 0.0));
        }

        #[test]
        fn decides_the_page_after_from_the_documents_received_when_the_count_is_unknown() {
            assert!(page_window(&asked(1.0, 0.0, None, None, Some(50.0))).after);
            assert!(!page_window(&asked(1.0, 0.0, None, None, Some(37.0))).after);
        }

        #[test]
        fn never_sends_a_limit_of_0() {
            let window = page_window(&asked(4.0, 0.0, Some(120.0), None, None));
            assert_eq!((window.page, window.limit), (3.0, 20.0));
        }
    }
}
