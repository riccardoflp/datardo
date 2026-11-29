//! What a copy or a move does to the formatting rules (`table.formatting-file`): a connection duplicated or pasted
//! takes the rules of the connection and of its databases, not those of its collections (`connection.duplicate`,
//! `connection.paste`); a collection or a database moved to another database or connection takes its rules with it
//! (`transfer.move`, `manage.rename-database`). Ported from Mongoster 0.12.0's `src/formattingStore.ts ›
//! copyConnectionFormatting`.

use crate::table::types::TableCollection;
use datardo_shared::formatting_rules::{ConnectionFormatting, DatabaseFormatting, KeptFormatting};

/// The rules of the connection `from` and of its databases, given to the connection `to`; those of its collections
/// stay with `from` alone. Nothing changes when `from` has none.
#[must_use]
pub fn with_connection_copied(kept: &KeptFormatting, from: &str, to: &str) -> KeptFormatting {
    let Some(original) = kept.connections.get(from) else {
        return kept.clone();
    };
    let databases = original
        .databases
        .iter()
        .filter(|(_, database)| !database.rules.is_empty())
        .map(|(name, database)| {
            (name.clone(), DatabaseFormatting { rules: database.rules.clone(), collections: Default::default() })
        })
        .collect();
    let copy = ConnectionFormatting { rules: original.rules.clone(), databases };
    if copy.rules.is_empty() && copy.databases.is_empty() {
        return kept.clone();
    }
    let mut next = kept.clone();
    next.connections.insert(to.to_owned(), copy);
    next
}

fn database_of<'a>(kept: &'a KeptFormatting, connection: &str, database: &str) -> Option<&'a DatabaseFormatting> {
    kept.connections.get(connection).and_then(|found| found.databases.get(database))
}

/// A database's formatting put in place of what `connection › database` had; a database left with nothing goes, and
/// a connection left with nothing too.
fn with_database_set(
    kept: &KeptFormatting,
    connection: &str,
    database: &str,
    value: Option<DatabaseFormatting>,
) -> KeptFormatting {
    let mut next = kept.clone();
    let found = next.connections.entry(connection.to_owned()).or_default();
    match value.filter(|value| !value.rules.is_empty() || !value.collections.is_empty()) {
        Some(value) => {
            found.databases.insert(database.to_owned(), value);
        }
        None => {
            found.databases.remove(database);
        }
    }
    if found.rules.is_empty() && found.databases.is_empty() {
        next.connections.remove(connection);
    }
    next
}

/// A collection's own rules and the scopes it leaves out, moved from `from` to `to`, on any database of any
/// connection; what `to` had is replaced. Nothing changes when `from` has none.
#[must_use]
pub fn with_collection_moved(kept: &KeptFormatting, from: &TableCollection, to: &TableCollection) -> KeptFormatting {
    let Some(moved) = database_of(kept, &from.connection, &from.database)
        .and_then(|database| database.collections.get(&from.collection))
        .cloned()
    else {
        return kept.clone();
    };
    if from == to {
        return kept.clone();
    }
    let mut left = database_of(kept, &from.connection, &from.database).cloned().unwrap_or_default();
    left.collections.remove(&from.collection);
    let next = with_database_set(kept, &from.connection, &from.database, Some(left));
    let mut arrived = database_of(&next, &to.connection, &to.database).cloned().unwrap_or_default();
    arrived.collections.insert(to.collection.clone(), moved);
    with_database_set(&next, &to.connection, &to.database, Some(arrived))
}

/// A database's rules and those of its collections, moved to `to_connection › to_database`; what was there is
/// replaced. Nothing changes when the database has none.
#[must_use]
pub fn with_database_moved(
    kept: &KeptFormatting,
    from: (&str, &str),
    to_connection: &str,
    to_database: &str,
) -> KeptFormatting {
    let (connection, database) = from;
    let Some(moved) = database_of(kept, connection, database).cloned() else {
        return kept.clone();
    };
    if (connection, database) == (to_connection, to_database) {
        return kept.clone();
    }
    let next = with_database_set(kept, connection, database, None);
    with_database_set(&next, to_connection, to_database, Some(moved))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::table::testing::condition;
    use datardo_shared::formatting_rules::{CollectionFormatting, FormatRule};

    fn rule(id: &str) -> FormatRule {
        FormatRule::Condition(condition(id, "{}", "red", None))
    }

    fn kept() -> KeptFormatting {
        let mut collections = std::collections::BTreeMap::new();
        collections.insert("orders".to_owned(), CollectionFormatting { rules: vec![rule("total")], off: vec![] });
        let mut databases = std::collections::BTreeMap::new();
        databases.insert("shop".to_owned(), DatabaseFormatting { rules: vec![rule("name")], collections });
        let mut connections = std::collections::BTreeMap::new();
        connections.insert("c-local".to_owned(), ConnectionFormatting { rules: vec![rule("_id")], databases });
        KeptFormatting { global: vec![], connections }
    }

    fn place(connection: &str, database: &str, collection: &str) -> TableCollection {
        TableCollection {
            connection: connection.to_owned(),
            database: database.to_owned(),
            collection: collection.to_owned(),
        }
    }

    #[test]
    fn a_copied_connection_takes_the_rules_of_the_connection_and_its_databases_not_of_its_collections() {
        let next = with_connection_copied(&kept(), "c-local", "c-copy");
        let copy = next.connections.get("c-copy").unwrap();
        assert_eq!(copy.rules, vec![rule("_id")]);
        let shop = copy.databases.get("shop").unwrap();
        assert_eq!(shop.rules, vec![rule("name")]);
        assert!(shop.collections.is_empty());
        assert_eq!(next.connections.get("c-local"), kept().connections.get("c-local"));
    }

    #[test]
    fn a_moved_collection_takes_its_rules_to_another_database_or_connection() {
        let next =
            with_collection_moved(&kept(), &place("c-local", "shop", "orders"), &place("c-stage", "crm", "orders"));
        let shop = next.connections.get("c-local").unwrap().databases.get("shop").unwrap();
        assert!(shop.collections.is_empty());
        let crm = next.connections.get("c-stage").unwrap().databases.get("crm").unwrap();
        assert_eq!(crm.collections.get("orders").unwrap().rules, vec![rule("total")]);
    }

    #[test]
    fn a_moved_database_takes_its_rules_and_those_of_its_collections() {
        let next = with_database_moved(&kept(), ("c-local", "shop"), "c-local", "store");
        let local = next.connections.get("c-local").unwrap();
        assert!(!local.databases.contains_key("shop"));
        assert_eq!(local.databases.get("store").unwrap().collections.len(), 1);
    }
}
