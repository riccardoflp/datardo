//! Ported from `src/features/relation/svg/picture.ts`
//! The diagram as an SVG file that needs nothing else: no script, no style sheet, no font file; UTF-8 with the XML
//! declaration; always the light colors on a white background; every box where it is on the page, with a margin of 20;
//! the zoom and the selection do not count. Ported from Mongoster's `toSvg`.

use crate::javascript::math_round;
use crate::relation::detect::relation_text;
use crate::relation::model::geometry::{Placed, Shown, relation_curve};
use crate::relation::model::rows::{
    HEAD_HEIGHT, ROW_HEIGHT, first_type, is_empty_box, row_label, row_mark, shown_fields,
};
use crate::relation::text;
use crate::relation::types::{LayoutBox, ReferenceGraph, RelationKind, SampledCollection};
use datardo_shared::text_units::js_number_text;

/// The margin around the drawing.
pub const MARGIN: f64 = 20.0;
/// Room on the right for the loop of a collection that refers to itself.
const LOOP_ROOM: f64 = 60.0;

/// The colors of the file, always the light ones.
mod colors {
    pub const BACKGROUND: &str = "#ffffff";
    pub const ARROW: &str = "#5a6b7d";
    pub const BORDER: &str = "#9aa7b4";
    pub const HEAD: &str = "#e6eef7";
    pub const VIEW_HEAD: &str = "#efe7f7";
    pub const NAME: &str = "#1f2d3d";
    pub const MUTED: &str = "#6b7785";
    pub const KEY: &str = "#0b5cad";
}

fn escaped(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A number with at most two decimals, as `String(Math.round(value * 100) / 100)` writes it.
fn number(value: f64) -> String {
    js_number_text(math_round(value * 100.0) / 100.0)
}

/// What the file is drawn of: the references, and whether only the keys are shown.
struct Drawn<'a> {
    graph: &'a ReferenceGraph,
    keys_only: bool,
}

#[allow(clippy::cast_precision_loss)]
fn row_lines(placed: &LayoutBox, collection: &SampledCollection, drawn: &Drawn<'_>) -> Vec<String> {
    let shown = shown_fields(collection, &drawn.graph.relations, drawn.keys_only);
    let line_y = |at: usize| number(placed.top + HEAD_HEIGHT + at as f64 * ROW_HEIGHT + ROW_HEIGHT / 2.0 + 6.0);
    let mut lines: Vec<String> = Vec::new();
    for (at, field) in shown.rows.iter().enumerate() {
        let mark = row_mark(collection, &drawn.graph.relations, field);
        let label = row_label(field, &shown.rows);
        let parts: Vec<&str> = [mark.map(|mark| mark.as_str()), first_type(field)].into_iter().flatten().collect();
        let right = parts.join(" · ");
        let fill = if mark.is_none() { colors::NAME } else { colors::KEY };
        lines.push(format!(
            "<text x=\"{}\" y=\"{}\" fill=\"{fill}\" font-family=\"Consolas, Menlo, monospace\" font-size=\"11.5\">{}</text>",
            number(placed.left + 10.0 + label.indent as f64 * 10.0),
            line_y(at),
            escaped(&label.text)
        ));
        lines.push(format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"{}\" font-size=\"11\">{}</text>",
            number(placed.left + placed.width - 10.0),
            line_y(at),
            colors::MUTED,
            escaped(&right)
        ));
    }
    let last = if shown.more > 0 {
        Some(text::diagram::more_fields(shown.more as f64))
    } else if is_empty_box(collection) {
        Some(text::diagram::EMPTY_BOX.to_owned())
    } else {
        None
    };
    if let Some(last) = last {
        lines.push(format!(
            "<text x=\"{}\" y=\"{}\" fill=\"{}\" font-size=\"11\">{}</text>",
            number(placed.left + 10.0),
            line_y(shown.rows.len()),
            colors::MUTED,
            escaped(&last)
        ));
    }
    lines
}

#[allow(clippy::cast_precision_loss)]
fn box_lines(placed: &LayoutBox, collection: &SampledCollection, drawn: &Drawn<'_>) -> Vec<String> {
    let name = format!("{}{}", collection.name, if collection.view { text::svg::VIEW_SUFFIX } else { "" });
    let mut lines = vec![
        format!(
            "<g><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"4\" fill=\"{}\" stroke=\"{}\"/>",
            number(placed.left),
            number(placed.top),
            number(placed.width),
            number(placed.height),
            colors::BACKGROUND,
            colors::BORDER
        ),
        format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"4\" fill=\"{}\"/>",
            number(placed.left),
            number(placed.top),
            number(placed.width),
            js_number_text(HEAD_HEIGHT),
            if collection.view { colors::VIEW_HEAD } else { colors::HEAD }
        ),
        format!(
            "<text x=\"{}\" y=\"{}\" font-weight=\"600\" fill=\"{}\">{}</text>",
            number(placed.left + 10.0),
            number(placed.top + 19.0),
            colors::NAME,
            escaped(&name)
        ),
    ];
    if let Some(documents) = collection.documents {
        lines.push(format!(
            "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"{}\" font-size=\"11\">{}</text>",
            number(placed.left + placed.width - 10.0),
            number(placed.top + 19.0),
            colors::MUTED,
            escaped(&text::diagram::documents(documents as f64))
        ));
    }
    lines.extend(row_lines(placed, collection, drawn));
    lines.push("</g>".to_owned());
    lines
}

fn arrow_lines(boxes: &[LayoutBox], drawn: &Drawn<'_>) -> Vec<String> {
    let placed = Placed { boxes, collections: &drawn.graph.collections };
    let shown = Shown { relations: &drawn.graph.relations, keys_only: drawn.keys_only };
    drawn
        .graph
        .relations
        .iter()
        .filter_map(|relation| {
            let curve = relation_curve(relation, placed, shown)?;
            let dashes = if relation.kind == RelationKind::View { " stroke-dasharray=\"5 4\"" } else { "" };
            Some(format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.4\"{dashes} marker-end=\"url(#arrow)\"><title>{}</title></path>",
                curve.d,
                colors::ARROW,
                escaped(&relation_text(relation))
            ))
        })
        .collect()
}

/// The SVG text of the diagram with its boxes where they are, ending with a new line.
#[must_use]
pub fn diagram_svg(graph: &ReferenceGraph, boxes: &[LayoutBox], keys_only: bool) -> String {
    let drawn = Drawn { graph, keys_only };
    let left = boxes.iter().map(|each| each.left).fold(0.0, f64::min) - MARGIN;
    let top = boxes.iter().map(|each| each.top).fold(0.0, f64::min) - MARGIN;
    let right = boxes.iter().map(|each| each.left + each.width).fold(0.0, f64::max);
    let bottom = boxes.iter().map(|each| each.top + each.height).fold(0.0, f64::max);
    let width = js_number_text((right - left + MARGIN + LOOP_ROOM).ceil());
    let height = js_number_text((bottom - top + MARGIN).ceil());
    let area = format!("{} {} {width} {height}", number(left), number(top));
    let mut lines = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_owned(),
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"{area}\" font-family=\"Segoe UI, Helvetica, Arial, sans-serif\" font-size=\"12\">"
        ),
        format!(
            "<defs><marker id=\"arrow\" viewBox=\"0 0 10 10\" refX=\"10\" refY=\"5\" markerWidth=\"8\" markerHeight=\"8\" orient=\"auto-start-reverse\"><path d=\"M 0 0 L 10 5 L 0 10 z\" fill=\"{}\"/></marker></defs>",
            colors::ARROW
        ),
        format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{width}\" height=\"{height}\" fill=\"{}\"/>",
            number(left),
            number(top),
            colors::BACKGROUND
        ),
    ];
    lines.extend(arrow_lines(boxes, &drawn));
    for placed in boxes {
        if let Some(collection) = graph.collections.iter().find(|each| each.name == placed.name) {
            lines.extend(box_lines(placed, collection, &drawn));
        }
    }
    lines.push("</svg>".to_owned());
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod relation_export_svg {
        use super::super::*;
        use crate::relation::layout::{LayoutGraph, layout};
        use crate::relation::testing::{diagram_fixture, shop_graph, view, view_relation, with_fields};

        fn boxes_of(graph: &ReferenceGraph, keys_only: bool) -> Vec<LayoutBox> {
            layout(LayoutGraph { collections: &graph.collections, relations: &graph.relations }, keys_only).boxes
        }

        #[test]
        fn is_a_file_that_needs_nothing_else_with_every_box_where_it_is_on_the_page() {
            let graph = shop_graph();
            let moved: Vec<LayoutBox> = boxes_of(&graph, false)
                .into_iter()
                .map(|each| if each.name == "orders" { LayoutBox { left: each.left + 200.0, ..each } } else { each })
                .collect();
            let svg = diagram_svg(&graph, &moved, false);
            assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg "));
            assert!(svg.ends_with("</svg>\n"));
            for forbidden in ["<script", "<style", "@font-face", "href=\"http"] {
                assert!(!svg.contains(forbidden), "{forbidden}");
            }
            let orders = moved.iter().find(|each| each.name == "orders").unwrap();
            assert!(svg.contains(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"240\"",
                js_number_text(orders.left),
                js_number_text(orders.top)
            )));
        }

        #[test]
        fn has_a_white_background_and_dark_text_whatever_the_theme() {
            let graph = shop_graph();
            let svg = diagram_svg(&graph, &boxes_of(&graph, false), false);
            assert!(svg.lines().any(|line| line.starts_with("<rect ") && line.ends_with("fill=\"#ffffff\"/>")));
            assert!(svg.contains("fill=\"#1f2d3d\""));
        }

        #[test]
        fn draws_the_names_the_counts_the_marks_the_more_fields_and_the_views_as_on_the_page() {
            let paths: Vec<String> =
                std::iter::once("_id".to_owned()).chain((0..16).map(|at| format!("f{at}"))).collect();
            let graph = ReferenceGraph {
                collections: vec![
                    SampledCollection { documents: Some(1204), ..with_fields("orders", &paths, &[]) },
                    view("recent", "orders"),
                ],
                relations: vec![view_relation("recent", "orders")],
                ..shop_graph()
            };
            let svg = diagram_svg(&graph, &boxes_of(&graph, false), false);
            for shown in [
                ">1,204 docs<",
                ">recent (view)<",
                ">+3 more fields<",
                ">PK · objectId<",
                "stroke-dasharray=\"5 4\"",
                "<title>recent is a view of orders</title>",
            ] {
                assert!(svg.contains(shown), "{shown}");
            }
        }

        #[test]
        fn applies_keys_only() {
            let graph = shop_graph();
            let svg = diagram_svg(&graph, &boxes_of(&graph, true), true);
            assert!(!svg.contains(">name<"));
            assert!(svg.contains(">email<"));
        }

        #[test]
        fn writes_the_same_file_as_the_typescript_byte_for_byte() {
            let cases = diagram_fixture()["svgs"].as_array().unwrap();
            assert!(!cases.is_empty());
            for case in cases {
                let name = case["name"].as_str().unwrap();
                let graph: ReferenceGraph = serde_json::from_value(case["graph"].clone()).unwrap();
                let boxes: Vec<LayoutBox> = serde_json::from_value(case["boxes"].clone()).unwrap();
                let keys_only = case["keysOnly"].as_bool().unwrap();
                assert_eq!(diagram_svg(&graph, &boxes, keys_only), case["svg"].as_str().unwrap(), "{name}");
            }
        }
    }
}
