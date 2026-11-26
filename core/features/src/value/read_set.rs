//! Ported from `src/features/value/read-set.ts`
//! Feature: value.read-set — reads the members of a set a page at a time with `SSCAN`, all of them or those that match
//! the filter. A run stops as for a hash (`value.read-hash`): at cursor 0, at 200 members found or after 100 calls.

use super::read_hash::{ScanPage, scan_args, scan_command, scan_reply};
use super::types::{engine_read, key_of, redis_replies};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadStart, Reply};
use datardo_shared::json::{Bytes, Json, to_json};

/// Feature: value.read-set — one `SSCAN`, from `args.cursor`, with `args.filter` as a pattern.
///
/// # Errors
/// When the feature is not started on a key.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let at = key_of(context)?;
    Ok(ReadStart::Request(engine_read(&at, &[scan_command("SSCAN", &at.key, &scan_args(args))])))
}

/// The next cursor and the members of the reply, as bytes.
#[must_use]
pub fn set_page(replies: &[RedisReply]) -> ScanPage<Bytes> {
    let (cursor, words) = scan_reply(replies.first());
    ScanPage { cursor, items: words.into_iter().map(Bytes).collect() }
}

/// Feature: value.read-set — the next cursor and the members of the reply, as bytes.
///
/// # Errors
/// None: the replies are read as they come.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(to_json(&set_page(&redis_replies(replies))))
}

/// Feature: value.read-set.
pub const READ_SET: ReadFeature = ReadFeature { id: "value.read-set", request, parse, after: None };

#[cfg(test)]
mod tests {
    mod value_read_set {
        use super::super::*;
        use crate::value::read_hash::{ScanEnd, ScanPage, after_scan_page, scan_start};
        use crate::value::testing::{KeyContext, key_context_with, read_commands, recorded_read, utf8};
        use serde_json::json;

        fn text(bytes: &Bytes) -> String {
            String::from_utf8_lossy(&bytes.0).into_owned()
        }

        #[test]
        fn scans_tags_with_sscan_tags_0_count_200_and_with_match_red() {
            let context =
                key_context_with("value.read-set", &KeyContext { key: Some(utf8("tags")), ..KeyContext::default() });
            assert_eq!(read_commands(&request(&context, &json!({})).unwrap()), vec!["SSCAN tags 0 COUNT 200"]);
            assert_eq!(
                read_commands(&request(&context, &json!({ "filter": "red" })).unwrap()),
                vec!["SSCAN tags 0 MATCH *red* COUNT 200"]
            );
            let page = set_page(&redis_replies(&recorded_read("set-scan").1));
            assert_eq!(page.items.iter().map(text).collect::<Vec<_>>(), vec!["red", "green", "blue"]);
        }

        #[test]
        fn lists_a_member_returned_by_two_replies_once() {
            fn name(each: &Bytes) -> &[u8] {
                &each.0
            }
            let first = after_scan_page(
                &scan_start::<Bytes>(),
                &ScanPage { cursor: "5".to_owned(), items: vec![Bytes::from_text("red")] },
                name,
            );
            let second = after_scan_page(
                &first,
                &ScanPage { cursor: "0".to_owned(), items: vec![Bytes::from_text("red"), Bytes::from_text("blue")] },
                name,
            );
            assert_eq!(second.items.iter().map(text).collect::<Vec<_>>(), vec!["red", "blue"]);
            assert_eq!(second.ended, Some(ScanEnd::Whole));
        }
    }
}
