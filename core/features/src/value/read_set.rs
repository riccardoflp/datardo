//! Ported from `src/features/value/read-set.ts`
//! Feature: value.read-set — reads the members of a set a page at a time with `SSCAN`, all of them or those that match
//! the filter. The core goes on as for a hash (`value.read-hash`, D84): a run stops at cursor 0, at 200 members found
//! or after 100 calls, and **Load more** starts the next run from where it stopped.

use super::format::Form;
use super::read_hash::{
    ScanPage, carried_of, compact_step, form_arg, fresh_items, result_as, scan_args, scan_command, scan_reply,
    scan_step,
};
use super::types::{engine_read, key_of, redis_replies};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::{Context, ContinuingRead, Decided, ReadFeature, ReadNext, ReadStart, ReadStep, Reply};
use datardo_shared::json::{Bytes, Json, to_json};
use serde::{Deserialize, Serialize};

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

/// A row of a set as a step sends it: the member.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SetRow {
    /// The member.
    pub member: Bytes,
}

fn row_name(row: &SetRow) -> &[u8] {
    &row.member.0
}

/// Feature: value.read-set — what a call sends and what follows it: the members not found before go to the window, and
/// the scan goes on as for a hash. The compact form is one call.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let Some(page) = result_as::<ScanPage<Bytes>>(result) else {
        return ReadStep { delta: Json::Null, next: ReadNext::End };
    };
    if form_arg(args) == Form::Compact {
        let rows = page.items.into_iter().map(|member| SetRow { member }).collect();
        return compact_step(args, &page.cursor, rows);
    }
    let carried = carried_of(args);
    let rows = fresh_items(&carried.seen, &page.items, |member| &member.0)
        .into_iter()
        .map(|member| SetRow { member })
        .collect();
    scan_step(args, carried, &page.cursor, rows, row_name)
}

/// Feature: value.read-set — the scan of a set, call after call in the core (D84).
pub const READ_SET: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "value.read-set", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    mod value_read_set {
        use super::super::*;
        use crate::value::read_hash::scanning::{args_of, delta_of, resumed};
        use crate::value::read_hash::{ScanDelta, ScanEnd};
        use crate::value::testing::{KeyContext, key_context_with, read_commands, recorded_read, utf8};
        use serde_json::json;

        fn context() -> Context {
            key_context_with("value.read-set", &KeyContext { key: Some(utf8("tags")), ..KeyContext::default() })
        }

        fn text(bytes: &Bytes) -> String {
            String::from_utf8_lossy(&bytes.0).into_owned()
        }

        fn page(cursor: &str, members: &[&str]) -> Json {
            to_json(&ScanPage {
                cursor: cursor.to_owned(),
                items: members.iter().map(|each| Bytes::from_text(each)).collect(),
            })
        }

        fn many(from: usize, count: usize) -> Json {
            let members: Vec<String> = (from..from + count).map(|index| format!("m{index}")).collect();
            page("77", &members.iter().map(String::as_str).collect::<Vec<_>>())
        }

        fn delta(step: &ReadStep) -> ScanDelta<SetRow> {
            serde_json::from_value(delta_of(step).clone()).unwrap()
        }

        fn members(step: &ReadStep) -> Vec<String> {
            delta(step).rows.iter().map(|row| text(&row.member)).collect()
        }

        #[test]
        fn scans_tags_with_sscan_tags_0_count_200_and_with_match_red() {
            let context = context();
            assert_eq!(read_commands(&request(&context, &json!({})).unwrap()), vec!["SSCAN tags 0 COUNT 200"]);
            assert_eq!(
                read_commands(&request(&context, &json!({ "filter": "red" })).unwrap()),
                vec!["SSCAN tags 0 MATCH *red* COUNT 200"]
            );
            let (args, replies) = recorded_read("set-scan");
            let parsed = parse(&replies, &args).unwrap();
            let page = set_page(&redis_replies(&replies));
            assert_eq!(page.items.iter().map(text).collect::<Vec<_>>(), vec!["red", "green", "blue"]);
            let step = next(&context, &parsed, &json!({ "form": "full", "tabRun": 2 }));
            assert_eq!(members(&step), vec!["red", "green", "blue"]);
            assert_eq!(delta_of(&step)["tabRun"], 2);
            assert_eq!(step.next, ReadNext::End);
        }

        #[test]
        fn shows_200_members_or_more_after_the_first_run_of_a_big_set_and_load_more_goes_on() {
            let context = context();
            let one = next(&context, &many(0, 120), &json!({ "filter": "m" }));
            let two = next(&context, &many(120, 120), &args_of(&one.next));
            assert_eq!(delta(&two).ended, Some(ScanEnd::Paused));
            assert_eq!(members(&one).len() + members(&two).len(), 240);
            let ReadNext::Pause(kept) = &two.next else { panic!("not paused") };
            let more = resumed(kept, 0);
            assert_eq!(read_commands(&request(&context, &more).unwrap()), vec!["SSCAN tags 77 MATCH *m* COUNT 200"]);
            let three = next(&context, &page("0", &["m3", "late"]), &more);
            assert_eq!(members(&three), vec!["late"]);
            assert_eq!(delta(&three).ended, Some(ScanEnd::Whole));
            assert_eq!(delta(&three).calls, 3);
        }

        #[test]
        fn lists_a_member_returned_by_two_replies_once() {
            let context = context();
            let first = next(&context, &page("5", &["red"]), &json!({}));
            let second = next(&context, &page("0", &["red", "blue"]), &args_of(&first.next));
            assert_eq!(members(&first), vec!["red"]);
            assert_eq!(members(&second), vec!["blue"]);
            assert_eq!(delta(&second).ended, Some(ScanEnd::Whole));
            assert_eq!(second.next, ReadNext::End);
        }

        #[test]
        fn reads_the_first_20_members_in_the_compact_form_in_one_call() {
            let context = context();
            let args = json!({ "form": "compact" });
            assert_eq!(read_commands(&request(&context, &args).unwrap()), vec!["SSCAN tags 0 COUNT 20"]);
            let step = next(&context, &page("9", &["red", "red"]), &args);
            assert_eq!(members(&step), vec!["red", "red"]);
            assert_eq!(step.next, ReadNext::End);
        }
    }
}
