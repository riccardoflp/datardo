//! Ported from `src/features/search/model/groups.ts`
//! The results of the Search documents page: one group per collection that has at least one matching document or
//! could not be read, in the order of `search.collections`, each with its head, its first 50 items and the line of the
//! documents beyond them; and the controls of each, with the intents they send (`search.show`, "A group").

use super::super::scan::SHOWN_PER_COLLECTION;
use super::super::text::{group, kinds};
use super::super::types::{CollectionScan, CollectionState, SearchMatch, SearchResult, SearchRun};
use super::summary::head_parts;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject, js_number};
use serde::{Deserialize, Serialize};

/// **Open in collection**, on a group's head, after *+12 more documents —*, and in the menu of an item.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OpenControl {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// `search.open-in-collection`.
    pub feature: String,
    /// `search.open-in-collection@list` or `search.open-in-collection@item-menu`.
    pub element: String,
    /// What the feature is started with.
    pub args: Json,
}

/// **Copy _id**, beside an item's `_id` and in its menu.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CopyControl {
    /// Its text.
    pub label: String,
    /// `search.copy-id`.
    pub feature: String,
    /// `search.copy-id@list` or `search.copy-id@item-menu`.
    pub element: String,
    /// What the feature is started with.
    pub args: Json,
}

/// One line of an item: the path, the kind when it is not a string, and the text around the match.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MatchLine {
    /// The dotted path.
    pub path: String,
    /// The kind, when it is not a string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The text before the match.
    pub before: String,
    /// The text matched.
    #[serde(rename = "match")]
    pub r#match: String,
    /// The text after the match.
    pub after: String,
}

/// A control that starts a feature with arguments: what a click on an item does.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct InspectControl {
    /// `document.inspect`.
    pub feature: String,
    /// What the feature is started with.
    pub args: Json,
}

/// **Open document**: a double click, `Enter`, or the entry of an item's menu.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OpenDocumentControl {
    /// Its text.
    pub label: String,
    /// `document.open`.
    pub feature: String,
    /// What the feature is started with.
    pub args: Json,
}

/// The menu of an item.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ItemMenu {
    /// **Open in collection**.
    pub open: OpenControl,
    /// **Copy _id**.
    pub copy: CopyControl,
}

/// A document found, as an item of its group.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    /// The `_id` in mongosh syntax.
    pub id_text: String,
    /// Whether it is the item selected.
    pub selected: bool,
    /// **Copy _id** beside the `_id`.
    pub copy: CopyControl,
    /// Its lines.
    pub lines: Vec<MatchLine>,
    /// *+3 more matches in this document*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_matches: Option<String>,
    /// A click or the arrow keys: the document in the inspector island.
    pub inspect: InspectControl,
    /// A double click, `Enter`, or **Open document** in its menu: the document in a document tab.
    pub open: OpenDocumentControl,
    /// Its menu.
    pub menu: ItemMenu,
}

/// *+12 more documents — Open in collection*.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MoreLine {
    /// *+12 more documents —*.
    pub text: String,
    /// **Open in collection**.
    pub open: OpenControl,
}

/// A group of the results.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GroupView {
    /// `shop.orders`, which names the group whatever **In** says.
    pub key: String,
    /// The name shown: `shop.orders` when **In** is **Every database**, `orders` otherwise.
    pub name: String,
    /// Whether the collection is a view.
    pub view: bool,
    /// Whether the group is folded.
    pub folded: bool,
    /// What its head says after its name.
    pub head: Vec<String>,
    /// **Open in collection** on its head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenControl>,
    /// Its items.
    pub items: Vec<ItemView>,
    /// *+12 more documents — Open in collection*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<MoreLine>,
}

/// The item selected: its group and its `_id` in mongosh syntax.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedItem {
    /// The group's key.
    pub key: String,
    /// The `_id` in mongosh syntax.
    pub id_text: String,
}

/// What the groups are drawn from, beside the search.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupsInput {
    /// The connection.
    pub connection: ConnectionId,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The keys of the groups folded.
    pub folded: Vec<String>,
    /// The item selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<SelectedItem>,
}

fn namespace_of(scan: &CollectionScan) -> String {
    format!("{}.{}", scan.collection.database, scan.collection.collection)
}

fn place_args(input: &GroupsInput, scan: &CollectionScan) -> JsonObject {
    let mut place = JsonObject::new();
    place.insert("connection".to_owned(), Json::String(input.connection.to_string()));
    place.insert("database".to_owned(), Json::String(scan.collection.database.clone()));
    place.insert("collection".to_owned(), Json::String(scan.collection.collection.clone()));
    place
}

/// The place with more fields after it.
fn with(mut place: JsonObject, more: Vec<(&str, Json)>) -> Json {
    for (key, value) in more {
        place.insert(key.to_owned(), value);
    }
    Json::Object(place)
}

fn group_open(input: &GroupsInput, scan: &CollectionScan) -> OpenControl {
    OpenControl {
        label: group::OPEN_IN_COLLECTION.to_owned(),
        tooltip: Some(group::open_tooltip(&namespace_of(scan))),
        feature: "search.open-in-collection".to_owned(),
        element: "search.open-in-collection@list".to_owned(),
        args: with(
            place_args(input, scan),
            vec![("ids", Json::Array(scan.ids.clone())), ("found", js_number(scan.found))],
        ),
    }
}

fn line_of(found: &SearchMatch) -> MatchLine {
    let kind = kinds::of(found.kind);
    MatchLine {
        path: found.path.clone(),
        kind: if kind.is_empty() { None } else { Some(kind.to_owned()) },
        before: found.before.clone(),
        r#match: found.r#match.clone(),
        after: found.after.clone(),
    }
}

fn copy_of(result: &SearchResult, element: &str) -> CopyControl {
    let mut args = JsonObject::new();
    args.insert("id".to_owned(), result.id.clone());
    CopyControl {
        label: group::COPY_ID.to_owned(),
        feature: "search.copy-id".to_owned(),
        element: element.to_owned(),
        args: Json::Object(args),
    }
}

fn item_of(input: &GroupsInput, scan: &CollectionScan, result: &SearchResult) -> ItemView {
    let place = place_args(input, scan);
    let read_only = input.read_only || scan.collection.view;
    let key = namespace_of(scan);
    ItemView {
        id_text: result.id_text.clone(),
        selected: input
            .selected
            .as_ref()
            .is_some_and(|selected| selected.key == key && selected.id_text == result.id_text),
        copy: copy_of(result, "search.copy-id@list"),
        lines: result.matches.iter().map(line_of).collect(),
        more_matches: (result.more > 0.0).then(|| group::more_matches(result.more)),
        inspect: InspectControl {
            feature: "document.inspect".to_owned(),
            args: with(place.clone(), vec![("id", result.id.clone()), ("view", Json::Bool(scan.collection.view))]),
        },
        open: OpenDocumentControl {
            label: group::OPEN_DOCUMENT.to_owned(),
            feature: "document.open".to_owned(),
            args: with(place.clone(), vec![("id", result.id.clone()), ("readOnly", Json::Bool(read_only))]),
        },
        menu: ItemMenu {
            open: OpenControl {
                label: group::OPEN_IN_COLLECTION.to_owned(),
                tooltip: None,
                feature: "search.open-in-collection".to_owned(),
                element: "search.open-in-collection@item-menu".to_owned(),
                args: with(place, vec![("id", result.id.clone())]),
            },
            copy: copy_of(result, "search.copy-id@item-menu"),
        },
    }
}

fn group_of(input: &GroupsInput, run: &SearchRun, scan: &CollectionScan) -> GroupView {
    let key = namespace_of(scan);
    let open = (scan.found > 0.0).then(|| group_open(input, scan));
    #[allow(clippy::cast_precision_loss, reason = "50 results")]
    let beyond = scan.found - scan.found.min(SHOWN_PER_COLLECTION as f64);
    let more = match &open {
        Some(open) if beyond > 0.0 => Some(MoreLine { text: group::more_documents(beyond), open: open.clone() }),
        _ => None,
    };
    GroupView {
        name: if run.every_database { key.clone() } else { scan.collection.collection.clone() },
        folded: input.folded.contains(&key),
        key,
        view: scan.collection.view,
        head: head_parts(scan),
        open,
        items: scan.results.iter().map(|result| item_of(input, scan, result)).collect(),
        more,
    }
}

/// The groups of a search: the collections with a matching document or that could not be read.
#[must_use]
pub fn groups_of(input: &GroupsInput, run: &SearchRun) -> Vec<GroupView> {
    run.scans
        .iter()
        .filter(|scan| scan.found > 0.0 || matches!(scan.state, CollectionState::Error { .. }))
        .map(|scan| group_of(input, run, scan))
        .collect()
}
