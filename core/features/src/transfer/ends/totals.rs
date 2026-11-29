//! Ported from `src/features/transfer/ends/totals.ts`
//! What the runner counted of a plan with fed steps (`FedTotals`), as the messages that end it say it: the seconds,
//! the counts of all its steps together, and the sentences that follow the first.

use datardo_shared::feed::FedTotals;
use datardo_shared::js::to_fixed;

/// The seconds a plan took, with one decimal: `1.2`.
#[must_use]
pub fn seconds_of(totals: &FedTotals) -> String {
    to_fixed(totals.milliseconds / 1000.0, 1)
}

/// The counts of all the fed steps together (`FedStepTotals` without its database and collection).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Summed {
    /// The documents the feeds gave.
    pub read: u64,
    /// The documents inserted.
    pub inserted: u64,
    /// Refused because their `_id` already existed.
    pub duplicates: u64,
    /// Refused for any other reason.
    pub failed: u64,
    /// The message of the first document refused, duplicates included.
    pub first_error: Option<String>,
    /// The message of the first document refused for another reason than its `_id`.
    pub first_other_error: Option<String>,
}

/// The counts of all the fed steps together.
#[must_use]
pub fn summed(totals: &FedTotals) -> Summed {
    let steps = &totals.steps;
    Summed {
        read: steps.iter().map(|each| each.read).sum(),
        inserted: steps.iter().map(|each| each.inserted).sum(),
        duplicates: steps.iter().map(|each| each.duplicates).sum(),
        failed: steps.iter().map(|each| each.failed).sum(),
        first_error: steps.iter().find_map(|each| each.first_error.clone()),
        first_other_error: steps.iter().find_map(|each| each.first_other_error.clone()),
    }
}

/// A message made of its sentences: the first as it is, each other one ended with a full stop.
#[must_use]
pub fn sentences(first: &str, more: &[String]) -> String {
    std::iter::once(first.to_owned())
        .chain(more.iter().map(|each| if each.ends_with('.') { each.clone() } else { format!("{each}.") }))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::feed::{FedEnd, FedIndexes, FedStepTotals};

    fn step(read: u64, inserted: u64, first_error: Option<&str>) -> FedStepTotals {
        FedStepTotals {
            database: "shop".to_owned(),
            collection: "orders".to_owned(),
            read,
            inserted,
            duplicates: read - inserted,
            failed: 0,
            first_error: first_error.map(str::to_owned),
            first_other_error: None,
        }
    }

    #[test]
    fn sums_the_steps_and_says_the_seconds_with_one_decimal() {
        let totals = FedTotals {
            milliseconds: 1250.0,
            steps: vec![step(3, 3, None), step(2, 1, Some("E11000"))],
            indexes: FedIndexes::default(),
            ended: FedEnd::Done,
            error: None,
            recorded: 0,
            not_recorded: None,
            failed_groups: Vec::new(),
        };
        assert_eq!(seconds_of(&totals), "1.3");
        let all = summed(&totals);
        assert_eq!((all.read, all.inserted, all.duplicates, all.failed), (5, 4, 1, 0));
        assert_eq!(all.first_error.as_deref(), Some("E11000"));
        assert_eq!(all.first_other_error, None);
    }

    #[test]
    fn ends_each_sentence_after_the_first_with_a_full_stop() {
        assert_eq!(sentences("Done", &["one".to_owned(), "two.".to_owned()]), "Done one. two.");
    }
}
