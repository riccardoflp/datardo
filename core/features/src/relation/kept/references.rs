//! Ported from `src/features/relation/kept/references.ts`
//! The references kept per connection and database (`relation.read`, "The references kept"), as pure changes the main
//! process applies when something happens, and the questions it asks them: does this tab need a read, which references
//! do the tabs use. Found once in the background, kept until Datardo quits; **Refresh** makes them old (still used,
//! found again when a tab next needs them); a diagram replaces them; a disconnect forgets them; a failure keeps the old
//! ones as old.

use crate::relation::types::ReferenceGraph;
use datardo_shared::ids::ConnectionId;
use serde::{Deserialize, Serialize};

/// What is kept for one database.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct KeptEntry {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
    /// The references last found; absent until a read ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<ReferenceGraph>,
    /// Whether **Refresh** made them old since.
    pub old: bool,
    /// Whether a read for the tabs is under way: tabs that ask meanwhile wait for it.
    pub reading: bool,
}

/// Everything kept, one entry per connection and database.
pub type KeptReferences = Vec<KeptEntry>;

/// What changes what is kept.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum KeptEvent {
    /// A read for the tabs started.
    Reading {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
    },
    /// References were found.
    Found {
        /// What was found.
        graph: ReferenceGraph,
        /// The connection.
        connection: ConnectionId,
    },
    /// A read failed.
    Failed {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
    },
    /// **Refresh** of the tree island, on a database or on every database of a connection.
    Refreshed {
        /// The connection.
        connection: ConnectionId,
        /// The database, or every one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database: Option<String>,
    },
    /// The connection was disconnected or removed.
    Forgotten {
        /// The connection.
        connection: ConnectionId,
    },
    /// A collection of the database was renamed or dropped, or the database dropped (`manage.rename-collection`).
    DatabaseForgotten {
        /// The connection.
        connection: ConnectionId,
        /// The database.
        database: String,
    },
}

fn is_of(entry: &KeptEntry, connection: &ConnectionId, database: Option<&str>) -> bool {
    entry.connection == *connection && database.is_none_or(|database| entry.database == database)
}

/// What is kept for a database, when anything is.
#[must_use]
pub fn kept_for<'a>(kept: &'a [KeptEntry], connection: &ConnectionId, database: &str) -> Option<&'a KeptEntry> {
    kept.iter().find(|entry| is_of(entry, connection, Some(database)))
}

fn replaced(kept: &[KeptEntry], entry: KeptEntry) -> KeptReferences {
    let mut list: KeptReferences =
        kept.iter().filter(|each| !is_of(each, &entry.connection, Some(&entry.database))).cloned().collect();
    list.push(entry);
    list
}

/// What is kept after an event. A read under way when **Refresh** is pressed finishes and is kept as new.
#[must_use]
pub fn kept_after(kept: &[KeptEntry], event: &KeptEvent) -> KeptReferences {
    match event {
        KeptEvent::Reading { connection, database } => {
            let before = kept_for(kept, connection, database);
            replaced(
                kept,
                KeptEntry {
                    connection: connection.clone(),
                    database: database.clone(),
                    graph: before.and_then(|entry| entry.graph.clone()),
                    old: before.is_some_and(|entry| entry.old),
                    reading: true,
                },
            )
        }
        KeptEvent::Found { graph, connection } => replaced(
            kept,
            KeptEntry {
                connection: connection.clone(),
                database: graph.database.clone(),
                graph: Some(graph.clone()),
                old: false,
                reading: false,
            },
        ),
        KeptEvent::Failed { connection, database } => match kept_for(kept, connection, database) {
            Some(before) if before.graph.is_some() => {
                replaced(kept, KeptEntry { old: true, reading: false, ..before.clone() })
            }
            _ => kept.iter().filter(|each| !is_of(each, connection, Some(database))).cloned().collect(),
        },
        KeptEvent::Refreshed { connection, database } => kept
            .iter()
            .map(|entry| {
                if is_of(entry, connection, database.as_deref()) && !entry.reading {
                    KeptEntry { old: true, ..entry.clone() }
                } else {
                    entry.clone()
                }
            })
            .collect(),
        KeptEvent::Forgotten { connection } => {
            kept.iter().filter(|entry| entry.connection != *connection).cloned().collect()
        }
        KeptEvent::DatabaseForgotten { connection, database } => {
            kept.iter().filter(|entry| !is_of(entry, connection, Some(database)) || entry.reading).cloned().collect()
        }
    }
}

/// Where a collection tab is: its connection and database.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeptPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
}

/// Whether a collection tab that shows its documents starts a read of the references of its database: when they are
/// found by themselves (`datardo.relation.detect`), none is under way, and none is kept or those kept are old.
#[must_use]
pub fn needs_reading(kept: &[KeptEntry], place: &KeptPlace, detect: bool) -> bool {
    let entry = kept_for(kept, &place.connection, &place.database);
    if !detect || entry.is_some_and(|entry| entry.reading) {
        return false;
    }
    entry.is_none_or(|entry| entry.graph.is_none() || entry.old)
}

/// The references the tabs of a database use: those kept, old ones too, until new ones are found.
#[must_use]
pub fn used_references<'a>(
    kept: &'a [KeptEntry],
    connection: &ConnectionId,
    database: &str,
) -> Option<&'a ReferenceGraph> {
    kept_for(kept, connection, database).and_then(|entry| entry.graph.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relation::types::{Relation, RelationKind};

    fn local() -> ConnectionId {
        ConnectionId::from("local")
    }

    fn place() -> KeptPlace {
        KeptPlace { connection: local(), database: "shop".into() }
    }

    fn reading() -> KeptEvent {
        KeptEvent::Reading { connection: local(), database: "shop".into() }
    }

    fn relation(from: &str, field: &str, to: &str) -> Relation {
        Relation {
            from: from.into(),
            field: field.into(),
            field_label: field.into(),
            to: to.into(),
            to_field: "_id".into(),
            several: false,
            kind: RelationKind::Reference,
            found: 20,
            looked_up: 20,
        }
    }

    /// The references of shop of the worked examples, from `tests/fixtures/relation/candidates.json`.
    fn shop_graph() -> ReferenceGraph {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/relation/candidates.json")).unwrap_or_default();
        serde_json::from_value(fixture["shopGraph"].clone()).unwrap_or(ReferenceGraph {
            database: String::new(),
            sample: 0,
            collections: vec![],
            relations: vec![],
        })
    }

    fn found_with(graph: ReferenceGraph) -> KeptReferences {
        kept_after(&kept_after(&[], &reading()), &KeptEvent::Found { graph, connection: local() })
    }

    fn found() -> KeptReferences {
        found_with(shop_graph())
    }

    mod relation_read {
        use super::*;

        #[test]
        fn forgets_the_references_of_a_database_whose_collection_was_renamed_or_dropped() {
            let found = kept_after(&[], &KeptEvent::Found { graph: shop_graph(), connection: local() });
            assert!(kept_for(&found, &local(), "shop").is_some_and(|entry| entry.graph.is_some()));
            let forgotten =
                kept_after(&found, &KeptEvent::DatabaseForgotten { connection: local(), database: "shop".into() });
            assert_eq!(kept_for(&forgotten, &local(), "shop"), None);
        }

        mod the_references_kept {
            use super::*;

            #[test]
            fn reads_shop_once_a_second_tab_sends_nothing_also_while_the_first_read_is_under_way() {
                assert!(needs_reading(&[], &place(), true));
                let reading = kept_after(&[], &reading());
                assert!(!needs_reading(&reading, &place(), true));
                assert!(!needs_reading(&found(), &place(), true));
            }

            #[test]
            fn keeps_the_links_after_refresh_and_samples_again_when_the_next_tab_opens() {
                let refreshed = kept_after(&found(), &KeptEvent::Refreshed { connection: local(), database: None });
                assert_eq!(used_references(&refreshed, &local(), "shop"), Some(&shop_graph()));
                assert!(needs_reading(&refreshed, &place(), true));
                let empty = ReferenceGraph { relations: vec![], ..shop_graph() };
                let again = kept_after(
                    &kept_after(&refreshed, &reading()),
                    &KeptEvent::Found { graph: empty, connection: local() },
                );
                assert_eq!(used_references(&again, &local(), "shop").map(|graph| graph.relations.len()), Some(0));
            }

            #[test]
            fn keeps_as_new_a_read_under_way_when_refresh_is_pressed() {
                let reading = kept_after(&found(), &reading());
                let refreshed =
                    kept_after(&reading, &KeptEvent::Refreshed { connection: local(), database: Some("shop".into()) });
                let done = kept_after(&refreshed, &KeptEvent::Found { graph: shop_graph(), connection: local() });
                assert!(!needs_reading(&done, &place(), true));
            }

            #[test]
            fn replaces_the_references_of_shop_with_what_the_diagram_found_with_a_sample_of_500() {
                let mut larger = ReferenceGraph { sample: 500, ..shop_graph() };
                larger.relations.push(relation("orders", "storeId", "stores"));
                let replaced = kept_after(&found(), &KeptEvent::Found { graph: larger.clone(), connection: local() });
                assert_eq!(used_references(&replaced, &local(), "shop"), Some(&larger));
                assert_eq!(replaced.len(), 1);
            }

            #[test]
            fn reads_nothing_with_datardo_relation_detect_off_and_uses_what_a_diagram_found() {
                assert!(!needs_reading(&[], &place(), false));
                assert_eq!(used_references(&[], &local(), "shop"), None);
                let from_diagram = kept_after(&[], &KeptEvent::Found { graph: shop_graph(), connection: local() });
                assert_eq!(used_references(&from_diagram, &local(), "shop"), Some(&shop_graph()));
            }

            #[test]
            fn forgets_them_on_a_disconnect_the_first_tab_samples_again() {
                let forgotten = kept_after(&found(), &KeptEvent::Forgotten { connection: local() });
                assert!(needs_reading(&forgotten, &place(), true));
            }

            #[test]
            fn keeps_the_old_ones_as_old_when_a_read_fails_and_nothing_when_there_were_none() {
                let failed_event = KeptEvent::Failed { connection: local(), database: "shop".into() };
                let failed = kept_after(&kept_after(&found(), &reading()), &failed_event);
                assert_eq!(used_references(&failed, &local(), "shop"), Some(&shop_graph()));
                assert!(needs_reading(&failed, &place(), true));
                assert!(kept_after(&kept_after(&[], &reading()), &failed_event).is_empty());
            }
        }
    }

    #[test]
    fn writes_an_entry_and_an_event_as_the_typescript_does() {
        let entry = KeptEntry { connection: local(), database: "shop".into(), graph: None, old: false, reading: true };
        assert_eq!(
            serde_json::to_value(&entry).unwrap_or_default(),
            serde_json::json!({ "connection": "local", "database": "shop", "old": false, "reading": true })
        );
        let event: KeptEvent = serde_json::from_value(
            serde_json::json!({ "kind": "database-forgotten", "connection": "local", "database": "shop" }),
        )
        .unwrap_or(KeptEvent::Forgotten { connection: local() });
        assert_eq!(event, KeptEvent::DatabaseForgotten { connection: local(), database: "shop".into() });
    }
}
