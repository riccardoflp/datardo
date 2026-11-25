//! Ported from `src/features/tree/count.ts`
//! Feature: tree.count
//!
//! Reads the number of documents of the collections of an expanded database, the estimate the server keeps
//! (`estimatedDocumentCount`, which scans nothing), and writes counts and sizes in short beside the nodes. Each count
//! is a request of its own: one that fails leaves its collection without a count, and shows no error.

use super::types::{CollectionKind, DatabaseContents, failure_of, js_round, number_of, text_arg, texts_arg};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, FailedRequests, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::{JsNumber, Record};
use datardo_shared::text_units::{group_thousands, js_number_text};

/// How many collections of a database are counted, in the order of the tree (Datardo's choice).
pub const MOST_COUNTED: usize = 500;

/// How long each count may take, in ms (R9.2; Datardo's choice).
pub const COUNT_TIME_LIMIT_MS: u64 = 5000;

/// Feature: tree.count, as the runner starts it.
pub const COUNT: ReadFeature = ReadFeature { id: "tree.count", request: start, parse: parse_json, after: None };

/// The collections of a database that are counted: neither a view, a time series nor a system collection; the first
/// 500.
#[must_use]
pub fn counted_collections(contents: &DatabaseContents) -> Vec<String> {
    contents
        .entries
        .iter()
        .filter(|entry| entry.kind == CollectionKind::Collection && !entry.system)
        .take(MOST_COUNTED)
        .map(|entry| entry.name.clone())
        .collect()
}

/// `db.getSiblingDB("<database>").<collection>.estimatedDocumentCount()`.
#[must_use]
pub fn count_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: Some(collection.to_owned()),
        method: "estimatedDocumentCount".to_owned(),
        arguments: Vec::new(),
        limit: None,
        time_limit_ms: Some(COUNT_TIME_LIMIT_MS),
        session: None,
    }
}

/// Feature: tree.count — the counts of `args.collections` (`{ connection, database, collections }`), one request
/// each, for the first 500 named.
#[must_use]
pub fn request(_context: &Context, args: &Json) -> ReadRequest {
    let connection = ConnectionId::from(text_arg(args, "connection", ""));
    let database = text_arg(args, "database", "");
    ReadRequest::Engine {
        requests: texts_arg(args, "collections")
            .iter()
            .take(MOST_COUNTED)
            .map(|collection| ConnectionRequest {
                connection: connection.clone(),
                request: EngineRequest::Mongodb(count_request(&database, collection)),
            })
            .collect(),
        // A count that fails leaves its collection without a count, and the others are still read (`parse`).
        failed_requests: Some(FailedRequests::AreReplies),
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

/// Feature: tree.count — the counts that arrived, by collection name, in the order of the requests. A request that
/// failed gives no count.
#[must_use]
pub fn parse(replies: &[Reply], args: &Json) -> Record<JsNumber> {
    let mut counts = Record::new();
    for (index, name) in texts_arg(args, "collections").into_iter().take(MOST_COUNTED).enumerate() {
        let Some(reply) = replies.get(index).map(Reply::to_json) else {
            continue;
        };
        if failure_of(&reply).is_none()
            && let Some(count) = number_of(&reply)
        {
            counts.insert(name, JsNumber(count));
        }
    }
    counts
}

#[allow(clippy::unnecessary_wraps)]
fn parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(to_json(&parse(replies, args)))
}

/// A whole number with a comma every three digits: `1,204`.
#[must_use]
pub fn with_separators(count: f64) -> String {
    group_thousands(js_round(count))
}

/// The units of a count in short, and their letters.
const SHORT_UNITS: [(f64, &str); 3] = [(1e3, "K"), (1e6, "M"), (1e9, "B")];

/// A figure of a unit: one decimal under 100, none from 100, and no `.0`; with the number it shows.
fn figure(value: f64) -> (String, f64) {
    if value < 100.0 {
        let tenths = js_round(value * 10.0) / 10.0;
        if tenths < 100.0 {
            return (js_number_text(tenths), tenths);
        }
    }
    let whole = js_round(value);
    (js_number_text(whole), whole)
}

/// A count in short: with separators under 10,000 (`980`, `1,204`); in thousands, millions or billions from there,
/// with one decimal while the figure is under 100 and no `.0` (`12.3K`, `120K`, `1.3M`, `2B`). Datardo's choice.
#[must_use]
pub fn count_text(count: f64) -> String {
    if count < 10_000.0 {
        return with_separators(count);
    }
    // As `findLastIndex`: -1 when no unit fits, which only `NaN` gives; the first unit stands in for it.
    let mut index: isize = SHORT_UNITS.iter().rposition(|(size, _)| count >= *size).map_or(-1, |at| at.cast_signed());
    loop {
        let (size, letter) = usize::try_from(index).ok().and_then(|at| SHORT_UNITS.get(at)).unwrap_or(&SHORT_UNITS[0]);
        let (text, rounded) = figure(count / size);
        let next = usize::try_from(index + 1).ok().and_then(|at| SHORT_UNITS.get(at));
        if rounded < 1000.0 || next.is_none() {
            return format!("{text}{letter}");
        }
        index += 1;
    }
}

const SIZE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// A number as JavaScript's `toFixed(digits)` writes it: the nearest with that many decimals, a half up; from
/// `1e21`, as `String` writes it.
#[must_use]
pub fn js_to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number_text(value);
    }
    // The exact decimals of the value, far enough for a half to show as one.
    let exact = format!("{:.60}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut kept: Vec<u8> = whole.bytes().chain(fraction.bytes().take(digits)).map(|digit| digit - b'0').collect();
    if fraction.as_bytes().get(digits).is_some_and(|digit| *digit >= b'5') {
        let mut at = kept.len();
        loop {
            if at == 0 {
                kept.insert(0, 1);
                break;
            }
            at -= 1;
            if let Some(digit) = kept.get_mut(at) {
                if *digit == 9 {
                    *digit = 0;
                } else {
                    *digit += 1;
                    break;
                }
            }
        }
    }
    let text: String = kept.iter().map(|digit| char::from(b'0' + digit)).collect();
    let (whole, fraction) = text.split_at(text.len() - digits);
    let sign = if value < 0.0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{fraction}") }
}

/// A size in bytes, by 1,024, with one decimal except for `B` (`512 B`, `1.5 KB`, `1.0 GB`); a size of 0 is not
/// written.
#[must_use]
pub fn size_text(bytes: f64) -> String {
    if bytes <= 0.0 || !bytes.is_finite() {
        return String::new();
    }
    // As TypeScript: a size under 1 byte has the place -1, `B` and one decimal (`512.0 B` for half a byte).
    let place = (bytes.ln() / 1024_f64.ln()).floor().min(4.0);
    #[allow(clippy::cast_possible_truncation)]
    let index = place as i32;
    let unit = usize::try_from(index).ok().and_then(|at| SIZE_UNITS.get(at)).unwrap_or(&"B");
    let divided = bytes / 1024_f64.powi(index);
    format!("{} {unit}", js_to_fixed(divided, if index == 0 { 0 } else { 1 }))
}

/// The counts of a database's collections once they arrived, beside the counts of the other databases.
#[must_use]
pub fn with_counts(counts: &Record<JsNumber>, database: &str, arrived: &Record<JsNumber>) -> Record<JsNumber> {
    let prefix = format!("{database}.");
    counts
        .iter()
        .filter(|(name, _)| !name.starts_with(&prefix))
        .map(|(name, count)| (name.to_owned(), *count))
        .chain(arrived.iter().map(|(collection, count)| (format!("{database}.{collection}"), *count)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{context_of, default_state, failed};
    use crate::tree::types::CollectionEntry;
    use serde_json::json;

    fn entry(name: &str, kind: CollectionKind) -> CollectionEntry {
        CollectionEntry { name: name.to_owned(), kind, system: name.starts_with("system.") }
    }

    fn requests_of(read: &ReadRequest) -> Json {
        match read {
            ReadRequest::Engine { requests, .. } => to_json(requests),
            ReadRequest::App { .. } => Json::Null,
        }
    }

    mod tree_count {
        use super::*;

        #[test]
        fn reads_the_estimate_the_server_keeps_estimated_document_count_which_scans_nothing() {
            let args = json!({ "connection": "c-local", "database": "shop", "collections": ["orders"] });
            let read = request(&context_of("tree.count", default_state()), &args);
            let first = requests_of(&read).get(0).and_then(|each| each.get("request")).cloned();
            assert_eq!(
                first,
                Some(json!({ "engine": "mongodb", "database": "shop", "collection": "orders",
                             "method": "estimatedDocumentCount", "arguments": [], "timeLimitMs": 5000 }))
            );
        }

        #[test]
        fn writes_a_number_under_10_000_with_separators_0_980_1_204() {
            let texts: Vec<String> = [0.0, 980.0, 1204.0, 9999.0].into_iter().map(count_text).collect();
            assert_eq!(texts, ["0", "980", "1,204", "9,999"]);
        }

        #[test]
        fn writes_from_10_000_in_thousands_millions_or_billions_12_3k_120k_1_3m_2b() {
            let counts = [12_300.0, 120_000.0, 1_260_000.0, 2_000_000_000.0, 10_000.0, 99_960.0, 999_600.0];
            let texts: Vec<String> = counts.into_iter().map(count_text).collect();
            assert_eq!(texts, ["12.3K", "120K", "1.3M", "2B", "10K", "100K", "1M"]);
        }

        #[test]
        fn writes_a_size_by_1_024_with_one_decimal_except_for_b_512_b_1_5_kb_1_0_gb_0_is_not_written() {
            let texts: Vec<String> = [512.0, 1536.0, 1_073_741_824.0, 0.0].into_iter().map(size_text).collect();
            assert_eq!(texts, ["512 B", "1.5 KB", "1.0 GB", ""]);
        }

        #[test]
        fn counts_neither_views_time_series_nor_system_collections_and_only_the_first_500_in_the_order_of_the_tree() {
            let mut entries = vec![
                entry("active", CollectionKind::View),
                entry("orders", CollectionKind::Collection),
                entry("weather", CollectionKind::Timeseries),
            ];
            entries.extend((0..600).map(|index| entry(&format!("c{index:03}"), CollectionKind::Collection)));
            entries.push(entry("system.views", CollectionKind::Collection));
            let counted = counted_collections(&DatabaseContents { buckets: vec![], entries });
            assert_eq!(counted.len(), MOST_COUNTED);
            assert_eq!(counted.first().map(String::as_str), Some("orders"));
            for name in ["active", "weather", "system.views", "c599"] {
                assert!(!counted.iter().any(|each| each == name), "{name}");
            }
        }

        #[test]
        fn gives_the_counts_that_arrived_by_collection_recorded_from_mongodb_8_2() {
            let args =
                json!({ "connection": "c-local", "database": "tree_shop", "collections": ["orders", "Customers"] });
            let replies: Vec<Json> = serde_json::from_str(include_str!(
                "../../../../test/fixtures/replies/mongodb-8.2-estimatedDocumentCount.json"
            ))
            .unwrap_or_default();
            let replies: Vec<Reply> = replies.into_iter().map(Reply::Mongo).collect();
            assert_eq!(to_json(&parse(&replies, &args)), json!({ "orders": 3, "Customers": 0 }));
        }

        #[test]
        fn a_count_that_fails_leaves_that_collection_without_a_count_and_shows_no_error() {
            let args =
                json!({ "connection": "c-local", "database": "shop", "collections": ["orders", "secret", "users"] });
            let replies =
                [Reply::Mongo(json!({ "$numberLong": "1204" })), failed("not authorized"), Reply::Mongo(json!(7))];
            assert_eq!(to_json(&parse(&replies, &args)), json!({ "orders": 1204, "users": 7 }));
        }

        #[test]
        fn the_key_counts_of_redis_are_written_by_the_same_rule() {
            assert_eq!(count_text(1_204_000.0), "1.2M");
        }

        #[test]
        fn asks_the_runner_for_every_count_even_after_one_fails_and_keeps_the_counts_of_the_other_databases() {
            let args = json!({ "connection": "c-local", "database": "shop", "collections": ["orders"] });
            let read = request(&context_of("tree.count", default_state()), &args);
            assert!(matches!(read, ReadRequest::Engine { failed_requests: Some(FailedRequests::AreReplies), .. }));
            let before: Record<JsNumber> =
                serde_json::from_value(json!({ "shop.orders": 3, "shop.gone": 1, "media.fs.files": 2 }))
                    .unwrap_or_default();
            let arrived: Record<JsNumber> = serde_json::from_value(json!({ "orders": 4 })).unwrap_or_default();
            assert_eq!(
                to_json(&with_counts(&before, "shop", &arrived)),
                json!({ "media.fs.files": 2, "shop.orders": 4 })
            );
        }
    }

    #[test]
    fn writes_counts_and_sizes_as_typescript_does() {
        let cases: Vec<(f64, String, String)> =
            serde_json::from_str(include_str!("../../tests/fixtures/tree/count-texts.json")).unwrap_or_default();
        assert!(cases.len() > 50);
        for (number, count, size) in cases {
            assert_eq!(count_text(number), count, "{number}");
            assert_eq!(size_text(number), size, "{number}");
        }
    }
}
