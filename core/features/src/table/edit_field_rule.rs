//! Ported from `src/features/table/edit-field-rule.ts`
//! Feature: table.edit-field-rule
//!
//! Chooses what a field rule colors and how, in place in its open rule of the Formatting view: the field, the row or
//! the cell, the kind of coloring, the colors and the ends of a scale, the values pinned to a color and the palette of
//! the others. Each change is one app step that saves the section the rule is in; the table and the legend follow at
//! once. Nothing is written to a deployment.

use super::color_by_field::field_rule_problem;
use super::format_field::{scalar_of, value_colors, value_text};
use super::format_scopes::{place_of_scope, rules_by_scope, scope_of_rule};
use super::parts::formatting_plan::save_scope_step;
use super::text;
use super::types::{collection_of, start_args, table_plan};
use crate::query::mongosh::ejson::json_object;
use crate::query::parse::{id_of_time, parsed_value};
use datardo_shared::feature::{Answers, Context, Decided, Failure, OperationFeature, Outcome, refuse, run};
use datardo_shared::formatting_rules::{
    FieldPalette, FieldRule, FieldRuleMode, FieldScale, FieldTarget, FormatRule, MOST_PINNED_VALUES, PinnedValue,
    PresetColor, is_preset_color,
};
use datardo_shared::js::{iso_string, js_number_text, js_trim, serialize_opt_js_number};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// The kinds of scale **Scale** offers: one color growing stronger, or two through yellow.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ScaleKind {
    One,
    RedGreen,
    GreenRed,
}

/// The kind of a rule's scale, as **Scale** shows it.
#[must_use]
pub fn scale_kind_of(rule: &FieldRule) -> ScaleKind {
    let (from, to) = rule.scale.map_or((None, PresetColor::Blue), |scale| (scale.from, scale.to));
    match (from, to) {
        (Some(PresetColor::Red), PresetColor::Green) => ScaleKind::RedGreen,
        (Some(PresetColor::Green), PresetColor::Red) => ScaleKind::GreenRed,
        _ => ScaleKind::One,
    }
}

/// The ends of a scale as the page gives them, which **From this page** and a change of the mode take.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct PageEnds {
    /// The low end.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The high end.
    #[serde(default, serialize_with = "serialize_opt_js_number", skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// An end of a scale.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum End {
    Min,
    Max,
}

/// A change of an open field rule.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FieldChange {
    /// The field.
    Field {
        /// The field typed.
        field: String,
    },
    /// What it colors.
    Target {
        /// The row or the cell.
        target: FieldTarget,
    },
    /// **As**: the ends of the page are taken when the rule has none and the page makes it a scale.
    Mode {
        /// The mode.
        mode: FieldRuleMode,
        /// The ends of the page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ends: Option<PageEnds>,
    },
    /// **Swap colors**.
    Swap,
    /// **Scale**.
    Scale {
        /// The kind.
        scale: ScaleKind,
    },
    /// The color of a scale of one color.
    ScaleColor {
        /// The color.
        color: PresetColor,
    },
    /// An end typed in mongosh syntax; empty: the page's.
    End {
        /// Which end.
        end: End,
        /// What was typed.
        text: String,
    },
    /// **From this page**.
    FromPage {
        /// The ends of the page.
        ends: PageEnds,
    },
    /// **Palette**.
    Palette {
        /// `all`, or a preset.
        palette: FieldPalette,
    },
    /// A swatch of the legend: the value pinned to a color.
    Pin {
        /// The value, by its text in mongosh syntax.
        value: String,
        /// The color.
        color: PresetColor,
    },
    /// **Unpin**.
    Unpin {
        /// The value.
        value: String,
    },
    /// **Pin a value…**: a value in mongosh syntax, given the first color no pinned value has.
    PinValue {
        /// What was typed.
        text: String,
    },
}

/// Why a change is refused: its code and the message the user reads.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FieldRefusal {
    /// The code, written whole where it is raised.
    pub code: String,
    /// The message.
    pub message: String,
}

fn refusal(code: &str, message: impl Into<String>) -> FieldRefusal {
    FieldRefusal { code: code.to_owned(), message: message.into() }
}

fn with_ends(rule: FieldRule, ends: Option<&PageEnds>) -> FieldRule {
    let min = rule.min.or_else(|| ends.and_then(|ends| ends.min));
    let max = rule.max.or_else(|| ends.and_then(|ends| ends.max));
    FieldRule { min, max, ..rule }
}

/// The number an end typed stands for, a date as its milliseconds; `None` for an empty box.
///
/// # Errors
/// Why it is refused (`/end`).
pub fn end_of_text(written: &str, now: f64) -> Result<Option<f64>, FieldRefusal> {
    if js_trim(written).is_empty() {
        return Ok(None);
    }
    let scalar = parsed_value(written, now, &|| id_of_time(now)).ok().and_then(|value| scalar_of(&value));
    scalar.map(Some).ok_or_else(|| refusal("table.edit-field-rule/end", text::field_rule::END_PROBLEM))
}

/// An end as its box shows it: a number as it is, a date as `ISODate("…")`.
///
/// # Errors
/// A date JavaScript cannot hold, which `toISOString` throws for.
pub fn end_text(end: Option<f64>, dates: bool) -> Decided<String> {
    let Some(end) = end else {
        return Ok(String::new());
    };
    if !dates {
        return Ok(js_number_text(end));
    }
    let iso = iso_string(end).ok_or_else(|| Failure::new("Invalid time value"))?;
    Ok(format!("ISODate(\"{iso}\")"))
}

/// The pinned values with `value` pinned to `color`, last; refused past 100.
fn pinned_with(rule: FieldRule, value: &str, color: PresetColor) -> Result<FieldRule, FieldRefusal> {
    let mut rest: Vec<PinnedValue> = rule.pinned.iter().flatten().filter(|pin| pin.value != value).cloned().collect();
    if rest.len() >= MOST_PINNED_VALUES {
        return Err(refusal("table.edit-field-rule/too-many-pins", text::field_rule::TOO_MANY_PINS));
    }
    rest.push(PinnedValue { value: value.to_owned(), color });
    Ok(FieldRule { pinned: Some(rest), ..rule })
}

fn pinned_without(rule: FieldRule, value: &str) -> FieldRule {
    let rest: Vec<PinnedValue> = rule.pinned.iter().flatten().filter(|pin| pin.value != value).cloned().collect();
    FieldRule { pinned: if rest.is_empty() { None } else { Some(rest) }, ..rule }
}

/// **Pin a value…**: the value read by `query.parse`, given the first of the ten colors no pinned value has.
fn pinned_value(rule: FieldRule, written: &str, now: f64) -> Result<FieldRule, FieldRefusal> {
    let value = parsed_value(written, now, &|| id_of_time(now))
        .map_err(|error| refusal("table.edit-field-rule/value", text::match_::syntax(&error.message)))?;
    let taken: Vec<PresetColor> = rule.pinned.iter().flatten().map(|pin| pin.color).collect();
    let color = value_colors().into_iter().find(|color| !taken.contains(color)).unwrap_or(PresetColor::Red);
    pinned_with(rule, &value_text(&value), color)
}

fn scale_of(kind: ScaleKind, rule: FieldRule) -> FieldRule {
    let scale = match kind {
        ScaleKind::One => FieldScale { from: None, to: PresetColor::Blue },
        ScaleKind::RedGreen => FieldScale { from: Some(PresetColor::Red), to: PresetColor::Green },
        ScaleKind::GreenRed => FieldScale { from: Some(PresetColor::Green), to: PresetColor::Red },
    };
    FieldRule { scale: Some(scale), ..rule }
}

fn with_end(rule: FieldRule, end: End, value: Option<f64>) -> FieldRule {
    match end {
        End::Min => FieldRule { min: value, ..rule },
        End::Max => FieldRule { max: value, ..rule },
    }
}

fn end_changed(rule: FieldRule, end: End, written: &str, now: f64) -> Result<FieldRule, FieldRefusal> {
    Ok(with_end(rule, end, end_of_text(written, now)?))
}

/// Feature: table.edit-field-rule
///
/// A field rule after a change, or why it is refused: a field that is empty or starts with `$` (`/field`), an end that
/// is not a number or a date (`/end`), a value **Pin a value…** cannot read (`/value`), the 101st pinned value
/// (`/too-many-pins`). A new field drops the ends, which belong to the field they were read from.
///
/// # Errors
/// The refusal of the change.
pub fn edited_field_rule(rule: &FieldRule, change: &FieldChange, now: f64) -> Result<FieldRule, FieldRefusal> {
    let rule = rule.clone();
    match change {
        FieldChange::Field { field } => match field_rule_problem(field) {
            None => Ok(FieldRule { min: None, max: None, field: js_trim(field).to_owned(), ..rule }),
            Some(problem) => Err(refusal("table.edit-field-rule/field", problem)),
        },
        FieldChange::Target { target } => Ok(FieldRule { target: *target, ..rule }),
        FieldChange::Mode { mode, ends } => Ok(with_ends(FieldRule { mode: *mode, ..rule }, ends.as_ref())),
        FieldChange::Swap => {
            let swapped = if rule.scale.map(|scale| scale.to) == Some(PresetColor::Red) {
                None
            } else {
                Some(FieldScale { from: Some(PresetColor::Green), to: PresetColor::Red })
            };
            Ok(FieldRule { scale: swapped, ..rule })
        }
        FieldChange::Scale { scale } => Ok(scale_of(*scale, rule)),
        FieldChange::ScaleColor { color } => {
            Ok(FieldRule { scale: Some(FieldScale { from: None, to: *color }), ..rule })
        }
        FieldChange::End { end, text } => end_changed(rule, *end, text, now),
        FieldChange::FromPage { ends } => Ok(with_ends(FieldRule { min: None, max: None, ..rule }, Some(ends))),
        FieldChange::Palette { palette } => Ok(FieldRule {
            palette: match palette {
                FieldPalette::All => None,
                FieldPalette::Preset(preset) => Some(FieldPalette::Preset(*preset)),
            },
            ..rule
        }),
        FieldChange::Pin { value, color } => pinned_with(rule, value, *color),
        FieldChange::Unpin { value } => Ok(pinned_without(rule, value)),
        FieldChange::PinValue { text } => pinned_value(rule, text, now),
    }
}

const KINDS: [&str; 12] = [
    "field",
    "target",
    "mode",
    "swap",
    "scale",
    "scale-color",
    "end",
    "from-page",
    "palette",
    "pin",
    "unpin",
    "pin-value",
];

/// The change of `args.change`, trusting only its kind and what that kind holds as text or a preset. A change whose
/// other properties are not of their types changes nothing.
fn change_of(value: Option<&Json>) -> Option<FieldChange> {
    let given = json_object(value)?;
    let kind = given.get("kind").and_then(Json::as_str).filter(|kind| KINDS.contains(kind))?;
    let color = given.get("color").and_then(Json::as_str);
    if (kind == "pin" || kind == "scale-color") && !color.is_some_and(is_preset_color) {
        return None;
    }
    serde_json::from_value(Json::Object(given.clone())).ok()
}

/// Feature: table.edit-field-rule
///
/// One app step for the change `args.change` of the field rule `args.id`, which saves the section the rule is in:
/// `save the formatting rules of Local / shop / orders`, or of the database, of the connection, for everywhere. Nothing
/// when the rule is not there or the change changes nothing; the refusals of [`edited_field_rule`].
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let place = collection_of(context, &args);
    let change = change_of(args.get("change"));
    let by_scope = rules_by_scope(&context.state.table.formatting.kept, &place);
    let id = args.get("id").and_then(Json::as_str).unwrap_or_default();
    let scope = scope_of_rule(&by_scope, id);
    let rule = scope.and_then(|scope| by_scope.of(scope).iter().find(|each| each.id() == id));
    let (Some(change), Some(scope), Some(FormatRule::Field(rule))) = (change, scope, rule) else {
        return Ok(run(table_plan(text::formatting::EDIT_TITLE, vec![], vec![])));
    };
    let edited = match edited_field_rule(rule, &change, context.now) {
        Ok(edited) => FormatRule::Field(edited),
        Err(refused) => return Ok(refuse(&refused.code, refused.message)),
    };
    let rules: Vec<FormatRule> =
        by_scope.of(scope).iter().map(|each| if each.id() == id { edited.clone() } else { each.clone() }).collect();
    Ok(run(table_plan(
        text::formatting::EDIT_TITLE,
        vec![save_scope_step(context, &place_of_scope(scope, &place), &rules)],
        vec![],
    )))
}

/// Feature: table.edit-field-rule.
pub const EDIT_FIELD_RULE: OperationFeature = OperationFeature { id: "table.edit-field-rule", plan };

#[cfg(test)]
mod tests {
    mod table_edit_field_rule {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::query::testing::NOW;
        use crate::table::format_field::{field_on_page, legend_of_rule};
        use crate::table::format_table::table_format;
        use crate::table::testing::{by_field, documents, formatting_context};
        use crate::table::types::Document;
        use datardo_shared::feature::first_answers;
        use datardo_shared::js::date_utc;
        use serde_json::json;

        /// A field rule changed, failing the test when the change is refused.
        #[track_caller]
        fn edited(rule: &FieldRule, change: &FieldChange) -> FieldRule {
            match edited_field_rule(rule, change, NOW) {
                Ok(rule) => rule,
                Err(refused) => panic!("{}", refused.message),
            }
        }

        /// The ends the page gives a rule, as **From this page** takes them (`pageEnds` of the open rule's view).
        fn page_ends(rule: &FieldRule, documents: &[Document]) -> PageEnds {
            let scale = FieldRule { min: None, max: None, mode: FieldRuleMode::Scale, ..rule.clone() };
            let page = field_on_page(&scale, documents);
            PageEnds { min: page.min, max: page.max }
        }

        fn row_colors(rule: &FieldRule, page: &[Document]) -> Vec<Option<PresetColor>> {
            table_format(&[FormatRule::Field(rule.clone())], page, false, NOW)
                .documents
                .iter()
                .map(|each| each.row.as_ref().map(|row| row.color))
                .collect()
        }

        #[test]
        fn swap_colors_on_a_rule_of_flag_makes_true_red_and_false_green() {
            let flags = documents(&["{ flag: true }", "{ flag: false }"]);
            let swapped = edited(&by_field("f", "flag", &json!({ "target": "row" })), &FieldChange::Swap);
            assert_eq!(row_colors(&swapped, &flags), [Some(PresetColor::Red), Some(PresetColor::Green)]);
            assert_eq!(edited(&swapped, &FieldChange::Swap).scale, None);
        }

        #[test]
        fn from_this_page_sets_the_ends_to_those_of_the_page_and_they_stay_on_the_next_page() {
            let rule = by_field("a", "amount", &json!({ "mode": "scale", "min": 0, "max": 200 }));
            let page = documents(&["{ amount: 12 }", "{ amount: 480 }"]);
            let taken = edited(&rule, &FieldChange::FromPage { ends: page_ends(&rule, &page) });
            assert_match(&taken, &json!({ "min": 12, "max": 480 }));
            let next = documents(&["{ amount: 1 }", "{ amount: 3 }"]);
            assert_match(&field_on_page(&taken, &next), &json!({ "min": 12, "max": 480 }));
        }

        /// The view of the open rule, which says the problem under the box, is drawn by the window.
        #[test]
        fn the_end_abc_is_refused_and_leaves_the_ends_iso_date_2024_01_01_t00_00_00z_is_taken_on_a_scale_of_dates() {
            let rule = by_field("d", "at", &json!({ "mode": "scale", "min": 0, "max": 10 }));
            let refused = edited_field_rule(&rule, &FieldChange::End { end: End::Min, text: "abc".to_owned() }, NOW);
            assert_match(&refused.unwrap_err(), &json!({ "code": "table.edit-field-rule/end" }));
            let first_of_2024 = date_utc(2024, 0, 1, 0);
            assert_eq!(end_of_text("ISODate(\"2024-01-01T00:00:00Z\")", NOW), Ok(Some(first_of_2024)));
            let taken = edited(
                &rule,
                &FieldChange::End { end: End::Min, text: "ISODate(\"2024-01-01T00:00:00Z\")".to_owned() },
            );
            assert_eq!(taken.min, Some(first_of_2024));
            let context = formatting_context("table.edit-field-rule", &[FormatRule::Field(rule)]);
            let args = json!({ "id": "d", "change": { "kind": "end", "end": "min", "text": "abc" } });
            assert_match(
                &plan(&context, &first_answers(args)).unwrap(),
                &json!({ "kind": "refuse", "code": "table.edit-field-rule/end" }),
            );
        }

        /// The swatches and **Unpin** of the open rule's legend are drawn by the window.
        #[test]
        fn pins_failed_to_red_first_in_the_legend_with_the_pin_mark_no_other_value_red_unpin_gives_it_back() {
            let page = documents(&["{ s: \"ok\" }", "{ s: \"ok\" }", "{ s: \"failed\" }", "{ s: \"late\" }"]);
            let rule = by_field("s", "s", &json!({ "mode": "values" }));
            let pinned = edited(&rule, &FieldChange::Pin { value: "\"failed\"".to_owned(), color: PresetColor::Red });
            let legend = legend_of_rule(&pinned, &page);
            assert_match(
                &legend.entries[0],
                &json!({ "text": "\"failed\"", "pinned": true, "paint": { "color": "red" } }),
            );
            assert!(!legend.entries[1..].iter().any(|entry| entry.paint.color == PresetColor::Red));
            let unpinned = edited(&pinned, &FieldChange::Unpin { value: "\"failed\"".to_owned() });
            assert_eq!(unpinned.pinned, None);
            let entries = legend_of_rule(&unpinned, &page).entries;
            assert_eq!(entries.iter().find(|entry| entry.text == "\"failed\"").map(|entry| entry.pinned), Some(false));
        }

        #[test]
        fn pin_a_value_gone_adds_gone_to_the_legend_with_the_count_0_a_value_it_cannot_read_is_refused() {
            let page = documents(&["{ s: \"ok\" }"]);
            let pinned = edited(
                &by_field("s", "s", &json!({ "mode": "values" })),
                &FieldChange::PinValue { text: "\"gone\"".to_owned() },
            );
            let entries = legend_of_rule(&pinned, &page).entries;
            assert!(entries.iter().any(|entry| entry.text == "\"gone\"" && entry.count == 0));
            let refused = edited_field_rule(&pinned, &FieldChange::PinValue { text: "{ a: ".to_owned() }, NOW);
            assert_match(&refused.unwrap_err(), &json!({ "code": "table.edit-field-rule/value" }));
        }

        #[test]
        fn keeps_100_pinned_values_at_most() {
            let pinned: Vec<Json> =
                (0..100).map(|index| json!({ "value": index.to_string(), "color": "red" })).collect();
            let rule = by_field("s", "s", &json!({ "mode": "values", "pinned": pinned }));
            let refused = edited_field_rule(
                &rule,
                &FieldChange::Pin { value: "\"x\"".to_owned(), color: PresetColor::Blue },
                NOW,
            );
            assert_json(
                &refused.unwrap_err(),
                &json!({
                    "code": "table.edit-field-rule/too-many-pins",
                    "message": "A rule keeps at most 100 pinned values.",
                }),
            );
        }

        #[test]
        fn palette_shades_of_blue_colors_the_values_that_are_not_pinned_in_shades_of_blue() {
            let page = documents(&["{ s: \"a\" }", "{ s: \"b\" }", "{ s: \"c\" }"]);
            let rule = edited(
                &by_field("s", "s", &json!({ "mode": "values", "pinned": [{ "value": "\"c\"", "color": "red" }] })),
                &FieldChange::Palette { palette: FieldPalette::Preset(PresetColor::Blue) },
            );
            let colors: Vec<PresetColor> =
                legend_of_rule(&rule, &page).entries.iter().map(|entry| entry.paint.color).collect();
            assert_eq!(colors, [PresetColor::Red, PresetColor::Blue, PresetColor::Blue]);
            assert_eq!(edited(&rule, &FieldChange::Palette { palette: FieldPalette::All }).palette, None);
        }

        #[test]
        fn color_the_whole_row_colors_the_rows_by_the_value_instead_of_the_cell() {
            let page = documents(&["{ flag: true }"]);
            let row = edited(&by_field("f", "flag", &json!({})), &FieldChange::Target { target: FieldTarget::Row });
            let format = table_format(&[FormatRule::Field(row)], &page, false, NOW).documents.remove(0);
            assert_eq!(format.row.map(|row| row.color), Some(PresetColor::Green));
            assert_eq!(format.cells.get("flag"), None);
        }

        #[test]
        fn saves_the_section_the_rule_is_in_and_refuses_a_field_that_is_empty_or_starts_with() {
            let rule = FormatRule::Field(by_field("f", "flag", &json!({})));
            let context = formatting_context("table.edit-field-rule", &[rule]);
            assert_match(
                &plan(&context, &first_answers(json!({ "id": "f", "change": { "kind": "swap" } }))).unwrap(),
                &json!({ "kind": "run", "plan": { "steps": [{
                    "text": "save the formatting rules of Local / shop / orders",
                    "action": "table.save-formatting",
                }] } }),
            );
            assert_match(
                &plan(&context, &first_answers(json!({ "id": "f", "change": { "kind": "field", "field": "$x" } })))
                    .unwrap(),
                &json!({ "kind": "refuse", "code": "table.edit-field-rule/field" }),
            );
        }
    }
}
