//! Ported from `src/features/relation/model/geometry.ts`
//! Where the arrows of the diagram go: from the row of the field that refers to the row of the field it reaches (to
//! the head of the box when that row is not shown), as a curve that leaves the side facing the other box; a
//! collection that refers to itself has a loop on its right. The page and the SVG file draw the same curves.

use super::rows::{HEAD_HEIGHT, ROW_HEIGHT, shown_fields};
use crate::relation::types::{LayoutBox, Relation, SampledCollection};
use datardo_shared::json::serialize_js_number;
use datardo_shared::text_units::js_number_text;
use serde::{Deserialize, Serialize};

/// How far a loop goes to the right of its box.
const LOOP_WIDTH: f64 = 60.0;
/// The least horizontal reach of the handles of a curve.
const LEAST_REACH: f64 = 40.0;

/// What the boxes show: the relations, and whether only the keys are shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown<'a> {
    /// The relations.
    pub relations: &'a [Relation],
    /// Whether only the keys are shown.
    pub keys_only: bool,
}

/// The boxes placed and their collections.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placed<'a> {
    /// The boxes.
    pub boxes: &'a [LayoutBox],
    /// The collections.
    pub collections: &'a [SampledCollection],
}

/// The middle height of the row of `path` in its box, or of the head when that row is not shown.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn row_middle(placed: &LayoutBox, collection: &SampledCollection, shown: Shown<'_>, path: &str) -> f64 {
    let rows = shown_fields(collection, shown.relations, shown.keys_only).rows;
    match rows.iter().position(|field| field.path == path) {
        None => placed.top + HEAD_HEIGHT / 2.0,
        Some(at) => placed.top + HEAD_HEIGHT + at as f64 * ROW_HEIGHT + ROW_HEIGHT / 2.0 + 2.0,
    }
}

/// One end of an arrow: its box and the height it leaves or reaches.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ArrowEnd<'a> {
    /// The box.
    pub placed: &'a LayoutBox,
    /// The height.
    pub y: f64,
}

/// An arrow as a cubic curve of SVG (`d`), with the horizontal places where it starts and ends.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Curve {
    /// The path of SVG.
    pub d: String,
    /// Where it starts.
    #[serde(serialize_with = "serialize_js_number")]
    pub start_x: f64,
    /// Where it ends.
    #[serde(serialize_with = "serialize_js_number")]
    pub end_x: f64,
}

/// `Math.round`: the nearest whole number, a half rounded up.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

fn number(value: f64) -> String {
    js_number_text(js_round(value * 100.0) / 100.0)
}

/// The curve of an arrow from one box to another, or a loop on the right of a box that refers to itself.
#[must_use]
pub fn curve(from: ArrowEnd<'_>, to: ArrowEnd<'_>) -> Curve {
    if from.placed.name == to.placed.name {
        let x = from.placed.left + from.placed.width;
        let reach = x + LOOP_WIDTH;
        return Curve {
            d: format!(
                "M {} {} C {} {}, {} {}, {} {}",
                number(x),
                number(from.y),
                number(reach),
                number(from.y),
                number(reach),
                number(to.y),
                number(x),
                number(to.y)
            ),
            start_x: x,
            end_x: x,
        };
    }
    let rightwards = from.placed.left + from.placed.width / 2.0 < to.placed.left + to.placed.width / 2.0;
    let start_x = if rightwards { from.placed.left + from.placed.width } else { from.placed.left };
    let end_x = if rightwards { to.placed.left } else { to.placed.left + to.placed.width };
    let reach = LEAST_REACH.max((end_x - start_x).abs() / 2.0);
    let first = if rightwards { start_x + reach } else { start_x - reach };
    let second = if rightwards { end_x - reach } else { end_x + reach };
    Curve {
        d: format!(
            "M {} {} C {} {}, {} {}, {} {}",
            number(start_x),
            number(from.y),
            number(first),
            number(from.y),
            number(second),
            number(to.y),
            number(end_x),
            number(to.y)
        ),
        start_x,
        end_x,
    }
}

/// The arrow of a relation between two placed boxes, or `None` when one of them is not drawn.
#[must_use]
pub fn relation_curve(relation: &Relation, placed: Placed<'_>, shown: Shown<'_>) -> Option<Curve> {
    let from_box = placed.boxes.iter().find(|each| each.name == relation.from)?;
    let to_box = placed.boxes.iter().find(|each| each.name == relation.to)?;
    let from_collection = placed.collections.iter().find(|collection| collection.name == relation.from)?;
    let to_collection = placed.collections.iter().find(|collection| collection.name == relation.to)?;
    Some(curve(
        ArrowEnd { placed: from_box, y: row_middle(from_box, from_collection, shown, &relation.field) },
        ArrowEnd { placed: to_box, y: row_middle(to_box, to_collection, shown, &relation.to_field) },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(name: &str, left: f64, top: f64) -> LayoutBox {
        LayoutBox { name: name.into(), left, top, width: 240.0, height: 95.0 }
    }

    #[test]
    fn draws_a_curve_from_the_side_facing_the_other_box_and_a_loop_on_the_right() {
        let orders = placed("orders", 370.0, 46.5);
        let customers = placed("customers", 0.0, 0.0);
        let arrow = curve(ArrowEnd { placed: &orders, y: 97.5 }, ArrowEnd { placed: &customers, y: 15.0 });
        assert_eq!(arrow.d, "M 370 97.5 C 305 97.5, 305 15, 240 15");
        assert_eq!((arrow.start_x, arrow.end_x), (370.0, 240.0));
        let alone = curve(ArrowEnd { placed: &customers, y: 15.0 }, ArrowEnd { placed: &customers, y: 34.5 });
        assert_eq!(alone.d, "M 240 15 C 300 15, 300 34.5, 240 34.5");
    }
}
