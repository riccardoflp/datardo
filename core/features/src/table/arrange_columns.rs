//! Ported from `src/features/table/arrange-columns.ts`
//! Feature: table.arrange-columns
//!
//! Changes the layout of the columns of a collection and remembers it: hide, show, move, pin, resize, reset.

use super::layout::{ColumnMove, NARROWEST_COLUMN, moved_layout};
use super::text;
use super::types::{
    ColumnLayout, ColumnNode, SavedColumns, collection_label, collection_of, natural_layout, save_columns_step,
    start_args, table_plan, text_of,
};
use crate::js_like::js_round;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::JsNumber;

/// A change of the layout.
#[derive(Clone, PartialEq, Debug)]
pub enum LayoutChange {
    /// Hides a column.
    Hide {
        /// The column.
        key: String,
    },
    /// Shows a column.
    Show {
        /// The column.
        key: String,
    },
    /// Shows every column.
    ShowAll,
    /// Pins the top-level column of a column.
    Pin {
        /// The column.
        key: String,
    },
    /// Unpins the top-level column of a column.
    Unpin {
        /// The column.
        key: String,
    },
    /// Moves a column before or after another.
    Move(ColumnMove),
    /// Moves a column one place to the left among its siblings.
    MoveLeft {
        /// The column.
        key: String,
    },
    /// Moves a column one place to the right among its siblings.
    MoveRight {
        /// The column.
        key: String,
    },
    /// Sets the width of a column, in px.
    Resize {
        /// The column.
        key: String,
        /// The width.
        width: f64,
    },
    /// Gives a column its automatic width.
    ResetWidth {
        /// The column.
        key: String,
    },
    /// The natural layout.
    Reset,
    /// A kind the table does not know: nothing changes.
    Other,
}

/// The new layout, [`Arrangement::Level`] for a move between columns of different levels, or
/// [`Arrangement::Unchanged`] when nothing changes.
#[derive(Clone, PartialEq, Debug)]
pub enum Arrangement {
    /// The new layout.
    Layout(ColumnLayout),
    /// A move between columns of different levels.
    Level,
    /// Nothing changes.
    Unchanged,
}

/// The top-level column a column belongs to: `address` for `address.city`.
#[must_use]
pub fn top_of(key: &str) -> &str {
    key.split('.').next().unwrap_or(key)
}

fn without(list: Option<&Vec<String>>, key: &str) -> Vec<String> {
    list.into_iter().flatten().filter(|each| *each != key).cloned().collect()
}

fn with_last(list: Option<&Vec<String>>, key: &str) -> Vec<String> {
    let mut kept = without(list, key);
    kept.push(key.to_owned());
    kept
}

fn sibling_keys(columns: &[ColumnNode], key: &str) -> Option<Vec<String>> {
    if columns.iter().any(|node| node.key == key) {
        return Some(columns.iter().map(|node| node.key.clone()).collect());
    }
    columns.iter().find_map(|node| node.children.as_deref().and_then(|children| sibling_keys(children, key)))
}

fn stepped(columns: &[ColumnNode], layout: &ColumnLayout, key: &str, after: bool) -> Arrangement {
    let siblings = sibling_keys(columns, key).unwrap_or_default();
    let target = siblings.iter().position(|each| each == key).and_then(|at| {
        let at = if after { Some(at + 1) } else { at.checked_sub(1) };
        at.and_then(|at| siblings.get(at))
    });
    let Some(target) = target else {
        return Arrangement::Unchanged;
    };
    let change = ColumnMove { source: key.to_owned(), target: target.clone(), after };
    moved_layout(columns, layout, &change).map_or(Arrangement::Unchanged, Arrangement::Layout)
}

fn with_width(layout: &ColumnLayout, key: &str, width: Option<f64>) -> ColumnLayout {
    let mut widths = layout.widths.clone().unwrap_or_default();
    widths.remove(key);
    if let Some(width) = width {
        let rounded = js_round(width);
        let width = if rounded.is_nan() { f64::NAN } else { NARROWEST_COLUMN.max(rounded) };
        widths.insert(key, JsNumber(width));
    }
    ColumnLayout { widths: Some(widths), ..layout.clone() }
}

/// The layout after a change, `columns` being the columns drawn in their order: a child column pins its top-level
/// column; a move between columns of different levels is [`Arrangement::Level`]; a move past the end changes nothing.
#[must_use]
pub fn arranged_layout(layout: &ColumnLayout, change: &LayoutChange, columns: &[ColumnNode]) -> Arrangement {
    let changed = |layout: ColumnLayout| Arrangement::Layout(layout);
    match change {
        LayoutChange::Hide { key } => {
            changed(ColumnLayout { hidden: Some(with_last(layout.hidden.as_ref(), key)), ..layout.clone() })
        }
        LayoutChange::Show { key } => {
            changed(ColumnLayout { hidden: Some(without(layout.hidden.as_ref(), key)), ..layout.clone() })
        }
        LayoutChange::ShowAll => changed(ColumnLayout { hidden: Some(Vec::new()), ..layout.clone() }),
        LayoutChange::Pin { key } => {
            changed(ColumnLayout { pinned: Some(with_last(layout.pinned.as_ref(), top_of(key))), ..layout.clone() })
        }
        LayoutChange::Unpin { key } => {
            changed(ColumnLayout { pinned: Some(without(layout.pinned.as_ref(), top_of(key))), ..layout.clone() })
        }
        LayoutChange::Move(change) => moved_layout(columns, layout, change).map_or(Arrangement::Level, changed),
        LayoutChange::MoveLeft { key } => stepped(columns, layout, key, false),
        LayoutChange::MoveRight { key } => stepped(columns, layout, key, true),
        LayoutChange::Resize { key, width } => changed(with_width(layout, key, Some(*width))),
        LayoutChange::ResetWidth { key } => changed(with_width(layout, key, None)),
        LayoutChange::Reset => changed(natural_layout()),
        LayoutChange::Other => Arrangement::Unchanged,
    }
}

/// The change of `args.change`: an object with its `kind`, or a reset when it is not an object.
fn change_of(value: Option<&Json>) -> LayoutChange {
    let Some(Json::Object(change)) = value else {
        return LayoutChange::Reset;
    };
    let key = || text_of(change, "key").to_owned();
    match text_of(change, "kind") {
        "hide" => LayoutChange::Hide { key: key() },
        "show" => LayoutChange::Show { key: key() },
        "show-all" => LayoutChange::ShowAll,
        "pin" => LayoutChange::Pin { key: key() },
        "unpin" => LayoutChange::Unpin { key: key() },
        "move" => LayoutChange::Move(ColumnMove {
            source: text_of(change, "source").to_owned(),
            target: text_of(change, "target").to_owned(),
            after: change.get("after") == Some(&Json::Bool(true)),
        }),
        "move-left" => LayoutChange::MoveLeft { key: key() },
        "move-right" => LayoutChange::MoveRight { key: key() },
        "resize" => {
            LayoutChange::Resize { key: key(), width: change.get("width").and_then(Json::as_f64).unwrap_or(f64::NAN) }
        }
        "reset-width" => LayoutChange::ResetWidth { key: key() },
        "reset" => LayoutChange::Reset,
        _ => LayoutChange::Other,
    }
}

fn layout_of(args: &JsonObject) -> ColumnLayout {
    match args.get("layout") {
        Some(layout @ Json::Object(_)) => serde_json::from_value(layout.clone()).unwrap_or_default(),
        _ => natural_layout(),
    }
}

fn columns_of(args: &JsonObject) -> Vec<ColumnNode> {
    match args.get("columns") {
        Some(columns @ Json::Array(_)) => serde_json::from_value(columns.clone()).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Feature: table.arrange-columns
///
/// One app step that remembers the layout after `args.change`, from `args.layout` and the columns drawn,
/// `args.columns`; refused for a move between columns of different levels.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let change = change_of(args.get("change"));
    let layout = layout_of(&args);
    let columns = columns_of(&args);
    match arranged_layout(&layout, &change, &columns) {
        Arrangement::Level => {
            let source = match &change {
                LayoutChange::Move(change) => change.source.as_str(),
                _ => "",
            };
            Ok(refuse("table.arrange-columns/level", text::plans::level(source)))
        }
        Arrangement::Unchanged => Ok(run(table_plan(text::plans::ARRANGE, vec![], vec![]))),
        Arrangement::Layout(arranged) => {
            let step_text = text::plans::save_layout_step(&collection_label(context, &place));
            let step = save_columns_step(&step_text, &place, SavedColumns::Layout(arranged));
            Ok(run(table_plan(text::plans::ARRANGE, vec![step], vec![])))
        }
    }
}

/// Feature: table.arrange-columns.
pub const ARRANGE_COLUMNS: OperationFeature = OperationFeature { id: "table.arrange-columns", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_arrange_columns {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::query::testing::context_of;
        use crate::table::layout::arranged_columns;
        use crate::table::layout::tests::{address_expanded, layout};
        use crate::table::testing::leaf_keys;
        use datardo_shared::feature::first_answers;
        use datardo_shared::json::to_json;
        use serde_json::json;

        fn arranged(more: Json) -> Json {
            let mut args = json!({ "connection": "c-local", "database": "shop", "collection": "people" });
            if let (Some(args), Some(more)) = (args.as_object_mut(), more.as_object()) {
                args.extend(more.clone());
            }
            to_json(&plan(&context_of("table.arrange-columns"), &first_answers(args)).unwrap())
        }

        fn layout_after(layout: &ColumnLayout, change: LayoutChange) -> ColumnLayout {
            match arranged_layout(layout, &change, &address_expanded()) {
                Arrangement::Layout(layout) => layout,
                other => panic!("no layout: {other:?}"),
            }
        }

        fn key(key: &str) -> String {
            key.to_owned()
        }

        #[test]
        fn hides_a_column_and_remembers_the_layout_in_one_app_step() {
            let outcome = arranged(json!({
                "change": { "kind": "hide", "key": "name" }, "layout": {}, "columns": to_json(&address_expanded()),
            }));
            assert_match(
                &outcome,
                &json!({
                    "kind": "run",
                    "plan": { "steps": [{
                        "kind": "app",
                        "action": "table.save-columns",
                        "text": "save the columns' layout of c-local / shop / people",
                        "args": { "layout": { "hidden": ["name"] } },
                    }] },
                }),
            );
        }

        #[test]
        fn pins_the_top_level_column_of_a_child_column_and_unpins_it() {
            let pinned = layout_after(&layout(json!({})), LayoutChange::Pin { key: key("address.city") });
            assert_eq!(pinned.pinned.clone().unwrap(), ["address"]);
            let unpinned = layout_after(&pinned, LayoutChange::Unpin { key: key("address.city") });
            assert_eq!(unpinned.pinned.unwrap(), Vec::<String>::new());
        }

        #[test]
        fn refuses_a_move_between_levels() {
            let outcome = arranged(json!({
                "change": { "kind": "move", "source": "address.zip", "target": "name", "after": false },
                "layout": {}, "columns": to_json(&address_expanded()),
            }));
            assert_eq!(
                outcome,
                json!({
                    "kind": "refuse",
                    "code": "table.arrange-columns/level",
                    "message": "address.zip can only be moved among the columns at its level.",
                })
            );
        }

        #[test]
        fn moves_name_after_the_whole_group_address_when_dropped_on_address_zip() {
            let moved = layout_after(
                &layout(json!({})),
                LayoutChange::Move(ColumnMove { source: key("name"), target: key("address.zip"), after: true }),
            );
            let keys = leaf_keys(&arranged_columns(&address_expanded(), &moved).columns);
            assert_eq!(keys[..5], ["_id", "address.city", "address.zip", "address.geo", "name"]);
        }

        #[test]
        fn keeps_widths_of_40_px_or_more_forgets_one_on_reset_width_and_resets_everything_but_the_expanded_columns() {
            let resized = layout_after(&layout(json!({})), LayoutChange::Resize { key: key("name"), width: 12.0 });
            assert_eq!(to_json(&resized.widths), json!({ "name": 40 }));
            let reset = layout_after(
                &layout(json!({ "widths": { "name": 90 } })),
                LayoutChange::ResetWidth { key: key("name") },
            );
            assert_eq!(to_json(&reset.widths), json!({}));
            let natural = layout_after(
                &layout(json!({ "hidden": ["name"], "pinned": ["tags"], "widths": { "name": 90 } })),
                LayoutChange::Reset,
            );
            assert_eq!(to_json(&natural), json!({}));
        }

        #[test]
        fn changes_nothing_for_move_right_on_the_last_column_of_its_level() {
            assert_eq!(
                arranged_layout(
                    &layout(json!({})),
                    &LayoutChange::MoveRight { key: key("address.geo") },
                    &address_expanded()
                ),
                Arrangement::Unchanged
            );
            let outcome = arranged(json!({
                "change": { "kind": "move-right", "key": "email" }, "layout": {}, "columns": to_json(&address_expanded()),
            }));
            assert_match(&outcome, &json!({ "kind": "run", "plan": { "steps": [] } }));
        }
    }
}
