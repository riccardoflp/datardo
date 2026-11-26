//! Ported from `src/features/index/properties.ts`
//! Feature: index.properties
//!
//! What the **Properties** column says about an index, from its keys and options: its badges, in the order of the
//! card, each with its tooltip.

use crate::index::change_plan::editable_definition;
use crate::index::text;
use crate::index::types::{IndexInfo, JsonDocument, as_document, document_of};
use crate::index::wildcard_checks::{is_wildcard, misspelled_wildcards};
use datardo_shared::feature::Failure;
use datardo_shared::js::{iso_string, js_entries, js_keys, js_number_text, math_round, to_fixed};
use datardo_shared::json::Json;
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};

/// A badge of the **Properties** column.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Badge {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
    /// Drawn as a warning: `not a wildcard`, `hidden`, `building`.
    pub warning: bool,
}

fn badge(label: impl Into<String>, tooltip: impl Into<String>, warning: bool) -> Badge {
    Badge { label: label.into(), tooltip: tooltip.into(), warning }
}

const BYTE_UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];

/// A size in units of 1,024: `812 B`, `1.5 KB`, `38 MB`, `2.0 GB`.
#[must_use]
pub fn bytes_text(bytes: f64) -> String {
    if bytes < 1024.0 {
        return format!("{} B", js_number_text(bytes));
    }
    let mut value = bytes / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let written = if value < 10.0 { to_fixed(value, 1) } else { js_number_text(math_round(value)) };
    format!("{written} {}", BYTE_UNITS.get(unit).copied().unwrap_or("TB"))
}

const TIME_UNITS: [(&str, f64); 3] = [("d", 86_400.0), ("h", 3600.0), ("m", 60.0)];

/// A TTL with the largest unit that divides it: `1d`, `2h`, `5m`, `90s`, `0s`.
#[must_use]
pub fn seconds_text(seconds: f64) -> String {
    match TIME_UNITS.iter().find(|(_, size)| seconds != 0.0 && seconds % size == 0.0) {
        None => format!("{}s", js_number_text(seconds)),
        Some((name, size)) => format!("{}{name}", js_number_text(seconds / size)),
    }
}

/// How long ago, in the largest whole unit: `45s`, `20m`, `12h`, `3d`.
#[must_use]
pub fn ago_text(milliseconds: f64) -> String {
    let seconds = (milliseconds / 1000.0).floor().max(0.0);
    match TIME_UNITS.iter().find(|(_, size)| seconds >= *size) {
        None => format!("{}s", js_number_text(seconds)),
        Some((name, size)) => format!("{}{name}", js_number_text((seconds / size).floor())),
    }
}

/// A moment as a date and a time in UTC, to the minute: `2026-11-16 08:00 UTC`.
///
/// # Errors
///
/// A moment `Date` cannot hold, for which `toISOString` throws.
pub fn date_text(milliseconds: f64) -> Result<String, Failure> {
    let iso = iso_string(milliseconds).ok_or_else(|| Failure::new("Invalid time value"))?;
    let minute: String = iso.chars().take(16).collect();
    Ok(format!("{} UTC", minute.replacen('T', " ", 1)))
}

fn type_badges(keys: &JsonDocument) -> Vec<Badge> {
    let mut types: Vec<&str> = Vec::new();
    for (_, value) in js_entries(keys) {
        if let Some(type_) = value.as_str()
            && !types.contains(&type_)
        {
            types.push(type_);
        }
    }
    let mut badges: Vec<Badge> = types.into_iter().map(|type_| badge(type_, text::badges::INDEX_TYPE, false)).collect();
    if js_keys(keys).into_iter().any(|field| is_wildcard(field)) {
        badges.push(badge(text::badges::WILDCARD, text::badges::WILDCARD_HINT, false));
    }
    let misspelled = misspelled_wildcards(keys);
    if !misspelled.is_empty() {
        badges.push(badge(text::badges::NOT_WILDCARD, text::badges::not_wildcard_hint(&misspelled.join(", ")), true));
    }
    badges
}

fn building_badge(index: &IndexInfo) -> Badge {
    let Some(progress) = index.progress.as_ref().filter(|progress| progress.total > 0.0) else {
        return badge(text::badges::BUILDING, text::badges::BUILDING_HINT, true);
    };
    let percent = (progress.done / progress.total * 100.0).floor();
    let phase = progress.phase.as_deref().unwrap_or(text::badges::BUILDING_PHASE);
    let tooltip = format!("{phase}: {} of {}", group_thousands(progress.done), group_thousands(progress.total));
    badge(text::badges::building_at(percent), tooltip, true)
}

/// Feature: index.properties — the badges of an index of `index.list`, in the order of the card.
#[must_use]
pub fn badges(index: &IndexInfo) -> Vec<Badge> {
    let definition = editable_definition(&index.name, &index.key, &index.options);
    let options = &index.options;
    let flag = |name: &str| options.get(name) == Some(&Json::Bool(true));
    let collation = document_of(definition.options.get("collation"));
    let locale = collation.and_then(|collation| collation.get("locale")).and_then(Json::as_str);
    let mut badges = type_badges(&definition.keys);
    if flag("unique") {
        badges.push(badge(text::badges::UNIQUE, text::badges::UNIQUE_HINT, false));
    }
    if flag("sparse") {
        badges.push(badge(text::badges::SPARSE, text::badges::SPARSE_HINT, false));
    }
    if let Some(ttl) = options.get("expireAfterSeconds").and_then(Json::as_f64) {
        badges.push(badge(text::badges::ttl(&seconds_text(ttl)), text::badges::TTL_HINT, false));
    }
    if let Some(partial) = options.get("partialFilterExpression").filter(|partial| as_document(partial).is_some()) {
        badges.push(badge(
            text::badges::PARTIAL,
            text::badges::partial_hint(&mongosh_value(partial, WHOLE_VALUE)),
            false,
        ));
    }
    if let (Some(locale), Some(collation)) = (locale, collation) {
        badges.push(badge(
            text::badges::collation(locale),
            mongosh_value(&Json::Object(collation.clone()), WHOLE_VALUE),
            false,
        ));
    }
    if flag("clustered") {
        badges.push(badge(text::badges::CLUSTERED, text::badges::CLUSTERED_HINT, false));
    }
    if flag("hidden") {
        badges.push(badge(text::badges::HIDDEN, text::badges::HIDDEN_HINT, true));
    }
    if index.building {
        badges.push(building_badge(index));
    }
    badges
}

#[cfg(test)]
mod tests {
    mod index_properties {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::index::testing::recorded_index;
        use crate::index::types::BuildProgress;
        use serde_json::json;

        fn index(key: Json, options: Json) -> IndexInfo {
            let mut all = JsonDocument::new();
            all.insert("v".to_owned(), json!(2));
            all.extend(options.as_object().cloned().unwrap_or_default());
            IndexInfo {
                name: "i".to_owned(),
                key: key.as_object().cloned().unwrap_or_default(),
                options: all,
                size: None,
                uses: None,
                since: None,
                members: None,
                building: false,
                progress: None,
            }
        }

        fn labels(info: &IndexInfo) -> Vec<String> {
            badges(info).into_iter().map(|badge| badge.label).collect()
        }

        #[test]
        fn gives_the_badges_of_each_index_of_the_examples_in_that_order() {
            assert_eq!(labels(&index(json!({ "email": 1 }), json!({ "unique": true }))), ["unique"]);
            assert_eq!(labels(&index(json!({ "createdAt": 1 }), json!({ "expireAfterSeconds": 7200 }))), ["TTL 2h"]);
            assert_eq!(labels(&index(json!({ "createdAt": 1 }), json!({ "expireAfterSeconds": 86_400 }))), ["TTL 1d"]);
            assert_eq!(labels(&index(json!({ "createdAt": 1 }), json!({ "expireAfterSeconds": 90 }))), ["TTL 90s"]);
            assert_eq!(labels(&index(json!({ "createdAt": 1 }), json!({ "expireAfterSeconds": 0 }))), ["TTL 0s"]);
            assert_eq!(labels(&recorded_index("title_text_body_text")), ["text"]);
            assert_eq!(
                labels(&index(json!({ "loc": "2dsphere", "status": 1 }), json!({ "sparse": true }))),
                ["2dsphere", "sparse"]
            );
            assert_eq!(labels(&index(json!({ "$**": 1 }), json!({}))), ["wildcard"]);
            assert_eq!(labels(&index(json!({ "address.*": 1 }), json!({}))), ["not a wildcard"]);
            assert_eq!(
                labels(&index(
                    json!({ "status": 1 }),
                    json!({ "partialFilterExpression": { "status": "active" }, "hidden": true }),
                )),
                ["partial", "hidden"]
            );
            assert_eq!(
                labels(&index(json!({ "name": 1 }), json!({ "collation": { "locale": "fr", "strength": 2 } }))),
                ["collation fr"]
            );
            assert_eq!(labels(&recorded_index("name_1")), ["collation en"]);
            assert_eq!(labels(&recorded_index("createdAt_1")), ["TTL 1d"]);
            assert_eq!(
                badges(&recorded_index("total_-1")).first().map(|badge| badge.tooltip.as_str()),
                Some("Only documents matching { status: \"paid\" }")
            );
        }

        #[test]
        fn shows_building_41_for_a_build_at_419_999_of_1_000_000() {
            let mut info = index(json!({ "a": 1 }), json!({}));
            info.building = true;
            info.progress = Some(BuildProgress {
                done: 419_999.0,
                total: 1_000_000.0,
                phase: Some("Scanning collection".to_owned()),
            });
            assert_json(
                &badges(&info)[0],
                &json!({
                    "label": "building 41%",
                    "tooltip": "Scanning collection: 419,999 of 1,000,000",
                    "warning": true,
                }),
            );
            let mut building = index(json!({ "a": 1 }), json!({}));
            building.building = true;
            assert_eq!(badges(&building)[0].label, "building");
        }

        #[test]
        fn writes_sizes_in_units_of_1_024() {
            let written: Vec<String> = [1536.0, 10_240.0, 1023.0].into_iter().map(bytes_text).collect();
            assert_eq!(written, ["1.5 KB", "10 KB", "1023 B"]);
        }
    }
}
