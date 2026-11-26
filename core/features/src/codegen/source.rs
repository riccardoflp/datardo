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
use crate::javascript::{base64_decode, number_of_json};
use crate::js_like::js_entries;
use crate::schema::js::date_parse;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// A find, with its filter and the projection and sort there are; or an aggregate with its stages.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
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

fn find_result(
    source: &CodeSource,
    filter: &ParsedText,
    projection: &ParsedText,
    sort: &ParsedText,
) -> Result<CodeResult, String> {
    let filter = part_of(filter, text::FILTER_NOT_OBJECT, true);
    let projection = part_of(projection, text::PROJECT_NOT_OBJECT, false);
    let sort = part_of(sort, text::SORT_NOT_OBJECT, false);
    let (filter, projection, sort) = (filter?, projection?, sort?);
    Ok(CodeResult::Code {
        query: Box::new(CodeQuery::Find { filter: filter.unwrap_or_default(), projection, sort }),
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
        CodeSourceKind::Find { filter, projection, sort } => find_result(source, filter, projection, sort),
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
        Some(Json::Object(document)) => number_of_json(document.get("$numberLong")),
        other => number_of_json(other),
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
    let units: Vec<u16> = datardo_shared::text_units::js_trim(text).encode_utf16().collect();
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
        "$numberInt" | "$numberDouble" => CodeValue::Number(number_of_json(inner)),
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
        "$timestamp" => CodeValue::Timestamp { t: number_of_json(fields.get("t")), i: number_of_json(fields.get("i")) },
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
    use super::super::testing::{find_example, int, pipeline_stages};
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
        on(CodeSourceKind::Find { filter, projection, sort })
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
            let CodeQuery::Find { filter, projection, sort } = &example else { panic!() };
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
