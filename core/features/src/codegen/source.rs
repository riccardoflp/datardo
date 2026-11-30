//! Ported from `src/features/codegen/source.ts`
//! Feature: codegen.source
//!
//! What the code is made from: the values of the query bar, of the pipeline or of a chart, with their types, and the
//! words of the title. Nothing of the connection is part of it.

use super::text;
use crate::chart::data::typed_key;
use crate::chart::draw::{BuiltStages, built_stages};
use crate::chart::pipeline::chart_stages;
use crate::chart::text as chart_text;
use crate::chart::types::{ChartOptions, ChartSource, EditorStage, JsonDocument, ParsedText};
use crate::query::parse::{id_of_time, parsed_value};
use crate::query::text as query_text;
use datardo_shared::js::date_parse;
use datardo_shared::js::js_entries;
use datardo_shared::js::js_number_text;
use datardo_shared::js::js_trim;
use datardo_shared::js::{base64_decode, json_to_number};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// A find, with its filter and the projection, sort, collation and hint there are; or an aggregate with its stages.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[allow(
    clippy::large_enum_variant,
    reason = "a query is made once for the code shown, and boxed where it is kept (CodeResult)"
)]
pub enum CodeQuery {
    /// A find.
    Find {
        /// Its filter.
        filter: JsonDocument,
        /// Its projection, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projection: Option<JsonDocument>,
        /// Its sort, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<JsonDocument>,
        /// Its collation, when there is one: `{ locale: "it", strength: 1 }`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collation: Option<JsonDocument>,
        /// Its hint, when there is one: the name of an index (a string) or its keys (a document).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hint: Option<Json>,
    },
    /// An aggregate.
    Aggregate {
        /// Its stages.
        pipeline: Vec<Json>,
    },
}

/// Where the code reads, and whether it is a whole program.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CodeTarget {
    /// The database.
    pub database: String,
    /// The collection, or the view, of the tab.
    pub collection: String,
    /// Imports, connection (`MONGODB_URI`) and printing the results; the lines of the query alone otherwise.
    pub program: bool,
}

/// What the Code section was shown on: the query bar, the pipeline, or a chart.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CodeSource {
    /// The database of the tab.
    pub database: String,
    /// The collection of the tab.
    pub collection: String,
    /// The query bar, the pipeline or the chart.
    #[serde(flatten)]
    pub shown: CodeSourceKind,
}

/// What of the tab a [`CodeSource`] was shown on, tagged by `kind`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CodeSourceKind {
    /// The query bar.
    Find {
        /// The filter as parsed.
        filter: ParsedText,
        /// The projection as parsed.
        projection: ParsedText,
        /// The sort as parsed.
        sort: ParsedText,
        /// The collation of **Options** as parsed; nothing typed when the tab has none.
        #[serde(default = "nothing_typed")]
        collation: ParsedText,
        /// The hint of **Options** as typed: the name of an index, quoted or not, or its keys.
        #[serde(default)]
        hint: String,
    },
    /// The pipeline editor.
    Aggregate {
        /// Its stages.
        stages: Vec<EditorStage>,
    },
    /// A chart.
    Chart {
        /// Its options.
        chart: ChartOptions,
        /// The documents it reads.
        source: ChartSource,
    },
}

/// The query to write as code, with the words of the title; or the message said in place of the code.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CodeResult {
    /// The query.
    Code {
        /// The query (boxed, the message being far smaller; the JSON is the same).
        query: Box<CodeQuery>,
        /// The database.
        database: String,
        /// The collection.
        collection: String,
        /// The words of the title.
        title: String,
    },
    /// The message said in place of the code.
    Invalid {
        /// The message.
        message: String,
    },
}

fn nothing_typed() -> ParsedText {
    ParsedText::Empty
}

/// Whether a value is a document, not a value of a BSON type such as `ObjectId("…")`.
fn plain_document(value: &Json) -> Option<&JsonDocument> {
    match value {
        Json::Object(document) if typed_key(Some(value)).is_none() => Some(document),
        _ => None,
    }
}

/// A text of the query bar as a document (absent when empty or `{}`, unless `keep_empty`), or the message.
fn part_of(parsed: &ParsedText, not_object: &str, keep_empty: bool) -> Result<Option<JsonDocument>, String> {
    match parsed {
        ParsedText::Empty => Ok(keep_empty.then(JsonDocument::new)),
        ParsedText::Invalid { message } => Err(text::invalid(message)),
        ParsedText::Value { value } => {
            let Some(document) = plain_document(value) else {
                return Err(text::invalid(not_object));
            };
            Ok((!document.is_empty() || keep_empty).then(|| document.clone()))
        }
    }
}

/// The hint as typed (Mongoster 0.11.0's `hintValue`): the keys of an index (`{ status: 1 }`), or its name, quoted or
/// not (`status_1`, `"status_1"`); `None` when nothing is typed.
///
/// # Errors
/// The parser's message for a text that does not parse; *Hint must be the name of an index or its keys* for keys that
/// are not a document, or quotes that hold no name.
pub fn hint_value(typed: &str) -> Result<Option<Json>, String> {
    let trimmed = js_trim(typed);
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed.starts_with(['{', '"', '\'', '`']) {
        return Ok(Some(Json::from(trimmed)));
    }
    let value = parsed_value(trimmed, 0.0, &|| id_of_time(0.0)).map_err(|error| error.message)?;
    let fits = if trimmed.starts_with('{') {
        plain_document(&value).is_some()
    } else {
        value.as_str().is_some_and(|name| !name.is_empty())
    };
    if fits { Ok(Some(value)) } else { Err(query_text::find_options::HINT.to_owned()) }
}

/// The hint worth passing: a name that is not blank, or keys that are not `{}`.
#[must_use]
pub fn hint_of(hint: Option<&Json>) -> Option<&Json> {
    hint.filter(|hint| match hint {
        Json::String(name) => !js_trim(name).is_empty(),
        Json::Object(keys) => !keys.is_empty(),
        _ => false,
    })
}

/// The collation worth passing: a document that is not `{}`.
#[must_use]
pub fn collation_of(collation: Option<&JsonDocument>) -> Option<&JsonDocument> {
    collation.filter(|collation| !collation.is_empty())
}

/// The `caseFirst` of a collation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CaseFirst {
    /// `upper`.
    Upper,
    /// `lower`.
    Lower,
    /// `off`.
    Off,
}

/// The options of a collation that the typed drivers (Java, C#, Go) have a name for, each only with a value of its
/// type: those languages take a collation as an object of their own, so an option they do not know, or a value that
/// is not one of the option's, is left out rather than written as code that does not compile.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CollationFields {
    /// `locale`, which every collation needs.
    pub locale: String,
    /// `caseLevel`.
    pub case_level: Option<bool>,
    /// `caseFirst`.
    pub case_first: Option<CaseFirst>,
    /// `strength`, 1 to 5.
    pub strength: Option<u8>,
    /// `numericOrdering`.
    pub numeric_ordering: Option<bool>,
    /// `alternate`: `true` for `shifted`, `false` for `non-ignorable`.
    pub alternate_shifted: Option<bool>,
    /// `maxVariable`: `true` for `punct`, `false` for `space`.
    pub max_variable_punct: Option<bool>,
    /// `normalization`.
    pub normalization: Option<bool>,
    /// `backwards`.
    pub backwards: Option<bool>,
}

/// The names of the strengths of a collation, from 1.
pub const STRENGTHS: [&str; 5] = ["Primary", "Secondary", "Tertiary", "Quaternary", "Identical"];

/// The options of a collation the typed drivers have a name for; `None` without a `locale` that is a text.
#[must_use]
pub fn collation_fields(collation: Option<&JsonDocument>) -> Option<CollationFields> {
    let collation = collation_of(collation)?;
    let locale = collation.get("locale").and_then(Json::as_str).filter(|locale| !locale.is_empty())?;
    let flag = |key: &str| collation.get(key).and_then(Json::as_bool);
    let word = |key: &str| collation.get(key).and_then(Json::as_str);
    let number = match collation.get("strength") {
        Some(Json::Number(number)) => number.as_f64(),
        Some(Json::Object(wrapper)) if typed_key(collation.get("strength")).is_some() => {
            wrapper.values().next().and_then(Json::as_str).and_then(|digits| js_trim(digits).parse::<f64>().ok())
        }
        _ => None,
    };
    Some(CollationFields {
        locale: locale.to_owned(),
        case_level: flag("caseLevel"),
        case_first: match word("caseFirst") {
            Some("upper") => Some(CaseFirst::Upper),
            Some("lower") => Some(CaseFirst::Lower),
            Some("off") => Some(CaseFirst::Off),
            _ => None,
        },
        strength: [1_u8, 2, 3, 4, 5].into_iter().find(|each| number == Some(f64::from(*each))),
        numeric_ordering: flag("numericOrdering"),
        alternate_shifted: match word("alternate") {
            Some("shifted") => Some(true),
            Some("non-ignorable") => Some(false),
            _ => None,
        },
        max_variable_punct: match word("maxVariable") {
            Some("punct") => Some(true),
            Some("space") => Some(false),
            _ => None,
        },
        normalization: flag("normalization"),
        backwards: flag("backwards"),
    })
}

/// A find from the filter, the projection, the sort and the collation as parsed, and the hint as typed.
fn find_result(source: &CodeSource, parsed: [&ParsedText; 4], hint: &str) -> Result<CodeResult, String> {
    let [filter, projection, sort, collation] = parsed;
    let filter = part_of(filter, text::FILTER_NOT_OBJECT, true);
    let projection = part_of(projection, text::PROJECT_NOT_OBJECT, false);
    let sort = part_of(sort, text::SORT_NOT_OBJECT, false);
    let collation = part_of(collation, text::COLLATION_NOT_OBJECT, false);
    let hint = hint_value(hint).map_err(|message| text::invalid(&message));
    let (filter, projection, sort, collation, hint) = (filter?, projection?, sort?, collation?, hint?);
    let hint = hint_of(hint.as_ref()).cloned();
    Ok(CodeResult::Code {
        query: Box::new(CodeQuery::Find { filter: filter.unwrap_or_default(), projection, sort, collation, hint }),
        database: source.database.clone(),
        collection: source.collection.clone(),
        title: text::titles::FIND.to_owned(),
    })
}

/// The number of stages, as JavaScript counts them.
#[allow(clippy::cast_precision_loss)]
fn count(stages: usize) -> f64 {
    stages as f64
}

fn aggregate_result(source: &CodeSource, stages: &[EditorStage]) -> Result<CodeResult, String> {
    let shown = i64::try_from(stages.len()).unwrap_or(i64::MAX) - 1;
    let built = match built_stages(stages, shown) {
        BuiltStages::Invalid { message } => return Err(text::invalid(&message)),
        BuiltStages::Stages { stages } => stages,
    };
    Ok(CodeResult::Code {
        title: text::titles::aggregate(count(built.len())),
        query: Box::new(CodeQuery::Aggregate { pipeline: built.into_iter().map(Json::Object).collect() }),
        database: source.database.clone(),
        collection: source.collection.clone(),
    })
}

fn chart_result(source: &CodeSource, chart: &ChartOptions, from: &ChartSource) -> Result<CodeResult, String> {
    let before: Vec<JsonDocument> = match from {
        ChartSource::Filter { filter } => match part_of(filter, text::FILTER_NOT_OBJECT, false)? {
            None => Vec::new(),
            Some(filter) => {
                let mut stage = JsonDocument::new();
                stage.insert("$match".to_owned(), Json::Object(filter));
                vec![stage]
            }
        },
        ChartSource::Pipeline { stages, shown } => match built_stages(stages, i64::from(*shown)) {
            BuiltStages::Invalid { message } => return Err(text::invalid(&message)),
            BuiltStages::Stages { stages } => stages,
        },
    };
    let pipeline = before.into_iter().chain(chart_stages(chart)).map(Json::Object).collect();
    Ok(CodeResult::Code {
        query: Box::new(CodeQuery::Aggregate { pipeline }),
        database: source.database.clone(),
        collection: source.collection.clone(),
        title: text::titles::chart(chart_text::type_word(chart.type_)),
    })
}

/// Feature: codegen.source — the query to write as code, or the message said in its place.
#[must_use]
pub fn code_query(source: &CodeSource) -> CodeResult {
    let result = match &source.shown {
        CodeSourceKind::Find { filter, projection, sort, collation, hint } => {
            find_result(source, [filter, projection, sort, collation], hint)
        }
        CodeSourceKind::Aggregate { stages } => aggregate_result(source, stages),
        CodeSourceKind::Chart { chart, source: from } => chart_result(source, chart, from),
    };
    result.unwrap_or_else(|message| CodeResult::Invalid { message })
}

/// A value with its BSON type, as every language writes it (`codegen.types`).
#[derive(Clone, PartialEq, Debug)]
pub enum CodeValue<'a> {
    /// `null`.
    Null,
    /// `undefined`.
    Undefined,
    /// A boolean.
    Boolean(bool),
    /// A string.
    String(String),
    /// A double or an Int32.
    Number(f64),
    /// A Long, its digits.
    Long(String),
    /// A Decimal128, its digits.
    Decimal(String),
    /// An ObjectId, its hexadecimal text.
    ObjectId(String),
    /// A date, its time in milliseconds since 1970.
    Date(f64),
    /// A regular expression.
    Regex {
        /// Its pattern.
        pattern: String,
        /// Its options.
        options: String,
    },
    /// A UUID, its text.
    Uuid(String),
    /// Binary data.
    Binary {
        /// The bytes in base64.
        base64: String,
        /// The subtype, as `Number.parseInt(subType, 16)` reads it (`NaN` when it has no hexadecimal digit).
        subtype: f64,
    },
    /// A timestamp.
    Timestamp {
        /// Its seconds.
        t: f64,
        /// Its increment.
        i: f64,
    },
    /// `MinKey`.
    MinKey,
    /// `MaxKey`.
    MaxKey,
    /// JavaScript code.
    Code(String),
    /// A symbol.
    Symbol(String),
    /// An array.
    Array(&'a [Json]),
    /// A document, its fields in the order of `Object.entries`.
    Document(Vec<(&'a String, &'a Json)>),
}

/// The bytes of base64 text, as `atob` reads it; none for a text `atob` throws on (the parser never gives one).
#[must_use]
pub fn base64_bytes(base64: &str) -> Vec<u8> {
    base64_decode(base64).unwrap_or_default()
}

fn uuid_text(base64: &str) -> Option<String> {
    let hex: String = base64_bytes(base64).iter().map(|byte| format!("{byte:02x}")).collect();
    let part = |from: usize, to: usize| hex.get(from..to).unwrap_or("");
    (hex.len() == 32).then(|| {
        format!("{}-{}-{}-{}-{}", part(0, 8), part(8, 12), part(12, 16), part(16, 20), hex.get(20..).unwrap_or(""))
    })
}

fn date_time(inner: Option<&Json>) -> f64 {
    match inner {
        Some(Json::String(text)) => date_parse(text),
        Some(Json::Object(document)) => json_to_number(document.get("$numberLong")),
        other => json_to_number(other),
    }
}

/// The largest time a date of JavaScript holds, in milliseconds either side of 1970.
const MOST_TIME: f64 = 8.64e15;

/// A value as a text: a string as it is, a number as JavaScript writes it, anything else empty.
fn text_of(value: Option<&Json>) -> String {
    match value {
        Some(Json::String(text)) => text.clone(),
        Some(Json::Number(number)) => js_number_text(number.as_f64().unwrap_or(f64::NAN)),
        _ => String::new(),
    }
}

/// The value of a digit of base 16.
fn hex_digit(unit: u16) -> Option<u32> {
    char::from_u32(u32::from(unit)).and_then(|character| character.to_digit(16))
}

/// A text as `Number.parseInt(text, 16)` reads it: white space, a sign, `0x`, and the hexadecimal digits that start
/// it; `NaN` with none.
pub(crate) fn parse_hex_int(text: &str) -> f64 {
    let units: Vec<u16> = datardo_shared::js::js_trim(text).encode_utf16().collect();
    let (negative, mut rest) = match units.first() {
        Some(&unit) if unit == u16::from(b'-') => (true, units.get(1..).unwrap_or(&[])),
        Some(&unit) if unit == u16::from(b'+') => (false, units.get(1..).unwrap_or(&[])),
        _ => (false, units.as_slice()),
    };
    if let [zero, x, others @ ..] = rest
        && *zero == u16::from(b'0')
        && (*x == u16::from(b'x') || *x == u16::from(b'X'))
    {
        rest = others;
    }
    let digits: Vec<u32> = rest.iter().map_while(|unit| hex_digit(*unit)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = digits.iter().fold(0.0, |value, digit| value * 16.0 + f64::from(*digit));
    if negative { -value } else { value }
}

fn typed_value<'a>(key: &str, inner: Option<&'a Json>) -> Option<CodeValue<'a>> {
    let empty = JsonDocument::new();
    let fields = match inner {
        Some(Json::Object(document)) => document,
        _ => &empty,
    };
    Some(match key {
        "$oid" => CodeValue::ObjectId(text_of(inner)),
        "$date" => {
            let time = date_time(inner);
            if !(time.is_finite() && time.abs() <= MOST_TIME) {
                return None;
            }
            CodeValue::Date(time)
        }
        "$numberInt" | "$numberDouble" => CodeValue::Number(json_to_number(inner)),
        "$numberLong" => CodeValue::Long(text_of(inner)),
        "$numberDecimal" => CodeValue::Decimal(text_of(inner)),
        "$regularExpression" => {
            CodeValue::Regex { pattern: text_of(fields.get("pattern")), options: text_of(fields.get("options")) }
        }
        "$uuid" => CodeValue::Uuid(text_of(inner)),
        "$binary" => {
            let sub_type = match fields.get("subType") {
                None | Some(Json::Null) => "00".to_owned(),
                other => text_of(other),
            };
            binary_value(text_of(fields.get("base64")), &sub_type)
        }
        "$timestamp" => CodeValue::Timestamp { t: json_to_number(fields.get("t")), i: json_to_number(fields.get("i")) },
        _ => return simple_typed_value(key, inner),
    })
}

fn binary_value<'a>(base64: String, sub_type: &str) -> CodeValue<'a> {
    let subtype = parse_hex_int(sub_type);
    let uuid = if subtype == 4.0 { uuid_text(&base64) } else { None };
    match uuid {
        Some(text) => CodeValue::Uuid(text),
        None => CodeValue::Binary { base64, subtype },
    }
}

fn simple_typed_value<'a>(key: &str, inner: Option<&Json>) -> Option<CodeValue<'a>> {
    let string = || match inner {
        Some(Json::String(text)) => text.clone(),
        _ => String::new(),
    };
    match key {
        "$minKey" => Some(CodeValue::MinKey),
        "$maxKey" => Some(CodeValue::MaxKey),
        "$code" => Some(CodeValue::Code(string())),
        "$symbol" => Some(CodeValue::Symbol(string())),
        "$undefined" => Some(CodeValue::Undefined),
        _ => None,
    }
}

/// A value of canonical (or relaxed) Extended JSON with its BSON type.
#[must_use]
pub fn code_value(value: &Json) -> CodeValue<'_> {
    match value {
        Json::Null => CodeValue::Null,
        Json::Bool(flag) => CodeValue::Boolean(*flag),
        Json::String(text) => CodeValue::String(text.clone()),
        Json::Number(number) => CodeValue::Number(number.as_f64().unwrap_or(f64::NAN)),
        Json::Array(items) => CodeValue::Array(items),
        Json::Object(document) => {
            let typed = typed_key(Some(value)).and_then(|key| typed_value(key, document.get(key)));
            typed.unwrap_or_else(|| CodeValue::Document(js_entries(document)))
        }
    }
}

/// A byte as `0x0a`, for any number as `value.toString(16).padStart(2, '0')` writes it: `0xNaN`, `0x-1`, `0x100`.
#[must_use]
pub(crate) fn hex_number(value: f64) -> String {
    if value.is_nan() {
        return "0xNaN".to_owned();
    }
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e38 {
        // A whole number below 10³⁸ is exact as an integer of 128 bits.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = value.abs() as u128;
        let hex = format!("{whole:x}");
        return if value < 0.0 { format!("0x-{hex}") } else { format!("0x{hex:0>2}") };
    }
    format!("0x{}", js_number_text(value))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::super::testing::{find_example, int, lines, pipeline_stages, program};
    use super::super::types::{CodeLanguage, generated_code};
    use super::*;
    use crate::chart::types::{ChartType, ChartValue};
    use serde_json::json;

    fn on(shown: CodeSourceKind) -> CodeSource {
        CodeSource { database: "shop".to_owned(), collection: "orders".to_owned(), shown }
    }

    fn value(json: Json) -> ParsedText {
        ParsedText::Value { value: json }
    }

    fn find(filter: ParsedText, projection: ParsedText, sort: ParsedText) -> CodeSource {
        on(CodeSourceKind::Find { filter, projection, sort, collation: ParsedText::Empty, hint: String::new() })
    }

    fn stages(enabled: [bool; 4]) -> Vec<EditorStage> {
        pipeline_stages()
            .iter()
            .zip(enabled)
            .map(|(stage, enabled)| {
                let (name, body) = stage.as_object().and_then(|object| object.iter().next()).unwrap();
                EditorStage { name: name.clone(), body: value(body.clone()), enabled }
            })
            .collect()
    }

    fn bar() -> ChartOptions {
        ChartOptions {
            type_: ChartType::Bar,
            first: "status".to_owned(),
            second: None,
            value: ChartValue::Count,
            series: None,
            unit: None,
            limit: 20.0,
        }
    }

    fn total_at_least_100() -> Json {
        json!({ "total": { "$gte": int(100) } })
    }

    fn code(result: &CodeResult) -> (&CodeQuery, &str) {
        match result {
            CodeResult::Code { query, title, .. } => (query, title),
            CodeResult::Invalid { message } => panic!("{message}"),
        }
    }

    fn pipeline_of(query: &CodeQuery) -> Vec<Json> {
        match query {
            CodeQuery::Aggregate { pipeline } => pipeline.clone(),
            CodeQuery::Find { .. } => panic!("not an aggregate"),
        }
    }

    fn chart_pipeline(before: Vec<Json>) -> Vec<Json> {
        before.into_iter().chain(chart_stages(&bar()).into_iter().map(Json::Object)).collect()
    }

    mod codegen_source {
        use super::*;

        #[test]
        fn gives_the_find_example_as_a_find_with_its_three_documents_with_their_types() {
            let example = find_example();
            let CodeQuery::Find { filter, projection, sort, .. } = &example else { panic!() };
            let result = code_query(&find(
                value(Json::Object(filter.clone())),
                value(Json::Object(projection.clone().unwrap())),
                value(Json::Object(sort.clone().unwrap())),
            ));
            assert_eq!(
                serde_json::to_value(&result).unwrap(),
                json!({ "kind": "code", "query": example, "database": "shop", "collection": "orders", "title": "find" })
            );
        }

        #[test]
        fn leaves_out_a_sort_of_and_an_empty_projection() {
            let result = code_query(&find(value(json!({ "status": "paid" })), ParsedText::Empty, value(json!({}))));
            assert_eq!(
                serde_json::to_value(&result).unwrap(),
                json!({
                    "kind": "code",
                    "query": { "kind": "find", "filter": { "status": "paid" } },
                    "database": "shop",
                    "collection": "orders",
                    "title": "find"
                })
            );
        }

        #[test]
        fn gives_a_find_of_when_nothing_is_typed() {
            let result = code_query(&find(ParsedText::Empty, ParsedText::Empty, ParsedText::Empty));
            assert_eq!(serde_json::to_value(code(&result).0).unwrap(), json!({ "kind": "find", "filter": {} }));
        }

        #[test]
        fn leaves_out_a_disabled_stage_and_counts_the_others_in_the_title() {
            let all = pipeline_stages();
            let result = code_query(&on(CodeSourceKind::Aggregate { stages: stages([true, true, false, true]) }));
            let (query, title) = code(&result);
            assert_eq!(pipeline_of(query), vec![all[0].clone(), all[1].clone(), all[3].clone()]);
            assert_eq!(title, "aggregate (3 stages)");
            let one = code_query(&on(CodeSourceKind::Aggregate { stages: stages([true, false, false, false]) }));
            assert_eq!(code(&one).1, "aggregate (1 stage)");
        }

        #[test]
        fn writes_every_enabled_stage_whatever_stage_is_shown() {
            let result = code_query(&on(CodeSourceKind::Aggregate { stages: stages([true; 4]) }));
            let (query, title) = code(&result);
            assert_eq!(pipeline_of(query), pipeline_stages());
            assert_eq!(title, "aggregate (4 stages)");
        }

        #[test]
        fn writes_a_chart_of_the_filter_as_its_match_and_the_stages_of_the_chart_titled_bar_chart() {
            let result = code_query(&on(CodeSourceKind::Chart {
                chart: bar(),
                source: ChartSource::Filter { filter: value(total_at_least_100()) },
            }));
            let (query, title) = code(&result);
            assert_eq!(pipeline_of(query), chart_pipeline(vec![json!({ "$match": total_at_least_100() })]));
            assert_eq!(title, "bar chart");
        }

        #[test]
        fn writes_a_chart_of_a_pipeline_shown_up_to_its_second_stage_with_two_stages_before_the_chart() {
            let all = pipeline_stages();
            let result = code_query(&on(CodeSourceKind::Chart {
                chart: bar(),
                source: ChartSource::Pipeline { stages: stages([true; 4]), shown: 1 },
            }));
            assert_eq!(pipeline_of(code(&result).0), chart_pipeline(vec![all[0].clone(), all[1].clone()]));
            let histogram = code_query(&on(CodeSourceKind::Chart {
                chart: ChartOptions { type_: ChartType::Histogram, ..bar() },
                source: ChartSource::Filter { filter: ParsedText::Empty },
            }));
            assert_eq!(code(&histogram).1, "histogram chart");
        }

        #[test]
        fn says_a_projection_that_is_not_a_document_is_not_an_object() {
            let invalid = |message: &str| CodeResult::Invalid { message: message.to_owned() };
            assert_eq!(
                code_query(&find(ParsedText::Empty, value(json!("total")), ParsedText::Empty)),
                invalid("Invalid query: Project must be an object")
            );
            assert_eq!(
                code_query(&find(value(json!([int(1)])), ParsedText::Empty, ParsedText::Empty)),
                invalid("Invalid query: Filter must be an object")
            );
            assert_eq!(
                code_query(&find(ParsedText::Empty, ParsedText::Empty, value(int(1)))),
                invalid("Invalid query: Sort must be an object")
            );
        }

        #[test]
        fn says_the_parser_s_message_for_a_filter_that_does_not_parse() {
            let message = "Unexpected end of input at line 1, column 6";
            let parsed = ParsedText::Invalid { message: message.to_owned() };
            assert_eq!(
                code_query(&find(parsed, ParsedText::Empty, ParsedText::Empty)),
                CodeResult::Invalid { message: format!("Invalid query: {message}") }
            );
        }

        #[test]
        fn writes_the_name_of_a_view_of_the_tab() {
            let source = CodeSource {
                collection: "paidOrders".to_owned(),
                ..find(ParsedText::Empty, ParsedText::Empty, ParsedText::Empty)
            };
            let CodeResult::Code { query, collection, .. } = code_query(&source) else { panic!() };
            let target = CodeTarget { database: "shop".to_owned(), collection, program: false };
            assert!(generated_code(CodeLanguage::Nodejs, &query, &target).contains(".collection(\"paidOrders\")"));
        }

        /// The filter `{ name: "mario" }` with a collation and a hint as typed in **Options**.
        fn with_options(collation: ParsedText, hint: &str) -> CodeSource {
            let filter = value(json!({ "name": "mario" }));
            on(CodeSourceKind::Find {
                filter,
                projection: ParsedText::Empty,
                sort: ParsedText::Empty,
                collation,
                hint: hint.to_owned(),
            })
        }

        fn italian() -> ParsedText {
            value(json!({ "locale": "it", "strength": int(1) }))
        }

        fn code_in(language: CodeLanguage, source: &CodeSource, target: &CodeTarget) -> String {
            let CodeResult::Code { query, .. } = code_query(source) else { panic!("Expected code") };
            generated_code(language, &query, target)
        }

        #[test]
        fn gives_a_find_with_the_collation_and_the_hint_and_its_mongosh_line() {
            let source = with_options(italian(), "status_1");
            let CodeResult::Code { query, .. } = code_query(&source) else { panic!("Expected code") };
            assert_eq!(
                serde_json::to_value(&*query).unwrap(),
                json!({ "kind": "find", "filter": { "name": "mario" },
                        "collation": { "locale": "it", "strength": int(1) }, "hint": "status_1" })
            );
            assert_eq!(
                code_in(CodeLanguage::Mongosh, &source, &lines()),
                "db.getCollection(\"orders\").find({ name: \"mario\" }).collation({ locale: \"it\", strength: 1 }).hint(\"status_1\");\n"
            );
            assert_eq!(code_query(&with_options(italian(), "\"status_1\"")), code_query(&source));
        }

        #[test]
        fn writes_the_collation_and_the_hint_in_python_java_csharp_go_and_nodejs() {
            let source = with_options(italian(), "status_1");
            let python = code_in(CodeLanguage::Python, &source, &lines());
            assert!(python.contains("collation = {\"locale\": \"it\", \"strength\": 1}\n"), "{python}");
            assert!(python.contains("hint = \"status_1\"\n"), "{python}");
            assert!(
                python.contains("cursor = client[\"shop\"][\"orders\"].find(query, collation=collation, hint=hint)")
            );
            let java = code_in(CodeLanguage::Java, &source, &lines());
            assert!(java.contains(
                "Collation collation = Collation.builder().locale(\"it\").collationStrength(CollationStrength.PRIMARY).build();"
            ));
            assert!(java.contains("collection.find(filter).collation(collation).hintString(\"status_1\")"), "{java}");
            let whole = code_in(CodeLanguage::Java, &source, &program());
            assert!(whole.contains("import com.mongodb.client.model.Collation;\n"));
            assert!(whole.contains("import com.mongodb.client.model.CollationStrength;\n"));
            let csharp = code_in(CodeLanguage::Csharp, &source, &lines());
            assert!(csharp.contains(
                "var options = new FindOptions { Collation = new Collation(\"it\", strength: CollationStrength.Primary), Hint = \"status_1\" };"
            ));
            assert!(csharp.contains("collection.Find(filter, options).ToList()"), "{csharp}");
            let go = code_in(CodeLanguage::Go, &source, &lines());
            assert!(go.contains("collation := &options.Collation{Locale: \"it\", Strength: 1}\n"), "{go}");
            assert!(go.contains("hint := \"status_1\"\n"));
            assert!(go.contains("opts := options.Find().SetCollation(collation).SetHint(hint)"));
            let nodejs = code_in(CodeLanguage::Nodejs, &source, &lines());
            assert!(
                nodejs.contains("const collation = { locale: \"it\", strength: 1 };\nconst hint = \"status_1\";\n")
            );
            assert!(nodejs.contains(".find(filter, { collation, hint })"), "{nodejs}");
        }

        #[test]
        fn writes_a_hint_by_keys_as_pairs_in_python_and_as_a_document_in_mongosh() {
            let source = with_options(ParsedText::Empty, "{ status: 1 }");
            assert!(code_in(CodeLanguage::Python, &source, &lines()).contains("hint = [(\"status\", 1)]\n"));
            assert!(code_in(CodeLanguage::Mongosh, &source, &lines()).ends_with(".hint({ status: 1 });\n"));
            assert!(
                code_in(CodeLanguage::Java, &source, &lines()).contains("Document hint = new Document(\"status\", 1);")
            );
            assert!(
                code_in(CodeLanguage::Csharp, &source, &lines()).contains("Hint = new BsonDocument(\"status\", 1) };")
            );
            assert!(
                code_in(CodeLanguage::Go, &source, &lines()).contains("hint := bson.D{{Key: \"status\", Value: 1}}")
            );
        }

        #[test]
        fn writes_only_the_named_options_of_a_collation_in_java_and_go_and_the_collation_as_typed_in_mongosh() {
            let odd = value(json!({ "locale": "it", "strength": int(7), "colour": "red" }));
            let source = with_options(odd, "");
            assert!(
                code_in(CodeLanguage::Java, &source, &lines()).contains("Collation.builder().locale(\"it\").build()")
            );
            assert!(code_in(CodeLanguage::Go, &source, &lines()).contains("&options.Collation{Locale: \"it\"}"));
            assert!(code_in(CodeLanguage::Csharp, &source, &lines()).contains("new Collation(\"it\")"));
            assert!(
                code_in(CodeLanguage::Mongosh, &source, &lines())
                    .ends_with(".collation({ locale: \"it\", strength: 7, colour: \"red\" });\n")
            );
            let full = value(json!({
                "locale": "en", "caseLevel": true, "caseFirst": "upper", "strength": int(2), "numericOrdering": true,
                "alternate": "shifted", "maxVariable": "punct", "normalization": false, "backwards": true,
            }));
            let full = with_options(full, "");
            assert!(code_in(CodeLanguage::Java, &full, &lines()).contains(
                "Collation.builder().locale(\"en\").caseLevel(true).collationCaseFirst(CollationCaseFirst.UPPER).collationStrength(CollationStrength.SECONDARY).numericOrdering(true).collationAlternate(CollationAlternate.SHIFTED).collationMaxVariable(CollationMaxVariable.PUNCT).normalization(false).backwards(true).build()"
            ));
            assert!(code_in(CodeLanguage::Csharp, &full, &lines()).contains(
                "new Collation(\"en\", caseLevel: true, caseFirst: CollationCaseFirst.Upper, strength: CollationStrength.Secondary, numericOrdering: true, alternate: CollationAlternate.Shifted, maxVariable: CollationMaxVariable.Punctuation, normalization: false, backwards: true)"
            ));
            assert!(code_in(CodeLanguage::Go, &full, &lines()).contains(
                "&options.Collation{Locale: \"en\", CaseLevel: true, CaseFirst: \"upper\", Strength: 2, NumericOrdering: true, Alternate: \"shifted\", MaxVariable: \"punct\", Normalization: false, Backwards: true}"
            ));
            let no_locale = with_options(value(json!({ "strength": int(1) })), "");
            let none = with_options(ParsedText::Empty, "");
            for language in [CodeLanguage::Java, CodeLanguage::Csharp, CodeLanguage::Go] {
                assert_eq!(code_in(language, &no_locale, &lines()), code_in(language, &none, &lines()));
            }
        }

        /// The code of the Python program is checked here, not run: the tests start no Python and no driver.
        #[test]
        fn passes_the_same_collation_and_hint_to_find_in_the_python_program_as_the_query_sends() {
            let program = code_in(CodeLanguage::Python, &with_options(italian(), "status_1"), &program());
            assert!(program.contains("collection = client[\"shop\"][\"orders\"]\n"), "{program}");
            assert!(program.contains("collation = {\"locale\": \"it\", \"strength\": 1}\nhint = \"status_1\"\n"));
            assert!(program.contains("for doc in collection.find(query, collation=collation, hint=hint):\n"));
        }

        #[test]
        fn leaves_out_an_empty_collation_and_hint_and_keys_that_are_empty() {
            let none = code_query(&with_options(ParsedText::Empty, ""));
            assert_eq!(code_query(&with_options(value(json!({})), "  ")), none);
            assert_eq!(code_query(&with_options(ParsedText::Empty, "{}")), none);
            let quoted = r#"a"); db.dropDatabase(); (""#;
            let source = with_options(ParsedText::Empty, &serde_json::to_string(quoted).unwrap());
            for language in [
                CodeLanguage::Mongosh,
                CodeLanguage::Nodejs,
                CodeLanguage::Python,
                CodeLanguage::Java,
                CodeLanguage::Csharp,
                CodeLanguage::Go,
            ] {
                assert!(
                    code_in(language, &source, &lines()).contains(&serde_json::to_string(quoted).unwrap()),
                    "{language:?}"
                );
            }
        }

        #[test]
        fn says_a_collation_that_is_not_a_document_and_a_hint_that_is_no_name_are_invalid() {
            assert_eq!(
                code_query(&with_options(value(json!("it")), "")),
                CodeResult::Invalid { message: "Invalid query: Collation must be an object".to_owned() }
            );
            assert_eq!(
                code_query(&with_options(ParsedText::Empty, "\"\"")),
                CodeResult::Invalid {
                    message: "Invalid query: Hint must be the name of an index or its keys, e.g. { status: 1 }"
                        .to_owned()
                }
            );
            assert!(matches!(code_query(&with_options(ParsedText::Empty, "{ status: ")), CodeResult::Invalid { .. }));
        }

        #[test]
        fn gives_what_the_typescript_gave_for_each_source_of_the_fixture() {
            let fixture: Json = serde_json::from_str(include_str!("../../tests/fixtures/codegen/source.json")).unwrap();
            for case in fixture.as_array().unwrap() {
                let source: CodeSource = serde_json::from_value(case["source"].clone()).unwrap();
                assert_eq!(serde_json::to_value(code_query(&source)).unwrap(), case["result"], "{}", case["source"]);
            }
        }
    }

    #[test]
    fn reads_a_subtype_as_parse_int_of_base_16_and_writes_it_as_to_string_of_16() {
        assert_eq!(parse_hex_int("04"), 4.0);
        assert_eq!(parse_hex_int(" 0x1f"), 31.0);
        assert_eq!(parse_hex_int("8z"), 8.0);
        assert!(parse_hex_int("").is_nan());
        assert_eq!(parse_hex_int("-1"), -1.0);
        assert_eq!(hex_number(f64::NAN), "0xNaN");
        assert_eq!(hex_number(-1.0), "0x-1");
        assert_eq!(hex_number(256.0), "0x100");
        assert_eq!(hex_number(4.0), "0x04");
    }
}
