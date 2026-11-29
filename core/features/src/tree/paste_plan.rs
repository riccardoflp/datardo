//! Ported from Mongoster 0.12.0, `src/shared/paste.ts`
//! Derivation: tree.paste-plan
//!
//! The rules of **Copy**, **Cut** and **Paste** of the tree that touch nothing: what can be copied together (the tree
//! clipboard), the name a copy takes, where each collection goes and what happens to those that exist in the
//! destination.

use datardo_shared::ids::ConnectionId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// A node of the tree given to **Copy**, **Cut** or a drag.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CopiedNode {
    /// A database.
    Database {
        /// Its database.
        database: String,
    },
    /// A collection, a time series collection or a view.
    Collection {
        /// Its database.
        database: String,
        /// Its name.
        collection: String,
        /// Whether it is a view.
        view: bool,
    },
    /// A GridFS bucket: its two collections.
    Bucket {
        /// Its database.
        database: String,
        /// Its name.
        bucket: String,
    },
}

/// A collection or a view the tree clipboard holds, or one of a database pasted.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PasteSource {
    /// Its name in its database.
    pub name: String,
    /// Whether it is a view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view: bool,
    /// The GridFS bucket it is the `.files` or `.chunks` of, when the bucket was copied: they stay together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
}

/// What the tree clipboard holds: databases of one connection, or collections and views of one database.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Holds {
    /// Databases.
    Databases {
        /// Their names.
        databases: Vec<String>,
    },
    /// Collections and views of one database.
    Collections {
        /// Their database.
        database: String,
        /// Them.
        collections: Vec<PasteSource>,
    },
}

/// The tree clipboard: what **Copy** or **Cut** took, on which connection, and whether it is to move.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TreeClipboard {
    /// The connection the nodes are on.
    pub connection: ConnectionId,
    /// **Cut** took them: the next **Paste** moves them, once.
    #[serde(default)]
    pub cut: bool,
    /// What it holds.
    #[serde(flatten)]
    pub holds: Holds,
}

impl TreeClipboard {
    /// The names it holds, as the system's clipboard gets them, one per line.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        match &self.holds {
            Holds::Databases { databases } => databases.clone(),
            Holds::Collections { collections, .. } => collections.iter().map(|each| each.name.clone()).collect(),
        }
    }
}

/// Why nodes cannot be copied together.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotTogether {
    /// No node.
    NoNode,
    /// Databases and collections.
    Mixed,
    /// Collections of several databases.
    SeveralDatabases,
}

/// The tree clipboard of the nodes, or why they cannot be copied together (rule 1): nodes of one kind, collections of
/// one database; a node twice counts once; a bucket is its two collections, also with one of them.
///
/// # Errors
/// Why the nodes cannot be copied together.
pub fn clipboard_of(connection: &ConnectionId, nodes: &[CopiedNode], cut: bool) -> Result<TreeClipboard, NotTogether> {
    let mut buckets: BTreeMap<String, String> = BTreeMap::new();
    let mut flat: Vec<CopiedNode> = Vec::new();
    for node in nodes {
        match node {
            CopiedNode::Bucket { database, bucket } => {
                for part in ["files", "chunks"] {
                    let collection = format!("{bucket}.{part}");
                    buckets.insert(collection.clone(), bucket.clone());
                    flat.push(CopiedNode::Collection { database: database.clone(), collection, view: false });
                }
            }
            other => flat.push(other.clone()),
        }
    }
    let Some(first) = flat.first() else { return Err(NotTogether::NoNode) };
    let holds = match first {
        CopiedNode::Database { .. } => Holds::Databases { databases: databases_of(&flat)? },
        CopiedNode::Collection { database, .. } | CopiedNode::Bucket { database, .. } => {
            Holds::Collections { database: database.clone(), collections: collections_of(&flat, database, &buckets)? }
        }
    };
    Ok(TreeClipboard { connection: connection.clone(), cut, holds })
}

fn databases_of(nodes: &[CopiedNode]) -> Result<Vec<String>, NotTogether> {
    let mut databases: Vec<String> = Vec::new();
    for node in nodes {
        let CopiedNode::Database { database } = node else { return Err(NotTogether::Mixed) };
        if !databases.contains(database) {
            databases.push(database.clone());
        }
    }
    Ok(databases)
}

fn collections_of(
    nodes: &[CopiedNode],
    of: &str,
    buckets: &BTreeMap<String, String>,
) -> Result<Vec<PasteSource>, NotTogether> {
    let mut collections: Vec<PasteSource> = Vec::new();
    for node in nodes {
        let CopiedNode::Collection { database, collection, view } = node else { return Err(NotTogether::Mixed) };
        if database != of {
            return Err(NotTogether::SeveralDatabases);
        }
        if !collections.iter().any(|each| each.name == *collection) {
            collections.push(PasteSource {
                name: collection.clone(),
                view: *view,
                bucket: buckets.get(collection).cloned(),
            });
        }
    }
    Ok(collections)
}

/// A free name for the copy of a database or a collection (rule 2): `orders_copy`, then `orders_copy2`, `orders_copy3`.
#[must_use]
pub fn copy_name(name: &str, taken: &HashSet<String>) -> String {
    let base = format!("{name}_copy");
    if !taken.contains(&base) {
        return base;
    }
    (2_u64..).map(|number| format!("{base}{number}")).find(|candidate| !taken.contains(candidate)).unwrap_or(base)
}

/// What has a name in the destination database.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExistingKind {
    /// A collection (a time series collection too).
    Collection,
    /// A view.
    View,
}

/// What is done with what exists under a pasted name, chosen once for all (rule 4).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExistingMode {
    /// What exists stays as it is.
    Skip,
    /// The documents are inserted; those whose `_id` exists are skipped.
    Append,
    /// Documents with the same `_id` are replaced, the others inserted.
    Replace,
    /// What exists is dropped first.
    Drop,
}

/// What a paste does with one collection or view.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum PasteAction {
    /// It is created.
    Create,
    /// Its documents are appended to the existing collection.
    Append,
    /// Its documents replace the matching ones of the existing collection.
    Replace,
    /// What exists is dropped, then it is created.
    Drop,
    /// It stays where it is, with why.
    Skip {
        /// Why: *it exists*, *the view exists*, *a collection has this name*, *a view has this name*.
        why: String,
    },
}

/// One collection or view of a paste: its name in the destination, what has that name there, what is done.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PasteItem {
    /// The collection or view copied.
    pub source: String,
    /// Its name in the destination database.
    pub target: String,
    /// Whether it is a view.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub view: bool,
    /// What has the target's name in the destination, if anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exists: Option<ExistingKind>,
    /// What is done with it.
    pub action: PasteAction,
}

/// The texts of why one stays.
pub mod why {
    /// With **Skip**.
    pub const EXISTS: &str = "it exists";
    /// A view onto an existing view.
    pub const VIEW_EXISTS: &str = "the view exists";
    /// A view onto an existing collection.
    pub const COLLECTION_HAS_NAME: &str = "a collection has this name";
    /// A collection onto an existing view.
    pub const VIEW_HAS_NAME: &str = "a view has this name";
}

/// What pasting an item does (rules 4 and 5): what does not exist is created; what exists is skipped, dropped, or for
/// a collection onto a collection appended to or replaced into.
#[must_use]
pub fn paste_action(view: bool, exists: Option<ExistingKind>, mode: ExistingMode) -> PasteAction {
    let skip = |why: &str| PasteAction::Skip { why: why.to_owned() };
    let Some(exists) = exists else { return PasteAction::Create };
    match mode {
        ExistingMode::Drop => PasteAction::Drop,
        ExistingMode::Skip => skip(why::EXISTS),
        _ if view && exists == ExistingKind::View => skip(why::VIEW_EXISTS),
        _ if view => skip(why::COLLECTION_HAS_NAME),
        _ if exists == ExistingKind::View => skip(why::VIEW_HAS_NAME),
        ExistingMode::Append => PasteAction::Append,
        ExistingMode::Replace => PasteAction::Replace,
    }
}

/// The name of a bucket whose collection is named, when the name is a `.files` or a `.chunks`.
fn bucket_of_name(name: &str) -> Option<&str> {
    name.strip_suffix(".files").or_else(|| name.strip_suffix(".chunks"))
}

/// Where each source goes and what is done with it (rule 3): into another database it keeps its name and `mode` treats
/// what exists; into its own database it takes a free `_copy` name, a bucket's two collections the same bucket name.
#[must_use]
pub fn paste_plan(
    sources: &[PasteSource],
    same_database: bool,
    existing: &BTreeMap<String, ExistingKind>,
    mode: ExistingMode,
) -> Vec<PasteItem> {
    if !same_database {
        return sources
            .iter()
            .map(|source| {
                let exists = existing.get(&source.name).copied();
                let action = paste_action(source.view, exists, mode);
                PasteItem {
                    source: source.name.clone(),
                    target: source.name.clone(),
                    view: source.view,
                    exists,
                    action,
                }
            })
            .collect();
    }
    let mut taken: HashSet<String> = existing.keys().cloned().collect();
    let mut buckets: BTreeMap<String, String> = BTreeMap::new();
    let mut items = Vec::new();
    for source in sources {
        let target = match &source.bucket {
            Some(bucket) => {
                let used: HashSet<String> =
                    taken.iter().filter_map(|name| bucket_of_name(name)).map(str::to_owned).collect();
                let copy = buckets.entry(bucket.clone()).or_insert_with(|| copy_name(bucket, &used));
                format!("{copy}{}", &source.name[bucket.len().min(source.name.len())..])
            }
            None => copy_name(&source.name, &taken),
        };
        taken.insert(target.clone());
        items.push(PasteItem {
            source: source.name.clone(),
            target,
            view: source.view,
            exists: None,
            action: PasteAction::Create,
        });
    }
    items
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tree_paste_plan {
    use super::*;
    use serde_json::json;

    fn local() -> ConnectionId {
        ConnectionId::from("c-local")
    }

    fn collection(database: &str, collection: &str) -> CopiedNode {
        CopiedNode::Collection { database: database.to_owned(), collection: collection.to_owned(), view: false }
    }

    fn source(name: &str, view: bool) -> PasteSource {
        PasteSource { name: name.to_owned(), view, bucket: None }
    }

    fn existing(names: &[(&str, ExistingKind)]) -> BTreeMap<String, ExistingKind> {
        names.iter().map(|(name, kind)| ((*name).to_owned(), *kind)).collect()
    }

    fn done(items: &[PasteItem]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|item| {
                let action = match &item.action {
                    PasteAction::Skip { why } => format!("skip: {why}"),
                    other => serde_json::to_value(other).unwrap()["do"].as_str().unwrap().to_owned(),
                };
                (item.target.clone(), action)
            })
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(one, other)| ((*one).to_owned(), (*other).to_owned())).collect()
    }

    fn three() -> Vec<PasteSource> {
        vec![source("orders", false), source("recent", true), source("people", false)]
    }

    #[test]
    fn pastes_into_another_database_with_skip_append_and_drop_and_recreate() {
        let there = existing(&[("orders", ExistingKind::Collection), ("recent", ExistingKind::View)]);
        let skip = paste_plan(&three(), false, &there, ExistingMode::Skip);
        assert_eq!(
            done(&skip),
            pairs(&[("orders", "skip: it exists"), ("recent", "skip: it exists"), ("people", "create")])
        );
        let append = paste_plan(&three(), false, &there, ExistingMode::Append);
        assert_eq!(
            done(&append),
            pairs(&[("orders", "append"), ("recent", "skip: the view exists"), ("people", "create")])
        );
        let drop = paste_plan(&three(), false, &there, ExistingMode::Drop);
        assert_eq!(done(&drop), pairs(&[("orders", "drop"), ("recent", "drop"), ("people", "create")]));
    }

    #[test]
    fn pastes_into_its_own_database_under_free_copy_names_all_created() {
        let there = existing(&[
            ("orders", ExistingKind::Collection),
            ("recent", ExistingKind::View),
            ("people", ExistingKind::Collection),
            ("orders_copy", ExistingKind::Collection),
        ]);
        let items = paste_plan(&three(), true, &there, ExistingMode::Skip);
        assert_eq!(
            done(&items),
            pairs(&[("orders_copy2", "create"), ("recent_copy", "create"), ("people_copy", "create")])
        );
    }

    #[test]
    fn leaves_a_collection_appended_where_a_view_has_its_name() {
        let there = existing(&[("orders", ExistingKind::View)]);
        let items = paste_plan(&[source("orders", false)], false, &there, ExistingMode::Append);
        assert_eq!(done(&items), pairs(&[("orders", "skip: a view has this name")]));
        let view = paste_plan(
            &[source("orders", true)],
            false,
            &existing(&[("orders", ExistingKind::Collection)]),
            ExistingMode::Replace,
        );
        assert_eq!(done(&view), pairs(&[("orders", "skip: a collection has this name")]));
    }

    #[test]
    fn pastes_a_bucket_into_its_own_database_as_one_free_bucket() {
        let clipboard =
            clipboard_of(&local(), &[CopiedNode::Bucket { database: "shop".into(), bucket: "photos".into() }], false)
                .unwrap();
        let Holds::Collections { collections, .. } = &clipboard.holds else { panic!("Expected collections") };
        let there = existing(&[
            ("photos.files", ExistingKind::Collection),
            ("photos.chunks", ExistingKind::Collection),
            ("photos_copy.chunks", ExistingKind::Collection),
        ]);
        let items = paste_plan(collections, true, &there, ExistingMode::Skip);
        assert_eq!(done(&items), pairs(&[("photos_copy2.files", "create"), ("photos_copy2.chunks", "create")]));
    }

    #[test]
    fn names_a_database_pasted_on_its_own_connection_shop_copy_and_elsewhere_shop() {
        let taken: HashSet<String> = ["shop".to_owned(), "crm".to_owned()].into();
        assert_eq!(copy_name("shop", &taken), "shop_copy");
        let more: HashSet<String> = ["orders_copy".to_owned(), "orders_copy2".to_owned()].into();
        assert_eq!(copy_name("orders", &more), "orders_copy3");
    }

    #[test]
    fn takes_a_bucket_selected_with_its_collection_once_and_refuses_kinds_and_databases_together() {
        let nodes = [
            collection("shop", "orders"),
            CopiedNode::Bucket { database: "shop".into(), bucket: "photos".into() },
            collection("shop", "photos.files"),
        ];
        let clipboard = clipboard_of(&local(), &nodes, false).unwrap();
        assert_eq!(
            serde_json::to_value(&clipboard).unwrap(),
            json!({
                "connection": "c-local",
                "cut": false,
                "kind": "collections",
                "database": "shop",
                "collections": [
                    { "name": "orders" },
                    { "name": "photos.files", "bucket": "photos" },
                    { "name": "photos.chunks", "bucket": "photos" },
                ],
            })
        );
        let mixed = [CopiedNode::Database { database: "shop".into() }, collection("shop", "orders")];
        assert_eq!(clipboard_of(&local(), &mixed, false), Err(NotTogether::Mixed));
        let several = [collection("shop", "orders"), collection("crm", "people")];
        assert_eq!(clipboard_of(&local(), &several, false), Err(NotTogether::SeveralDatabases));
        assert_eq!(clipboard_of(&local(), &[], false), Err(NotTogether::NoNode));
    }

    #[test]
    fn counts_a_node_selected_twice_once() {
        let shop = CopiedNode::Database { database: "shop".into() };
        let clipboard = clipboard_of(&local(), &[shop.clone(), shop], true).unwrap();
        assert_eq!(clipboard.holds, Holds::Databases { databases: vec!["shop".into()] });
        assert!(clipboard.cut);
        assert_eq!(clipboard.names(), ["shop"]);
    }
}
