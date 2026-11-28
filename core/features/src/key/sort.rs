//! Ported from `src/features/key/sort.ts`
//! Feature: key.sort
//!
//! Orders the rows of the keys tab by a column. Keys arrive in scan order, so a sort is always among the keys loaded
//! so far: nothing but the loaded rows is ever sorted.

use super::types::{KeyName, KeyType};
use datardo_shared::js::utf16_cmp;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A column of the keys tab a sort can use.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SortColumn {
    Key,
    Type,
    Expiry,
    Size,
}

/// The direction of a sort.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// How the rows are sorted, by a column and a direction; scan order is `None` (the TypeScript's `KeySort` is this or
/// `undefined`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct KeySort {
    /// The column.
    pub column: SortColumn,
    /// The direction.
    pub direction: SortDirection,
}

/// A row loaded, with what `key.details` read of it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SortableRow {
    /// The key's name.
    pub name: KeyName,
    /// Its type, once read.
    pub type_: Option<KeyType>,
    /// The date of expiry in milliseconds; `Some(None)` for a persistent key; `None` while not read.
    pub expires_at: Option<Option<f64>>,
    /// The bytes `MEMORY USAGE` answered; `None` while not read or when the server does not say.
    pub size: Option<f64>,
    /// Whether the row is marked **gone**.
    pub gone: Option<bool>,
}

impl AsRef<SortableRow> for SortableRow {
    fn as_ref(&self) -> &SortableRow {
        self
    }
}

/// The commands of a pipeline that reads the details of every loaded key for a sort (Datardo's choice).
pub const SORT_PIPELINE: usize = 500;

/// Bytes compared one by one, so that `Z` (5a) comes before `a` (61).
#[must_use]
pub fn compare_bytes(one: &[u8], other: &[u8]) -> Ordering {
    one.cmp(other)
}

fn compare_types(one: &SortableRow, other: &SortableRow) -> Ordering {
    let a = one.type_.as_deref().unwrap_or("");
    let b = other.type_.as_deref().unwrap_or("");
    then_by_name(utf16_cmp(a, b), one, other)
}

fn then_by_name(by_type: Ordering, one: &SortableRow, other: &SortableRow) -> Ordering {
    by_type.then_with(|| compare_bytes(one.name.as_slice(), other.name.as_slice()))
}

/// Expiry: persistent keys after every date when ascending, before every date when descending.
fn expiry_rank(row: &SortableRow) -> f64 {
    row.expires_at.flatten().unwrap_or(f64::MAX)
}

/// Two numbers as the difference of a comparator orders them: a difference that is `NaN` is a tie.
fn by_difference(difference: f64) -> Ordering {
    difference.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

fn compare_by(column: SortColumn, one: &SortableRow, other: &SortableRow) -> Ordering {
    match column {
        SortColumn::Key => compare_bytes(one.name.as_slice(), other.name.as_slice()),
        SortColumn::Type => compare_types(one, other),
        SortColumn::Expiry => by_difference(expiry_rank(one) - expiry_rank(other)),
        SortColumn::Size => by_difference(one.size.unwrap_or(0.0) - other.size.unwrap_or(0.0)),
    }
}

/// Rows that sort after the others in either direction: gone, and those whose detail was not read or not given.
fn is_last(row: &SortableRow, column: SortColumn) -> bool {
    row.gone == Some(true)
        || (column == SortColumn::Size && row.size.is_none())
        || (column == SortColumn::Expiry && row.expires_at.is_none())
}

/// Feature: key.sort — the rows in order: in the order they arrived with no column; otherwise by the column, rows
/// marked **gone** last in either direction, equal rows in their order of arrival.
#[must_use]
pub fn sorted_keys<Row: AsRef<SortableRow> + Clone>(
    rows: &[Row],
    column: Option<SortColumn>,
    direction: SortDirection,
) -> Vec<Row> {
    let Some(column) = column else {
        return rows.to_vec();
    };
    let mut sorted = rows.to_vec();
    // A stable sort keeps equal rows in their order of arrival.
    sorted.sort_by(|one, other| {
        let (one, other) = (one.as_ref(), other.as_ref());
        is_last(one, column).cmp(&is_last(other, column)).then_with(|| {
            let by = compare_by(column, one, other);
            if direction == SortDirection::Ascending { by } else { by.reverse() }
        })
    });
    sorted
}

/// A click on a header: ascending, descending, then scan order again.
#[must_use]
pub fn sort_after_click(sort: Option<KeySort>, column: SortColumn) -> Option<KeySort> {
    match sort {
        Some(KeySort { column: sorted, direction }) if sorted == column => {
            (direction == SortDirection::Ascending).then_some(KeySort { column, direction: SortDirection::Descending })
        }
        _ => Some(KeySort { column, direction: SortDirection::Ascending }),
    }
}

/// The loaded keys whose details a sort by **Expiry** or **Size** still needs, in pipelines of 500 commands.
#[must_use]
pub fn details_to_read<Row: AsRef<SortableRow> + Clone>(rows: &[Row], column: SortColumn) -> Vec<Vec<Row>> {
    if !matches!(column, SortColumn::Expiry | SortColumn::Size) {
        return vec![];
    }
    let unread: Vec<Row> = rows
        .iter()
        .filter(|row| {
            let row = (*row).as_ref();
            row.gone != Some(true) && (row.expires_at.is_none() || row.size.is_none())
        })
        .cloned()
        .collect();
    unread.chunks(SORT_PIPELINE / 2).map(<[Row]>::to_vec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::testing::name;
    use datardo_shared::js::text_decode;

    const NOW: f64 = 1_763_400_000_000.0;

    fn row(key: &str, type_: Option<&str>, size: Option<f64>, expires_at: Option<Option<f64>>) -> SortableRow {
        SortableRow { name: name(key), type_: type_.map(str::to_owned), expires_at, size, gone: None }
    }

    fn arrived() -> Vec<SortableRow> {
        vec![
            row("b", Some("string"), Some(2048.0), Some(None)),
            row("a", Some("hash"), Some(1024.0), Some(Some(NOW + 300_000.0))),
            row("C", Some("hash"), Some(3072.0), Some(Some(NOW + 60_000.0))),
        ]
    }

    fn names(rows: &[SortableRow]) -> Vec<String> {
        rows.iter().map(|row| text_decode(row.name.as_slice())).collect()
    }

    fn sort(column: SortColumn, direction: SortDirection) -> Option<KeySort> {
        Some(KeySort { column, direction })
    }

    mod key_sort {
        use super::*;

        #[test]
        fn sorts_by_each_column_and_direction() {
            let cases = [
                (None, SortDirection::Ascending, ["b", "a", "C"]),
                (Some(SortColumn::Key), SortDirection::Ascending, ["C", "a", "b"]),
                (Some(SortColumn::Type), SortDirection::Ascending, ["C", "a", "b"]),
                (Some(SortColumn::Expiry), SortDirection::Ascending, ["C", "a", "b"]),
                (Some(SortColumn::Expiry), SortDirection::Descending, ["b", "a", "C"]),
                (Some(SortColumn::Size), SortDirection::Descending, ["C", "b", "a"]),
            ];
            for (column, direction, expected) in cases {
                assert_eq!(names(&sorted_keys(&arrived(), column, direction)), expected, "{column:?} {direction:?}");
            }
        }

        #[test]
        fn puts_the_rows_back_in_the_order_they_arrived_on_the_third_click_on_the_key_header() {
            let first = sort_after_click(None, SortColumn::Key);
            let second = sort_after_click(first, SortColumn::Key);
            let third = sort_after_click(second, SortColumn::Key);
            assert_eq!(
                [first, second, third],
                [
                    sort(SortColumn::Key, SortDirection::Ascending),
                    sort(SortColumn::Key, SortDirection::Descending),
                    None
                ]
            );
            let column = third.map(|sort| sort.column);
            assert_eq!(names(&sorted_keys(&arrived(), column, SortDirection::Ascending)), ["b", "a", "C"]);
        }

        #[test]
        fn reads_the_size_of_800_keys_not_read_yet_in_pipelines_of_500_commands() {
            let rows: Vec<SortableRow> = (0..800).map(|index| row(&format!("k{index}"), None, None, None)).collect();
            let batches = details_to_read(&rows, SortColumn::Size);
            assert_eq!(batches.iter().map(|batch| batch.len() * 2).collect::<Vec<_>>(), [500, 500, 500, 100]);
            assert!(details_to_read(&arrived(), SortColumn::Size).is_empty());
            assert!(details_to_read(&rows, SortColumn::Key).is_empty());
        }

        #[test]
        fn puts_the_keys_scan_more_brings_in_their_place_in_the_order() {
            let mut rows = arrived();
            rows.push(row("aa", Some("set"), None, None));
            assert_eq!(
                names(&sorted_keys(&rows, Some(SortColumn::Key), SortDirection::Ascending)),
                ["C", "a", "aa", "b"]
            );
        }

        #[test]
        fn puts_rows_marked_gone_last_in_either_direction_and_keeps_equal_rows_in_their_order_of_arrival() {
            let gone = SortableRow { name: name("0"), gone: Some(true), ..SortableRow::default() };
            let mut rows = vec![gone];
            rows.extend(arrived());
            assert_eq!(
                names(&sorted_keys(&rows, Some(SortColumn::Key), SortDirection::Ascending)),
                ["C", "a", "b", "0"]
            );
            assert_eq!(
                names(&sorted_keys(&rows, Some(SortColumn::Key), SortDirection::Descending)),
                ["b", "a", "C", "0"]
            );
            let [b, a, _] = <[SortableRow; 3]>::try_from(arrived()).unwrap();
            let twin = SortableRow { name: name("z"), ..a.clone() };
            assert_eq!(
                names(&sorted_keys(&[a, twin, b], Some(SortColumn::Type), SortDirection::Ascending)),
                ["a", "z", "b"]
            );
        }

        #[test]
        fn puts_keys_without_a_size_last() {
            let mut rows = vec![row("u", Some("string"), None, None)];
            rows.extend(arrived());
            assert_eq!(
                names(&sorted_keys(&rows, Some(SortColumn::Size), SortDirection::Ascending)),
                ["a", "b", "C", "u"]
            );
            assert_eq!(
                names(&sorted_keys(&rows, Some(SortColumn::Size), SortDirection::Descending)),
                ["C", "b", "a", "u"]
            );
        }
    }
}
