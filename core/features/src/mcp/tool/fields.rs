//! Ported from `src/features/mcp/tool/fields.ts`
//! The fields of a sample of documents, with their BSON types and how often each is present, as `describe_collection`
//! lists them. This is the part of the schema analysis the tool needs; `schema.analyze` (M23) is not built yet, and
//! once it is, the tool takes its result in place of this.

use crate::query::mongosh::ejson::{bson_type, is_subdocument};
use datardo_shared::js::js_entries;
use datardo_shared::js::math_round;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;
use std::collections::HashMap;

/// A field of the sample: its path, the documents that have it, and how many of them have each type.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SampledField {
    /// Its path: `address.city`.
    pub path: String,
    /// The documents that have it.
    pub count: usize,
    /// Each type, with the documents that have the field of that type, the most frequent first.
    pub types: Vec<(String, usize)>,
}

/// Keys in the order they were first set, as a JavaScript `Map` keeps them.
#[derive(Default)]
struct Ordered<T> {
    index: HashMap<String, usize>,
    entries: Vec<(String, T)>,
}

impl<T: Default> Ordered<T> {
    fn entry(&mut self, key: &str) -> &mut T {
        let at = match self.index.get(key) {
            Some(at) => *at,
            None => {
                self.index.insert(key.to_owned(), self.entries.len());
                self.entries.push((key.to_owned(), T::default()));
                self.entries.len() - 1
            }
        };
        &mut self.entries[at].1
    }
}

/// The types of a field met in one document, in the order they were met.
type Seen = Ordered<Vec<&'static str>>;

#[derive(Default)]
struct Tally {
    count: usize,
    types: Ordered<usize>,
}

fn walk(value: &Json, prefix: &str, seen: &mut Seen, tallies: &mut Ordered<Tally>) {
    let Some(object) = value.as_object().filter(|_| is_subdocument(Some(value))) else {
        return;
    };
    for (key, each) in js_entries(object) {
        let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
        let types = seen.entry(&path);
        let name = bson_type(each).as_str();
        if !types.contains(&name) {
            types.push(name);
        }
        tallies.entry(&path);
        match each {
            Json::Array(elements) => {
                for element in elements {
                    walk(element, &path, seen, tallies);
                }
            }
            other => walk(other, &path, seen, tallies),
        }
    }
}

/// The fields of the documents, in the order they were first met, nested ones after their parent.
#[must_use]
pub fn sampled_fields(documents: &[Json]) -> Vec<SampledField> {
    let mut tallies: Ordered<Tally> = Ordered::default();
    for document in documents {
        let mut seen = Seen::default();
        walk(document, "", &mut seen, &mut tallies);
        for (path, types) in &seen.entries {
            let tally = tallies.entry(path);
            tally.count += 1;
            for name in types {
                *tally.types.entry(name) += 1;
            }
        }
    }
    // A parent is met before its fields, so the order of first meeting keeps each field after its parent.
    tallies
        .entries
        .into_iter()
        .map(|(path, tally)| {
            let mut types = tally.types.entries;
            types.sort_by_key(|one| std::cmp::Reverse(one.1));
            SampledField { path, count: tally.count, types }
        })
        .collect()
}

#[allow(clippy::cast_precision_loss)]
fn percent(part: usize, whole: usize) -> String {
    format!("{}%", js_number_text(math_round(part as f64 / whole.max(1) as f64 * 100.0)))
}

/// `- address.city: string 98%, null 2% (100%)`: the types, with their shares when several, and the field's share.
#[must_use]
pub fn field_line(field: &SampledField, sampled: usize) -> String {
    let several = field.types.len() > 1;
    let types: Vec<String> = field
        .types
        .iter()
        .map(|(name, count)| if several { format!("{name} {}", percent(*count, field.count)) } else { name.clone() })
        .collect();
    format!("- {}: {} ({})", field.path, types.join(", "), percent(field.count, sampled))
}
