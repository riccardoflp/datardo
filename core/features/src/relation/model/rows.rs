//! Ported from `src/features/relation/model/rows.ts`
//! The rows of a box of the diagram: which fields it shows (the keys always, the others in the order of the document
//! up to 14 rows), how a row is written under its parent, its marks, and the box's height. The page, the layout and
//! both exports show the same rows.

use crate::relation::types::{Relation, RelationKind, SampledCollection, SampledField};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The width of a box.
pub const BOX_WIDTH: f64 = 240.0;
/// The height of the head of a box.
pub const HEAD_HEIGHT: f64 = 30.0;
/// The height of a row.
pub const ROW_HEIGHT: f64 = 19.0;
/// What a box adds below its last row.
pub const BOX_BOTTOM: f64 = 8.0;
/// The rows a box shows at most.
pub const MOST_ROWS: usize = 14;

/// The fields a box shows, and how many it leaves out.
#[derive(Clone, PartialEq, Debug)]
pub struct ShownRows<'a> {
    /// The fields shown.
    pub rows: Vec<&'a SampledField>,
    /// How many are left out.
    pub more: usize,
}

/// The keys of a collection: `_id`, its unique fields, the fields its relations leave or reach.
#[must_use]
pub fn keys_of(collection: &SampledCollection, relations: &[Relation]) -> BTreeSet<String> {
    let mut keys: BTreeSet<String> = BTreeSet::from(["_id".to_owned()]);
    keys.extend(collection.unique.iter().cloned());
    for relation in relations.iter().filter(|each| each.kind != RelationKind::View) {
        if relation.from == collection.name {
            keys.insert(relation.field.clone());
        }
        if relation.to == collection.name {
            keys.insert(relation.to_field.clone());
        }
    }
    keys
}

/// The rows of a box: the keys always; the other fields, not sub-documents, fill what is left of the 14 rows.
#[must_use]
pub fn shown_fields<'a>(collection: &'a SampledCollection, relations: &[Relation], keys_only: bool) -> ShownRows<'a> {
    let keys = keys_of(collection, relations);
    let visible: Vec<&SampledField> = collection
        .fields
        .iter()
        .filter(|field| {
            keys.contains(&field.path) || (!keys_only && field.types.first().map(String::as_str) != Some("object"))
        })
        .collect();
    let key_rows = visible.iter().filter(|field| keys.contains(&field.path)).count();
    let mut room = MOST_ROWS.saturating_sub(key_rows);
    let rows: Vec<&SampledField> = visible
        .iter()
        .copied()
        .filter(|field| {
            if keys.contains(&field.path) {
                return true;
            }
            let fits = room > 0;
            room = room.saturating_sub(1);
            fits
        })
        .collect();
    ShownRows { more: visible.len() - rows.len(), rows }
}

/// The text of a row and its indent.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RowLabel {
    /// The text.
    pub text: String,
    /// The indent, in levels.
    pub indent: usize,
}

/// The text of a row: the last part of its path, indented, under its parent's row; the whole label otherwise.
#[must_use]
pub fn row_label(field: &SampledField, rows: &[&SampledField]) -> RowLabel {
    if field.depth == 0 {
        return RowLabel { text: field.label.clone(), indent: 0 };
    }
    let parts: Vec<&str> = field.path.split('.').collect();
    let parent = parts.get(..parts.len() - 1).unwrap_or_default().join(".");
    if rows.iter().any(|row| row.path == parent) {
        let text = field.label.split('.').skip(field.depth).collect::<Vec<_>>().join(".");
        RowLabel { text, indent: field.depth }
    } else {
        RowLabel { text: field.label.clone(), indent: 0 }
    }
}

/// The mark of a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RowMark {
    /// `PK`: the `_id`.
    Pk,
    /// `FK`: a field that refers elsewhere.
    Fk,
    /// `UK`: a unique field.
    Uk,
}

impl RowMark {
    /// The mark as it is written: `PK`, `FK`, `UK`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pk => "PK",
            Self::Fk => "FK",
            Self::Uk => "UK",
        }
    }
}

/// The mark of a row: `PK` for `_id`, `FK` for a field that refers elsewhere, `UK` for a unique field, or none.
#[must_use]
pub fn row_mark(collection: &SampledCollection, relations: &[Relation], field: &SampledField) -> Option<RowMark> {
    if field.path == "_id" {
        return Some(RowMark::Pk);
    }
    if relations
        .iter()
        .any(|each| each.kind != RelationKind::View && each.from == collection.name && each.field == field.path)
    {
        return Some(RowMark::Fk);
    }
    collection.unique.contains(&field.path).then_some(RowMark::Uk)
}

/// The first type of a field that is not `null`; `null` when it has no other, `None` when it has none.
#[must_use]
pub fn first_type(field: &SampledField) -> Option<&str> {
    field.types.iter().find(|type_| *type_ != "null").or_else(|| field.types.first()).map(String::as_str)
}

/// The height of a box: the head, one row per field shown, one more for *+N more fields*, and the bottom. A
/// collection without sampled documents has one row for *empty, or not readable*.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn box_height(collection: &SampledCollection, relations: &[Relation], keys_only: bool) -> f64 {
    let ShownRows { rows, more } = shown_fields(collection, relations, keys_only);
    let lines = if is_empty_box(collection) { 1 } else { rows.len() + usize::from(more > 0) };
    HEAD_HEIGHT + lines as f64 * ROW_HEIGHT + BOX_BOTTOM
}

/// Whether a box says *empty, or not readable*: a collection, not a view, of which no document was sampled.
#[must_use]
pub fn is_empty_box(collection: &SampledCollection) -> bool {
    !collection.view && collection.sampled == 0
}
