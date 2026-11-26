//! Ported from `src/features/structure/text.ts`
//! The text of the structure area (R10.1): the words of the cards of docs/features/structure.md, word for word, and
//! Mongoster's own where a card keeps them (its summaries, its notes, its script). Datardo is said where Mongoster said
//! Mongoster, and sentence case where it had title case.

use super::model::values::plural;
use super::types::{CollectionType, DifferenceKind, StructureObject};
use datardo_shared::text_units::group_thousands;

/// The name of a type of collection in a sentence.
#[must_use]
pub fn type_name(r#type: CollectionType) -> &'static str {
    match r#type {
        CollectionType::Collection => "collection",
        CollectionType::View => "view",
        CollectionType::Timeseries => "time series collection",
    }
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| format!("{}{}", first.to_uppercase(), characters.as_str()))
}

fn thousands(count: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let count = count as f64;
    group_thousands(count)
}

/// The summaries of the differences.
pub mod summaries {
    use super::{CollectionType, capitalized, plural, type_name};

    /// `Collection missing on the right, with 2 indexes`.
    #[must_use]
    pub fn missing_on_right(r#type: CollectionType, indexes: u64) -> String {
        let with = if indexes > 0 { format!(", with {}", plural(indexes, "index")) } else { String::new() };
        format!("{} missing on the right{with}", capitalized(type_name(r#type)))
    }

    /// `View missing on the right (on orders)`.
    #[must_use]
    pub fn view_missing_on_right(on: &str) -> String {
        format!("View missing on the right (on {on})")
    }

    /// `Collection only on the right`.
    #[must_use]
    pub fn only_on_right(r#type: CollectionType) -> String {
        format!("{} only on the right", capitalized(type_name(r#type)))
    }

    /// `A collection on the left, a view on the right`.
    #[must_use]
    pub fn other_type(left: CollectionType, right: CollectionType) -> String {
        format!("A {} on the left, a {} on the right", type_name(left), type_name(right))
    }

    /// `View on orders`.
    #[must_use]
    pub fn view_on(on: &str) -> String {
        format!("View on {on}")
    }

    /// `Same options: capped, size`, or `Same options (none)`.
    #[must_use]
    pub fn same_options(names: &[String]) -> String {
        if names.is_empty() { "Same options (none)".to_owned() } else { format!("Same options: {}", names.join(", ")) }
    }

    /// `Different validator, capped`.
    #[must_use]
    pub fn different(names: &[String]) -> String {
        format!("Different {}", names.join(", "))
    }

    /// `Missing on the right: { status: 1 }`.
    #[must_use]
    pub fn index_missing(keys: &str) -> String {
        format!("Missing on the right: {keys}")
    }

    /// `Only on the right: { old: 1 }`.
    #[must_use]
    pub fn index_only_right(keys: &str) -> String {
        format!("Only on the right: {keys}")
    }

    /// `Same keys { a: 1 }, named a_idx on the right; different unique`.
    #[must_use]
    pub fn same_keys_other_name(keys: &str, right_name: &str, others: &[String]) -> String {
        let different = if others.is_empty() { String::new() } else { format!("; different {}", others.join(", ")) };
        format!("Same keys {keys}, named {right_name} on the right{different}")
    }

    /// `Same name, different keys: … on the left, … on the right`.
    #[must_use]
    pub fn same_name_other_keys(left: &str, right: &str) -> String {
        format!("Same name, different keys: {left} on the left, {right} on the right")
    }

    /// `Missing on the right (search)`.
    #[must_use]
    pub fn search_missing(r#type: &str) -> String {
        format!("Missing on the right ({type})")
    }

    /// `Only on the right (vectorSearch)`.
    #[must_use]
    pub fn search_only_right(r#type: &str) -> String {
        format!("Only on the right ({type})")
    }

    /// A search index of another definition.
    pub const SEARCH_DEFINITION: &str = "Different definition";

    /// `search on the left, vectorSearch on the right`.
    #[must_use]
    pub fn search_types(left: &str, right: &str) -> String {
        format!("{left} on the left, {right} on the right")
    }

    /// `Sharded on the left by { a: 1 }, not on the right`.
    #[must_use]
    pub fn sharded_left(key: &str) -> String {
        format!("Sharded on the left by {key}, not on the right")
    }

    /// `Sharded on the right by { a: 1 }, not on the left`.
    #[must_use]
    pub fn sharded_right(key: &str) -> String {
        format!("Sharded on the right by {key}, not on the left")
    }

    /// `Shard key { a: 1 } on the left, { b: 1 } on the right`.
    #[must_use]
    pub fn shard_keys(left: &str, right: &str) -> String {
        format!("Shard key {left} on the left, {right} on the right")
    }
}

/// The notes of the steps, said above their commands in the script.
pub mod step_notes {
    use super::{CollectionType, type_name};

    /// A collection dropped.
    pub const DOCUMENTS_DELETED: &str = "Its documents and indexes are deleted.";

    /// `The view is dropped and created again as a collection.`
    #[must_use]
    pub fn recreated(right: CollectionType, left: CollectionType) -> String {
        let deleted = if right == CollectionType::View { "" } else { ": its documents are deleted" };
        format!("The {} is dropped and created again as a {}{deleted}.", type_name(right), type_name(left))
    }

    /// A view of another collation.
    pub const VIEW_COLLATION: &str = "A view's collation can't be changed: the view is dropped and created again.";

    /// Time series options that cannot change.
    pub const TIMESERIES: &str = "The time series options (other than a coarser granularity) can't be changed: create the collection again and copy its documents.";

    /// `convertToCapped`.
    pub const CONVERT_TO_CAPPED: &str = "convertToCapped rewrites the collection: the oldest documents beyond the size are lost, and its indexes other than _id are dropped.";

    /// A capped collection on the right only.
    pub const UNCAPPED: &str = "A capped collection can't be made uncapped: create it again and copy its documents.";

    /// Another default collation.
    pub const COLLATION: &str = "The default collation of a collection can't be changed: create it again with the collation and copy its documents.";

    /// Clustered on one side only.
    pub const CLUSTERED: &str =
        "A collection can't become clustered or stop being clustered: create it again and copy its documents.";

    /// `MongoDB can't change unique of an index: …`.
    #[must_use]
    pub fn rebuilt(what: &[String]) -> String {
        format!(
            "MongoDB can't change {} of an index: it is dropped and built again. Queries can't use it in the meantime.",
            what.join(", ")
        )
    }

    /// Another type of search index.
    pub const SEARCH_TYPE: &str = "The type of a search index can't be changed: it is dropped and built again.";

    /// Sharding a collection.
    pub const SHARD_INDEX: &str = "The collection needs an index that starts with the shard key.";

    /// Sharded on the right only.
    pub const UNSHARD: &str = "A sharded collection is made unsharded with unshardCollection (MongoDB 8.0 or later), which moves its data to one shard.";

    /// Another shard key.
    #[must_use]
    pub fn reshard(key: &str) -> String {
        format!(
            "Changing the shard key means resharding: reshardCollection with key {key} (MongoDB 5.0 or later), which copies the whole collection."
        )
    }
}

/// The notes of a comparison: what was not compared, and why.
pub mod notes {
    use super::plural;

    /// `Search indexes are not compared: they could not be read on the left: …`.
    #[must_use]
    pub fn search_unreadable(side: &str, reason: &str) -> String {
        format!("Search indexes are not compared: they could not be read on the {side}: {reason}")
    }

    /// `Search indexes are not compared: the right server has no search (2 search indexes on the left).`
    #[must_use]
    pub fn no_search(side: &str, count: u64, other: &str) -> String {
        format!(
            "Search indexes are not compared: the {side} server has no search ({} on the {other}).",
            plural(count, "search index")
        )
    }

    /// `Shard keys are not compared: only the left is a sharded cluster.`
    #[must_use]
    pub fn shard_keys(side: &str) -> String {
        format!("Shard keys are not compared: only the {side} is a sharded cluster.")
    }

    /// A failure without a message.
    pub const UNKNOWN_ERROR: &str = "unknown error";
}

/// What a difference is about, in a sentence.
pub mod objects {
    use super::StructureObject;

    /// A time series collection.
    pub const TIMESERIES: &str = "time series";

    /// The word of an object: `collection`, `search index`, `shard key`.
    #[must_use]
    pub fn word(object: StructureObject) -> &'static str {
        match object {
            StructureObject::Collection => "collection",
            StructureObject::View => "view",
            StructureObject::Options => "options",
            StructureObject::Index => "index",
            StructureObject::SearchIndex => "search index",
            StructureObject::ShardKey => "shard key",
        }
    }
}

/// The lines of the script.
pub mod script {
    /// `// Makes prod › shop like dev › shop.`
    #[must_use]
    pub fn makes(right: &str, left: &str) -> String {
        format!("// Makes {right} like {left}.")
    }

    /// The second line.
    pub const GENERATED: &str = "// Generated by Datardo (Compare structure).";
    /// Without drops.
    pub const COMMENTED_OUT: &str =
        "// Steps that drop something are commented out: remove the // in front of them to run them too.";
    /// With drops.
    pub const MARKED: &str =
        "// Steps marked DESTRUCTIVE drop indexes, collections or data: check them before running the script.";
    /// No step.
    pub const NOTHING: &str = "// Nothing to change: the structures are the same.";
    /// Above a step that drops something, without drops.
    pub const OPTIONAL: &str = "// DESTRUCTIVE, optional: remove the // to run it.";
    /// Above a step that drops something, with drops.
    pub const DESTRUCTIVE: &str = "// DESTRUCTIVE";
}

/// `structure.copy-script`.
pub mod copy {
    /// The title of the plan.
    pub const TITLE: &str = "Copy script";

    /// The step that copies the whole script.
    #[must_use]
    pub fn whole(right: &str, left: &str) -> String {
        format!("copy the script that makes {right} like {left} to the clipboard")
    }

    /// The step that copies the steps of one difference.
    #[must_use]
    pub fn one(difference: &str) -> String {
        format!("copy the steps of {difference} to the clipboard")
    }

    /// The notification.
    pub const COPIED: &str = "Copied to the clipboard";
}

/// `structure.open-in-playground`.
pub mod playground {
    /// The title of the plan.
    pub const TITLE: &str = "Open in playground";

    /// Its step.
    #[must_use]
    pub fn step(right: &str, left: &str) -> String {
        format!("open a playground on {right} with the script that makes it like {left}")
    }
}

/// `structure.apply`.
pub mod apply {
    use super::plural;

    /// `Apply to prod › shop: orders index status_1`.
    #[must_use]
    pub fn title_one(right: &str, difference: &str) -> String {
        format!("Apply to {right}: {difference}")
    }

    /// `Make prod › shop like dev › shop`.
    #[must_use]
    pub fn title_many(right: &str, left: &str) -> String {
        format!("Make {right} like {left}")
    }

    /// `3 changes: createIndex ×2, collMod.`
    #[must_use]
    pub fn changes(count: u64, commands: &str) -> String {
        format!("{}: {commands}.", plural(count, "change"))
    }

    /// `1 step drops something: dropIndex.`
    #[must_use]
    pub fn drops(count: u64, commands: &str) -> String {
        format!("{} {} something: {commands}.", plural(count, "step"), if count == 1 { "drops" } else { "drop" })
    }

    /// `2 differences can't be applied by a command and are left out (the script says what to do).`
    #[must_use]
    pub fn left_out(count: u64) -> String {
        format!(
            "{} can't be applied by a command and {} left out (the script says what to do).",
            plural(count, "difference"),
            if count == 1 { "is" } else { "are" }
        )
    }

    /// `legacy is dropped with its 1,204 documents and indexes.`
    #[must_use]
    pub fn lost(collection: &str, count: Option<u64>) -> String {
        match count {
            None => format!("{collection} is dropped with its documents and indexes."),
            Some(count) => format!("{collection} is dropped with its {} and indexes.", plural(count, "document")),
        }
    }

    /// The last line of the confirmation.
    pub const ALWAYS: &str =
        "Index builds can take a while on large collections. These changes can't be undone from the undo history.";
    /// Why the undo history keeps nothing.
    pub const NOT_RECORDED: &str = "These changes can't be undone from the undo history.";
    /// A button.
    pub const APPLY: &str = "Apply";
    /// A button.
    pub const APPLY_AND_DROP: &str = "Apply and drop";
    /// A button.
    pub const DROP: &str = "Drop";
    /// A button.
    pub const APPLY_INCLUDING_DROPS: &str = "Apply including drops";
    /// A button.
    pub const APPLY_DROPS: &str = "Apply drops";
    /// The question of **Apply all…**.
    pub const QUESTION: &str = "Apply all…";
    /// A choice.
    pub const WITHOUT_DROPS: &str = "Apply without drops";
    /// A choice.
    pub const INCLUDING_DROPS: &str = "Apply including drops";
    /// A button.
    pub const NEXT: &str = "Continue";

    /// `Applied 3 changes to prod › shop.`
    #[must_use]
    pub fn applied(count: u64, right: &str) -> String {
        format!("Applied {} to {right}.", plural(count, "change"))
    }

    /// `Nothing was changed in prod › shop.`
    #[must_use]
    pub fn nothing_changed(right: &str) -> String {
        format!("Nothing was changed in {right}.")
    }

    /// `2 differences failed: … · …`, the first three failures.
    #[must_use]
    pub fn failed(count: u64, failures: &[String]) -> String {
        let shown: Vec<&str> = failures.iter().take(3).map(String::as_str).collect();
        let more = if failures.len() > 3 { " …" } else { "" };
        format!("{} failed: {}{more}", plural(count, "difference"), shown.join(" · "))
    }
}

/// The refusals of the area.
pub mod refusals {
    /// The right connection is read-only.
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only. Its structure can't be changed.")
    }

    /// A comparison runs.
    pub const COMPARING: &str = "Wait for the comparison to finish.";
    /// The differences are no longer those of the page.
    pub const STALE: &str = "Nothing to change: compare again.";
    /// No command can apply the differences.
    pub const NO_COMMAND: &str = "These differences can't be applied by a command: the script says what to do.";
}

/// The page `structure.show`.
pub mod show {
    use super::{DifferenceKind, plural, thousands};

    /// The page.
    pub const PAGE: &str = "Structure";
    /// The command.
    pub const COMMAND_TITLE: &str = "Compare structure with…";

    /// `Structure: dev › shop ↔ prod › shop`.
    #[must_use]
    pub fn title(left: &str, right: Option<&str>) -> String {
        match right {
            Some(right) if right != left => format!("Structure: {left} ↔ {right}"),
            _ => format!("Structure: {left}"),
        }
    }

    /// The left side.
    pub const LEFT: &str = "Left · model";
    /// The swap button.
    pub const SWAP: &str = "⇄";
    /// Its hint.
    pub const SWAP_HINT: &str = "Swap the sides: the script then changes the other database";
    /// The right side.
    pub const RIGHT: &str = "Right · changed by the script";
    /// A label.
    pub const CONNECTION: &str = "Connection";
    /// Its hint.
    pub const CONNECTION_HINT: &str =
        "The connection of the other database, which the script changes (e.g. production)";
    /// A label.
    pub const DATABASE: &str = "Database";
    /// A choice.
    pub const SAME_CONNECTION: &str = "same connection";
    /// A badge.
    pub const READ_ONLY: &str = "read-only";

    /// The hint of the badge.
    #[must_use]
    pub fn read_only_hint(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }

    /// The explanation.
    pub const EXPLANATION: &str = "The script and **Apply…** make the right database like the left one.";
    /// A button.
    pub const COMPARE: &str = "Compare";
    /// Its hint.
    pub const COMPARE_HINT: &str = "Read both structures again";

    /// The chip of a kind: `3 same`.
    #[must_use]
    pub fn chip(kind: DifferenceKind, count: u64) -> String {
        let count = thousands(count);
        match kind {
            DifferenceKind::Same => format!("{count} same"),
            DifferenceKind::Different => format!("{count} different"),
            DifferenceKind::OnlyLeft => format!("{count} only left"),
            DifferenceKind::OnlyRight => format!("{count} only right"),
        }
    }

    /// The hint of the chip of a kind.
    #[must_use]
    pub fn chip_hint(kind: DifferenceKind) -> &'static str {
        match kind {
            DifferenceKind::Same => "Show only what is the same",
            DifferenceKind::Different => "Show only what is different",
            DifferenceKind::OnlyLeft => "Show only what is only left",
            DifferenceKind::OnlyRight => "Show only what is only right",
        }
    }

    /// The name of a kind.
    #[must_use]
    pub fn kind(kind: DifferenceKind) -> &'static str {
        match kind {
            DifferenceKind::Same => "Same",
            DifferenceKind::Different => "Different",
            DifferenceKind::OnlyLeft => "Only left",
            DifferenceKind::OnlyRight => "Only right",
        }
    }

    /// `3 differences · 0.4 s`.
    #[must_use]
    pub fn differences(count: u64, seconds: &str) -> String {
        format!("{} · {seconds}", plural(count, "difference"))
    }

    /// `The structures are the same · 0.4 s`.
    #[must_use]
    pub fn same_structures(seconds: &str) -> String {
        format!("The structures are the same · {seconds}")
    }

    /// A switch.
    pub const ONLY_DIFFERENCES: &str = "Only differences";
    /// Its hint.
    pub const ONLY_DIFFERENCES_HINT: &str = "Only what differs";
    /// A switch.
    pub const ALL: &str = "All";
    /// Its hint.
    pub const ALL_HINT: &str = "Also what is the same on both sides";
    /// A check box.
    pub const INCLUDE_DROPS: &str = "Include drops in the script";
    /// Its hint.
    pub const INCLUDE_DROPS_HINT: &str =
        "Steps that drop indexes, collections or data are in the script without the // in front";
    /// A button.
    pub const COPY_SCRIPT: &str = "Copy script";
    /// Its hint.
    pub const COPY_SCRIPT_HINT: &str = "Copy the mongosh script that makes the right database like the left one";
    /// The hint of **Copy script** of the inspector island.
    pub const COPY_STEPS_HINT: &str = "Copy the steps of this difference";
    /// A button.
    pub const OPEN_IN_PLAYGROUND: &str = "Open in playground";
    /// Its hint.
    pub const OPEN_IN_PLAYGROUND_HINT: &str = "Open the script in a new playground on the right connection";
    /// A button.
    pub const APPLY_ALL: &str = "Apply all…";
    /// Its hint.
    pub const APPLY_ALL_HINT: &str = "Apply every difference to the right database, after a confirmation";
    /// A button.
    pub const APPLY: &str = "Apply…";

    /// The hint of the **Apply…** of a collection.
    #[must_use]
    pub fn apply_group_hint(count: u64, collection: &str) -> String {
        format!("Apply the {count} differences of {collection} to the right database")
    }

    /// The hint of an **Apply…**.
    pub const APPLY_HINT: &str = "Change the right database (after a confirmation)";
    /// The hint of an **Apply…** that drops something.
    pub const APPLY_DROP_HINT: &str = "Change the right database, dropping something (after a confirmation)";

    /// `· 3 differences`.
    #[must_use]
    pub fn group_count(count: u64) -> String {
        format!("· {}", plural(count, "difference"))
    }

    /// A collection without differences.
    pub const GROUP_SAME: &str = "· same";
    /// A difference of the kind same.
    pub const SAME_ON_BOTH: &str = "The same on both sides";
    /// A difference no command applies.
    pub const NO_COMMAND: &str = "No command can do this: the script says what to do";
    /// A column.
    pub const FIELD: &str = "field";
    /// A column.
    pub const LEFT_COLUMN: &str = "left";
    /// A column.
    pub const RIGHT_COLUMN: &str = "right";
    /// A value missing.
    pub const MISSING: &str = "—";
    /// Its hint.
    pub const MISSING_HINT: &str = "Missing on this side";
    /// A title.
    pub const LEFT_DEFINITION: &str = "Left";
    /// A title.
    pub const RIGHT_DEFINITION: &str = "Right";
    /// A title.
    pub const STEPS_ON_RIGHT: &str = "Steps on the right";

    /// `Reading the structures… left dev › shop, right prod › shop`.
    #[must_use]
    pub fn reading(left: &str, right: &str) -> String {
        format!("Reading the structures… left {left}, right {right}")
    }

    /// `3 of 12 collections`.
    #[must_use]
    pub fn progress(done: u64, total: u64) -> String {
        format!("{done} of {}", plural(total, "collection"))
    }

    /// A progress not known.
    pub const UNKNOWN_PROGRESS: &str = "…";
    /// While the sides are swapped.
    pub const SWAPPING: &str = "Swapping the sides…";
    /// No differences.
    pub const EMPTY: &str = "No differences: the collections, options and indexes are the same on both sides.";
    /// A chip without differences.
    pub const NOTHING_OF_KIND: &str = "Nothing of this kind.";

    /// `Dev has no other database to compare with.`
    #[must_use]
    pub fn no_other_database(connection: &str) -> String {
        format!("{connection} has no other database to compare with.")
    }

    /// `Could not connect to Production: …`.
    #[must_use]
    pub fn could_not_connect(connection: &str, message: &str) -> String {
        format!("Could not connect to {connection}: {message}")
    }

    /// The title of the plan that opens the page.
    pub const OPEN_PLAN: &str = "Open the structure comparison";
    /// The title of the plan that keeps the sides and choices.
    pub const KEEP_PLAN: &str = "Keep the sides and choices of the structure comparison";

    /// Its step.
    #[must_use]
    pub fn keep_step(title: &str) -> String {
        format!("keep the sides and choices of {title} with its tab")
    }
}
