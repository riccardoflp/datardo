//! Ported from `src/features/tree/color-of.ts`
//! Feature: tree.color-of
//!
//! The rule every surface of a database or a collection follows: the collection's own color, otherwise its database's
//! own, otherwise its connection's; an own **None** is no color. An icon of the tree or of a tab takes the color only
//! when it comes from the collection or the database: the connection's color alone stays on its island, its group of
//! tabs and its card (D69). The same module keeps the maps of colors in step when one is set, and when Datardo renames
//! or drops what they name.
//!
//! The maps are [`ColorMap`]s, whose keys are in JavaScript's order, as TypeScript's objects keep them. Where
//! TypeScript gives back the same object when nothing changes, this gives back an equal map.

use datardo_shared::color::{ColorMap, ConnectionColor, OwnColor};
use datardo_shared::connection::{ConnectionView, SavedConnection};
use serde::{Deserialize, Serialize};

/// What `color_of` needs of a connection.
pub trait ColoredConnection {
    /// Its color.
    fn color(&self) -> Option<&ConnectionColor>;
    /// The own colors of its databases.
    fn database_colors(&self) -> Option<&ColorMap>;
    /// The own colors of its collections, views and buckets.
    fn collection_colors(&self) -> Option<&ColorMap>;
}

impl ColoredConnection for SavedConnection {
    fn color(&self) -> Option<&ConnectionColor> {
        self.color.as_ref()
    }

    fn database_colors(&self) -> Option<&ColorMap> {
        self.database_colors.as_ref()
    }

    fn collection_colors(&self) -> Option<&ColorMap> {
        self.collection_colors.as_ref()
    }
}

impl ColoredConnection for ConnectionView {
    fn color(&self) -> Option<&ConnectionColor> {
        self.saved.color()
    }

    fn database_colors(&self) -> Option<&ColorMap> {
        self.saved.database_colors()
    }

    fn collection_colors(&self) -> Option<&ColorMap> {
        self.saved.collection_colors()
    }
}

/// A database a color is looked up for: a MongoDB one by its name, a Redis one by its number.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ColorDatabase {
    /// A Redis database, by its number.
    Number(u32),
    /// A MongoDB database, by its name.
    Name(String),
}

/// What a color is looked up for: a database (a MongoDB one by its name, a Redis one by its number), or a collection,
/// a view or a bucket of a MongoDB database. A namespace or a key of Redis is its database's.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ColorTarget {
    /// A database.
    Database {
        /// The database.
        database: ColorDatabase,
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

/// Where a color comes from.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorSource {
    /// The collection's own entry.
    Collection,
    /// The database's own entry.
    Database,
    /// The connection's color.
    Connection,
}

/// The color something takes, with where it comes from; `color` absent for no color.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TakenColor {
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Where it comes from.
    pub from: ColorSource,
}

/// The key of a database in `databaseColors`: its name, or a Redis database's number written in decimal.
#[must_use]
pub fn database_key(database: &ColorDatabase) -> String {
    match database {
        ColorDatabase::Number(number) => number.to_string(),
        ColorDatabase::Name(name) => name.clone(),
    }
}

/// The key of a collection in `collectionColors`: a database's name has no `.`, so the first one separates the two.
#[must_use]
pub fn collection_key(database: &str, collection: &str) -> String {
    format!("{database}.{collection}")
}

/// The collection whose color a GridFS bucket takes: its `.files` one.
#[must_use]
pub fn bucket_collection(bucket: &str) -> String {
    format!("{bucket}.files")
}

/// The key of a target's own entry in `collectionColors`; none for a database.
fn own_collection_key(target: &ColorTarget) -> Option<String> {
    match target {
        ColorTarget::Database { .. } => None,
        ColorTarget::Collection { database, collection } => Some(collection_key(database, collection)),
        ColorTarget::Bucket { database, bucket } => Some(collection_key(database, &bucket_collection(bucket))),
    }
}

/// The key of the database of a target in `databaseColors`.
fn database_key_of(target: &ColorTarget) -> String {
    match target {
        ColorTarget::Database { database } => database_key(database),
        ColorTarget::Collection { database, .. } | ColorTarget::Bucket { database, .. } => database.clone(),
    }
}

fn taken(own: &OwnColor, from: ColorSource) -> TakenColor {
    match own {
        OwnColor::None => TakenColor { color: None, from },
        OwnColor::Color(color) => TakenColor { color: Some(color.clone()), from },
    }
}

/// Feature: tree.color-of — the color a target takes and where it comes from: the collection's entry wins, then the
/// database's, each a color or `none`; without either, the connection's color, or none.
#[must_use]
pub fn color_of(connection: &impl ColoredConnection, target: &ColorTarget) -> TakenColor {
    let own_of_collection = own_collection_key(target)
        .and_then(|collection| connection.collection_colors().and_then(|colors| colors.get(&collection)));
    if let Some(own) = own_of_collection {
        return taken(own, ColorSource::Collection);
    }
    let own_of_database = connection.database_colors().and_then(|colors| colors.get(&database_key_of(target)));
    if let Some(own) = own_of_database {
        return taken(own, ColorSource::Database);
    }
    TakenColor { color: connection.color().cloned(), from: ColorSource::Connection }
}

/// The color of an icon of the tree or of a tab: only when it comes from the collection or the database.
#[must_use]
pub fn icon_color(connection: &impl ColoredConnection, target: &ColorTarget) -> Option<ConnectionColor> {
    let found = color_of(connection, target);
    if found.from == ColorSource::Connection { None } else { found.color }
}

/// The icon's color as a field of what draws it: `{ color }`, or nothing when the icon keeps its usual color.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct IconColored {
    /// The color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
}

/// The icon's color as a field of what draws it: `{ color }`, or nothing when the icon keeps its usual color.
#[must_use]
pub fn icon_colored(connection: &impl ColoredConnection, target: &ColorTarget) -> IconColored {
    IconColored { color: icon_color(connection, target) }
}

/// The own entry of a target, as the list of colors shows it: `None` when it follows what is above it.
#[must_use]
pub fn own_color<'a>(connection: &'a impl ColoredConnection, target: &ColorTarget) -> Option<&'a OwnColor> {
    match own_collection_key(target) {
        None => connection.database_colors().and_then(|colors| colors.get(&database_key_of(target))),
        Some(collection) => connection.collection_colors().and_then(|colors| colors.get(&collection)),
    }
}

/// The map a target's own color is kept in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorMapName {
    /// `databaseColors`.
    DatabaseColors,
    /// `collectionColors`.
    CollectionColors,
}

/// The key a target's own color is kept under, and in which map.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ColorEntry {
    /// The map.
    pub map: ColorMapName,
    /// The key.
    pub key: String,
}

/// The key a target's own color is kept under, and in which map.
#[must_use]
pub fn entry_of(target: &ColorTarget) -> ColorEntry {
    match own_collection_key(target) {
        None => ColorEntry { map: ColorMapName::DatabaseColors, key: database_key_of(target) },
        Some(key) => ColorEntry { map: ColorMapName::CollectionColors, key },
    }
}

fn or_nothing(map: ColorMap) -> Option<ColorMap> {
    if map.is_empty() { None } else { Some(map) }
}

/// The map with the entry of `key` set to the color, or removed when `color` is `None` (the target follows what is
/// above it again); nothing when it is left empty.
#[must_use]
pub fn with_color(colors: Option<&ColorMap>, key: &str, color: Option<&OwnColor>) -> Option<ColorMap> {
    if colors.and_then(|colors| colors.get(key)) == color {
        return colors.cloned();
    }
    let mut changed: ColorMap = colors
        .into_iter()
        .flat_map(ColorMap::iter)
        .filter(|(each, _)| *each != key)
        .map(|(each, own)| (each, own.clone()))
        .collect();
    if let Some(color) = color {
        changed.insert(key, color.clone());
    }
    or_nothing(changed)
}

/// The map with the entry of `database.from` moved to `database.to`; unchanged when it has none.
#[must_use]
pub fn renamed_colors(colors: Option<&ColorMap>, database: &str, from: &str, to: &str) -> Option<ColorMap> {
    let from_key = collection_key(database, from);
    let Some(color) = colors.and_then(|colors| colors.get(&from_key)) else {
        return colors.cloned();
    };
    with_color(with_color(colors, &from_key, None).as_ref(), &collection_key(database, to), Some(color))
}

/// What was dropped: a collection or a view, a bucket, or a whole database.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Dropped {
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
    /// A database.
    Database {
        /// Its name.
        database: String,
    },
}

fn is_dropped(dropped: &Dropped, key: &str) -> bool {
    match dropped {
        Dropped::Collection { database, collection } => key == collection_key(database, collection),
        Dropped::Bucket { database, bucket } => {
            key == collection_key(database, &bucket_collection(bucket))
                || key == collection_key(database, &format!("{bucket}.chunks"))
        }
        Dropped::Database { database } => key.starts_with(&format!("{database}.")),
    }
}

fn without(colors: Option<&ColorMap>, dropped: impl Fn(&str) -> bool) -> Option<ColorMap> {
    let colors = colors?;
    let kept: ColorMap = colors.iter().filter(|(key, _)| !dropped(key)).map(|(key, own)| (key, own.clone())).collect();
    if kept.len() == colors.len() { Some(colors.clone()) } else { or_nothing(kept) }
}

/// The two maps of a connection, as `dropped_colors` gives them back.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorMaps {
    /// The own colors of the databases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_colors: Option<ColorMap>,
    /// The own colors of the collections.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_colors: Option<ColorMap>,
}

impl ColoredConnection for ColorMaps {
    fn color(&self) -> Option<&ConnectionColor> {
        None
    }

    fn database_colors(&self) -> Option<&ColorMap> {
        self.database_colors.as_ref()
    }

    fn collection_colors(&self) -> Option<&ColorMap> {
        self.collection_colors.as_ref()
    }
}

/// The maps without the entry of a dropped collection or view; of a dropped bucket, the entries of its `.files` and
/// `.chunks` collections; of a dropped database, its entry in `databaseColors` and every entry of `collectionColors`
/// that starts with `database.`. A map is the same when nothing changes, and nothing when it is left empty.
#[must_use]
pub fn dropped_colors(connection: &impl ColoredConnection, dropped: &Dropped) -> ColorMaps {
    ColorMaps {
        database_colors: match dropped {
            Dropped::Database { database } => without(connection.database_colors(), |key| key == database),
            _ => connection.database_colors().cloned(),
        },
        collection_colors: without(connection.collection_colors(), |key| is_dropped(dropped, key)),
    }
}

/// Whether a drop would forget an entry of the connection's maps: whether the plan has the step that forgets them.
#[must_use]
pub fn has_colors_of(connection: &impl ColoredConnection, dropped: &Dropped) -> bool {
    let after = dropped_colors(connection, dropped);
    after.database_colors.as_ref() != connection.database_colors()
        || after.collection_colors.as_ref() != connection.collection_colors()
}

/// The color both sides of a comparison share, or the only color one side has, or none: two sides of different colors
/// take none.
#[must_use]
pub fn shared_color(sides: &[Option<ConnectionColor>]) -> Option<ConnectionColor> {
    let mut colors: Vec<&ConnectionColor> = Vec::new();
    for color in sides.iter().flatten() {
        if !colors.contains(&color) {
            colors.push(color);
        }
    }
    match colors.as_slice() {
        [only] => Some((*only).clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{mongo_connection, redis_connection};
    use datardo_shared::json::to_json;
    use serde_json::json;

    /// Local, red, with the maps of the worked examples.
    fn local() -> ConnectionView {
        mongo_connection(json!({
            "color": "red",
            "databaseColors": { "shop": "teal", "archive": "none" },
            "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "none", "media.fs.files": "pink" },
        }))
    }

    fn cache() -> ConnectionView {
        redis_connection(json!({ "databaseColors": { "3": "green" } }))
    }

    fn target(value: serde_json::Value) -> ColorTarget {
        serde_json::from_value(value).unwrap_or(ColorTarget::Database { database: ColorDatabase::Number(99) })
    }

    fn own(text: &str) -> OwnColor {
        serde_json::from_value(json!(text)).unwrap_or(OwnColor::None)
    }

    fn map(value: serde_json::Value) -> ColorMap {
        serde_json::from_value(value).unwrap_or_default()
    }

    #[test]
    fn keeps_the_keys_in_the_order_typescript_gives_them() {
        let keys = |colors: Option<ColorMap>| colors.map(|colors| colors.keys().collect::<Vec<_>>().join(" "));
        let colors = map(json!({ "shop": "red", "archive": "teal" }));
        // A key set again goes to the end, as `[...others, [key, color]]` puts it.
        assert_eq!(keys(with_color(Some(&colors), "shop", Some(&own("green")))), Some("archive shop".to_owned()));
        assert_eq!(keys(with_color(Some(&colors), "media", Some(&own("pink")))), Some("shop archive media".to_owned()));
        assert_eq!(keys(with_color(Some(&colors), "3", Some(&own("pink")))), Some("3 shop archive".to_owned()));
    }

    mod tree_color_of {
        use super::*;

        #[test]
        fn gives_the_worked_examples_on_local() {
            let examples = [
                (
                    json!({ "kind": "collection", "database": "shop", "collection": "orders" }),
                    json!({ "color": "#1e90ff", "from": "collection" }),
                    Some("#1e90ff"),
                ),
                (
                    json!({ "kind": "collection", "database": "shop", "collection": "users" }),
                    json!({ "color": "teal", "from": "database" }),
                    Some("teal"),
                ),
                (
                    json!({ "kind": "collection", "database": "shop", "collection": "logs" }),
                    json!({ "from": "collection" }),
                    None,
                ),
                (
                    json!({ "kind": "database", "database": "shop" }),
                    json!({ "color": "teal", "from": "database" }),
                    Some("teal"),
                ),
                (
                    json!({ "kind": "collection", "database": "crm", "collection": "users" }),
                    json!({ "color": "red", "from": "connection" }),
                    None,
                ),
                (
                    json!({ "kind": "database", "database": "crm" }),
                    json!({ "color": "red", "from": "connection" }),
                    None,
                ),
                (
                    json!({ "kind": "collection", "database": "archive", "collection": "old" }),
                    json!({ "from": "database" }),
                    None,
                ),
                (
                    json!({ "kind": "bucket", "database": "media", "bucket": "fs" }),
                    json!({ "color": "pink", "from": "collection" }),
                    Some("pink"),
                ),
                (
                    json!({ "kind": "collection", "database": "media", "collection": "fs.chunks" }),
                    json!({ "color": "red", "from": "connection" }),
                    None,
                ),
            ];
            let local = local();
            for (each, taken, icon) in examples {
                let each = target(each);
                assert_eq!(to_json(&color_of(&local, &each)), taken, "{each:?}");
                assert_eq!(icon_color(&local, &each).as_ref().map(ConnectionColor::as_str), icon, "{each:?}");
            }
        }

        #[test]
        fn moves_the_entry_of_a_renamed_collection_and_leaves_the_map_as_it_is_when_there_is_none() {
            let local = local();
            let colors = local.saved.collection_colors.as_ref();
            let renamed = renamed_colors(colors, "shop", "orders", "orders_2024");
            assert_eq!(renamed.as_ref().and_then(|map| map.get("shop.orders_2024")), Some(&own("#1e90ff")));
            assert_eq!(renamed.as_ref().and_then(|map| map.get("shop.orders")), None);
            assert_eq!(renamed_colors(colors, "shop", "users", "clients").as_ref(), colors);
        }

        #[test]
        fn forgets_the_entries_of_a_dropped_bucket_and_database_and_leaves_out_a_map_left_empty() {
            let local = local();
            let bucket = dropped_colors(&local, &Dropped::Bucket { database: "media".into(), bucket: "fs".into() });
            assert_eq!(bucket.collection_colors.as_ref().and_then(|map| map.get("media.fs.files")), None);
            let shop = dropped_colors(&local, &Dropped::Database { database: "shop".into() });
            assert_eq!(shop.database_colors, Some(map(json!({ "archive": "none" }))));
            assert_eq!(shop.collection_colors, Some(map(json!({ "media.fs.files": "pink" }))));
            let archive = dropped_colors(&shop, &Dropped::Database { database: "archive".into() });
            assert_eq!(archive.database_colors, None);
            let crm_users = Dropped::Collection { database: "crm".into(), collection: "users".into() };
            let unchanged = dropped_colors(&local, &crm_users);
            assert_eq!(unchanged.collection_colors.as_ref(), local.saved.collection_colors.as_ref());
            assert_eq!(unchanged.database_colors.as_ref(), local.saved.database_colors.as_ref());
            assert!(!has_colors_of(&local, &crm_users));
            assert!(has_colors_of(&local, &Dropped::Database { database: "archive".into() }));
        }

        #[test]
        fn sets_an_entry_removes_it_and_leaves_out_a_map_left_empty() {
            assert_eq!(
                with_color(None, "shop.orders", Some(&own("teal"))),
                Some(map(json!({ "shop.orders": "teal" })))
            );
            assert_eq!(with_color(Some(&map(json!({ "shop.orders": "teal" }))), "shop.orders", None), None);
            let colors = map(json!({ "shop": "teal" }));
            assert_eq!(with_color(Some(&colors), "shop", Some(&own("teal"))), Some(colors));
        }

        #[test]
        fn gives_a_redis_database_its_namespaces_and_keys_the_color_of_its_number() {
            let cache = cache();
            let three = ColorTarget::Database { database: ColorDatabase::Number(3) };
            assert_eq!(to_json(&color_of(&cache, &three)), json!({ "color": "green", "from": "database" }));
            let zero = ColorTarget::Database { database: ColorDatabase::Number(0) };
            assert_eq!(to_json(&color_of(&cache, &zero)), json!({ "from": "connection" }));
        }

        #[test]
        fn gives_a_comparison_the_color_both_sides_share_or_the_only_one_there_is_or_none() {
            let teal = || Some(ConnectionColor::from_kept("teal")).flatten();
            let pink = ConnectionColor::from_kept("pink");
            assert_eq!(shared_color(&[teal(), teal()]), teal());
            assert_eq!(shared_color(&[teal(), None]), teal());
            assert_eq!(shared_color(&[teal(), pink]), None);
            assert_eq!(shared_color(&[]), None);
        }
    }
}
