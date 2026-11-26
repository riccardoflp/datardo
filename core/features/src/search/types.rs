//! Ported from `src/features/search/types.ts`
//! What the cards of the search area share: what the page asks for (the text, the mode, the scope and the options),
//! the collections a search reads, the matches of a document, and how far each collection and the whole search went.
//! Values are canonical Extended JSON (R5.5): an `_id` is `{ "$oid": "…" }`, `{ "$numberInt": "7" }`.

use datardo_shared::js::serialize_opt_js_number;
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// **Contains** or **Regex**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    /// **Contains**.
    #[default]
    Contains,
    /// **Regex**.
    Regex,
}

impl SearchMode {
    /// The mode as the TypeScript writes it: `contains`, `regex`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Regex => "regex",
        }
    }
}

/// **Read**: every document (0), or the first 1,000, 10,000 or 100,000 per collection.
pub const READ_LIMITS: [u32; 4] = [0, 1000, 10_000, 100_000];

/// A choice of **Read**: one of [`READ_LIMITS`].
pub type ReadLimit = u32;

/// What the page searches with: the search row, the scope row and the options row, as the tab keeps them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchInput {
    /// The text typed.
    pub text: String,
    /// The mode.
    pub mode: SearchMode,
    /// **In**: a database, or `None` for **Every database**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collections ticked in **Collections**; none is **All collections**.
    pub collections: Vec<String>,
    /// **Match case**.
    pub match_case: bool,
    /// **Field names**.
    pub field_names: bool,
    /// **Views**.
    pub views: bool,
    /// **Read**.
    pub read: ReadLimit,
}

/// The input of a page opened for the first time: **Every database**, **Contains**, every option off.
#[must_use]
pub fn first_input() -> SearchInput {
    SearchInput {
        text: String::new(),
        mode: SearchMode::Contains,
        database: None,
        collections: Vec::new(),
        match_case: false,
        field_names: false,
        views: false,
        read: 0,
    }
}

/// One collection a search reads, in the order of `search.collections`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchCollection {
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// Whether it is a view.
    pub view: bool,
    /// The estimated number of documents; absent for a view, or when the count failed.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub estimate: Option<f64>,
}

/// The kind of value a match is in, which the page names when it is not a string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum MatchKind {
    /// A string.
    #[serde(rename = "string")]
    String,
    /// A number.
    #[serde(rename = "number")]
    Number,
    /// A boolean.
    #[serde(rename = "boolean")]
    Boolean,
    /// A date.
    #[serde(rename = "date")]
    Date,
    /// An ObjectId.
    #[serde(rename = "objectId")]
    ObjectId,
    /// A UUID.
    #[serde(rename = "uuid")]
    Uuid,
    /// A regular expression.
    #[serde(rename = "regex")]
    Regex,
    /// JavaScript code.
    #[serde(rename = "code")]
    Code,
    /// A field's name.
    #[serde(rename = "field-name")]
    FieldName,
}

/// One place of a document where the text is found, with the text around it, on one line.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SearchMatch {
    /// The dotted path of the field, with the index of array elements: `items.0.sku`.
    pub path: String,
    /// The kind of value.
    pub kind: MatchKind,
    /// Up to 40 characters before the match, starting with `…` when the value goes on before them.
    pub before: String,
    /// The text matched, cut at 120 characters with `…`.
    #[serde(rename = "match")]
    pub r#match: String,
    /// Up to 40 characters after the match, ending with `…` when the value goes on after them.
    pub after: String,
}

/// A document with at least one match.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    /// The `_id`, as canonical Extended JSON.
    pub id: Json,
    /// The `_id` in mongosh syntax: `ObjectId("65f1c0a2b3d4e5f6a7b8c9d0")`, `42`, `"A-17"`.
    pub id_text: String,
    /// The first 5 matches, in the order of the document's fields.
    pub matches: Vec<SearchMatch>,
    /// The matches beyond the first 5.
    #[serde(serialize_with = "serialize_js_number")]
    pub more: f64,
}

/// How a collection of the search stands.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CollectionState {
    /// Not read yet.
    Waiting,
    /// Being read.
    Reading,
    /// Read.
    Read,
    /// It gave as many documents as **Read** allows: *first 1,000 read*.
    FirstRead {
        /// The limit.
        #[serde(serialize_with = "serialize_js_number")]
        limit: f64,
    },
    /// A read failed: the server's message; what was found before stays.
    Error {
        /// The server's message.
        message: String,
    },
    /// The search was stopped while it was read: what was found stays.
    Stopped,
}

/// What a search found in one collection, and how far it read it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CollectionScan {
    /// The collection.
    pub collection: SearchCollection,
    /// How it stands.
    pub state: CollectionState,
    /// The documents read.
    #[serde(serialize_with = "serialize_js_number")]
    pub read: f64,
    /// The documents with at least one match.
    #[serde(serialize_with = "serialize_js_number")]
    pub found: f64,
    /// The first 50 results, to be listed.
    pub results: Vec<SearchResult>,
    /// The `_id`s of the first 1,000 results, in the order they were found, for `search.open-in-collection`.
    pub ids: Vec<Json>,
}

/// How the whole search stands: its summary's state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    /// The collections are being listed.
    Listing,
    /// The collections are being read.
    Searching,
    /// Stopped by the user.
    Stopped,
    /// Ended.
    Done,
    /// The collections could not be listed.
    Error,
}

/// One search, from **Search** to its end.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRun {
    /// Which search it is: a reply for another one is dropped.
    #[serde(serialize_with = "serialize_js_number")]
    pub id: f64,
    /// The text as typed, trimmed, for *No document contains “mario”.*
    pub text: String,
    /// Whether **In** was **Every database**, which names the groups `database.collection`.
    pub every_database: bool,
    /// How it stands.
    pub state: RunState,
    /// The collections, once `search.collections` has answered.
    #[serde(default)]
    pub scans: Vec<CollectionScan>,
    /// The databases and collections left out because they are excluded from searches, once listed
    /// (`tree.excluded`).
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub excluded: Option<f64>,
    /// When **Search** was pressed, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub started_at: f64,
    /// When the search ended or was stopped, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none", serialize_with = "serialize_opt_js_number")]
    pub ended_at: Option<f64>,
    /// Why the search could not start: the server's message when the collections could not be listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
