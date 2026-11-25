//! Ported from `src/features/compare/text.ts`
//! The text of the compare area, word for word from its cards (R10.1).

use super::types::{DifferenceKind, Side};
use datardo_shared::text_units::group_thousands;

/// A count with a comma every three digits: `1,000,000`.
fn thousands(count: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let count = count as f64;
    group_thousands(count)
}

/// `1 document`, `3 documents`.
#[must_use]
pub fn documents_text(count: u64) -> String {
    format!("{} {}", thousands(count), if count == 1 { "document" } else { "documents" })
}

fn side_word(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
    }
}

fn other_word(side: Side) -> &'static str {
    match side {
        Side::Left => "right",
        Side::Right => "left",
    }
}

/// The commands of the area.
pub mod commands {
    /// `compare.show`.
    pub const SHOW: &str = "Compare with…";
}

/// The title of the page: `Compare: orders`, `Compare: orders ↔ orders_2023`.
#[must_use]
pub fn title(left: &str, right: Option<&str>) -> String {
    match right {
        Some(right) if right != left => format!("Compare: {left} ↔ {right}"),
        _ => format!("Compare: {left}"),
    }
}

/// The title of the plan that opens the page.
pub const OPEN_PLAN: &str = "Open the comparison of two collections";

/// The step that opens it.
#[must_use]
pub fn open_step(namespace: &str) -> String {
    format!("open the comparison of {namespace}")
}

/// The title of the plan that keeps the sides and options.
pub const KEEP_PLAN: &str = "Keep the sides and options of the comparison";

/// The step that keeps them.
#[must_use]
pub fn keep_step(title: &str) -> String {
    format!("keep the sides and options of {title} with its tab")
}

/// The words of the two sides.
pub mod sides {
    /// **Left**.
    pub const LEFT: &str = "Left";
    /// **Right**.
    pub const RIGHT: &str = "Right";
    /// **Connection**.
    pub const CONNECTION: &str = "Connection";
    /// **Database**.
    pub const DATABASE: &str = "Database";
    /// **Collection**.
    pub const COLLECTION: &str = "Collection";
    /// The note of a read-only connection.
    pub const READ_ONLY: &str = "read-only";
    /// The note of the left side's connection.
    pub const SAME_CONNECTION: &str = "same connection";
    /// The note of a view.
    pub const VIEW: &str = "view";
    /// The button that swaps the sides.
    pub const SWAP: &str = "⇄";
    /// Its tooltip.
    pub const SWAP_HINT: &str = "Swap the sides";
    /// While it swaps.
    pub const SWAPPING: &str = "Swapping the sides…";
    /// What **Collection** says when it has nothing to list.
    #[must_use]
    pub fn nothing_to_compare(connection: &str, database: &str) -> String {
        format!("{connection} › {database} has no other collection to compare with.")
    }
    /// A connection of the right side that could not connect.
    #[must_use]
    pub fn could_not_connect(connection: &str, message: &str) -> String {
        format!("Could not connect to {connection}: {message}")
    }
}

/// Why the documents of a side can't be changed.
pub mod why {
    /// A read-only connection.
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }
    /// A view.
    #[must_use]
    pub fn view(collection: &str) -> String {
        format!("{collection} is a view.")
    }
}

/// The words of the options.
pub mod options {
    /// **Filter**.
    pub const FILTER: &str = "Filter";
    /// Its placeholder.
    pub const FILTER_PLACEHOLDER: &str = "{ status: \"active\" }  —  documents compared on both sides";
    /// **Ignore**.
    pub const IGNORE: &str = "Ignore";
    /// Its placeholder.
    pub const IGNORE_PLACEHOLDER: &str = "updatedAt, __v";
    /// Its tooltip.
    pub const IGNORE_HINT: &str = "Fields left out of the comparison, separated by commas (address.zip, items.price…)";
    /// **Ignore field order**.
    pub const IGNORE_ORDER: &str = "Ignore field order";
    /// Its tooltip.
    pub const IGNORE_ORDER_HINT: &str = "Documents whose fields are the same in a different order are equal";
    /// **Compare numbers by value**.
    pub const NUMBERS_BY_VALUE: &str = "Compare numbers by value";
    /// Its tooltip.
    pub const NUMBERS_BY_VALUE_HINT: &str = "1 (int), 1.0 (double) and NumberLong(1) are equal";
    /// **Compare**.
    pub const COMPARE: &str = "Compare";
    /// Its tooltip.
    pub const COMPARE_HINT: &str = "Compare (Enter in the fields)";
    /// **Cancel**.
    pub const CANCEL: &str = "Cancel";
}

/// The words of the counts.
pub mod counts {
    use super::thousands;

    /// `5 identical`.
    #[must_use]
    pub fn identical(count: u64) -> String {
        format!("{} identical", thousands(count))
    }
    /// `5 different`.
    #[must_use]
    pub fn different(count: u64) -> String {
        format!("{} different", thousands(count))
    }
    /// `5 only left`.
    #[must_use]
    pub fn only_left(count: u64) -> String {
        format!("{} only left", thousands(count))
    }
    /// `5 only right`.
    #[must_use]
    pub fn only_right(count: u64) -> String {
        format!("{} only right", thousands(count))
    }
    /// `3 differences · 1.2 s`.
    #[must_use]
    pub fn differences(count: u64, seconds: &str) -> String {
        format!("{} {} · {seconds}", thousands(count), if count == 1 { "difference" } else { "differences" })
    }
    /// The collections are the same.
    #[must_use]
    pub fn same(seconds: &str) -> String {
        format!("The collections are the same · {seconds}")
    }
    /// The collections are the same for the filter.
    #[must_use]
    pub fn same_for_filter(seconds: &str) -> String {
        format!("The collections are the same for the filter · {seconds}")
    }
}

/// The words of the writes to a whole side.
pub mod bulk {
    use super::thousands;

    /// **Make right like left…**
    pub const RIGHT_LIKE_LEFT: &str = "Make right like left…";
    /// Its tooltip.
    pub const RIGHT_LIKE_LEFT_HINT: &str = "Insert the documents missing on the right, replace the different ones (and optionally delete those only on the right)";
    /// **Make left like right…**
    pub const LEFT_LIKE_RIGHT: &str = "Make left like right…";
    /// Its tooltip.
    pub const LEFT_LIKE_RIGHT_HINT: &str = "Insert the documents missing on the left, replace the different ones (and optionally delete those only on the left)";
    /// The line of a list that shows only the first differences.
    #[must_use]
    pub fn shown(shown: u64, total: u64) -> String {
        format!(
            "Showing the first {} of {}; the buttons above apply to all of them.",
            thousands(shown),
            thousands(total)
        )
    }
}

/// The name of a kind of difference.
#[must_use]
pub fn kind(kind: DifferenceKind) -> &'static str {
    match kind {
        DifferenceKind::Different => "Different",
        DifferenceKind::OnlyLeft => "Only left",
        DifferenceKind::OnlyRight => "Only right",
    }
}

/// The headers of the list.
pub mod list {
    /// **Kind**.
    pub const KIND: &str = "Kind";
    /// **_id**.
    pub const ID: &str = "_id";
    /// **What differs**.
    pub const WHAT: &str = "What differs";
    /// **Make alike**.
    pub const WRITE: &str = "Make alike";
}

/// The buttons of a row.
pub mod rows {
    /// **→ Right**.
    pub const TO_RIGHT: &str = "→ Right";
    /// **← Left**.
    pub const TO_LEFT: &str = "← Left";
    /// **Delete**.
    pub const DELETE: &str = "Delete";
    /// Tooltip.
    pub const REPLACE_RIGHT: &str = "Replace the right document with the left one";
    /// Tooltip.
    pub const REPLACE_LEFT: &str = "Replace the left document with the right one";
    /// Tooltip.
    pub const INSERT_RIGHT: &str = "Insert the document into the right collection";
    /// Tooltip.
    pub const INSERT_LEFT: &str = "Insert the document into the left collection";
    /// Tooltip.
    pub const DELETE_LEFT: &str = "Delete the document from the left collection";
    /// Tooltip.
    pub const DELETE_RIGHT: &str = "Delete the document from the right collection";
}

/// The words of the inspector.
pub mod inspector {
    use super::{Side, side_word};

    /// The header of the fields.
    pub const FIELD: &str = "field";
    /// The header of the left values.
    pub const LEFT: &str = "left";
    /// The header of the right values.
    pub const RIGHT: &str = "right";
    /// A missing field.
    pub const MISSING: &str = "—";
    /// Its tooltip.
    pub const MISSING_HINT: &str = "The field is missing";
    /// Documents that differ only in the order of their fields.
    pub const FIELD_ORDER: &str = "Same fields and values in a different order";
    /// **Open left**.
    pub const OPEN_LEFT: &str = "Open left";
    /// **Open right**.
    pub const OPEN_RIGHT: &str = "Open right";
    /// **Copy**.
    pub const COPY: &str = "Copy";
    /// A document missing on a side.
    #[must_use]
    pub fn missing_on(side: Side) -> String {
        format!("Missing on the {} side", side_word(side))
    }
    /// A document that is gone.
    pub const GONE: &str = "The document no longer exists.";
}

/// The states of the list.
pub mod states {
    /// No differences.
    pub const NO_DIFFERENCES: &str = "No differences.";
    /// Nothing of the kind chosen.
    pub const NOTHING_OF_KIND: &str = "Nothing of this kind.";
    /// The comparison was cancelled.
    pub const CANCELLED: &str = "Comparison cancelled.";
}

/// The words of `compare.read`.
pub mod read {
    /// A side with too many documents.
    #[must_use]
    pub fn too_many(collection: &str) -> String {
        format!("{collection} has more than 1,000,000 documents to compare: narrow them with a filter.")
    }
    /// The progress while the left side is read.
    #[must_use]
    pub fn reading_left(count: &str) -> String {
        format!("Reading the left side… {count} documents")
    }
    /// The progress while the right side is compared.
    #[must_use]
    pub fn comparing(right: &str, left: &str) -> String {
        format!("Comparing with the right side… {right} of {left}+ documents")
    }
    /// The progress while the differences are read again.
    #[must_use]
    pub fn details(left: &str, right: &str) -> String {
        format!("Reading the differences… ({left} left, {right} right documents)")
    }
}

/// The words of the writes.
pub mod writes {
    use super::{Side, documents_text, other_word, side_word, thousands};

    /// The title: `Make like left`.
    #[must_use]
    pub fn title(source: &str) -> String {
        format!("Make like {source}")
    }
    /// The question of one kind of write.
    #[must_use]
    pub fn one_question(to: Side, verb: &str, count: u64, place: &str) -> String {
        format!("Make {} like {}: {verb} {} in {place}?", side_word(to), other_word(to), documents_text(count))
    }
    /// How documents are written.
    pub const AS_WRITTEN: &str = "Documents are written as they are now on the other side.";
    /// The question of several kinds of writes.
    #[must_use]
    pub fn many_question(to: Side, place: &str) -> String {
        format!("Make {} like {} in {place}?", side_word(to), other_word(to))
    }
    /// What is copied: `insert 2 and replace 3 documents from the left side.`
    #[must_use]
    pub fn copies(parts: &str, count: u64, from: Side) -> String {
        format!("{parts} {} from the {} side.", if count == 1 { "document" } else { "documents" }, side_word(from))
    }
    /// What is deleted.
    #[must_use]
    pub fn deletes(count: u64, to: Side) -> String {
        format!("delete {} only on the {} side.", documents_text(count), side_word(to))
    }
    /// What can also be deleted.
    #[must_use]
    pub fn can_also_delete(count: u64, to: Side) -> String {
        format!("{} only on the {} side can also be deleted.", documents_text(count), side_word(to))
    }
    /// **Keep them**.
    pub const KEEP_THEM: &str = "Keep them";
    /// **Delete them**.
    pub const DELETE_THEM: &str = "Delete them";
    /// **Continue**.
    pub const NEXT: &str = "Continue";
    /// **Apply**.
    pub const APPLY: &str = "Apply";
    /// **Delete**.
    pub const DELETE: &str = "Delete";
    /// The notification once written.
    #[must_use]
    pub fn wrote(written: u64, deleted: u64, place: &str) -> String {
        if written > 0 && deleted > 0 {
            format!("Wrote {}, deleted {} in {place}.", documents_text(written), thousands(deleted))
        } else if written > 0 {
            format!("Wrote {} in {place}.", documents_text(written))
        } else if deleted > 0 {
            format!("Deleted {} in {place}.", thousands(deleted))
        } else {
            format!("Nothing changed in {place}.")
        }
    }
}

/// The refusals of the area.
pub mod refusals {
    /// A read-only connection.
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only. Its documents can't be changed.")
    }
    /// A view.
    #[must_use]
    pub fn view(collection: &str) -> String {
        format!("{collection} is a view. Its documents can't be changed.")
    }
    /// A comparison still running.
    pub const COMPARING: &str = "Wait for the comparison to finish.";
    /// Differences that are no longer those of the sides.
    pub const STALE: &str = "Nothing to change: compare again.";
}

/// The undo of the area.
pub mod undo {
    /// Nothing was written.
    pub const NOTHING_WRITTEN: &str = "Nothing is written, so there is nothing to undo.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_titles_counts_and_writes_of_the_cards() {
        assert_eq!(title("orders", None), "Compare: orders");
        assert_eq!(title("orders", Some("orders")), "Compare: orders");
        assert_eq!(title("orders", Some("orders_2023")), "Compare: orders ↔ orders_2023");
        assert_eq!(documents_text(1), "1 document");
        assert_eq!(counts::differences(1200, "1.2 s"), "1,200 differences · 1.2 s");
        assert_eq!(
            writes::one_question(Side::Right, "insert", 3, "Prod"),
            "Make right like left: insert 3 documents in Prod?"
        );
        assert_eq!(writes::wrote(1, 2, "Prod"), "Wrote 1 document, deleted 2 in Prod.");
        assert_eq!(writes::wrote(0, 0, "Prod"), "Nothing changed in Prod.");
        assert_eq!(inspector::missing_on(Side::Left), "Missing on the left side");
        assert_eq!(kind(DifferenceKind::OnlyRight), "Only right");
    }
}
