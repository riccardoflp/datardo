//! Ported from `src/features/transfer/generate.ts`
//! Feature: transfer.generate
//!
//! Inserts fake documents that look like a collection's, into it or into another collection on any MongoDB
//! connection. The documents are those of `transfer.generate-values`, made batch by batch while the plan runs from a
//! feed (`DocumentsFeed` of kind `generated`): the same analysis, seed and time give the same documents, so the three
//! the confirmation shows are the first three inserted.
//!
//! The folder's modules are declared here: the analysis, its stand-in from a sample, the random draws, the words and
//! the strings.
//!
//! The steps of the Rust core have no place yet for a feed (`crate::transfer::types::fed_plan_step`): [`plan`] gives
//! the plan with its fed step as an engine step, and [`decide`] gives the fed step beside it.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

pub mod analysis;
pub mod draw;
pub mod sample;
pub mod strings;
pub mod words;

use crate::backup::types::{DocumentsFeed, FedStep, FedWork};
use crate::task::types::nothing_to_do;
use crate::transfer::ask::destination::{Asked, Destination, DestinationAsk, ask_destination};
use crate::transfer::generate_values::{GenerateOptions, generate_documents};
use crate::transfer::text::{counted, destination_text, generate_text as text};
use crate::transfer::types::{
    Fed, FedMethod, JsonDocument, Namespace, answer_text, fed_plan_step, fed_step, insert_undo, is_plain_object,
};
use crate::tree::types::{failure_of, is_object, number_of, text_arg};
use analysis::{BsonType, SchemaSummary, is_schema_summary};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, ask,
    need_read, refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{is_js_space, js_number_text, js_trim, string_to_number};
use datardo_shared::json::{Json, js_number, to_json};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use datardo_shared::text_units::{characters, cut_units};
use sample::analyze_sample;
use serde_json::json;

/// The documents a sample analyzes (the card's `$sample`).
pub const SAMPLE_SIZE: u64 = 1000;

/// How long the sample may take, in milliseconds (the card's `maxTimeMS`).
pub const SAMPLE_TIME_LIMIT_MS: u64 = 120_000;

/// The most documents generated at once.
pub const MOST_GENERATED: f64 = 1_000_000.0;

/// The documents the confirmation shows, and the characters each is cut at.
const SHOWN_EXAMPLES: usize = 3;
const LONGEST_EXAMPLE: usize = 400;

/// A separator between digits of a count: white space, `,`, `_` or `'`.
fn is_separator(character: char) -> bool {
    is_js_space(character) || matches!(character, ',' | '_' | '\'')
}

/// The number typed: a whole number from 1 to 1,000,000; spaces, `,`, `_` and `'` between digits are accepted.
#[must_use]
pub fn parse_count(typed: &str) -> Option<f64> {
    let digits = js_trim(typed);
    let mut after_digit = false;
    for character in digits.chars() {
        if character.is_ascii_digit() {
            after_digit = true;
        } else if is_separator(character) && after_digit {
            after_digit = false;
        } else {
            return None;
        }
    }
    if !after_digit {
        return None;
    }
    let count = string_to_number(&digits.chars().filter(|character| !is_separator(*character)).collect::<String>());
    (1.0..=MOST_GENERATED).contains(&count).then_some(count)
}

/// What is imitated: its JSON as given, the analysis, and the filter it was made with.
struct Imitated {
    json: Json,
    analysis: SchemaSummary,
    filter: String,
}

/// An analysis given, read; a failure when it is one only by its `sampled` and `fields`.
fn summary_of(value: &Json) -> Decided<SchemaSummary> {
    serde_json::from_value(value.clone()).map_err(Failure::from)
}

/// What is imitated: the analysis shown in the Schema section with its filter, or that of a sample read now.
fn analysis_of(answers: &Answers, on: &Namespace) -> Decided<Result<Imitated, Outcome>> {
    let args = answers.get("args").filter(|args| is_plain_object(args));
    if let Some(given) = args.and_then(|args| args.get("analysis")).filter(|given| is_schema_summary(given)) {
        let filter = args.and_then(|args| args.get("filter")).and_then(Json::as_str).unwrap_or_default().to_owned();
        let analysis = summary_of(given)?;
        if analysis.sampled == 0.0 {
            return Ok(Err(refuse("transfer.generate/nothing-to-imitate", text::NOTHING_MATCHES)));
        }
        return Ok(Ok(Imitated { json: given.clone(), analysis, filter }));
    }
    let Some(sample) = answers.get("sample").filter(|sample| is_schema_summary(sample)) else {
        return Ok(Err(need_read("sample", "transfer.generate:sample", to_json(on))));
    };
    let analysis = summary_of(sample)?;
    if analysis.sampled == 0.0 {
        let namespace = format!("{}.{}", on.database, on.collection);
        return Ok(Err(refuse("transfer.generate/nothing-to-imitate", text::nothing_in_collection(&namespace))));
    }
    Ok(Ok(Imitated { json: sample.clone(), analysis, filter: String::new() }))
}

fn question(title: String, question_text: Option<String>, field: Field) -> Outcome {
    ask(Question {
        title,
        text: question_text,
        button: destination_text::NEXT.to_owned(),
        fields: vec![field],
        element: None,
        about: None,
        key: None,
    })
}

/// How many: asked, `100` proposed.
fn count_of(answers: &Answers, analyzed: f64, title: &dyn Fn(&str) -> String) -> Result<f64, Outcome> {
    if let Some(count) = parse_count(&answer_text(answers.get("how-many"))) {
        return Ok(count);
    }
    let step = title(text::HOW_MANY_STEP);
    let rules = vec![TextRule::Pattern {
        pattern: r"^\s*[1-9]\d{0,6}(?:[\s,_']\d{3})*\s*$".to_owned(),
        message: text::WHOLE_NUMBER.to_owned(),
    }];
    let field = TextField {
        key: "how-many".to_owned(),
        label: step.clone(),
        default: Some("100".to_owned()),
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    };
    Err(question(step, Some(text::how_many_prompt(analyzed)), Field::Text(field)))
}

/// Whether the source can be written to: not a view, not on a read-only connection.
fn writable(answers: &Answers, read_only: bool, source: &Namespace) -> Result<bool, Outcome> {
    if read_only {
        return Ok(false);
    }
    let Some(contents) = answers.get("contents").filter(|contents| is_object(contents)) else {
        let args = json!({ "connection": source.connection, "database": source.database });
        return Err(need_read("contents", "tree.list-collections", args));
    };
    let is_view = |entry: &Json| {
        is_object(entry)
            && entry.get("name").and_then(Json::as_str) == Some(source.collection.as_str())
            && entry.get("kind").and_then(Json::as_str) == Some("view")
    };
    let entries = contents.get("entries").and_then(Json::as_array);
    Ok(!entries.is_some_and(|entries| entries.iter().any(is_view)))
}

fn choice(value: &str, label: &str, description: Option<&str>) -> Choice {
    Choice {
        value: value.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
        color: None,
        element: None,
    }
}

/// The destination: this collection, or another one asked as a copy asks it.
fn destination_of(
    context: &Context,
    source: &Namespace,
    answers: &Answers,
    title: &dyn Fn(&str) -> String,
) -> Result<Destination, Outcome> {
    let connection = saved_connection(&context.state.connections, &source.connection);
    let own = writable(answers, connection.is_none_or(|connection| connection.saved.read_only), source)?;
    let where_ = answers.get("where").and_then(Json::as_str);
    if own && where_ != Some("this") && where_ != Some("another") {
        let step = title(text::DESTINATION_STEP);
        let choices = vec![
            choice("this", text::THIS_COLLECTION, None),
            choice("another", text::ANOTHER_COLLECTION, Some(text::ANOTHER_DESCRIPTION)),
        ];
        let field = PickOne { key: "where".to_owned(), label: step.clone(), choices, default: None };
        return Err(question(step, None, Field::PickOne(field)));
    }
    if own
        && where_ == Some("this")
        && let Some(connection) = connection
    {
        return Ok(Destination {
            namespace: source.clone(),
            view: connection.clone(),
            exists: true,
            same_connection: true,
        });
    }
    let read_only = |name: &str| refuse("transfer.generate/read-only", text::read_only(name));
    let not_connected = |message: &str| refuse("transfer.generate/not-connected", message);
    let how = DestinationAsk {
        title,
        where_: text::WHERE.to_owned(),
        collection_prompt: &text::collection_prompt,
        same_database_name: format!("{}_generated", source.collection),
        view_name: text::VIEW_NAME.to_owned(),
        refuse_source: None,
        read_only: &read_only,
        not_connected: &not_connected,
    };
    match ask_destination(context, source, &how, answers) {
        Asked::Outcome(outcome) => Err(outcome),
        Asked::Destination(destination) => Ok(*destination),
    }
}

/// The seed as typed, and the one generated with.
struct Seed {
    typed: String,
    seed: String,
}

/// The seed: asked once, optional; without one, the one the runner drew, else the time.
fn seed_of(context: &Context, answers: &Answers, title: &dyn Fn(&str) -> String) -> Result<Seed, Outcome> {
    let Some(typed) = answers.get("seed").and_then(Json::as_str) else {
        let step = title(text::SEED_STEP);
        let field = TextField {
            key: "seed".to_owned(),
            label: step.clone(),
            default: None,
            placeholder: Some(text::SEED_EXAMPLE.to_owned()),
            secret: None,
            selection: None,
            rules: None,
        };
        return Err(question(step, Some(text::SEED_PROMPT.to_owned()), Field::Text(field)));
    };
    let typed = js_trim(typed).to_owned();
    let seed = if typed.is_empty() {
        match answers.get("drawnSeed").and_then(Json::as_str) {
            Some(drawn) => drawn.to_owned(),
            None => js_number_text(context.now),
        }
    } else {
        typed.clone()
    };
    Ok(Seed { typed, seed })
}

/// Whether the `_id`s generated count up: an `_id` analyzed as `int` or `long` first.
fn counts_up(analysis: &SchemaSummary) -> bool {
    let type_ = analysis
        .fields
        .iter()
        .find(|field| field.name == "_id")
        .and_then(|field| field.types.first())
        .map(|type_| type_.type_);
    matches!(type_, Some(BsonType::Int | BsonType::Long))
}

fn examples_text(analysis: &SchemaSummary, options: &GenerateOptions, count: usize) -> Decided<String> {
    let documents = generate_documents(analysis, count.min(SHOWN_EXAMPLES), options)?;
    let lines: Vec<String> = documents
        .into_iter()
        .map(|document| {
            let cut = cut_units(&characters(&mongosh_value(&Json::Object(document), WHOLE_VALUE)), LONGEST_EXAMPLE);
            format!("{}{}", cut.text, if cut.more.is_empty() { "" } else { "…" })
        })
        .collect();
    Ok(lines.join("\n"))
}

/// What is generated, from where, into where.
struct Generation {
    source: Namespace,
    source_name: String,
    to: Destination,
    imitated: Imitated,
    count: f64,
    seed: Seed,
    next_id: Option<f64>,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn generate_plan(context: &Context, how: &Generation) -> Decided<(Plan, FedStep)> {
    let Generation { to, imitated, count, .. } = how;
    let count = *count;
    let whole = count as usize;
    let on = &to.namespace;
    let destination =
        if to.same_connection && on.database == how.source.database && on.collection == how.source.collection {
            format!("{}.{}", on.database, on.collection)
        } else {
            format!("{} › {}.{}", to.view.saved.name, on.database, on.collection)
        };
    let options = GenerateOptions { seed: how.seed.seed.clone(), now: context.now, next_id: how.next_id };
    let from = format!("{} › {}.{}", how.source_name, how.source.database, how.source.collection);
    let mut lines = vec![
        text::confirm(count, &destination),
        text::look_like(&text::analyzed(imitated.analysis.sampled, &from, &imitated.filter, &how.seed.typed)),
        examples_text(&imitated.analysis, &options, whole)?,
    ];
    if to.view.saved.publishes_to.is_some() {
        lines.push(text::NOT_PUBLISHED.to_owned());
    }
    let title = text::undo_title(count, &format!("{}.{}", how.source.database, how.source.collection));
    let feed =
        DocumentsFeed::Generated { analysis: imitated.json.clone(), options: to_json(&options), count: whole as u64 };
    let fed = Fed {
        method: FedMethod::InsertMany,
        options: json!({ "ordered": false }).as_object().cloned().unwrap_or_default(),
        from: "generated documents".to_owned(),
        feed,
    };
    let work = FedWork {
        title: text::progress_title(&destination),
        total: Some(whole as u64),
        unit: Some("documents".to_owned()),
        before: None,
    };
    let step = fed_step(on, fed, &context.target, Some(work));
    let plan = Plan {
        title: title.clone(),
        steps: vec![fed_plan_step(step.clone())],
        danger: Danger::Confirm { text: lines.join("\n"), button: text::BUTTON.to_owned() },
        touches: Some(counted(count, "document", None)),
        undo: insert_undo(context, &to.view, whole, on, &title, None)?,
        publishes: false,
        after: vec![After::Refresh { connection: Some(on.connection.clone()) }],
    };
    Ok((plan, step))
}

/// What `transfer.generate` decides: an outcome before the plan, or the plan with its fed steps as they are fed.
#[derive(Clone, PartialEq, Debug)]
pub enum Decision {
    /// A question, a read, a refusal, or a plan with nothing to do.
    Outcome(Outcome),
    /// The plan, its one step that of `fed` without its feed; `fed` is that step with its feed.
    Run {
        /// The plan.
        plan: Box<Plan>,
        /// Its fed steps, in order.
        fed: Vec<FedStep>,
    },
}

/// Feature: transfer.generate — what is decided, with the fed steps of the plan (see [`plan`]).
///
/// # Errors
/// An analysis that cannot be read as one, a generation that fails, a setting that is not declared.
pub fn decide(context: &Context, answers: &Answers) -> Decided<Decision> {
    let Target::Collection { connection: on, database, collection } = &context.target else {
        return Ok(Decision::Outcome(nothing_to_do(text::COMMAND.to_owned(), "")));
    };
    let Some(connection) = saved_connection(&context.state.connections, on) else {
        return Ok(Decision::Outcome(nothing_to_do(text::COMMAND.to_owned(), "")));
    };
    let source = Namespace { connection: on.clone(), database: database.clone(), collection: collection.clone() };
    let namespace = format!("{}.{}", source.database, source.collection);
    let title = |step: &str| text::title(&namespace, step);
    let imitated = match analysis_of(answers, &source)? {
        Ok(imitated) => imitated,
        Err(outcome) => return Ok(Decision::Outcome(outcome)),
    };
    let asked = count_of(answers, imitated.analysis.sampled, &title).and_then(|count| {
        let to = destination_of(context, &source, answers, &title)?;
        let seed = seed_of(context, answers, &title)?;
        Ok((count, to, seed))
    });
    let (count, to, seed) = match asked {
        Ok(asked) => asked,
        Err(outcome) => return Ok(Decision::Outcome(outcome)),
    };
    let largest = answers.get("largest-id");
    if counts_up(&imitated.analysis) && to.exists && largest.is_none() {
        let args = json!({
            "connection": to.namespace.connection,
            "database": to.namespace.database,
            "collection": to.namespace.collection,
        });
        return Ok(Decision::Outcome(need_read("largest-id", "transfer.generate:largest-id", args)));
    }
    let next_id = largest.and_then(Json::as_f64).map(|largest| largest.floor() + 1.0);
    let how = Generation { source, source_name: connection.saved.name.clone(), to, imitated, count, seed, next_id };
    let (plan, step) = generate_plan(context, &how)?;
    Ok(Decision::Run { plan: Box::new(plan), fed: vec![step] })
}

/// Feature: transfer.generate — on a collection or view: the analysis, how many, where, the seed; then the inserts.
///
/// # Errors
/// As [`decide`].
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(match decide(context, answers)? {
        Decision::Outcome(outcome) => outcome,
        Decision::Run { plan, .. } => run(*plan),
    })
}

fn on_collection(args: &Json, method: &str, call: Vec<Json>, limit: u64) -> ConnectionRequest {
    let request = MongoRequest {
        database: text_arg(args, "database", ""),
        collection: Some(text_arg(args, "collection", "")),
        method: method.to_owned(),
        arguments: call,
        limit: Some(limit),
        time_limit_ms: Some(SAMPLE_TIME_LIMIT_MS),
        session: None,
    };
    ConnectionRequest {
        connection: ConnectionId::from(text_arg(args, "connection", "").as_str()),
        request: EngineRequest::Mongodb(request),
    }
}

fn first_reply(replies: &[Reply]) -> Json {
    replies.first().map_or(Json::Null, Reply::to_json)
}

fn sample_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let size = SAMPLE_SIZE.to_string();
    let limit = SAMPLE_TIME_LIMIT_MS.to_string();
    let stages = json!([{ "$sample": { "size": { "$numberInt": size } } }]);
    let options = json!({ "allowDiskUse": true, "maxTimeMS": { "$numberInt": limit } });
    let request = on_collection(args, "aggregate", vec![stages, options], SAMPLE_SIZE);
    Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![request], failed_requests: None }))
}

/// `transfer.generate:sample` — the analysis of the documents sampled.
///
/// # Errors
/// A sample that failed: *Could not analyze shop.orders: …*.
pub fn sample_parse(replies: &[Reply], args: &Json) -> Decided<SchemaSummary> {
    let reply = first_reply(replies);
    if let Some(failure) = failure_of(&reply) {
        let namespace = format!("{}.{}", text_arg(args, "database", ""), text_arg(args, "collection", ""));
        return Err(Failure::new(text::could_not_analyze(&namespace, &failure)));
    }
    let documents: Vec<JsonDocument> =
        reply.as_array().into_iter().flatten().filter_map(|each| each.as_object().cloned()).collect();
    Ok(analyze_sample(&documents))
}

fn sample_parse_json(replies: &[Reply], args: &Json) -> Decided<Json> {
    sample_parse(replies, args).map(|summary| to_json(&summary))
}

/// `transfer.generate:sample`: `aggregate([{ $sample: { size: 1000 } }])`, analyzed.
pub const SAMPLE_READ: ReadFeature =
    ReadFeature { id: "transfer.generate:sample", request: sample_request, parse: sample_parse_json, after: None };

fn largest_id_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let options = json!({
        "projection": { "_id": { "$numberInt": "1" } },
        "sort": { "_id": { "$numberInt": "-1" } },
        "limit": { "$numberInt": "1" },
    });
    let request = on_collection(args, "find", vec![json!({ "_id": { "$type": "number" } }), options], 1);
    Ok(ReadStart::Request(ReadRequest::Engine { requests: vec![request], failed_requests: None }))
}

/// `transfer.generate:largest-id` — the first document's numeric `_id`, `null` without one.
///
/// # Errors
/// None: the result is `null` for any other reply.
pub fn largest_id_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = first_reply(replies);
    let first = reply.as_array().and_then(|documents| documents.first());
    let largest = first.filter(|first| is_object(first)).and_then(|first| first.get("_id")).and_then(number_of);
    Ok(largest.map_or(Json::Null, js_number))
}

/// `transfer.generate:largest-id`: `find({ _id: { $type: "number" } }, { _id: 1 }).sort({ _id: -1 }).limit(1)`.
pub const LARGEST_ID_READ: ReadFeature = ReadFeature {
    id: "transfer.generate:largest-id",
    request: largest_id_request,
    parse: largest_id_parse,
    after: None,
};

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "what a test does not expect fails it")]
    use super::*;
    use crate::transfer::testing::{
        connection_with, context_on, default_state, generate_values_fixture, local, mongo_of, next, orders_on, plan_of,
        production, staging, state_with,
    };
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::state::AppState;

    fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    fn sample() -> Json {
        let documents: Vec<JsonDocument> = (0..40)
            .map(|index| {
                let status = if index % 2 == 0 { "active" } else { "pending" };
                json!({ "_id": int(index + 1), "status": status }).as_object().unwrap().clone()
            })
            .collect();
        to_json(&analyze_sample(&documents))
    }

    fn contents() -> Json {
        json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "collection", "system": false }] })
    }

    fn answers(pairs: &[(&str, Json)]) -> Answers {
        pairs.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect()
    }

    /// `here`: every answer, the `_id`s counting up from 41.
    fn here() -> Answers {
        answers(&[
            ("sample", sample()),
            ("how-many", json!("100")),
            ("contents", contents()),
            ("where", json!("this")),
            ("seed", json!("42")),
            ("largest-id", json!(40)),
        ])
    }

    fn with(mut answers: Answers, key: &str, value: Option<Json>) -> Answers {
        match value {
            Some(value) => answers.insert(key.to_owned(), value),
            None => answers.remove(key),
        };
        answers
    }

    fn generating_on(answers: &Answers, on: &ConnectionView, state: AppState) -> Decided<Outcome> {
        plan(&context_on(orders_on(on), "transfer.generate", state), answers)
    }

    fn generating(answers: &Answers) -> Outcome {
        generating_on(answers, &local(), default_state()).unwrap()
    }

    fn question_of(outcome: &Outcome) -> Json {
        match outcome {
            Outcome::Ask { question } => to_json(question),
            other => panic!("Expected a question, got {other:?}"),
        }
    }

    fn confirmation(plan: &Plan) -> Vec<String> {
        match &plan.danger {
            Danger::Confirm { text, .. } => text.split('\n').map(str::to_owned).collect(),
            other => panic!("Expected a confirmation, got {other:?}"),
        }
    }

    fn publishing() -> ConnectionView {
        connection_with("c-local", "Local", |connection| {
            connection.saved.publishes_to = Some(ConnectionId::from("c-redis"));
        })
    }

    #[test]
    fn gives_the_outcomes_of_the_typescript() {
        let fixture = generate_values_fixture();
        let outcomes = fixture["outcomes"].as_array().unwrap();
        assert_eq!(outcomes.len(), 24);
        for each in outcomes {
            let name = each["name"].as_str().unwrap();
            let on = match each["on"].as_str().unwrap() {
                "production" => production(),
                "publishing" => publishing(),
                _ => local(),
            };
            let state = match each["state"].as_str().unwrap() {
                "offline" => state_with(&[local(), production(), staging()], &["c-staging"]),
                "publishing" => state_with(&[publishing()], &[]),
                _ => default_state(),
            };
            let context = context_on(orders_on(&on), "transfer.generate", state);
            let decided = decide(&context, each["answers"].as_object().unwrap()).unwrap();
            let expected = &each["outcome"];
            match decided {
                Decision::Outcome(outcome) => assert_eq!(to_json(&outcome), *expected, "{name}"),
                Decision::Run { plan, fed } => {
                    let step = expected["plan"]["steps"][0].clone();
                    let mut engine = step.as_object().unwrap().clone();
                    for key in ["feed", "batches", "work"] {
                        engine.remove(key);
                    }
                    let mut without_feed = expected["plan"].clone();
                    without_feed["steps"] = json!([engine]);
                    assert_eq!(to_json(&*plan), without_feed, "{name}");
                    let mut fed_step = to_json(&fed[0]);
                    fed_step["kind"] = json!("engine");
                    assert_eq!(fed_step, step, "{name}");
                }
            }
        }
    }

    mod transfer_generate {
        use super::*;

        #[test]
        fn accepts_a_whole_number_from_1_to_1_000_000_with_separators_between_digits() {
            assert_eq!(parse_count("0"), None);
            assert_eq!(parse_count("1000001"), None);
            assert_eq!(parse_count("12a"), None);
            assert_eq!(parse_count("1,000"), Some(1000.0));
            assert_eq!(parse_count("10 000"), Some(10000.0));
            assert_eq!(parse_count("1000000"), Some(1_000_000.0));
        }

        #[test]
        fn samples_the_collection_first_then_asks_how_many_100_proposed() {
            assert_eq!(
                to_json(&generating(&Answers::new())),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "sample",
                        "read": "transfer.generate:sample",
                        "args": { "connection": "c-local", "database": "shop", "collection": "orders" },
                    },
                })
            );
            let asked = question_of(&generating(&answers(&[("sample", sample())])));
            assert_eq!(asked["title"], "Generate documents like shop.orders: how many");
            assert_eq!(asked["text"], "Number of documents to generate (up to 1,000,000), like the 40 analyzed");
            assert_eq!(asked["fields"][0]["key"], "how-many");
            assert_eq!(asked["fields"][0]["default"], "100");
        }

        #[test]
        fn refuses_when_there_is_nothing_to_imitate() {
            let empty = json!({ "sampled": 0, "fields": [] });
            assert_eq!(
                to_json(&generating(&answers(&[("sample", empty.clone())]))),
                json!({
                    "kind": "refuse",
                    "code": "transfer.generate/nothing-to-imitate",
                    "message": "shop.orders has no documents to imitate.",
                })
            );
            let filtered = generating(&answers(&[("args", json!({ "analysis": empty, "filter": "{ a: 1 }" }))]));
            assert_eq!(to_json(&filtered)["message"], "No documents match the filter: there is nothing to imitate.");
        }

        #[test]
        fn offers_this_collection_or_another_one_when_the_source_is_writable() {
            let counted = answers(&[("sample", sample()), ("how-many", json!("100"))]);
            assert_eq!(next(&generating(&counted)), "read:contents");
            let asked = question_of(&generating(&with(counted, "contents", Some(contents()))));
            let field = &asked["fields"][0];
            assert_eq!(field["key"], "where");
            assert_eq!(field["choices"][0]["value"], "this");
            assert_eq!(field["choices"][1]["value"], "another");
            assert_eq!(field["choices"][1]["description"], "new or existing, on any connection");
        }

        #[test]
        fn asks_the_destination_connection_directly_for_a_view_or_on_a_read_only_connection() {
            let counted = answers(&[("sample", sample()), ("how-many", json!("100"))]);
            let on_production = generating_on(&counted, &production(), default_state()).unwrap();
            assert_eq!(next(&on_production), "destination-connection");
            let view = json!({ "buckets": [], "entries": [{ "name": "orders", "kind": "view", "system": false }] });
            assert_eq!(next(&generating(&with(counted.clone(), "contents", Some(view)))), "destination-connection");
            let chosen = with(counted, "destination-connection", Some(json!("c-prod")));
            assert_eq!(
                to_json(&generating_on(&chosen, &production(), default_state()).unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "transfer.generate/read-only",
                    "message": "The connection Production is read-only.",
                })
            );
        }

        #[test]
        fn refuses_a_destination_that_is_not_connected_with_its_error() {
            let offline = state_with(&[local(), production(), staging()], &["c-staging"]);
            let chosen = answers(&[
                ("sample", sample()),
                ("how-many", json!("100")),
                ("destination-connection", json!("c-staging")),
            ]);
            assert_eq!(
                to_json(&generating_on(&chosen, &production(), offline).unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "transfer.generate/not-connected",
                    "message": "Could not connect to Staging: not connected",
                })
            );
        }

        #[test]
        fn asks_the_seed_then_the_largest_numeric_id_of_the_destination_when_the_ids_count_up() {
            assert_eq!(next(&generating(&with(here(), "seed", None))), "seed");
            assert_eq!(
                to_json(&generating(&with(here(), "largest-id", None))),
                json!({
                    "kind": "read",
                    "need": {
                        "key": "largest-id",
                        "read": "transfer.generate:largest-id",
                        "args": { "connection": "c-local", "database": "shop", "collection": "orders" },
                    },
                })
            );
        }

        #[test]
        fn inserts_from_a_generated_feed_and_shows_three_examples_the_first_inserted() {
            let context = context_on(orders_on(&local()), "transfer.generate", default_state());
            let Decision::Run { plan: generated, fed } = decide(&context, &here()).unwrap() else {
                panic!("Expected a plan");
            };
            assert_eq!(generated.steps.len(), 1);
            assert_eq!(fed.len(), 1);
            let feed = to_json(&fed[0].feed);
            assert_eq!(feed["kind"], "generated");
            assert_eq!(feed["count"], 100);
            assert_eq!(feed["options"], json!({ "seed": "42", "now": 1_793_000_000_000_u64, "nextId": 41 }));
            let request = mongo_of(generated.steps.first());
            assert_eq!(request.method, "insertMany");
            assert_eq!(request.collection.as_deref(), Some("orders"));
            let lines = confirmation(&generated);
            assert_eq!(
                lines[..2],
                [
                    "Insert 100 generated documents into shop.orders?",
                    "They look like the 40 documents analyzed in Local › shop.orders, seed 42. For example:",
                ]
            );
            assert_eq!(lines[2..].len(), 3);
            assert!(lines[2].contains("_id: 41"), "{}", lines[2]);
            assert!(!generated.publishes);
            assert_eq!(generated.title, "Generate 100 documents like shop.orders");
            let undo = to_json(&generated.undo);
            assert_eq!(undo["keeps"]["kind"], "inserted");
            assert_eq!(undo["keeps"]["collection"], "orders");
        }

        #[test]
        fn shows_as_many_examples_as_documents_when_fewer_than_three() {
            let generated =
                plan_of(generating_on(&with(here(), "how-many", Some(json!("2"))), &local(), default_state()));
            assert_eq!(confirmation(&generated)[2..].len(), 2);
        }

        #[test]
        fn uses_the_seed_the_runner_drew_when_none_is_typed() {
            let context = context_on(orders_on(&local()), "transfer.generate", default_state());
            let seed_of = |answers: &Answers| match decide(&context, answers).unwrap() {
                Decision::Run { fed, .. } => to_json(&fed[0].feed)["options"]["seed"].clone(),
                Decision::Outcome(outcome) => panic!("Expected a plan, got {outcome:?}"),
            };
            let drawn = with(with(here(), "seed", Some(json!(""))), "drawnSeed", Some(json!("abc")));
            assert_eq!(seed_of(&drawn), "abc");
            assert_eq!(seed_of(&with(here(), "seed", Some(json!("")))), "1793000000000");
        }

        #[test]
        fn says_the_inserts_are_not_published_to_redis_when_the_connection_publishes() {
            let generated = plan_of(generating_on(&here(), &publishing(), state_with(&[publishing()], &[])));
            assert!(
                confirmation(&generated)
                    .contains(&"Like Import, the inserts are not published to Redis for redis-oplog.".to_owned())
            );
        }

        #[test]
        fn says_20_000_documents_cannot_be_undone() {
            let many = with(here(), "how-many", Some(json!("20,000")));
            assert_eq!(
                to_json(&plan_of(generating_on(&many, &local(), default_state())).undo),
                json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 10,000 documents." })
            );
        }

        #[test]
        fn reads_a_sample_of_1_000_with_sample_and_the_largest_numeric_id() {
            let args = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
            let context = context_on(orders_on(&local()), "x", default_state());
            let Ok(ReadStart::Request(ReadRequest::Engine { requests, .. })) = (SAMPLE_READ.request)(&context, &args)
            else {
                panic!("Expected requests to an engine");
            };
            let request = to_json(&requests[0].request);
            assert_eq!(request["method"], "aggregate");
            assert_eq!(request["arguments"][0], json!([{ "$sample": { "size": { "$numberInt": "1000" } } }]));
            assert_eq!(request["arguments"][1]["allowDiskUse"], true);
            let sampled = (SAMPLE_READ.parse)(&[Reply::Mongo(json!([{ "a": "x" }, { "a": "y" }]))], &args).unwrap();
            assert_eq!(sampled["sampled"], 2);
            let failed = Reply::Failed { message: "boom".to_owned(), code: None };
            let error = (SAMPLE_READ.parse)(&[failed], &args).unwrap_err();
            assert!(error.message.starts_with("Could not analyze shop.orders"), "{}", error.message);
            assert_eq!((LARGEST_ID_READ.parse)(&[Reply::Mongo(json!([{ "_id": int(41) }]))], &args).unwrap(), 41);
            assert_eq!((LARGEST_ID_READ.parse)(&[Reply::Mongo(json!([]))], &args).unwrap(), Json::Null);
        }
    }
}
