//! Ported from `src/features/nav/path.ts`
//! Feature: nav.path. The path of the active tab in the scope bar: one segment for each level, separated by `/`; a
//! click on a segment opens a menu of what could be in its place. When it does not fit, the segments between the
//! connection and the last one become `…`.

use super::types::{SavedConnection, find_connection};
use crate::tab::title::app_title;
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};

/// The menu a segment opens, or `none` for a segment that is not a button.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum SegmentMenu {
    Connection,
    MongodbDatabase,
    RedisDatabase,
    Collection,
    Namespace,
    Page,
    None,
}

/// One segment of the path.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PathSegment {
    /// What it reads.
    pub label: String,
    /// The menu it opens.
    pub menu: SegmentMenu,
    /// A view shows the view's icon before its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<bool>,
}

impl PathSegment {
    fn new(label: impl Into<String>, menu: SegmentMenu) -> Self {
        Self { label: label.into(), menu, view: None }
    }
}

/// The path when it does not fit.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ShortenedPath {
    /// The first and the last segment.
    pub shown: Vec<PathSegment>,
    /// Those between, which `…` lists.
    pub hidden: Vec<PathSegment>,
}

/// The levels of a namespace, each with its separator: `orders:2026:` gives `orders:` and `2026:`.
#[must_use]
pub fn namespace_levels(namespace: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return vec![namespace.to_owned()];
    }
    let parts: Vec<&str> = namespace.split(separator).collect();
    parts[..parts.len().saturating_sub(1)].iter().map(|part| format!("{part}{separator}")).collect()
}

fn connection_segment(connection: Option<&SavedConnection>, fallback: &str) -> PathSegment {
    PathSegment::new(connection.map_or(fallback, |connection| connection.name.as_str()), SegmentMenu::Connection)
}

/// The segments of the path of what a tab shows.
#[must_use]
pub fn path_segments(tab: &TabShows, connections: &[SavedConnection]) -> Vec<PathSegment> {
    let first = |connection: &datardo_shared::ids::ConnectionId| {
        connection_segment(find_connection(connections, Some(connection)), connection.as_str())
    };
    match tab {
        // The tab's title: **Home**, **Settings**, or **New connection** for the form of a new connection.
        TabShows::App { page, edits, .. } => {
            let names = |id: &datardo_shared::ids::ConnectionId| {
                find_connection(connections, Some(id)).map(|connection| connection.name.clone())
            };
            vec![PathSegment::new(app_title(page, edits.as_ref(), &names), SegmentMenu::None)]
        }
        TabShows::Collection { connection, database, collection, view } => vec![
            first(connection),
            PathSegment::new(database, SegmentMenu::MongodbDatabase),
            PathSegment {
                view: (*view == Some(true)).then_some(true),
                ..PathSegment::new(collection, SegmentMenu::Collection)
            },
        ],
        TabShows::Document { connection, database, collection, id, .. } => vec![
            first(connection),
            PathSegment::new(database, SegmentMenu::MongodbDatabase),
            PathSegment::new(collection, SegmentMenu::Collection),
            PathSegment::new(id, SegmentMenu::None),
        ],
        TabShows::Keys { connection, database, namespace, separator } => {
            let mut segments = vec![first(connection)];
            segments.extend(redis_levels(*database, namespace.as_deref().unwrap_or(""), separator));
            segments
        }
        TabShows::Key { connection, database, key, separator, .. } => {
            let levels = namespace_levels(key, separator).concat();
            let rest = key.get(levels.len()..).unwrap_or("");
            let mut segments = vec![first(connection)];
            segments.extend(redis_levels(*database, &levels, separator));
            segments.push(PathSegment::new(rest, SegmentMenu::None));
            segments
        }
        TabShows::Page { connection, title, database, .. } => match database {
            None => vec![first(connection), PathSegment::new(title, SegmentMenu::Page)],
            Some(database) => vec![
                first(connection),
                PathSegment::new(database, SegmentMenu::MongodbDatabase),
                PathSegment::new(title, SegmentMenu::Page),
            ],
        },
        TabShows::Playground { connection, title, .. } => {
            vec![first(connection), PathSegment::new(title, SegmentMenu::None)]
        }
        TabShows::Console { connection } => vec![first(connection), PathSegment::new("Console", SegmentMenu::Page)],
    }
}

fn redis_levels(database: u32, namespace: &str, separator: &str) -> Vec<PathSegment> {
    let levels = if namespace.is_empty() { Vec::new() } else { namespace_levels(namespace, separator) };
    let mut segments = vec![PathSegment::new(format!("db{database}"), SegmentMenu::RedisDatabase)];
    segments.extend(levels.into_iter().map(|level| PathSegment::new(level, SegmentMenu::Namespace)));
    segments
}

/// The path when it does not fit: the first and the last segment, and `…` for those between, which it lists.
#[must_use]
pub fn shortened_path(segments: &[PathSegment]) -> ShortenedPath {
    match segments {
        [first, between @ .., last] if !between.is_empty() => {
            ShortenedPath { shown: vec![first.clone(), last.clone()], hidden: between.to_vec() }
        }
        _ => ShortenedPath { shown: segments.to_vec(), hidden: Vec::new() },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_path {
        use super::super::*;
        use crate::nav::testing::{app, cache_local, input, keys_of, local, orders_tab};
        use datardo_shared::state::tabs::TabShows;

        fn connections() -> Vec<SavedConnection> {
            vec![local(), cache_local()]
        }

        fn labels(segments: &[PathSegment]) -> String {
            segments.iter().map(|segment| segment.label.as_str()).collect::<Vec<_>>().join(" / ")
        }

        #[test]
        fn the_collection_tab_of_orders_in_shop_on_local_shows_local_shop_orders() {
            assert_eq!(labels(&path_segments(&orders_tab().shows, &connections())), "Local / shop / orders");
        }

        #[test]
        fn the_key_tab_of_orders_2026_42_in_db0_shows_cache_local_db0_orders_2026_42() {
            let key = TabShows::Key {
                connection: cache_local().id,
                database: 0,
                key: "orders:2026:42".to_owned(),
                key_hex: None,
                separator: ":".to_owned(),
            };
            let segments = path_segments(&key, &connections());
            assert_eq!(labels(&segments), "Cache local / db0 / orders: / 2026: / 42");
            assert_eq!(
                segments.iter().map(|segment| segment.menu).collect::<Vec<_>>(),
                vec![
                    SegmentMenu::Connection,
                    SegmentMenu::RedisDatabase,
                    SegmentMenu::Namespace,
                    SegmentMenu::Namespace,
                    SegmentMenu::None
                ]
            );
        }

        #[test]
        fn writes_each_kind_of_tab_as_the_card_says() {
            let connections = connections();
            assert_eq!(labels(&path_segments(&keys_of(&cache_local(), 0, None), &connections)), "Cache local / db0");
            let monitor = TabShows::Page {
                connection: local().id,
                title: "Monitor".to_owned(),
                page: "monitor".to_owned(),
                database: None,
                of: None,
            };
            assert_eq!(labels(&path_segments(&monitor, &connections)), "Local / Monitor");
            let console = TabShows::Console { connection: cache_local().id };
            assert_eq!(labels(&path_segments(&console, &connections)), "Cache local / Console");
            assert_eq!(labels(&path_segments(&app("home"), &connections)), "Home");
        }

        #[test]
        fn the_path_of_a_connection_form_is_the_title_of_its_tab_never_connection_form() {
            let connections = connections();
            let new = TabShows::App {
                page: "connection-form".to_owned(),
                edits: None,
                engine: Some(datardo_shared::engine_request::EngineName::Mongodb),
                folder: None,
            };
            assert_eq!(labels(&path_segments(&new, &connections)), "New connection");
            let edits = TabShows::App {
                page: "connection-form".to_owned(),
                edits: Some(local().id),
                engine: None,
                folder: None,
            };
            assert_eq!(
                labels(&path_segments(&edits, &connections)),
                crate::tab::text::titles::edit_connection("Local")
            );
        }

        #[test]
        fn a_click_on_the_connection_segment_opens_the_connection_switcher_the_segment_of_an_app_tab_is_no_button() {
            assert_eq!(path_segments(&orders_tab().shows, &connections())[0].menu, SegmentMenu::Connection);
            let home = path_segments(&input().active_tab.shows, &input().connections);
            assert_eq!(home, vec![PathSegment::new("Home", SegmentMenu::None)]);
        }

        #[test]
        fn a_view_shows_the_view_s_icon_before_its_name() {
            let collection = TabShows::Collection {
                connection: local().id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: Some(true),
            };
            assert_eq!(path_segments(&collection, &connections())[2].view, Some(true));
        }

        #[test]
        fn too_narrow_reads_local_orders_and_the_lists_shop() {
            let ShortenedPath { shown, hidden } = shortened_path(&path_segments(&orders_tab().shows, &connections()));
            assert_eq!(labels(&shown), "Local / orders");
            assert_eq!(labels(&hidden), "shop");
        }
    }
}
