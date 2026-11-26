//! Ported from `src/features/mcp/tool/collection-options.ts`
//! The text of `collection_options` (`mcp.data-model-tools`): a collection's definition from its entry of
//! `listCollections`, and its shard key from `config.collections` when it is sharded. With `datardo.mcp.readData` off,
//! the validator is given as field names and types and a view's pipeline as its shape (`mcp.read-data`).

use super::mongo::{field_of, number_in, shell_text, text_in};
use crate::mcp::output_limits::counted;
use crate::mcp::read_data::{pipeline_shape, validator_shape};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::text_units::js_number_text;
use serde_json::json;

fn level_words(level: &str) -> Option<&'static str> {
    match level {
        "strict" => Some("every insert and update is validated"),
        "moderate" => Some("inserts, and updates of documents that are already valid, are validated"),
        "off" => Some("nothing is validated"),
        _ => None,
    }
}

fn action_words(action: &str) -> Option<&'static str> {
    match action {
        "error" => Some("invalid writes are refused (error 121, Document failed validation)"),
        "warn" => Some("invalid writes are accepted and logged"),
        "errorAndLog" => Some("invalid writes are refused and logged"),
        _ => None,
    }
}

/// `validationLevel: strict (default): every insert and update is validated.` and the line of the action.
#[must_use]
pub fn validation_lines(level: Option<&str>, action: Option<&str>) -> Vec<String> {
    let shown_level = level.unwrap_or("strict");
    let shown_action = action.unwrap_or("error");
    let default = |given: Option<&str>| if given.is_none() { " (default)" } else { "" };
    let words = |words: Option<&str>| words.map_or_else(String::new, |words| format!(": {words}"));
    vec![
        format!("validationLevel: {shown_level}{}{}.", default(level), words(level_words(shown_level))),
        format!("validationAction: {shown_action}{}{}.", default(action), words(action_words(shown_action))),
    ]
}

fn is_text(value: Option<&Json>, text: &str) -> bool {
    value.and_then(Json::as_str) == Some(text)
}

fn kind_of(entry: &JsonObject, options: &JsonObject) -> String {
    if is_text(entry.get("type"), "view") {
        return "a view".to_owned();
    }
    if options.contains_key("timeseries") || is_text(entry.get("type"), "timeseries") {
        return "a time series collection".to_owned();
    }
    let capped = if options.get("capped") == Some(&Json::Bool(true)) { " capped" } else { "" };
    let clustered = if options.contains_key("clusteredIndex") { " clustered" } else { "" };
    format!("a{capped}{clustered} collection")
}

fn validator_lines(options: &JsonObject, view: bool, read_data: bool) -> Vec<String> {
    let validator = options.get("validator").and_then(Json::as_object).cloned().unwrap_or_default();
    if validator.is_empty() {
        return if view { vec![] } else { vec![String::new(), "No validator: any document is accepted.".to_owned()] };
    }
    let what = if validator.contains_key("$jsonSchema") {
        if validator.len() > 1 { "$jsonSchema and query" } else { "$jsonSchema" }
    } else {
        "query"
    };
    let validator = Json::Object(validator);
    let mut lines = vec![
        String::new(),
        if read_data {
            format!("Validator ({what}): {}", shell_text(Some(&validator)))
        } else {
            format!(
                "Validator ({what}; field names and types only, datardo.mcp.readData is off): {}",
                validator_shape(&validator)
            )
        },
    ];
    lines.extend(validation_lines(text_in(options.get("validationLevel")), text_in(options.get("validationAction"))));
    lines
}

fn other_lines(options: &JsonObject) -> Vec<String> {
    let mut lines = vec![];
    if options.get("capped") == Some(&Json::Bool(true)) {
        let size = number_in(options.get("size"));
        let most = number_in(options.get("max"));
        let most = match most {
            Some(most) if most != 0.0 => format!(", at most {}", counted(most, "document", None)),
            _ => String::new(),
        };
        lines.extend([
            String::new(),
            format!(
                "Capped: {}{most}; the oldest documents are removed to make room, and documents can't be deleted.",
                size.map_or_else(|| "size unknown".to_owned(), |size| counted(size, "byte", None))
            ),
        ]);
    }
    let timeseries = options.get("timeseries");
    if timeseries.is_some() {
        let meta = text_in(field_of(timeseries, "metaField"));
        let granularity = text_in(field_of(timeseries, "granularity"));
        lines.extend([
            String::new(),
            format!(
                "Time series: timeField {}{}{}.",
                text_in(field_of(timeseries, "timeField")).unwrap_or("?"),
                meta.map_or_else(String::new, |meta| format!(", metaField {meta}")),
                granularity.map_or_else(String::new, |granularity| format!(", granularity {granularity}"))
            ),
        ]);
    }
    if let Some(clustered) = options.get("clusteredIndex")
        && timeseries.is_none()
    {
        let key = field_of(Some(clustered), "key").filter(|key| !key.is_null()).cloned().unwrap_or(json!({ "_id": 1 }));
        lines.extend([
            String::new(),
            format!("Clustered index: {} (documents are stored in _id order).", shell_text(Some(&key))),
        ]);
    }
    if let Some(expire) = number_in(options.get("expireAfterSeconds")) {
        lines.extend([
            String::new(),
            format!(
                "expireAfterSeconds: {}: documents are deleted that long after their {} date.",
                js_number_text(expire),
                text_in(field_of(timeseries, "timeField")).unwrap_or("_id")
            ),
        ]);
    }
    if let Some(collation) = options.get("collation") {
        lines.extend([
            String::new(),
            format!("Default collation (of its queries and indexes): {}", shell_text(Some(collation))),
        ]);
    }
    if let Some(images) = options.get("changeStreamPreAndPostImages") {
        let enabled = field_of(Some(images), "enabled") == Some(&Json::Bool(true));
        lines.extend([
            String::new(),
            format!("Change stream pre- and post-images: {}.", if enabled { "enabled" } else { "disabled" }),
        ]);
    }
    lines
}

fn pipeline_line(pipeline: &Json, read_data: bool) -> String {
    if read_data {
        format!("Pipeline: {}", shell_text(Some(pipeline)))
    } else {
        format!("Pipeline (values replaced by ?, datardo.mcp.readData is off): {}", pipeline_shape(pipeline))
    }
}

/// The text of `collection_options`, from the entry of `listCollections` and the document of `config.collections`;
/// without `read_data` the validator and the view's pipeline are given without their values.
#[must_use]
pub fn options_text(name: &str, entry: &JsonObject, sharded: Option<&Json>, read_data: bool) -> String {
    let options = entry.get("options").and_then(Json::as_object).cloned().unwrap_or_default();
    let view = is_text(entry.get("type"), "view");
    let mut lines = vec![format!("{name} is {}.", kind_of(entry, &options))];
    if view {
        let pipeline = options.get("pipeline").filter(|pipeline| !pipeline.is_null()).cloned().unwrap_or(json!([]));
        lines.push(format!("View on: {}", text_in(options.get("viewOn")).unwrap_or("?")));
        lines.push(pipeline_line(&pipeline, read_data));
    }
    lines.extend(validator_lines(&options, view, read_data));
    lines.extend(other_lines(&options));
    if let Some(key) = field_of(sharded, "key") {
        let unique = field_of(sharded, "unique") == Some(&Json::Bool(true));
        lines.extend([
            String::new(),
            format!("Sharded, shard key {}{}.", shell_text(Some(key)), if unique { " (unique)" } else { "" }),
        ]);
    }
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod mcp_data_model_tools {
        use super::super::*;
        use crate::mcp::testing::{Replies, StateOptions, answer_of, drive, failed, mcp_state, name_of, ported_step};
        use serde_json::json;

        #[test]
        fn explains_the_validation() {
            assert_eq!(
                validation_lines(None, None),
                vec![
                    "validationLevel: strict (default): every insert and update is validated.",
                    "validationAction: error (default): invalid writes are refused (error 121, Document failed validation).",
                ]
            );
            let text = answer_of(&drive(
                ported_step,
                "collection_options",
                json!({ "connection": "Local", "database": "shop", "collection": "items" }),
                &Replies::mongo(|request| {
                    Some(match request.method.as_str() {
                        "listCollections" => json!([{ "name": "items", "type": "collection", "options": {} }]),
                        "findOne" => Json::Null,
                        _ => failed(&format!("unexpected {}", name_of(request)), None),
                    })
                }),
                mcp_state(StateOptions::default()),
            ));
            assert!(text.contains("No validator: any document is accepted."));
        }
    }
}
