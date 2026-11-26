//! What the unit tests of the relation area build their inputs from (`test/unit/relation/context.ts`): values as
//! canonical Extended JSON, collections as sampled, relations, and the worked examples of the cards.

use super::fields::fields;
use super::types::{ReferenceGraph, Relation, RelationKind, SampledCollection, SampledField};
use crate::query::mongosh::ejson::{base64_of_bytes, bytes_of_hex};
use datardo_shared::json::Json;
use serde_json::json;
use std::sync::OnceLock;

/// An `ObjectId` whose 24 digits end with `end`.
pub(crate) fn oid(end: &str) -> Json {
    json!({ "$oid": format!("{end:0>24}") })
}

/// `Int32`.
pub(crate) fn int(value: i64) -> Json {
    json!({ "$numberInt": value.to_string() })
}

/// `Int64`.
pub(crate) fn long(value: &str) -> Json {
    json!({ "$numberLong": value })
}

/// A UUID of 16 bytes, from its hexadecimal digits.
pub(crate) fn uuid(hex: &str) -> Json {
    let bytes = bytes_of_hex(&hex.replace('-', "")).unwrap_or_default();
    json!({ "$binary": { "base64": base64_of_bytes(&bytes), "subType": "04" } })
}

/// A collection sampled from these documents, with its unique fields.
pub(crate) fn sampled(name: &str, documents: &[Json], unique: &[&str]) -> SampledCollection {
    SampledCollection {
        name: name.to_owned(),
        view_on: None,
        view: false,
        documents: None,
        sampled: documents.len() as u64,
        fields: fields(documents),
        unique: unique.iter().map(|each| (*each).to_owned()).collect(),
        unreadable: None,
    }
}

/// A collection whose fields are named, one row each, with a sample of one document.
pub(crate) fn with_fields(name: &str, paths: &[String], unique: &[&str]) -> SampledCollection {
    let listed = paths
        .iter()
        .map(|path| SampledField {
            path: path.clone(),
            label: path.clone(),
            depth: path.split('.').count() - 1,
            types: vec![if path == "_id" { "objectId" } else { "string" }.to_owned()],
            share: 1.0,
            several: false,
            values: Vec::new(),
            dbrefs: Vec::new(),
        })
        .collect();
    SampledCollection { fields: listed, ..sampled(name, &[json!({})], unique) }
}

/// A view of `on`.
pub(crate) fn view(name: &str, on: &str) -> SampledCollection {
    SampledCollection {
        name: name.to_owned(),
        view_on: Some(on.to_owned()),
        view: true,
        documents: None,
        sampled: 0,
        fields: Vec::new(),
        unique: Vec::new(),
        unreadable: None,
    }
}

/// A reference from `collection.field` to `collection.field` (`_id` when the field is left out), 20 of 20 found.
pub(crate) fn relation(from: &str, to: &str) -> Relation {
    let (from_collection, field) = from.split_once('.').unwrap_or((from, ""));
    let (to_collection, to_field) = to.split_once('.').unwrap_or((to, ""));
    Relation {
        from: from_collection.to_owned(),
        field: field.to_owned(),
        field_label: field.to_owned(),
        to: to_collection.to_owned(),
        to_field: if to_field.is_empty() { "_id" } else { to_field }.to_owned(),
        several: false,
        kind: RelationKind::Reference,
        found: 20,
        looked_up: 20,
    }
}

/// The relation of the view `view` to the collection `on`.
pub(crate) fn view_relation(view: &str, on: &str) -> Relation {
    Relation {
        field: String::new(),
        field_label: String::new(),
        to_field: String::new(),
        kind: RelationKind::View,
        ..relation(view, on)
    }
}

/// The database of the worked examples of `relation.layout` and `relation.export-mermaid`, without `audit` and `logs`.
pub(crate) fn shop_graph() -> ReferenceGraph {
    ReferenceGraph {
        database: "shop".to_owned(),
        sample: 100,
        collections: vec![
            sampled("customers", &[json!({ "_id": oid("1"), "name": "Ada", "email": "ada@example.com" })], &["email"]),
            sampled(
                "orders",
                &[json!({
                    "_id": oid("2"),
                    "customerId": oid("1"),
                    "productId": "P-1",
                    "total": { "$numberDouble": "12.5" }
                })],
                &[],
            ),
            sampled("products", &[json!({ "_id": "P-1", "name": "Lamp" })], &[]),
        ],
        relations: vec![relation("orders.customerId", "customers._id"), relation("orders.productId", "products._id")],
    }
}

/// The references of the worked examples of `relation.targets` and `relation.referrers`.
pub(crate) fn shop_references() -> Vec<Relation> {
    vec![
        relation("orders.customer", "users._id"),
        relation("orders.customerEmail", "users.email"),
        relation("orders.owner", "users._id"),
        relation("orders.owner", "admins._id"),
        Relation { several: true, ..relation("orders.tagIds", "tags._id") },
        Relation { several: true, ..relation("posts.tagIds", "tags._id") },
        Relation { kind: RelationKind::Dbref, found: 0, looked_up: 0, ..relation("posts.author", "users._id") },
        view_relation("recent", "orders"),
    ]
}

/// The ObjectId of the worked examples, `65f1c0a2b3d4e5f6a7b8c9aa`.
pub(crate) fn ada() -> Json {
    json!({ "$oid": "65f1c0a2b3d4e5f6a7b8c9aa" })
}

/// What the TypeScript gave of the fields, the reads, the drawings and the SVG files of many cases, recorded by
/// `scripts/fixtures/relation.ts` in `tests/fixtures/relation/diagram.json`.
#[allow(clippy::panic)]
pub(crate) fn diagram_fixture() -> &'static Json {
    static RECORDED: OnceLock<Json> = OnceLock::new();
    RECORDED.get_or_init(|| {
        serde_json::from_str(include_str!("../../tests/fixtures/relation/diagram.json"))
            .unwrap_or_else(|error| panic!("diagram.json: {error}"))
    })
}
