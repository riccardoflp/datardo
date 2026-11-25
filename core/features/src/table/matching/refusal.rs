//! Ported from `src/features/table/matching/refusal.ts`
//! Why a filter cannot be matched in the window (`table.match`): returned while the filter is made into a predicate,
//! and turned into the message the user reads under the condition.

use std::fmt;

/// A filter the matcher refuses, with the message for the user.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FilterRefusal {
    /// The message for the user.
    pub message: String,
}

impl fmt::Display for FilterRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FilterRefusal {}

/// Refuses the filter being made into a predicate: the TypeScript throws, the Rust returns the refusal as the error.
///
/// # Errors
/// Always: the refusal with the message.
pub fn refuse_filter<T>(message: &str) -> Result<T, FilterRefusal> {
    Err(FilterRefusal { message: message.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_with_the_message() {
        let refused: Result<(), FilterRefusal> = refuse_filter("$where can't be matched.");
        assert_eq!(refused.map_err(|refusal| refusal.to_string()), Err("$where can't be matched.".to_owned()));
    }
}
