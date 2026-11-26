//! Ported from `src/features/table/detect-columns.ts`
//! Feature: table.detect-columns
//!
//! Works out which columns the table has from the documents it shows, since a collection has no fixed schema: one
//! column per field of the page, `_id` first, sub-documents and arrays of sub-documents expandable into columns.

use super::types::{ColumnNode, Document};
use crate::js_like::js_entries;
use crate::query::mongosh::ejson::{subdocument, wrapper_type};
use datardo_shared::json::{Json, JsonObject};
use std::collections::HashSet;

/// A column that is drawn: a leaf of the tree, with the expanded groups it opens and closes, outermost first.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Leaf<'a> {
    /// The column.
    pub node: &'a ColumnNode,
    /// The keys of the groups it opens.
    pub starts: Vec<String>,
    /// The keys of the groups it closes.
    pub ends: Vec<String>,
}

fn has_fields(value: Option<&Json>) -> bool {
    subdocument(value).is_some_and(|object| !object.is_empty())
}

fn has_subdocument_elements(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Array(elements)) if elements.iter().any(|element| has_fields(Some(element))))
}

/// The sub-documents at a path, looking inside the elements of arrays.
fn objects_at<'a>(documents: &'a [Document], path: &[String]) -> Vec<&'a JsonObject> {
    // A value that is not a sub-document is passed over at each step, as it is at the end.
    let mut current: Vec<&'a JsonObject> =
        documents.iter().filter(|document| wrapper_type(document).is_none()).collect();
    for segment in path {
        let mut next: Vec<&'a JsonObject> = Vec::new();
        for object in current {
            match object.get(segment) {
                Some(Json::Array(inner)) => next.extend(inner.iter().filter_map(|value| subdocument(Some(value)))),
                Some(inner) => next.extend(subdocument(Some(inner))),
                None => {}
            }
        }
        current = next;
    }
    current
}

fn columns_below(
    documents: &[Document],
    expanded: &HashSet<String>,
    prefix: &[String],
    array_depth: Option<u32>,
) -> Vec<ColumnNode> {
    let objects = objects_at(documents, prefix);
    let mut names: Vec<String> = Vec::new();
    for object in &objects {
        for (key, _) in js_entries(object) {
            if !names.contains(key) {
                names.push(key.clone());
            }
        }
    }
    if prefix.is_empty()
        && let Some(at) = names.iter().position(|name| name == "_id")
    {
        let id = names.remove(at);
        names.insert(0, id);
    }
    names
        .into_iter()
        .map(|name| {
            let mut path = prefix.to_vec();
            path.push(name.clone());
            let key = path.join(".");
            // Inside the elements of an expanded array, an array is a plain value: one level of sub-rows only.
            let array =
                array_depth.is_none() && objects.iter().any(|object| has_subdocument_elements(object.get(&name)));
            let expandable = array || objects.iter().any(|object| has_fields(object.get(&name)));
            let children = if expandable && expanded.contains(&key) {
                let depth = if array { Some(depth_of(&path)) } else { array_depth };
                Some(columns_below(documents, expanded, &path, depth))
            } else {
                None
            };
            ColumnNode { path, key, expandable, array, array_depth, children }
        })
        .collect()
}

/// The length of a path, as an array depth.
fn depth_of(path: &[String]) -> u32 {
    u32::try_from(path.len()).unwrap_or(u32::MAX)
}

/// Feature: table.detect-columns
///
/// The tree of columns of a page: one per field of its documents, `_id` first and the others in the order first met;
/// the expanded paths that can be expanded in this page have their children.
#[must_use]
pub fn columns_of_documents<S: AsRef<str>>(documents: &[Document], expanded: &[S]) -> Vec<ColumnNode> {
    let expanded: HashSet<String> = expanded.iter().map(|each| each.as_ref().to_owned()).collect();
    columns_below(documents, &expanded, &[], None)
}

/// The columns that are drawn, from left to right, with the groups each opens and closes.
#[must_use]
pub fn leaves(nodes: &[ColumnNode]) -> Vec<Leaf<'_>> {
    nodes
        .iter()
        .flat_map(|node| match &node.children {
            Some(children) if !children.is_empty() => {
                let inner = leaves(children);
                let last = inner.len().saturating_sub(1);
                inner
                    .into_iter()
                    .enumerate()
                    .map(|(index, leaf)| Leaf {
                        node: leaf.node,
                        starts: if index == 0 { prefixed(&node.key, leaf.starts) } else { leaf.starts },
                        ends: if index == last { prefixed(&node.key, leaf.ends) } else { leaf.ends },
                    })
                    .collect::<Vec<_>>()
            }
            _ => vec![Leaf { node, starts: Vec::new(), ends: Vec::new() }],
        })
        .collect()
}

fn prefixed(key: &str, rest: Vec<String>) -> Vec<String> {
    let mut keys = vec![key.to_owned()];
    keys.extend(rest);
    keys
}

/// How many columns are drawn under a column.
#[must_use]
pub fn leaf_count(node: &ColumnNode) -> usize {
    node.children.as_ref().map_or(1, |children| children.iter().map(leaf_count).sum())
}

/// A column of the tree by its key.
#[must_use]
pub fn column_by_key<'a>(nodes: &'a [ColumnNode], key: &str) -> Option<&'a ColumnNode> {
    for node in nodes {
        if node.key == key {
            return Some(node);
        }
        if let Some(found) = node.children.as_deref().and_then(|children| column_by_key(children, key)) {
            return Some(found);
        }
    }
    None
}

/// The key of a column and every expandable path below it in the page, for **Expand all levels**.
#[must_use]
pub fn expandable_below(documents: &[Document], node: &ColumnNode) -> Vec<String> {
    fn walk(documents: &[Document], prefix: &[String], depth: Option<u32>, keys: &mut Vec<String>) {
        for child in columns_below(documents, &HashSet::new(), prefix, depth) {
            if child.expandable {
                keys.push(child.key.clone());
                walk(documents, &child.path, if child.array { Some(depth_of(&child.path)) } else { depth }, keys);
            }
        }
    }
    let mut keys = vec![node.key.clone()];
    walk(documents, &node.path, if node.array { Some(depth_of(&node.path)) } else { node.array_depth }, &mut keys);
    keys
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_detect_columns {
        use super::super::*;
        use crate::table::testing::{leaf_keys, leaf_names, people};
        use serde_json::json;

        const NONE: [&str; 0] = [];

        #[test]
        fn gives_the_columns_of_each_worked_example_in_order() {
            let people = people();
            assert_eq!(
                leaf_names(&columns_of_documents(&people, &NONE)),
                ["_id", "name", "address ▸", "items ▸[]", "tags", "email"]
            );
            assert_eq!(
                leaf_names(&columns_of_documents(&people, &["address"])),
                ["_id", "name", "address.city", "address.zip", "address.geo ▸", "items ▸[]", "tags", "email"]
            );
            assert_eq!(
                leaf_names(&columns_of_documents(&people, &["address", "address.geo"])),
                [
                    "_id",
                    "name",
                    "address.city",
                    "address.zip",
                    "address.geo.lat",
                    "address.geo.lng",
                    "items ▸[]",
                    "tags",
                    "email"
                ]
            );
            assert_eq!(
                leaf_names(&columns_of_documents(&people, &["items"])),
                [
                    "_id",
                    "name",
                    "address ▸",
                    "items.sku",
                    "items.qty",
                    "items.options ▸",
                    "items.parts",
                    "tags",
                    "email"
                ]
            );
            assert_eq!(
                leaf_names(&columns_of_documents(&people, &["name", "tags"])),
                ["_id", "name", "address ▸", "items ▸[]", "tags", "email"]
            );
        }

        #[test]
        fn has_no_email_column_in_a_page_without_the_second_document() {
            let people = people();
            let page = [people[0].clone(), people[2].clone()];
            assert!(!leaf_keys(&columns_of_documents(&page, &NONE)).contains(&"email".to_owned()));
        }

        #[test]
        fn does_not_expand_an_array_of_numbers_an_object_id_or_a_date_gives_nothing_for_no_documents() {
            let document = json!({
                "a": {}, "b": [], "c": [{ "$numberInt": "1" }, { "$numberInt": "2" }],
                "d": { "$oid": "65f1c0de65f1c0de65f1c0de" }, "e": { "$date": { "$numberLong": "0" } },
            });
            let documents = [document.as_object().unwrap().clone()];
            assert_eq!(
                leaf_names(&columns_of_documents(&documents, &["a", "b", "c", "d", "e"])),
                ["a", "b", "c", "d", "e"]
            );
            assert!(columns_of_documents(&[], &NONE).is_empty());
        }

        #[test]
        fn expands_all_levels_below_a_column_of_the_page() {
            let people = people();
            let columns = columns_of_documents(&people, &NONE);
            let address = column_by_key(&columns, "address").unwrap();
            assert_eq!(expandable_below(&people, address), ["address", "address.geo"]);
            let items = column_by_key(&columns, "items").unwrap();
            assert_eq!(expandable_below(&people, items), ["items", "items.options"]);
        }
    }

    use super::{column_by_key, columns_of_documents, leaf_count, leaves};

    #[test]
    fn opens_and_closes_the_groups_of_the_leaves_and_counts_them() {
        let people = crate::table::testing::people();
        let columns = columns_of_documents(&people, &["address", "address.geo"]);
        let drawn = leaves(&columns);
        let city = drawn.iter().find(|leaf| leaf.node.key == "address.city").unwrap();
        assert_eq!(city.starts, ["address"]);
        let lng = drawn.iter().find(|leaf| leaf.node.key == "address.geo.lng").unwrap();
        assert_eq!(lng.ends, ["address", "address.geo"]);
        assert_eq!(leaf_count(column_by_key(&columns, "address").unwrap()), 4);
    }
}
