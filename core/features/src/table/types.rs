//! Ported from `src/features/table/types.ts`
//! What the table area decides from: the documents of a page, the columns found in them, the columns' layout, the
//! selection of rows. Values are canonical Extended JSON, so that every BSON type is kept (D32).

use crate::js_like::json_text;
use datardo_shared::feature::{After, Answers, AppStep, Context, NO_DANGER, Plan, Undo};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::table::RememberedLayout;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// A document as the table has it.
pub type Document = JsonObject;

/// A column found in a page (`table.detect-columns`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnNode {
    /// The names from the top of the document: `["address", "city"]`.
    pub path: Vec<String>,
    /// The dotted key, as filters and sorts use it: `address.city`.
    pub key: String,
    /// Whether some document of the page has a sub-document with a field here, or an array of them.
    pub expandable: bool,
    /// Whether expanding it gives sub-rows: some document has an array of sub-documents here.
    pub array: bool,
    /// For a column inside the elements of an expanded array: the length of the array's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array_depth: Option<u32>,
    /// The child columns, when it is expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<ColumnNode>>,
}

/// What Datardo remembers of the columns of a collection (`table.columns`): hidden, order, pinned, widths. Keys in
/// `order` are in the order the user put them; siblings follow it, and those not in it follow in their natural order.
/// `pinned` are top-level columns kept at the left while the others scroll sideways; `widths` are set by hand, in
/// px, by key. It is the layout the app's state remembers.
pub type ColumnLayout = RememberedLayout;

/// No layout: the natural order, nothing hidden or pinned, automatic widths.
#[must_use]
pub fn natural_layout() -> ColumnLayout {
    ColumnLayout::default()
}

/// How a row is known in the selection: by its `_id` as Extended JSON, or by its place in the page.
pub type RowKey = String;

/// The selected rows of a tab, and the anchor of `Shift` with a click (`table.selection`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Selection {
    /// The keys of the rows selected.
    pub keys: Vec<RowKey>,
    /// The anchor of `Shift` with a click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<RowKey>,
}

/// No row selected.
#[must_use]
pub fn empty_selection() -> Selection {
    Selection::default()
}

/// The key of a document of a page: `id:` and its `_id`, or `at:` and its place when it has none.
#[must_use]
pub fn row_key_of(document: &Document, index: usize) -> RowKey {
    match document.get("_id") {
        None => format!("at:{index}"),
        Some(id) => format!("id:{}", json_text(id)),
    }
}

/// The modes of a collection tab, which decide what the table offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableMode {
    /// Find.
    Find,
    /// Aggregate.
    Aggregate,
}

/// What the target of the table allows: a collection that can be changed, or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableTarget {
    /// The mode of the tab.
    pub mode: TableMode,
    /// A MongoDB view: nothing is written through it.
    pub view: bool,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// Whether the collection is a time series.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_series: Option<bool>,
}

/// Whether the table offers writing documents: in Find, on a collection that is not a view, through a connection
/// that is not read-only.
#[must_use]
pub fn can_write(target: &TableTarget) -> bool {
    target.mode == TableMode::Find && !target.view && !target.read_only
}

/// Why the plans of the table cannot be undone: they write nothing to a deployment.
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// A plan of the table: no danger, nothing to undo, nothing published.
#[must_use]
pub fn table_plan(title: &str, steps: Vec<AppStep>, after: Vec<After>) -> Plan {
    Plan {
        title: title.to_owned(),
        steps: steps.into_iter().map(datardo_shared::feature::Step::App).collect(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: NOTHING_RECORDED.to_owned() },
        publishes: false,
        after,
    }
}

/// The arguments an Operation was started with (`Intent.args`), as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonObject {
    match answers.get("args") {
        Some(Json::Object(args)) => args.clone(),
        _ => JsonObject::new(),
    }
}

/// A text of the arguments, empty when absent.
#[must_use]
pub fn text_of<'a>(args: &'a JsonObject, name: &str) -> &'a str {
    args.get(name).and_then(Json::as_str).unwrap_or_default()
}

/// The texts of a list of the arguments.
#[must_use]
pub fn texts_of(args: &JsonObject, name: &str) -> Vec<String> {
    match args.get(name) {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// The collection a table shows, and the connection it is on.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct TableCollection {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// The collection of the arguments, or of the target of the context.
#[must_use]
pub fn collection_of(context: &Context, args: &JsonObject) -> TableCollection {
    let (connection, database, collection) = match &context.target {
        Target::Collection { connection, database, collection } => {
            (connection.as_str(), database.as_str(), collection.as_str())
        }
        _ => ("", "", ""),
    };
    let or = |name: &str, fallback: &str| {
        let given = text_of(args, name);
        if given.is_empty() { fallback.to_owned() } else { given.to_owned() }
    };
    TableCollection {
        connection: or("connection", connection),
        database: or("database", database),
        collection: or("collection", collection),
    }
}

/// How a step names a collection: `Local / shop / people`, with the name of the connection.
#[must_use]
pub fn collection_label(context: &Context, place: &TableCollection) -> String {
    let saved =
        context.state.connections.saved.iter().find(|connection| connection.saved.id.as_str() == place.connection);
    let name = saved.map_or(place.connection.as_str(), |connection| connection.saved.name.as_str());
    format!("{name} / {} / {}", place.database, place.collection)
}

/// What is kept of the columns of a collection: the expanded paths, or the layout.
#[derive(Clone, PartialEq, Debug)]
pub enum SavedColumns {
    /// The expanded paths.
    Expanded(Vec<String>),
    /// The layout.
    Layout(ColumnLayout),
}

/// The step that remembers what is kept of the columns of a collection: the expanded paths, or the layout.
#[must_use]
pub fn save_columns_step(step_text: &str, place: &TableCollection, saved: SavedColumns) -> AppStep {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(place.connection.clone()));
    args.insert("database".to_owned(), Json::String(place.database.clone()));
    args.insert("collection".to_owned(), Json::String(place.collection.clone()));
    match saved {
        SavedColumns::Expanded(expanded) => {
            args.insert("expanded".to_owned(), Json::from(expanded));
        }
        SavedColumns::Layout(layout) => {
            args.insert("layout".to_owned(), datardo_shared::json::to_json(&layout));
        }
    }
    AppStep {
        text: step_text.to_owned(),
        on_failure: None,
        group: None,
        action: "table.save-columns".to_owned(),
        args: Json::Object(args),
    }
}

/// An entry of a context menu of the table: what it says, the feature it starts, a submenu; or a separator.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MenuEntry {
    /// An entry.
    Entry {
        /// What it says.
        label: String,
        /// The feature and its place, `table.copy-as@row-menu`.
        element: String,
        /// Its tip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tip: Option<String>,
        /// Shown but not started, with `tip` saying why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        disabled: Option<bool>,
        /// What the feature is started with.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Json>,
        /// Its submenu.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submenu: Option<Vec<MenuEntry>>,
    },
    /// A separator.
    Separator,
}

/// The groups of a menu, empty ones left out, with a separator between two.
#[must_use]
pub fn menu_of(groups: Vec<Vec<MenuEntry>>) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    for (index, group) in groups.into_iter().filter(|group| !group.is_empty()).enumerate() {
        if index > 0 {
            entries.push(MenuEntry::Separator);
        }
        entries.extend(group);
    }
    entries
}

/// Whether a key is `_id` or one of its sub-fields, which are never edited, renamed or removed from the table.
#[must_use]
pub fn is_id_key(key: &str) -> bool {
    key == "_id" || key.starts_with("_id.")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_a_row_by_its_id_or_its_place_and_joins_the_groups_of_a_menu() {
        let with_id = json!({ "_id": { "$numberInt": "1" } });
        assert_eq!(row_key_of(with_id.as_object().unwrap(), 0), "id:{\"$numberInt\":\"1\"}");
        assert_eq!(row_key_of(&JsonObject::new(), 4), "at:4");
        let entry = MenuEntry::Entry {
            label: "Copy".into(),
            element: "table.copy-value@cell-menu".into(),
            tip: None,
            disabled: None,
            args: None,
            submenu: None,
        };
        let menu = menu_of(vec![vec![entry.clone()], vec![], vec![entry]]);
        assert_eq!(
            datardo_shared::json::to_json(&menu),
            json!([
                { "kind": "entry", "label": "Copy", "element": "table.copy-value@cell-menu" },
                { "kind": "separator" },
                { "kind": "entry", "label": "Copy", "element": "table.copy-value@cell-menu" },
            ])
        );
    }
}
