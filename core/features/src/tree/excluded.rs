//! Ported from `src/features/tree/excluded.ts`
//! Feature: tree.excluded
//!
//! Whether a node is excluded from searches, by an entry of its own or through its database, and what each search does
//! with it: what is excluded is left out, unless it is what was asked for by name (D70). The connection keeps
//! `excluded` (the whole connection, of either engine) and `exclusions`, the keys of its MongoDB databases and
//! collections, as `collectionColors` keys them (`tree.color-of`); a GridFS bucket by its `.files` collection. The same
//! module keeps the list in step when Datardo renames or drops what it names. Where TypeScript gives back the same
//! list when nothing changes, this gives back an equal list.

use super::color_of::{Dropped, bucket_collection, collection_key};
use datardo_shared::connection::{ConnectionView, SavedConnection};
use datardo_shared::exclusion::{ExclusionFields, Exclusions, sorted_exclusions};
use serde::{Deserialize, Serialize};

/// What `exclusion_of` needs of a connection.
pub trait ExcludingConnection {
    /// Whether the whole connection is excluded.
    fn excluded(&self) -> bool;
    /// Its databases and collections excluded, by their keys.
    fn exclusions(&self) -> Option<&Exclusions>;
}

impl ExcludingConnection for ExclusionFields {
    fn excluded(&self) -> bool {
        self.excluded.is_some()
    }

    fn exclusions(&self) -> Option<&Exclusions> {
        self.exclusions.as_ref()
    }
}

impl ExcludingConnection for SavedConnection {
    fn excluded(&self) -> bool {
        self.excluded.is_some()
    }

    fn exclusions(&self) -> Option<&Exclusions> {
        self.exclusions.as_ref()
    }
}

impl ExcludingConnection for ConnectionView {
    fn excluded(&self) -> bool {
        self.saved.excluded()
    }

    fn exclusions(&self) -> Option<&Exclusions> {
        self.saved.exclusions()
    }
}

/// What an exclusion is looked up for: the connection, a database, or a collection, a view or a bucket of one.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ExclusionTarget {
    /// The whole connection.
    Connection,
    /// A database.
    Database {
        /// Its name.
        database: String,
    },
    /// A collection or a view.
    Collection {
        /// Its database.
        database: String,
        /// Its name.
        collection: String,
    },
    /// A GridFS bucket.
    Bucket {
        /// Its database.
        database: String,
        /// Its name.
        bucket: String,
    },
}

/// A target that has a key in `exclusions`: every [`ExclusionTarget`] but the connection.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KeyedTarget {
    /// A database.
    Database {
        /// Its name.
        database: String,
    },
    /// A collection or a view.
    Collection {
        /// Its database.
        database: String,
        /// Its name.
        collection: String,
    },
    /// A GridFS bucket.
    Bucket {
        /// Its database.
        database: String,
        /// Its name.
        bucket: String,
    },
}

impl From<KeyedTarget> for ExclusionTarget {
    fn from(target: KeyedTarget) -> Self {
        match target {
            KeyedTarget::Database { database } => Self::Database { database },
            KeyedTarget::Collection { database, collection } => Self::Collection { database, collection },
            KeyedTarget::Bucket { database, bucket } => Self::Bucket { database, bucket },
        }
    }
}

/// Whether a target is excluded: *own* (it has an entry of its own), *with its database* (a collection, a view or a
/// bucket of a database that has one), or *not excluded*.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Exclusion {
    /// By an entry of its own.
    Own,
    /// Through its database.
    WithDatabase,
    /// Not excluded.
    NotExcluded,
}

/// The key of a database, a collection, a view or a bucket in `exclusions`.
#[must_use]
pub fn exclusion_key(target: &KeyedTarget) -> String {
    match target {
        KeyedTarget::Database { database } => database.clone(),
        KeyedTarget::Collection { database, collection } => collection_key(database, collection),
        KeyedTarget::Bucket { database, bucket } => collection_key(database, &bucket_collection(bucket)),
    }
}

fn has_key(connection: &(impl ExcludingConnection + ?Sized), key: &str) -> bool {
    connection.exclusions().is_some_and(|list| list.iter().any(|each| each == key))
}

/// Feature: tree.excluded — whether a target is excluded from searches. A connection is *own* when `excluded` is
/// `true`, which says nothing of what is in it: its databases and collections are excluded only by their own entries.
#[must_use]
pub fn exclusion_of(connection: &(impl ExcludingConnection + ?Sized), target: &ExclusionTarget) -> Exclusion {
    let (key, database) = match target {
        ExclusionTarget::Connection => {
            return if connection.excluded() { Exclusion::Own } else { Exclusion::NotExcluded };
        }
        ExclusionTarget::Database { database } => (database.clone(), None),
        ExclusionTarget::Collection { database, collection } => (collection_key(database, collection), Some(database)),
        ExclusionTarget::Bucket { database, bucket } => {
            (collection_key(database, &bucket_collection(bucket)), Some(database))
        }
    };
    if has_key(connection, &key) {
        return Exclusion::Own;
    }
    match database {
        Some(database) if has_key(connection, database) => Exclusion::WithDatabase,
        _ => Exclusion::NotExcluded,
    }
}

/// Whether searches leave a target out: by an entry of its own, or through its database.
#[must_use]
pub fn is_excluded(connection: &(impl ExcludingConnection + ?Sized), target: &ExclusionTarget) -> bool {
    exclusion_of(connection, target) != Exclusion::NotExcluded
}

/// Whether a database, or a collection of one, has an entry of its own (not its database's).
#[must_use]
pub fn has_own_exclusion(
    connection: &(impl ExcludingConnection + ?Sized),
    database: &str,
    collection: Option<&str>,
) -> bool {
    match collection {
        None => has_key(connection, database),
        Some(collection) => has_key(connection, &collection_key(database, collection)),
    }
}

/// The list with `keys` added (`excluded`) or removed; the same list when nothing changes, nothing when left empty.
#[must_use]
pub fn with_exclusions(list: Option<&Exclusions>, keys: &[String], excluded: bool) -> Option<Exclusions> {
    let before: &[String] = list.map_or(&[], Vec::as_slice);
    let changes = keys.iter().any(|key| before.contains(key) != excluded);
    if !changes {
        return list.cloned();
    }
    let mut unique: Vec<String> = Vec::new();
    for key in before {
        if !unique.contains(key) {
            unique.push(key.clone());
        }
    }
    let after: Vec<String> = if excluded {
        unique.into_iter().chain(keys.iter().cloned()).collect()
    } else {
        unique.into_iter().filter(|key| !keys.contains(key)).collect()
    };
    sorted_exclusions(after)
}

/// The list with the key of `database.from` moved to `database.to`; the same list when it has none.
#[must_use]
pub fn renamed_exclusions(list: Option<&Exclusions>, database: &str, from: &str, to: &str) -> Option<Exclusions> {
    let from_key = collection_key(database, from);
    if !list.is_some_and(|list| list.contains(&from_key)) {
        return list.cloned();
    }
    let without = with_exclusions(list, &[from_key], false);
    with_exclusions(without.as_ref(), &[collection_key(database, to)], true)
}

fn is_dropped(dropped: &Dropped, key: &str) -> bool {
    match dropped {
        Dropped::Collection { database, collection } => key == collection_key(database, collection),
        Dropped::Bucket { database, bucket } => {
            key == collection_key(database, &bucket_collection(bucket))
                || key == collection_key(database, &format!("{bucket}.chunks"))
        }
        Dropped::Database { database } => key == database || key.starts_with(&format!("{database}.")),
    }
}

/// The list without the key of a dropped collection or view; of a dropped bucket, the keys of its `.files` and
/// `.chunks` collections; of a dropped database, its key and every key that starts with `database.`. The same list
/// when nothing goes, nothing when it is left empty.
#[must_use]
pub fn dropped_exclusions(list: Option<&Exclusions>, dropped: &Dropped) -> Option<Exclusions> {
    let list = list?;
    let kept: Vec<String> = list.iter().filter(|key| !is_dropped(dropped, key)).cloned().collect();
    if kept.len() == list.len() { Some(list.clone()) } else { sorted_exclusions(kept) }
}

/// Whether a drop would forget a key of the connection's list: whether the plan has the step that forgets it.
#[must_use]
pub fn has_exclusions_of(connection: &(impl ExcludingConnection + ?Sized), dropped: &Dropped) -> bool {
    dropped_exclusions(connection.exclusions(), dropped).as_ref() != connection.exclusions()
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::exclusion::True;

    fn keys(list: &[&str]) -> Exclusions {
        list.iter().map(|key| (*key).to_owned()).collect()
    }

    /// The connection of the worked examples.
    fn connection() -> ExclusionFields {
        ExclusionFields { excluded: Some(True), exclusions: Some(keys(&["archive", "media.fs.files", "shop.logs"])) }
    }

    mod tree_excluded {
        use super::*;

        #[test]
        fn gives_the_worked_examples() {
            let collection = |database: &str, collection: &str| ExclusionTarget::Collection {
                database: database.into(),
                collection: collection.into(),
            };
            let database = |database: &str| ExclusionTarget::Database { database: database.into() };
            let examples = [
                (ExclusionTarget::Connection, Exclusion::Own),
                (database("archive"), Exclusion::Own),
                (collection("archive", "old"), Exclusion::WithDatabase),
                (collection("shop", "logs"), Exclusion::Own),
                (collection("shop", "orders"), Exclusion::NotExcluded),
                (database("shop"), Exclusion::NotExcluded),
                (ExclusionTarget::Bucket { database: "media".into(), bucket: "fs".into() }, Exclusion::Own),
                (collection("media", "fs.files"), Exclusion::Own),
                (collection("media", "fs.chunks"), Exclusion::NotExcluded),
            ];
            let connection = connection();
            for (target, result) in examples {
                assert_eq!(exclusion_of(&connection, &target), result, "{target:?}");
            }
            assert_eq!(exclusion_of(&ExclusionFields::default(), &ExclusionTarget::Connection), Exclusion::NotExcluded);
        }

        #[test]
        fn adds_and_removes_keys_sorted_and_gives_nothing_when_the_list_is_left_empty() {
            let logs = keys(&["shop.logs"]);
            assert_eq!(
                with_exclusions(Some(&logs), &keys(&["archive", "shop.logs"]), true),
                Some(keys(&["archive", "shop.logs"]))
            );
            assert_eq!(with_exclusions(Some(&logs), &keys(&["shop.logs"]), false), None);
            assert_eq!(with_exclusions(Some(&logs), &keys(&["shop.logs"]), true), Some(logs));
        }

        #[test]
        fn moves_the_key_of_a_renamed_collection() {
            let list = connection().exclusions;
            assert_eq!(
                renamed_exclusions(list.as_ref(), "shop", "logs", "logs_old"),
                Some(keys(&["archive", "media.fs.files", "shop.logs_old"]))
            );
            assert_eq!(renamed_exclusions(list.as_ref(), "shop", "users", "clients"), list);
        }

        #[test]
        fn forgets_the_keys_of_a_dropped_database_bucket_or_collection() {
            let archive = Dropped::Database { database: "archive".into() };
            let list = keys(&["archive", "archive.old", "shop.logs"]);
            assert_eq!(dropped_exclusions(Some(&list), &archive), Some(keys(&["shop.logs"])));
            let fs = Dropped::Bucket { database: "media".into(), bucket: "fs".into() };
            let list = keys(&["media.fs.chunks", "media.fs.files", "media.photos.files"]);
            assert_eq!(dropped_exclusions(Some(&list), &fs), Some(keys(&["media.photos.files"])));
            let logs = Dropped::Collection { database: "shop".into(), collection: "logs".into() };
            assert_eq!(dropped_exclusions(Some(&keys(&["shop.logs"])), &logs), None);
            assert!(has_exclusions_of(&connection(), &archive));
            assert!(!has_exclusions_of(&connection(), &Dropped::Database { database: "crm".into() }));
        }
    }
}
