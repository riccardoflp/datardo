//! Ported from `src/features/table/format-scopes.ts`
//! Feature: table.format-scopes
//!
//! Which formatting rules color a collection's table, from the four formatting scopes (this collection, its database,
//! its connection, everywhere), in the order they are tried: the nearest first, so that a rule for one collection wins
//! over a rule for everywhere. Also which tabs a change of a scope reaches, and what a drop, a rename or the removal of
//! a connection does to the rules kept.

use super::types::TableCollection;
use datardo_shared::formatting_rules::{
    CollectionFormatting, ConnectionFormatting, DatabaseFormatting, FORMAT_SCOPES, FormatRule, FormatScope,
    KeptFormatting,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A rule that reaches a collection, with the scope it is kept in.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScopedRule {
    /// The rule.
    pub rule: FormatRule,
    /// The scope it is kept in.
    pub scope: FormatScope,
}

/// The rules of a collection in the order they are tried, and the scopes it leaves out.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RulesOfCollection {
    /// The rules, in the order they are tried.
    pub rules: Vec<ScopedRule>,
    /// The scopes the collection leaves out.
    pub off: Vec<FormatScope>,
}

/// The rules of each of the four scopes that reach a collection.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct RulesByScope {
    /// The collection's own.
    pub collection: Vec<FormatRule>,
    /// Its database's.
    pub database: Vec<FormatRule>,
    /// Its connection's.
    pub connection: Vec<FormatRule>,
    /// Those for everywhere.
    pub global: Vec<FormatRule>,
}

impl RulesByScope {
    /// The rules of a scope.
    #[must_use]
    pub fn of(&self, scope: FormatScope) -> &[FormatRule] {
        match scope {
            FormatScope::Collection => &self.collection,
            FormatScope::Database => &self.database,
            FormatScope::Connection => &self.connection,
            FormatScope::Global => &self.global,
        }
    }
}

/// A scope of one place: a collection, a database or a connection, or everywhere.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "lowercase")]
pub enum ScopePlace {
    /// A collection.
    Collection {
        /// Its connection.
        connection: String,
        /// Its database.
        database: String,
        /// Its name.
        collection: String,
    },
    /// A database.
    Database {
        /// Its connection.
        connection: String,
        /// Its name.
        database: String,
    },
    /// A connection.
    Connection {
        /// Its id.
        connection: String,
    },
    /// Everywhere.
    Global,
}

/// The places of a collection's scopes that hold something.
struct Places<'a> {
    connection: Option<&'a ConnectionFormatting>,
    database: Option<&'a DatabaseFormatting>,
    collection: Option<&'a CollectionFormatting>,
}

fn places_of<'a>(kept: &'a KeptFormatting, place: &TableCollection) -> Places<'a> {
    let connection = kept.connections.get(&place.connection);
    let database = connection.and_then(|connection| connection.databases.get(&place.database));
    let collection = database.and_then(|database| database.collections.get(&place.collection));
    Places { connection, database, collection }
}

/// The rules of the four scopes that reach a collection, each list in its order, with none left out.
#[must_use]
pub fn rules_by_scope(kept: &KeptFormatting, place: &TableCollection) -> RulesByScope {
    let found = places_of(kept, place);
    RulesByScope {
        collection: found.collection.map(|each| each.rules.clone()).unwrap_or_default(),
        database: found.database.map(|each| each.rules.clone()).unwrap_or_default(),
        connection: found.connection.map(|each| each.rules.clone()).unwrap_or_default(),
        global: kept.global.clone(),
    }
}

/// The rules of the four scopes in the order they are tried, without the scopes left out and the ids seen already.
#[must_use]
pub fn ordered_rules(by_scope: &RulesByScope, off: &[FormatScope]) -> Vec<ScopedRule> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut rules = Vec::new();
    for scope in FORMAT_SCOPES.into_iter().filter(|each| !off.contains(each)) {
        for rule in by_scope.of(scope) {
            if seen.insert(rule.id()) {
                rules.push(ScopedRule { rule: rule.clone(), scope });
            }
        }
    }
    rules
}

/// Feature: table.format-scopes
///
/// The rules that color a collection's table, in the order they are tried, each with its scope: scope by scope from
/// the nearest, each list in its order, without the scopes the collection leaves out; a rule whose id was seen in a
/// nearer scope is left out.
#[must_use]
pub fn rules_in_order(kept: &KeptFormatting, place: &TableCollection) -> RulesOfCollection {
    let off = scopes_off(kept, place);
    RulesOfCollection { rules: ordered_rules(&rules_by_scope(kept, place), &off), off }
}

/// The scopes a collection leaves out (a section's checkbox).
#[must_use]
pub fn scopes_off(kept: &KeptFormatting, place: &TableCollection) -> Vec<FormatScope> {
    places_of(kept, place).collection.map(|collection| collection.off.clone()).unwrap_or_default()
}

/// How many rules that are on color a collection's table: the count of the **Formatting** button (`table.show`).
#[must_use]
pub fn rules_on(kept: &KeptFormatting, place: &TableCollection) -> usize {
    rules_in_order(kept, place).rules.iter().filter(|each| each.rule.is_enabled()).count()
}

/// The place of a scope that reaches a collection: the collection, its database, its connection, or everywhere.
#[must_use]
pub fn place_of_scope(scope: FormatScope, place: &TableCollection) -> ScopePlace {
    match scope {
        FormatScope::Collection => ScopePlace::Collection {
            connection: place.connection.clone(),
            database: place.database.clone(),
            collection: place.collection.clone(),
        },
        FormatScope::Database => {
            ScopePlace::Database { connection: place.connection.clone(), database: place.database.clone() }
        }
        FormatScope::Connection => ScopePlace::Connection { connection: place.connection.clone() },
        FormatScope::Global => ScopePlace::Global,
    }
}

/// The scope of the rule of an id among those that reach a collection, the nearest first.
#[must_use]
pub fn scope_of_rule(by_scope: &RulesByScope, id: &str) -> Option<FormatScope> {
    FORMAT_SCOPES.into_iter().find(|scope| by_scope.of(*scope).iter().any(|rule| rule.id() == id))
}

/// Every rule id Datardo keeps, in every scope: a new rule takes an id none of them has.
#[must_use]
pub fn rule_ids(kept: &KeptFormatting) -> BTreeSet<String> {
    let mut ids: BTreeSet<String> = kept.global.iter().map(|rule| rule.id().to_owned()).collect();
    for connection in kept.connections.values() {
        ids.extend(connection.rules.iter().map(|rule| rule.id().to_owned()));
        for database in connection.databases.values() {
            ids.extend(database.rules.iter().map(|rule| rule.id().to_owned()));
            for collection in database.collections.values() {
                ids.extend(collection.rules.iter().map(|rule| rule.id().to_owned()));
            }
        }
    }
    ids
}

/// Whether a change to the rules of a scope reaches the tab of a collection, which is then colored again.
#[must_use]
pub fn scope_reaches(place: &ScopePlace, tab: &TableCollection) -> bool {
    match place {
        ScopePlace::Global => true,
        ScopePlace::Connection { connection } => *connection == tab.connection,
        ScopePlace::Database { connection, database } => *connection == tab.connection && *database == tab.database,
        ScopePlace::Collection { connection, database, collection } => {
            *connection == tab.connection && *database == tab.database && *collection == tab.collection
        }
    }
}

/// The rules kept with one database changed, or removed when `change` gives nothing.
fn with_database(
    kept: &KeptFormatting,
    connection: &str,
    database: &str,
    change: impl FnOnce(&DatabaseFormatting) -> Option<DatabaseFormatting>,
) -> KeptFormatting {
    let Some(current) = kept.connections.get(connection).and_then(|found| found.databases.get(database)) else {
        return kept.clone();
    };
    let changed = change(current);
    let mut next = kept.clone();
    if let Some(found) = next.connections.get_mut(connection) {
        match changed {
            Some(changed) => {
                found.databases.insert(database.to_owned(), changed);
            }
            None => {
                found.databases.remove(database);
            }
        }
    }
    next
}

/// Removing a connection removes the rules of the connection, of its databases and of its collections.
#[must_use]
pub fn without_connection(kept: &KeptFormatting, connection: &str) -> KeptFormatting {
    let mut next = kept.clone();
    next.connections.remove(connection);
    next
}

/// **Drop database…** made from Datardo removes the database's rules and those of its collections.
#[must_use]
pub fn without_database(kept: &KeptFormatting, connection: &str, database: &str) -> KeptFormatting {
    with_database(kept, connection, database, |_| None)
}

/// **Drop…** of a collection or a view made from Datardo removes its rules and the scopes it leaves out.
#[must_use]
pub fn without_collection(kept: &KeptFormatting, place: &TableCollection) -> KeptFormatting {
    with_database(kept, &place.connection, &place.database, |database| {
        let mut next = database.clone();
        next.collections.remove(&place.collection);
        Some(next)
    })
}

/// **Rename collection…** made from Datardo moves the collection's rules and what it leaves out to the new name.
#[must_use]
pub fn with_renamed_collection(kept: &KeptFormatting, place: &TableCollection, name: &str) -> KeptFormatting {
    let Some(moved) = places_of(kept, place).collection.cloned() else {
        return kept.clone();
    };
    if name == place.collection {
        return kept.clone();
    }
    with_database(kept, &place.connection, &place.database, |database| {
        let mut next = database.clone();
        next.collections.remove(&place.collection);
        next.collections.insert(name.to_owned(), moved);
        Some(next)
    })
}

/// A collection's own rules, in their order (the scope **This collection**).
#[must_use]
pub fn collection_rules(kept: &KeptFormatting, place: &TableCollection) -> Vec<FormatRule> {
    places_of(kept, place).collection.map(|collection| collection.rules.clone()).unwrap_or_default()
}

/// A connection's rules changed; a connection left with nothing goes.
fn with_connection(
    kept: &KeptFormatting,
    id: &str,
    change: impl FnOnce(ConnectionFormatting) -> ConnectionFormatting,
) -> KeptFormatting {
    let next = change(kept.connections.get(id).cloned().unwrap_or_default());
    let empty = next.rules.is_empty() && next.databases.is_empty();
    let mut changed = kept.clone();
    if empty {
        changed.connections.remove(id);
    } else {
        changed.connections.insert(id.to_owned(), next);
    }
    changed
}

/// A database's rules changed; a database left with nothing goes, and its connection when it is left with nothing.
fn with_database_of(
    kept: &KeptFormatting,
    connection: &str,
    database: &str,
    change: impl FnOnce(DatabaseFormatting) -> DatabaseFormatting,
) -> KeptFormatting {
    with_connection(kept, connection, |mut found| {
        let next = change(found.databases.get(database).cloned().unwrap_or_default());
        if next.rules.is_empty() && next.collections.is_empty() {
            found.databases.remove(database);
        } else {
            found.databases.insert(database.to_owned(), next);
        }
        found
    })
}

/// A collection's rules or the scopes it leaves out changed; a collection left with nothing goes, and so on up.
fn with_collection_of(
    kept: &KeptFormatting,
    place: &TableCollection,
    change: impl FnOnce(CollectionFormatting) -> CollectionFormatting,
) -> KeptFormatting {
    with_database_of(kept, &place.connection, &place.database, |mut database| {
        let next = change(database.collections.get(&place.collection).cloned().unwrap_or_default());
        if next.rules.is_empty() && next.off.is_empty() {
            database.collections.remove(&place.collection);
        } else {
            database.collections.insert(place.collection.clone(), next);
        }
        database
    })
}

/// A collection's own rules replaced by `rules`, the scopes it leaves out kept; a collection left with nothing goes,
/// and so do a database and a connection left with nothing.
#[must_use]
pub fn with_collection_rules(kept: &KeptFormatting, place: &TableCollection, rules: Vec<FormatRule>) -> KeptFormatting {
    with_collection_of(kept, place, |collection| CollectionFormatting { rules, ..collection })
}

/// The collection of a scope's place of a collection.
fn collection_place(connection: &str, database: &str, collection: &str) -> TableCollection {
    TableCollection {
        connection: connection.to_owned(),
        database: database.to_owned(),
        collection: collection.to_owned(),
    }
}

/// The rules of a scope's place: a collection's own, a database's, a connection's, or those for everywhere.
#[must_use]
pub fn rules_of_place(kept: &KeptFormatting, place: &ScopePlace) -> Vec<FormatRule> {
    match place {
        ScopePlace::Global => kept.global.clone(),
        ScopePlace::Connection { connection } => {
            kept.connections.get(connection).map(|found| found.rules.clone()).unwrap_or_default()
        }
        ScopePlace::Database { connection, database } => kept
            .connections
            .get(connection)
            .and_then(|found| found.databases.get(database))
            .map(|found| found.rules.clone())
            .unwrap_or_default(),
        ScopePlace::Collection { connection, database, collection } => {
            collection_rules(kept, &collection_place(connection, database, collection))
        }
    }
}

/// The rules of a scope's place replaced by `rules`, in their order; what is left with nothing goes.
#[must_use]
pub fn with_place_rules(kept: &KeptFormatting, place: &ScopePlace, rules: Vec<FormatRule>) -> KeptFormatting {
    match place {
        ScopePlace::Global => KeptFormatting { global: rules, connections: kept.connections.clone() },
        ScopePlace::Connection { connection } => {
            with_connection(kept, connection, |found| ConnectionFormatting { rules, ..found })
        }
        ScopePlace::Database { connection, database } => {
            with_database_of(kept, connection, database, |found| DatabaseFormatting { rules, ..found })
        }
        ScopePlace::Collection { connection, database, collection } => {
            with_collection_rules(kept, &collection_place(connection, database, collection), rules)
        }
    }
}

/// The scopes a collection leaves out replaced by `off`, its rules kept (a section's checkbox).
#[must_use]
pub fn with_scopes_off(kept: &KeptFormatting, place: &TableCollection, off: &[FormatScope]) -> KeptFormatting {
    let known: Vec<FormatScope> = FORMAT_SCOPES.into_iter().filter(|scope| off.contains(scope)).collect();
    with_collection_of(kept, place, |collection| CollectionFormatting { off: known, ..collection })
}

/// How many rules a connection keeps: its own, its databases' and its collections' (`connection.remove`).
#[must_use]
pub fn rules_of_connection(kept: &KeptFormatting, connection: &str) -> usize {
    let Some(found) = kept.connections.get(connection) else {
        return 0;
    };
    found.rules.len()
        + found
            .databases
            .values()
            .map(|database| {
                database.rules.len()
                    + database.collections.values().map(|collection| collection.rules.len()).sum::<usize>()
            })
            .sum::<usize>()
}

/// Which collections of a database a drop made from Datardo removes: those named, or the whole database.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DroppedCollections<'a> {
    /// The collections named.
    Named(&'a [String]),
    /// The whole database.
    WholeDatabase,
}

/// Whether a drop made from Datardo would forget rules: the collections named, or the whole database.
#[must_use]
pub fn has_rules_of(kept: &KeptFormatting, connection: &str, database: &str, collections: DroppedCollections) -> bool {
    let Some(found) = kept.connections.get(connection).and_then(|found| found.databases.get(database)) else {
        return false;
    };
    match collections {
        DroppedCollections::WholeDatabase => {
            !found.rules.is_empty() || found.collections.values().any(|each| !each.rules.is_empty())
        }
        DroppedCollections::Named(names) => {
            names.iter().any(|name| found.collections.get(name).is_some_and(|collection| !collection.rules.is_empty()))
        }
    }
}

#[cfg(test)]
mod tests {
    mod table_format_scopes {
        use super::super::*;
        use crate::table::testing::condition;

        fn orders() -> TableCollection {
            collection_place("local", "shop", "orders")
        }

        fn customers() -> TableCollection {
            collection_place("local", "shop", "customers")
        }

        fn leads() -> TableCollection {
            collection_place("local", "crm", "leads")
        }

        fn rule(id: &str, color: &str) -> FormatRule {
            FormatRule::Condition(condition(id, "{}", color, None))
        }

        /// A row rule `{}` of each color in each scope: the collection's red, the database's orange, the
        /// connection's yellow, everywhere's green.
        fn kept(off: &[FormatScope]) -> KeptFormatting {
            let mut kept = KeptFormatting { global: vec![rule("g", "green")], ..KeptFormatting::default() };
            let mut database = DatabaseFormatting { rules: vec![rule("d", "orange")], ..DatabaseFormatting::default() };
            database
                .collections
                .insert("orders".into(), CollectionFormatting { rules: vec![rule("o", "red")], off: off.to_vec() });
            let mut connection =
                ConnectionFormatting { rules: vec![rule("c", "yellow")], ..ConnectionFormatting::default() };
            connection.databases.insert("shop".into(), database);
            kept.connections.insert("local".into(), connection);
            kept
        }

        fn ids(rules: &KeptFormatting, place: &TableCollection) -> Vec<String> {
            rules_in_order(rules, place)
                .rules
                .iter()
                .map(|each| format!("{}:{}", each.scope.name(), each.rule.id()))
                .collect()
        }

        #[test]
        fn tries_the_collection_the_database_the_connection_and_everywhere_in_that_order() {
            assert_eq!(ids(&kept(&[]), &orders()), ["collection:o", "database:d", "connection:c", "global:g"]);
            assert_eq!(ids(&kept(&[]), &customers()), ["database:d", "connection:c", "global:g"]);
            let other = TableCollection { connection: "other".into(), ..orders() };
            assert_eq!(ids(&kept(&[]), &other), ["global:g"]);
        }

        #[test]
        fn colors_the_row_with_the_collection_s_rule_and_with_the_database_s_when_the_collection_leaves_its_own_out() {
            use crate::table::format_table::table_format;
            use crate::table::testing::documents;
            let row_of = |rules: &KeptFormatting| {
                let in_order: Vec<FormatRule> =
                    rules_in_order(rules, &orders()).rules.into_iter().map(|each| each.rule).collect();
                table_format(&in_order, &documents(&["{ a: 1 }"]), false, 0.0).documents[0]
                    .row
                    .as_ref()
                    .map(|row| row.color.name())
            };
            assert_eq!(row_of(&kept(&[])), Some("red"));
            assert_eq!(row_of(&kept(&[FormatScope::Collection])), Some("orange"));
            assert_eq!(rules_in_order(&kept(&[FormatScope::Collection]), &orders()).off, [FormatScope::Collection]);
        }

        #[test]
        fn leaves_everywhere_out_of_shop_orders_only() {
            let off = [FormatScope::Global];
            assert_eq!(ids(&kept(&off), &orders()), ["collection:o", "database:d", "connection:c"]);
            assert_eq!(ids(&kept(&off), &customers()), ["database:d", "connection:c", "global:g"]);
        }

        #[test]
        fn leaves_out_a_rule_whose_id_was_seen_in_a_nearer_scope() {
            let twice = KeptFormatting { global: vec![rule("o", "blue"), rule("g", "green")], ..kept(&[]) };
            assert_eq!(ids(&twice, &orders()), ["collection:o", "database:d", "connection:c", "global:g"]);
        }

        #[test]
        fn reaches_the_tabs_of_a_database_s_collections_with_a_change_to_its_rules_and_every_tab_with_everywhere_s() {
            let database = ScopePlace::Database { connection: "local".into(), database: "shop".into() };
            assert!(scope_reaches(&database, &customers()));
            assert!(!scope_reaches(&database, &leads()));
            assert!([orders(), customers(), leads()].iter().all(|place| scope_reaches(&ScopePlace::Global, place)));
            let other = TableCollection { connection: "other".into(), ..orders() };
            assert!(!scope_reaches(&ScopePlace::Connection { connection: "local".into() }, &other));
            assert!(!scope_reaches(&place_of_scope(FormatScope::Collection, &orders()), &customers()));
        }

        #[test]
        fn removes_the_rules_of_a_removed_connection_its_databases_and_its_collections_and_keeps_everywhere_s() {
            let left = without_connection(&kept(&[]), "local");
            assert!(left.connections.is_empty());
            assert_eq!(ids(&left, &orders()), ["global:g"]);
        }

        #[test]
        fn removes_with_a_dropped_database_its_rules_and_its_collections_and_with_a_dropped_collection_its_own() {
            assert_eq!(ids(&without_database(&kept(&[]), "local", "shop"), &orders()), ["connection:c", "global:g"]);
            assert_eq!(
                ids(&without_collection(&kept(&[FormatScope::Global]), &orders()), &orders()),
                ["database:d", "connection:c", "global:g"]
            );
            assert_eq!(without_collection(&kept(&[]), &leads()), kept(&[]));
        }

        #[test]
        fn moves_the_rules_of_a_renamed_collection_and_what_it_leaves_out_to_the_new_name() {
            let renamed = with_renamed_collection(&kept(&[FormatScope::Global]), &orders(), "orders_2024");
            let new_place = TableCollection { collection: "orders_2024".into(), ..orders() };
            assert_eq!(ids(&renamed, &new_place), ["collection:o", "database:d", "connection:c"]);
            assert_eq!(ids(&renamed, &orders()), ["database:d", "connection:c", "global:g"]);
        }
    }
}
