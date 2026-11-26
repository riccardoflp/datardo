//! Ported from `src/features/relation/model/drawing.ts`
//! The drawing of the Relationship diagram: each box where the layout puts it or where the user moved it, its rows with
//! their marks, types and tooltips, and the arrows with their curves, what stands out and what fades with the
//! selection.

use super::geometry::{Placed, Shown, relation_curve};
use super::rows::{first_type, is_empty_box, row_label, row_mark, shown_fields};
use crate::javascript::math_round;
use crate::relation::detect::relation_text;
use crate::relation::layout::{LayoutGraph, layout};
use crate::relation::text;
use crate::relation::types::{LayoutBox, ReferenceGraph, Relation, RelationKind, SampledCollection, SampledField};
use datardo_shared::json::serialize_js_number;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A box the user dragged, at its new place.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MovedBox {
    /// The collection.
    pub name: String,
    /// Its new left edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub left: f64,
    /// Its new top edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub top: f64,
}

/// What is selected: a box, or a relation of the list by its place in it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DiagramSelection {
    /// A box.
    Box {
        /// The collection.
        name: String,
    },
    /// A relation of the list.
    Relation {
        /// Its place in the list, from 0.
        at: usize,
    },
}

/// A row of a box.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RowView {
    /// The text.
    pub text: String,
    /// The indent, in levels.
    pub indent: usize,
    /// The mark and the first type: `FK · objectId`.
    pub right: String,
    /// The tooltip.
    pub tooltip: String,
    /// Whether the row has a mark.
    pub key: bool,
}

/// A box as drawn.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct BoxView {
    /// Where it is.
    #[serde(flatten)]
    pub placed: LayoutBox,
    /// The name of the collection.
    pub head: String,
    /// `1,204 docs`, `view`, or nothing when the count is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// Whether it is a view.
    pub view: bool,
    /// Its rows.
    pub rows: Vec<RowView>,
    /// `+3 more fields`, or `empty, or not readable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it fades with the selection.
    pub faded: bool,
}

/// An arrow as drawn.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ArrowView {
    /// The path of SVG.
    pub d: String,
    /// `N` beside an arrow whose field holds several references.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// Whether it is dashed: the arrow of a view.
    pub dashed: bool,
    /// The tooltip.
    pub tooltip: String,
    /// Whether it stands out with the selection.
    pub selected: bool,
    /// Whether it fades with the selection.
    pub faded: bool,
}

/// The drawing: its size, its boxes and its arrows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DrawingView {
    /// Its width.
    #[serde(serialize_with = "serialize_js_number")]
    pub width: f64,
    /// Its height.
    #[serde(serialize_with = "serialize_js_number")]
    pub height: f64,
    /// The boxes.
    pub boxes: Vec<BoxView>,
    /// The arrows.
    pub arrows: Vec<ArrowView>,
}

/// The boxes where they are: the layout's, with the moved ones where they were dragged.
#[must_use]
pub fn placed_boxes(graph: &ReferenceGraph, keys_only: bool, moved: &[MovedBox]) -> Vec<LayoutBox> {
    let placed = layout(LayoutGraph { collections: &graph.collections, relations: &graph.relations }, keys_only);
    placed
        .boxes
        .into_iter()
        .map(|placed| match moved.iter().find(|each| each.name == placed.name) {
            None => placed,
            Some(to) => LayoutBox { left: to.left, top: to.top, ..placed },
        })
        .collect()
}

fn row_tooltip(field: &SampledField) -> String {
    let types = field.types.join(" | ");
    let percent = math_round(field.share * 100.0);
    if percent >= 100.0 {
        format!("{}: {types}", field.label)
    } else {
        format!("{}: {types} · {}", field.label, text::diagram::share(percent))
    }
}

fn rows_of(collection: &SampledCollection, relations: &[Relation], keys_only: bool) -> Vec<RowView> {
    let rows = shown_fields(collection, relations, keys_only).rows;
    rows.iter()
        .map(|field| {
            let mark = row_mark(collection, relations, field);
            let label = row_label(field, &rows);
            let parts: Vec<&str> = [mark.map(|mark| mark.as_str()), first_type(field)].into_iter().flatten().collect();
            RowView {
                text: label.text,
                indent: label.indent,
                right: parts.join(" · "),
                tooltip: row_tooltip(field),
                key: mark.is_some(),
            }
        })
        .collect()
}

/// The names of the boxes and the places of the relations that stand out with the selection.
struct StandingOut {
    boxes: HashSet<String>,
    relations: HashSet<usize>,
}

/// What stands out with the selection; `None` without one, when everything does.
fn standing_out(relations: &[Relation], selection: Option<&DiagramSelection>) -> Option<StandingOut> {
    let selection = selection?;
    let chosen: Vec<usize> = relations
        .iter()
        .enumerate()
        .filter(|(at, relation)| match selection {
            DiagramSelection::Relation { at: chosen } => at == chosen,
            DiagramSelection::Box { name } => relation.from == *name || relation.to == *name,
        })
        .map(|(at, _)| at)
        .collect();
    let mut boxes: HashSet<String> = chosen
        .iter()
        .filter_map(|at| relations.get(*at))
        .flat_map(|relation| [relation.from.clone(), relation.to.clone()])
        .collect();
    if let DiagramSelection::Box { name } = selection {
        boxes.insert(name.clone());
    }
    Some(StandingOut { boxes, relations: chosen.into_iter().collect() })
}

/// What a drawing is made of: the references, whether only the keys are shown, and the selection.
struct Drawn<'a> {
    graph: &'a ReferenceGraph,
    keys_only: bool,
    selection: Option<&'a DiagramSelection>,
}

#[allow(clippy::cast_precision_loss)]
fn box_view(
    placed: LayoutBox,
    collection: &SampledCollection,
    drawn: &Drawn<'_>,
    out: Option<&StandingOut>,
) -> BoxView {
    let more = shown_fields(collection, &drawn.graph.relations, drawn.keys_only).more;
    let badge = if collection.view {
        Some(text::diagram::VIEW.to_owned())
    } else {
        collection.documents.map(|documents| text::diagram::documents(documents as f64))
    };
    let last = if more > 0 {
        Some(text::diagram::more_fields(more as f64))
    } else if is_empty_box(collection) {
        Some(text::diagram::EMPTY_BOX.to_owned())
    } else {
        None
    };
    let selected = matches!(drawn.selection, Some(DiagramSelection::Box { name }) if *name == placed.name);
    let faded = out.is_some_and(|out| !out.boxes.contains(&placed.name));
    BoxView {
        head: collection.name.clone(),
        badge,
        view: collection.view,
        rows: rows_of(collection, &drawn.graph.relations, drawn.keys_only),
        last,
        selected,
        faded,
        placed,
    }
}

/// How a drawing is made: whether only the keys are shown, the boxes the user moved, and the selection.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawingOptions<'a> {
    /// Whether only the keys are shown.
    pub keys_only: bool,
    /// The boxes the user moved.
    pub moved: &'a [MovedBox],
    /// The selection.
    pub selection: Option<&'a DiagramSelection>,
}

/// The drawing of the references with the boxes where they are, and the selection.
#[must_use]
pub fn drawing(graph: &ReferenceGraph, options: DrawingOptions<'_>) -> DrawingView {
    let drawn = Drawn { graph, keys_only: options.keys_only, selection: options.selection };
    let boxes = placed_boxes(graph, options.keys_only, options.moved);
    let out = standing_out(&graph.relations, options.selection);
    let placed = Placed { boxes: &boxes, collections: &graph.collections };
    let shown = Shown { relations: &graph.relations, keys_only: options.keys_only };
    let arrows: Vec<ArrowView> = graph
        .relations
        .iter()
        .enumerate()
        .filter_map(|(at, relation)| {
            let curve = relation_curve(relation, placed, shown)?;
            Some(ArrowView {
                d: curve.d,
                mark: relation.several.then(|| text::diagram::SEVERAL_MARK.to_owned()),
                dashed: relation.kind == RelationKind::View,
                tooltip: relation_text(relation),
                selected: out.as_ref().is_some_and(|out| out.relations.contains(&at)),
                faded: out.as_ref().is_some_and(|out| !out.relations.contains(&at)),
            })
        })
        .collect();
    let width = boxes.iter().map(|each| each.left + each.width).fold(0.0, f64::max);
    let height = boxes.iter().map(|each| each.top + each.height).fold(0.0, f64::max);
    let views = boxes
        .iter()
        .filter_map(|each| {
            let collection = graph.collections.iter().find(|collection| collection.name == each.name)?;
            Some(box_view(each.clone(), collection, &drawn, out.as_ref()))
        })
        .collect();
    DrawingView { width, height, boxes: views, arrows }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_diagram {
        use super::super::*;
        use crate::relation::testing::diagram_fixture;
        use datardo_shared::json::to_json;

        #[test]
        fn draws_every_case_as_the_typescript_does() {
            let cases = diagram_fixture()["drawings"].as_array().unwrap();
            assert!(!cases.is_empty());
            for case in cases {
                let name = case["name"].as_str().unwrap();
                let graph: ReferenceGraph = serde_json::from_value(case["graph"].clone()).unwrap();
                let moved: Vec<MovedBox> = serde_json::from_value(case["moved"].clone()).unwrap();
                let selection: Option<DiagramSelection> =
                    case.get("selection").map(|selection| serde_json::from_value(selection.clone()).unwrap());
                let options = DrawingOptions {
                    keys_only: case["keysOnly"].as_bool().unwrap(),
                    moved: &moved,
                    selection: selection.as_ref(),
                };
                assert_eq!(to_json(&drawing(&graph, options)), case["drawing"], "{name}");
            }
        }
    }
}
