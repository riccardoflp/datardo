//! Ported from `src/features/schema/analysis/details.ts`
//! The details of a type that `schema.analyze` adds when asked (by `transfer.generate`, to make documents that look
//! like those analyzed): every distinct value when they are few, the lengths of strings, the decimals of numbers,
//! whether dates are days, the lengths of arrays, and an example of the other types.

use super::tally::{Seen, TypeTally};
use crate::schema::js;
use crate::schema::types::{BsonType, Extent, TypeDetails, ValueCount, is_value_type};
use datardo_shared::json::{Json, to_json};
use datardo_shared::text_units::{js_number_text, js_slice};

/// At most this many distinct values are given whole.
pub const MOST_POOLED: usize = 200;

/// The characters of JSON the values given whole may take.
pub const MOST_POOLED_CHARACTERS: usize = 50_000;

/// The most frequent lengths of arrays given.
pub const MOST_LENGTHS: usize = 20;

/// The characters of base64 kept of an example binary value (a multiple of 4).
pub const EXAMPLE_CHARACTERS: usize = 256;

/// The values counted, the most frequent first and, with the same count, the first seen first.
#[must_use]
pub fn by_count<'a>(values: impl IntoIterator<Item = &'a Seen>) -> Vec<ValueCount> {
    let mut sorted: Vec<&Seen> = values.into_iter().collect();
    sorted.sort_by_key(|each| std::cmp::Reverse(each.count));
    sorted.into_iter().map(|seen| ValueCount { value: seen.value.clone(), count: seen.count }).collect()
}

fn tenths(value: f64) -> f64 {
    js::round(value * 10.0) / 10.0
}

fn array_details(tally: &TypeTally) -> TypeDetails {
    let mut counts: Vec<(f64, u64)> = Vec::new();
    for length in &tally.lengths {
        match counts.iter_mut().find(|(each, _)| each == length) {
            Some((_, count)) => *count += 1,
            None => counts.push((*length, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.total_cmp(&b.0)));
    let lengths = counts
        .into_iter()
        .take(MOST_LENGTHS)
        .map(|(length, count)| ValueCount { value: serde_json::json!({ "$numberInt": js_number_text(length) }), count })
        .collect();
    TypeDetails { lengths: Some(lengths), ..TypeDetails::default() }
}

/// The first value of another type: a binary value cut, any other kept when it is not long.
fn example_details(example: Option<&Json>) -> TypeDetails {
    if let Some(Json::Object(binary)) =
        example.and_then(|value| value.as_object()).and_then(|value| value.get("$binary"))
        && let Some(base64) = binary.get("base64").and_then(Json::as_str)
        && js::utf16_length(base64) > EXAMPLE_CHARACTERS
    {
        let mut cut = binary.clone();
        cut.insert("base64".to_owned(), Json::String(js_slice(base64, EXAMPLE_CHARACTERS).to_owned()));
        return TypeDetails {
            example: Some(serde_json::json!({ "$binary": Json::Object(cut) })),
            ..TypeDetails::default()
        };
    }
    match example {
        Some(example) if js::utf16_length(&js::stringify(example)) <= 4 * EXAMPLE_CHARACTERS => {
            TypeDetails { example: Some(example.clone()), ..TypeDetails::default() }
        }
        _ => TypeDetails::default(),
    }
}

/// The details of one type.
#[must_use]
pub fn type_details(tally: &TypeTally) -> TypeDetails {
    if tally.type_ == BsonType::Array {
        return array_details(tally);
    }
    if !is_value_type(tally.type_) {
        return example_details(tally.example.as_ref());
    }
    let pooled = (!tally.more && tally.values().len() <= MOST_POOLED).then(|| by_count(tally.values()));
    let values = pooled.filter(|pooled| js::utf16_length(&js::stringify(&to_json(pooled))) <= MOST_POOLED_CHARACTERS);
    #[allow(clippy::cast_precision_loss)]
    let characters = tally.characters.map(|characters| Extent {
        smallest: characters.smallest,
        largest: characters.largest,
        average: tenths(characters.sum / tally.count as f64),
    });
    TypeDetails {
        values,
        characters,
        decimals: matches!(tally.type_, BsonType::Double | BsonType::Decimal).then_some(tally.decimals),
        midnight: (tally.type_ == BsonType::Date && !tally.numbers.is_empty()).then_some(tally.midnight),
        lengths: None,
        example: None,
    }
}
