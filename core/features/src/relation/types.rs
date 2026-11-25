//! Ported from `src/features/relation/types.ts`
//! What the cards of the relation area share: the fields of a sample (`relation.fields`), the candidates that are
//! looked up (`relation.candidates`), the relations found (`relation.detect`), the collections of a database as sampled
//! and the references kept for it (`relation.read`), and the boxes of the diagram (`relation.layout`). Values are
//! canonical Extended JSON (R5.5).

use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// What a value is compared as when it is looked up: numbers of every BSON type are one type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum ReferenceType {
    ObjectId,
    Uuid,
    String,
    Number,
}

/// The distinct sampled values of one type of a field, in the order of the sample.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TypedValues {
    /// The type.
    #[serde(rename = "type")]
    pub type_: ReferenceType,
    /// The values.
    pub values: Vec<Json>,
}

/// A collection a DBRef names: `$ref`, and `$db` when the DBRef has one.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DbRefTarget {
    /// `$ref`.
    pub collection: String,
    /// `$db`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

/// A field of the sampled documents of a collection (`relation.fields`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SampledField {
    /// The dotted path, without array positions, as a filter writes it: `items.productId`.
    pub path: String,
    /// The path with the arrays it goes through: `items[].productId`.
    pub label: String,
    /// 0 for a top-level field.
    pub depth: usize,
    /// The types seen, the most frequent first, with the names of the Schema section and `dbref`.
    pub types: Vec<String>,
    /// The share of the sampled documents that have it, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub share: f64,
    /// Whether it holds several values: an array of values or DBRefs, or a field of the documents of an array.
    pub several: bool,
    /// Per type of `relation.candidates`, up to 100 distinct values.
    pub values: Vec<TypedValues>,
    /// The collections its DBRefs name, in the order of the sample.
    pub dbrefs: Vec<DbRefTarget>,
}

/// A collection or a view of a database, as `relation.read` sampled it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampledCollection {
    /// Its name.
    pub name: String,
    /// For a view, the collection it reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_on: Option<String>,
    /// Whether it is a view.
    pub view: bool,
    /// The estimated number of documents; absent for a view, or when the count failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents: Option<u64>,
    /// The number of documents sampled.
    pub sampled: u64,
    /// Its fields.
    pub fields: Vec<SampledField>,
    /// The fields of its unique indexes of one field (not partial, not `_id`).
    pub unique: Vec<String>,
    /// The server's message when its sample could not be read: it takes no part in the references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
}

/// A field where a candidate may point: a collection and its `_id` or one of its unique fields.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TargetField {
    /// The collection.
    pub collection: String,
    /// The field.
    pub field: String,
}

/// A field whose sampled values are looked up, with the values and where (`relation.candidates`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Candidate {
    /// The collection of the field.
    pub collection: String,
    /// The field.
    pub field: SampledField,
    /// The type of the values.
    #[serde(rename = "type")]
    pub type_: ReferenceType,
    /// Up to 20 values.
    pub values: Vec<Json>,
    /// Where they are looked up.
    pub targets: Vec<TargetField>,
}

/// Of a target field, the values looked up that exist there, as the server gave them back.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FoundValues {
    /// The collection.
    pub collection: String,
    /// The field.
    pub field: String,
    /// The values found.
    pub values: Vec<Json>,
}

/// What kind of relation an arrow is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum RelationKind {
    Reference,
    Dbref,
    View,
}

/// An arrow of the diagram: a reference, a DBRef or a view on its collection (`relation.detect`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    /// The collection it leaves.
    pub from: String,
    /// The path of the field it leaves; empty for a view.
    pub field: String,
    /// The field's label.
    pub field_label: String,
    /// The collection it reaches.
    pub to: String,
    /// The field it reaches: `_id` or a unique field; empty for a view.
    pub to_field: String,
    /// Whether the field holds several references.
    pub several: bool,
    /// What kind of relation it is.
    pub kind: RelationKind,
    /// Of the values looked up, how many were found; 0 for a DBRef or a view.
    pub found: u64,
    /// How many values were looked up.
    pub looked_up: u64,
}

/// The references of a database, as `relation.read` found them with a sample of `sample` documents per collection.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ReferenceGraph {
    /// The database.
    pub database: String,
    /// The documents sampled per collection.
    pub sample: u64,
    /// In order of name; views included.
    pub collections: Vec<SampledCollection>,
    /// The relations.
    pub relations: Vec<Relation>,
}

/// A box of the diagram: where a collection is drawn (the TypeScript's `Box`, a name Rust keeps for its own).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct LayoutBox {
    /// The collection.
    pub name: String,
    /// Its left edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub left: f64,
    /// Its top edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub top: f64,
    /// Its width.
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    /// Its height.
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
}

/// The boxes of the diagram and the size of the whole drawing (`relation.layout`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Layout {
    /// The boxes.
    pub boxes: Vec<LayoutBox>,
    /// The width of the drawing.
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    /// The height of the drawing.
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
}

/// Where a reference leads, or which documents refer to one: a collection and a filter on it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceTarget {
    /// The collection.
    pub collection: String,
    /// The filter as canonical Extended JSON.
    pub filter: Json,
    /// The filter in mongosh syntax.
    pub filter_text: String,
    /// `users._id`, `orders.customer`, `posts.comments[].authorId`.
    pub label: String,
    /// The number of values looked for.
    pub count: u64,
}

/// Texts compared by their UTF-16 code units, as JavaScript's `<` compares them, so that an order does not depend on
/// the system's language (R3.2).
#[must_use]
pub fn compare_text(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_texts_by_their_utf16_code_units() {
        assert_eq!(compare_text("a", "b"), Ordering::Less);
        assert_eq!(compare_text("b", "B"), Ordering::Greater);
        assert_eq!(compare_text("same", "same"), Ordering::Equal);
        // U+FF5E is one code unit above the first of a surrogate pair, though its code point is below.
        assert_eq!(compare_text("\u{FF5E}", "😀"), Ordering::Greater);
    }
}
