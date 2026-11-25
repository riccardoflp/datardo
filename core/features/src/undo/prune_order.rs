//! Ported from `src/features/undo/prune-order.ts`
//! Feature: undo.prune-order. Given the operations and the limits, which ones stay.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// A day, in milliseconds.
pub const DAY_MS: f64 = 86_400_000.0;

/// What the walk needs of an operation (`Sized` in the TypeScript): when it was recorded and the bytes of its file (0
/// once undone).
pub trait SizedOperation {
    /// When it was recorded, in milliseconds since 1970.
    fn time(&self) -> f64;
    /// The bytes of its file.
    fn size(&self) -> f64;
}

/// The limits of the undo history, as `undo.limits` reads them from the settings.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PruneLimits {
    /// The most bytes kept.
    pub max_bytes: f64,
    /// The most days kept.
    pub max_days: f64,
    /// The most operations kept.
    pub max_entries: f64,
}

/// Feature: undo.prune-order. Walks the operations from the newest to the oldest, in the order given: one larger than
/// `max_bytes` alone is dropped and the walk goes on; the first too old, beyond `max_entries` or that does not fit
/// stops the walk, and it and every older one are dropped, even one that would still fit.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn kept_operations<T: SizedOperation + Clone>(operations: &[T], now: f64, limits: &PruneLimits) -> Vec<T> {
    let cutoff = now - limits.max_days * DAY_MS;
    let mut kept: Vec<T> = Vec::new();
    let mut bytes = 0.0;
    for operation in operations {
        if operation.size() > limits.max_bytes {
            continue;
        }
        let too_old = operation.time().partial_cmp(&cutoff) != Some(Ordering::Greater);
        if too_old || kept.len() as f64 >= limits.max_entries || bytes + operation.size() > limits.max_bytes {
            break;
        }
        bytes += operation.size();
        kept.push(operation.clone());
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_800_000_000_000.0;
    const KILOBYTE: f64 = 1024.0;
    /// `megabyte` of `src/features/undo/types.ts`.
    const MEGABYTE: f64 = 1024.0 * 1024.0;

    #[derive(Clone, PartialEq, Debug)]
    struct Operation {
        time: f64,
        size: f64,
    }

    impl SizedOperation for Operation {
        fn time(&self) -> f64 {
            self.time
        }
        fn size(&self) -> f64 {
            self.size
        }
    }

    fn sized(size: f64, age: f64) -> Operation {
        Operation { time: NOW - age, size }
    }

    fn defaults() -> PruneLimits {
        PruneLimits { max_bytes: 100.0 * MEGABYTE, max_days: 7.0, max_entries: 200.0 }
    }

    mod undo_prune_order {
        use super::*;

        #[test]
        fn keeps_the_newest_200_of_250_operations_of_100_kb_in_the_last_3_days() {
            let operations: Vec<Operation> =
                (0..250).map(|index| sized(100.0 * KILOBYTE, f64::from(index) * 1000.0)).collect();
            assert_eq!(kept_operations(&operations, NOW, &defaults()), operations[..200]);
        }

        #[test]
        fn keeps_60_mb_and_30_mb_the_20_mb_one_stops_the_walk_and_the_1_kb_one_goes_with_it() {
            let operations = [
                sized(60.0 * MEGABYTE, 1000.0),
                sized(30.0 * MEGABYTE, 1000.0),
                sized(20.0 * MEGABYTE, 1000.0),
                sized(KILOBYTE, 1000.0),
            ];
            assert_eq!(kept_operations(&operations, NOW, &defaults()), operations[..2]);
        }

        #[test]
        fn keeps_the_first_only_of_1_day_8_days_and_2_days_old_the_clock_was_changed() {
            let operations = [sized(KILOBYTE, DAY_MS), sized(KILOBYTE, 8.0 * DAY_MS), sized(KILOBYTE, 2.0 * DAY_MS)];
            assert_eq!(kept_operations(&operations, NOW, &defaults()), operations[..1]);
        }

        #[test]
        fn drops_alone_a_new_operation_of_2_mb_with_a_limit_of_1_mb_and_keeps_the_ten_of_10_kb() {
            let mut operations = vec![sized(2.0 * MEGABYTE, 1000.0)];
            operations.extend((0..10).map(|_| sized(10.0 * KILOBYTE, 1000.0)));
            let limits = PruneLimits { max_bytes: MEGABYTE, ..defaults() };
            assert_eq!(kept_operations(&operations, NOW, &limits), operations[1..]);
        }

        #[test]
        fn keeps_none_with_max_days_0_the_time_of_a_new_one_is_not_after_now() {
            let limits = PruneLimits { max_days: 0.0, ..defaults() };
            assert!(kept_operations(&[sized(KILOBYTE, 0.0)], NOW, &limits).is_empty());
        }

        #[test]
        fn keeps_none_with_max_entries_0() {
            let limits = PruneLimits { max_entries: 0.0, ..defaults() };
            assert!(kept_operations(&[sized(KILOBYTE, 1000.0)], NOW, &limits).is_empty());
        }
    }
}
