//! Ported from `src/features/transfer/export.ts`
//! Feature: transfer.export
//!
//! Writes what the table shows, the documents of a collection or view, or the selected rows to a JSON, JSON Lines or
//! CSV file. The plan writes one file, with the writer `transfer.export` of the main process, which reads the
//! documents in batches of 1,000 with the request of [`export_request`] and writes them with [`export_pieces`] and
//! [`export_end`], or [`csv_export`]; a scheduled task writes its exports with the same writer (`task.run`).

use super::ask::choose_path::{
    ChosenPath, PathAction, PathDialog, PathFilter, PathMode, chosen_path, dialog_args, nothing, path_parse,
    path_request, path_step,
};
use super::csv_write::{CsvColumn, csv_table, plain_columns, to_csv};
use super::text::export_text as text;
use super::types::{BATCH_SIZE, is_plain_object, is_wrapper};
use super::values::canonical::canonical;
use super::values::mongosh::read_mongosh;
use crate::backup::folder_layout::write;
use crate::query::find_options::{FindOptions, Hint, find_options};
use crate::task::types::nothing_to_do;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, Level, NO_DANGER, NotificationAction, Outcome, Plan, ReadFeature,
    ReadStart, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::{
    date_parts, is_js_space, iso_string, js_entries, js_number_text, js_trim, json_text, json_text_indented,
    json_to_number, serialize_opt_js_number,
};
use datardo_shared::json::{Json, JsonObject, js_number, to_json};
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::tasks::ExportFormat;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The page the table shows: its first and last document, counted from 1.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ExportPage {
    /// The first document of the page.
    pub first: f64,
    /// The last document of the page.
    pub last: f64,
}

/// What an export is started with (`answers.args`): from the toolbar, the query or the pipeline the table shows, its
/// page and its columns; from a selection, the `_id`s of the rows; from the tree, nothing.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportSource {
    /// The query's filter in mongosh syntax; empty when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// The query's projection in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    /// The query's sort in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    /// The query's collation in mongosh syntax (`query.find-options`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    /// The query's hint: the name of an index or its keys in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The stages of the pipeline up to the one shown, each in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<Vec<String>>,
    /// The page the table shows, from the toolbar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<ExportPage>,
    /// The number of results, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<f64>,
    /// The `_id`s of the selected rows, as canonical Extended JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<Json>>,
    /// The columns the table shows, for CSV.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<CsvColumn>>,
}

/// What the writer `transfer.export` is given (the arguments of its `write` step), also by `task.run`, which gives
/// only the first eight. Its JSON is the TypeScript's, the fields in the same order.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportWriterArgs {
    /// The scheduled task that exports, or `None` (`null`) for an export of the user.
    pub task: Option<String>,
    /// The connection.
    pub connection: ConnectionId,
    /// The database; `None` (`null`) when unknown, read as `""`.
    pub database: Option<String>,
    /// The collection or view; `None` (`null`) when unknown, read as `""`.
    pub collection: Option<String>,
    /// The format of the file.
    pub format: ExportFormat,
    /// The filter in mongosh syntax; empty for all documents.
    pub filter: String,
    /// The projection in mongosh syntax; empty for none.
    pub projection: String,
    /// How many documents each read gives.
    pub batch_size: u64,
    /// The sort in mongosh syntax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    /// The stages of a pipeline in mongosh syntax: an `aggregate` instead of a `find`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<Vec<String>>,
    /// The documents skipped first (a page): a whole number.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub skip: Option<f64>,
    /// The documents read at most (a page): a whole number.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub limit: Option<f64>,
    /// The `_id`s of the selected rows, as canonical Extended JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<Json>>,
    /// The columns of a CSV file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<CsvColumn>>,
    /// The collation of the query in mongosh syntax; also of a selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collation: Option<String>,
    /// The hint of the query; never of a selection, whose `_id`s need none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// The extension of a format, without its dot.
fn extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Json => "json",
        ExportFormat::Jsonl => "jsonl",
        ExportFormat::Csv => "csv",
    }
}

/// The label and the description of a format, as **Export collection…** offers it.
fn format_texts(format: ExportFormat) -> (&'static str, &'static str) {
    match format {
        ExportFormat::Json => (text::FORMATS_JSON_LABEL, text::FORMATS_JSON_DESCRIPTION),
        ExportFormat::Jsonl => (text::FORMATS_JSONL_LABEL, text::FORMATS_JSONL_DESCRIPTION),
        ExportFormat::Csv => (text::FORMATS_CSV_LABEL, text::FORMATS_CSV_DESCRIPTION),
    }
}

/// The read of the save dialog of an export.
pub const FILE_READ_ID: &str = "transfer.export:file";

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(path_request("transfer.choose-path", args))
}

/// `transfer.export:file` (`fileRead`): the system's save dialog, which answers the path, or null when it was closed.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: path_parse, after: None };

/// How the writer of an export ended: what it wrote, or that it was cancelled, or its error.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ExportEnded {
    /// The file is written.
    Done {
        /// The documents written.
        documents: u64,
        /// The file.
        path: String,
    },
    /// The user cancelled it.
    Cancelled,
    /// It failed.
    Failed {
        /// The error.
        error: String,
    },
}

/// The notification that ends an export, which its writer sends: *Exported \<n\> documents to \<file name\>.* with
/// **Open** and **Reveal** (which start `transfer.export` with `args.open` or `args.reveal`), *Export cancelled.*, or
/// *Export failed: \<error\>*. It is always an [`After::Notify`].
#[must_use]
pub fn export_message(args: &ExportWriterArgs, ended: &ExportEnded) -> After {
    let notify = |level, text: String, actions| After::Notify { level, text, actions, details: None, element: None };
    match ended {
        ExportEnded::Cancelled => notify(Level::Info, text::CANCELLED.to_owned(), None),
        ExportEnded::Failed { error } => notify(Level::Error, text::failed(error), None),
        ExportEnded::Done { documents, path } => {
            let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
            let target = Target::Collection {
                connection: args.connection.clone(),
                database: args.database.clone().unwrap_or_default(),
                collection: args.collection.clone().unwrap_or_default(),
            };
            let feature = FeatureId::from("transfer.export");
            let action = |label: &str, args: Json| NotificationAction {
                label: label.to_owned(),
                element: None,
                feature: feature.clone(),
                target: target.clone(),
                args: Some(args),
            };
            let actions =
                vec![action(text::OPEN, json!({ "open": path })), action(text::REVEAL, json!({ "reveal": path }))];
            #[allow(clippy::cast_precision_loss)]
            let count = *documents as f64;
            notify(Level::Success, text::done(count, name), Some(actions))
        }
    }
}

/// The texts of the source that are not empty, read: the first that does not parse gives its error; then a collation
/// without a locale, or a hint that is neither a name nor keys (`query.find-options`).
fn parse_problem(source: &ExportSource, parse: impl Fn(&str) -> Result<Json, Failure>) -> Option<String> {
    let texts =
        [source.filter.as_deref(), source.projection.as_deref(), source.sort.as_deref(), source.collation.as_deref()]
            .into_iter()
            .chain(source.pipeline.iter().flatten().map(|stage| Some(stage.as_str())));
    let unparsed = texts
        .flatten()
        .filter(|each| !js_trim(each).is_empty())
        .find_map(|each| parse(each).err().map(|error| error.message));
    unparsed
        .or_else(|| options_of(source.collation.as_deref(), source.hint.as_deref()).err().map(|error| error.message))
}

/// The collation and the hint of a query, from their texts.
fn options_of(collation: Option<&str>, hint: Option<&str>) -> Result<FindOptions, Failure> {
    find_options(collation.unwrap_or_default(), hint.unwrap_or_default())
        .map_err(|faults| Failure::new(faults.first().map_or("", |fault| fault.message)))
}

/// A text of mongosh syntax as canonical Extended JSON: the stand-in for `query.parse`.
///
/// # Errors
/// What is wrong with the text, and where; or a value that nests too deep, or a date that is not one.
pub fn parse_query_text(source: &str) -> Result<Json, Failure> {
    canonical(&read_mongosh(source)?)
}

/// The stage that writes, `$out` or `$merge`, when the pipeline ends with it.
#[must_use]
pub fn writing_stage(pipeline: Option<&[String]>) -> Option<&'static str> {
    let last = js_trim(pipeline.and_then(<[String]>::last).map_or("", String::as_str));
    let rest = last.strip_prefix('{')?.trim_start_matches(is_js_space);
    let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest).strip_prefix('$')?;
    let (stage, rest) = if let Some(rest) = rest.strip_prefix("out") {
        ("$out", rest)
    } else {
        ("$merge", rest.strip_prefix("merge")?)
    };
    let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest).trim_start_matches(is_js_space);
    rest.starts_with(':').then_some(stage)
}

/// **Open** or **Reveal** of the notification of an export: the file it wrote, `args.open` or `args.reveal`.
fn shown_file(answers: &Answers) -> Option<(PathAction, String)> {
    let args = answers.get("args").and_then(Json::as_object)?;
    match (args.get("open"), args.get("reveal")) {
        (Some(Json::String(open)), _) if !open.is_empty() => Some((PathAction::Open, open.clone())),
        (_, Some(Json::String(reveal))) if !reveal.is_empty() => Some((PathAction::Reveal, reveal.clone())),
        _ => None,
    }
}

/// The source in `answers.args`, each of its fields kept when it has its type.
fn source_of(answers: &Answers) -> ExportSource {
    let Some(args) = answers.get("args").and_then(Json::as_object) else {
        return ExportSource::default();
    };
    let text = |name: &str| args.get(name).and_then(Json::as_str).map(str::to_owned);
    ExportSource {
        filter: text("filter"),
        projection: text("projection"),
        sort: text("sort"),
        collation: text("collation"),
        hint: text("hint"),
        pipeline: args
            .get("pipeline")
            .and_then(Json::as_array)
            .map(|stages| stages.iter().filter_map(Json::as_str).map(str::to_owned).collect()),
        page: args.get("page").filter(|page| is_plain_object(page)).map(|page| ExportPage {
            first: json_to_number(page.get("first")),
            last: json_to_number(page.get("last")),
        }),
        count: args.get("count").and_then(Json::as_f64),
        ids: args.get("ids").and_then(Json::as_array).cloned(),
        columns: args.get("columns").and_then(|columns| serde_json::from_value(columns.clone()).ok()),
    }
}

fn pick_one(title: String, key: &str, choices: Vec<Choice>) -> Outcome {
    ask(Question {
        title: title.clone(),
        text: None,
        button: text::CHOOSE.to_owned(),
        fields: vec![Field::PickOne(PickOne { key: key.to_owned(), label: title, choices, default: None })],
        element: None,
        about: None,
        key: None,
    })
}

fn choice(value: &str, label: String, description: Option<&str>) -> Choice {
    Choice { value: value.to_owned(), label, description: description.map(str::to_owned), color: None, element: None }
}

fn pick_format(collection: &str) -> Outcome {
    let choices = [ExportFormat::Json, ExportFormat::Jsonl, ExportFormat::Csv]
        .into_iter()
        .map(|format| {
            let (label, description) = format_texts(format);
            choice(extension(format), label.to_owned(), Some(description))
        })
        .collect();
    pick_one(text::title(collection), "format", choices)
}

fn pick_scope(collection: &str, format: ExportFormat, source: &ExportSource) -> Outcome {
    let page = source.page.unwrap_or(ExportPage { first: 1.0, last: 1.0 });
    let choices = vec![
        choice("all", text::all_results(source.count), None),
        choice("page", text::current_page(page.first, page.last), None),
    ];
    pick_one(text::scope_title(collection, format_texts(format).0), "scope", choices)
}

/// What the writer of an export is given: the collection, the format, the read, and the page when only it is wanted.
fn writer_args(
    (connection, database, collection): (&ConnectionId, &str, &str),
    format: ExportFormat,
    source: ExportSource,
    page_only: bool,
) -> ExportWriterArgs {
    let page = if page_only { source.page } else { None };
    let empty_to_none = |text: Option<String>| text.filter(|text| !js_trim(text).is_empty());
    // A selection reads its `_id`s with the collation of the query, and without its hint (Mongoster 0.11.0).
    let hint = if source.ids.is_some() { None } else { empty_to_none(source.hint) };
    ExportWriterArgs {
        task: None,
        connection: connection.clone(),
        database: Some(database.to_owned()),
        collection: Some(collection.to_owned()),
        format,
        filter: source.filter.unwrap_or_default(),
        projection: source.projection.unwrap_or_default(),
        batch_size: BATCH_SIZE as u64,
        sort: source.sort,
        pipeline: source.pipeline,
        skip: page.map(|page| page.first - 1.0),
        limit: page.map(|page| page.last - page.first + 1.0),
        ids: source.ids,
        columns: source.columns,
        collation: empty_to_none(source.collation),
        hint,
    }
}

fn format_of(answer: Option<&Json>) -> Option<ExportFormat> {
    match answer.and_then(Json::as_str) {
        Some("json") => Some(ExportFormat::Json),
        Some("jsonl") => Some(ExportFormat::Jsonl),
        Some("csv") => Some(ExportFormat::Csv),
        _ => None,
    }
}

/// Feature: transfer.export — on a collection or view, with what the table shows in `answers.args`: the format, which
/// results from the toolbar, the file; then one `write` of the file. With `args.open` or `args.reveal` (the buttons of
/// its notification), the step that opens or reveals that file.
///
/// # Errors
/// Never: what cannot be exported is a refusal.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Target::Collection { connection, database, collection } = &context.target else {
        return Ok(nothing_to_do(text::plan_title(""), text::CANNOT_UNDO));
    };
    if let Some((what, path)) = shown_file(answers) {
        let mut plan = nothing(&text::plan_title(collection), text::CANNOT_UNDO);
        plan.steps = vec![Step::App(path_step(what, &path))];
        return Ok(run(plan));
    }
    let source = source_of(answers);
    if let Some(stage) = writing_stage(source.pipeline.as_deref()) {
        return Ok(refuse("transfer.export/writes", text::writes(stage)));
    }
    if let Some(problem) = parse_problem(&source, parse_query_text) {
        return Ok(refuse("transfer.export/invalid-query", text::invalid(&problem)));
    }
    let Some(format) = format_of(answers.get("format")) else {
        return Ok(pick_format(collection));
    };
    let scope = answers.get("scope").and_then(Json::as_str);
    if source.page.is_some() && scope != Some("all") && scope != Some("page") {
        return Ok(pick_scope(collection, format, &source));
    }
    let file = match chosen_path(answers.get("file")) {
        ChosenPath::NotShown => {
            let dialog = PathDialog {
                mode: PathMode::Save,
                title: text::title(collection),
                button: text::SAVE.to_owned(),
                name: Some(format!("{collection}.{}", extension(format))),
                filters: Some(vec![PathFilter {
                    name: format_texts(format).0.to_owned(),
                    extensions: vec![extension(format).to_owned()],
                }]),
            };
            return Ok(need_read("file", FILE_READ_ID, dialog_args(&dialog)));
        }
        ChosenPath::Closed => return Ok(run(nothing(&text::plan_title(collection), text::CANNOT_UNDO))),
        ChosenPath::Path(file) => file,
    };
    let args = writer_args((connection, database, collection), format, source, scope == Some("page"));
    Ok(run(Plan {
        title: text::plan_title(collection),
        steps: vec![Step::File(write(&file, "transfer.export", to_json(&args)))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

fn parsed_or(
    source: Option<&str>,
    parse: &impl Fn(&str) -> Result<Json, Failure>,
    otherwise: Json,
) -> Result<Json, Failure> {
    match source {
        Some(source) if !js_trim(source).is_empty() => parse(source),
        _ => Ok(otherwise),
    }
}

/// The read of an export, which the writer runs in batches of 1,000: `find(<filter>, { projection, sort, collation,
/// hint, skip, limit })`, the filter replaced by `{ _id: { $in: [<ids>] } }` for a selection; or `aggregate([<stages>, { $match } of the
/// selection, { $skip }, { $limit }], { allowDiskUse: true })`. The texts are read by [`parse_query_text`].
///
/// # Errors
/// A text of the arguments that does not parse.
pub fn export_request(args: &ExportWriterArgs) -> Result<MongoRequest, Failure> {
    export_request_with(args, parse_query_text)
}

/// [`export_request`] with the texts read by `parse` (`query.parse`).
///
/// # Errors
/// What `parse` fails with.
pub fn export_request_with(
    args: &ExportWriterArgs,
    parse: impl Fn(&str) -> Result<Json, Failure>,
) -> Result<MongoRequest, Failure> {
    let selection = args.ids.as_ref().map(|ids| json!({ "_id": { "$in": ids } }));
    let skip = args.skip.map(|skip| json!({ "$numberInt": js_number_text(skip) }));
    let limit = args.limit.map(|limit| json!({ "$numberInt": js_number_text(limit) }));
    let (method, arguments) = if let Some(pipeline) = &args.pipeline {
        let mut stages = pipeline.iter().map(|stage| parse(stage)).collect::<Result<Vec<_>, _>>()?;
        stages.extend(selection.map(|selection| json!({ "$match": selection })));
        stages.extend(skip.map(|skip| json!({ "$skip": skip })));
        stages.extend(limit.map(|limit| json!({ "$limit": limit })));
        ("aggregate", vec![Json::Array(stages), json!({ "allowDiskUse": true })])
    } else {
        let mut options = JsonObject::new();
        let find = options_of(args.collation.as_deref(), args.hint.as_deref())?;
        let parts = [
            ("projection", parsed_or(Some(&args.projection), &parse, Json::Null)?),
            ("sort", parsed_or(args.sort.as_deref(), &parse, Json::Null)?),
            ("collation", find.collation.map_or(Json::Null, Json::Object)),
            ("hint", find.hint.as_ref().map_or(Json::Null, Hint::to_json)),
            ("skip", skip.unwrap_or(Json::Null)),
            ("limit", limit.unwrap_or(Json::Null)),
        ];
        for (name, value) in parts {
            if !value.is_null() {
                options.insert(name.to_owned(), value);
            }
        }
        let filter = match selection {
            Some(selection) => selection,
            None => parsed_or(Some(&args.filter), &parse, Json::Object(JsonObject::new()))?,
        };
        ("find", vec![filter, Json::Object(options)])
    };
    Ok(MongoRequest {
        database: args.database.clone().unwrap_or_default(),
        collection: Some(args.collection.clone().unwrap_or_default()),
        method: method.to_owned(),
        arguments,
        limit: None,
        time_limit_ms: None,
        session: None,
    })
}

/// `2 ** 53`: a `$numberLong` below it is written as a plain number.
const LARGEST_SAFE: f64 = 9_007_199_254_740_992.0;

/// A value of canonical Extended JSON as relaxed Extended JSON, as a JSON export writes it: `Int32`s, finite
/// `Double`s and `Int64`s below 2⁵³ as numbers, dates of the years 1970 to 9999 as ISO text; every other wrapper as
/// it is.
#[must_use]
pub fn relaxed(value: &Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.iter().map(relaxed).collect()),
        Json::Object(wrapper) if is_wrapper(value) => relaxed_wrapper(wrapper, value),
        Json::Object(object) => {
            Json::Object(js_entries(object).into_iter().map(|(key, item)| (key.clone(), relaxed(item))).collect())
        }
        _ => value.clone(),
    }
}

fn relaxed_wrapper(wrapper: &JsonObject, whole: &Json) -> Json {
    let Some((key, inner)) = js_entries(wrapper).into_iter().next() else {
        return whole.clone();
    };
    let number = json_to_number(Some(inner));
    match key.as_str() {
        "$numberInt" => js_number(number),
        "$numberDouble" if number.is_finite() => js_number(number),
        "$numberLong" if number.abs() < LARGEST_SAFE => js_number(number),
        "$date" => {
            let milliseconds = if is_plain_object(inner) { json_to_number(inner.get("$numberLong")) } else { f64::NAN };
            let year = date_parts(milliseconds).map_or(0, |parts| parts.year);
            match iso_string(milliseconds) {
                Some(text) if (1970..=9999).contains(&year) => json!({ "$date": text }),
                _ => whole.clone(),
            }
        }
        _ => whole.clone(),
    }
}

/// The text of the documents of a JSON or JSON Lines export, the first being document `index` of the file (from 0):
/// for JSON Lines, each document's canonical Extended JSON on a line of its own; for JSON, each document relaxed,
/// indented by two spaces inside the array, the first of the file opening it with `[`. Any format but `jsonl` is
/// written as JSON (CSV is [`csv_export`]'s), as the TypeScript did.
#[must_use]
pub fn export_pieces(format: ExportFormat, documents: &[Json], index: usize) -> String {
    if format == ExportFormat::Jsonl {
        return documents.iter().map(|document| format!("{}\n", json_text(document))).collect();
    }
    documents
        .iter()
        .enumerate()
        .map(|(at, document)| {
            let body = json_text_indented(&relaxed(document)).replace('\n', "\n  ");
            format!("{}{body}", if index + at == 0 { "[\n  " } else { ",\n  " })
        })
        .collect()
}

/// How a JSON export starts when it has no document yet, and how it ends after `count` documents: `[]` and a new line
/// for none, `]` on a line of its own after some; nothing for JSON Lines.
#[must_use]
pub fn export_end(format: ExportFormat, count: usize) -> &'static str {
    if format == ExportFormat::Jsonl {
        return "";
    }
    if count == 0 { "[]\n" } else { "\n]\n" }
}

/// The text of a CSV export: the byte order mark, then the table of `transfer.csv-write` of the documents relaxed
/// (those that are objects), with the columns given or, without them, the documents' top-level fields.
#[must_use]
pub fn csv_export(documents: &[Json], columns: Option<&[CsvColumn]>) -> String {
    let rows: Vec<Json> = documents.iter().map(relaxed).filter(is_plain_object).collect();
    let table = match columns {
        Some(columns) => csv_table(&rows, columns),
        None => csv_table(&rows, &plain_columns(&rows)),
    };
    format!("\u{FEFF}{}", to_csv(&table))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use crate::transfer::import_files::parse_import;
    use crate::transfer::testing::{context_on, default_state, local, next, orders_on, plan_of, production};
    use datardo_shared::connection::ConnectionView;
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::FileStep;

    fn exporting_on(answers: Json, on: &ConnectionView) -> Decided<Outcome> {
        let answers = answers.as_object().cloned().unwrap();
        plan(&context_on(orders_on(on), "transfer.export", default_state()), &answers)
    }

    fn exporting(answers: Json) -> Decided<Outcome> {
        exporting_on(answers, &local())
    }

    fn writer_args() -> ExportWriterArgs {
        ExportWriterArgs {
            task: None,
            connection: local().saved.id,
            database: Some("shop".into()),
            collection: Some("orders".into()),
            format: ExportFormat::Jsonl,
            filter: String::new(),
            projection: String::new(),
            batch_size: 1000,
            sort: None,
            pipeline: None,
            skip: None,
            limit: None,
            ids: None,
            columns: None,
            collation: None,
            hint: None,
        }
    }

    fn request_json(request: MongoRequest) -> Json {
        to_json(&EngineRequest::Mongodb(request))
    }

    fn file_step(plan: &Plan) -> &FileStep {
        match plan.steps.first() {
            Some(Step::File(step)) => step,
            other => panic!("Expected a file step, got {other:?}"),
        }
    }

    /// Whether `actual` holds every field of `expected`, as `toMatchObject` checks.
    fn matches(actual: &Json, expected: &Json) -> bool {
        match (actual, expected) {
            (Json::Object(actual), Json::Object(expected)) => {
                expected.iter().all(|(key, value)| actual.get(key).is_some_and(|item| matches(item, value)))
            }
            (Json::Array(actual), Json::Array(expected)) => {
                actual.len() == expected.len() && actual.iter().zip(expected).all(|(item, value)| matches(item, value))
            }
            _ => actual == expected,
        }
    }

    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../tests/fixtures/transfer/export.json")).unwrap()
    }

    mod transfer_export {
        use super::*;

        #[test]
        fn lists_the_three_formats_with_their_descriptions() {
            let Ok(Outcome::Ask { question }) = exporting(json!({})) else { panic!("Expected a question") };
            assert!(matches(
                &to_json(&question),
                &json!({
                    "title": "Export orders",
                    "fields": [{
                        "kind": "pick-one",
                        "key": "format",
                        "choices": [
                            { "value": "json", "label": "JSON", "description": "Array of documents, readable (relaxed Extended JSON)" },
                            { "value": "jsonl", "label": "JSON Lines", "description": "One document per line, canonical Extended JSON: keeps every type, re-importable" },
                            { "value": "csv", "label": "CSV", "description": "The columns shown in the table; expanded arrays give one row per element" },
                        ],
                    }],
                })
            ));
        }

        #[test]
        fn offers_all_results_or_the_current_page_from_the_toolbar_and_exports_exactly_that_page() {
            let args =
                json!({ "filter": "{ status: \"active\" }", "page": { "first": 101, "last": 150 }, "count": 1234 });
            let Ok(Outcome::Ask { question }) = exporting(json!({ "args": args, "format": "json" })) else {
                panic!("Expected a question")
            };
            assert!(matches(
                &to_json(&question.fields[0]),
                &json!({
                    "key": "scope",
                    "choices": [
                        { "value": "all", "label": "All results (1,234 documents)" },
                        { "value": "page", "label": "Current page (101–150)" },
                    ],
                })
            ));
            let plan = plan_of(exporting(
                json!({ "args": args, "format": "json", "scope": "page", "file": "D:\\orders.json" }),
            ));
            let written = file_step(&plan).content.as_ref().unwrap().args.clone();
            assert!(matches(
                &written,
                &json!({ "format": "json", "filter": "{ status: \"active\" }", "skip": 100, "limit": 50, "batchSize": 1000 })
            ));
            let written: ExportWriterArgs = serde_json::from_value(written).unwrap();
            assert_eq!(
                request_json(export_request(&written).unwrap()),
                json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "collection": "orders",
                    "method": "find",
                    "arguments": [{ "status": "active" }, { "skip": { "$numberInt": "100" }, "limit": { "$numberInt": "50" } }],
                })
            );
        }

        #[test]
        fn exports_a_view_from_the_tree_without_asking_which_results() {
            let Ok(Outcome::Read { need }) = exporting(json!({ "format": "jsonl" })) else { panic!("Expected a read") };
            assert!(matches(
                &to_json(&need),
                &json!({
                    "key": "file",
                    "read": "transfer.export:file",
                    "args": { "mode": "save", "title": "Export orders", "button": "Export", "name": "orders.jsonl" },
                })
            ));
            assert!(plan_of(exporting(json!({ "format": "jsonl", "file": null }))).steps.is_empty());
            let plan = plan_of(exporting(json!({ "format": "jsonl", "file": "D:\\orders.jsonl" })));
            assert!(matches(
                &to_json(&plan.steps[0]),
                &json!({ "kind": "file", "action": "write", "path": "D:\\orders.jsonl", "text": "write D:\\orders.jsonl" })
            ));
            assert_eq!(
                to_json(&file_step(&plan).content),
                json!({ "writer": "transfer.export", "args": to_json(&writer_args()) })
            );
            assert_eq!(
                json_text(&to_json(&writer_args())),
                r#"{"task":null,"connection":"c-local","database":"shop","collection":"orders","format":"jsonl","filter":"","projection":"","batchSize":1000}"#
            );
        }

        #[test]
        fn writes_no_documents_as_json_as_and_a_new_line() {
            assert_eq!(export_end(ExportFormat::Json, 0), "[]\n");
            assert_eq!(
                export_pieces(ExportFormat::Json, &[json!({ "a": { "$numberInt": "1" } })], 0)
                    + export_end(ExportFormat::Json, 1),
                "[\n  {\n    \"a\": 1\n  }\n]\n"
            );
        }

        #[test]
        fn writes_json_lines_in_canonical_extended_json() {
            let document = json!({
                "i": { "$numberInt": "42" },
                "d": { "$numberDouble": "42.0" },
                "l": { "$numberLong": "7" },
                "m": { "$numberDecimal": "1.5" },
                "at": { "$date": { "$numberLong": "0" } },
                "_id": { "$oid": "64b000000000000000000001" },
            });
            assert_eq!(
                export_pieces(ExportFormat::Jsonl, std::slice::from_ref(&document), 0),
                format!("{}\n", json_text(&document))
            );
            assert_eq!(export_end(ExportFormat::Jsonl, 1), "");
        }

        #[test]
        fn keeps_a_whole_double_a_double_through_json_lines_and_an_import_also_beyond_32_bits() {
            let document = json!({ "a": { "$numberDouble": "42.0" }, "b": { "$numberDouble": "5000000000.0" } });
            let read =
                parse_import(&export_pieces(ExportFormat::Jsonl, std::slice::from_ref(&document), 0), "orders.jsonl");
            assert_eq!(read.unwrap().into_iter().map(Json::Object).collect::<Vec<_>>(), vec![document]);
        }

        #[test]
        fn writes_json_relaxed_numbers_as_numbers_dates_as_iso_text() {
            assert_eq!(
                relaxed(&json!({
                    "n": { "$numberInt": "1" },
                    "at": { "$date": { "$numberLong": "0" } },
                    "big": { "$numberLong": "9007199254740993" },
                })),
                json!({ "n": 1, "at": { "$date": "1970-01-01T00:00:00.000Z" }, "big": { "$numberLong": "9007199254740993" } })
            );
        }

        #[test]
        fn starts_a_csv_file_with_the_bytes_ef_bb_bf_and_the_visible_columns_in_their_order() {
            let columns = [CsvColumn { path: vec!["name".into()], key: "name".into(), array: false, children: None }];
            let text = csv_export(&[json!({ "_id": { "$numberInt": "1" }, "name": "a" })], Some(&columns));
            assert_eq!(&text.as_bytes()[..3], &[0xEF, 0xBB, 0xBF]);
            assert_eq!(text.strip_prefix('\u{FEFF}'), Some("name\r\na\r\n"));
        }

        #[test]
        fn asks_nothing_when_the_pipeline_ends_with_merge_and_names_it() {
            let outcome =
                exporting(json!({ "args": { "pipeline": ["{ $match: {} }", "{ $merge: { into: \"x\" } }"] } }));
            assert_eq!(
                to_json(&outcome.unwrap()),
                json!({
                    "kind": "refuse",
                    "code": "transfer.export/writes",
                    "message": "Export failed: A pipeline ending with $merge writes to the database and can't be exported. Select an earlier stage to export its output.",
                })
            );
        }

        #[test]
        fn refuses_a_filter_that_does_not_parse() {
            assert_eq!(
                next(&exporting(json!({ "args": { "filter": "{ status: " } })).unwrap()),
                "refuse:transfer.export/invalid-query"
            );
        }

        #[test]
        fn refuses_a_collation_without_a_locale_and_a_hint_in_quotes_that_is_no_name() {
            let refused = |args: Json| exporting(json!({ "args": args }));
            let Ok(Outcome::Refuse { code, message }) = refused(json!({ "collation": "{ strength: 2 }" })) else {
                panic!("Expected a refusal")
            };
            assert_eq!(
                (code.as_str(), message.as_str()),
                (
                    "transfer.export/invalid-query",
                    "Export failed: Collation needs a locale, e.g. { locale: \"en\", strength: 2 }"
                )
            );
            assert_eq!(next(&refused(json!({ "hint": "\"\"" })).unwrap()), "refuse:transfer.export/invalid-query");
            assert_eq!(
                next(&refused(json!({ "collation": "{ locale: " })).unwrap()),
                "refuse:transfer.export/invalid-query"
            );
            assert_eq!(next(&refused(json!({ "hint": "status_1" })).unwrap()), "format");
        }

        fn written_with(args: Json) -> ExportWriterArgs {
            let answers = json!({ "args": args, "format": "jsonl", "file": "D:\\orders.jsonl" });
            let plan = plan_of(exporting(answers));
            serde_json::from_value(file_step(&plan).content.as_ref().unwrap().args.clone()).unwrap()
        }

        #[test]
        fn reads_a_query_with_its_collation_and_its_hint() {
            let written = written_with(json!({
                "filter": "{ name: \"mario\" }",
                "sort": "{ name: 1 }",
                "collation": "{ locale: \"en\", strength: 2 }",
                "hint": "status_1",
            }));
            assert_eq!(
                export_request(&written).unwrap().arguments,
                vec![
                    json!({ "name": "mario" }),
                    json!({
                        "sort": { "name": { "$numberInt": "1" } },
                        "collation": { "locale": "en", "strength": { "$numberInt": "2" } },
                        "hint": "status_1",
                    }),
                ]
            );
            let keys = written_with(json!({ "hint": "{ status: 1 }" }));
            assert_eq!(
                export_request(&keys).unwrap().arguments[1],
                json!({ "hint": { "status": { "$numberInt": "1" } } })
            );
        }

        #[test]
        fn reads_a_selection_by_its_ids_with_the_collation_and_without_the_hint() {
            let written = written_with(json!({
                "filter": "{ name: \"mario\" }",
                "collation": "{ locale: \"en\", strength: 2 }",
                "hint": "status_1",
                "ids": [{ "$oid": "665f1c2e8b3e4a0012345678" }, { "$oid": "665f1c2e8b3e4a0012345679" }],
            }));
            assert_eq!(
                export_request(&written).unwrap().arguments,
                vec![
                    json!({ "_id": { "$in": [{ "$oid": "665f1c2e8b3e4a0012345678" }, { "$oid": "665f1c2e8b3e4a0012345679" }] } }),
                    json!({ "collation": { "locale": "en", "strength": { "$numberInt": "2" } } }),
                ]
            );
        }

        #[test]
        fn reads_the_collection_from_the_tree_with_no_collation() {
            let written = written_with(json!({}));
            assert_eq!((written.collation.as_deref(), written.hint.as_deref()), (None, None));
            assert_eq!(export_request(&written).unwrap().arguments, vec![json!({}), json!({})]);
        }

        #[test]
        fn works_on_a_read_only_connection() {
            let plan = plan_of(exporting_on(json!({ "format": "csv", "file": "D:\\o.csv" }), &production()));
            assert!(matches!(plan.steps.first(), Some(Step::File(_))));
        }

        #[test]
        fn reads_a_pipeline_up_to_the_stage_shown_and_a_selection_by_its_ids() {
            let args = ExportWriterArgs {
                pipeline: Some(vec!["{ $match: { a: 1 } }".into()]),
                ids: Some(vec![json!({ "$numberInt": "7" })]),
                skip: Some(0.0),
                limit: Some(10.0),
                ..writer_args()
            };
            assert_eq!(
                Json::Array(export_request(&args).unwrap().arguments),
                json!([
                    [
                        { "$match": { "a": { "$numberInt": "1" } } },
                        { "$match": { "_id": { "$in": [{ "$numberInt": "7" }] } } },
                        { "$skip": { "$numberInt": "0" } },
                        { "$limit": { "$numberInt": "10" } },
                    ],
                    { "allowDiskUse": true },
                ])
            );
        }

        #[test]
        fn ends_with_exported_n_documents_to_file_name_with_open_and_reveal_which_start_the_export_on_that_file() {
            let done = export_message(
                &writer_args(),
                &ExportEnded::Done { documents: 1200, path: "D:\\out\\orders.jsonl".into() },
            );
            assert!(matches(
                &to_json(&done),
                &json!({ "level": "success", "text": "Exported 1,200 documents to orders.jsonl." })
            ));
            let After::Notify { actions: Some(actions), .. } = &done else { panic!("Expected actions") };
            let said: Vec<Json> =
                actions.iter().map(|action| json!([action.label, action.feature, action.args])).collect();
            assert_eq!(
                said,
                vec![
                    json!(["Open", "transfer.export", { "open": "D:\\out\\orders.jsonl" }]),
                    json!(["Reveal", "transfer.export", { "reveal": "D:\\out\\orders.jsonl" }]),
                ]
            );
            let opened = plan_of(exporting(json!({ "args": { "reveal": "D:\\out\\orders.jsonl" } })));
            assert_eq!(opened.steps.len(), 1);
            assert!(matches(
                &to_json(&opened.steps[0]),
                &json!({ "kind": "app", "action": "transfer.reveal-path", "args": { "path": "D:\\out\\orders.jsonl" } })
            ));
            assert!(matches(
                &to_json(&export_message(&writer_args(), &ExportEnded::Cancelled)),
                &json!({ "level": "info", "text": "Export cancelled." })
            ));
            assert!(matches(
                &to_json(&export_message(&writer_args(), &ExportEnded::Failed { error: "disk full".into() })),
                &json!({ "level": "error", "text": "Export failed: disk full" })
            ));
        }

        #[test]
        fn writes_the_pieces_requests_and_messages_the_typescript_wrote() {
            let fixture = fixture();
            let pieces = &fixture["pieces"];
            let documents = [pieces_documents()[0].clone(), json!({ "_id": { "$numberInt": "2" }, "name": "second" })];
            let expect = |key: &str, written: &str| assert_eq!(written, pieces[key].as_str().unwrap(), "{key}");
            expect("jsonl", &export_pieces(ExportFormat::Jsonl, &documents, 0));
            expect("jsonFirst", &export_pieces(ExportFormat::Json, &documents, 0));
            expect("jsonLater", &export_pieces(ExportFormat::Json, &documents, 5));
            expect(
                "jsonOne",
                &(export_pieces(ExportFormat::Json, &[json!({ "a": { "$numberInt": "1" } })], 0)
                    + export_end(ExportFormat::Json, 1)),
            );
            expect("endJson0", export_end(ExportFormat::Json, 0));
            expect("endJson3", export_end(ExportFormat::Json, 3));
            expect("endJsonl", export_end(ExportFormat::Jsonl, 3));
            expect("relaxed", &json_text(&Json::Array(documents.iter().map(relaxed).collect())));
            expect("csvPlain", &csv_export(&documents, None));
            let columns: Vec<CsvColumn> = serde_json::from_value(json!([
                { "path": ["name"], "key": "name", "array": false },
                { "path": ["nested"], "key": "nested", "array": false, "children": [
                    { "path": ["nested", "a"], "key": "nested.a", "array": true, "children": [
                        { "path": ["nested", "a", "b"], "key": "nested.a.b", "array": false },
                    ] },
                ] },
                { "path": ["at"], "key": "at", "array": false },
            ]))
            .unwrap();
            expect("csvColumns", &csv_export(&documents, Some(&columns)));
            expect("csvNone", &csv_export(&[], None));
            expect(
                "csvNotObjects",
                &csv_export(&[json!(1), json!("x"), json!([{ "a": 1 }]), json!({ "a": { "$numberInt": "1" } })], None),
            );

            for case in fixture["requests"].as_array().unwrap() {
                let args: ExportWriterArgs = serde_json::from_value(case["args"].clone()).unwrap();
                match (export_request(&args), case.get("json"), case.get("error")) {
                    (Ok(request), Some(Json::String(expected)), _) => {
                        assert_eq!(json_text(&request_json(request)), *expected, "{args:?}");
                    }
                    (Err(error), _, Some(Json::String(expected))) => assert_eq!(error.message, *expected),
                    (request, _, _) => panic!("{args:?}: {request:?}, expected {case}"),
                }
            }

            let args = writer_args();
            let unknown = ExportWriterArgs { database: None, collection: None, ..writer_args() };
            let messages = [
                export_message(&args, &ExportEnded::Done { documents: 1200, path: "D:\\out\\orders.jsonl".into() }),
                export_message(&unknown, &ExportEnded::Done { documents: 1, path: "/tmp/a/b.csv".into() }),
                export_message(&args, &ExportEnded::Done { documents: 0, path: "trailing/".into() }),
                export_message(&args, &ExportEnded::Cancelled),
                export_message(&args, &ExportEnded::Failed { error: "disk full".into() }),
            ];
            for (message, expected) in messages.iter().zip(fixture["messages"].as_array().unwrap()) {
                assert_eq!(json_text(&to_json(message)), expected.as_str().unwrap());
            }

            for case in fixture["stages"].as_array().unwrap() {
                let pipeline: Option<Vec<String>> = serde_json::from_value(case["pipeline"].clone()).unwrap_or(None);
                assert_eq!(
                    writing_stage(pipeline.as_deref()).map(Json::from),
                    Some(case["stage"].clone()).filter(|stage| !stage.is_null()),
                    "{pipeline:?}"
                );
            }
        }
    }

    /// The first document the fixture's script exports, every wrapper in it.
    fn pieces_documents() -> Vec<Json> {
        vec![json!({
            "_id": { "$oid": "64b000000000000000000001" },
            "i": { "$numberInt": "42" },
            "neg": { "$numberInt": "-7" },
            "d": { "$numberDouble": "42.0" },
            "half": { "$numberDouble": "1.5" },
            "nan": { "$numberDouble": "NaN" },
            "inf": { "$numberDouble": "Infinity" },
            "negZero": { "$numberDouble": "-0.0" },
            "tiny": { "$numberDouble": "1e-7" },
            "huge": { "$numberDouble": "1e+21" },
            "l": { "$numberLong": "7" },
            "bigL": { "$numberLong": "9007199254740993" },
            "safeL": { "$numberLong": "-9007199254740991" },
            "m": { "$numberDecimal": "1.50" },
            "at": { "$date": { "$numberLong": "0" } },
            "before": { "$date": { "$numberLong": "-1" } },
            "y9999": { "$date": { "$numberLong": "253402300799999" } },
            "y10000": { "$date": { "$numberLong": "253402300800000" } },
            "far": { "$date": { "$numberLong": "8640000000000001" } },
            "textDate": { "$date": "2024-01-01T00:00:00Z" },
            "bin": { "$binary": { "base64": "AQID", "subType": "00" } },
            "re": { "$regularExpression": { "pattern": "^a", "options": "i" } },
            "ts": { "$timestamp": { "t": 1, "i": 2 } },
            "min": { "$minKey": 1 },
            "code": { "$code": "x", "$scope": { "y": { "$numberInt": "1" } } },
            "nested": { "a": [{ "$numberInt": "1" }, { "b": { "$numberLong": "2" } }], "2": "two", "1": [] },
            "text": "say \"hi\", \n ü 😀 \u{2028}",
            "empty": {},
            "list": [],
            "nothing": null,
            "yes": true,
        })]
    }
}
