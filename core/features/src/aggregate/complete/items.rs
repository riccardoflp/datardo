//! Ported from `src/features/aggregate/complete/items.ts`
//! The suggestions of a context: the keys an object can have there, or the values it can take, ranked against what was
//! typed. Ported from Mongoster's `src/shared/complete.ts` (`keyItems`, `valueItems`, `finish`, `matchScore`).

use super::super::mongosh::format::{Layout, formatted_value, key_text};
use super::super::mongosh::helpers::js_length;
use super::contexts::{Place, search_stage_options};
use super::fields::{FieldHint, SearchIndexHint};
use super::vocabulary::{
    ACCUMULATORS, EXPRESSION_OPERATORS, META_ITEMS, QUERY_OPERATORS, QUERY_TOP, SEARCH_OPERATORS, STAGE_WORDS,
    VARIABLES, Word,
};
use crate::monitor::parts::ejson::json_text;
use datardo_shared::json::Json;
use serde::Serialize;

/// What a suggestion is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionKind {
    /// A field.
    Field,
    /// An operator.
    Operator,
    /// A stage.
    Stage,
    /// A value.
    Value,
}

/// One suggestion.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Suggestion {
    /// What the list shows.
    pub label: String,
    /// Its note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What it is.
    pub kind: SuggestionKind,
    /// The text that replaces what was typed.
    pub insert: String,
    /// Where the cursor lands inside `insert`, in UTF-16 units; at its end when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<usize>,
}

/// A suggestion of a key, with the template of its value.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyItem {
    /// The suggestion.
    pub suggestion: Suggestion,
    /// The template of its value (`|` is the cursor).
    pub template: Option<&'static str>,
}

/// What the suggestions are made from: the fields, the search indexes, and the quote the cursor is in.
#[derive(Clone, Copy, Debug)]
pub struct ItemSource<'a> {
    /// The fields.
    pub fields: &'a [FieldHint],
    /// The search indexes.
    pub search_indexes: &'a [SearchIndexHint],
    /// The quote the cursor is in.
    pub quote: Option<&'a str>,
}

/// The text for inside a string delimited by `quote`.
fn escape_in(text: &str, quote: &str) -> String {
    text.replace('\\', "\\\\").split(quote).collect::<Vec<_>>().join(&format!("\\{quote}")).replace('\n', "\\n")
}

/// `JSON.stringify` of a text.
fn quoted(text: &str) -> String {
    json_text(&Json::String(text.to_owned()))
}

/// A text as it is inserted: quoted, or for inside the quote the cursor is in, closed by it.
fn inserted(text: &str, quote: Option<&str>) -> String {
    quote.map_or_else(|| quoted(text), |quote| format!("{}{quote}", escape_in(text, quote)))
}

fn key_item(
    name: &str,
    kind: SuggestionKind,
    quote: Option<&str>,
    detail: Option<String>,
    template: Option<&'static str>,
) -> KeyItem {
    let insert = quote.map_or_else(|| key_text(name), |quote| format!("{}{quote}", escape_in(name, quote)));
    KeyItem { suggestion: Suggestion { label: name.to_owned(), detail, kind, insert, cursor: None }, template }
}

/// What a field is, as the list says it: `string | null · 80%`.
#[must_use]
pub fn field_detail(hint: &FieldHint) -> String {
    let share = (hint.ratio * 100.0 + 0.5).floor();
    let types = if hint.types.is_empty() { "field".to_owned() } else { hint.types.join(" | ") };
    if share < 100.0 { format!("{types} · {share}%") } else { types }
}

fn field_keys(fields: &[FieldHint], prefix: &str, quote: Option<&str>) -> Vec<KeyItem> {
    fields
        .iter()
        .filter_map(|hint| {
            let rest = hint.path.strip_prefix(prefix).filter(|rest| !rest.is_empty())?;
            Some(key_item(rest, SuggestionKind::Field, quote, Some(field_detail(hint)), None))
        })
        .collect()
}

fn word_keys<'w>(words: impl IntoIterator<Item = &'w Word>, quote: Option<&str>, kind: SuggestionKind) -> Vec<KeyItem> {
    words.into_iter().map(|word| key_item(word.name, kind, quote, Some(word.note.to_owned()), word.template)).collect()
}

/// The keys an object can have in the context `place`.
#[must_use]
pub fn key_items(place: &Place, source: ItemSource<'_>) -> Vec<KeyItem> {
    let ItemSource { fields, quote, .. } = source;
    let operator = SuggestionKind::Operator;
    match place {
        Place::Query { prefix, element } => {
            let mut items = field_keys(fields, prefix, quote);
            if element.is_none() {
                items.extend(word_keys(QUERY_TOP, quote, operator));
            } else {
                items.extend(word_keys(QUERY_OPERATORS.iter().chain(QUERY_TOP), quote, operator));
            }
            items
        }
        Place::Field { .. } => word_keys(QUERY_OPERATORS, quote, operator),
        Place::Sort | Place::Project => field_keys(fields, "", quote),
        Place::Expression { .. } => word_keys(EXPRESSION_OPERATORS, quote, operator),
        Place::Stage => word_keys(STAGE_WORDS, quote, SuggestionKind::Stage),
        Place::Group => {
            vec![key_item("_id", SuggestionKind::Field, quote, Some("group key".to_owned()), Some("\"$|\""))]
        }
        Place::Accumulators => word_keys(ACCUMULATORS, quote, operator),
        Place::Options { keys, words, .. } => match words {
            None => keys.iter().map(|key| key_item(key, operator, quote, Some("option".to_owned()), None)).collect(),
            Some(words) => word_keys(*words, quote, operator),
        },
        Place::Search { stage } => {
            let mut items = word_keys(SEARCH_OPERATORS, quote, operator);
            if let Some(stage) = stage {
                items.extend(word_keys(search_stage_options(stage), quote, operator));
            }
            items
        }
        _ => vec![],
    }
}

fn value_suggestion(label: String, detail: Option<String>, kind: SuggestionKind, insert: String) -> Suggestion {
    Suggestion { label, detail, kind, insert, cursor: None }
}

fn field_values(fields: &[FieldHint], field: &str, quote: Option<&str>) -> Vec<Suggestion> {
    let Some(hint) = fields.iter().find(|each| each.path == field) else {
        return vec![];
    };
    hint.values
        .iter()
        .filter(|each| quote.is_none() || each.value.is_string())
        .map(|each| {
            let shown = formatted_value(&each.value, Layout::OneLine);
            let insert = match (quote, each.value.as_str()) {
                (Some(quote), Some(text)) => format!("{}{quote}", escape_in(text, quote)),
                _ => shown.clone(),
            };
            value_suggestion(shown, Some(format!("×{}", each.count)), SuggestionKind::Value, insert)
        })
        .collect()
}

fn expression_values(include: bool, source: ItemSource<'_>) -> Vec<Suggestion> {
    let ItemSource { fields, quote, .. } = source;
    let references = fields
        .iter()
        .map(|hint| (format!("${}", hint.path), field_detail(hint)))
        .chain(VARIABLES.iter().map(|variable| ((*variable).to_owned(), "variable".to_owned())));
    let mut items: Vec<Suggestion> = references
        .map(|(reference, detail)| {
            let insert = inserted(&reference, quote);
            value_suggestion(reference, Some(detail), SuggestionKind::Field, insert)
        })
        .collect();
    if include && quote.is_none() {
        items.extend(
            ["1", "0"]
                .iter()
                .map(|value| value_suggestion((*value).to_owned(), None, SuggestionKind::Value, (*value).to_owned())),
        );
        items.extend(META_ITEMS.iter().map(|(value, detail)| {
            value_suggestion(
                (*value).to_owned(),
                Some((*detail).to_owned()),
                SuggestionKind::Value,
                (*value).to_owned(),
            )
        }));
    }
    items
}

fn index_values(type_: &str, source: ItemSource<'_>) -> Vec<Suggestion> {
    source
        .search_indexes
        .iter()
        .filter(|index| (if index.type_.is_empty() { "search" } else { index.type_.as_str() }) == type_)
        .map(|index| {
            let detail = match &index.status {
                None => index.type_.clone(),
                Some(status) => format!("{} · {status}", index.type_),
            };
            value_suggestion(
                quoted(&index.name),
                Some(detail),
                SuggestionKind::Value,
                inserted(&index.name, source.quote),
            )
        })
        .collect()
}

fn field_names(vector: bool, source: ItemSource<'_>) -> Vec<Suggestion> {
    let fields = source.fields;
    let ordered: Vec<&FieldHint> = if vector {
        fields
            .iter()
            .filter(|hint| hint.vector.is_some())
            .chain(fields.iter().filter(|hint| hint.vector.is_none()))
            .collect()
    } else {
        fields.iter().collect()
    };
    ordered
        .into_iter()
        .map(|hint| {
            let insert = inserted(&hint.path, source.quote);
            value_suggestion(hint.path.clone(), Some(field_detail(hint)), SuggestionKind::Field, insert)
        })
        .collect()
}

/// The values a value can take in the context `place`.
#[must_use]
pub fn value_items(place: &Place, source: ItemSource<'_>) -> Vec<Suggestion> {
    let quote = source.quote;
    match place {
        Place::Field { field } | Place::Value { field } => field_values(source.fields, field, quote),
        Place::Enum { values } => values
            .iter()
            .filter(|value| quote.is_none() || value.starts_with('"'))
            .map(|value| {
                let insert = match quote {
                    None => value.clone(),
                    Some(quote) => {
                        let parsed = serde_json::from_str::<String>(value).unwrap_or_else(|_| value.clone());
                        format!("{parsed}{quote}")
                    }
                };
                value_suggestion(value.clone(), None, SuggestionKind::Value, insert)
            })
            .collect(),
        Place::Expression { include } => expression_values(*include, source),
        Place::Options { value, .. } => value.as_ref().map_or_else(Vec::new, |value| value_items(value, source)),
        Place::SearchIndex { type_ } => index_values(type_, source),
        Place::FieldName { vector } => field_names(*vector, source),
        _ => vec![],
    }
}

/// How well a label matches what was typed; 0 for not at all. A prefix beats a later segment, which beats a part.
#[must_use]
pub fn match_score(label: &str, prefix: &str) -> u32 {
    if prefix.is_empty() {
        return 1;
    }
    let needle = prefix.to_lowercase();
    let bare = label.strip_prefix('"').unwrap_or(label);
    // "$" asks for operators or field references.
    if needle.starts_with('$') && !bare.starts_with('$') {
        return 0;
    }
    let lower_bare = bare.to_lowercase();
    let lower = lower_bare.trim_start_matches('$');
    let word = needle.trim_start_matches('$');
    if label.starts_with(prefix) || bare.starts_with(prefix) {
        return 6;
    }
    if lower.starts_with(word) {
        return 5;
    }
    if lower.split('.').any(|segment| segment.starts_with(word)) {
        return 3;
    }
    if js_length(word) >= 2 && lower.contains(word) { 2 } else { 0 }
}

/// The suggestions that match `prefix`, best first. `colon_follows` is set for keys only: a key gets `: value`, with
/// the template of its value and the cursor where the template says, unless a colon already follows it.
#[must_use]
pub fn ranked(items: &[KeyItem], prefix: &str, colon_follows: Option<bool>) -> Vec<Suggestion> {
    let mut scored: Vec<(&KeyItem, u32)> = items
        .iter()
        .map(|item| (item, match_score(&item.suggestion.label, prefix)))
        .filter(|(item, score)| *score > 0 && item.suggestion.label != prefix)
        .collect();
    // A stable sort keeps the order of the items among the same score.
    scored.sort_by_key(|each| std::cmp::Reverse(each.1));
    scored
        .into_iter()
        .map(|(item, _)| {
            let suggestion = item.suggestion.clone();
            if colon_follows != Some(false) {
                return suggestion;
            }
            let template = item.template.unwrap_or("");
            let caret = template.find('|').map(|index| js_length(&template[..index]));
            let value = template.replacen('|', "", 1);
            let cursor = js_length(&suggestion.insert) + 2 + caret.unwrap_or_else(|| js_length(&value));
            Suggestion { insert: format!("{}: {value}", suggestion.insert), cursor: Some(cursor), ..suggestion }
        })
        .collect()
}
