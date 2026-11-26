//! Ported from `src/features/value/text.ts`
//! The text of the value area, word for word from its cards (R10.1): the messages of refusals, the questions and
//! confirmations, the notifications, and what the views say. Names are given already written as text (`name_text`).

use super::types::ValueType;
#[allow(unused_imports)]
use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

/// How many of something, in the singular for one: `1 field`, `12 fields`.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn counted(count: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { one } else { many })
}

/// The unit each type counts its items in, singular and plural.
#[must_use]
pub const fn item_words(type_: ValueType) -> (&'static str, &'static str) {
    match type_ {
        ValueType::String => ("byte", "bytes"),
        ValueType::Hash => ("field", "fields"),
        ValueType::List => ("element", "elements"),
        ValueType::Set | ValueType::Zset => ("member", "members"),
        ValueType::Stream => ("entry", "entries"),
    }
}

/// A type as the messages name it, with its article: `a hash`, `a sorted set`, `a ReJSON-RL`.
#[must_use]
pub fn type_with_article(type_: &str) -> String {
    let word = if type_ == "zset" { "sorted set" } else { type_ };
    format!("a {word}")
}

/// What every write of the area says before it writes.
pub mod check_text {
    #[allow(unused_imports)]
    use super::*;

    /// `The connection ${connection} is read-only.`
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only.")
    }

    /// `The key ${key} no longer exists: it was deleted or it expired.`
    #[must_use]
    pub fn gone(key: &str) -> String {
        format!("The key {key} no longer exists: it was deleted or it expired.")
    }

    /// `${key} is now ${typeWithArticle(now)}: it was ${typeWithArticle(was)} when this tab read it. Refresh to see it.`
    #[must_use]
    pub fn type_changed(key: &str, now: &str, was: &str) -> String {
        format!(
            "{key} is now {}: it was {} when this tab read it. Refresh to see it.",
            super::type_with_article(now),
            super::type_with_article(was)
        )
    }

    /// `${key} is now ${typeWithArticle(now)}: it was ${typeWithArticle(was)} when this tab read it.`
    #[must_use]
    pub fn type_changed_notice(key: &str, now: &str, was: &str) -> String {
        format!(
            "{key} is now {}: it was {} when this tab read it.",
            super::type_with_article(now),
            super::type_with_article(was)
        )
    }

    /// `They are all the ${many} of ${key}: the key is deleted with them.`
    #[must_use]
    pub fn all_items(key: &str, many: &str) -> String {
        format!("They are all the {many} of {key}: the key is deleted with them.")
    }

    /// `${key} has no ${many} left: the key was deleted.`
    #[must_use]
    pub fn none_left(key: &str, many: &str) -> String {
        format!("{key} has no {many} left: the key was deleted.")
    }

    /// *Nothing to save: the value is as it was.*
    pub const NOTHING_CHANGED: &str = "Nothing to save: the value is as it was.";
}

/// The texts of the reads.
pub mod read_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Showing the first ${part} of ${whole}.`
    #[must_use]
    pub fn first_part_of(part: &str, whole: &str) -> String {
        format!("Showing the first {part} of {whole}.")
    }

    /// `First ${part} of ${whole}.`
    #[must_use]
    pub fn first_of_compact(part: &str, whole: &str) -> String {
        format!("First {part} of {whole}.")
    }

    /// *The value changed while it was read: loaded again.*
    pub const CHANGED_WHILE_READ: &str = "The value changed while it was read: loaded again.";

    /// `This value is ${size}: Datardo edits strings of up to 16 MB.`
    #[must_use]
    pub fn too_large_to_edit(size: &str) -> String {
        format!("This value is {size}: Datardo edits strings of up to 16 MB.")
    }

    /// `${found} found of ${total}`
    #[must_use]
    pub fn found(found: &str, total: &str) -> String {
        format!("{found} found of {total}")
    }

    /// `First ${groupThousands(shownCount)} of ${total}.`
    #[must_use]
    pub fn first_items(shown_count: f64, total: &str) -> String {
        format!("First {} of {total}.", group_thousands(shown_count))
    }

    /// *Enter an index, for example 0, 5000 or -1.*
    pub const INDEX: &str = "Enter an index, for example 0, 5000 or -1.";

    /// `No element at index ${index}: the list has ${groupThousands(count)}.`
    #[must_use]
    pub fn no_element_at(index: &str, count: f64) -> String {
        format!("No element at index {index}: the list has {}.", group_thousands(count))
    }

    /// *Enter a number, -inf or +inf; put ( before it to leave it out.*
    pub const SCORE_BOUND: &str = "Enter a number, -inf or +inf; put ( before it to leave it out.";

    /// `${counted(found, 'member', 'members')} of ${groupThousands(total)}`
    #[must_use]
    pub fn in_scores(found: f64, total: f64) -> String {
        format!("{} of {}", super::counted(found, "member", "members"), group_thousands(total))
    }

    /// *Enter an ID, for example 1700000000000-0, or a date and time.*
    pub const STREAM_BOUND: &str = "Enter an ID, for example 1700000000000-0, or a date and time.";
}

/// The texts of the writes to strings and hashes.
pub mod hash_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Edit ${key}`
    #[must_use]
    pub fn save_title(key: &str) -> String {
        format!("Edit {key}")
    }

    /// `Saved ${key}.`
    #[must_use]
    pub fn saved(key: &str) -> String {
        format!("Saved {key}.")
    }

    /// `${key} was changed in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn overwrite_string(key: &str) -> String {
        format!("{key} was changed in the database after it was loaded. Overwrite it?")
    }

    /// *Overwrite*
    pub const OVERWRITE: &str = "Overwrite";

    /// `The key ${key} no longer exists. Create it again?`
    #[must_use]
    pub fn create_again(key: &str) -> String {
        format!("The key {key} no longer exists. Create it again?")
    }

    /// *It is created without an expiry.*
    pub const CREATE_AGAIN_DETAIL: &str = "It is created without an expiry.";

    /// *Create again*
    pub const CREATE_AGAIN_BUTTON: &str = "Create again";

    /// *Not saved: the value changed in the database.*
    pub const NOT_SAVED: &str = "Not saved: the value changed in the database.";

    /// *This server does not support SET with KEEPTTL: saving would remove the expiry.*
    pub const NO_KEEP_TTL: &str = "This server does not support SET with KEEPTTL: saving would remove the expiry.";

    /// `Add field ${field} to ${key}`
    #[must_use]
    pub fn add_field_title(field: &str, key: &str) -> String {
        format!("Add field {field} to {key}")
    }

    /// `Added the field ${field} to ${key}.`
    #[must_use]
    pub fn added_field(field: &str, key: &str) -> String {
        format!("Added the field {field} to {key}.")
    }

    /// `${key} already has a field named ${field}: edit its value instead.`
    #[must_use]
    pub fn field_exists(key: &str, field: &str) -> String {
        format!("{key} already has a field named {field}: edit its value instead.")
    }

    /// `Add a field to ${key}`
    #[must_use]
    pub fn add_field_form(key: &str) -> String {
        format!("Add a field to {key}")
    }

    /// *Field as*
    pub const FIELD_AS: &str = "Field as";

    /// *Value as*
    pub const VALUE_AS: &str = "Value as";

    /// `Edit field ${field} of ${key}`
    #[must_use]
    pub fn edit_field_title(field: &str, key: &str) -> String {
        format!("Edit field {field} of {key}")
    }

    /// `Saved the field ${field} of ${key}.`
    #[must_use]
    pub fn saved_field(field: &str, key: &str) -> String {
        format!("Saved the field {field} of {key}.")
    }

    /// `${field} of ${key} was changed to ${now} in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn field_changed(field: &str, key: &str, now: &str) -> String {
        format!("{field} of {key} was changed to {now} in the database after it was loaded. Overwrite it?")
    }

    /// `${field} of ${key} was removed in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn field_removed(field: &str, key: &str) -> String {
        format!("{field} of {key} was removed in the database after it was loaded. Overwrite it?")
    }

    /// `Rename field ${from} to ${to} of ${key}`
    #[must_use]
    pub fn rename_title(from: &str, to: &str, key: &str) -> String {
        format!("Rename field {from} to {to} of {key}")
    }

    /// `Renamed the field ${from} to ${to}.`
    #[must_use]
    pub fn renamed(from: &str, to: &str) -> String {
        format!("Renamed the field {from} to {to}.")
    }

    /// `${key} already has a field named ${field}.`
    #[must_use]
    pub fn name_exists(key: &str, field: &str) -> String {
        format!("{key} already has a field named {field}.")
    }

    /// `The field ${field} is no longer in ${key}.`
    #[must_use]
    pub fn field_gone(field: &str, key: &str) -> String {
        format!("The field {field} is no longer in {key}.")
    }
}

/// The texts of a removal of items: fields, elements, members, entries.
pub mod removal_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Remove the ${what} ${name} from ${key}?`
    #[must_use]
    pub fn remove_one(what: &str, name: &str, key: &str) -> String {
        format!("Remove the {what} {name} from {key}?")
    }

    /// `Remove ${count} from ${key}?`
    #[must_use]
    pub fn remove_many(count: &str, key: &str) -> String {
        format!("Remove {count} from {key}?")
    }

    /// *Remove*
    pub const REMOVE_BUTTON: &str = "Remove";

    /// `Remove ${what} ${name} from ${key}`
    #[must_use]
    pub fn title_one(what: &str, name: &str, key: &str) -> String {
        format!("Remove {what} {name} from {key}")
    }

    /// `Remove ${count} from ${key}`
    #[must_use]
    pub fn title_many(count: &str, key: &str) -> String {
        format!("Remove {count} from {key}")
    }

    /// `Removed the ${what} ${name} from ${key}.`
    #[must_use]
    pub fn removed_one(what: &str, name: &str, key: &str) -> String {
        format!("Removed the {what} {name} from {key}.")
    }

    /// `Removed ${count} from ${key}.`
    #[must_use]
    pub fn removed_many(count: &str, key: &str) -> String {
        format!("Removed {count} from {key}.")
    }

    /// `Removed ${groupThousands(removed)} of ${asked} from ${key}: the others were already gone.`
    #[must_use]
    pub fn removed_some(removed: f64, asked: &str, key: &str) -> String {
        format!("Removed {} of {asked} from {key}: the others were already gone.", group_thousands(removed))
    }
}

/// The texts of the writes to lists.
pub mod list_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Push to ${key}`
    #[must_use]
    pub fn push_form(key: &str) -> String {
        format!("Push to {key}")
    }

    /// `Push to ${key}`
    #[must_use]
    pub fn push_title(key: &str) -> String {
        format!("Push to {key}")
    }

    /// `Pushed an element to the ${end} of ${key}.`
    #[must_use]
    pub fn pushed(end: &str, key: &str) -> String {
        format!("Pushed an element to the {end} of {key}.")
    }

    /// *Element as*
    pub const ELEMENT_AS: &str = "Element as";

    /// `Edit element ${String(index)} of ${key}`
    #[must_use]
    pub fn edit_title(index: f64, key: &str) -> String {
        format!("Edit element {} of {key}", js_number_text(index))
    }

    /// `Saved the element ${String(index)} of ${key}.`
    #[must_use]
    pub fn saved(index: f64, key: &str) -> String {
        format!("Saved the element {} of {key}.", js_number_text(index))
    }

    /// `The element at index ${String(index)} of ${key} is no longer the one shown: the list changed. Refresh and retry.`
    #[must_use]
    pub fn changed(index: f64, key: &str) -> String {
        format!(
            "The element at index {} of {key} is no longer the one shown: the list changed. Refresh and retry.",
            js_number_text(index)
        )
    }

    /// `Remove the element at index ${String(index)} from ${key}?`
    #[must_use]
    pub fn remove_one(index: f64, key: &str) -> String {
        format!("Remove the element at index {} from {key}?", js_number_text(index))
    }

    /// `Remove element ${String(index)} from ${key}`
    #[must_use]
    pub fn title_one(index: f64, key: &str) -> String {
        format!("Remove element {} from {key}", js_number_text(index))
    }

    /// `Removed the element at index ${String(index)} from ${key}.`
    #[must_use]
    pub fn removed_one(index: f64, key: &str) -> String {
        format!("Removed the element at index {} from {key}.", js_number_text(index))
    }

    /// `Trim ${key}`
    #[must_use]
    pub fn trim_form(key: &str) -> String {
        format!("Trim {key}")
    }

    /// *Keep the elements from index*
    pub const TRIM_FROM: &str = "Keep the elements from index";

    /// *to*
    pub const TRIM_TO: &str = "to";

    /// *Trim*
    pub const TRIM_BUTTON: &str = "Trim";

    /// `Keeps ${groupThousands(kept)} of ${counted(count, 'element', 'elements')}.`
    #[must_use]
    pub fn keeps(kept: f64, count: f64) -> String {
        format!("Keeps {} of {}.", group_thousands(kept), super::counted(count, "element", "elements"))
    }

    /// `Trim ${key} to ${counted(kept, 'element', 'elements')}?`
    #[must_use]
    pub fn trim_question(key: &str, kept: f64) -> String {
        format!("Trim {key} to {}?", super::counted(kept, "element", "elements"))
    }

    /// `${groupThousands(removed)} of ${counted(count, 'element', 'elements')} are removed: those before index ${String(from)} and after index ${String(to)}.`
    #[must_use]
    pub fn trim_detail(removed: f64, count: f64, from: f64, to: f64) -> String {
        format!(
            "{} of {} are removed: those before index {} and after index {}.",
            group_thousands(removed),
            super::counted(count, "element", "elements"),
            js_number_text(from),
            js_number_text(to)
        )
    }

    /// `Trim ${key} to ${from}…${to}`
    #[must_use]
    pub fn trim_title(key: &str, from: &str, to: &str) -> String {
        format!("Trim {key} to {from}…{to}")
    }

    /// `Trimmed ${key} to ${counted(kept, 'element', 'elements')}.`
    #[must_use]
    pub fn trimmed(key: &str, kept: f64) -> String {
        format!("Trimmed {key} to {}.", super::counted(kept, "element", "elements"))
    }

    /// *This range keeps every element: there is nothing to trim.*
    pub const KEEPS_ALL: &str = "This range keeps every element: there is nothing to trim.";

    /// *This range keeps no element: the key would be deleted. Use Delete key instead.*
    pub const KEEPS_NONE: &str = "This range keeps no element: the key would be deleted. Use Delete key instead.";
}

/// The texts of the writes to sets and sorted sets.
pub mod member_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Add a member to ${key}`
    #[must_use]
    pub fn add_form(key: &str) -> String {
        format!("Add a member to {key}")
    }

    /// *Member as*
    pub const MEMBER_AS: &str = "Member as";

    /// `Add member ${member} to ${key}`
    #[must_use]
    pub fn add_title(member: &str, key: &str) -> String {
        format!("Add member {member} to {key}")
    }

    /// `Added the member ${member} to ${key}.`
    #[must_use]
    pub fn added(member: &str, key: &str) -> String {
        format!("Added the member {member} to {key}.")
    }

    /// `${member} is already a member of ${key}.`
    #[must_use]
    pub fn exists(member: &str, key: &str) -> String {
        format!("{member} is already a member of {key}.")
    }

    /// `${member} is already a member of ${key}, with the score ${score}: change its score instead.`
    #[must_use]
    pub fn scored_exists(member: &str, key: &str, score: &str) -> String {
        format!("{member} is already a member of {key}, with the score {score}: change its score instead.")
    }

    /// *Enter a number, inf or -inf.*
    pub const SCORE: &str = "Enter a number, inf or -inf.";

    /// `Change score of ${member} in ${key}`
    #[must_use]
    pub fn score_title(member: &str, key: &str) -> String {
        format!("Change score of {member} in {key}")
    }

    /// `Saved the score of ${member} in ${key}.`
    #[must_use]
    pub fn saved_score(member: &str, key: &str) -> String {
        format!("Saved the score of {member} in {key}.")
    }

    /// `The score of ${member} in ${key} was changed to ${now} in the database after it was loaded. Overwrite it?`
    #[must_use]
    pub fn score_changed(member: &str, key: &str, now: &str) -> String {
        format!(
            "The score of {member} in {key} was changed to {now} in the database after it was loaded. Overwrite it?"
        )
    }

    /// `${member} is no longer a member of ${key}.`
    #[must_use]
    pub fn member_gone(member: &str, key: &str) -> String {
        format!("{member} is no longer a member of {key}.")
    }

    /// *Not saved: the score changed in the database.*
    pub const NOT_SAVED_SCORE: &str = "Not saved: the score changed in the database.";
}

/// The texts of the writes to streams.
pub mod stream_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Add an entry to ${key}`
    #[must_use]
    pub fn add_form(key: &str) -> String {
        format!("Add an entry to {key}")
    }

    /// `Add entry to ${key}`
    #[must_use]
    pub fn add_title(key: &str) -> String {
        format!("Add entry to {key}")
    }

    /// `Added the entry ${id} to ${key}.`
    #[must_use]
    pub fn added(id: &str, key: &str) -> String {
        format!("Added the entry {id} to {key}.")
    }

    /// Before the server answers with the ID it gave (Q58): the notification knows no ID.
    #[must_use]
    pub fn added_new(key: &str) -> String {
        format!("Added an entry to {key}.")
    }

    /// `The ID must be greater than the last one, ${last}.`
    #[must_use]
    pub fn id_not_greater(last: &str) -> String {
        format!("The ID must be greater than the last one, {last}.")
    }

    /// *An entry needs at least one field with a name.*
    pub const NO_PAIR: &str = "An entry needs at least one field with a name.";

    /// *Enter *, or an ID such as 1700000000000-0.*
    pub const BAD_ID: &str = "Enter *, or an ID such as 1700000000000-0.";

    /// *This server needs * or a full ID.*
    pub const NEEDS_FULL_ID: &str = "This server needs * or a full ID.";

    /// `Delete the entry ${id} from ${key}?`
    #[must_use]
    pub fn delete_one(id: &str, key: &str) -> String {
        format!("Delete the entry {id} from {key}?")
    }

    /// `Delete ${groupThousands(count)} entries from ${key}?`
    #[must_use]
    pub fn delete_many(count: f64, key: &str) -> String {
        format!("Delete {} entries from {key}?", group_thousands(count))
    }

    /// *Consumer groups keep an entry they have pending in their lists, without its fields.*
    pub const DELETE_DETAIL: &str =
        "Consumer groups keep an entry they have pending in their lists, without its fields.";

    /// *Delete*
    pub const DELETE_BUTTON: &str = "Delete";

    /// `Delete entry ${id} from ${key}`
    #[must_use]
    pub fn delete_title_one(id: &str, key: &str) -> String {
        format!("Delete entry {id} from {key}")
    }

    /// `Delete ${groupThousands(count)} entries from ${key}`
    #[must_use]
    pub fn delete_title_many(count: f64, key: &str) -> String {
        format!("Delete {} entries from {key}", group_thousands(count))
    }

    /// `Deleted the entry ${id} from ${key}.`
    #[must_use]
    pub fn deleted_one(id: &str, key: &str) -> String {
        format!("Deleted the entry {id} from {key}.")
    }

    /// `Deleted ${groupThousands(count)} entries from ${key}.`
    #[must_use]
    pub fn deleted_many(count: f64, key: &str) -> String {
        format!("Deleted {} entries from {key}.", group_thousands(count))
    }

    /// `Deleted ${groupThousands(deleted)} of ${groupThousands(asked)} entries from ${key}: the others were already gone.`
    #[must_use]
    pub fn deleted_some(deleted: f64, asked: f64, key: &str) -> String {
        format!(
            "Deleted {} of {} entries from {key}: the others were already gone.",
            group_thousands(deleted),
            group_thousands(asked)
        )
    }

    /// `Trim ${key}`
    #[must_use]
    pub fn trim_form(key: &str) -> String {
        format!("Trim {key}")
    }

    /// *Keep the newest*
    pub const KEEP_NEWEST: &str = "Keep the newest";

    /// *Keep the entries from*
    pub const KEEP_FROM: &str = "Keep the entries from";

    /// *Trim*
    pub const TRIM_BUTTON: &str = "Trim";

    /// `Trim ${key} to its newest ${counted(count, 'entry', 'entries')}?`
    #[must_use]
    pub fn trim_newest_question(key: &str, count: f64) -> String {
        format!("Trim {key} to its newest {}?", super::counted(count, "entry", "entries"))
    }

    /// `${groupThousands(deleted)} of ${counted(count, 'entry', 'entries')} are deleted.`
    #[must_use]
    pub fn trim_newest_detail(deleted: f64, count: f64) -> String {
        format!("{} of {} are deleted.", group_thousands(deleted), super::counted(count, "entry", "entries"))
    }

    /// `Trim ${key} to the entries from ${id}?`
    #[must_use]
    pub fn trim_from_question(key: &str, id: &str) -> String {
        format!("Trim {key} to the entries from {id}?")
    }

    /// *Every older entry is deleted.*
    pub const TRIM_FROM_DETAIL: &str = "Every older entry is deleted.";

    /// `Trim ${key} to ${counted(count, 'entry', 'entries')}`
    #[must_use]
    pub fn trim_newest_title(key: &str, count: f64) -> String {
        format!("Trim {key} to {}", super::counted(count, "entry", "entries"))
    }

    /// `Trim ${key} from ${id}`
    #[must_use]
    pub fn trim_from_title(key: &str, id: &str) -> String {
        format!("Trim {key} from {id}")
    }

    /// `Deleted ${counted(deleted, 'entry', 'entries')} from ${key}.`
    #[must_use]
    pub fn trimmed(deleted: f64, key: &str) -> String {
        format!("Deleted {} from {key}.", super::counted(deleted, "entry", "entries"))
    }

    /// `Trimmed ${key} to the entries from ${id}.`
    #[must_use]
    pub fn trimmed_from(key: &str, id: &str) -> String {
        format!("Trimmed {key} to the entries from {id}.")
    }

    /// `${key} has ${counted(count, 'entry', 'entries')}: there is nothing to trim.`
    #[must_use]
    pub fn nothing_to_trim(key: &str, count: f64) -> String {
        format!("{key} has {}: there is nothing to trim.", super::counted(count, "entry", "entries"))
    }

    /// *Enter a whole number of entries, 0 or more.*
    pub const BAD_COUNT: &str = "Enter a whole number of entries, 0 or more.";
}

/// The texts of the views: `value.show`, `value.item-editor`, `value.stream-groups`.
pub mod view_text {
    #[allow(unused_imports)]
    use super::*;

    /// `Datardo does not show values of the type ${type} yet.`
    #[must_use]
    pub fn module_type(type_: &str) -> String {
        format!("Datardo does not show values of the type {} yet.", type_)
    }

    /// *Open the console*
    pub const OPEN_CONSOLE: &str = "Open the console";

    /// *Close tab*
    pub const CLOSE_TAB: &str = "Close tab";

    /// *Reload*
    pub const RELOAD: &str = "Reload";

    /// *Retry*
    pub const RETRY: &str = "Retry";

    /// *Refresh*
    pub const REFRESH: &str = "Refresh";

    /// *Open in a tab*
    pub const OPEN_IN_TAB: &str = "Open in a tab";

    /// *Load more*
    pub const LOAD_MORE: &str = "Load more";

    /// *Load the whole value*
    pub const LOAD_WHOLE: &str = "Load the whole value";

    /// *Empty string.*
    pub const EMPTY_STRING: &str = "Empty string.";

    /// *No entries.*
    pub const NO_ENTRIES: &str = "No entries.";

    /// `No ${many} match ${pattern}.`
    #[must_use]
    pub fn no_match(many: &str, pattern: &str) -> String {
        format!("No {many} match {pattern}.")
    }

    /// `Sorted among the ${String(count)} ${many} loaded.`
    #[must_use]
    pub fn sorted_among(count: f64, many: &str) -> String {
        format!("Sorted among the {} {many} loaded.", js_number_text(count))
    }

    /// *Nothing selected*
    pub const NOTHING_SELECTED: &str = "Nothing selected";

    /// *Select a row to see its value here.*
    pub const SELECT_ROW: &str = "Select a row to see its value here.";

    /// *A member cannot be changed: remove it and add another.*
    pub const MEMBER_FIXED: &str = "A member cannot be changed: remove it and add another.";

    /// *An entry of a stream cannot be changed: add another and delete this one.*
    pub const ENTRY_FIXED: &str = "An entry of a stream cannot be changed: add another and delete this one.";

    /// `${count} bytes`
    #[must_use]
    pub fn bytes_long(count: &str) -> String {
        format!("{count} bytes")
    }

    /// *Enter to save · Shift+Enter new line · Esc to cancel*
    pub const HINT: &str = "Enter to save · Shift+Enter new line · Esc to cancel";

    /// `Edit the value of ${name}`
    #[must_use]
    pub fn edit_dialog(name: &str) -> String {
        format!("Edit the value of {name}")
    }

    /// *Save*
    pub const SAVE: &str = "Save";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// *Groups are read-only in this release: use the console to create, acknowledge or claim.*
    pub const GROUPS_READ_ONLY: &str =
        "Groups are read-only in this release: use the console to create, acknowledge or claim.";

    /// *No consumer groups.*
    pub const NO_GROUPS: &str = "No consumer groups.";

    /// *Nothing pending.*
    pub const NOTHING_PENDING: &str = "Nothing pending.";
}

/// The texts of copying and refreshing.
pub mod copy_text {
    #[allow(unused_imports)]
    use super::*;

    /// *Too large to copy: export the key to a file instead.*
    pub const TOO_LARGE: &str = "Too large to copy: export the key to a file instead.";

    /// *Copied*
    pub const COPIED: &str = "Copied";

    /// *Copy value*
    pub const COPY_TITLE: &str = "Copy value";

    /// *Refresh value*
    pub const REFRESH_TITLE: &str = "Refresh value";

    /// `Discard your changes to ${key}?`
    #[must_use]
    pub fn discard(key: &str) -> String {
        format!("Discard your changes to {key}?")
    }

    /// *Discard*
    pub const DISCARD_BUTTON: &str = "Discard";

    /// *There is nothing to undo.*
    pub const NOTHING_TO_UNDO: &str = "There is nothing to undo.";
}
