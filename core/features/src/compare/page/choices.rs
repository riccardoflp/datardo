//! Ported from `src/features/compare/page/choices.ts`
//! The three lists of the right side of the comparison page (`compare.show`, "Choosing the right side"): the MongoDB
//! connections, the databases of the one chosen, and the collections and views of the database chosen, each with what
//! comes first and what is left out.

use crate::compare::text;
use crate::compare::types::SideRef;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A connection of **Connection**, with *same connection* and *read-only* beside it when they apply.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ConnectionChoice {
    /// The connection.
    pub connection: ConnectionId,
    /// Its name.
    pub name: String,
    /// The notes beside it.
    pub notes: Vec<String>,
}

/// A collection or a view of **Collection**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionChoice {
    /// Its name.
    pub name: String,
    /// Whether it is a view.
    pub view: bool,
}

/// The right side's connection and database, as **Collection** is listed for them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RightDatabase {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
}

/// The databases **Database** never lists.
const HIDDEN_DATABASES: [&str; 2] = ["local", "config"];

/// Two texts compared as JavaScript's `<` compares them: by their UTF-16 code units.
fn js_order(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

fn first_then_by_name<T: Clone>(items: &[T], name_of: impl Fn(&T) -> &str, first: &str) -> Vec<T> {
    let mut sorted = items.to_vec();
    sorted.sort_by(|one, other| {
        let (a, b) = (name_of(one), name_of(other));
        (b == first).cmp(&(a == first)).then_with(|| js_order(a, b))
    });
    sorted
}

/// **Connection**: the MongoDB connections, the left side's first, the others in their order.
#[must_use]
pub fn connection_choices(saved: &[ConnectionView], left: &SideRef) -> Vec<ConnectionChoice> {
    let mongo = saved.iter().filter(|connection| connection.saved.engine == EngineName::Mongodb);
    let (same, others): (Vec<_>, Vec<_>) = mongo.partition(|connection| connection.saved.id == left.connection);
    same.into_iter()
        .chain(others)
        .map(|connection| {
            let mut notes = Vec::new();
            if connection.saved.id == left.connection {
                notes.push(text::sides::SAME_CONNECTION.to_owned());
            }
            if connection.saved.read_only {
                notes.push(text::sides::READ_ONLY.to_owned());
            }
            ConnectionChoice { connection: connection.saved.id.clone(), name: connection.saved.name.clone(), notes }
        })
        .collect()
}

/// **Database**: the databases without `local` and `config`, the one with the left database's name first.
#[must_use]
pub fn database_choices<T: AsRef<str>>(names: &[T], left: &SideRef) -> Vec<String> {
    let kept: Vec<String> = names
        .iter()
        .map(|name| name.as_ref().to_owned())
        .filter(|name| !HIDDEN_DATABASES.contains(&name.as_str()))
        .collect();
    first_then_by_name(&kept, String::as_str, &left.database)
}

/// **Collection**: the collections and views of the database without the `system.` ones and without the left
/// collection itself, the one with the left collection's name first, then by name.
#[must_use]
pub fn collection_choices(listed: &[CollectionChoice], left: &SideRef, right: &RightDatabase) -> Vec<CollectionChoice> {
    let same_database = right.connection == left.connection && right.database == left.database;
    let kept: Vec<CollectionChoice> = listed
        .iter()
        .filter(|each| !each.name.starts_with("system.") && !(same_database && each.name == left.collection))
        .cloned()
        .collect();
    first_then_by_name(&kept, |each| each.name.as_str(), &left.collection)
}

/// The database chosen by itself: the one with the left database's name.
#[must_use]
pub fn database_chosen_by_itself(choices: &[String], left: &SideRef) -> Option<String> {
    choices.iter().find(|name| **name == left.database).cloned()
}

/// The collection chosen by itself: the one with the left collection's name.
#[must_use]
pub fn collection_chosen_by_itself(choices: &[CollectionChoice], left: &SideRef) -> Option<String> {
    choices.iter().find(|each| each.name == left.collection).map(|each| each.name.clone())
}

/// What the page says when **Collection** has nothing to list.
#[must_use]
pub fn nothing_to_compare(connection_name: &str, database: &str) -> String {
    text::sides::nothing_to_compare(connection_name, database)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left() -> SideRef {
        SideRef { connection: "c-local".into(), database: "shop".into(), collection: "orders".into(), view: false }
    }

    fn choice(name: &str) -> CollectionChoice {
        CollectionChoice { name: name.into(), view: false }
    }

    #[test]
    fn puts_the_left_names_first_then_orders_by_name() {
        let databases = database_choices(&["admin", "zoo", "local", "shop", "config", "Apple"], &left());
        assert_eq!(databases, vec!["shop", "Apple", "admin", "zoo"]);
        assert_eq!(database_chosen_by_itself(&databases, &left()), Some("shop".to_owned()));
        let listed = [choice("b"), choice("orders"), choice("system.views"), choice("a")];
        let elsewhere = RightDatabase { connection: "c-prod".into(), database: "shop".into() };
        let names: Vec<String> =
            collection_choices(&listed, &left(), &elsewhere).into_iter().map(|each| each.name).collect();
        assert_eq!(names, vec!["orders", "a", "b"]);
        let same = RightDatabase { connection: "c-local".into(), database: "shop".into() };
        let choices = collection_choices(&listed, &left(), &same);
        assert_eq!(choices, vec![choice("a"), choice("b")]);
        assert_eq!(collection_chosen_by_itself(&choices, &left()), None);
        assert_eq!(nothing_to_compare("Local", "shop"), "Local › shop has no other collection to compare with.");
    }
}
