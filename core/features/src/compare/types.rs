//! Ported from `src/features/compare/types.ts`
//! What the cards of the compare area share: the two sides of a comparison (a collection of a connection each), the
//! options the page shows, what a comparison found, and the bounds of the cards. Values are canonical Extended JSON
//! (R5.5): an `_id` is `{ "$oid": "…" }`, `{ "$numberInt": "7" }`.

use datardo_shared::feature::Context;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::{ConnectionsState, saved_connection};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Documents compared per side at most (`compare.show`, "The bounds").
pub const MOST_DOCUMENTS: u64 = 1_000_000;

/// Differences of each kind the list shows, and that `compare.read-details` reads again.
pub const SHOWN_PER_KIND: usize = 300;

/// Documents of a side read per batch of `compare.read`.
pub const BATCH_SIZE: u32 = 1000;

/// `_id`s per query when documents are read again or written by `_id`.
pub const IDS_PER_QUERY: usize = 500;

/// Fields listed for one document (`compare.field-diff`).
pub const MOST_FIELD_ROWS: usize = 200;

/// Characters of a document on one side only, in the list.
pub const LONGEST_PREVIEW: usize = 240;

/// A side of the comparison.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Side {
    Left,
    Right,
}

/// The kind of a difference: on both sides and different, or on one side only.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum DifferenceKind {
    Different,
    OnlyLeft,
    OnlyRight,
}

/// A collection (or view) of a saved connection, one side of a comparison.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SideRef {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The collection or view.
    pub collection: String,
    /// Whether it is a view.
    pub view: bool,
}

/// Why the documents of a side can't be changed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ReadOnlyWhy {
    ReadOnly,
    View,
}

/// A side as the page and the confirmations show it, with whether its documents can be changed and why not.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideInfo {
    /// The side.
    #[serde(flatten)]
    pub side: SideRef,
    /// The name of its connection.
    pub connection_name: String,
    /// Why its documents can't be changed: *The connection Production is read-only.*, *recent is a view.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_why: Option<ReadOnlyWhy>,
}

/// The options as the page shows them: the filter and **Ignore** as typed, the two check boxes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonOptions {
    /// The filter, as typed.
    pub filter: String,
    /// **Ignore**, as typed.
    pub ignore: String,
    /// **Ignore field order**.
    pub ignore_order: bool,
    /// **Compare numbers by value**.
    pub numbers_by_value: bool,
}

/// What makes two documents equal (`compare.equality`): the paths left out and the two options.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqualityOptions {
    /// The paths left out.
    pub ignore: Vec<String>,
    /// **Ignore field order**.
    pub ignore_order: bool,
    /// **Compare numbers by value**.
    pub numbers_by_value: bool,
}

/// The four counts of a comparison.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareCounts {
    /// Documents on both sides and equal.
    pub identical: u64,
    /// Documents on both sides and different.
    pub different: u64,
    /// Documents only on the left.
    pub only_left: u64,
    /// Documents only on the right.
    pub only_right: u64,
}

/// One difference: its `_id`, with its BSON type, and its kind.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Difference {
    /// The `_id`, canonical Extended JSON.
    pub id: Json,
    /// Its kind.
    pub kind: DifferenceKind,
}

/// What `compare.read` found: the counts, and every difference in the order of the card.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CompareResult {
    /// The counts.
    pub counts: CompareCounts,
    /// Every difference.
    pub differences: Vec<Difference>,
    /// Whether the comparison had a filter, which the summary says.
    pub filtered: bool,
}

/// The other side.
#[must_use]
pub fn other_side(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// The kind of a difference whose document is only on `side`.
#[must_use]
pub fn only_on(side: Side) -> DifferenceKind {
    match side {
        Side::Left => DifferenceKind::OnlyLeft,
        Side::Right => DifferenceKind::OnlyRight,
    }
}

/// The key of an `_id` that tells two `_id`s apart by type and value: its canonical Extended JSON as text.
#[must_use]
pub fn id_key(id: &Json) -> String {
    id.to_string()
}

/// Whether a value is a JSON object (not an array, not null): a document, or the arguments of a feature.
#[must_use]
pub fn is_json_record(value: &Json) -> bool {
    value.is_object()
}

/// The `_id` of a document; `null` for what is not one.
#[must_use]
pub fn id_of_document(document: &Json) -> Json {
    document.as_object().and_then(|fields| fields.get("_id")).cloned().unwrap_or(Json::Null)
}

/// A side from the arguments of a feature: `{ connection, database, collection, view? }`.
#[must_use]
pub fn read_side(value: &Json) -> Option<SideRef> {
    let fields = value.as_object()?;
    let text = |key: &str| fields.get(key).and_then(Json::as_str).map(str::to_owned);
    Some(SideRef {
        connection: ConnectionId::from(text("connection")?),
        database: text("database")?,
        collection: text("collection")?,
        view: fields.get("view") == Some(&Json::Bool(true)),
    })
}

/// A side as JSON, for the arguments of a read.
#[must_use]
pub fn side_json(side: &SideRef) -> Json {
    json!({
        "connection": side.connection,
        "database": side.database,
        "collection": side.collection,
        "view": side.view,
    })
}

/// The options from the arguments of a feature; what is missing has the page's default.
#[must_use]
pub fn read_options(value: &Json) -> ComparisonOptions {
    let fields = value.as_object();
    let field = |key: &str| fields.and_then(|fields| fields.get(key));
    let text = |key: &str| field(key).and_then(Json::as_str).unwrap_or_default().to_owned();
    ComparisonOptions {
        filter: text("filter"),
        ignore: text("ignore"),
        ignore_order: field("ignoreOrder") != Some(&Json::Bool(false)),
        numbers_by_value: field("numbersByValue") != Some(&Json::Bool(false)),
    }
}

/// A difference from the arguments of a feature.
#[must_use]
pub fn read_difference(value: &Json) -> Option<Difference> {
    let fields = value.as_object()?;
    let id = fields.get("id")?;
    let kind = match fields.get("kind").and_then(Json::as_str)? {
        "different" => DifferenceKind::Different,
        "only-left" => DifferenceKind::OnlyLeft,
        "only-right" => DifferenceKind::OnlyRight,
        _ => return None,
    };
    Some(Difference { id: id.clone(), kind })
}

/// The differences from the arguments of a feature, those that are not one left out.
#[must_use]
pub fn read_differences(value: &Json) -> Vec<Difference> {
    value.as_array().map(|items| items.iter().filter_map(read_difference).collect()).unwrap_or_default()
}

/// A side with how its connection is now: its name, and whether its documents can be changed (D14, R5.2).
#[must_use]
pub fn side_info(context: &Context, side: &SideRef) -> SideInfo {
    side_info_in(&context.state.connections, side)
}

/// A side as the page shows it, from the saved connections: its connection's name and why it can't be changed.
#[must_use]
pub fn side_info_in(connections: &ConnectionsState, side: &SideRef) -> SideInfo {
    let saved = saved_connection(connections, &side.connection);
    let why = if saved.is_some_and(|saved| saved.saved.read_only) {
        Some(ReadOnlyWhy::ReadOnly)
    } else if side.view {
        Some(ReadOnlyWhy::View)
    } else {
        None
    };
    SideInfo {
        side: side.clone(),
        connection_name: saved.map_or_else(|| side.connection.to_string(), |saved| saved.saved.name.clone()),
        read_only_why: why,
    }
}

/// `Local › shop.orders`, as the confirmations and the notifications name a side.
#[must_use]
pub fn side_text(side: &SideInfo) -> String {
    format!("{} › {}.{}", side.connection_name, side.side.database, side.side.collection)
}

/// The target of the collection of a side.
#[must_use]
pub fn side_target(side: &SideRef) -> Target {
    Target::Collection {
        connection: side.connection.clone(),
        database: side.database.clone(),
        collection: side.collection.clone(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;

    #[test]
    fn reads_sides_options_and_differences_from_arguments() {
        let side = read_side(&json!({ "connection": "c-local", "database": "shop", "collection": "orders" })).unwrap();
        assert_eq!(
            side_json(&side),
            json!({ "connection": "c-local", "database": "shop", "collection": "orders", "view": false })
        );
        assert_eq!(read_side(&json!({ "connection": "c-local", "database": "shop" })), None);
        assert_eq!(
            read_options(&json!({ "filter": "{}", "ignoreOrder": false })),
            ComparisonOptions {
                filter: "{}".into(),
                ignore: String::new(),
                ignore_order: false,
                numbers_by_value: true
            }
        );
        let differences = read_differences(&json!([
            { "id": { "$numberInt": "1" }, "kind": "only-left" },
            { "id": 2, "kind": "same" },
            { "kind": "different" },
        ]));
        assert_eq!(to_json(&differences), json!([{ "id": { "$numberInt": "1" }, "kind": "only-left" }]));
        assert_eq!(id_key(&json!({ "$oid": "65f1c0de9a7b4e00012f3a2c" })), r#"{"$oid":"65f1c0de9a7b4e00012f3a2c"}"#);
        assert_eq!(id_of_document(&json!([1])), Json::Null);
    }

    #[test]
    fn says_why_a_side_cannot_be_changed() {
        let side =
            SideRef { connection: "c-gone".into(), database: "shop".into(), collection: "recent".into(), view: true };
        let info = side_info_in(&datardo_shared::state::initial_state().connections, &side);
        assert_eq!(
            to_json(&info),
            json!({ "connection": "c-gone", "database": "shop", "collection": "recent", "view": true, "connectionName": "c-gone", "readOnlyWhy": "view" })
        );
        assert_eq!(side_text(&info), "c-gone › shop.recent");
        assert_eq!(other_side(Side::Left), Side::Right);
        assert_eq!(only_on(Side::Right), DifferenceKind::OnlyRight);
    }
}
