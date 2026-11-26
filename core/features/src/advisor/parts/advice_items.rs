//! Ported from `src/features/advisor/parts/advice-items.ts`
//! What `advisor.show` shows of each advice, in its list: the collection, the index, why, its queries, and the
//! buttons that act on it (`index.create`, `index.hide`, `index.drop`, and **Open** and **Explain**, which open the
//! slowest operation of a shape with `monitor.open-slow-query`).
//!
//! The TypeScript wrote the date an index was last counted from in the local time of its process; here the zone is
//! given in [`ItemsInput::zone`].

use super::words::{AdvisorControl, StartGiven, ago_text, duration_text, index_label, index_marks, start_control};
use crate::advisor::indexes_to_create::index_key_of_suggested;
use crate::advisor::text;
use crate::advisor::types::{
    AdvisorIndex, AdvisorQuery, CreateAdvice, RedundantAdvice, Scope, UnusedAdvice, UnusedKind,
};
use crate::connection::overview::size_text;
use crate::monitor::parts::units::date_time_text;
use crate::monitor::types::{index_key_document, index_key_text};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{json_quoted, math_round};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use datardo_shared::zone::LocalZone;
use serde::Serialize;

/// The queries an advice shows until **+2 more queries** is clicked.
pub const QUERIES_SHOWN: usize = 3;

/// What the items are drawn for.
#[derive(Clone, PartialEq, Debug)]
pub struct ItemsInput {
    /// The connection.
    pub connection: ConnectionId,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The scope of the page.
    pub scope: Scope,
    /// The time, in milliseconds since 1970.
    pub now: f64,
    /// The advices whose queries are all shown.
    pub expanded: Vec<String>,
    /// The local time zone dates are written in.
    pub zone: LocalZone,
}

/// A query of an advice to create, as one line with its buttons.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct QueryItem {
    /// The kind of its operations.
    pub kind: String,
    /// Its shape.
    pub shape: String,
    /// `7 times · avg 350 ms · 12,000 examined / 20 returned · collection scan`.
    pub details: String,
    /// **Open**.
    pub open: AdvisorControl,
    /// **Explain**.
    pub explain: AdvisorControl,
}

/// An index to create.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct CreateItem {
    /// The advice's identifier.
    pub id: String,
    /// Its collection: `orders`, or `shop.orders` for the scope of a connection.
    pub collection: String,
    /// Its keys: `{ customerId: 1, createdAt: -1 }`.
    pub keys: String,
    /// Why it is to be created.
    pub why: String,
    /// Its queries shown.
    pub queries: Vec<QueryItem>,
    /// **+2 more queries** or **Fewer queries**, when there are more than 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<AdvisorControl>,
    /// **Create index…**.
    pub create: AdvisorControl,
    /// **Copy**.
    pub copy: AdvisorControl,
}

/// A redundant, unused or hidden index.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct IndexItem {
    /// The advice's identifier.
    pub id: String,
    /// Its collection.
    pub collection: String,
    /// Its name and keys: `status_1 { status: 1 }`.
    pub index: String,
    /// `unique · sparse · partial · collation fr · hidden`, those that apply.
    pub marks: String,
    /// Its size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// What it says of it.
    pub lines: Vec<String>,
    /// **Hide** or **Unhide**, and **Drop…**.
    pub buttons: Vec<AdvisorControl>,
}

/// The collection of an advice.
struct On<'a> {
    database: &'a str,
    collection: &'a str,
}

fn collection_text(input: &ItemsInput, advice: &On<'_>) -> String {
    match input.scope {
        Scope::Connection => format!("{}.{}", advice.database, advice.collection),
        _ => advice.collection.to_owned(),
    }
}

fn collection_target(input: &ItemsInput, advice: &On<'_>) -> Target {
    Target::Collection {
        connection: input.connection.clone(),
        database: advice.database.to_owned(),
        collection: advice.collection.to_owned(),
    }
}

fn on(input: &ItemsInput, advice: &On<'_>) -> JsonObject {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(input.connection.as_str().to_owned()));
    args.insert("database".to_owned(), Json::String(advice.database.to_owned()));
    args.insert("collection".to_owned(), Json::String(advice.collection.to_owned()));
    args
}

fn with(mut args: JsonObject, fields: &[(&str, Json)]) -> Json {
    for (name, value) in fields {
        args.insert((*name).to_owned(), value.clone());
    }
    Json::Object(args)
}

/// A count as the texts take it.
fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

/// Why an index is to be created: the reason of its queries, then what it serves.
fn why_text(advice: &CreateAdvice) -> String {
    let reason = if advice.queries.iter().any(|query| query.collection_scan) {
        text::create::COLLECTION_SCAN
    } else if advice.queries.iter().any(|query| query.in_memory_sort) {
        text::create::IN_MEMORY_SORT
    } else {
        text::create::EXAMINED_MANY
    };
    let serves = if advice.queries.len() > 1 {
        text::create::serves_all(count(advice.queries.len()))
    } else {
        text::create::SERVES.to_owned()
    };
    format!("{} {serves}", text::create::why(advice.operations, &duration_text(advice.total_millis), reason))
}

/// `7 times · avg 350 ms · 12,000 examined / 20 returned · collection scan`, per operation.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn query_details(query: &AdvisorQuery) -> String {
    let operations = query.operations as f64;
    let examined = group_thousands(math_round(query.docs_examined / operations));
    let returned = group_thousands(math_round(query.returned / operations));
    let marks: Vec<&str> = [
        query.collection_scan.then_some(text::create::COLLECTION_SCAN_MARK),
        query.in_memory_sort.then_some(text::create::IN_MEMORY_SORT_MARK),
    ]
    .into_iter()
    .flatten()
    .collect();
    let line = text::create::query(query.operations, &duration_text(query.average_millis), &examined, &returned);
    if marks.is_empty() { line } else { format!("{line} · {}", marks.join(", ")) }
}

fn query_item(input: &ItemsInput, advice: &CreateAdvice, query: &AdvisorQuery) -> QueryItem {
    let at = On { database: &advice.database, collection: &advice.collection };
    let opening = |explain: bool| {
        with(
            on(input, &at),
            &[
                ("namespace", Json::String(format!("{}.{}", advice.database, advice.collection))),
                ("kind", Json::String(query.kind.clone())),
                ("query", to_json(&query.example.query)),
                ("explain", Json::Bool(explain)),
            ],
        )
    };
    let target = collection_target(input, &at);
    QueryItem {
        kind: query.kind.clone(),
        shape: query.shape.clone(),
        details: query_details(query),
        open: start_control(StartGiven {
            label: text::create::OPEN.to_owned(),
            element: None,
            feature: "monitor.open-slow-query".to_owned(),
            target: target.clone(),
            args: opening(false),
            tooltip: Some(text::create::OPEN_TOOLTIP.to_owned()),
            read_only: false,
        }),
        explain: start_control(StartGiven {
            label: text::create::EXPLAIN.to_owned(),
            element: None,
            feature: "monitor.open-slow-query".to_owned(),
            target,
            args: opening(true),
            tooltip: Some(text::create::EXPLAIN_TOOLTIP.to_owned()),
            read_only: false,
        }),
    }
}

/// The mongosh command **Copy** copies: `db.getSiblingDB("shop").getCollection("orders").createIndex({ … })`.
#[must_use]
pub fn create_command(advice: &CreateAdvice) -> String {
    format!(
        "db.getSiblingDB({}).getCollection({}).createIndex({})",
        json_quoted(&advice.database),
        json_quoted(&advice.collection),
        index_key_text(&index_key_of_suggested(&advice.keys))
    )
}

/// An index to create, as its list shows it.
#[must_use]
pub fn create_item(input: &ItemsInput, advice: &CreateAdvice) -> CreateItem {
    let at = On { database: &advice.database, collection: &advice.collection };
    let expanded = input.expanded.contains(&advice.id);
    let shown = if expanded { &advice.queries[..] } else { &advice.queries[..advice.queries.len().min(QUERIES_SHOWN)] };
    let hidden = advice.queries.len().saturating_sub(QUERIES_SHOWN);
    let key = index_key_of_suggested(&advice.keys);
    let keys = index_key_text(&key);
    let namespace = format!("{}.{}", advice.database, advice.collection);
    CreateItem {
        id: advice.id.clone(),
        collection: collection_text(input, &at),
        why: why_text(advice),
        queries: shown.iter().map(|query| query_item(input, advice, query)).collect(),
        more: (hidden > 0).then(|| AdvisorControl::Toggle {
            label: if expanded { text::create::FEWER.to_owned() } else { text::create::more(count(hidden)) },
            advice: advice.id.clone(),
        }),
        create: start_control(StartGiven {
            label: text::create::CREATE_INDEX.to_owned(),
            element: None,
            feature: "index.create".to_owned(),
            target: collection_target(input, &at),
            args: with(on(input, &at), &[("keys", index_key_document(&key))]),
            tooltip: Some(text::create::create_tooltip(&keys, &namespace)),
            read_only: input.read_only,
        }),
        copy: AdvisorControl::Copy {
            label: text::create::COPY.to_owned(),
            tooltip: text::create::COPY_TOOLTIP.to_owned(),
            text: create_command(advice),
        },
        keys,
    }
}

fn index_buttons(input: &ItemsInput, at: &On<'_>, index: &AdvisorIndex, reason: &str) -> Vec<AdvisorControl> {
    let target = collection_target(input, at);
    // `index.hide` and `index.drop` take the index as `index`, and the reason of the advice as `advice`, which begins
    // the confirmation of the drop and makes the hide say what it did.
    let args = with(
        on(input, at),
        &[("index", Json::String(index.name.clone())), ("advice", Json::String(reason.to_owned()))],
    );
    let hidden = index.hidden;
    let hide_args = match &args {
        Json::Object(fields) => with(fields.clone(), &[("hidden", Json::Bool(!hidden))]),
        other => other.clone(),
    };
    vec![
        start_control(StartGiven {
            label: if hidden { text::buttons::UNHIDE } else { text::buttons::HIDE }.to_owned(),
            element: None,
            feature: "index.hide".to_owned(),
            target: target.clone(),
            args: hide_args,
            tooltip: Some(if hidden { text::buttons::UNHIDE_TOOLTIP } else { text::buttons::HIDE_TOOLTIP }.to_owned()),
            read_only: input.read_only,
        }),
        start_control(StartGiven {
            label: text::buttons::DROP.to_owned(),
            element: None,
            feature: "index.drop".to_owned(),
            target,
            args,
            tooltip: None,
            read_only: input.read_only,
        }),
    ]
}

fn index_item(input: &ItemsInput, id: &str, at: &On<'_>, index: &AdvisorIndex, lines: Vec<String>) -> IndexItem {
    IndexItem {
        id: id.to_owned(),
        collection: collection_text(input, at),
        index: index_label(index),
        marks: index_marks(index),
        size: index.size.map(size_text),
        lines,
        buttons: vec![],
    }
}

/// A count of uses as the text takes it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a whole count of uses")]
fn uses_count(uses: f64) -> u64 {
    uses as u64
}

/// A redundant index, as its list shows it.
#[must_use]
pub fn redundant_item(input: &ItemsInput, advice: &RedundantAdvice) -> IndexItem {
    let at = On { database: &advice.database, collection: &advice.collection };
    let by = index_label(&advice.by);
    let mut lines = vec![text::redundant::why(&by)];
    if let (Some(uses), Some(since)) = (advice.index.uses, advice.index.since) {
        lines.push(text::redundant::used(uses_count(uses), &ago_text(input.now - since)));
    }
    IndexItem {
        buttons: index_buttons(input, &at, &advice.index, &text::redundant::drop_reason(&by)),
        ..index_item(input, &advice.id, &at, &advice.index, lines)
    }
}

/// An unused or a hidden index, as its list shows it.
#[must_use]
pub fn unused_item(input: &ItemsInput, advice: &UnusedAdvice) -> IndexItem {
    let at = On { database: &advice.database, collection: &advice.collection };
    if advice.kind == UnusedKind::Hidden {
        let item = index_item(input, &advice.id, &at, &advice.index, vec![text::unused::HIDDEN.to_owned()]);
        return IndexItem {
            buttons: index_buttons(input, &at, &advice.index, text::unused::HIDDEN_DROP_REASON),
            ..item
        };
    }
    let (line, reason) = match advice.index.since {
        None => (text::unused::SINCE_START.to_owned(), text::unused::SINCE_START.to_owned()),
        Some(since) => {
            let ago = ago_text(input.now - since);
            (text::unused::since(&ago, &date_time_text(since, &input.zone)), text::unused::drop_reason(&ago))
        }
    };
    let item = index_item(input, &advice.id, &at, &advice.index, vec![line]);
    IndexItem { buttons: index_buttons(input, &at, &advice.index, &reason), ..item }
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/advisor/show.test.ts` whose subject is the items of the lists.

    mod advisor_show {
        use super::super::*;
        use crate::advisor::analyze::advice;
        use crate::advisor::testing::{
            DAY, MEGABYTE, OperationGiven, create_advice, index, items_input, operation, orders, shop,
        };
        use crate::advisor::types::Advice;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::parts::ejson::int;
        use crate::monitor::testing::{NOW, local};
        use serde_json::json;

        #[test]
        fn an_advice_with_5_query_shapes_shows_3_and_2_more_queries_after_a_click_5_and_fewer_queries() {
            let fields = ["a", "b", "c", "d", "e"];
            let operations: Vec<_> = (0..fields.len())
                .map(|at| {
                    let mut filter = json!({ "kind": "x" });
                    for field in &fields[..=at] {
                        if let Some(record) = filter.as_object_mut() {
                            record.insert((*field).to_owned(), json!({ "$gt": int(1.0) }));
                        }
                    }
                    #[allow(clippy::cast_precision_loss)]
                    let millis = 100.0 + at as f64;
                    operation(&OperationGiven {
                        filter: Some(filter),
                        millis: Some(millis),
                        ..OperationGiven::default()
                    })
                })
                .collect();
            let first = advice(&[orders()], &operations, NOW)
                .advices
                .into_iter()
                .find_map(|each| match each {
                    Advice::Create(advice) => Some(*advice),
                    _ => None,
                })
                .unwrap();
            assert_eq!(first.queries.len(), 5);
            let folded = create_item(&items_input(shop(), false), &first);
            assert_eq!(folded.queries.len(), 3);
            assert_json(&folded.more, &json!({ "kind": "toggle", "label": "+2 more queries", "advice": first.id }));
            let unfolded =
                create_item(&ItemsInput { expanded: vec![first.id.clone()], ..items_input(shop(), false) }, &first);
            assert_eq!(unfolded.queries.len(), 5);
            assert_match(&unfolded.more, &json!({ "label": "Fewer queries" }));
        }

        #[test]
        fn _7_operations_2_450_ms_84_000_examined_and_140_returned_with_a_collection_scan() {
            let query = AdvisorQuery {
                kind: "find".to_owned(),
                shape: "{ customerId: ? }".to_owned(),
                operations: 7,
                total_millis: 2450.0,
                average_millis: 350.0,
                docs_examined: 84_000.0,
                returned: 140.0,
                collection_scan: true,
                in_memory_sort: false,
                example: operation(&OperationGiven::default()),
            };
            assert_eq!(query_details(&query), "7 times · avg 350 ms · 12,000 examined / 20 returned · collection scan");
        }

        #[test]
        fn why_an_index_is_to_be_created_with_its_reason_and_what_it_serves() {
            assert_eq!(
                create_item(&items_input(shop(), false), &create_advice()).why,
                "7 slow operations, 2.5 s in total, read the whole collection. This index (equality fields, then sort, then range) can serve it."
            );
        }

        #[test]
        fn copy_puts_the_create_index_command_on_the_clipboard_also_on_a_read_only_connection() {
            let command =
                "db.getSiblingDB(\"shop\").getCollection(\"orders\").createIndex({ customerId: 1, createdAt: -1 })";
            assert_json(
                &create_item(&items_input(shop(), false), &create_advice()).copy,
                &json!({ "kind": "copy", "label": "Copy", "tooltip": "Copy the mongosh command", "text": command }),
            );
            assert_match(&create_item(&items_input(shop(), true), &create_advice()).copy, &json!({ "text": command }));
        }

        #[test]
        fn create_index_starts_index_create_on_shop_orders_with_customer_id_ascending_and_created_at_descending() {
            assert_json(
                &create_item(&items_input(shop(), false), &create_advice()).create,
                &json!({
                    "kind": "start",
                    "label": "Create index…",
                    "feature": "index.create",
                    "target": { "kind": "collection", "connection": local().saved.id, "database": "shop", "collection": "orders" },
                    "args": {
                        "connection": local().saved.id,
                        "database": "shop",
                        "collection": "orders",
                        "keys": { "customerId": int(1.0), "createdAt": int(-1.0) },
                    },
                    "tooltip": "Create { customerId: 1, createdAt: -1 } on shop.orders",
                    "enabled": true,
                }),
            );
        }

        #[test]
        fn drop_on_an_unused_index_starts_index_drop_with_the_reason_no_query_used_it_since_12_days_ago() {
            let unused = UnusedAdvice {
                kind: UnusedKind::Unused,
                id: "unused:shop.orders:note_1".to_owned(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                index: index(
                    "note_1",
                    &json!({ "note": 1 }),
                    &json!({ "uses": 0, "since": NOW - 12.0 * DAY, "size": 2.0 * MEGABYTE }),
                ),
            };
            let item = unused_item(&items_input(shop(), false), &unused);
            assert_match(
                &item.buttons[1],
                &json!({
                    "label": "Drop…",
                    "feature": "index.drop",
                    "args": {
                        "database": "shop",
                        "collection": "orders",
                        "index": "note_1",
                        "advice": "No query used it since 12 days ago.",
                    },
                    "enabled": true,
                }),
            );
            assert_eq!(item.size.as_deref(), Some("2.0 MB"));
        }

        #[test]
        fn open_and_explain_open_the_slowest_operation_of_a_find_with_its_filter_and_sort() {
            let item = create_item(&items_input(shop(), false), &create_advice());
            let query = &item.queries[0];
            assert_match(
                &query.open,
                &json!({
                    "label": "Open",
                    "feature": "monitor.open-slow-query",
                    "args": {
                        "namespace": "shop.orders",
                        "kind": "find",
                        "query": { "filter": { "customerId": int(42.0) }, "sort": { "createdAt": int(-1.0) } },
                        "explain": false,
                    },
                    "enabled": true,
                }),
            );
            assert_match(&query.explain, &json!({ "label": "Explain", "args": { "explain": true }, "enabled": true }));
        }
    }
}
