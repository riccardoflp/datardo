//! Ported from `src/features/compare/text.ts`
//! The text of the compare area, word for word from its cards (R10.1).

use super::types::Side;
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
    /// The note of a view.
    pub const VIEW: &str = "view";
    /// While it swaps.
    pub const SWAPPING: &str = "Swapping the sides…";
    /// A connection of the right side that could not connect.
    #[must_use]
    pub fn could_not_connect(connection: &str, message: &str) -> String {
        format!("Could not connect to {connection}: {message}")
    }
}

/// The words of the writes to a whole side.
pub mod bulk {

    /// **Make right like left…**
    pub const RIGHT_LIKE_LEFT: &str = "Make right like left…";
    /// **Make left like right…**
    pub const LEFT_LIKE_RIGHT: &str = "Make left like right…";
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

/// The words of the inspector.
pub mod inspector {

    /// A document that is gone.
    pub const GONE: &str = "The document no longer exists.";
}

/// The states of the list.
pub mod states {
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
        assert_eq!(
            writes::one_question(Side::Right, "insert", 3, "Prod"),
            "Make right like left: insert 3 documents in Prod?"
        );
        assert_eq!(writes::wrote(1, 2, "Prod"), "Wrote 1 document, deleted 2 in Prod.");
        assert_eq!(writes::wrote(0, 0, "Prod"), "Nothing changed in Prod.");
    }
}
