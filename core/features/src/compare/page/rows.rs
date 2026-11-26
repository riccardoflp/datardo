//! Ported from `src/features/compare/page/rows.ts`
//! What the comparison page shows of a result (`compare.show`): the four chips and the summary, the two buttons that
//! make one side like the other, and the rows of the list with their buttons.

use super::super::read_details::DetailEntry;
use super::super::text;
use super::super::types::{CompareCounts, DifferenceKind, ReadOnlyWhy, Side, SideInfo};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::js::to_fixed;
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// A result as the page keeps it: what `compare.read` counted and `compare.read-details` read, and how long it took.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShownResult {
    /// The counts.
    pub counts: CompareCounts,
    /// The entries of the list.
    pub entries: Vec<DetailEntry>,
    /// How long the comparison took.
    #[serde(serialize_with = "serialize_js_number")]
    pub milliseconds: f64,
    /// Whether it had a filter.
    pub filtered: bool,
}

/// The kind of a chip: *identical*, or a kind of difference.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ChipKind {
    Identical,
    Different,
    OnlyLeft,
    OnlyRight,
}

impl From<DifferenceKind> for ChipKind {
    fn from(kind: DifferenceKind) -> Self {
        match kind {
            DifferenceKind::Different => Self::Different,
            DifferenceKind::OnlyLeft => Self::OnlyLeft,
            DifferenceKind::OnlyRight => Self::OnlyRight,
        }
    }
}

/// A chip of the counts. *identical* only counts; the others keep the rows of their kind when pressed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ChipView {
    /// Its kind.
    pub kind: ChipKind,
    /// Its text.
    pub label: String,
    /// Whether it is pressed.
    pub pressed: bool,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// A button that writes a side, enabled or disabled with the reason as its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct WriteButton {
    /// Its text.
    pub label: String,
    /// Its tooltip: what it does, or why it is disabled.
    pub hint: String,
    /// The side it writes.
    pub to: Side,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// A button of a row, with the identifier of its element.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RowButton {
    /// The button.
    #[serde(flatten)]
    pub button: WriteButton,
    /// `compare.copy-document@table`.
    pub element: String,
}

/// A row of the list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowView {
    /// The kind of the difference.
    pub kind: DifferenceKind,
    /// Its text.
    pub kind_label: String,
    /// The `_id`.
    pub id: Json,
    /// The `_id` in mongosh syntax.
    pub id_text: String,
    /// The paths that differ, or the document on one line.
    pub what: String,
    /// Its buttons.
    pub buttons: Vec<RowButton>,
}

/// The two sides of the comparison.
#[derive(Clone, Copy, Debug)]
pub struct Sides<'a> {
    /// The left side.
    pub left: &'a SideInfo,
    /// The right side.
    pub right: &'a SideInfo,
}

const KINDS: [DifferenceKind; 3] = [DifferenceKind::Different, DifferenceKind::OnlyLeft, DifferenceKind::OnlyRight];

/// `1.4 s`.
#[must_use]
pub fn seconds_text(milliseconds: f64) -> String {
    format!("{} s", to_fixed(milliseconds / 1000.0, 1))
}

/// The number of differences.
#[must_use]
pub fn differences_of(counts: &CompareCounts) -> u64 {
    counts.different + counts.only_left + counts.only_right
}

/// The text after the chips: *24 differences · 1.4 s*, or that the collections are the same.
#[must_use]
pub fn summary_text(result: &ShownResult) -> String {
    let seconds = seconds_text(result.milliseconds);
    let count = differences_of(&result.counts);
    if count > 0 {
        text::counts::differences(count, &seconds)
    } else if result.filtered {
        text::counts::same_for_filter(&seconds)
    } else {
        text::counts::same(&seconds)
    }
}

fn count_of_kind(counts: &CompareCounts, kind: DifferenceKind) -> u64 {
    match kind {
        DifferenceKind::Different => counts.different,
        DifferenceKind::OnlyLeft => counts.only_left,
        DifferenceKind::OnlyRight => counts.only_right,
    }
}

/// The four chips.
#[must_use]
pub fn chips(counts: &CompareCounts, pressed: Option<DifferenceKind>) -> Vec<ChipView> {
    let label = |kind: DifferenceKind| {
        let count = count_of_kind(counts, kind);
        match kind {
            DifferenceKind::Different => text::counts::different(count),
            DifferenceKind::OnlyLeft => text::counts::only_left(count),
            DifferenceKind::OnlyRight => text::counts::only_right(count),
        }
    };
    let identical = ChipView {
        kind: ChipKind::Identical,
        label: text::counts::identical(counts.identical),
        pressed: false,
        enabled: false,
    };
    std::iter::once(identical)
        .chain(KINDS.iter().map(|kind| ChipView {
            kind: ChipKind::from(*kind),
            label: label(*kind),
            pressed: pressed == Some(*kind),
            enabled: count_of_kind(counts, *kind) > 0,
        }))
        .collect()
}

/// Why a side's documents can't be changed, as the tooltip of a disabled button says it.
#[must_use]
pub fn why_text(side: &SideInfo) -> Option<String> {
    match side.read_only_why {
        Some(ReadOnlyWhy::ReadOnly) => Some(text::why::read_only(&side.connection_name)),
        Some(ReadOnlyWhy::View) => Some(text::why::view(&side.side.collection)),
        None => None,
    }
}

fn button(label: &str, hint: &str, to: Side, blocked: Option<&String>) -> WriteButton {
    WriteButton {
        label: label.to_owned(),
        hint: blocked.map_or_else(|| hint.to_owned(), Clone::clone),
        to,
        enabled: blocked.is_none(),
    }
}

/// Why the writes to a side are disabled now: a comparison runs, or the side can't be changed.
fn blocked_of(side: &SideInfo, running: bool) -> Option<String> {
    if running { Some(text::refusals::COMPARING.to_owned()) } else { why_text(side) }
}

/// **Make right like left…** and **Make left like right…**, when the comparison found a difference.
#[must_use]
pub fn bulk_buttons(counts: &CompareCounts, sides: Sides<'_>, running: bool) -> Vec<WriteButton> {
    if differences_of(counts) == 0 {
        return Vec::new();
    }
    vec![
        button(
            text::bulk::RIGHT_LIKE_LEFT,
            text::bulk::RIGHT_LIKE_LEFT_HINT,
            Side::Right,
            blocked_of(sides.right, running).as_ref(),
        ),
        button(
            text::bulk::LEFT_LIKE_RIGHT,
            text::bulk::LEFT_LIKE_RIGHT_HINT,
            Side::Left,
            blocked_of(sides.left, running).as_ref(),
        ),
    ]
}

/// *Showing the first 300 of 1,204; …* for the first kind that has more than the list shows.
#[must_use]
pub fn shown_line(result: &ShownResult) -> Option<String> {
    KINDS.iter().find_map(|kind| {
        let shown = result.entries.iter().filter(|entry| entry.kind() == *kind).count() as u64;
        let total = count_of_kind(&result.counts, *kind);
        (total > shown).then(|| text::bulk::shown(shown, total))
    })
}

fn row_buttons(kind: DifferenceKind, sides: Sides<'_>, running: bool) -> Vec<RowButton> {
    let (to_right, to_left) = (blocked_of(sides.right, running), blocked_of(sides.left, running));
    let (to_right, to_left) = (to_right.as_ref(), to_left.as_ref());
    let pairs = match kind {
        DifferenceKind::Different => [
            button(text::rows::TO_RIGHT, text::rows::REPLACE_RIGHT, Side::Right, to_right),
            button(text::rows::TO_LEFT, text::rows::REPLACE_LEFT, Side::Left, to_left),
        ],
        DifferenceKind::OnlyLeft => [
            button(text::rows::TO_RIGHT, text::rows::INSERT_RIGHT, Side::Right, to_right),
            button(text::rows::DELETE, text::rows::DELETE_LEFT, Side::Left, to_left),
        ],
        DifferenceKind::OnlyRight => [
            button(text::rows::DELETE, text::rows::DELETE_RIGHT, Side::Right, to_right),
            button(text::rows::TO_LEFT, text::rows::INSERT_LEFT, Side::Left, to_left),
        ],
    };
    pairs.into_iter().map(|button| RowButton { button, element: "compare.copy-document@table".to_owned() }).collect()
}

/// The rows of the list, of the kind of the chip pressed or of every kind.
#[must_use]
pub fn rows(result: &ShownResult, sides: Sides<'_>, pressed: Option<DifferenceKind>, running: bool) -> Vec<RowView> {
    result
        .entries
        .iter()
        .filter(|entry| pressed.is_none_or(|pressed| entry.kind() == pressed))
        .map(|entry| {
            let what = match entry {
                DetailEntry::Different { summary, .. } => summary.clone(),
                DetailEntry::OnlyLeft { preview, .. } | DetailEntry::OnlyRight { preview, .. } => preview.clone(),
            };
            RowView {
                kind: entry.kind(),
                kind_label: text::kind(entry.kind()).to_owned(),
                id: entry.id().clone(),
                id_text: formatted_value(entry.id(), Layout::OneLine, None),
                what,
                buttons: row_buttons(entry.kind(), sides, running),
            }
        })
        .collect()
}

/// The text of the list when it has no row: *No differences.* or *Nothing of this kind.*
#[must_use]
pub fn empty_text(result: &ShownResult, pressed: Option<DifferenceKind>) -> Option<String> {
    if differences_of(&result.counts) == 0 {
        return Some(text::states::NO_DIFFERENCES.to_owned());
    }
    match pressed {
        Some(pressed) if !result.entries.iter().any(|entry| entry.kind() == pressed) => {
            Some(text::states::NOTHING_OF_KIND.to_owned())
        }
        _ => None,
    }
}
