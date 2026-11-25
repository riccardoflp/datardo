//! Ported from `src/features/connection/parts/exclusion-text.ts`
//! What the files of connections say of the exclusions from searches (`tree.excluded`), word for word as the cards
//! write it (R10.1): the detail of an item to import (`connection.import`) and the notes of an export that leaves them
//! out (`connection.write-file`).

use super::color_text::color_counts_of;

/// The text of the exclusions in the files of connections (`exclusionText` of the TypeScript core).
#[allow(clippy::module_inception)]
pub mod exclusion_text {
    /// A connection excluded from searches.
    pub const EXCLUDED: &str = "excluded from searches";
    /// The note of an export to Compass.
    pub const COMPASS_LEFT_OUT: &str = "exclusions from searches were left out (Compass doesn't have them)";
    /// The note of an export to a list.
    pub const LIST_LEFT_OUT: &str = "exclusions from searches were left out";

    /// How many databases or collections are excluded.
    #[must_use]
    pub fn count(count: usize) -> String {
        if count == 1 {
            "1 database or collection excluded from searches".to_owned()
        } else {
            format!("{count} databases or collections excluded from searches")
        }
    }
}

/// What Datardo keeps beside a connection: how many colors of databases and collections, and its exclusions.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Organized {
    /// How many colors of databases.
    pub database_colors: usize,
    /// How many colors of collections.
    pub collection_colors: usize,
    /// Whether it is excluded from searches.
    pub excluded: bool,
    /// How many of its databases and collections are excluded.
    pub exclusions: usize,
}

/// Whether a connection of a file has anything excluded from searches: itself, or some of its databases and
/// collections.
#[must_use]
pub fn has_exclusions(connection: &Organized) -> bool {
    connection.excluded || connection.exclusions > 0
}

/// What the detail of an item says: **excluded from searches**, **2 databases or collections excluded from
/// searches**.
#[must_use]
pub fn exclusion_counts_of(connection: &Organized) -> Vec<String> {
    let mut counts = Vec::new();
    if connection.excluded {
        counts.push(exclusion_text::EXCLUDED.to_owned());
    }
    if connection.exclusions != 0 {
        counts.push(exclusion_text::count(connection.exclusions));
    }
    counts
}

/// What the detail of an item says of what Datardo keeps beside the connection: its colors of databases and
/// collections, then its exclusions from searches.
#[must_use]
pub fn organize_counts_of(connection: &Organized) -> Vec<String> {
    let mut counts = color_counts_of(connection.database_colors, connection.collection_colors);
    counts.extend(exclusion_counts_of(connection));
    counts
}
