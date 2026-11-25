//! Ported from `src/features/compare/page/memory.ts`
//! What the tab of a comparison keeps (`compare.show`, `tab.restore`): the two sides as the page shows them (after
//! **⇄** too), the filter, **Ignore** and the two options, as the text the tab's memory holds (`TabMemory.choices`).
//! The page starts `compare.show` with `{ keep: { tab, choices } }` when they change, which changes the tab's title
//! and memory with the app step `compare.keep`.

use crate::compare::types::{ComparisonOptions, SideRef};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::Record;
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};

/// What the page keeps with its tab.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeptComparison {
    /// The left side.
    pub left: SideRef,
    /// The right side, once chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<SideRef>,
    /// The options.
    pub options: ComparisonOptions,
}

/// The options of a new page: no filter, nothing ignored, both options on.
#[must_use]
pub fn default_options() -> ComparisonOptions {
    ComparisonOptions { filter: String::new(), ignore: String::new(), ignore_order: true, numbers_by_value: true }
}

fn add_side(choices: &mut Record<String>, side: &SideRef, keys: [&str; 4]) {
    let [connection, database, collection, view] = keys;
    choices.insert(connection, side.connection.to_string());
    choices.insert(database, side.database.clone());
    choices.insert(collection, side.collection.clone());
    choices.insert(view, side.view.to_string());
}

const LEFT_KEYS: [&str; 4] = ["left.connection", "left.database", "left.collection", "left.view"];
const RIGHT_KEYS: [&str; 4] = ["right.connection", "right.database", "right.collection", "right.view"];

/// The comparison as the tab's memory keeps it.
#[must_use]
pub fn choices_of(kept: &KeptComparison) -> Record<String> {
    let mut choices = Record::new();
    add_side(&mut choices, &kept.left, LEFT_KEYS);
    if let Some(right) = &kept.right {
        add_side(&mut choices, right, RIGHT_KEYS);
    }
    choices.insert("filter", kept.options.filter.clone());
    choices.insert("ignore", kept.options.ignore.clone());
    choices.insert("ignoreOrder", kept.options.ignore_order.to_string());
    choices.insert("numbersByValue", kept.options.numbers_by_value.to_string());
    choices
}

fn side_of(choices: &Record<String>, keys: [&str; 4]) -> Option<SideRef> {
    let [connection, database, collection, view] = keys;
    Some(SideRef {
        connection: ConnectionId::from(choices.get(connection)?.as_str()),
        database: choices.get(database)?.clone(),
        collection: choices.get(collection)?.clone(),
        view: choices.get(view).is_some_and(|view| view == "true"),
    })
}

/// The left side a tab was opened on: its connection, its database and the collection its `of` names.
#[must_use]
pub fn left_of_shows(shows: &TabShows) -> Option<SideRef> {
    let TabShows::Page { connection, database: Some(database), of, .. } = shows else {
        return None;
    };
    let namespace = of.as_ref().and_then(|of| of.first())?;
    let collection = namespace.strip_prefix(&format!("{database}."))?;
    Some(SideRef {
        connection: connection.clone(),
        database: database.clone(),
        collection: collection.to_owned(),
        view: false,
    })
}

/// The comparison a tab keeps: what its memory says, else the collection it was opened on and the default options.
#[must_use]
pub fn kept_of(shows: &TabShows, choices: Option<&Record<String>>) -> Option<KeptComparison> {
    let empty = Record::new();
    let kept = choices.unwrap_or(&empty);
    let left = side_of(kept, LEFT_KEYS).or_else(|| left_of_shows(shows))?;
    let defaults = default_options();
    Some(KeptComparison {
        left,
        right: side_of(kept, RIGHT_KEYS),
        options: ComparisonOptions {
            filter: kept.get("filter").cloned().unwrap_or(defaults.filter),
            ignore: kept.get("ignore").cloned().unwrap_or(defaults.ignore),
            ignore_order: kept.get("ignoreOrder").is_none_or(|value| value != "false"),
            numbers_by_value: kept.get("numbersByValue").is_none_or(|value| value != "false"),
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod compare_show {
        use super::super::*;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn left() -> SideRef {
            SideRef { connection: "c-local".into(), database: "shop".into(), collection: "orders".into(), view: false }
        }

        fn right() -> SideRef {
            SideRef {
                connection: "c-prod".into(),
                database: "shop".into(),
                collection: "orders_2023".into(),
                view: false,
            }
        }

        fn options() -> ComparisonOptions {
            ComparisonOptions {
                filter: "{ status: \"new\" }".into(),
                ignore: "updatedAt".into(),
                ignore_order: false,
                numbers_by_value: true,
            }
        }

        /// What `compare.show`'s `pageShows` gives for a left side.
        fn page_shows(left: &SideRef) -> TabShows {
            TabShows::Page {
                connection: left.connection.clone(),
                title: format!("Compare: {}", left.collection),
                page: "compare".into(),
                database: Some(left.database.clone()),
                of: Some(vec![format!("{}.{}", left.database, left.collection)]),
            }
        }

        #[test]
        fn keeps_the_two_sides_the_filter_ignore_and_the_two_options_with_the_tab_and_reads_them_back() {
            let kept = KeptComparison { left: left(), right: Some(right()), options: options() };
            let choices = choices_of(&kept);
            let written = to_json(&choices);
            assert_eq!(written["right.collection"], json!("orders_2023"));
            assert_eq!(written["filter"], json!("{ status: \"new\" }"));
            assert_eq!(written["ignoreOrder"], json!("false"));
            assert_eq!(kept_of(&page_shows(&left()), Some(&choices)), Some(kept));
        }

        #[test]
        fn opens_a_tab_with_no_memory_on_the_collection_it_names_with_the_default_options() {
            assert_eq!(left_of_shows(&page_shows(&left())), Some(left()));
            assert_eq!(
                to_json(&kept_of(&page_shows(&left()), None)),
                json!({
                    "left": { "connection": "c-local", "database": "shop", "collection": "orders", "view": false },
                    "options": { "filter": "", "ignore": "", "ignoreOrder": true, "numbersByValue": true },
                })
            );
        }
    }
}
