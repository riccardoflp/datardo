//! Ported from `src/features/advisor/parts/words.ts`
//! How the Index advisor writes durations, how long ago, sizes and the label of an index (`advisor.show`, "Times and
//! durations"), and the controls its page returns.

use crate::advisor::text;
use crate::advisor::types::AdvisorIndex;
use crate::monitor::types::index_key_text;
use datardo_shared::js::{math_max, math_round, to_fixed};
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};

/// A duration: whole seconds from 10,000 ms (`12 s`), seconds with one decimal from 1,000 ms (`4.2 s`), else `350 ms`.
#[must_use]
pub fn duration_text(milliseconds: f64) -> String {
    if milliseconds >= 10_000.0 {
        return format!("{} s", group_thousands(math_round(milliseconds / 1000.0)));
    }
    if milliseconds >= 1000.0 {
        return format!("{} s", to_fixed(milliseconds / 1000.0, 1));
    }
    format!("{} ms", group_thousands(math_round(milliseconds)))
}

/// A whole count of a rounded number of units, as the texts take it.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a whole count, at least 1")]
fn whole(count: f64) -> u64 {
    math_round(count) as u64
}

/// How long ago: *a minute ago* under 90 seconds, then minutes under 90 minutes, hours under 36 hours, then days.
#[must_use]
pub fn ago_text(milliseconds: f64) -> String {
    let seconds = math_max(0.0, milliseconds) / 1000.0;
    if seconds < 90.0 {
        return text::ago::MINUTE.to_owned();
    }
    if seconds < 90.0 * 60.0 {
        return text::ago::minutes(whole(seconds / 60.0));
    }
    if seconds < 36.0 * 3600.0 {
        return text::ago::hours(whole(seconds / 3600.0));
    }
    text::ago::days(whole(seconds / 86_400.0))
}

/// The marks of an index that apply: `unique · sparse · partial · collation fr · hidden`.
#[must_use]
pub fn index_marks(index: &AdvisorIndex) -> String {
    let marks = [
        index.unique.then(|| "unique".to_owned()),
        index.sparse.then(|| "sparse".to_owned()),
        index.partial_filter_expression.as_ref().map(|_| "partial".to_owned()),
        index.collation.as_ref().map(|collation| format!("collation {collation}")),
        index.hidden.then(|| "hidden".to_owned()),
    ];
    marks.into_iter().flatten().filter(|mark| !mark.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// An index as the page names it: `status_1_createdAt_-1 { status: 1, createdAt: -1 }`.
#[must_use]
pub fn index_label(index: &AdvisorIndex) -> String {
    format!("{} {}", index.name, index_key_text(&index.key))
}

/// A control of the page: a feature it starts, a text it copies, or a list it shows whole or in part.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AdvisorControl {
    /// A control that starts a feature.
    Start {
        /// Its text.
        label: String,
        /// The control's identifier, written whole, when the card of the feature it starts lists its place here.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// The feature it starts.
        feature: String,
        /// What the feature is started on.
        target: Target,
        /// What the feature is started with.
        args: Json,
        /// Its tooltip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        /// Whether it can be clicked.
        enabled: bool,
    },
    /// A control that copies a text.
    Copy {
        /// Its text.
        label: String,
        /// Its tooltip.
        tooltip: String,
        /// The text it copies.
        text: String,
    },
    /// A control that shows a list whole or in part.
    Toggle {
        /// Its text.
        label: String,
        /// The advice whose list it shows.
        advice: String,
    },
}

/// What a control that starts a feature is given.
#[derive(Clone, PartialEq, Debug)]
pub struct StartGiven {
    /// Its text.
    pub label: String,
    /// The control's identifier, written whole by its caller.
    pub element: Option<String>,
    /// The feature it starts.
    pub feature: String,
    /// What the feature is started on.
    pub target: Target,
    /// What the feature is started with.
    pub args: Json,
    /// Its tooltip.
    pub tooltip: Option<String>,
    /// On a read-only connection: disabled, with *The connection is read-only* as tooltip.
    pub read_only: bool,
}

/// A control that starts a feature.
#[must_use]
pub fn start_control(given: StartGiven) -> AdvisorControl {
    let tooltip = if given.read_only { Some(text::READ_ONLY_TOOLTIP.to_owned()) } else { given.tooltip };
    AdvisorControl::Start {
        label: given.label,
        element: given.element,
        feature: given.feature,
        target: given.target,
        args: given.args,
        tooltip,
        enabled: !given.read_only,
    }
}

#[cfg(test)]
mod tests {
    //! The test of `test/unit/advisor/show.test.ts` whose subject is these words.

    mod advisor_show {
        use super::super::*;

        const DAY: f64 = 86_400_000.0;

        #[test]
        fn durations_and_how_long_ago_are_written_as_the_card_says() {
            assert_eq!(
                [duration_text(12_400.0), duration_text(4200.0), duration_text(350.0)],
                ["12 s", "4.2 s", "350 ms"]
            );
            assert_eq!(
                [ago_text(80_000.0), ago_text(12.0 * 60_000.0), ago_text(3.0 * 3_600_000.0), ago_text(12.0 * DAY)],
                ["a minute ago", "12 minutes ago", "3 hours ago", "12 days ago"]
            );
        }
    }
}
