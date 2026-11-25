//! Ported from `src/features/tree/types.ts`
//! What the features of the tree area share: what their reads give, what the window keeps of the tree island of each
//! connection, the nodes and lines the views return with the controls they carry, and the identifiers of the nodes.
//! With them, the few rules of JavaScript the reads of the tree follow to read replies exactly as TypeScript did:
//! `Number` of a text, `Math.round`, `String` of a value, `TextDecoder`, and the order of `localeCompare`.

use super::text;
use datardo_shared::color::ConnectionColor;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::ErrorTag;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Bytes, Json, JsonObject, json_bytes, serialize_js_number, to_json};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::nav::Pin;
use datardo_shared::state::tabs::{TabShows, connection_of_shows};
use datardo_shared::state::{AppState, JsNumber, Record};
use datardo_shared::target::Target;
use datardo_shared::text_units::{js_number_text, js_trim};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// Something the tree reads: not read yet, being read (since when), read, or failed with the server's message. Its
/// default is [`Loadable::Idle`], nothing read yet (`idle` in TypeScript).
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Loadable<T> {
    /// Nothing read yet.
    #[default]
    Idle,
    /// Being read.
    Loading {
        /// Since when, in milliseconds since 1970.
        #[serde(serialize_with = "serialize_js_number")]
        since: f64,
        /// What was read before, shown meanwhile.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<T>,
    },
    /// Read.
    Loaded {
        /// What was read.
        value: T,
    },
    /// Failed.
    Failed {
        /// The server's message.
        message: String,
    },
}

/// A request of a read that failed, given to `parse` in place of its reply: the error of the server, without secrets.
/// The tree's reads say what such a reply means (`tree.list-databases`, `tree.count`, `tree.redis-databases`). The
/// runner gives it as [`datardo_shared::feature::Reply::Failed`], whose JSON this is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FailedReply {
    /// Always `"error"`.
    pub kind: ErrorTag,
    /// The server's message.
    pub message: String,
}

/// The kinds of the entries of a MongoDB database, from the `type` of `listCollections`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionKind {
    /// A collection.
    Collection,
    /// A view.
    View,
    /// A time series collection.
    Timeseries,
}

/// A MongoDB database, with its size on disk when the server said it (`tree.list-databases`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MongoDatabase {
    /// Its name.
    pub name: String,
    /// Its size on disk, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_on_disk: Option<JsNumber>,
}

/// A collection, a view or a time series collection of a database (`tree.list-collections`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionEntry {
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: CollectionKind,
    /// Whether its name starts with `system.`: listed last, dimmed.
    pub system: bool,
}

/// What a database holds, in the order of the tree: its buckets by name, then its entries (`tree.list-collections`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct DatabaseContents {
    /// The names of its GridFS buckets.
    pub buckets: Vec<String>,
    /// Its collections, views and time series collections.
    pub entries: Vec<CollectionEntry>,
}

/// A Redis database and what `INFO keyspace` says of it (`tree.redis-databases`).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisDatabase {
    /// Its number.
    pub number: JsNumber,
    /// How many keys it holds.
    pub keys: JsNumber,
    /// How many of them have an expiry.
    pub expires: JsNumber,
    /// The average time to live of the keys with an expiry, in milliseconds.
    pub average_ttl_ms: JsNumber,
}

/// The databases of a Redis server: how many it has, and each from 0 to that number less one.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RedisDatabases {
    /// How many.
    pub count: u64,
    /// Each, by its number.
    pub databases: Vec<RedisDatabase>,
}

/// How a run of a scan ended.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEnd {
    /// The cursor came back `0`.
    Whole,
    /// The run ended, or was cancelled, and **Load more** goes on.
    Paused,
}

/// The keys a scan of one database has seen so far (`tree.scan-namespaces`). Never written to disk.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeyScan {
    /// The names seen, as bytes, each once, in the order they came.
    pub keys: Vec<Bytes>,
    /// The names seen, as the hexadecimal of their bytes: a name returned twice is counted once. TypeScript holds a
    /// `Set`, which `JSON.stringify` writes `{}`; here the list of the names, sorted.
    pub seen: BTreeSet<String>,
    /// Where the next call starts; `0` once the scan reached the end.
    pub cursor: String,
    /// How many keys the calls of this run returned: a run stops once 10,000 were.
    pub returned: u64,
    /// `whole`: the cursor came back `0`; `paused`: the run ended, or was cancelled, and **Load more** goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<ScanEnd>,
}

/// Since when the calls of a scan are being made.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Scanning {
    /// In milliseconds since 1970, for **Loading…** after 200 ms.
    #[serde(serialize_with = "serialize_js_number")]
    pub since: f64,
}

/// A scan of a database and what it is doing now.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScanState {
    /// The scan.
    pub scan: KeyScan,
    /// While calls are being made: since when, for **Loading…** after 200 ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanning: Option<Scanning>,
    /// The server's message when a call failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// What the tree of a MongoDB connection has read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct MongoTreeData {
    /// The databases.
    pub databases: Loadable<Vec<MongoDatabase>>,
    /// By database name.
    pub contents: Record<Loadable<DatabaseContents>>,
    /// The counts that arrived, by `<database>.<collection>`.
    pub counts: Record<JsNumber>,
}

/// What the tree of a Redis connection has read.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RedisTreeData {
    /// The databases.
    pub databases: Loadable<RedisDatabases>,
    /// By database number.
    pub scans: Record<ScanState>,
}

/// The three parts of the tree island.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartName {
    /// The pinned items.
    Pinned,
    /// The databases.
    Databases,
    /// The pages.
    Pages,
}

/// The filter of a tree island.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct TreeFilter {
    /// Whether its field is open.
    pub open: bool,
    /// The text that applies (300 ms after the last key).
    pub text: String,
}

/// The tree island of one connection as the window keeps it until Datardo quits: which nodes are expanded, the
/// selection, the parts collapsed, the filter, and what was read. None of it is saved. Its default is
/// [`fresh_island`].
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeIsland {
    /// The identifiers of the nodes expanded.
    pub expanded: Vec<String>,
    /// The node selected, which is also the anchor of `Shift` (`tree.select`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// The nodes selected together with `Ctrl` and `Shift` (`tree.select`), which may leave out the anchor; absent
    /// while `selected` alone is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Vec<String>>,
    /// The parts collapsed.
    pub collapsed_parts: Vec<PartName>,
    /// The filter.
    pub filter: TreeFilter,
    /// What the tree of a MongoDB connection read.
    pub mongodb: MongoTreeData,
    /// What the tree of a Redis connection read.
    pub redis: RedisTreeData,
}

/// The tree island of a connection never shown.
#[must_use]
pub fn fresh_island() -> TreeIsland {
    TreeIsland::default()
}

/// What the views of the tree are computed from.
#[derive(Clone, Copy)]
pub struct TreeInput<'a> {
    /// The app's state.
    pub state: &'a AppState,
    /// The tree island of the current connection.
    pub island: &'a TreeIsland,
    /// The time, in milliseconds since 1970, for **Loading…** after 200 ms.
    pub now: f64,
    /// Whether a feature is built: an entry of a menu is shown only when the feature it starts is (roadmap, M8).
    pub is_available: &'a dyn Fn(&str) -> bool,
}

/// What a node of the tree stands for.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum NodeRef {
    /// A MongoDB database.
    Database {
        /// Its name.
        database: String,
    },
    /// A collection, a view or a time series collection.
    Collection {
        /// Its database.
        database: String,
        /// Its name.
        name: String,
        /// Its kind.
        collection_kind: CollectionKind,
        /// Whether its name starts with `system.`.
        system: bool,
    },
    /// A GridFS bucket.
    Bucket {
        /// Its database.
        database: String,
        /// Its name.
        name: String,
    },
    /// A Redis database.
    RedisDatabase {
        /// Its number.
        database: u32,
    },
    /// A namespace of keys.
    Namespace {
        /// Its database.
        database: u32,
        /// The prefix as text (`value.format` writes bytes that are not text).
        prefix: String,
        /// The prefix as the hexadecimal of its bytes.
        prefix_hex: String,
        /// Its pattern.
        pattern: String,
    },
    /// The node of the Redis databases with no key.
    EmptyDatabases {
        /// How many.
        count: u32,
    },
    /// A pinned item.
    Pin {
        /// The pin.
        pin: Pin,
    },
    /// A page.
    Page {
        /// The page.
        page: String,
    },
    /// The heading of a part.
    Heading {
        /// The part.
        part: PartName,
    },
}

fn part_name(part: PartName) -> &'static str {
    match part {
        PartName::Pinned => "pinned",
        PartName::Databases => "databases",
        PartName::Pages => "pages",
    }
}

/// The identifier of a node, unique in the tree island of a connection.
#[must_use]
pub fn node_id(node: &NodeRef) -> String {
    match node {
        NodeRef::Database { database } => format!("database:{database}"),
        NodeRef::Collection { database, name, .. } => format!("collection:{database}.{name}"),
        NodeRef::Bucket { database, name } => format!("bucket:{database}.{name}"),
        NodeRef::RedisDatabase { database } => format!("redis-database:{database}"),
        NodeRef::Namespace { database, prefix_hex, .. } => format!("namespace:{database}:{prefix_hex}"),
        NodeRef::EmptyDatabases { .. } => "empty-databases".to_owned(),
        NodeRef::Pin { pin } => format!("pin:{}", to_json(pin)),
        NodeRef::Page { page } => format!("page:{page}"),
        NodeRef::Heading { part } => format!("heading:{}", part_name(*part)),
    }
}

/// What a control of the window does itself.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowAction {
    /// Collapses every node.
    CollapseAll,
    /// Opens the filter.
    OpenFilter,
    /// Clears the filter.
    ClearFilter,
}

/// A control of the tree: a feature it starts with an intent, or something the window does itself.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Control {
    /// Starts a feature.
    Start {
        /// Its text.
        label: String,
        /// The control's identifier, written whole, as `data-feature` carries it.
        element: String,
        /// The feature.
        feature: String,
        /// On what.
        target: Target,
        /// With what.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Json>,
    },
    /// Something the window does itself.
    Window {
        /// Its text.
        label: String,
        /// The control's identifier.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// What it does.
        action: WindowAction,
    },
}

/// A node of the tree: something of the connection, a pinned item, a page. In JSON, with `kind: "node"`, as a
/// [`TreeItem`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeNode {
    /// Its identifier.
    pub id: String,
    /// The node it is under, absent at the top of a part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// From 1, as `aria-level` says it.
    pub level: u32,
    /// What it stands for.
    #[serde(rename = "ref")]
    pub node: NodeRef,
    /// Its name.
    pub name: String,
    /// The Codicon drawn for it.
    pub icon: String,
    /// The color its icon is drawn in: that of its collection or database, their own (`tree.color-of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// What comes after the name: a count, a size, **GridFS**, where a pinned item is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// Its hover.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<String>,
    /// Whether it is dimmed.
    pub dimmed: bool,
    /// Whether it can be expanded.
    pub expandable: bool,
    /// Whether it is expanded.
    pub expanded: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// What a screen reader says: its name, its kind, its count, whether it is expanded.
    pub label: String,
    /// What a click on the name, and `Enter`, does; absent when it expands or collapses the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<Control>,
    /// The buttons shown on hover or focus.
    pub buttons: Vec<Control>,
    /// Whether it has a context menu.
    pub has_menu: bool,
}

/// The heading of a part of the tree island. In JSON, with `kind: "heading"`, as a [`TreeItem`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeHeading {
    /// Its identifier.
    pub id: String,
    /// The part.
    pub part: PartName,
    /// Its text.
    pub text: String,
    /// Whether the part is expanded.
    pub expanded: bool,
    /// Its buttons.
    pub buttons: Vec<Control>,
    /// Whether it has a context menu.
    pub has_menu: bool,
}

/// How a line says what it says.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// **Loading…**, **No keys**.
    Quiet,
    /// An error.
    Error,
}

/// A line that only says something (**Loading…**, **No keys**, an error): not a node, no context menu. In JSON, with
/// `kind: "line"`, as a [`TreeItem`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TreeLine {
    /// Its identifier.
    pub id: String,
    /// The node it is under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// From 1.
    pub level: u32,
    /// How it says it.
    pub tone: Tone,
    /// What it says.
    pub text: String,
    /// **Retry**, **Load more**, **Connect**: what `Enter` on the line does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<Box<Control>>,
}

/// What the tree island shows, line by line.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TreeItem {
    /// A node.
    Node(Box<TreeNode>),
    /// The heading of a part.
    Heading(TreeHeading),
    /// A line.
    Line(TreeLine),
}

/// An entry of the context menu of a node, or a line between two groups of entries.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MenuEntry {
    /// An entry.
    Item {
        /// Its control.
        control: Box<Control>,
    },
    /// A line between two groups.
    Separator,
}

/// The entries of a menu from its groups: a line between two groups, none around an empty one.
#[must_use]
pub fn menu_of(groups: Vec<Vec<Control>>) -> Vec<MenuEntry> {
    let mut entries = Vec::new();
    for (index, group) in groups.into_iter().filter(|group| !group.is_empty()).enumerate() {
        if index > 0 {
            entries.push(MenuEntry::Separator);
        }
        entries.extend(group.into_iter().map(|control| MenuEntry::Item { control: Box::new(control) }));
    }
    entries
}

/// Whether a value is an object of JSON (not an array, not bytes in their tagged form).
#[must_use]
pub fn is_object(value: &Json) -> bool {
    value.is_object() && json_bytes(value).is_none()
}

/// The fields of a value that is an object of JSON.
fn object_of(value: &Json) -> Option<&JsonObject> {
    if is_object(value) { value.as_object() } else { None }
}

const NUMBER_WRAPPERS: [&str; 4] = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"];

/// A number of canonical Extended JSON (`{ "$numberLong": "8192" }`) or of plain JSON; `None` otherwise.
#[must_use]
pub fn number_of(value: &Json) -> Option<f64> {
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    let object = object_of(value)?;
    let text = NUMBER_WRAPPERS.iter().find_map(|name| object.get(*name).and_then(Json::as_str))?;
    let number = js_number_of_text(text);
    if number.is_nan() { None } else { Some(number) }
}

/// The message of a request that failed: a [`FailedReply`], or a MongoDB reply with `ok: 0`; `None` for a reply.
#[must_use]
pub fn failure_of(reply: &Json) -> Option<String> {
    let object = object_of(reply)?;
    if object.get("kind").and_then(Json::as_str) == Some("error")
        && let Some(message) = object.get("message").and_then(Json::as_str)
    {
        return Some(message.to_owned());
    }
    if object.get("ok").and_then(number_of) != Some(0.0) {
        return None;
    }
    Some(object.get("errmsg").and_then(Json::as_str).unwrap_or("The server refused the command.").to_owned())
}

/// Names in the order of the tree: by name as English sorts them, then by their code units.
#[must_use]
pub fn compare_names(one: &str, other: &str) -> Ordering {
    locale_compare_en(one, other).then_with(|| one.encode_utf16().cmp(other.encode_utf16()))
}

/// The characters of ASCII that are not ignorable, in the order of the root collation of Unicode (CLDR) that
/// `localeCompare(…, 'en')` follows; a letter and its capital share a place, the small one first.
const ASCII_ORDER: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";

/// The place of a character in the order of `localeCompare(…, 'en')`, and whether it is a capital; `None` for a
/// character it ignores. Exact for ASCII; another character comes after every letter of ASCII, by its code point.
fn collation_of(character: char) -> Option<(u32, u8)> {
    let code = u32::from(character);
    if matches!(code, 0..=8 | 14..=31 | 127) {
        return None;
    }
    if let Some(place) = ASCII_ORDER.chars().position(|each| each == character) {
        return u32::try_from(place).ok().map(|place| (place, 0));
    }
    let base = u32::try_from(ASCII_ORDER.chars().count()).unwrap_or(u32::MAX);
    if character.is_ascii_lowercase() {
        return Some((base + code - u32::from('a'), 0));
    }
    if character.is_ascii_uppercase() {
        return Some((base + code - u32::from('A'), 1));
    }
    Some((base + 26 + code, 0))
}

/// Two texts compared as `one.localeCompare(other, 'en')` compares them: by the places of their characters, then by
/// their case, a small letter first. Exact for ASCII, which the names of the tree almost always are; a character
/// beyond ASCII is not compared as ICU would (an accented letter does not sort with its letter).
#[must_use]
pub fn locale_compare_en(one: &str, other: &str) -> Ordering {
    let one: Vec<(u32, u8)> = one.chars().filter_map(collation_of).collect();
    let other: Vec<(u32, u8)> = other.chars().filter_map(collation_of).collect();
    let places = |weights: &[(u32, u8)]| weights.iter().map(|(place, _)| *place).collect::<Vec<_>>();
    let cases = |weights: &[(u32, u8)]| weights.iter().map(|(_, case)| *case).collect::<Vec<_>>();
    places(&one).cmp(&places(&other)).then_with(|| cases(&one).cmp(&cases(&other)))
}

/// The fields of the arguments of a read; `None` when they are not an object.
#[must_use]
pub fn args_of(args: &Json) -> Option<&JsonObject> {
    object_of(args)
}

/// A field of the arguments of a read.
#[must_use]
pub fn arg<'a>(args: &'a Json, name: &str) -> Option<&'a Json> {
    args_of(args).and_then(|fields| fields.get(name))
}

/// A text field of the arguments, or the default.
#[must_use]
pub fn text_arg(args: &Json, name: &str, otherwise: &str) -> String {
    arg(args, name).and_then(Json::as_str).unwrap_or(otherwise).to_owned()
}

/// A whole number field of the arguments, or the default.
#[must_use]
pub fn whole_arg(args: &Json, name: &str, otherwise: f64) -> f64 {
    arg(args, name)
        .and_then(Json::as_f64)
        .filter(|value| value.is_finite() && value.fract() == 0.0 && *value >= 0.0)
        .unwrap_or(otherwise)
}

/// The text fields of a list in the arguments.
#[must_use]
pub fn texts_arg(args: &Json, name: &str) -> Vec<String> {
    arg(args, name)
        .and_then(Json::as_array)
        .map(|items| items.iter().filter_map(Json::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The hexadecimal of bytes.
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The current connection, when one is current and saved.
#[must_use]
pub fn current_connection(state: &AppState) -> Option<&ConnectionView> {
    state.nav.current.as_ref().and_then(|current| saved_connection(&state.connections, current))
}

/// A control that starts a feature on a connection. `element` is written whole by the caller.
#[must_use]
pub fn start_control(
    label: &str,
    element: &str,
    feature: &str,
    connection: &ConnectionId,
    args: Option<Json>,
) -> Control {
    Control::Start {
        label: label.to_owned(),
        element: element.to_owned(),
        feature: feature.to_owned(),
        target: Target::Connection { connection: connection.clone() },
        args,
    }
}

/// A control that opens what a tab shows, or makes its tab active (`tab.open`).
#[must_use]
pub fn open_control(label: &str, element: &str, shows: &TabShows) -> Control {
    let target = connection_of_shows(shows)
        .map_or(Target::App, |connection| Target::Connection { connection: connection.clone() });
    let mut args = JsonObject::new();
    args.insert("shows".to_owned(), to_json(shows));
    Control::Start {
        label: label.to_owned(),
        element: element.to_owned(),
        feature: "tab.open".to_owned(),
        target,
        args: Some(Json::Object(args)),
    }
}

/// What the accessible name of a node is made of.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct NodeLabelParts<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its kind.
    pub kind: &'a str,
    /// Its count, when it has one.
    pub count: Option<&'a str>,
    /// Whether it is expanded, when it can be.
    pub expanded: Option<bool>,
}

/// The accessible name of a node: its name, its count when it has one, its kind, and whether it is expanded. The count
/// comes right after the name, as the line shows it, so that the words seen are the first words of the name heard.
#[must_use]
pub fn node_label(parts: &NodeLabelParts<'_>) -> String {
    let state = parts.expanded.map(|expanded| if expanded { text::label::EXPANDED } else { text::label::COLLAPSED });
    [Some(parts.name), parts.count, Some(parts.kind), state].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// A text read as a number as JavaScript's `Number(text)` reads it: trimmed, empty is 0, `Infinity`, `0x1f`, `0o17`,
/// `0b101`, a decimal literal; anything else is `NaN`.
#[must_use]
pub fn js_number_of_text(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    let radix = match text.get(..2) {
        Some("0x" | "0X") => Some(16),
        Some("0o" | "0O") => Some(8),
        Some("0b" | "0B") => Some(2),
        _ => None,
    };
    if let Some(radix) = radix {
        let digits = text.get(2..).unwrap_or_default();
        if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
            return f64::NAN;
        }
        return digits
            .chars()
            .filter_map(|digit| digit.to_digit(radix))
            .fold(0.0, |number, digit| number * f64::from(radix) + f64::from(digit));
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let negative = text.starts_with('-');
    if unsigned == "Infinity" {
        return if negative { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    if !is_decimal_literal(unsigned) {
        return f64::NAN;
    }
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// Whether a text is an unsigned decimal literal: `12`, `1.5`, `.5`, `5.`, `1e3`, `2.5E-7`.
fn is_decimal_literal(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => (text.get(..at).unwrap_or_default(), text.get(at + 1..)),
        None => (text, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.chars().all(|each| each.is_ascii_digit());
    let mantissa_ok = digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|exponent| {
        let unsigned = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !unsigned.is_empty() && digits(unsigned)
    });
    mantissa_ok && exponent_ok
}

/// A number rounded as JavaScript's `Math.round` rounds it: to the nearest whole number, a half up.
#[must_use]
pub fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// Bytes read as text as `new TextDecoder().decode(bytes)` reads them: UTF-8 without its byte order mark, a byte that
/// starts no character read as U+FFFD.
#[must_use]
pub fn decoded(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).into_owned()
}

/// A value written as JavaScript's `String(value)` writes it; `None` is `undefined`, bytes a `Uint8Array`.
#[must_use]
pub fn js_string(value: Option<&Json>) -> String {
    let Some(value) = value else {
        return "undefined".to_owned();
    };
    if let Some(bytes) = json_bytes(value) {
        return bytes.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
    }
    match value {
        Json::Null => "null".to_owned(),
        Json::Bool(flag) => flag.to_string(),
        Json::Number(number) => number.as_f64().map_or_else(|| number.to_string(), js_number_text),
        Json::String(text) => text.clone(),
        Json::Array(items) => items
            .iter()
            .map(|item| if item.is_null() { String::new() } else { js_string(Some(item)) })
            .collect::<Vec<_>>()
            .join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_numbers_of_text_as_javascript_does() {
        let cases = [
            ("", 0.0),
            ("  12 ", 12.0),
            ("1.5", 1.5),
            (".5", 0.5),
            ("5.", 5.0),
            ("-2e3", -2000.0),
            ("0x1f", 31.0),
            ("0b101", 5.0),
            ("+Infinity", f64::INFINITY),
        ];
        for (text, number) in cases {
            assert_eq!(js_number_of_text(text), number, "{text:?}");
        }
        for text in ["abc", "1,2", "0x", "-0x1", "inf", "NaN", "1e", ".", "1_000"] {
            assert!(js_number_of_text(text).is_nan(), "{text:?}");
        }
    }

    #[test]
    fn rounds_as_math_round() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
        assert!(js_round(f64::NAN).is_nan());
    }

    #[test]
    fn writes_values_as_string_does() {
        assert_eq!(js_string(None), "undefined");
        assert_eq!(js_string(Some(&json!(null))), "null");
        assert_eq!(js_string(Some(&json!(42))), "42");
        assert_eq!(js_string(Some(&json!([1, null, "a"]))), "1,,a");
        assert_eq!(js_string(Some(&json!({ "a": 1 }))), "[object Object]");
        assert_eq!(js_string(Some(&Bytes::from_text("AB").to_json())), "65,66");
    }

    #[test]
    fn decodes_bytes_as_text_decoder() {
        assert_eq!(decoded(b"\xEF\xBB\xBFdb0"), "db0");
        assert_eq!(decoded(b"a\xFFb"), "a\u{FFFD}b");
    }

    #[test]
    fn gives_the_identifiers_and_labels_of_nodes() {
        assert_eq!(node_id(&NodeRef::Heading { part: PartName::Pinned }), "heading:pinned");
        assert_eq!(node_id(&NodeRef::RedisDatabase { database: 3 }), "redis-database:3");
        let pin = Pin::Page { page: "users".into(), title: "Users".into(), database: None };
        assert_eq!(node_id(&NodeRef::Pin { pin }), r#"pin:{"kind":"page","page":"users","title":"Users"}"#);
        let parts = NodeLabelParts { name: "orders", kind: "collection", count: Some("3 documents"), expanded: None };
        assert_eq!(node_label(&parts), "orders, 3 documents, collection");
        let parts = NodeLabelParts { name: "shop", kind: "database", count: None, expanded: Some(true) };
        assert_eq!(node_label(&parts), "shop, database, expanded");
    }

    #[test]
    fn puts_a_separator_between_groups_and_none_around_an_empty_one() {
        let control =
            |label: &str| Control::Window { label: label.to_owned(), element: None, action: WindowAction::CollapseAll };
        let entries = menu_of(vec![vec![], vec![control("a")], vec![], vec![control("b"), control("c")]]);
        assert_eq!(
            to_json(&entries),
            json!([
                { "kind": "item", "control": { "kind": "window", "label": "a", "action": "collapse-all" } },
                { "kind": "separator" },
                { "kind": "item", "control": { "kind": "window", "label": "b", "action": "collapse-all" } },
                { "kind": "item", "control": { "kind": "window", "label": "c", "action": "collapse-all" } },
            ])
        );
    }

    #[test]
    fn reads_failures_and_numbers_of_replies() {
        assert_eq!(failure_of(&json!({ "kind": "error", "message": "NOPERM" })), Some("NOPERM".to_owned()));
        assert_eq!(failure_of(&json!({ "ok": 0, "errmsg": "denied" })), Some("denied".to_owned()));
        assert_eq!(
            failure_of(&json!({ "ok": { "$numberDouble": "0" } })),
            Some("The server refused the command.".into())
        );
        assert_eq!(failure_of(&json!({ "ok": 1 })), None);
        assert_eq!(failure_of(&json!([])), None);
        assert_eq!(number_of(&json!({ "$numberLong": "8192" })), Some(8192.0));
        assert_eq!(number_of(&json!({ "$numberLong": "x" })), None);
        assert_eq!(number_of(&json!("3")), None);
    }

    #[test]
    fn sorts_names_as_locale_compare_in_english_then_by_code_units() {
        let names: Vec<String> =
            serde_json::from_str(include_str!("../../tests/fixtures/tree/sorted-names.json")).unwrap_or_default();
        assert!(names.len() > 100);
        let mut sorted = names.clone();
        sorted.reverse();
        sorted.sort_by(|one, other| compare_names(one, other));
        assert_eq!(sorted, names);
    }
}
