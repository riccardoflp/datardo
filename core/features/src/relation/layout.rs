//! Ported from `src/features/relation/layout.ts`
//! Feature: relation.layout
//!
//! Places the boxes of the collections in columns that follow the references, so that most arrows point left and
//! related collections are near each other: a layered drawing of a directed graph (Sugiyama, Tagawa and Toda), the
//! layers from the longest path, the order in a layer from barycenters. The unrelated collections go in a grid below.

use super::model::rows::{BOX_WIDTH, box_height};
use super::types::{Layout, LayoutBox, Relation, SampledCollection};
use datardo_shared::js::utf16_cmp;
use std::collections::{HashMap, HashSet};

/// The space between two columns.
pub const COLUMN_GAP: f64 = 130.0;
/// The space between two boxes of a column, and between two rows of the grid.
pub const BOX_GAP: f64 = 36.0;
/// The sweeps that order the columns.
pub const SWEEPS: usize = 6;

/// What the layout is made from: the collections with their fields, and the relations.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LayoutGraph<'a> {
    /// The collections.
    pub collections: &'a [SampledCollection],
    /// The relations.
    pub relations: &'a [Relation],
}

/// Per collection, in the order of the names, the other collections it refers to.
type Links = Vec<(String, Vec<String>)>;

fn links_get<'a>(links: &'a Links, name: &str) -> &'a [String] {
    links.iter().find(|(from, _)| from == name).map_or(&[], |(_, tos)| tos.as_slice())
}

/// Per collection, the other collections it refers to (views to the collection they read); self-links left out.
fn links_of(graph: LayoutGraph<'_>, names: &[String]) -> Links {
    let known: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut links: Links = names.iter().map(|name| (name.clone(), Vec::new())).collect();
    for relation in graph.relations {
        if relation.from == relation.to || !known.contains(relation.to.as_str()) {
            continue;
        }
        if let Some((_, out)) = links.iter_mut().find(|(from, _)| *from == relation.from)
            && !out.contains(&relation.to)
        {
            out.push(relation.to.clone());
        }
    }
    links
}

/// The column of a collection, from those it refers to; a relation that would close a cycle is ignored.
fn column_of(name: &str, links: &Links, column: &mut HashMap<String, usize>, visiting: &mut HashSet<String>) -> usize {
    if let Some(known) = column.get(name) {
        return *known;
    }
    visiting.insert(name.to_owned());
    let mut found = 0;
    for to in links_get(links, name) {
        if !visiting.contains(to) {
            found = found.max(column_of(to, links, column, visiting) + 1);
        }
    }
    visiting.remove(name);
    column.insert(name.to_owned(), found);
    found
}

/// The column of each related collection: 0 when it refers to nothing, else one more than what it refers to.
fn columns_of(related: &[String], links: &Links) -> HashMap<String, usize> {
    let mut column = HashMap::new();
    let mut visiting = HashSet::new();
    for name in related {
        column_of(name, links, &mut column, &mut visiting);
    }
    column
}

fn neighbours_of(names: &[String], links: &Links) -> HashMap<String, Vec<String>> {
    let mut neighbours: HashMap<String, Vec<String>> = names.iter().map(|name| (name.clone(), Vec::new())).collect();
    for (from, tos) in links {
        for to in tos {
            if let Some(list) = neighbours.get_mut(from) {
                list.push(to.clone());
            }
            if let Some(list) = neighbours.get_mut(to) {
                list.push(from.clone());
            }
        }
    }
    neighbours
}

#[allow(clippy::cast_precision_loss)]
fn positions(columns: &[Vec<String>]) -> HashMap<String, f64> {
    columns
        .iter()
        .flat_map(|column| {
            let last = column.len().saturating_sub(1).max(1) as f64;
            column.iter().enumerate().map(move |(at, name)| (name.clone(), at as f64 / last))
        })
        .collect()
}

/// Sorts each column by the average position of its members' neighbours in the other columns, 6 times over.
#[allow(clippy::cast_precision_loss)]
fn ordered(columns: &mut [Vec<String>], neighbours: &HashMap<String, Vec<String>>) {
    for _ in 0..SWEEPS {
        let position = positions(columns);
        for column in columns.iter_mut() {
            let mut center: HashMap<String, f64> = HashMap::new();
            for name in column.iter() {
                let around: Vec<&String> = neighbours
                    .get(name)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter(|other| position.contains_key(*other) && !column.contains(other))
                    .collect();
                let sum: f64 = around.iter().map(|other| position.get(*other).copied().unwrap_or(0.0)).sum();
                let value = if around.is_empty() {
                    position.get(name).copied().unwrap_or(0.0)
                } else {
                    sum / around.len() as f64
                };
                center.insert(name.clone(), value);
            }
            let center_of = |name: &String| center.get(name).copied().unwrap_or(0.0);
            column.sort_by(|left, right| {
                let difference = center_of(left) - center_of(right);
                if difference < 0.0 {
                    std::cmp::Ordering::Less
                } else if difference > 0.0 {
                    std::cmp::Ordering::Greater
                } else {
                    utf16_cmp(left, right)
                }
            });
        }
    }
}

/// The boxes of the columns, and the height of the tallest.
#[allow(clippy::cast_precision_loss)]
fn place_columns(columns: &[Vec<String>], height_of: &dyn Fn(&str) -> f64) -> (Vec<LayoutBox>, f64) {
    let column_heights: Vec<f64> = columns
        .iter()
        .map(|column| {
            column.iter().map(|name| height_of(name)).sum::<f64>() + BOX_GAP * column.len().saturating_sub(1) as f64
        })
        .collect();
    let tallest = column_heights.iter().copied().fold(0.0, f64::max);
    let mut boxes = Vec::new();
    for (at, column) in columns.iter().enumerate() {
        let mut top = (tallest - column_heights.get(at).copied().unwrap_or(0.0)) / 2.0;
        for name in column {
            let height = height_of(name);
            boxes.push(LayoutBox {
                name: name.clone(),
                left: at as f64 * (BOX_WIDTH + COLUMN_GAP),
                top,
                width: BOX_WIDTH,
                height,
            });
            top += height + BOX_GAP;
        }
    }
    (boxes, tallest)
}

#[allow(clippy::cast_precision_loss)]
fn place_grid(unrelated: &[String], per_row: usize, start: f64, height_of: &dyn Fn(&str) -> f64) -> Vec<LayoutBox> {
    let mut boxes = Vec::new();
    let mut top = start;
    for row in unrelated.chunks(per_row.max(1)) {
        for (at, name) in row.iter().enumerate() {
            boxes.push(LayoutBox {
                name: name.clone(),
                left: at as f64 * (BOX_WIDTH + COLUMN_GAP / 2.0),
                top,
                width: BOX_WIDTH,
                height: height_of(name),
            });
        }
        top += row.iter().map(|name| height_of(name)).fold(f64::NEG_INFINITY, f64::max) + BOX_GAP;
    }
    boxes
}

/// Feature: relation.layout — a box for every collection, and the size of the drawing.
#[must_use]
pub fn layout(graph: LayoutGraph<'_>, keys_only: bool) -> Layout {
    let mut names: Vec<String> = graph.collections.iter().map(|collection| collection.name.clone()).collect();
    names.sort_by(|left, right| utf16_cmp(left, right));
    let links = links_of(graph, &names);
    let is_related: HashSet<&String> = links
        .iter()
        .filter(|(_, tos)| !tos.is_empty())
        .flat_map(|(from, tos)| std::iter::once(from).chain(tos))
        .collect();
    let related: Vec<String> = names.iter().filter(|name| is_related.contains(name)).cloned().collect();
    let column = columns_of(&related, &links);
    let mut columns: Vec<Vec<String>> = vec![Vec::new(); column.values().copied().max().unwrap_or(0) + 1];
    for name in &related {
        if let Some(list) = columns.get_mut(column.get(name).copied().unwrap_or(0)) {
            list.push(name.clone());
        }
    }
    if !related.is_empty() {
        ordered(&mut columns, &neighbours_of(&names, &links));
    }
    // The last collection of a name counts, as a `Map` of the TypeScript keeps it.
    let by_name: HashMap<&str, &SampledCollection> =
        graph.collections.iter().map(|collection| (collection.name.as_str(), collection)).collect();
    let height_of =
        |name: &str| by_name.get(name).map_or(0.0, |collection| box_height(collection, graph.relations, keys_only));
    let (placed, tallest) = if related.is_empty() { (Vec::new(), 0.0) } else { place_columns(&columns, &height_of) };
    let unrelated: Vec<String> = names.iter().filter(|name| !is_related.contains(name)).cloned().collect();
    let start = if related.is_empty() { 0.0 } else { tallest + BOX_GAP * 2.0 };
    let per_row = 3.max(if related.is_empty() { 0 } else { columns.len() });
    let mut boxes = placed;
    boxes.extend(place_grid(&unrelated, per_row, start, &height_of));
    Layout {
        width: boxes.iter().map(|each| each.left + each.width).fold(0.0, f64::max),
        height: boxes.iter().map(|each| each.top + each.height).fold(0.0, f64::max),
        boxes,
    }
}

#[cfg(test)]
mod tests {
    mod relation_layout {
        use super::super::*;
        use crate::relation::types::{RelationKind, SampledField};

        /// A collection whose fields are named, one row each, with a sample of one document.
        fn with_fields(name: &str, paths: &[&str]) -> SampledCollection {
            let fields = paths
                .iter()
                .map(|path| SampledField {
                    path: (*path).to_owned(),
                    label: (*path).to_owned(),
                    depth: path.split('.').count() - 1,
                    types: vec![if *path == "_id" { "objectId" } else { "string" }.to_owned()],
                    share: 1.0,
                    several: false,
                    values: vec![],
                    dbrefs: vec![],
                })
                .collect();
            SampledCollection {
                name: name.to_owned(),
                view_on: None,
                view: false,
                documents: None,
                sampled: 1,
                fields,
                unique: vec![],
                unreadable: None,
            }
        }

        /// A reference from `collection.field` to `collection._id` (or the field given).
        fn relation(from: &str, to: &str) -> Relation {
            let (from_collection, field) = from.split_once('.').unwrap_or((from, ""));
            let (to_collection, to_field) = to.split_once('.').unwrap_or((to, "_id"));
            Relation {
                from: from_collection.to_owned(),
                field: field.to_owned(),
                field_label: field.to_owned(),
                to: to_collection.to_owned(),
                to_field: to_field.to_owned(),
                several: false,
                kind: RelationKind::Reference,
                found: 20,
                looked_up: 20,
            }
        }

        fn shop() -> (Vec<SampledCollection>, Vec<Relation>) {
            (
                vec![
                    with_fields("audit", &["_id"]),
                    with_fields("customers", &["_id", "name", "email"]),
                    with_fields("logs", &["_id"]),
                    with_fields("orders", &["_id", "customerId", "productId", "total"]),
                    with_fields("products", &["_id", "name"]),
                ],
                vec![relation("orders.customerId", "customers._id"), relation("orders.productId", "products._id")],
            )
        }

        fn box_of(boxes: &[LayoutBox], name: &str) -> Vec<f64> {
            boxes.iter().find(|each| each.name == name).map_or(vec![], |each| vec![each.left, each.top, each.height])
        }

        fn overlap(left: &LayoutBox, right: &LayoutBox) -> bool {
            left.left < right.left + right.width
                && right.left < left.left + left.width
                && left.top < right.top + right.height
                && right.top < left.top + left.height
        }

        fn wide(name: &str, count: usize) -> SampledCollection {
            let named: Vec<String> = (0..count - 2).map(|at| format!("f{at}")).collect();
            let mut paths = vec!["_id"];
            paths.extend(named.iter().map(String::as_str));
            paths.push("ref");
            with_fields(name, &paths)
        }

        #[test]
        fn gives_the_boxes_and_the_size_of_the_worked_example() {
            let (collections, relations) = shop();
            let drawn = layout(LayoutGraph { collections: &collections, relations: &relations }, false);
            assert_eq!(box_of(&drawn.boxes, "customers"), [0.0, 0.0, 95.0]);
            assert_eq!(box_of(&drawn.boxes, "products"), [0.0, 131.0, 76.0]);
            assert_eq!(box_of(&drawn.boxes, "orders"), [370.0, 46.5, 114.0]);
            assert_eq!(box_of(&drawn.boxes, "audit"), [0.0, 279.0, 57.0]);
            assert_eq!(box_of(&drawn.boxes, "logs"), [305.0, 279.0, 57.0]);
            assert_eq!([drawn.width, drawn.height], [610.0, 336.0]);
            assert!(drawn.boxes.iter().all(|each| each.width == 240.0));
        }

        #[test]
        fn puts_reviews_which_refers_to_orders_in_column_2_at_the_left_740() {
            let (mut collections, mut relations) = shop();
            collections.push(with_fields("reviews", &["orderId"]));
            relations.push(relation("reviews.orderId", "orders._id"));
            let drawn = layout(LayoutGraph { collections: &collections, relations: &relations }, false);
            assert_eq!(drawn.boxes.iter().find(|each| each.name == "reviews").map(|each| each.left), Some(740.0));
        }

        #[test]
        fn places_two_collections_that_refer_to_each_other_in_two_columns_and_ends() {
            let collections = [with_fields("a", &["_id", "bId"]), with_fields("b", &["_id", "aId"])];
            let relations = [relation("a.bId", "b._id"), relation("b.aId", "a._id")];
            let drawn = layout(LayoutGraph { collections: &collections, relations: &relations }, false);
            let lefts: Vec<f64> = drawn.boxes.iter().map(|each| each.left).collect();
            assert_eq!(lefts.len(), 2);
            assert_ne!(lefts.first(), lefts.get(1));
        }

        #[test]
        fn puts_a_collection_that_refers_only_to_itself_in_the_grid_of_the_unrelated_ones() {
            let collections = [with_fields("categories", &["_id", "parentId"]), with_fields("logs", &["_id"])];
            let relations = [relation("categories.parentId", "categories._id")];
            let drawn = layout(LayoutGraph { collections: &collections, relations: &relations }, false);
            let placed: Vec<(&str, f64, f64)> =
                drawn.boxes.iter().map(|each| (each.name.as_str(), each.left, each.top)).collect();
            assert_eq!(placed, [("categories", 0.0, 0.0), ("logs", 305.0, 0.0)]);
        }

        #[test]
        fn places_seven_unrelated_collections_in_rows_of_3_3_and_1_the_first_at_the_top_0() {
            let collections: Vec<SampledCollection> =
                ["a", "b", "c", "d", "e", "f", "g"].iter().map(|name| with_fields(name, &["_id"])).collect();
            let drawn = layout(LayoutGraph { collections: &collections, relations: &[] }, false);
            let tops: Vec<f64> = drawn.boxes.iter().map(|each| each.top).collect();
            let lefts: Vec<f64> = drawn.boxes.iter().map(|each| each.left).collect();
            assert_eq!(tops, [0.0, 0.0, 0.0, 93.0, 93.0, 93.0, 186.0]);
            assert_eq!(lefts, [0.0, 305.0, 610.0, 0.0, 305.0, 610.0, 0.0]);
        }

        #[test]
        fn gives_a_box_of_14_rows_with_2_keys_the_height_76_with_keys_only() {
            let collections = [wide("orders", 20), with_fields("customers", &["_id"])];
            let relations = [relation("orders.ref", "customers._id")];
            let graph = LayoutGraph { collections: &collections, relations: &relations };
            let height = |keys_only: bool| {
                layout(graph, keys_only).boxes.iter().find(|each| each.name == "orders").map(|each| each.height)
            };
            assert_eq!(height(false), Some(30.0 + 15.0 * 19.0 + 8.0));
            assert_eq!(height(true), Some(76.0));
        }

        #[test]
        fn gives_the_same_boxes_twice_every_collection_one_box_and_no_two_boxes_overlapping() {
            let (collections, relations) = shop();
            let graph = LayoutGraph { collections: &collections, relations: &relations };
            let first = layout(graph, false);
            assert_eq!(layout(graph, false), first);
            let mut names: Vec<&str> = first.boxes.iter().map(|each| each.name.as_str()).collect();
            names.sort_unstable();
            assert_eq!(names, ["audit", "customers", "logs", "orders", "products"]);
            for (at, one) in first.boxes.iter().enumerate() {
                for other in first.boxes.iter().skip(at + 1) {
                    assert!(!overlap(one, other), "{} {}", one.name, other.name);
                }
            }
        }
    }
}
