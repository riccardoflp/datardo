//! Ported from `src/features/palette/types.ts`
//! What the features of Go to share: the sources it looks in, a candidate and what opening it starts, and what the
//! window knows besides the app's state (the names read by `palette.find-collections`, the commands offered now).

use super::rank::Rankable;
use crate::saved_query::types::SavedQuery;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The sources of Go to (`palette.sources`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceName {
    /// The open tabs.
    Tabs,
    /// The collections, views and buckets of the connected MongoDB connections.
    Collections,
    /// The keys of the current Redis database.
    Keys,
    /// The pages of the app and of the connected connections.
    Pages,
    /// The saved connections.
    Connections,
    /// The saved queries.
    SavedQueries,
    /// The commands.
    Commands,
}

/// The prefix that narrows Go to to each source (glossary, "prefix (of Go to)").
pub const SOURCE_PREFIXES: [(&str, SourceName); 7] = [
    ("=", SourceName::Tabs),
    ("#", SourceName::Collections),
    (":", SourceName::Keys),
    ("/", SourceName::Pages),
    ("@", SourceName::Connections),
    ("?", SourceName::SavedQueries),
    (">", SourceName::Commands),
];

/// The source a prefix narrows Go to to, when it is one.
#[must_use]
pub fn source_of_prefix(prefix: &str) -> Option<SourceName> {
    SOURCE_PREFIXES.iter().find(|(each, _)| *each == prefix).map(|(_, source)| *source)
}

/// The sources looked in when no prefix is typed, in the order their rows are gathered.
pub const EVERY_SOURCE: [SourceName; 7] = [
    SourceName::Tabs,
    SourceName::Collections,
    SourceName::Keys,
    SourceName::Pages,
    SourceName::Connections,
    SourceName::SavedQueries,
    SourceName::Commands,
];

/// The kind of a row, which gives its icon and the word at its right.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateKind {
    /// An open tab.
    Tab,
    /// A collection.
    Collection,
    /// A view.
    View,
    /// A GridFS bucket.
    Bucket,
    /// A key.
    Key,
    /// A page.
    Page,
    /// A connection.
    Connection,
    /// A saved query.
    SavedQuery,
    /// A command.
    Command,
}

/// What opening a row starts (`palette.open-result`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OpenTarget {
    /// An open tab: `tab.activate`.
    Tab {
        /// The tab.
        tab: TabId,
    },
    /// Something shown in a tab, open or not: `tab.open`, on the section it had.
    Show {
        /// What the tab shows.
        shows: TabShows,
        /// The section it had.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
    },
    /// A connection: `nav.switch-connection`, with it chosen.
    Connection {
        /// The connection.
        connection: ConnectionId,
    },
    /// A command: `palette.run-command`.
    Command {
        /// The command's identifier.
        command: String,
    },
    /// A saved query: `saved-query.run`, with these arguments (`saved-query.connection-list › runArgs`).
    SavedQuery {
        /// The arguments.
        args: Json,
    },
}

/// One thing Go to can list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// Unique in a list: what the row is.
    pub id: String,
    /// Its source.
    pub source: SourceName,
    /// Its kind.
    pub kind: CandidateKind,
    /// Its name.
    pub name: String,
    /// Its context.
    pub context: String,
    /// Its icon.
    pub icon: String,
    /// What opening it starts.
    pub opens: OpenTarget,
    /// What it shows, as `tab.same-target` compares it: two candidates of the same key are one row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_key: Option<String>,
    /// For a command, its key as it is shown on this platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Whether it is open in a tab.
    pub open: bool,
    /// Whether it is among the recent places.
    pub recent: bool,
    /// Whether it belongs to the current connection.
    pub current: bool,
}

impl Rankable for Candidate {
    fn name(&self) -> &str {
        &self.name
    }

    fn context(&self) -> &str {
        &self.context
    }

    fn open(&self) -> bool {
        self.open
    }

    fn recent(&self) -> bool {
        self.recent
    }

    fn current(&self) -> bool {
        self.current
    }
}

/// What a collection name is: a collection, a view or a GridFS bucket.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionNameKind {
    /// A collection.
    Collection,
    /// A view.
    View,
    /// A GridFS bucket.
    Bucket,
}

/// A collection, a view or a GridFS bucket read by `palette.find-collections`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionName {
    /// Its database.
    pub database: String,
    /// Its name.
    pub name: String,
    /// What it is.
    pub kind: CollectionNameKind,
}

/// The names read for one connection, and whether more were left out.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KnownCollections {
    /// The names.
    pub names: Vec<CollectionName>,
    /// More than 10,000 names: the others are reached from the tree.
    pub more: bool,
    /// When they were read, in milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub at: f64,
}

/// A command as Go to lists it now: its title for the state of the window, and its key on this platform.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct OfferedCommand {
    /// Its identifier.
    pub id: String,
    /// Its title now.
    pub title: String,
    /// Its key on this platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// A saved query as Go to lists it (`saved-query.connection-list › ConnectionQueryItem`).
///
/// Until `src/features/saved-query/connection-list.ts` is ported (it is not of this round's piece), its shape is
/// mirrored here, as the TypeScript declares it there; once it is, this becomes a re-export of that module's.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ConnectionQueryItem {
    /// The saved query.
    pub query: SavedQuery,
    /// Its name.
    pub title: String,
    /// `shop.orders · Me` or `shop.orders · Folder`.
    pub context: String,
    /// The query on one line, as in the queries list.
    pub line: String,
}

/// The saved queries of a connection (`saved-query.connection-list › ConnectionQueries`), mirrored here as
/// [`ConnectionQueryItem`] is.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionQueries {
    /// The name of the connection.
    pub connection_name: String,
    /// Its saved queries.
    pub items: Vec<ConnectionQueryItem>,
}

/// What the window knows besides the app's state, for `palette.sources`.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteKnowledge {
    /// The names read for each connected MongoDB connection, by connection id.
    pub collections: BTreeMap<String, KnownCollections>,
    /// The commands `palette.run-command` offers now.
    pub commands: Vec<OfferedCommand>,
    /// The saved queries of each saved MongoDB connection (`saved-query.connection-list`), by connection id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_queries: Option<BTreeMap<String, ConnectionQueries>>,
}
