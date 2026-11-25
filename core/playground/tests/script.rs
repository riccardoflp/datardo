//! The script as the process of a run runs it in QuickJS, with a database that answers its calls here: what it sends,
//! what it prints, and how it ends. Ported from `test/unit/playground/script.test.ts` (`playground.runtime`), with the
//! cases of QuickJS (`playground.run`): the scripts as written, which the runtime rewrites first (`playground.rewrite`),
//! a text that does not parse, the statements of a script (`playground.statements`), and the limits and **Stop** of a
//! run.

// The helpers of the tests fail the test that calls them.
#![allow(clippy::panic, clippy::expect_used)]

use std::collections::VecDeque;
use std::io;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use datardo_playground::{
    Channel, Ending, FromRun, Incoming, Json, Limits, RunError, RunStart, Stop, ToRun, run_script, script_statements,
};
use serde_json::{Value, json};

/// What the database answers a call.
enum Answer {
    Value(Json),
    Error(&'static str, Vec<&'static str>),
}

fn value(json: Json) -> Answer {
    Answer::Value(json)
}

/// A database of the test: it answers each call as `answer` says, in the order of the calls.
struct Database<F: FnMut(&Json) -> Answer> {
    answer: F,
    answers: VecDeque<ToRun>,
    calls: Vec<Json>,
    printed: Vec<String>,
    end: Option<FromRun>,
}

impl<F: FnMut(&Json) -> Answer> Channel for Database<F> {
    fn post(&mut self, message: FromRun) -> io::Result<()> {
        match message {
            FromRun::Call { id, call } => {
                let answer = match (self.answer)(&call) {
                    Answer::Value(value) => ToRun::Reply { id, value },
                    Answer::Error(message, labels) => ToRun::Throw {
                        id,
                        error: RunError { message: message.into(), line: None },
                        labels: (!labels.is_empty()).then(|| labels.iter().map(|label| (*label).into()).collect()),
                    },
                };
                self.calls.push(call);
                self.answers.push_back(answer);
            }
            FromRun::Print { line } => self.printed.push(line),
            last => self.end = Some(last),
        }
        Ok(())
    }

    fn next(&mut self, wait: Duration) -> Incoming {
        match self.answers.pop_front() {
            Some(message) => Incoming::Message(message),
            None => {
                thread::sleep(wait);
                Incoming::Timeout
            }
        }
    }
}

/// What a run gave.
struct Ran {
    calls: Vec<Json>,
    printed: Vec<String>,
    end: Option<FromRun>,
    ending: Ending,
}

impl Ran {
    /// The value of a run that ended with one.
    fn value(&self) -> Json {
        match &self.end {
            Some(FromRun::Done { value, .. }) => value.clone(),
            other => panic!("Expected done, got {other:?} ({:?})", self.ending),
        }
    }

    /// The error of a run that failed.
    fn error(&self) -> RunError {
        match &self.end {
            Some(FromRun::Failed { error, .. }) => error.clone(),
            other => panic!("Expected failed, got {other:?} ({:?})", self.ending),
        }
    }

    fn call(&self, index: usize) -> &Json {
        &self.calls[index]
    }
}

fn run_with(source: &str, first_line: u32, limits: &Limits, stop: &Stop, answer: impl FnMut(&Json) -> Answer) -> Ran {
    let start = RunStart { text: source.into(), database: "shop".into(), first_line };
    let mut database = Database { answer, answers: VecDeque::new(), calls: Vec::new(), printed: Vec::new(), end: None };
    let ending = run_script(&start, &mut database, limits, stop);
    Ran { calls: database.calls, printed: database.printed, end: database.end, ending }
}

/// Runs a script on `shop`, the calls answered by `answer`.
fn run(source: &str, answer: impl FnMut(&Json) -> Answer) -> Ran {
    run_with(source, 1, &Limits::default(), &Stop::new(), answer)
}

fn nothing(_: &Json) -> Answer {
    value(Value::Null)
}

fn paid() -> Json {
    json!([{ "_id": { "$numberInt": "1" } }, { "_id": { "$numberInt": "2" } }, { "_id": { "$numberInt": "3" } }])
}

mod playground_runtime {
    use super::*;

    #[test]
    fn reads_a_shaped_cursor_with_one_find_find_sort_limit_3_to_array_length_is_3() {
        let ran = run(r#"db.orders.find({ status: "paid" }).sort({ total: -1 }).limit(3).toArray().length"#, |_| {
            value(paid())
        });
        assert_eq!(ran.value(), json!({ "kind": "value", "value": { "$numberInt": "3" } }));
        assert_eq!(ran.calls.len(), 1);
        assert_eq!(ran.call(0)["on"], "cursor");
        assert_eq!(ran.call(0)["method"], "toArray");
        assert_eq!(ran.call(0)["collection"], "orders");
        assert_eq!(
            ran.call(0)["cursor"]["shape"],
            json!([
                { "method": "sort", "arguments": [{ "total": { "$numberInt": "-1" } }] },
                { "method": "limit", "arguments": [{ "$numberInt": "3" }] },
            ])
        );
    }

    #[test]
    fn answers_use_shop_as_the_last_statement_with_switched_to_db_shop() {
        let ran = run("use(\"archive\");\nuse(\"shop\")", nothing);
        assert_eq!(ran.value(), json!({ "kind": "text", "text": "switched to db shop" }));
    }

    #[test]
    fn counts_archive_orders_with_get_sibling_db_and_leaves_db_as_it_was() {
        let ran = run("db.getSiblingDB(\"archive\").orders.countDocuments();\ndb.getName()", |_| {
            value(json!({ "$numberInt": "4" }))
        });
        assert_eq!(ran.call(0)["database"], "archive");
        assert_eq!(ran.call(0)["collection"], "orders");
        assert_eq!(ran.call(0)["method"], "countDocuments");
        assert_eq!(ran.value(), json!({ "kind": "text", "text": "shop" }));
    }

    #[test]
    fn takes_the_stages_of_aggregate_as_separate_arguments() {
        let ran = run(r#"db.orders.aggregate({ $match: { status: "paid" } }, { $count: "n" }).toArray()"#, |_| {
            value(json!([]))
        });
        assert_eq!(ran.call(0)["cursor"]["of"], "aggregate");
        assert_eq!(
            ran.call(0)["cursor"]["arguments"],
            json!([[{ "$match": { "status": "paid" } }, { "$count": "n" }]])
        );
    }

    #[test]
    fn prints_total_number_long_5_a_1() {
        let ran = run(r#"print("total", NumberLong(5), { a: 1 })"#, nothing);
        assert_eq!(ran.printed, vec!["total NumberLong(5) { a: 1 }"]);
    }

    #[test]
    fn counts_a_find_on_the_server_with_no_document_read() {
        let ran = run("db.orders.find().count()", |_| value(json!({ "$numberInt": "1204" })));
        assert_eq!(ran.calls.len(), 1);
        assert_eq!(ran.call(0)["on"], "cursor");
        assert_eq!(ran.call(0)["method"], "count");
        assert_eq!(ran.value(), json!({ "kind": "value", "value": { "$numberInt": "1204" } }));
    }

    #[test]
    fn refuses_hint_on_an_aggregation_cursor() {
        let ran = run("db.orders.aggregate([{ $match: {} }]).hint({ status: 1 })", nothing);
        assert_eq!(
            ran.error(),
            RunError { message: "cursor.hint() is not available on this cursor".into(), line: Some(1) }
        );
    }

    #[test]
    fn reads_at_most_201_documents_of_a_cursor_that_is_the_last_statement() {
        let many: Vec<Json> = (0..201).map(|index| json!({ "n": { "$numberInt": index.to_string() } })).collect();
        let ran = run("db.orders.find()", move |_| value(Json::Array(many.clone())));
        assert_eq!(ran.calls.len(), 1);
        assert_eq!(ran.call(0)["method"], "toArray");
        assert_eq!(ran.call(0)["arguments"], json!([201]));
        let shown = ran.value();
        assert_eq!(shown["kind"], "documents");
        assert_eq!(shown["more"], true);
        assert_eq!(shown["documents"].as_array().map(Vec::len), Some(200));
    }

    #[test]
    fn reads_the_same_collection_with_get_collection_and_with_brackets() {
        let ran = run("db.getCollection(\"order-items\").findOne({});\ndb[\"order-items\"].findOne({})", nothing);
        let collections: Vec<&Json> = ran.calls.iter().map(|call| &call["collection"]).collect();
        assert_eq!(collections, vec!["order-items", "order-items"]);
    }

    #[test]
    fn makes_new_ids_the_time_of_the_call_and_keeps_the_decimals_of_number_decimal() {
        let ran = run(r#"[ObjectId(), ObjectId(), ISODate(), NumberDecimal("1.10")]"#, nothing);
        let shown = ran.value();
        let values = shown["value"].as_array().cloned().unwrap_or_default();
        assert_eq!(values.len(), 4);
        assert_ne!(values[0], values[1]);
        assert_eq!(values[0]["$oid"].as_str().map(str::len), Some(24));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_millis()).unwrap_or(0) as i128;
        let date: i128 = values[2]["$date"]["$numberLong"].as_str().and_then(|text| text.parse().ok()).unwrap_or(0);
        assert!((date - now).abs() < 5000, "{date} is not now ({now})");
        assert_eq!(values[3], json!({ "$numberDecimal": "1.10" }));
    }

    #[test]
    fn has_no_set_timeout_require_process_or_fetch() {
        for name in ["setTimeout", "require", "process", "fetch"] {
            let ran = run(name, nothing);
            assert_eq!(ran.error().message, format!("ReferenceError: {name} is not defined"));
        }
    }

    #[test]
    fn keeps_the_bson_type_of_a_value_read_through_the_script_and_back() {
        let ran = run("const o = db.orders.findOne({});\ndb.orders.insertOne(o)", |call| {
            if call["method"] == "findOne" {
                value(
                    json!({ "n": { "$numberInt": "7" }, "total": { "$numberDouble": "5.0" }, "big": { "$numberLong": "9" } }),
                )
            } else {
                value(json!({}))
            }
        });
        assert_eq!(
            ran.call(1)["arguments"],
            json!([{ "n": { "$numberInt": "7" }, "total": { "$numberDouble": "5.0" }, "big": { "$numberLong": "9" } }])
        );
    }

    #[test]
    fn reports_the_line_of_a_failed_call_and_the_error_of_the_server() {
        let ran = run("db.orders.findOne({});\n\ndb.orders.insertOne({})", |call| {
            if call["method"] == "insertOne" { Answer::Error("E11000 duplicate key", vec![]) } else { nothing(call) }
        });
        assert_eq!(ran.call(1)["line"], 3);
        assert_eq!(ran.error(), RunError { message: "E11000 duplicate key".into(), line: Some(3) });
    }

    #[test]
    fn reports_the_line_of_an_error_of_the_script() {
        let ran = run("const u = null;\nu.name", nothing);
        let error = ran.error();
        assert_eq!(error.line, Some(2));
        assert!(error.message.starts_with("TypeError: "), "{}", error.message);
    }
}

/// The runtime in QuickJS: the worked examples of the rewriting as they run, what QuickJS has that Node lacks, and the
/// limits and **Stop** of a run.
mod playground_run {
    use super::*;

    #[test]
    fn starts_nothing_for_a_syntax_error_its_error_is_the_result_on_the_line_of_the_script() {
        let ran = run("a = 1;\n\ndb.orders.find({", nothing);
        assert_eq!(ran.ending, Ending::Finished);
        assert!(ran.calls.is_empty());
        assert_eq!(
            ran.end,
            Some(FromRun::Failed {
                error: RunError { message: "SyntaxError: Unexpected token".into(), line: Some(3) },
                database: "shop".into(),
            })
        );
        let moved = run_with("x = 1;\n)", 4, &Limits::default(), &Stop::new(), nothing);
        assert!(matches!(moved.end, Some(FromRun::Failed { error: RunError { line: Some(5), .. }, .. })));
    }

    #[test]
    fn gives_the_statements_of_a_script_and_none_for_one_that_does_not_parse() {
        let script = "use(\"shop\");\n\nconst a = 1;\ndb.orders\n  .find({})\nprint(a);";
        assert_eq!(
            script_statements(script, &Limits::default()),
            Ok(json!([
                { "firstLine": 1, "lastLine": 1, "start": 0, "end": 12 },
                { "firstLine": 3, "lastLine": 3, "start": 14, "end": 26 },
                { "firstLine": 4, "lastLine": 5, "start": 27, "end": 48 },
                { "firstLine": 6, "lastLine": 6, "start": 49, "end": 58 },
            ]))
        );
        assert_eq!(
            script_statements("\"use strict\";\n;\nclass A {}\nx = 1", &Limits::default()),
            Ok(json!([{ "firstLine": 4, "lastLine": 4, "start": 27, "end": 32 }]))
        );
        assert_eq!(script_statements("db.orders.find({", &Limits::default()), Ok(json!([])));
    }

    #[test]
    fn runs_the_worked_examples_of_the_rewriting() {
        let ada = |_: &Json| value(json!({ "name": "Ada" }));
        assert_eq!(
            run(r#"const u = db.users.findOne({ name: "Ada" }); u.name"#, ada).value(),
            json!({ "kind": "text", "text": "Ada" })
        );
        assert_eq!(
            run("db.users.find().toArray().length", |_| value(paid())).value(),
            json!({ "kind": "value", "value": { "$numberInt": "3" } })
        );
        assert_eq!(
            run("`${db.users.countDocuments()} users`", |_| value(json!({ "$numberInt": "4" }))).value(),
            json!({ "kind": "text", "text": "4 users" })
        );
        assert_eq!(
            run(r#"db.users.findOne({ name: "Ada" })?.address.city"#, nothing).value(),
            json!({ "kind": "none" })
        );
        let total =
            run("async function total(id) { return db.orders.countDocuments({ userId: id }) }\ntotal(7)", |_| {
                value(json!({ "$numberInt": "2" }))
            });
        assert_eq!(total.call(0)["arguments"], json!([{ "userId": { "$numberInt": "7" } }]));
        assert_eq!(total.value(), json!({ "kind": "value", "value": { "$numberInt": "2" } }));
        assert_eq!(
            run("await db.users.findOne({})", ada).value(),
            json!({ "kind": "value", "value": { "name": "Ada" } })
        );
    }

    #[test]
    fn prints_printjson_on_several_lines() {
        let ran = run(
            r#"printjson({ field0: "value", field1: "value", field2: "value", field3: "value", field4: "value", field5: "value", field6: "value", field7: "value" })"#,
            nothing,
        );
        assert_eq!(ran.printed.len(), 1);
        assert!(ran.printed[0].lines().count() > 1, "{}", ran.printed[0]);
    }

    #[test]
    fn prints_the_objects_of_the_runtime_by_their_names() {
        let ran = run("print(db);\nprint(db.orders);\nprint(db.getMongo());\nprint(db.orders.find())", nothing);
        assert_eq!(ran.printed, vec!["shop", "shop.orders", "[Mongo]", "[cursor]"]);
        assert!(ran.calls.is_empty());
    }

    #[test]
    fn refuses_to_send_db_to_the_database() {
        let ran = run("db.orders.insertOne({ when: db })", nothing);
        assert!(ran.calls.is_empty());
        // Its line is past the ten frames of the stack, in Node as here.
        assert_eq!(
            ran.error(),
            RunError {
                message: "TypeError: The database shop is not a value that can be sent to the database".into(),
                line: None,
            }
        );
    }

    #[test]
    fn gives_a_value_of_the_language_as_mongosh_shows_it() {
        assert_eq!(run(r#""a" + 1"#, nothing).value(), json!({ "kind": "text", "text": "a1" }));
    }

    #[test]
    fn has_none_of_the_names_quickjs_adds_nor_those_of_the_host() {
        for name in ["queueMicrotask", "performance", "__datardoHost", "__datardoRuntime"] {
            let ran = run(name, nothing);
            assert_eq!(ran.error().message, format!("ReferenceError: {name} is not defined"));
        }
    }

    #[test]
    fn reports_lines_from_the_first_line_of_the_text_run() {
        let ran = run_with("const u = null;\nu.name", 10, &Limits::default(), &Stop::new(), nothing);
        assert_eq!(ran.error().line, Some(11));
    }

    #[test]
    fn sleeps_without_giving_the_script_a_timer() {
        let started = Instant::now();
        let ran = run("sleep(30);\nprint(\"after\")", nothing);
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert_eq!(ran.printed, vec!["after"]);
        assert_eq!(ran.ending, Ending::Finished);
    }

    #[test]
    fn reads_a_cursor_with_for_await_and_with_next_in_batches() {
        let named = |call: &Json| {
            if call["method"] == "next" {
                value(json!({ "documents": [{ "name": "a" }, { "name": "b" }], "exhausted": true }))
            } else {
                value(Value::Null)
            }
        };
        let ran = run(
            "const names = [];\nfor await (const each of db.orders.find()) { names.push(each.name) }\nnames.join(\",\")",
            named,
        );
        assert_eq!(ran.value(), json!({ "kind": "text", "text": "a,b" }));
        assert_eq!(ran.call(0)["arguments"], json!([100]));
        let ran = run(
            "const c = db.orders.find();\n[c.hasNext(), c.next().name, c.next().name, c.hasNext(), c.next()]",
            named,
        );
        assert_eq!(ran.calls.len(), 1);
        assert_eq!(ran.value(), json!({ "kind": "value", "value": [true, "a", "b", false, null] }));
    }

    #[test]
    fn maps_the_documents_of_a_cursor_in_the_script() {
        let ran = run("db.orders.find().map((each) => each.n * 2).toArray()", |_| {
            value(json!([{ "n": { "$numberInt": "1" } }, { "n": { "$numberInt": "4" } }]))
        });
        assert_eq!(ran.value(), json!({ "kind": "value", "value": [{ "$numberInt": "2" }, { "$numberInt": "8" }] }));
    }

    #[test]
    fn makes_a_random_uuid_of_version_4() {
        let shown = run("UUID()", nothing).value();
        assert_eq!(shown["value"]["$binary"]["subType"], "04");
        let base64 = shown["value"]["$binary"]["base64"].as_str().unwrap_or_default();
        assert_eq!(base64.len(), 24);
        assert!(base64.ends_with("=="), "{base64}");
    }

    #[test]
    fn writes_extended_json_with_ejson() {
        let ran = run(r#"EJSON.stringify({ id: ObjectId("64b7f0c2a1b2c3d4e5f60718"), n: NumberLong(5) })"#, nothing);
        assert_eq!(
            ran.value(),
            json!({ "kind": "text", "text": r#"{"id":{"$oid":"64b7f0c2a1b2c3d4e5f60718"},"n":{"$numberLong":"5"}}"# })
        );
    }

    #[test]
    fn retries_with_transaction_on_a_transient_error_of_the_server() {
        let mut inserts = 0;
        let ran = run(
            "const s = db.getMongo().startSession();\ns.withTransaction(() => { s.getDatabase(\"shop\").orders.insertOne({ a: 1 }) });\ns.hasEnded()",
            move |call| match call["method"].as_str() {
                Some("startSession") => value(json!({ "number": 1, "id": { "id": "x" } })),
                Some("insertOne") => {
                    inserts += 1;
                    if inserts == 1 {
                        Answer::Error("WriteConflict", vec!["TransientTransactionError"])
                    } else {
                        value(json!({ "acknowledged": true }))
                    }
                }
                _ => value(Value::Null),
            },
        );
        let methods: Vec<&str> = ran.calls.iter().filter_map(|call| call["method"].as_str()).collect();
        assert_eq!(
            methods,
            vec![
                "startSession",
                "startTransaction",
                "insertOne",
                "abortTransaction",
                "startTransaction",
                "insertOne",
                "commitTransaction"
            ]
        );
        assert_eq!(ran.call(2)["session"], 1);
        assert_eq!(ran.value(), json!({ "kind": "value", "value": false }));
    }

    #[test]
    fn stops_an_endless_loop_with_stop() {
        let stop = Stop::new();
        let stopper = stop.clone();
        let stopping = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            stopper.stop();
        });
        let started = Instant::now();
        let ran = run_with("while (true) {}", 1, &Limits::default(), &stop, nothing);
        let _ = stopping.join();
        assert_eq!(ran.ending, Ending::Stopped);
        assert!(ran.end.is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn ends_an_endless_loop_at_its_time_limit() {
        let limits = Limits { time: Some(Duration::from_millis(100)), ..Limits::default() };
        let ran = run_with("while (true) {}", 1, &limits, &Stop::new(), nothing);
        assert_eq!(ran.ending, Ending::TimeLimit);
        assert!(ran.end.is_none());
    }

    #[test]
    fn ends_a_script_that_waits_for_what_never_comes() {
        let ran = run("new Promise(() => {})", nothing);
        assert_eq!(ran.ending, Ending::Stalled);
        assert!(ran.end.is_none());
    }

    #[test]
    fn fails_with_out_of_memory_past_its_memory() {
        let limits = Limits { memory: 32 << 20, ..Limits::default() };
        let ran = run_with(
            "const a = [];\nwhile (true) { a.push(new Array(100000).fill(\"x\")) }",
            1,
            &limits,
            &Stop::new(),
            nothing,
        );
        assert_eq!(ran.ending, Ending::Finished, "{:?}", ran.end);
        assert!(ran.error().message.contains("out of memory"), "{}", ran.error().message);
    }

    #[test]
    fn fails_with_a_stack_overflow_past_its_stack() {
        let ran = run("function deep(n) { return deep(n + 1) + 1 }\ndeep(0)", nothing);
        assert_eq!(ran.ending, Ending::Finished);
        let error = ran.error();
        assert!(error.message.contains("stack"), "{}", error.message);
    }
}
