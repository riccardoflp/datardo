//! Ported from `src/features/table/parts/rule-summary.ts`
//! How a formatting rule is named where it is shown (`table.formatting`, `table.rows`): on its line, its name or else
//! its condition on one line or `by <field>`; in the tooltip of what it colored, *Formatting: { status: "failed" }
//! (red)*, so that the color is never the only sign.

use crate::table::format_table::{DrawnColor, FORMAT_SHARES};
use crate::table::text;
use datardo_shared::formatting_rules::FormatRule;
use datardo_shared::js::{is_js_space, js_trim};

/// A condition on one line: its runs of spaces and line breaks as one space.
#[must_use]
pub fn one_line_condition(condition: &str) -> String {
    let mut written = String::with_capacity(condition.len());
    let mut in_space = false;
    for character in condition.chars() {
        if is_js_space(character) {
            if !in_space {
                written.push(' ');
            }
            in_space = true;
        } else {
            written.push(character);
            in_space = false;
        }
    }
    js_trim(&written).to_owned()
}

/// What a rule's line shows: its name, else its condition on one line, else `by <field>`.
#[must_use]
pub fn rule_summary(rule: &FormatRule) -> String {
    if let Some(name) = rule.name() {
        return name.to_owned();
    }
    match rule {
        FormatRule::Field(rule) => text::formatting::by_field(&rule.field),
        FormatRule::Condition(rule) => one_line_condition(&rule.condition),
    }
}

/// The name of a color drawn: its preset, or `scale` for a field rule's scale (`table.format-field`).
fn color_name(rule: &FormatRule, drawn: &DrawnColor) -> String {
    let plain = drawn.percent == FORMAT_SHARES.row.plain || drawn.percent == FORMAT_SHARES.cell.plain;
    if matches!(rule, FormatRule::Field(_)) && (drawn.toward.is_some() || !plain) {
        text::formatting::SCALE.to_owned()
    } else {
        drawn.color.name().to_owned()
    }
}

/// The line a colored row or cell adds to its tooltip: *Formatting: { status: "failed" } (red)*.
#[must_use]
pub fn formatting_line(rule: &FormatRule, drawn: &DrawnColor) -> String {
    text::formatting::tooltip_line(&rule_summary(rule), &color_name(rule, drawn))
}
