//! Ported from `src/features/monitor/parts/intervals.ts`
//! The choices of the toolbars of the Monitor page that its tab keeps (`parts/choices.ts`): the intervals of **Auto**
//! (`monitor.show`) and of **Since**, and **By query** or **All** (`monitor.slow-queries`). Here, apart from the
//! Views that show them, so that what a tab keeps reads them without reading the Views.

use serde::{Deserialize, Serialize};

/// An interval of **Auto**, in seconds: one of [`AUTO_INTERVALS`].
pub type AutoInterval = u32;

/// The intervals of **Auto**, in seconds; 0 is **Off**.
pub const AUTO_INTERVALS: [AutoInterval; 4] = [0, 2, 5, 15];

/// **Auto** to start with: 5 s.
pub const DEFAULT_AUTO: AutoInterval = 5;

/// A choice of **Since**, in minutes: one of [`SINCE_CHOICES`].
pub type SinceMinutes = u32;

/// The choices of **Since**, in minutes, in their order; 0 is **All**.
pub const SINCE_CHOICES: [SinceMinutes; 4] = [15, 60, 1440, 0];

/// **Since** to start with: 1 hour.
pub const FIRST_SINCE: SinceMinutes = 60;

/// **By query** or **All**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Grouping {
    /// **By query**.
    ByQuery,
    /// **All**.
    All,
}
