//! Ported from `src/features/compare/read.ts`
//! Feature: compare.read
//!
//! Reads the documents of the two collections and pairs them by `_id`: on both sides and equal, on both sides and
//! different, or on one side only. [`request`] sends `db.orders.find(<filter>)` to each side, in batches of 1,000, with
//! no sort, no projection and no time limit; the filter is the page's **Filter** (`{}` when empty), the same for both
//! sides. The read is bounded by the number of documents: one more than 1,000,000 is asked, so that the 1,000,001st
//! stops it with `compare.read/too-many`.
//!
//! A worker runs it as the documents stream in, with the functions of [`super::pairing::pairing`]
//! ([`start_pairing`], [`add_left`], [`add_right`], [`finish_pairing`]), which say its interface; [`parse`] is the
//! same pairing over both replies whole, for a read that is not streamed.
//!
//! Started with `{ left, right, options }`: the two sides `{ connection, database, collection, view }` and the options
//! as the page shows them `{ filter, ignore, ignoreOrder, numbersByValue }`.

use super::pairing::pairing::{PairingInput, PairingStep, add_left, add_right, finish_pairing, start_pairing};
use super::read_details;
use super::types::{
    BATCH_SIZE, ComparisonOptions, MOST_DOCUMENTS, SHOWN_PER_KIND, SideInfo, SideRef, read_options, read_side,
    side_info,
};
use crate::query::mongosh::object_text::object_of_text;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, Failure, Outcome, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep, Reply,
    refuse,
};
use datardo_shared::json::{Json, to_json};
use serde_json::json;

/// What `compare.read` is started with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ReadArgs {
    /// The left side.
    pub left: SideRef,
    /// The right side.
    pub right: SideRef,
    /// The options as the page shows them.
    pub options: ComparisonOptions,
}

/// The arguments, which every caller gives: a start without the two sides is a fault of the caller.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn read_args(args: &Json) -> Decided<ReadArgs> {
    let field = |key: &str| args.as_object().and_then(|fields| fields.get(key)).unwrap_or(&Json::Null);
    match (read_side(field("left")), read_side(field("right"))) {
        (Some(left), Some(right)) => Ok(ReadArgs { left, right, options: read_options(field("options")) }),
        _ => Err(Failure::new("compare.read is started with the two sides of the comparison.")),
    }
}

/// The filter of both sides, or the refusal that says why the text of **Filter** is not one.
#[derive(Clone, PartialEq, Debug)]
pub enum FilterOf {
    /// The filter.
    Filter(Json),
    /// The refusal `compare.read/filter`.
    Refused(Outcome),
}

/// The filter of both sides, or the refusal that says why the text of **Filter** is not one.
#[must_use]
pub fn filter_of(options: &ComparisonOptions, now: f64) -> FilterOf {
    match object_of_text(&options.filter, now) {
        Ok(filter) => FilterOf::Filter(Json::Object(filter)),
        Err(error) => FilterOf::Refused(refuse("compare.read/filter", format!("Filter: {error}"))),
    }
}

fn side_request(side: &SideRef, filter: &Json) -> ConnectionRequest {
    ConnectionRequest {
        connection: side.connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: side.database.clone(),
            collection: Some(side.collection.clone()),
            method: "find".to_owned(),
            arguments: vec![filter.clone(), json!({ "batchSize": BATCH_SIZE })],
            limit: Some(MOST_DOCUMENTS + 1),
            time_limit_ms: None,
            session: None,
        }),
    }
}

/// Feature: compare.read — the `find` of the left side, then of the right side; or the refusal of the filter.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = read_args(args)?;
    Ok(match filter_of(&asked.options, context.now) {
        FilterOf::Refused(outcome) => ReadStart::Outcome(outcome),
        FilterOf::Filter(filter) => ReadStart::Request(ReadRequest::Engine {
            requests: vec![side_request(&asked.left, &filter), side_request(&asked.right, &filter)],
            failed_requests: None,
        }),
    })
}

/// The input of the pairing, with the sides as the connections are now.
#[must_use]
pub fn pairing_input(context: &Context, args: &ReadArgs) -> PairingInput {
    PairingInput {
        options: args.options.clone(),
        left: side_info(context, &args.left),
        right: side_info(context, &args.right),
    }
}

fn documents_of(reply: Option<&Reply>) -> Vec<Json> {
    match reply.map(Reply::to_json) {
        Some(Json::Array(documents)) => documents,
        _ => Vec::new(),
    }
}

/// A side named as the arguments give it: its connection's identifier as its name.
fn named(side: &SideRef) -> SideInfo {
    SideInfo { side: side.clone(), connection_name: side.connection.to_string(), read_only_why: None }
}

/// Feature: compare.read — the pairing of both replies whole: the counts and the differences (different and only on
/// the right in the order of the right side, then only on the left in the order of the left side), or the refusal of
/// a side with more than 1,000,000 documents. The sides are named as the arguments give them.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let asked = read_args(args)?;
    let mut pairing =
        start_pairing(PairingInput { options: asked.options, left: named(&asked.left), right: named(&asked.right) });
    let left = add_left(&mut pairing, &documents_of(replies.first()));
    if let PairingStep::Refuse { .. } = left {
        return Ok(to_json(&left));
    }
    let right = add_right(&mut pairing, &documents_of(replies.get(1)));
    if let PairingStep::Refuse { .. } = right {
        return Ok(to_json(&right));
    }
    Ok(to_json(&finish_pairing(&pairing)))
}

/// The action of the app that streams both sides into the pairing (`src/main/compare-reads.ts`).
pub const COMPARE_ACTION: &str = "compare.compare";

/// Feature: compare.read — as the page starts it: the refusal of the filter, or the app action that reads each side a
/// batch at a time into the pairing of a worker, so that only the `_id`s and the hashes stay in memory (QA11). It
/// answers with what [`parse`] gives: the result, or the refusal of a side with too many documents.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn page_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(match request(context, args)? {
        ReadStart::Request(ReadRequest::Engine { .. }) => {
            ReadStart::Request(ReadRequest::App { action: COMPARE_ACTION.to_owned(), args: args.clone() })
        }
        other => other,
    })
}

/// Feature: compare.read — what the app paired: the result, or the refusal of a side with too many documents.
///
/// # Errors
///
/// Never: the signature is that of every parse.
pub fn page_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// Whether a call of the comparison is the one that reads what differs (`compare.read-details`), after the pairing.
fn is_details(args: &Json) -> bool {
    args.get("mode").and_then(Json::as_str) == Some("details")
}

/// Feature: compare.read — a call of the comparison: the pairing of both sides, then the documents of the differences
/// the list shows (`compare.read-details` with `{ mode: "details" }`).
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn call_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    if is_details(args) { read_details::request(context, args) } else { page_request(context, args) }
}

/// Feature: compare.read — what a call of the comparison gave: the pairing, or the entries of the list.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn call_parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    if is_details(args) { read_details::parse(replies, args) } else { page_parse(replies, args) }
}

/// The first 300 differences of each kind, in their order: those the list shows, which `compare.read-details` reads.
fn shown_differences(differences: &[Json]) -> Vec<Json> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    differences
        .iter()
        .filter(|difference| {
            let kind = difference.get("kind").and_then(Json::as_str).unwrap_or_default().to_owned();
            let count = seen.entry(kind).or_insert(0);
            *count += 1;
            *count <= SHOWN_PER_KIND
        })
        .cloned()
        .collect()
}

/// Feature: compare.read — after the pairing, what differs is read in the core, the same read going on (D84). The
/// window gets the pairing as `{ step: "found", found }`, to say what is read next, then the entries of the list as
/// `{ step: "details", entries }`; a refusal of the pairing ends the read as it came. Each step echoes the
/// `compareRun` of the page, which drops a step of a comparison run before.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    let run = args.get("compareRun").cloned().unwrap_or(Json::Null);
    if is_details(args) {
        return ReadStep {
            delta: json!({ "step": "details", "compareRun": run, "entries": result }),
            next: ReadNext::End,
        };
    }
    if result.get("kind").and_then(Json::as_str) == Some("refuse") || !result.is_object() {
        return ReadStep { delta: result.clone(), next: ReadNext::End };
    }
    let differences = result.get("differences").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    let details = json!({
        "mode": "details",
        "left": args.get("left").cloned().unwrap_or(Json::Null),
        "right": args.get("right").cloned().unwrap_or(Json::Null),
        "options": args.get("options").cloned().unwrap_or(Json::Null),
        "differences": shown_differences(differences),
        "compareRun": run,
    });
    ReadStep {
        delta: json!({ "step": "found", "compareRun": run, "found": result }),
        next: ReadNext::Continue(details),
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: ContinuingRead = ContinuingRead {
    read: ReadFeature { id: "compare.read", request: call_request, parse: call_parse, after: None },
    next,
};

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::compare::equality::tests::{int, long};
    use crate::compare::testing::{context_with, left_side, recorded, right_side};
    use crate::connection::testing::from_json;

    pub(crate) fn defaults() -> Json {
        json!({ "filter": "", "ignore": "", "ignoreOrder": true, "numbersByValue": true })
    }

    pub(crate) fn args_of(options: &Json) -> Json {
        let mut merged = defaults();
        if let (Some(fields), Some(given)) = (merged.as_object_mut(), options.as_object()) {
            for (key, value) in given {
                fields.insert(key.clone(), value.clone());
            }
        }
        json!({ "left": left_side(), "right": right_side(), "options": merged })
    }

    /// `parse` of both sides whole, which must give a result.
    pub(crate) fn compared(left: Json, right: Json, options: &Json) -> Json {
        let result = parse(&[Reply::Mongo(left), Reply::Mongo(right)], &args_of(options)).unwrap();
        assert!(result.get("counts").is_some(), "not a result: {result}");
        result
    }

    fn requests_of(start: ReadStart) -> Vec<ConnectionRequest> {
        match start {
            ReadStart::Request(ReadRequest::Engine { requests, .. }) => requests,
            other => panic!("not an engine read: {other:?}"),
        }
    }

    fn refusal_of(start: ReadStart) -> (String, String) {
        match start {
            ReadStart::Outcome(Outcome::Refuse { code, message }) => (code.to_string(), message),
            other => panic!("not a refusal: {other:?}"),
        }
    }

    fn sides() -> PairingInput {
        let side: SideRef = from_json(left_side());
        let info = SideInfo { side, connection_name: "Local".into(), read_only_why: None };
        PairingInput { options: from_json(defaults()), left: info.clone(), right: info }
    }

    mod compare_read {
        use super::*;

        #[test]
        fn sends_find_with_the_filter_to_both_sides_in_batches_of_1_000_with_no_sort_projection_or_time_limit() {
            let context = context_with("compare.read");
            let requests =
                requests_of(request(&context, &args_of(&json!({ "filter": "{ status: \"active\" }" }))).unwrap());
            let find = json!({
                "engine": "mongodb",
                "database": "shop",
                "collection": "orders",
                "method": "find",
                "arguments": [{ "status": "active" }, { "batchSize": 1000 }],
                "limit": 1_000_001,
            });
            let sent: Vec<Json> =
                requests.iter().map(|each| json!([each.connection, to_json(&each.request)])).collect();
            assert_eq!(Json::Array(sent), json!([["c-local", find], ["c-prod", find]]));
        }

        #[test]
        fn sends_for_an_empty_filter() {
            let context = context_with("compare.read");
            let requests = requests_of(request(&context, &args_of(&json!({}))).unwrap());
            assert_eq!(to_json(&requests[0].request)["arguments"][0], json!({}));
        }

        #[test]
        fn refuses_a_filter_that_is_not_valid_with_the_message_of_query_parse_and_reads_nothing() {
            let context = context_with("compare.read");
            let (code, _) = refusal_of(request(&context, &args_of(&json!({ "filter": "{ status: " }))).unwrap());
            assert_eq!(code, "compare.read/filter");
            let (_, message) = refusal_of(request(&context, &args_of(&json!({ "filter": "[1]" }))).unwrap());
            assert_eq!(message, "Filter: must be an object");
        }

        #[test]
        fn pairs_the_recorded_documents_of_mongodb_8_2_by_id_and_with_their_types() {
            let result = compared(recorded("find-left"), recorded("find-right"), &json!({}));
            assert_eq!(result["counts"], json!({ "identical": 3, "different": 2, "onlyLeft": 2, "onlyRight": 2 }));
            assert_eq!(
                result["differences"],
                json!([
                    { "id": int(1), "kind": "different" },
                    { "id": int(7), "kind": "only-right" },
                    { "id": int(5), "kind": "different" },
                    { "id": long("6"), "kind": "only-right" },
                    { "id": int(4), "kind": "only-left" },
                    { "id": int(6), "kind": "only-left" },
                ])
            );
        }

        #[test]
        fn counts_as_only_left_a_document_active_on_the_left_and_not_on_the_right() {
            let result = compared(
                json!([{ "_id": int(1), "status": "active" }]),
                json!([]),
                &json!({ "filter": "{ status: \"active\" }" }),
            );
            assert_eq!(result["counts"]["onlyLeft"], json!(1));
            assert_eq!(result["filtered"], json!(true));
        }

        #[test]
        fn counts_identical_a_document_that_differs_only_in_a_field_named_in_ignore() {
            let result = compared(
                json!([{ "_id": int(1), "a": int(1), "updatedAt": int(1) }]),
                json!([{ "_id": int(1), "a": int(1), "updatedAt": int(2) }]),
                &json!({ "ignore": "updatedAt" }),
            );
            assert_eq!(result["counts"], json!({ "identical": 1, "different": 0, "onlyLeft": 0, "onlyRight": 0 }));
        }

        #[test]
        fn gives_5_only_right_for_an_empty_left_collection_against_one_of_5_documents() {
            let right: Vec<Json> = (1..=5).map(|each| json!({ "_id": int(each) })).collect();
            let result = compared(json!([]), Json::Array(right), &json!({}));
            assert_eq!(result["counts"], json!({ "identical": 0, "different": 0, "onlyLeft": 0, "onlyRight": 5 }));
        }

        #[test]
        fn finds_nothing_in_two_empty_collections() {
            let result = compared(json!([]), json!([]), &json!({}));
            assert_eq!(result["differences"], json!([]));
            assert_eq!(result["counts"], json!({ "identical": 0, "different": 0, "onlyLeft": 0, "onlyRight": 0 }));
        }

        #[test]
        fn pairs_id_1_and_numberlong_1_never_whatever_compare_numbers_by_value_says() {
            let result =
                compared(json!([{ "_id": int(1) }]), json!([{ "_id": long("1") }]), &json!({ "numbersByValue": true }));
            assert_eq!(result["counts"], json!({ "identical": 0, "different": 0, "onlyLeft": 1, "onlyRight": 1 }));
        }

        #[test]
        fn pairs_ids_that_are_sub_documents_with_their_fields_in_the_same_order_and_types() {
            let result = compared(
                json!([{ "_id": { "a": int(1), "b": int(2) } }, { "_id": { "a": int(3), "b": int(4) } }]),
                json!([{ "_id": { "a": int(1), "b": int(2) } }, { "_id": { "b": int(4), "a": int(3) } }]),
                &json!({}),
            );
            assert_eq!(result["counts"], json!({ "identical": 1, "different": 0, "onlyLeft": 1, "onlyRight": 1 }));
        }

        #[test]
        fn stops_at_the_1_000_001st_document_of_a_side_naming_its_collection() {
            let mut input = sides();
            input.right.side = from_json(right_side());
            input.right.side.collection = "orders_2023".into();
            input.right.connection_name = "Production".into();
            let mut pairing = start_pairing(input);
            let batch: Vec<Json> = (0..1000).map(|index| json!({ "_id": int(index) })).collect();
            for _ in 0..1000 {
                assert!(matches!(add_right(&mut pairing, &batch), PairingStep::Going { .. }));
            }
            assert_eq!(
                to_json(&add_right(&mut pairing, &[json!({ "_id": int(-1) })])),
                json!({
                    "kind": "refuse",
                    "code": "compare.read/too-many",
                    "message": "orders_2023 has more than 1,000,000 documents to compare: narrow them with a filter.",
                })
            );
        }

        #[test]
        fn says_how_the_read_goes_for_runner_progress() {
            let mut pairing = start_pairing(sides());
            assert_eq!(
                to_json(&add_left(&mut pairing, &[json!({ "_id": int(1) }), json!({ "_id": int(2) })])),
                json!({ "kind": "going", "progress": "Reading the left side… 2 documents" })
            );
            assert_eq!(
                to_json(&add_right(&mut pairing, &[json!({ "_id": int(1) })])),
                json!({ "kind": "going", "progress": "Comparing with the right side… 1 of 2+ documents" })
            );
            assert_eq!(
                to_json(&finish_pairing(&pairing).counts),
                json!({ "identical": 1, "different": 0, "onlyLeft": 1, "onlyRight": 0 })
            );
        }

        #[test]
        fn keeps_of_each_left_document_only_its_id_and_the_sha_1_of_its_text() {
            let mut pairing = start_pairing(sides());
            add_left(&mut pairing, &[json!({ "_id": int(1), "big": "x".repeat(10_000) })]);
            let entries = pairing.left_entries();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].0, r#"{"$numberInt":"1"}"#);
            assert!(
                entries[0].1.len() == 40 && entries[0].1.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            );
        }

        // From `test/unit/compare/memory.test.ts`.

        #[test]
        fn reads_through_the_app_action_of_the_main_process_and_refuses_a_filter_that_is_not_valid_without_reading() {
            let context = context_with("compare.read");
            let options = json!({ "filter": "", "ignore": "updatedAt", "ignoreOrder": false, "numbersByValue": true });
            let args = json!({ "left": left_side(), "right": right_side(), "options": options });
            let ReadStart::Request(request) = page_request(&context, &args).unwrap() else { panic!("not a request") };
            assert_eq!(to_json(&request), json!({ "kind": "app", "action": COMPARE_ACTION, "args": args }));
            let mut invalid = args.clone();
            invalid["options"]["filter"] = json!("{ status: ");
            let (code, _) = refusal_of(page_request(&context, &invalid).unwrap());
            assert_eq!(code, "compare.read/filter");
            let result = json!({ "counts": { "identical": 1 }, "differences": [], "filtered": false });
            assert_eq!(page_parse(&[Reply::App(result.clone())], &Json::Null).unwrap(), result);
        }

        #[test]
        fn reads_in_the_core_after_the_pairing_the_documents_of_the_first_300_differences_of_each_kind() {
            let context = context_with("compare.read");
            let args = json!({ "left": left_side(), "right": right_side(), "options": defaults(), "compareRun": 4 });
            let differences: Vec<Json> = (0..320)
                .map(|n| json!({ "id": { "$numberInt": n.to_string() }, "kind": "different" }))
                .chain((0..2).map(|n| json!({ "id": format!("left-{n}"), "kind": "only-left" })))
                .collect();
            let found =
                json!({ "counts": { "different": 320, "onlyLeft": 2 }, "differences": differences, "filtered": false });
            let step = next(&context, &found, &args);
            assert_eq!(step.delta, json!({ "step": "found", "compareRun": 4, "found": found }));
            let ReadNext::Continue(details) = step.next else { panic!("Expected the details to be read next") };
            assert_eq!(details["mode"], "details");
            assert_eq!(details["compareRun"], 4);
            assert_eq!((details["left"].clone(), details["options"].clone()), (left_side(), defaults()));
            let shown = details["differences"].as_array().map_or(0, Vec::len);
            assert_eq!(shown, 302);
            let requests = requests_of(call_request(&context, &details).unwrap());
            assert_eq!(requests.len(), 2);
            let entries = call_parse(&[Reply::Mongo(json!([])), Reply::Mongo(json!([]))], &details).unwrap();
            let last = next(&context, &entries, &details);
            assert_eq!(last.delta, json!({ "step": "details", "compareRun": 4, "entries": entries }));
            assert_eq!(last.next, ReadNext::End);
        }

        #[test]
        fn ends_with_the_refusal_of_a_side_with_too_many_documents() {
            let refusal = json!({ "kind": "refuse", "code": "compare.read/too-many", "message": "Too many." });
            let step = next(&context_with("compare.read"), &refusal, &args_of(&json!({})));
            assert_eq!((step.delta, step.next), (refusal, ReadNext::End));
        }
    }
}
