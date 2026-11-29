//! Ported from `src/features/mcp/refuse-write-stages.ts`
//! Feature: mcp.refuse-write-stages
//!
//! Pipelines are the one way a read of MongoDB could write, stay open, or reach what the collection does not hold: the
//! `pipeline` argument of a tool is read into stages as the pipeline editor reads it (`aggregate.from-text`,
//! `aggregate.build`), and a pipeline is refused before anything is sent or a tab opens when a stage of it, or of the
//! pipelines nested in `$facet`, `$lookup` and `$unionWith` to any depth, writes (`$out`, `$merge`), is not a plain read
//! of the collection (`$changeStream`, `$currentOp`, `$queryStats`…), runs JavaScript on the server (`$where`,
//! `$function`, `$accumulator`, at any depth), or joins a `system.*` collection or the oplog (`oplog.rs`,
//! `oplog.$main`, whatever the database). Spaces around a stage's name are ignored. These refusals hold whatever
//! `datardo.mcp.readData` says.

use super::tool::server_script::server_script_problem;
use super::tool::system_collections::{
    OPLOG_TOOLS_WORDS, SYSTEM_COLLECTIONS_WORDS, is_oplog_collection, is_system_collection,
};
use crate::aggregate::build::built_pipeline;
use crate::aggregate::from_text::pipeline_stages;
use crate::aggregate::mongosh::helpers::Makers;
use crate::aggregate::mongosh::parse::value_of;
use crate::aggregate::types::{Stage, WRITE_STAGE_NAMES, stage_name};
use datardo_shared::js::js_entries;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_trim;

/// The pipeline of a text: its stages for a tab, and the pipeline sent to MongoDB. Its refusal is the `Err` of
/// [`read_pipeline`], a sentence.
#[derive(Clone, PartialEq, Debug)]
pub struct ReadPipeline {
    /// The stages, for a tab.
    pub stages: Vec<Stage>,
    /// The pipeline sent to MongoDB.
    pub pipeline: Vec<Json>,
    /// The names of the stages, in order: `$match`, `$group`.
    pub names: Vec<String>,
}

/// The stages that are not a plain read of the collection the pipeline runs on: they write (the
/// [`WRITE_STAGE_NAMES`], first), stay open waiting for changes, list what the server and its other sessions are doing,
/// or give the queries other clients ran.
pub const NOT_PLAIN_READ_STAGES: [&str; 10] = [
    "$out",
    "$merge",
    "$changeStream",
    "$changeStreamSplitLargeEvent",
    "$currentOp",
    "$listSessions",
    "$listLocalSessions",
    "$queryStats",
    "$listSampledQueries",
    "$planCacheStats",
];

/// How deep pipelines may nest: deeper than any real read, so that a pipeline built to nest without end is refused.
pub const DEEPEST_NESTING: usize = 20;

/// A pipeline nested deeper than [`DEEPEST_NESTING`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TooDeep;

fn record_of(value: Option<&Json>) -> Option<&JsonObject> {
    value.and_then(Json::as_object)
}

/// The pipelines nested in a stage: the facets of `$facet`, the `pipeline` of `$lookup` and of `$unionWith`.
fn nested_pipelines<'a>(name: &str, body: &'a Json) -> Vec<&'a Json> {
    let Some(record) = record_of(Some(body)) else {
        return vec![];
    };
    if name == "$facet" {
        return js_entries(record).into_iter().map(|(_, each)| each).filter(|each| each.is_array()).collect();
    }
    match record.get("pipeline") {
        Some(pipeline) if (name == "$lookup" || name == "$unionWith") && pipeline.is_array() => vec![pipeline],
        _ => vec![],
    }
}

/// Calls `visit` with every stage of a pipeline, its name trimmed, and of the pipelines nested in it.
fn walk_stages(pipeline: &Json, visit: &mut dyn FnMut(&str, &Json), depth: usize) -> Result<(), TooDeep> {
    if depth > DEEPEST_NESTING {
        return Err(TooDeep);
    }
    let stages: Vec<&Json> = match pipeline {
        Json::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    for stage in stages {
        let Some(record) = record_of(Some(stage)) else {
            continue;
        };
        for (key, body) in js_entries(record) {
            let name = js_trim(key);
            visit(name, body);
            for nested in nested_pipelines(name, body) {
                walk_stages(nested, visit, depth + 1)?;
            }
        }
    }
    Ok(())
}

/// The first stage, at any depth, that is not a plain read; `None` when there is none.
///
/// # Errors
/// [`TooDeep`] when the pipelines nest deeper than [`DEEPEST_NESTING`].
pub fn not_plain_read_stage(pipeline: &Json) -> Result<Option<String>, TooDeep> {
    let mut found: Option<String> = None;
    walk_stages(
        pipeline,
        &mut |name, _| {
            if found.is_none() && NOT_PLAIN_READ_STAGES.contains(&name) {
                found = Some(name.to_owned());
            }
        },
        0,
    )?;
    Ok(found)
}

/// The first stage, at any depth, that writes (`$out`, `$merge`); `None` when there is none; `a pipeline nested too
/// deeply` when it nests too deep.
#[must_use]
pub fn write_stage_anywhere(pipeline: &Json) -> Option<String> {
    match not_plain_read_stage(pipeline) {
        Ok(found) => found.filter(|stage| WRITE_STAGE_NAMES.contains(&stage.as_str())),
        Err(TooDeep) => Some("a pipeline nested too deeply".to_owned()),
    }
}

/// A collection a stage joins: the string, or the `coll` of `{ db, coll }`.
fn joined_name(value: Option<&Json>) -> Option<String> {
    let name = match value {
        Some(Json::String(text)) => Some(text.as_str()),
        other => record_of(other).and_then(|record| record.get("coll")).and_then(Json::as_str),
    };
    name.map(str::to_owned)
}

/// The collections a pipeline reads besides its own: the `from` of `$lookup` and `$graphLookup`, `$unionWith`'s.
///
/// # Errors
/// [`TooDeep`] when the pipelines nest deeper than [`DEEPEST_NESTING`].
pub fn joined_collections(pipeline: &Json) -> Result<Vec<String>, TooDeep> {
    let mut names = Vec::new();
    walk_stages(
        pipeline,
        &mut |name, body| {
            let joined = if name == "$unionWith" {
                // `recordOf(body)?.['coll'] ?? body`: a `coll` that is null or missing leaves the body itself.
                let coll = record_of(Some(body)).and_then(|record| record.get("coll")).filter(|coll| !coll.is_null());
                joined_name(Some(coll.unwrap_or(body)))
            } else if name == "$lookup" || name == "$graphLookup" {
                joined_name(record_of(Some(body)).and_then(|record| record.get("from")))
            } else {
                None
            };
            if let Some(joined) = joined {
                names.push(joined);
            }
        },
        0,
    )?;
    Ok(names)
}

/// The refusal of a pipeline's stages, at any depth, or `None` when it is a plain read of its collection.
fn stages_problem(value: &Json) -> Option<String> {
    let stage = match not_plain_read_stage(value) {
        Ok(stage) => stage,
        Err(TooDeep) => return Some("Pipeline: The pipeline is nested too deeply".to_owned()),
    };
    if let Some(stage) = stage {
        return Some(if WRITE_STAGE_NAMES.contains(&stage.as_str()) {
            format!("{stage} writes to the database: Datardo's MCP server only reads.")
        } else {
            format!(
                "{stage} is refused: Datardo's MCP server runs only pipelines that read the collection (watch_changes follows the changes, current_operations lists the operations, slow_queries gives the query shapes)."
            )
        });
    }
    if let Some(script) = server_script_problem(value) {
        return Some(script);
    }
    let joined = match joined_collections(value) {
        Ok(joined) => joined,
        Err(TooDeep) => return Some("Pipeline: The pipeline is nested too deeply".to_owned()),
    };
    if let Some(system) = joined.iter().find(|name| is_system_collection(name)) {
        return Some(format!(
            "The pipeline reads {system}: Datardo's MCP server doesn't read {SYSTEM_COLLECTIONS_WORDS}."
        ));
    }
    // Whatever the database: the pipeline may run on `local`, or name it in `{ db, coll }`.
    joined.iter().find(|name| is_oplog_collection(name)).map(|oplog| {
        format!(
            "The pipeline reads {oplog}: Datardo's MCP server doesn't read the oplog as a collection ({OPLOG_TOOLS_WORDS})."
        )
    })
}

/// Feature: mcp.refuse-write-stages — the stages of a pipeline written in mongosh syntax, or why it is refused:
/// `Pipeline: <the parser's message>`, `The pipeline is empty.`, `$out writes to the database: Datardo's MCP server
/// only reads.`, `$currentOp is refused: …`, `$where runs JavaScript on the server: …`, `The pipeline reads
/// system.users: …`, `The pipeline reads oplog.rs: …`. Without a context, the makers are
/// [`crate::aggregate::mongosh::helpers::no_makers`].
///
/// # Errors
/// The sentence of the refusal.
pub fn read_pipeline(text: &str, makers: &mut Makers<'_>) -> Result<ReadPipeline, String> {
    let parsed = value_of(text, makers).map_err(|error| format!("Pipeline: {}", error.message))?;
    if let Some(problem) = stages_problem(&parsed) {
        return Err(problem);
    }
    let stages = pipeline_stages(text, makers).map_err(|message| format!("Pipeline: {message}"))?;
    if stages.is_empty() {
        return Err("The pipeline is empty.".to_owned());
    }
    let up_to = i64::try_from(stages.len()).unwrap_or(i64::MAX) - 1;
    let built = built_pipeline(&stages, up_to, makers).map_err(|error| format!("Pipeline: {}", error.message))?;
    let names = stages.iter().map(|stage| stage_name(stage).to_owned()).collect();
    Ok(ReadPipeline { stages, pipeline: built.pipeline, names })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_refuse_write_stages {
        use super::super::*;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::mcp::data_tools;
        use crate::mcp::testing::{Replies, StateOptions, drive, failed, failure_of, mcp_state, tool_step};
        use serde_json::json;

        fn refusal(stage: &str) -> String {
            format!("{stage} writes to the database: Datardo's MCP server only reads.")
        }

        fn not_plain(stage: &str) -> String {
            format!(
                "{stage} is refused: Datardo's MCP server runs only pipelines that read the collection (watch_changes follows the changes, current_operations lists the operations, slow_queries gives the query shapes)."
            )
        }

        fn reads(collection: &str) -> String {
            format!(
                "The pipeline reads {collection}: Datardo's MCP server doesn't read the system.* collections (users, profiler, views…)."
            )
        }

        fn read(text: &str) -> Result<ReadPipeline, String> {
            read_pipeline(text, &mut no_makers())
        }

        #[test]
        fn refuses_out() {
            assert_eq!(read("[ { $match: {} }, { $out: \"copy\" } ]"), Err(refusal("$out")));
        }

        fn orders(pipeline: &str) -> Json {
            json!({ "connection": "Local", "database": "shop", "collection": "orders", "pipeline": pipeline })
        }

        /// The tools that take a pipeline.
        const PIPELINE_TOOLS: [&str; 4] = ["aggregate", "explain_query", "open_aggregation", "open_explain"];

        fn refused_everywhere(pipeline: &str, sentence: &str) {
            for tool in PIPELINE_TOOLS {
                for read_data in [true, false] {
                    let settings = Some(json!({ "datardo.mcp.readData": read_data }));
                    let state = mcp_state(StateOptions { settings, ..StateOptions::default() });
                    let replies = Replies::mongo(|_| Some(json!([{ "name": "orders" }])));
                    let driven = drive(tool_step, tool, orders(pipeline), &replies, state);
                    assert_eq!(failure_of(&driven), sentence, "{tool} {pipeline}");
                    assert!(driven.sent.is_empty(), "{tool}");
                    assert!(driven.apps.is_empty(), "{tool}");
                }
            }
        }

        #[test]
        fn refuses_merge_and_no_tab_opens() {
            let driven = drive(
                tool_step,
                "open_aggregation",
                orders("[ { $merge: { into: \"x\" } } ]"),
                &Replies::default(),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&driven), refusal("$merge"));
            assert!(!driven.apps.iter().any(|each| each.action == "mcp.open-tab"));
            assert!(driven.sent.is_empty());
        }

        #[test]
        fn each_refused_worked_example_sends_nothing_and_opens_no_tab_from_every_tool_that_takes_a_pipeline() {
            refused_everywhere("[ { $match: {} }, { $out: \"copy\" } ]", &refusal("$out"));
            refused_everywhere("[ { $facet: { a: [ { $out: \"copy\" } ] } } ]", &refusal("$out"));
            refused_everywhere("[ { $currentOp: { allUsers: true } } ]", &not_plain("$currentOp"));
            refused_everywhere(
                "[ { $lookup: { from: \"system.users\", localField: \"a\", foreignField: \"user\", as: \"u\" } } ]",
                &reads("system.users"),
            );
            refused_everywhere("[ { $unionWith: \"system.profile\" } ]", &reads("system.profile"));
        }

        #[test]
        fn refuses_a_stage_named_out_with_spaces_around_it() {
            assert_eq!(read("[ { \" $out \": \"copy\" } ]"), Err(refusal("$out")));
            assert_eq!(read("[ { $facet: { a: [ { \" $merge \": { into: \"x\" } } ] } } ]"), Err(refusal("$merge")));
        }

        #[test]
        fn refuses_an_empty_pipeline_and_text_it_cannot_read() {
            assert_eq!(read("[]"), Err("The pipeline is empty.".to_owned()));
            let unreadable = read("[ { $match: ");
            assert!(unreadable.unwrap_err().starts_with("Pipeline: "));
        }

        #[test]
        fn reads_the_stages_of_a_pipeline() {
            let read = read("[ { $match: { status: \"paid\" } }, { $group: { _id: \"$city\", n: { $sum: 1 } } } ]");
            assert_eq!(read.unwrap().names, vec!["$match", "$group"]);
        }

        #[test]
        fn refuses_out_and_merge_at_any_depth_in_a_facet_a_lookup_and_a_union_with() {
            assert_eq!(read("[ { $facet: { a: [ { $out: \"copy\" } ] } } ]"), Err(refusal("$out")));
            assert_eq!(
                read(
                    "[ { $lookup: { from: \"x\", as: \"y\", pipeline: [ { $unionWith: { coll: \"z\", pipeline: [ { $merge: { into: \"w\" } } ] } } ] } } ]"
                ),
                Err(refusal("$merge"))
            );
        }

        #[test]
        fn refuses_every_stage_that_is_not_a_plain_read_of_the_collection_at_any_depth() {
            assert_eq!(read("[ { $currentOp: { allUsers: true } } ]"), Err(not_plain("$currentOp")));
            for stage in NOT_PLAIN_READ_STAGES.iter().filter(|name| **name != "$out" && **name != "$merge") {
                assert_eq!(read(&format!("[ {{ {stage}: {{}} }} ]")), Err(not_plain(stage)));
                assert_eq!(read(&format!("[ {{ $facet: {{ a: [ {{ {stage}: {{}} }} ] }} }} ]")), Err(not_plain(stage)));
            }
        }

        #[test]
        fn refuses_a_lookup_a_graph_lookup_or_a_union_with_that_reads_a_system_collection_at_any_depth() {
            assert_eq!(
                read(
                    "[ { $lookup: { from: \"system.users\", localField: \"a\", foreignField: \"user\", as: \"u\" } } ]"
                ),
                Err(reads("system.users"))
            );
            assert_eq!(read("[ { $unionWith: \"system.profile\" } ]"), Err(reads("system.profile")));
            assert_eq!(
                read(
                    "[ { $graphLookup: { from: \"system.views\", startWith: \"$a\", connectFromField: \"a\", connectToField: \"b\", as: \"c\" } } ]"
                ),
                Err(reads("system.views"))
            );
            assert_eq!(
                read("[ { $facet: { a: [ { $unionWith: { coll: \"system.js\", pipeline: [] } } ] } } ]"),
                Err(reads("system.js"))
            );
        }

        #[test]
        fn refuses_a_pipeline_nested_deeper_than_20() {
            fn nested(depth: usize) -> String {
                if depth == 0 {
                    "[ { $match: {} } ]".to_owned()
                } else {
                    format!("[ {{ $facet: {{ a: {} }} }} ]", nested(depth - 1))
                }
            }
            assert!(read(&nested(20)).is_ok());
            assert_eq!(read(&nested(21)), Err("Pipeline: The pipeline is nested too deeply".to_owned()));
        }

        fn reads_the_oplog(collection: &str) -> String {
            format!(
                "The pipeline reads {collection}: Datardo's MCP server doesn't read the oplog as a collection (write_history and watch_changes give the writes)."
            )
        }

        fn runs_javascript(operator: &str) -> String {
            format!("{operator} runs JavaScript on the server: Datardo's MCP server only runs plain reads.")
        }

        const OPLOG_LOOKUP: &str =
            "[ { $lookup: { from: \"oplog.rs\", localField: \"a\", foreignField: \"o._id\", as: \"w\" } } ]";

        const ACCUMULATOR: &str = "[ { $group: { _id: null, all: { $accumulator: { init: \"function () { return 0 }\", accumulate: \"…\", accumulateArgs: [], merge: \"…\", lang: \"js\" } } } } ]";

        const WHERE_IN_FACET: &str = "[ { $facet: { a: [ { $match: { $where: \"true\" } } ] } } ]";

        #[test]
        fn refuses_a_pipeline_that_joins_the_oplog_at_any_depth_and_from_any_database() {
            assert_eq!(read(OPLOG_LOOKUP), Err(reads_the_oplog("oplog.rs")));
            assert_eq!(
                read("[ { $unionWith: { db: \"local\", coll: \"oplog.$main\" } } ]"),
                Err(reads_the_oplog("oplog.$main"))
            );
            assert_eq!(
                read(
                    "[ { $facet: { a: [ { $graphLookup: { from: \"oplog.rs\", startWith: \"$a\", connectFromField: \"a\", connectToField: \"b\", as: \"c\" } } ] } } ]"
                ),
                Err(reads_the_oplog("oplog.rs"))
            );
            assert_eq!(read("[ { $unionWith: \"oplog.rs\" } ]"), Err(reads_the_oplog("oplog.rs")));
            assert!(
                read("[ { $lookup: { from: \"oplog\", localField: \"a\", foreignField: \"b\", as: \"c\" } } ]").is_ok()
            );
        }

        #[test]
        fn refuses_a_pipeline_that_runs_javascript_on_the_server_at_any_depth() {
            assert_eq!(read(ACCUMULATOR), Err(runs_javascript("$accumulator")));
            assert_eq!(read(WHERE_IN_FACET), Err(runs_javascript("$where")));
            assert_eq!(
                read("[ { $match: { $expr: { $function: { body: \"…\", args: [], lang: \"js\" } } } } ]"),
                Err(runs_javascript("$function"))
            );
            assert_eq!(
                read(
                    "[ { $lookup: { from: \"x\", as: \"y\", pipeline: [ { $project: { v: { $function: { body: \"…\", args: [], lang: \"js\" } } } } ] } } ]"
                ),
                Err(runs_javascript("$function"))
            );
        }

        #[test]
        fn the_worked_examples_of_the_oplog_accumulator_and_where_send_nothing_and_open_no_tab_from_every_tool() {
            refused_everywhere(OPLOG_LOOKUP, &reads_the_oplog("oplog.rs"));
            refused_everywhere(ACCUMULATOR, &runs_javascript("$accumulator"));
            refused_everywhere(WHERE_IN_FACET, &runs_javascript("$where"));
        }

        #[test]
        fn refuses_a_where_in_a_pipeline_before_anything_reaches_the_server() {
            let driven = drive(
                data_tools::step,
                "aggregate",
                json!({ "connection": "Local", "database": "shop", "collection": "orders",
                        "pipeline": "[ { $match: { $where: \"1\" } } ]" }),
                &Replies::mongo(|_| Some(failed("unexpected", None))),
                mcp_state(StateOptions::default()),
            );
            assert_eq!(failure_of(&driven), runs_javascript("$where"));
            assert!(driven.sent.is_empty());
        }
    }
}
