//! Ported from `src/features/value/read-list.ts`
//! Feature: value.read-list — reads the elements of a list a page at a time with `LRANGE`, from the head, from the
//! tail (shown last element first) or from an index, with `LLEN` in the same pipeline. A list has no filter: `LRANGE`
//! reads by place only, and a page shows what was at its indexes when it was read. The core sends the key tab each
//! page and keeps where the next starts, which **Load more** resumes from (D84).

use super::format::Form;
use super::pages::{no_page, page_step};
use super::read_hash::form_arg;
use super::text::read_text;
use super::types::{
    COMPACT_ITEMS, PAGE_SIZE, Word, engine_read, fields_of, key_of, redis_replies, reply_bytes, reply_items,
    reply_number, text_of, text_word,
};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadStart, ReadStep, Reply, refuse};
use datardo_shared::js::{js_number_text, js_trim, math_max, math_min, parse_int};
use datardo_shared::json::{Bytes, Json, js_number, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};

/// Where the pages of a list start.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ListFrom {
    Head,
    Tail,
    Index,
}

/// What a read of a list is started with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListArgs {
    /// The form.
    pub form: Form,
    /// Where the pages start.
    pub from: ListFrom,
    /// The index typed in **Go to index**, for `from: 'index'`.
    pub index: String,
    /// The page from where the reading starts: 0 for the first.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
}

/// The arguments of a read, from JSON.
#[must_use]
pub fn list_args(args: &Json) -> ListArgs {
    let fields = fields_of(Some(args));
    ListArgs {
        form: form_arg(args),
        from: match fields.get("from").and_then(Json::as_str) {
            Some("tail") => ListFrom::Tail,
            Some("index") => ListFrom::Index,
            _ => ListFrom::Head,
        },
        index: text_of(fields.get("index"), "0"),
        page: fields.get("page").and_then(Json::as_f64).unwrap_or(0.0),
    }
}

/// An index typed as a whole number, negative from the tail; none when it is not one.
#[must_use]
pub fn index_of(typed: &str) -> Option<f64> {
    // `/^\s*-?\d+\s*$/u`
    let trimmed = typed.trim_matches(datardo_shared::js::is_js_space);
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())).then(|| parse_int(typed))
}

#[allow(clippy::cast_precision_loss)]
const PAGE: f64 = PAGE_SIZE as f64;

/// The first and last index `LRANGE` is sent, as Redis reads them (negative from the tail).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn list_range(asked: &ListArgs, index: f64) -> (f64, f64) {
    if asked.form == Form::Compact {
        return (0.0, COMPACT_ITEMS as f64 - 1.0);
    }
    if asked.from == ListFrom::Tail {
        let stop = -(asked.page * PAGE) - 1.0;
        return (stop - PAGE + 1.0, stop);
    }
    let start = (if asked.from == ListFrom::Index { index } else { 0.0 }) + asked.page * PAGE;
    if start < 0.0 { (start, math_min(start + PAGE - 1.0, -1.0)) } else { (start, start + PAGE - 1.0) }
}

/// Feature: value.read-list — `LLEN <key>` and `LRANGE <key> <start> <stop>`; an index that is not a whole number is
/// refused.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = list_args(args);
    let index = if asked.from == ListFrom::Index { index_of(&asked.index) } else { Some(0.0) };
    let Some(index) = index else {
        return Ok(ReadStart::Outcome(refuse("value.read-list/invalid", read_text::INDEX)));
    };
    let at = key_of(context)?;
    let (start, stop) = list_range(&asked, index);
    let commands = vec![
        vec![text_word("LLEN"), Word::Bytes(at.key.clone())],
        vec![
            text_word("LRANGE"),
            Word::Bytes(at.key.clone()),
            Word::Text(js_number_text(start)),
            Word::Text(js_number_text(stop)),
        ],
    ];
    Ok(ReadStart::Request(engine_read(&at, &commands)))
}

/// An element of a list with its index from the head, from 0.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListElement {
    /// Its index.
    #[serde(serialize_with = "serialize_js_number")]
    pub index: f64,
    /// The element.
    pub element: Bytes,
}

/// A page of a list: the length read with it, its elements in the order shown, and whether more can be loaded.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListPage {
    /// The length read with it.
    #[serde(serialize_with = "serialize_js_number")]
    pub count: f64,
    /// Its elements in the order shown.
    pub elements: Vec<ListElement>,
    /// Whether more can be loaded.
    pub more: bool,
    /// For **Go to index** beyond the ends: *No element at index 5000: the list has 1,204.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beyond: Option<String>,
}

/// The elements with their indexes, from the head, counted from the `LLEN` read with them.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn list_page(replies: &[RedisReply], args: &Json) -> ListPage {
    let asked = list_args(args);
    let index = index_of(&asked.index).unwrap_or(0.0);
    let count = reply_number(replies.first()).unwrap_or(0.0);
    let (start, _) = list_range(&asked, index);
    let first = if start < 0.0 { count + start } else { start };
    let read: Vec<ListElement> = reply_items(replies.get(1))
        .iter()
        .enumerate()
        .map(|(place, each)| ListElement {
            index: math_max(first, 0.0) + place as f64,
            element: Bytes(reply_bytes(Some(each)).unwrap_or_default()),
        })
        .collect();
    let last = read.last().map_or(first - 1.0, |element| element.index);
    let more = asked.form == Form::Full && if asked.from == ListFrom::Tail { first > 0.0 } else { last + 1.0 < count };
    let beyond = (asked.from == ListFrom::Index && asked.page == 0.0 && read.is_empty())
        .then(|| read_text::no_element_at(js_trim(&asked.index), count));
    let elements = if asked.from == ListFrom::Tail { read.into_iter().rev().collect() } else { read };
    ListPage { count, elements, more, beyond }
}

/// Feature: value.read-list — the elements with their indexes, from the head, counted from the `LLEN` read with them.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&list_page(&redis_replies(replies), args)))
}

/// Feature: value.read-list — what a call sends and what follows it: the page goes to the window, and the read pauses
/// with the next page's arguments while more follows (**Load more** resumes), or ends.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let Ok(page) = serde_json::from_value::<ListPage>(result.clone()) else {
        return no_page();
    };
    let after = page.more.then(|| ("page", js_number(list_args(args).page + 1.0)));
    page_step(args, page, after)
}

/// Feature: value.read-list, a page at each call in the core (D84).
pub const READ_LIST: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.read-list", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod value_read_list {
        use super::super::*;
        use crate::value::pages::PageDelta;
        use crate::value::pages::testing::resumed;
        use crate::value::testing::{KeyContext, key_context_with, read_commands, read_refusal, recorded_read, utf8};
        use datardo_shared::feature::ReadNext;
        use serde_json::json;

        fn context() -> Context {
            key_context_with("value.read-list", &KeyContext { key: Some(utf8("queue:mail")), ..KeyContext::default() })
        }

        fn commands(args: &Json) -> Vec<String> {
            read_commands(&request(&context(), args).unwrap())
        }

        fn text(bytes: &Bytes) -> String {
            String::from_utf8_lossy(&bytes.0).into_owned()
        }

        fn replies(count: f64, elements: Vec<Vec<u8>>) -> Vec<RedisReply> {
            vec![
                RedisReply::Number(count),
                RedisReply::Array(elements.into_iter().map(|each| RedisReply::Bytes(Bytes(each))).collect()),
            ]
        }

        /// One call of the read: what it sends to the window, and what follows it.
        fn step(args: &Json, replies: &[RedisReply]) -> (PageDelta<ListPage>, ReadStep) {
            let step = next(&context(), &to_json(&list_page(replies, args)), args);
            (serde_json::from_value(step.delta.clone()).unwrap(), step)
        }

        fn recorded(name: &str) -> ListPage {
            let (args, replies) = recorded_read(name);
            list_page(&redis_replies(&replies), &args)
        }

        #[test]
        fn opens_with_llen_and_lrange_0_199_load_more_sends_lrange_200_399() {
            assert_eq!(commands(&json!({})), vec!["LLEN queue:mail", "LRANGE queue:mail 0 199"]);
            let (first, after) = step(&json!({}), &replies(1204.0, vec![utf8("x"); 200]));
            assert!(first.page.more);
            assert_eq!(first.calls, 1);
            let more = resumed(&after);
            assert_eq!(commands(&more), vec!["LLEN queue:mail", "LRANGE queue:mail 200 399"]);
            let (second, _) = step(&more, &replies(1204.0, vec![utf8("y"); 200]));
            assert_eq!(second.page.elements[0].index, 200.0);
            assert_eq!(second.calls, 2);
        }

        #[test]
        fn reads_from_the_tail_with_lrange_200_1_the_last_element_first() {
            let tail = json!({ "from": "tail" });
            assert_eq!(commands(&tail), vec!["LLEN queue:mail", "LRANGE queue:mail -200 -1"]);
            let elements = (0..200).map(|index| utf8(&(1004 + index).to_string())).collect();
            let (page, after) = step(&tail, &replies(1204.0, elements));
            assert_eq!(page.page.elements[0].index, 1203.0);
            assert_eq!(text(&page.page.elements[0].element), "1203");
            assert_eq!(commands(&resumed(&after))[1], "LRANGE queue:mail -400 -201");
        }

        #[test]
        fn goes_to_index_5000_with_lrange_5000_5199_and_1_shows_the_last_element() {
            assert_eq!(
                commands(&json!({ "from": "index", "index": "5000" })),
                vec!["LLEN queue:mail", "LRANGE queue:mail 5000 5199"]
            );
            let (page, _) = step(&json!({ "from": "index", "index": "-1" }), &replies(5.0, vec![utf8("x")]));
            assert_eq!(page.page.elements[0].index, 4.0);
            assert_eq!(
                recorded("list-index").elements.iter().map(|each| each.index).collect::<Vec<_>>(),
                vec![2.0, 3.0, 4.0]
            );
        }

        #[test]
        fn says_there_is_no_element_beyond_the_ends() {
            let (page, after) = step(&json!({ "from": "index", "index": "5000" }), &replies(1204.0, vec![]));
            assert_eq!(page.page.beyond.as_deref(), Some("No element at index 5000: the list has 1,204."));
            assert_eq!(after.next, ReadNext::End);
        }

        #[test]
        fn refuses_abc_in_go_to_index() {
            let read = request(&context(), &json!({ "from": "index", "index": "abc" })).unwrap();
            assert_eq!(
                read_refusal(&read),
                json!({ "code": "value.read-list/invalid", "message": "Enter an index, for example 0, 5000 or -1." })
            );
        }

        #[test]
        fn has_no_load_more_on_a_list_of_150_elements() {
            let (page, after) = step(&json!({}), &replies(150.0, vec![utf8("x"); 150]));
            assert!(!page.page.more);
            assert_eq!(after.next, ReadNext::End);
            let (page, after) = step(&json!({}), &replies(1204.0, vec![utf8("x"); 200]));
            assert!(page.page.more);
            assert!(matches!(after.next, ReadNext::Pause(_)));
        }

        #[test]
        fn shows_two_equal_elements_as_two_rows_each_with_its_index() {
            let page = recorded("list-head");
            let rows: Vec<(f64, String)> =
                page.elements.iter().take(4).map(|each| (each.index, text(&each.element))).collect();
            assert_eq!(
                rows,
                vec![(0.0, "a".to_owned()), (1.0, "b".to_owned()), (2.0, "a".to_owned()), (3.0, "c".to_owned())]
            );
            assert_eq!(page.elements[4].element.0, vec![0x00, 0xff]);
        }

        #[test]
        fn sends_the_page_with_its_calls_and_the_run_of_the_tab_and_the_compact_form_ends() {
            let (_, after) = step(&json!({ "tabRun": 4 }), &replies(1204.0, vec![utf8("a"); 200]));
            let (second, _) = step(&resumed(&after), &replies(1204.0, vec![utf8("b")]));
            assert_eq!(
                to_json(&second),
                json!({
                    "count": 1204,
                    "elements": [{ "index": 200, "element": to_json(&Bytes(utf8("b"))) }],
                    "more": true,
                    "calls": 2,
                    "tabRun": 4,
                })
            );
            let compact = json!({ "form": "compact" });
            assert_eq!(commands(&compact)[1], "LRANGE queue:mail 0 19");
            let (page, end) = step(&compact, &replies(1204.0, vec![utf8("x"); 20]));
            assert!(!page.page.more);
            assert_eq!(end.next, ReadNext::End);
        }
    }
}
