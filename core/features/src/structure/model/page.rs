//! Ported from `src/features/structure/model/page.ts`
//! The list and the inspector island of the structure comparison page (`structure.show`): the differences grouped by
//! collection, filtered by **Only differences** and the chip pressed, with their **Apply…** buttons; and the detail of
//! the selected difference.

use super::order::object_text;
use crate::query::format::{Layout, formatted_value};
use crate::structure::script::difference_script;
use crate::structure::text::{objects, show};
use crate::structure::types::{CollectionType, DifferenceKind, StructureDifference, StructureObject};
use datardo_shared::js::locale_compare;
use serde::{Deserialize, Serialize};

/// Where an **Apply…** button is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ApplyElement {
    /// In the list.
    #[serde(rename = "structure.apply@table")]
    Table,
    /// In the inspector island.
    #[serde(rename = "structure.apply@inspector")]
    Inspector,
}

/// An **Apply…** button: what it applies, whether it can be pressed, and why not.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ApplyControl {
    /// Its label.
    pub label: String,
    /// Its hint, or why it cannot be pressed.
    pub hint: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// The differences it applies.
    pub chosen: Vec<String>,
    /// Its element.
    pub element: ApplyElement,
}

/// One row of the list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DifferenceRow {
    /// The difference.
    pub id: String,
    /// Its kind, as the list says it.
    pub kind: String,
    /// What it is about.
    pub object: String,
    /// Its summary.
    pub summary: String,
    /// Whether it is selected.
    pub selected: bool,
    /// Its **Apply…**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply: Option<ApplyControl>,
}

/// The rows of one collection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CollectionGroup {
    /// The collection.
    pub collection: String,
    /// *view* or *time series*, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// *· 3 differences* or *· same*.
    pub count: String,
    /// Whether it is folded.
    pub folded: bool,
    /// The **Apply…** of the collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply: Option<ApplyControl>,
    /// Its rows.
    pub rows: Vec<DifferenceRow>,
}

/// What the list is drawn with.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ListInput<'a> {
    /// The differences.
    pub differences: &'a [StructureDifference],
    /// **All** rather than **Only differences**.
    pub show_all: bool,
    /// The chip pressed.
    pub chip: Option<DifferenceKind>,
    /// The collections folded.
    pub folded: &'a [String],
    /// The difference selected.
    pub selected: Option<&'a str>,
    /// Why **Apply…** cannot be pressed now: a read-only right connection, a comparison that runs.
    pub apply_blocked: Option<&'a str>,
}

/// Whether a command can apply a difference: it differs, and one of its steps has a command.
#[must_use]
pub fn is_applicable(difference: &StructureDifference) -> bool {
    difference.kind != DifferenceKind::Same && difference.steps.iter().any(|step| step.operation.is_some())
}

fn drops_something(difference: &StructureDifference) -> bool {
    difference.steps.iter().any(|step| step.operation.is_some() && step.destructive)
}

fn apply_control(
    chosen: &[&StructureDifference],
    hint: &str,
    blocked: Option<&str>,
    element: ApplyElement,
) -> ApplyControl {
    ApplyControl {
        label: show::APPLY.to_owned(),
        hint: blocked.unwrap_or(hint).to_owned(),
        enabled: blocked.is_none(),
        chosen: chosen.iter().map(|difference| difference.id.clone()).collect(),
        element,
    }
}

/// The **Apply…** of one difference, when a command can apply it.
#[must_use]
pub fn difference_apply(
    difference: &StructureDifference,
    blocked: Option<&str>,
    element: ApplyElement,
) -> Option<ApplyControl> {
    if !is_applicable(difference) {
        return None;
    }
    let hint = if drops_something(difference) { show::APPLY_DROP_HINT } else { show::APPLY_HINT };
    Some(apply_control(&[difference], hint, blocked, element))
}

fn is_shown(difference: &StructureDifference, input: &ListInput<'_>) -> bool {
    match input.chip {
        Some(chip) => difference.kind == chip,
        None => input.show_all || difference.kind != DifferenceKind::Same,
    }
}

fn badge_of(difference: &StructureDifference) -> Option<String> {
    match difference.collection_type {
        CollectionType::View => Some(objects::word(StructureObject::View).to_owned()),
        CollectionType::Timeseries => Some(objects::TIMESERIES.to_owned()),
        CollectionType::Collection => None,
    }
}

fn group_of(collection: &str, all: &[&StructureDifference], input: &ListInput<'_>) -> CollectionGroup {
    let differing = all.iter().filter(|difference| difference.kind != DifferenceKind::Same).count() as u64;
    let applicable: Vec<&StructureDifference> = all.iter().copied().filter(|each| is_applicable(each)).collect();
    let rows = all
        .iter()
        .filter(|difference| is_shown(difference, input))
        .map(|difference| DifferenceRow {
            id: difference.id.clone(),
            kind: show::kind(difference.kind).to_owned(),
            object: object_text(difference),
            summary: difference.summary.clone(),
            selected: input.selected == Some(difference.id.as_str()),
            apply: difference_apply(difference, input.apply_blocked, ApplyElement::Table),
        })
        .collect();
    CollectionGroup {
        collection: collection.to_owned(),
        badge: all.first().and_then(|first| badge_of(first)),
        count: if differing == 0 { show::GROUP_SAME.to_owned() } else { show::group_count(differing) },
        folded: input.folded.iter().any(|each| each == collection),
        apply: (applicable.len() > 1).then(|| {
            apply_control(
                &applicable,
                &show::apply_group_hint(applicable.len() as u64, collection),
                input.apply_blocked,
                ApplyElement::Table,
            )
        }),
        rows,
    }
}

/// The groups of the list, by collection in order of name; a group with no row shown is left out.
#[must_use]
pub fn groups_of(input: &ListInput<'_>) -> Vec<CollectionGroup> {
    let mut names: Vec<&str> = Vec::new();
    for difference in input.differences {
        if !names.contains(&difference.collection.as_str()) {
            names.push(&difference.collection);
        }
    }
    names.sort_by(|a, b| locale_compare(a, b));
    names
        .into_iter()
        .map(|name| {
            let all: Vec<&StructureDifference> =
                input.differences.iter().filter(|difference| difference.collection == name).collect();
            group_of(name, &all, input)
        })
        .filter(|group| !group.rows.is_empty())
        .collect()
}

/// One row of the table **field**, **left**, **right**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldRow {
    /// The field.
    pub field: String,
    /// Its value on the left.
    pub left: String,
    /// Its value on the right.
    pub right: String,
    /// *Missing on this side*, on the left when it lacks the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_hint: Option<String>,
    /// *Missing on this side*, on the right when it lacks the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_hint: Option<String>,
}

/// Where the inspector island's **Copy script** is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum CopyScriptElement {
    /// In the inspector island.
    #[serde(rename = "structure.copy-script@inspector")]
    Inspector,
}

/// The **Copy script** of the inspector island.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CopyScriptControl {
    /// Its label.
    pub label: String,
    /// Its hint.
    pub hint: String,
    /// Its element.
    pub element: CopyScriptElement,
}

/// What the inspector island shows of the selected difference.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DifferenceDetail {
    /// Its **Copy script**, when it has steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_script: Option<CopyScriptControl>,
    /// Its **Apply…**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply: Option<ApplyControl>,
    /// *The same on both sides*, or *No command can do this: the script says what to do*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The fields that differ.
    pub fields: Vec<FieldRow>,
    /// The definition on the left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    /// The definition on the right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
    /// *Steps on the right*.
    pub steps_title: String,
    /// The steps.
    pub steps: String,
}

fn message_of(difference: &StructureDifference) -> Option<String> {
    if difference.kind == DifferenceKind::Same {
        return Some(show::SAME_ON_BOTH.to_owned());
    }
    (!difference.steps.is_empty() && !is_applicable(difference)).then(|| show::NO_COMMAND.to_owned())
}

fn field_rows(difference: &StructureDifference) -> Vec<FieldRow> {
    let text = |value: Option<&datardo_shared::json::Json>| {
        value.map_or_else(|| show::MISSING.to_owned(), |value| formatted_value(value, Layout::OneLine, None))
    };
    let hint = |value: Option<&datardo_shared::json::Json>| value.is_none().then(|| show::MISSING_HINT.to_owned());
    difference
        .fields
        .iter()
        .flatten()
        .map(|field| FieldRow {
            field: field.path.clone(),
            left: text(field.left.as_ref()),
            right: text(field.right.as_ref()),
            left_hint: hint(field.left.as_ref()),
            right_hint: hint(field.right.as_ref()),
        })
        .collect()
}

/// The detail of a difference in the inspector island, with the steps as **Include drops in the script** has them.
#[must_use]
pub fn detail_of(
    difference: &StructureDifference,
    database: &str,
    drops: bool,
    apply_blocked: Option<&str>,
) -> DifferenceDetail {
    let has_steps = !difference.steps.is_empty();
    DifferenceDetail {
        copy_script: has_steps.then(|| CopyScriptControl {
            label: show::COPY_SCRIPT.to_owned(),
            hint: show::COPY_STEPS_HINT.to_owned(),
            element: CopyScriptElement::Inspector,
        }),
        apply: difference_apply(difference, apply_blocked, ApplyElement::Inspector),
        message: message_of(difference),
        fields: field_rows(difference),
        left: difference.left.as_ref().map(|left| formatted_value(left, Layout::Pretty, None)),
        right: difference.right.as_ref().map(|right| formatted_value(right, Layout::Pretty, None)),
        steps_title: show::STEPS_ON_RIGHT.to_owned(),
        steps: if has_steps { difference_script(difference, database, drops) } else { String::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{assert_json, case, case_names, differences};

    #[test]
    fn groups_the_list_as_the_typescript_did() {
        for name in case_names() {
            let expected = case(name);
            let differences = differences(name);
            let none: Vec<String> = Vec::new();
            let folded = vec!["orders".to_owned()];
            let input = ListInput {
                differences: &differences,
                show_all: false,
                chip: None,
                folded: &none,
                selected: None,
                apply_blocked: None,
            };
            assert_json(&groups_of(&input), &expected["groups"], name);
            let all = ListInput {
                show_all: true,
                folded: &folded,
                selected: differences.first().map(|first| first.id.as_str()),
                apply_blocked: Some("Read-only."),
                ..input
            };
            assert_json(&groups_of(&all), &expected["groupsAll"], name);
            let same = ListInput { chip: Some(DifferenceKind::Same), ..input };
            assert_json(&groups_of(&same), &expected["groupsSame"], name);
            let only_right = ListInput { chip: Some(DifferenceKind::OnlyRight), ..input };
            assert_json(&groups_of(&only_right), &expected["groupsOnlyRight"], name);
        }
    }

    #[test]
    fn details_a_difference_as_the_typescript_did() {
        for name in case_names() {
            let differences = differences(name);
            for (difference, each) in differences.iter().zip(case(name)["each"].as_array().into_iter().flatten()) {
                assert_json(&detail_of(difference, "shop", false, None), &each["detail"], name);
                assert_json(&detail_of(difference, "shop", true, Some("Wait.")), &each["detailBlocked"], name);
            }
        }
    }
}
