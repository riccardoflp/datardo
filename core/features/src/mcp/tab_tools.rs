//! Ported from `src/features/mcp/tab-tools.ts`
//! Feature: mcp.tab-tools
//!
//! When the user wants to see, browse or edit the results, the AI opens them in Datardo: for MongoDB a query, an
//! aggregation, a search, a change stream, the Monitor page or an explain; for Redis the keys of a pattern, one key or
//! the Server page; and the undo history. The tab opens in Datardo's window and becomes active; the AI gets one
//! sentence. Opening a tab writes nothing, and no tool clicks for the user, opens a console or a playground, or fills
//! in a command for the user to run.

use super::arguments::{
    CollectionArgs, DatabaseAndCollection, MAX_SAFE_INTEGER, bool_arg, collection_args, database_and_collection,
    int_arg, one_of_arg, required_arg, string_arg, tool_connection,
};
use super::output_limits::counted;
use super::tool::mongo::{MongoPlace, mongo_command, record_of, text_in};
use super::tool::program::{ToolResult, ToolSession, problem, reply_at};
use super::tool::query::{QueryArgs, pipeline_arg, query_args};
use super::tool::redis_tabs::{open_key, open_keys, open_server, server_section_names};
use super::tool::schemas::{
    ToolDeclaration, ToolGroupOf, boolean_prop, collection_prop, connection_prop, database_prop, end_of, filter_prop,
    group_of, key_prop, names_prop, pipeline_prop, projection_prop, redis_database_prop, sort_prop, step_in,
    string_prop,
};
use super::tool::tabs::{TabOpening, collection_shows, open_tab, pipeline_memory, query_memory};
use super::types::{MCP_ACTIONS, PropertySchema, PropertyType, ToolCall, ToolEnd, ToolGroup, ToolStep};
use crate::key::types::KNOWN_TYPES;
use crate::palette::sources::connection_page_shows;
use crate::saved_query::types::{FindText, QueryText, query_json};
use crate::search::text::JsRegExp;
use crate::settings::read::setting;
use crate::tab::open::same_tab;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Failure};
use datardo_shared::js::{js_number_text, json_quoted, utf16_length};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::state::tabs::TabShows;
use serde_json::json;

/// The documents a search reads per collection: 0 for all, only with a collection.
pub const SEARCH_LIMITS: [f64; 4] = [0.0, 1000.0, 10_000.0, 100_000.0];

/// The documents `open_search` reads per collection when it is not told, on a database or a connection.
pub const SEARCH_DEFAULT_LIMIT: f64 = 10_000.0;

/// The longest regular expression `open_search` takes, in characters.
pub const SEARCH_REGEX_MAX: usize = 200;

/// The sections of the Monitor page `open_monitor` opens on.
pub const MONITOR_SECTIONS: [&str; 5] = ["operations", "slow-queries", "stats", "replication", "sharding"];

/// `the filter { a: 1 }, sort { b: -1 }, projection { c: 1 }`, as the texts were given.
#[must_use]
pub fn query_words(query: &QueryArgs) -> String {
    let text = &query.text;
    let mut words = vec![format!("the filter {}", if text.filter.is_empty() { "{}" } else { &text.filter })];
    if !text.sort.is_empty() {
        words.push(format!("sort {}", text.sort));
    }
    if !text.projection.is_empty() {
        words.push(format!("projection {}", text.projection));
    }
    words.join(", ")
}

fn is_view(target: &CollectionArgs) -> bool {
    target.entry.get("type").and_then(Json::as_str) == Some("view")
}

fn shows_of(target: &CollectionArgs) -> TabShows {
    collection_shows(&target.connection.saved.id, &target.database, &target.collection, is_view(target))
}

/// The app action that puts a query in a collection tab (`saved-query.run`'s step).
const LOAD_ACTION: &str = "saved-query.load";

/// A collection tab already open is given the query too, as a saved query is run (`saved-query.load`): its filter,
/// sort and projection replaced, its **Collation** and **Hint** emptied, and run, so that what runs is the query the AI
/// gave (`query.find-options`). A tab opened anew starts from the memory it is opened with.
fn load_into_open_tab(session: &mut ToolSession<'_>, target: &CollectionArgs, query: &QueryArgs) -> ToolResult<()> {
    let Some(tab) = same_tab(&session.context.state, &shows_of(target)) else {
        return Ok(());
    };
    let find = FindText::new(&query.text.filter, &query.text.sort, &query.text.projection);
    let args = json!({
        "connection": target.connection.saved.id.as_str(),
        "database": target.database,
        "collection": target.collection,
        "tab": tab.id.as_str(),
        "query": query_json(&QueryText::Find(find)),
    });
    session.app(LOAD_ACTION, args)?;
    Ok(())
}

fn open_query(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let query = query_args(session)?;
    let target = collection_args(session)?;
    load_into_open_tab(session, &target, &query)?;
    let opening = TabOpening {
        section: Some("documents".to_owned()),
        memory: Some(query_memory(&query.text.filter, &query.text.sort, &query.text.projection)),
        ..TabOpening::of(shows_of(&target))
    };
    let sentence = format!(
        "Opened {}.{} on {} with {}.",
        target.database,
        target.collection,
        target.connection.saved.name,
        query_words(&query)
    );
    open_tab(session, &opening, &sentence)
}

#[allow(clippy::cast_precision_loss)]
fn open_aggregation(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let pipeline = pipeline_arg(session)?;
    let target = collection_args(session)?;
    let opening = TabOpening {
        section: Some("documents".to_owned()),
        memory: Some(pipeline_memory(&pipeline.stages)),
        ..TabOpening::of(shows_of(&target))
    };
    let sentence = format!(
        "Opened {}.{} on {} in Aggregate mode with {}: {}.",
        target.database,
        target.collection,
        target.connection.saved.name,
        counted(pipeline.names.len() as f64, "stage", None),
        pipeline.names.join(", ")
    );
    open_tab(session, &opening, &sentence)
}

#[allow(clippy::cast_precision_loss)]
fn open_explain(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let mut has_query = false;
    for key in ["filter", "sort", "projection"] {
        if string_arg(session.args, key)?.is_some() {
            has_query = true;
            break;
        }
    }
    let has_pipeline = string_arg(session.args, "pipeline")?.is_some();
    if has_query && has_pipeline {
        return Err(problem("Give either filter/sort/projection or pipeline, not both."));
    }
    let pipeline = if has_pipeline { Some(pipeline_arg(session)?) } else { None };
    let query = if has_pipeline { None } else { Some(query_args(session)?) };
    let target = collection_args(session)?;
    let shows = shows_of(&target);
    let place = format!("{}.{} on {}", target.database, target.collection, target.connection.saved.name);
    if let Some(pipeline) = pipeline {
        let opening = TabOpening {
            section: Some("explain".to_owned()),
            memory: Some(pipeline_memory(&pipeline.stages)),
            ..TabOpening::of(shows)
        };
        let sentence = format!(
            "Opened {place} in Aggregate mode with {} ({}) and its explain plan.",
            counted(pipeline.names.len() as f64, "stage", None),
            pipeline.names.join(", ")
        );
        return open_tab(session, &opening, &sentence);
    }
    if let Some(query) = &query {
        load_into_open_tab(session, &target, query)?;
    }
    let memory = query.as_ref().map_or_else(
        || query_memory("", "", ""),
        |query| query_memory(&query.text.filter, &query.text.sort, &query.text.projection),
    );
    let words = query.as_ref().map_or_else(|| "the filter {}".to_owned(), query_words);
    let opening = TabOpening { section: Some("explain".to_owned()), memory: Some(memory), ..TabOpening::of(shows) };
    open_tab(session, &opening, &format!("Opened {place} with {words} and its explain plan."))
}

/// The source between the slashes of `/…/flags`, as `/^\/(.*)\/[a-z]*$/su` replaced with `$1` gives it.
fn regex_source(text: &str) -> &str {
    let Some(last) = text.rfind('/') else {
        return text;
    };
    let flags = text.get(last + 1..).unwrap_or_default();
    if last == 0 || !text.starts_with('/') || !flags.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return text;
    }
    text.get(1..last).unwrap_or(text)
}

/// The mark of a group that can match in more than one way, as the groups around it see it.
const VARIABLE_MARK: char = '\u{0}';

/// The text of a regular expression with each escape (`\` and the character after it, a line break excepted) and
/// each character class (`[…]`) written as one `x`, as `/\\./g` then `/\[[^\]]*\]/g` replaced with `x` give it.
fn single_characters(source: &str) -> Vec<char> {
    let characters: Vec<char> = source.chars().collect();
    let mut escaped = Vec::with_capacity(characters.len());
    let mut at = 0;
    while let Some(character) = characters.get(at) {
        let next = characters.get(at + 1);
        if *character == '\\' && next.is_some_and(|next| !matches!(next, '\n' | '\r' | '\u{2028}' | '\u{2029}')) {
            escaped.push('x');
            at += 2;
        } else {
            escaped.push(*character);
            at += 1;
        }
    }
    let mut written = Vec::with_capacity(escaped.len());
    let mut at = 0;
    while let Some(character) = escaped.get(at) {
        let close = (*character == '[')
            .then(|| escaped.get(at + 1..).and_then(|rest| rest.iter().position(|each| *each == ']')))
            .flatten();
        if let Some(close) = close {
            written.push('x');
            at += close + 2;
        } else {
            written.push(*character);
            at += 1;
        }
    }
    written
}

/// The length of the quantifier `[*+?]` or `\{\d*,?\d*\}` at the start of a text; 0 when there is none.
fn quantifier_length(text: &[char]) -> usize {
    match text.first() {
        Some('*' | '+' | '?') => 1,
        Some('{') => {
            let digits = |from: usize| text.iter().skip(from).take_while(|each| each.is_ascii_digit()).count();
            let mut at = 1 + digits(1);
            if text.get(at) == Some(&',') {
                at += 1;
                at += digits(at);
            }
            if text.get(at) == Some(&'}') { at + 1 } else { 0 }
        }
        _ => 0,
    }
}

/// Whether the inside of a group can match in more than one way: `/[*+|\u0000]|\{\d*,\d*\}/`.
fn is_variable(inside: &[char]) -> bool {
    inside.iter().enumerate().any(|(at, each)| match *each {
        '*' | '+' | '|' | VARIABLE_MARK => true,
        '{' => {
            let rest = inside.get(at + 1..).unwrap_or_default();
            let first = rest.iter().take_while(|each| each.is_ascii_digit()).count();
            let after = rest.get(first + 1..).unwrap_or_default();
            let second = after.iter().take_while(|each| each.is_ascii_digit()).count();
            rest.get(first) == Some(&',') && after.get(second) == Some(&'}')
        }
        _ => false,
    })
}

/// Why `open_search` does not take a regular expression, when it does not: longer than [`SEARCH_REGEX_MAX`]
/// characters, or repeating a group that repeats in itself or has alternatives (`(a+)+`, `(\w*)*`, `(a|ab)+`), which a
/// backtracking search can take minutes to match on one long string. It reads the text only: it also refuses what has
/// that form when it would be harmless, and is no proof for the others. Ported from Mongoster 0.11.0's
/// `src/mcpTools.ts › slowRegex`.
#[must_use]
pub fn slow_regex(source: &str) -> Option<String> {
    if utf16_length(source) > SEARCH_REGEX_MAX {
        return Some(format!("The regular expression is longer than {SEARCH_REGEX_MAX} characters."));
    }
    // Escapes and character classes are single characters here. Groups are taken from the innermost.
    let mut text = single_characters(source);
    loop {
        let open = text.iter().enumerate().find_map(|(at, each)| {
            if *each != '(' {
                return None;
            }
            let rest = text.get(at + 1..).unwrap_or_default();
            let close = rest.iter().position(|each| *each == '(' || *each == ')')?;
            (rest.get(close) == Some(&')')).then_some((at, at + 1 + close))
        });
        let (open, close) = open?;
        let inside = text.get(open + 1..close).unwrap_or_default();
        let after = text.get(close + 1..).unwrap_or_default();
        let length = quantifier_length(after);
        let quantifier: String = after.iter().take(length).collect();
        let variable = is_variable(inside);
        let repeated = length > 0 && quantifier != "?" && quantifier != "{1}";
        if variable && repeated {
            return Some(
                "The regular expression repeats a group that repeats in itself or has alternatives (as in (a+)+ or (a|ab)+): it could take very long on a long text. Write it without that, or search a plain text."
                    .to_owned(),
            );
        }
        // What the groups around it see of this one: a mark when it can match in more than one way.
        let mark = if variable || repeated { VARIABLE_MARK } else { 'x' };
        text.splice(open..close + 1 + length, [mark]);
    }
}

fn checked_regex(text: &str) -> ToolResult<()> {
    let source = regex_source(text);
    let regex = JsRegExp { source: source.to_owned(), flags: "u".to_owned() };
    // The pattern the AI wrote cannot be read: the sentence says why, nothing opens.
    regex.compiled().map_err(|message| problem(format!("Invalid regular expression: {message}")))?;
    slow_regex(source).map_or(Ok(()), |slow| Err(problem(slow)))
}

fn check_collection(session: &mut ToolSession<'_>, place: &DatabaseAndCollection) -> ToolResult<()> {
    if place.database.is_some() && place.collection.is_some() {
        collection_args(session)?;
    }
    Ok(())
}

fn where_json(place: &DatabaseAndCollection, into: &mut JsonObject) {
    if let Some(database) = &place.database {
        into.insert("database".to_owned(), Json::String(database.clone()));
    }
    if let Some(collection) = &place.collection {
        into.insert("collection".to_owned(), Json::String(collection.clone()));
    }
}

fn open_search(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let place = database_and_collection(session.args)?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let text = required_arg(session.args, "text")?;
    let regex = bool_arg(session.args, "regex", false)?;
    if regex {
        checked_regex(&text)?;
    }
    // Every document only of one collection: of a database or a connection, a number of them per collection.
    let otherwise = if place.collection.is_some() { 0.0 } else { SEARCH_DEFAULT_LIMIT };
    let limit = int_arg(session.args, "limit", [otherwise, 0.0, MAX_SAFE_INTEGER])?;
    #[allow(clippy::float_cmp)]
    if !SEARCH_LIMITS.contains(&limit) {
        let limits: Vec<String> = SEARCH_LIMITS.iter().map(|each| js_number_text(*each)).collect();
        return Err(problem(format!("limit must be one of {}.", limits.join(", "))));
    }
    #[allow(clippy::float_cmp)]
    if limit == 0.0 && place.collection.is_none() {
        return Err(problem(
            "limit 0 (every document) needs a collection: on a database or a connection, give 1000, 10000 or 100000.",
        ));
    }
    check_collection(session, &place)?;
    let scope = match (&place.database, &place.collection) {
        (database, None) => database.clone().unwrap_or_else(|| "every database".to_owned()),
        (database, Some(collection)) => format!("{}.{collection}", database.as_deref().unwrap_or("")),
    };
    let mut start = JsonObject::new();
    start.insert("text".to_owned(), Json::String(text.clone()));
    start.insert("mode".to_owned(), json!(if regex { "regex" } else { "text" }));
    start.insert("matchCase".to_owned(), Json::Bool(bool_arg(session.args, "matchCase", false)?));
    start.insert("fieldNames".to_owned(), Json::Bool(bool_arg(session.args, "fieldNames", false)?));
    start.insert("views".to_owned(), Json::Bool(bool_arg(session.args, "views", false)?));
    start.insert("limit".to_owned(), js_number(limit));
    where_json(&place, &mut start);
    let opening = TabOpening {
        start: Some(Json::Object(start)),
        ..TabOpening::of(connection_page_shows(&connection.saved.id, "search"))
    };
    let sentence = format!(
        "Opened the search for {} in {scope} on {}. The results appear in Datardo's Search documents page.",
        json_quoted(&text),
        connection.saved.name
    );
    open_tab(session, &opening, &sentence)
}

fn open_watch(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let place = database_and_collection(session.args)?;
    let connection = tool_connection(session, EngineName::Mongodb)?;
    check_collection(session, &place)?;
    let mut hello = JsonObject::new();
    hello.insert("hello".to_owned(), json!(1));
    let replies = session.send(vec![mongo_command(&MongoPlace::database(&connection.saved.id, "admin"), hello)])?;
    let reply = record_of(Some(reply_at(&replies, 0)));
    let standalone = text_in(reply.get("setName")).is_none() && text_in(reply.get("msg")) != Some("isdbgrid");
    let scope = match (&place.database, &place.collection) {
        (database, None) => database.clone().unwrap_or_default(),
        (database, Some(collection)) => format!("{}.{collection}", database.as_deref().unwrap_or("")),
    };
    let on =
        if scope.is_empty() { connection.saved.name.clone() } else { format!("{scope} of {}", connection.saved.name) };
    let sentence = format!("Opened the Watch changes page on {on}.");
    let mut shows = connection_page_shows(&connection.saved.id, "watch");
    if let (TabShows::Page { database, .. }, Some(asked)) = (&mut shows, &place.database) {
        *database = Some(asked.clone());
    }
    let mut start = JsonObject::new();
    where_json(&place, &mut start);
    let opening = TabOpening { start: Some(Json::Object(start)), ..TabOpening::of(shows) };
    let sentence = if standalone {
        format!(
            "{sentence} The server is a standalone: change streams need a replica set or a sharded cluster, so the page shows an error."
        )
    } else {
        sentence
    };
    open_tab(session, &opening, &sentence)
}

fn open_monitor(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Mongodb)?;
    let section = one_of_arg(session.args, "section", &MONITOR_SECTIONS)?;
    let on = section.map_or_else(String::new, |section| format!(" on {section}"));
    let opening = TabOpening {
        section: section.map(str::to_owned),
        ..TabOpening::of(connection_page_shows(&connection.saved.id, "monitor"))
    };
    open_tab(session, &opening, &format!("Opened the Monitor page of {}{on}.", connection.saved.name))
}

fn open_history(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let reply = record_of(session.app(MCP_ACTIONS.undo_history, json!({ "limit": 0 }))?.as_ref());
    let total = reply.get("total").and_then(Json::as_f64).unwrap_or(0.0);
    let on = setting(&session.context.state.settings, "datardo.undo.enabled")?.as_bool() == Some(true);
    let state = if on { "the history is on" } else { "the history is off, new writes are not recorded" };
    let shows = TabShows::App { page: "undo".to_owned(), edits: None, engine: None, folder: None };
    let sentence = format!("Opened the Undo history page ({} recorded; {state}).", counted(total, "write", None));
    open_tab(session, &TabOpening::of(shows), &sentence)
}

fn mongo_target() -> Vec<(&'static str, PropertySchema)> {
    vec![("connection", connection_prop()), ("database", database_prop()), ("collection", collection_prop())]
}

fn with(
    mut properties: Vec<(&'static str, PropertySchema)>,
    more: Vec<(&'static str, PropertySchema)>,
) -> Vec<(&'static str, PropertySchema)> {
    properties.extend(more);
    properties
}

fn limit_prop() -> PropertySchema {
    PropertySchema {
        kind: PropertyType::Integer,
        allowed: Some(SEARCH_LIMITS.iter().map(|each| js_number(*each)).collect()),
        ..string_prop(
            "Documents read per collection; 0 for all, only with a collection. Default: 0 with a collection, 10000 without.",
        )
    }
}

fn pattern_prop() -> PropertySchema {
    PropertySchema { default: Some(json!("*")), ..string_prop("A glob-style pattern, e.g. orders:*.") }
}

#[allow(clippy::too_many_lines)]
fn declarations() -> Vec<ToolDeclaration> {
    vec![
        ToolDeclaration {
            name: "open_query",
            title: "Open a query in Datardo".to_owned(),
            description: "Opens the collection's tab in Datardo with the filter, sort and projection filled in and run, so the user sees the documents in Datardo's table.".to_owned(),
            properties: with(mongo_target(), vec![("filter", filter_prop()), ("sort", sort_prop()), ("projection", projection_prop())]),
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: open_query,
        },
        ToolDeclaration {
            name: "open_aggregation",
            title: "Open an aggregation in Datardo".to_owned(),
            description: "Opens the collection's tab in Aggregate mode with the pipeline's stages, and runs it, so the user sees and can edit each stage.".to_owned(),
            properties: with(mongo_target(), vec![("pipeline", pipeline_prop())]),
            required: vec!["connection", "database", "collection", "pipeline"],
            reads_data: false,
            run: open_aggregation,
        },
        ToolDeclaration {
            name: "open_search",
            title: "Search every field in Datardo".to_owned(),
            description: "Opens Datardo's Search documents page and starts searching a text in any field of the documents of a whole connection, a database or one collection. The user sees the results there.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", string_prop("Limit the search to this database.")),
                ("collection", string_prop("Limit the search to this collection (needs database).")),
                ("text", string_prop("Text, id, number or date to find; a regular expression when regex is true.")),
                ("regex", boolean_prop(false, None)),
                ("matchCase", boolean_prop(false, None)),
                ("fieldNames", boolean_prop(false, Some("Also match field names."))),
                ("views", boolean_prop(false, Some("Also search views."))),
                ("limit", limit_prop()),
            ],
            required: vec!["connection", "text"],
            reads_data: false,
            run: open_search,
        },
        ToolDeclaration {
            name: "open_watch",
            title: "Open the Watch changes page".to_owned(),
            description: "Opens the Watch changes page on a collection, a database or the whole deployment, so the user sees the writes as they happen.".to_owned(),
            properties: mongo_target(),
            required: vec!["connection"],
            reads_data: false,
            run: open_watch,
        },
        ToolDeclaration {
            name: "open_monitor",
            title: "Open the Monitor page".to_owned(),
            description: "Opens the Monitor page of a connection on a section: operations, slow queries, statistics, replication or sharding.".to_owned(),
            properties: vec![("connection", connection_prop()), ("section", names_prop(&MONITOR_SECTIONS, "The section to show."))],
            required: vec!["connection"],
            reads_data: false,
            run: open_monitor,
        },
        ToolDeclaration {
            name: "open_explain",
            title: "Open the explain plan of a query".to_owned(),
            description: "Opens the collection's tab with the query or the pipeline, on its Explain section.".to_owned(),
            properties: with(
                mongo_target(),
                vec![
                    ("filter", filter_prop()),
                    ("sort", sort_prop()),
                    ("projection", projection_prop()),
                    ("pipeline", pipeline_prop()),
                ],
            ),
            required: vec!["connection", "database", "collection"],
            reads_data: false,
            run: open_explain,
        },
        ToolDeclaration {
            name: "open_history",
            title: "Open the undo history".to_owned(),
            description: "Opens Datardo's Undo history page, where the user sees and undoes the writes made from Datardo.".to_owned(),
            properties: vec![],
            required: vec![],
            reads_data: false,
            run: open_history,
        },
        ToolDeclaration {
            name: "redis_open_keys",
            title: "Open the keys of a Redis database".to_owned(),
            description: "Opens the keys tab of a Redis database with a pattern and a type filter; the tab scans and shows the keys to the user.".to_owned(),
            properties: vec![
                ("connection", connection_prop()),
                ("database", redis_database_prop()),
                ("pattern", pattern_prop()),
                ("type", names_prop(&KNOWN_TYPES, "Only the keys of this type.")),
            ],
            required: vec!["connection"],
            reads_data: false,
            run: open_keys,
        },
        ToolDeclaration {
            name: "redis_open_key",
            title: "Open a Redis key".to_owned(),
            description: "Opens the tab of one key, where the user sees and edits its value.".to_owned(),
            properties: vec![("connection", connection_prop()), ("database", redis_database_prop()), ("key", key_prop())],
            required: vec!["connection", "key"],
            reads_data: false,
            run: open_key,
        },
        ToolDeclaration {
            name: "redis_open_server",
            title: "Open the Server page of Redis".to_owned(),
            description: "Opens the Server page of a Redis connection on a section: overview, clients, slow-log, memory, replication, configuration.".to_owned(),
            properties: vec![("connection", connection_prop()), ("section", names_prop(&server_section_names(), "The section to show."))],
            required: vec!["connection"],
            reads_data: false,
            run: open_server,
        },
    ]
}

/// The step of a call of a tool of this group.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn step(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step_in(&declarations(), context, call)
}

/// The tools of this group.
#[must_use]
pub fn group() -> ToolGroupOf {
    group_of(ToolGroup::TabTools, &declarations(), step)
}

/// Feature: mcp.tab-tools — what the tool of a call sends next, given the replies so far, or its end.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn request(context: &Context, call: &ToolCall) -> Result<ToolStep, Failure> {
    step(context, call)
}

/// Feature: mcp.tab-tools — the sentence once the tab opened; `None` before.
///
/// # Errors
/// The failure of a run that is not the tool's own sentence.
pub fn parse(context: &Context, call: &ToolCall) -> Result<Option<ToolEnd>, Failure> {
    Ok(end_of(&request(context, call)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    mod mcp_tab_tools {
        use super::super::*;
        use crate::mcp::all_tools;
        use crate::mcp::testing::{
            Driven, Replies, StateOptions, answer_of, bytes, drive, failed, failure_of, hello, mcp_state, name_of,
            prod, tool_step,
        };
        use datardo_shared::engine_request::MongoRequest;

        const PIPELINE: &str = "[ { $match: { status: \"paid\" } }, { $group: { _id: \"$city\", n: { $sum: 1 } } } ]";

        fn shop_orders(more: Json) -> Json {
            let mut args = json!({ "connection": "Local", "database": "shop", "collection": "orders" });
            if let (Some(args), Some(more)) = (args.as_object_mut(), more.as_object()) {
                args.extend(more.clone());
            }
            args
        }

        fn mongo(kind: &'static str) -> impl Fn(&MongoRequest) -> Option<Json> {
            move |request| {
                if request.method == "listCollections" {
                    let name = request.arguments.first().and_then(|first| first.get("name")).and_then(Json::as_str);
                    return Some(if name == Some("orders") {
                        json!([{ "name": "orders", "type": "collection", "options": {} }])
                    } else {
                        json!([])
                    });
                }
                Some(if name_of(request) == "runCommand:hello" {
                    hello(kind)
                } else {
                    failed(&format!("unexpected {}", name_of(request)), None)
                })
            }
        }

        fn opened() -> Replies<'static> {
            Replies::app(|_, _| Some(json!({ "hidden": false })))
        }

        fn mongo_opened(kind: &'static str) -> Replies<'static> {
            Replies { mongo: Some(Box::new(mongo(kind))), ..opened() }
        }

        fn redis_opened(reply: &'static str) -> Replies<'static> {
            Replies { redis: Some(Box::new(move |_, _| Some(bytes(reply)))), ..opened() }
        }

        fn run(tool: &str, args: Json, replies: &Replies<'_>) -> Driven {
            drive(tool_step, tool, args, replies, mcp_state(StateOptions::default()))
        }

        fn intent_of(driven: &Driven) -> Json {
            driven
                .apps
                .iter()
                .find(|each| each.action == "mcp.open-tab")
                .and_then(|open| open.args.get("intent").cloned())
                .unwrap_or_else(|| json!({}))
        }

        /// The state with a collection tab of shop.orders open, its query bar holding a collation and a hint.
        fn orders_open() -> datardo_shared::state::AppState {
            let mut state = mcp_state(StateOptions::default());
            let local = state.connections.saved[0].saved.id.clone();
            let kept = "{\"mode\":\"find\",\"texts\":{\"filter\":\"\",\"collation\":\"{ locale: \\\"it\\\" }\",\"hint\":\"status_1\"}}";
            state.tabs.tabs.push(datardo_shared::state::tabs::Tab {
                id: datardo_shared::ids::TabId::from("t-orders"),
                shows: collection_shows(&local, "shop", "orders", false),
                section: None,
                memory: Some(datardo_shared::state::tabs::TabMemory {
                    query: Some(kept.to_owned()),
                    ..datardo_shared::state::tabs::TabMemory::default()
                }),
                last_active: 1.0,
                loaded: true,
                unsaved: None,
                draft: None,
            });
            state
        }

        #[test]
        fn opens_a_query_and_its_explain_with_collation_and_hint_empty_also_in_a_tab_already_open() {
            let args = shop_orders(json!({ "filter": "{ a: 1 }" }));
            // A tab opened anew starts from its memory, whose collation and hint are empty.
            let fresh = run("open_query", args.clone(), &mongo_opened("primary"));
            assert!(fresh.apps.iter().all(|each| each.action != "saved-query.load"));
            let memory = intent_of(&fresh)["args"]["memory"]["query"].as_str().unwrap().to_owned();
            assert!(!memory.contains("collation") || memory.contains("\"collation\":\"\""), "{memory}");
            // A tab already open is given the query as a saved query is run: no collation, no hint.
            for tool in ["open_query", "open_explain"] {
                let driven = drive(tool_step, tool, args.clone(), &mongo_opened("primary"), orders_open());
                let load = driven.apps.iter().find(|each| each.action == "saved-query.load").unwrap();
                assert_eq!(load.args["tab"], json!("t-orders"));
                assert_eq!(load.args["query"]["kind"], json!("find"));
                assert_eq!(load.args["query"]["filter"], json!("{ a: 1 }"));
                assert!(load.args["query"].get("collation").is_none() && load.args["query"].get("hint").is_none());
                assert_eq!(intent_of(&driven)["feature"], json!("tab.open"));
            }
            // A pipeline goes to the pipeline editor; nothing is loaded in the query bar.
            let pipeline = shop_orders(json!({ "pipeline": PIPELINE }));
            let driven = drive(tool_step, "open_explain", pipeline, &mongo_opened("primary"), orders_open());
            assert!(driven.apps.iter().all(|each| each.action != "saved-query.load"));
        }

        #[test]
        fn opens_a_query_and_says_what_it_opened() {
            let args = shop_orders(json!({ "filter": "{ a: 1 }", "sort": "{ b: -1 }" }));
            let driven = run("open_query", args, &mongo_opened("primary"));
            assert_eq!(answer_of(&driven), "Opened shop.orders on Local with the filter { a: 1 }, sort { b: -1 }.");
            let intent = intent_of(&driven);
            assert_eq!(intent["feature"], json!("tab.open"));
            let shows = &intent["args"]["shows"];
            assert_eq!(shows["kind"], json!("collection"));
            assert_eq!(shows["database"], json!("shop"));
            assert_eq!(shows["collection"], json!("orders"));
            assert_eq!(intent["args"]["background"], json!(false));
        }

        #[test]
        fn opens_an_aggregation_with_its_stages() {
            let args = shop_orders(json!({ "pipeline": PIPELINE }));
            assert_eq!(
                answer_of(&run("open_aggregation", args, &mongo_opened("primary"))),
                "Opened shop.orders on Local in Aggregate mode with 2 stages: $match, $group."
            );
        }

        #[test]
        fn refuses_a_collection_that_does_not_exist_and_out_before_anything_opens() {
            let missing = run("open_query", shop_orders(json!({ "collection": "nope" })), &mongo_opened("primary"));
            assert!(failure_of(&missing).contains("nope"));
            assert!(missing.apps.is_empty());
            let args = shop_orders(json!({ "pipeline": "[ { $out: \"x\" } ]" }));
            let out = run("open_aggregation", args, &mongo_opened("primary"));
            assert_eq!(failure_of(&out), "$out writes to the database: Datardo's MCP server only reads.");
            assert!(out.apps.is_empty());
        }

        #[test]
        fn opens_an_explain_of_a_pipeline_and_refuses_a_pipeline_with_a_filter() {
            let args = shop_orders(json!({ "pipeline": PIPELINE }));
            assert_eq!(
                answer_of(&run("open_explain", args, &mongo_opened("primary"))),
                "Opened shop.orders on Local in Aggregate mode with 2 stages ($match, $group) and its explain plan."
            );
            let args = shop_orders(json!({ "filter": "{ a: 1 }", "sort": "{ b: -1 }" }));
            assert_eq!(
                answer_of(&run("open_explain", args, &mongo_opened("primary"))),
                "Opened shop.orders on Local with the filter { a: 1 }, sort { b: -1 } and its explain plan."
            );
            let args = shop_orders(json!({ "pipeline": PIPELINE, "filter": "{ a: 1 }" }));
            assert_eq!(
                failure_of(&run("open_explain", args, &Replies::default())),
                "Give either filter/sort/projection or pipeline, not both."
            );
        }

        #[test]
        fn opens_a_search_and_refuses_a_collection_without_database_a_bad_regex_and_a_limit_not_in_the_list() {
            assert_eq!(
                answer_of(&run("open_search", json!({ "connection": "Local", "text": "ada" }), &opened())),
                "Opened the search for \"ada\" in every database on Local. The results appear in Datardo's Search documents page."
            );
            let args = json!({ "connection": "Local", "text": "ada", "collection": "orders" });
            assert_eq!(failure_of(&run("open_search", args, &Replies::default())), "collection needs database.");
            let args = json!({ "connection": "Local", "text": "(", "regex": true });
            let regex = failure_of(&run("open_search", args, &Replies::default()));
            assert!(regex.starts_with("Invalid regular expression: "), "{regex}");
            let args = json!({ "connection": "Local", "text": "ada", "limit": 5 });
            assert_eq!(
                failure_of(&run("open_search", args, &Replies::default())),
                "limit must be one of 0, 1000, 10000, 100000."
            );
        }

        fn search_limit(driven: &Driven) -> Json {
            intent_of(driven)["args"]["start"]["limit"].clone()
        }

        #[test]
        fn reads_every_document_only_of_one_collection_in_a_search() {
            let args = json!({ "connection": "Local", "text": "ada", "limit": 0 });
            let driven = run("open_search", args, &opened());
            assert_eq!(
                failure_of(&driven),
                "limit 0 (every document) needs a collection: on a database or a connection, give 1000, 10000 or 100000."
            );
            assert!(driven.apps.is_empty());
            let args = json!({ "connection": "Local", "database": "shop", "text": "ada", "limit": "0" });
            assert!(failure_of(&run("open_search", args, &opened())).starts_with("limit 0 (every document)"));
            let every_database = run("open_search", json!({ "connection": "Local", "text": "ada" }), &opened());
            assert_eq!(search_limit(&every_database), json!(10_000));
            let shop =
                run("open_search", json!({ "connection": "Local", "database": "shop", "text": "ada" }), &opened());
            assert_eq!(search_limit(&shop), json!(10_000));
            let args = json!({ "connection": "Local", "database": "shop", "text": "ada", "limit": 100_000 });
            assert_eq!(search_limit(&run("open_search", args, &opened())), json!(100_000));
            let args = json!({ "connection": "Local", "database": "shop", "collection": "orders", "text": "ada" });
            let orders = run("open_search", args, &mongo_opened("primary"));
            assert_eq!(
                answer_of(&orders),
                "Opened the search for \"ada\" in shop.orders on Local. The results appear in Datardo's Search documents page."
            );
            assert_eq!(search_limit(&orders), json!(0));
        }

        #[test]
        fn refuses_a_regular_expression_longer_than_200_characters_or_that_repeats_a_group_that_repeats() {
            let slow = "The regular expression repeats a group that repeats in itself or has alternatives (as in (a+)+ or (a|ab)+): it could take very long on a long text. Write it without that, or search a plain text.";
            for refused in ["(a+)+$", "(\\w*)*x", "(a|ab)+c", "((a+)b)+", "(.*a){20}", "(?:x+)*", "([a-z]+)+"] {
                assert_eq!(slow_regex(refused).as_deref(), Some(slow), "{refused}");
                let args = json!({ "connection": "Local", "text": format!("/{refused}/i"), "regex": true });
                let driven = run("open_search", args, &opened());
                assert_eq!(failure_of(&driven), slow, "{refused}");
                assert!(driven.apps.is_empty());
                let args = json!({ "connection": "Local", "text": refused, "regex": true });
                assert_eq!(failure_of(&run("open_search", args, &opened())), slow, "{refused}");
            }
            for taken in
                ["^abc$", "order-\\d+", "(foo)?bar", "\\(a+\\)+", "[(a+)]+", "a+b*c{2,5}", "(ab)+", "^(GET|POST) /api"]
            {
                assert_eq!(slow_regex(taken), None, "{taken}");
                let args = json!({ "connection": "Local", "text": taken, "regex": true });
                assert!(answer_of(&run("open_search", args, &opened())).starts_with("Opened the search"), "{taken}");
            }
            let long = "a".repeat(201);
            let args = json!({ "connection": "Local", "text": long, "regex": true });
            let driven = run("open_search", args, &opened());
            assert_eq!(failure_of(&driven), "The regular expression is longer than 200 characters.");
            assert!(driven.apps.is_empty());
            assert_eq!(slow_regex(&"a".repeat(200)), None);
            let args = json!({ "connection": "Local", "text": "(a+)+", "regex": false });
            assert!(answer_of(&run("open_search", args, &opened())).starts_with("Opened the search"));
        }

        #[test]
        fn opens_the_watch_changes_page_also_on_a_standalone_server() {
            assert_eq!(
                answer_of(&run("open_watch", shop_orders(json!({})), &mongo_opened("primary"))),
                "Opened the Watch changes page on shop.orders of Local."
            );
            assert_eq!(
                answer_of(&run("open_watch", shop_orders(json!({})), &mongo_opened("standalone"))),
                "Opened the Watch changes page on shop.orders of Local. The server is a standalone: change streams need a replica set or a sharded cluster, so the page shows an error."
            );
        }

        #[test]
        fn opens_the_monitor_page_on_a_section_and_refuses_an_unknown_one() {
            let state = || mcp_state(StateOptions { connections: Some(vec![prod()]), ..StateOptions::default() });
            let args = json!({ "connection": "Prod", "section": "slow-queries" });
            assert_eq!(
                answer_of(&drive(tool_step, "open_monitor", args, &opened(), state())),
                "Opened the Monitor page of Prod on slow-queries."
            );
            let args = json!({ "connection": "Prod", "section": "locks" });
            assert_eq!(
                failure_of(&drive(tool_step, "open_monitor", args, &opened(), state())),
                "section must be one of operations, slow-queries, stats, replication, sharding."
            );
        }

        #[test]
        fn opens_the_undo_history_page() {
            let replies = Replies::app(|action, _| {
                Some(if action == "mcp.undo-history" {
                    json!({ "total": 1, "entries": [] })
                } else {
                    json!({ "hidden": false })
                })
            });
            let settings = Some(json!({ "datardo.undo.enabled": false }));
            let state = mcp_state(StateOptions { settings, ..StateOptions::default() });
            let driven = drive(tool_step, "open_history", json!({}), &replies, state);
            assert_eq!(
                answer_of(&driven),
                "Opened the Undo history page (1 write recorded; the history is off, new writes are not recorded)."
            );
        }

        #[test]
        fn opens_the_keys_tab_which_scans_by_itself_and_returns_no_key() {
            let args = json!({ "connection": "Cache local", "pattern": "orders:*", "type": "hash" });
            let driven = run("redis_open_keys", args, &opened());
            assert_eq!(
                answer_of(&driven),
                "Opened the keys of db0 on Cache local with the pattern orders:* (type hash)."
            );
            assert!(driven.sent.is_empty());
            let args = &intent_of(&driven)["args"];
            assert_eq!(args["shows"]["kind"], json!("keys"));
            assert_eq!(args["shows"]["database"], json!(0));
            assert_eq!(args["memory"]["pattern"], json!("orders:*"));
            assert_eq!(args["memory"]["typeFilter"], json!("hash"));
        }

        #[test]
        fn opens_a_key_that_exists_and_refuses_one_that_does_not_opening_nothing() {
            let args = || json!({ "connection": "Cache local", "key": "orders:42" });
            let driven = run("redis_open_key", args(), &redis_opened("hash"));
            assert_eq!(answer_of(&driven), "Opened the key orders:42 of db0 on Cache local.");
            let none = run("redis_open_key", args(), &redis_opened("none"));
            assert_eq!(
                failure_of(&none),
                "The key orders:42 doesn't exist in db0 of Cache local: use redis_scan_keys."
            );
            assert!(none.apps.is_empty());
        }

        #[test]
        fn opens_the_server_page_on_its_six_sections_and_refuses_any_other() {
            for section in ["overview", "clients", "slow-log", "memory", "replication", "configuration"] {
                let args = json!({ "connection": "Cache local", "section": section });
                assert_eq!(
                    answer_of(&run("redis_open_server", args, &opened())),
                    format!("Opened the Server page of Cache local on {section}.")
                );
            }
            let args = json!({ "connection": "Cache local", "section": "keys" });
            assert_eq!(
                failure_of(&run("redis_open_server", args, &opened())),
                "section must be one of overview, clients, slow-log, memory, replication, configuration."
            );
        }

        #[test]
        fn says_when_datardo_s_window_is_hidden_in_the_tray() {
            let hidden = Replies::app(|_, _| Some(json!({ "hidden": true })));
            assert_eq!(
                answer_of(&run("redis_open_server", json!({ "connection": "Cache local" }), &hidden)),
                "Opened the Server page of Cache local. Datardo's window is hidden in the tray: the user sees the tab when they open it."
            );
        }

        #[test]
        fn has_no_tool_that_opens_a_console_or_a_playground() {
            let opens = |name: &str| ["console", "playground", "shell", "eval"].iter().any(|word| name.contains(word));
            assert!(!all_tools().iter().any(|tool| opens(&tool.name)));
        }
    }
}
