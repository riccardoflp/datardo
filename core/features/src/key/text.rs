//! Ported from `src/features/key/text.ts`
//! The text of the interface of the keys area, word for word as its cards write it (key.md; R10.1).

use datardo_shared::text_units::group_thousands;

/// `3 keys`, `1 key`: the count with its thousands grouped, and the word for one or for many.
fn count(number: f64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(number), if number == 1.0 { one } else { many })
}

/// The texts of `types`.
pub mod types {
    /// *String*
    pub const STRING: &str = "String";

    /// *Hash*
    pub const HASH: &str = "Hash";

    /// *List*
    pub const LIST: &str = "List";

    /// *Set*
    pub const SET: &str = "Set";

    /// *Sorted set*
    pub const ZSET: &str = "Sorted set";

    /// *Stream*
    pub const STREAM: &str = "Stream";
}

/// The texts of `typeWords`.
pub mod type_words {
    /// *string*
    pub const STRING: &str = "string";

    /// *hash*
    pub const HASH: &str = "hash";

    /// *list*
    pub const LIST: &str = "list";

    /// *set*
    pub const SET: &str = "set";

    /// *sorted set*
    pub const ZSET: &str = "sorted set";

    /// *stream*
    pub const STREAM: &str = "stream";
}

/// *All types*
pub const ALL_TYPES: &str = "All types";

/// `The key ${name} no longer exists: it was deleted or it expired.`
#[must_use]
pub fn gone(name: &str) -> String {
    format!("The key {name} no longer exists: it was deleted or it expired.")
}

/// `The connection ${connection} is read-only.`
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}

/// `${connection} is not connected.`
#[must_use]
pub fn not_connected(connection: &str) -> String {
    format!("{connection} is not connected.")
}

/// `Datardo does not show values of the type ${type} yet.`
#[must_use]
pub fn module_value(type_: &str) -> String {
    format!("Datardo does not show values of the type {type_} yet.")
}

/// The texts of `undo`.
pub mod undo {
    use crate::key::text::count;

    /// *It can be undone from the Undo history.*
    pub const RECORDED: &str = "It can be undone from the Undo history.";

    /// *The undo history is off for this connection: this can't be undone.*
    pub const OFF: &str = "The undo history is off for this connection: this can't be undone.";

    /// `This can't be undone: the undo history keeps operations of up to ${count(most, 'key', 'keys')}.`
    #[must_use]
    pub fn over_limit(most: f64) -> String {
        format!("This can't be undone: the undo history keeps operations of up to {}.", count(most, "key", "keys"))
    }

    /// *Cannot be undone: there is nothing to undo.*
    pub const NOTHING: &str = "Cannot be undone: there is nothing to undo.";
}

/// The texts of `expiry`.
pub mod expiry {
    /// *Persistent*
    pub const PERSISTENT: &str = "Persistent";

    /// *—*
    pub const NONE: &str = "—";

    /// *expired*
    pub const EXPIRED: &str = "expired";

    /// *< 1 s*
    pub const LESS_THAN_A_SECOND: &str = "< 1 s";

    /// `in ${left} · ${date}`
    #[must_use]
    pub fn joined(left: &str, date: &str) -> String {
        format!("in {left} · {date}")
    }
}

/// The texts of `duration`.
pub mod duration {
    /// *Enter a duration, for example 90, 15m, 2h or 7d.*
    pub const ERROR: &str = "Enter a duration, for example 90, 15m, 2h or 7d.";
}

/// The texts of `open`.
pub mod open {
    /// *Open key*
    pub const TITLE: &str = "Open key";

    /// *Open key…*
    pub const ASK: &str = "Open key…";

    /// *Name of the key*
    pub const NAME: &str = "Name of the key";

    /// *Open*
    pub const BUTTON: &str = "Open";

    /// `open the key tab ${key} of ${database} on ${connection}`
    #[must_use]
    pub fn step(key: &str, database: &str, connection: &str) -> String {
        format!("open the key tab {key} of {database} on {connection}")
    }

    /// `make the key tab ${key} of ${database} on ${connection} active`
    #[must_use]
    pub fn activate(key: &str, database: &str, connection: &str) -> String {
        format!("make the key tab {key} of {database} on {connection} active")
    }

    /// `There is no key named ${key} in ${database}.`
    #[must_use]
    pub fn not_found(key: &str, database: &str) -> String {
        format!("There is no key named {key} in {database}.")
    }
}

/// The texts of `rename`.
pub mod rename {
    /// `Rename ${from} to ${to}`
    #[must_use]
    pub fn title(from: &str, to: &str) -> String {
        format!("Rename {from} to {to}")
    }

    /// `Rename ${name}`
    #[must_use]
    pub fn dialog(name: &str) -> String {
        format!("Rename {name}")
    }

    /// *New name*
    pub const FIELD: &str = "New name";

    /// *Rename*
    pub const BUTTON: &str = "Rename";

    /// *Enter a different name.*
    pub const DIFFERENT: &str = "Enter a different name.";

    /// `A key named ${name} already exists. Replace it?`
    #[must_use]
    pub fn replace(name: &str) -> String {
        format!("A key named {name} already exists. Replace it?")
    }

    /// `Its value and its expiry are lost: ${to} becomes what ${from} is now.`
    #[must_use]
    pub fn replace_detail(to: &str, from: &str) -> String {
        format!("Its value and its expiry are lost: {to} becomes what {from} is now.")
    }

    /// *Replace*
    pub const REPLACE_BUTTON: &str = "Replace";

    /// `Renamed ${from} to ${to}.`
    #[must_use]
    pub fn done(from: &str, to: &str) -> String {
        format!("Renamed {from} to {to}.")
    }

    /// `Not renamed: a key named ${name} was created meanwhile.`
    #[must_use]
    pub fn created_meanwhile(name: &str) -> String {
        format!("Not renamed: a key named {name} was created meanwhile.")
    }
}

/// The texts of `persist`.
pub mod persist {
    /// `Make ${name} persistent`
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Make {name} persistent")
    }

    /// `${name} no longer expires.`
    #[must_use]
    pub fn done(name: &str) -> String {
        format!("{name} no longer expires.")
    }

    /// `${name} is already persistent.`
    #[must_use]
    pub fn already(name: &str) -> String {
        format!("{name} is already persistent.")
    }
}

/// The texts of `delete`.
pub mod delete {
    /// `Delete key ${name}`
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Delete key {name}")
    }

    /// `Delete key ${name} from ${database}?`
    #[must_use]
    pub fn question(name: &str, database: &str) -> String {
        format!("Delete key {name} from {database}?")
    }

    /// `A ${type}, ${size}.`
    #[must_use]
    pub fn detail(type_: &str, size: &str) -> String {
        format!("A {type_}, {size}.")
    }

    /// *Delete*
    pub const BUTTON: &str = "Delete";

    /// `Deleted key ${name} from ${database}.`
    #[must_use]
    pub fn done(name: &str, database: &str) -> String {
        format!("Deleted key {name} from {database}.")
    }

    /// *Key not found: it may have been deleted already, or have expired.*
    pub const NOT_FOUND: &str = "Key not found: it may have been deleted already, or have expired.";
}

/// The texts of `deleteSelected`.
pub mod delete_selected {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;

    /// `Delete ${count(number, 'key', 'keys')}`
    #[must_use]
    pub fn title(number: f64) -> String {
        format!("Delete {}", count(number, "key", "keys"))
    }

    /// `Delete ${count(number, 'key', 'keys')} from ${database}?`
    #[must_use]
    pub fn question(number: f64, database: &str) -> String {
        format!("Delete {} from {database}?", count(number, "key", "keys"))
    }

    /// `The ${count(number, 'key', 'keys')} selected in the table.`
    #[must_use]
    pub fn detail(number: f64) -> String {
        format!("The {} selected in the table.", count(number, "key", "keys"))
    }

    /// *Delete*
    pub const BUTTON: &str = "Delete";

    /// `Deleted ${count(number, 'key', 'keys')} from ${database}.`
    #[must_use]
    pub fn done(number: f64, database: &str) -> String {
        format!("Deleted {} from {database}.", count(number, "key", "keys"))
    }

    /// `Deleted ${groupThousands(deleted)} of ${count(number, 'key', 'keys')} from ${database}: the others were already gone.`
    #[must_use]
    pub fn some_gone(deleted: f64, number: f64, database: &str) -> String {
        format!(
            "Deleted {} of {} from {database}: the others were already gone.",
            group_thousands(deleted),
            count(number, "key", "keys")
        )
    }
}

/// The texts of `deleteByPattern`.
pub mod delete_by_pattern {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;
    use datardo_shared::text_units::js_number_text;

    /// `Delete by pattern in ${database}`
    #[must_use]
    pub fn form(database: &str) -> String {
        format!("Delete by pattern in {database}")
    }

    /// *Pattern*
    pub const PATTERN: &str = "Pattern";

    /// *Type*
    pub const TYPE: &str = "Type";

    /// *Count the keys*
    pub const COUNT: &str = "Count the keys";

    /// `Delete keys matching ${pattern}`
    #[must_use]
    pub fn title(pattern: &str) -> String {
        format!("Delete keys matching {pattern}")
    }

    /// `Delete every key matching \`${pattern}\` in ${database} of ${connection}?`
    #[must_use]
    pub fn question(pattern: &str, database: &str, connection: &str) -> String {
        format!("Delete every key matching `{pattern}` in {database} of {connection}?")
    }

    /// `Delete every key of ${database} of ${connection}?`
    #[must_use]
    pub fn question_all(database: &str, connection: &str) -> String {
        format!("Delete every key of {database} of {connection}?")
    }

    /// `${count(found, 'key matches', 'keys match')} now, of ${groupThousands(total)} in ${database}.`
    #[must_use]
    pub fn match_(found: f64, total: f64, database: &str) -> String {
        format!("{} now, of {} in {database}.", count(found, "key matches", "keys match"), group_thousands(total))
    }

    /// *Keys that match when the delete runs are deleted too.*
    pub const MATCHING_TOO: &str = "Keys that match when the delete runs are deleted too.";

    /// `Delete ${count(found, 'key', 'keys')}`
    #[must_use]
    pub fn button(found: f64) -> String {
        format!("Delete {}", count(found, "key", "keys"))
    }

    /// `Deleted ${count(found, 'key', 'keys')} matching \`${pattern}\` from ${database}.`
    #[must_use]
    pub fn done(found: f64, pattern: &str, database: &str) -> String {
        format!("Deleted {} matching `{pattern}` from {database}.", count(found, "key", "keys"))
    }

    /// `Stopped: ${count(deleted, 'key', 'keys')} matching \`${pattern}\` ${deleted === 1 ? 'was' : 'were'} deleted from ${database}.`
    #[must_use]
    pub fn stopped(deleted: f64, pattern: &str, database: &str) -> String {
        format!(
            "Stopped: {} matching `{pattern}` {} deleted from {database}.",
            count(deleted, "key", "keys"),
            if deleted == 1.0 { "was" } else { "were" }
        )
    }

    /// *Enter a pattern, for example session:*.*
    pub const EMPTY: &str = "Enter a pattern, for example session:*.";

    /// `No keys match \`${pattern}\`: nothing to delete.`
    #[must_use]
    pub fn nothing(pattern: &str) -> String {
        format!("No keys match `{pattern}`: nothing to delete.")
    }

    /// `Counting the keys matching \`${pattern}\`: ${groupThousands(found)} found, about ${String(percent)}% scanned`
    #[must_use]
    pub fn counting(pattern: &str, found: f64, percent: f64) -> String {
        format!(
            "Counting the keys matching `{pattern}`: {} found, about {}% scanned",
            group_thousands(found),
            js_number_text(percent)
        )
    }

    /// `${scan}, repeated with the cursor of each reply until it is 0, and after each reply UNLINK with the keys of that reply`
    #[must_use]
    pub fn scan_step(scan: &str) -> String {
        format!(
            "{scan}, repeated with the cursor of each reply until it is 0, and after each reply UNLINK with the keys of that reply"
        )
    }
}

/// The texts of `new`.
pub mod new {
    /// `New key in ${database}`
    #[must_use]
    pub fn form(database: &str) -> String {
        format!("New key in {database}")
    }

    /// *Name*
    pub const NAME: &str = "Name";

    /// *Type*
    pub const TYPE: &str = "Type";

    /// *Value*
    pub const VALUE: &str = "Value";

    /// *Field*
    pub const FIELD: &str = "Field";

    /// *Element*
    pub const ELEMENT: &str = "Element";

    /// *Member*
    pub const MEMBER: &str = "Member";

    /// *Score*
    pub const SCORE: &str = "Score";

    /// *ID*
    pub const ID: &str = "ID";

    /// *Expiry*
    pub const EXPIRY: &str = "Expiry";

    /// *None*
    pub const EXPIRY_NONE: &str = "None";

    /// *In*
    pub const EXPIRY_IN: &str = "In";

    /// *On*
    pub const EXPIRY_ON: &str = "On";

    /// *Duration*
    pub const DURATION: &str = "Duration";

    /// *Date and time*
    pub const DATE: &str = "Date and time";

    /// *Create*
    pub const BUTTON: &str = "Create";

    /// `New ${type} ${name}`
    #[must_use]
    pub fn title(type_: &str, name: &str) -> String {
        format!("New {type_} {name}")
    }

    /// `Created the ${type} ${name} in ${database}.`
    #[must_use]
    pub fn done(type_: &str, name: &str, database: &str) -> String {
        format!("Created the {type_} {name} in {database}.")
    }

    /// *Open*
    pub const OPEN: &str = "Open";

    /// *Enter the name of the key.*
    pub const EMPTY_NAME: &str = "Enter the name of the key.";

    /// `A key named ${name} already exists.`
    #[must_use]
    pub fn exists(name: &str) -> String {
        format!("A key named {name} already exists.")
    }

    /// `Not created: a key named ${name} was created meanwhile.`
    #[must_use]
    pub fn created_meanwhile(name: &str) -> String {
        format!("Not created: a key named {name} was created meanwhile.")
    }

    /// *Enter a number, inf or -inf.*
    pub const BAD_SCORE: &str = "Enter a number, inf or -inf.";

    /// *Enter a date and time, for example 2026-12-01 09:30.*
    pub const BAD_DATE: &str = "Enter a date and time, for example 2026-12-01 09:30.";

    /// *The date is in the past: the key would be deleted at once.*
    pub const PAST_DATE: &str = "The date is in the past: the key would be deleted at once.";

    /// *Enter * or an ID such as 1700000000000-0.*
    pub const BAD_ID: &str = "Enter * or an ID such as 1700000000000-0.";
}

/// The texts of `copy`.
pub mod copy {
    /// `Copy ${name}`
    #[must_use]
    pub fn form(name: &str) -> String {
        format!("Copy {name}")
    }

    /// *To*
    pub const TO: &str = "To";

    /// *Database*
    pub const DATABASE: &str = "Database";

    /// *Copy*
    pub const BUTTON: &str = "Copy";

    /// `Copy ${name} to ${to}`
    #[must_use]
    pub fn title(name: &str, to: &str) -> String {
        format!("Copy {name} to {to}")
    }

    /// `A key named ${name} already exists in ${database}. Replace it?`
    #[must_use]
    pub fn replace(name: &str, database: &str) -> String {
        format!("A key named {name} already exists in {database}. Replace it?")
    }

    /// *Its value and its expiry are lost.*
    pub const REPLACE_DETAIL: &str = "Its value and its expiry are lost.";

    /// *Replace*
    pub const REPLACE_BUTTON: &str = "Replace";

    /// `Copied ${name} to ${to}.`
    #[must_use]
    pub fn done(name: &str, to: &str) -> String {
        format!("Copied {name} to {to}.")
    }

    /// `Copied ${name} to ${to} in ${database}.`
    #[must_use]
    pub fn done_in(name: &str, to: &str, database: &str) -> String {
        format!("Copied {name} to {to} in {database}.")
    }

    /// *Enter a different name or choose another database.*
    pub const DIFFERENT: &str = "Enter a different name or choose another database.";

    /// `Not copied: ${name} no longer exists, or a key named ${to} was created meanwhile.`
    #[must_use]
    pub fn not_copied(name: &str, to: &str) -> String {
        format!("Not copied: {name} no longer exists, or a key named {to} was created meanwhile.")
    }

    /// *This server has no COPY command.*
    pub const NO_COPY: &str = "This server has no COPY command.";
}

/// The texts of `setExpiry`.
pub mod set_expiry {
    /// `Set expiry of ${name}`
    #[must_use]
    pub fn form(name: &str) -> String {
        format!("Set expiry of {name}")
    }

    /// `Now: ${expiry}`
    #[must_use]
    pub fn now(expiry: &str) -> String {
        format!("Now: {expiry}")
    }

    /// *Now: persistent*
    pub const NOW_PERSISTENT: &str = "Now: persistent";

    /// *In*
    pub const IN: &str = "In";

    /// *On*
    pub const ON: &str = "On";

    /// *Duration*
    pub const DURATION: &str = "Duration";

    /// *Date and time*
    pub const DATE: &str = "Date and time";

    /// *Set expiry*
    pub const BUTTON: &str = "Set expiry";

    /// `Set expiry of ${name}`
    #[must_use]
    pub fn title(name: &str) -> String {
        format!("Set expiry of {name}")
    }

    /// `${name} expires in ${left}.`
    #[must_use]
    pub fn done(name: &str, left: &str) -> String {
        format!("{name} expires in {left}.")
    }

    /// *The date is in the past: the key would be deleted at once. Use Delete key instead.*
    pub const PAST_DATE: &str = "The date is in the past: the key would be deleted at once. Use Delete key instead.";

    /// *Enter a date and time, for example 2026-12-01 09:30.*
    pub const BAD_DATE: &str = "Enter a date and time, for example 2026-12-01 09:30.";
}

/// The texts of `refresh`.
pub mod refresh {
    /// *Refresh keys*
    pub const TITLE: &str = "Refresh keys";
}

/// The texts of `copyName`.
pub mod copy_name {
    /// *Copy key name*
    pub const TITLE: &str = "Copy key name";

    /// *Copied*
    pub const COPIED: &str = "Copied";
}

/// The texts of `switchDatabase`.
pub mod switch_database {
    use crate::key::text::count;
    use datardo_shared::text_units::js_number_text;

    /// *Switch database*
    pub const TITLE: &str = "Switch database";

    /// *Database*
    pub const ASK: &str = "Database";

    /// *Switch*
    pub const BUTTON: &str = "Switch";

    /// *current*
    pub const CURRENT: &str = "current";

    /// keys === 0 ? `${database} · empty` : `${database} · ${count(keys, 'key', 'keys')}`
    #[must_use]
    pub fn choice(database: &str, keys: f64) -> String {
        if keys == 0.0 {
            format!("{database} · empty")
        } else {
            format!("{database} · {}", count(keys, "key", "keys"))
        }
    }

    /// `open the keys tab of ${database} on ${connection}`
    #[must_use]
    pub fn step(database: &str, connection: &str) -> String {
        format!("open the keys tab of {database} on {connection}")
    }

    /// `make the keys tab of ${database} on ${connection} active`
    #[must_use]
    pub fn activate(database: &str, connection: &str) -> String {
        format!("make the keys tab of {database} on {connection} active")
    }

    /// `This server has no ${database}: it has ${String(databases)} databases, db0 to db${String(databases - 1)}.`
    #[must_use]
    pub fn out_of_range(database: &str, databases: f64) -> String {
        format!(
            "This server has no {database}: it has {} databases, db0 to db{}.",
            js_number_text(databases),
            js_number_text(databases - 1.0)
        )
    }
}

/// The texts of `export`.
pub mod export {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Export keys*
    pub const TITLE: &str = "Export keys";

    /// *Export*
    pub const WHAT: &str = "Export";

    /// `The ${count(number, 'selected key', 'selected keys')}`
    #[must_use]
    pub fn selected(number: f64) -> String {
        format!("The {}", count(number, "selected key", "selected keys"))
    }

    /// `Every key matching \`${pattern}\``
    #[must_use]
    pub fn matching(pattern: &str) -> String {
        format!("Every key matching `{pattern}`")
    }

    /// `Every key of type ${type} matching \`${pattern}\``
    #[must_use]
    pub fn matching_of_type(pattern: &str, type_: &str) -> String {
        format!("Every key of type {type_} matching `{pattern}`")
    }

    /// *Export*
    pub const BUTTON: &str = "Export";

    /// `Exporting keys: ${groupThousands(done)} of ${groupThousands(total)}`
    #[must_use]
    pub fn progress(done: f64, total: f64) -> String {
        format!("Exporting keys: {} of {}", group_thousands(done), group_thousands(total))
    }

    /// `Exported ${count(number, 'key', 'keys')} to ${path}.`
    #[must_use]
    pub fn done(number: f64, path: &str) -> String {
        format!("Exported {} to {path}.", count(number, "key", "keys"))
    }

    /// `Exported ${groupThousands(exported)} of ${count(number, 'key', 'keys')} to ${path}: the others were already gone.`
    #[must_use]
    pub fn some_gone(exported: f64, number: f64, path: &str) -> String {
        format!(
            "Exported {} of {} to {path}: the others were already gone.",
            group_thousands(exported),
            count(number, "key", "keys")
        )
    }

    /// *Consumer groups of streams are not exported.*
    pub const GROUPS: &str = "Consumer groups of streams are not exported.";

    /// *Show in folder*
    pub const SHOW_IN_FOLDER: &str = "Show in folder";

    /// *Cannot be undone: it writes a file, which the user can delete.*
    pub const CANNOT_UNDO: &str = "Cannot be undone: it writes a file, which the user can delete.";

    /// `No keys match \`${pattern}\`: nothing to export.`
    #[must_use]
    pub fn nothing(pattern: &str) -> String {
        format!("No keys match `{pattern}`: nothing to export.")
    }
}

/// The texts of `import`.
pub mod import {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;
    use datardo_shared::text_units::js_number_text;

    /// `Import ${file}`
    #[must_use]
    pub fn title(file: &str) -> String {
        format!("Import {file}")
    }

    /// *When a key already exists*
    pub const EXISTING: &str = "When a key already exists";

    /// *Skip it*
    pub const SKIP: &str = "Skip it";

    /// *Replace it*
    pub const REPLACE: &str = "Replace it";

    /// *Stop*
    pub const STOP: &str = "Stop";

    /// *Import*
    pub const BUTTON: &str = "Import";

    /// `Import ${count(number, 'key', 'keys')} from ${file} into ${database} of ${connection}?`
    #[must_use]
    pub fn question(number: f64, file: &str, database: &str, connection: &str) -> String {
        format!("Import {} from {file} into {database} of {connection}?", count(number, "key", "keys"))
    }

    /// `${count(number, 'is new', 'are new')}.`
    #[must_use]
    pub fn all_new(number: f64) -> String {
        format!("{}.", count(number, "is new", "are new"))
    }

    /// `${groupThousands(fresh)} ${fresh === 1 ? 'is' : 'are'} new. ${groupThousands(existing)} already ${existing === 1 ? 'exists and is' : 'exist and are'} skipped.`
    #[must_use]
    pub fn new_and_skipped(fresh: f64, existing: f64) -> String {
        format!(
            "{} {} new. {} already {} skipped.",
            group_thousands(fresh),
            if fresh == 1.0 { "is" } else { "are" },
            group_thousands(existing),
            if existing == 1.0 { "exists and is" } else { "exist and are" }
        )
    }

    /// `${groupThousands(fresh)} ${fresh === 1 ? 'is' : 'are'} new. ${groupThousands(existing)} already ${existing === 1 ? 'exists and is' : 'exist and are'} replaced: their values and expiry are lost.`
    #[must_use]
    pub fn new_and_replaced(fresh: f64, existing: f64) -> String {
        format!(
            "{} {} new. {} already {} replaced: their values and expiry are lost.",
            group_thousands(fresh),
            if fresh == 1.0 { "is" } else { "are" },
            group_thousands(existing),
            if existing == 1.0 { "exists and is" } else { "exist and are" }
        )
    }

    /// `Importing keys: ${groupThousands(done)} of ${groupThousands(total)}`
    #[must_use]
    pub fn progress(done: f64, total: f64) -> String {
        format!("Importing keys: {} of {}", group_thousands(done), group_thousands(total))
    }

    /// `Imported ${count(imported, 'key', 'keys')} into ${database}.`
    #[must_use]
    pub fn done(imported: f64, database: &str) -> String {
        format!("Imported {} into {database}.", count(imported, "key", "keys"))
    }

    /// `Imported ${count(imported, 'key', 'keys')} into ${database}; ${groupThousands(skipped)} skipped because they exist.`
    #[must_use]
    pub fn done_skipped(imported: f64, database: &str, skipped: f64) -> String {
        format!(
            "Imported {} into {database}; {} skipped because they exist.",
            count(imported, "key", "keys"),
            group_thousands(skipped)
        )
    }

    /// *The file has no keys.*
    pub const EMPTY: &str = "The file has no keys.";

    /// `Nothing imported: the key ${name} already exists in ${database}.`
    #[must_use]
    pub fn stopped(name: &str, database: &str) -> String {
        format!("Nothing imported: the key {name} already exists in {database}.")
    }

    /// `Imported ${groupThousands(imported)} of ${groupThousands(number)} keys, then at line ${String(line)}: ${error}`
    #[must_use]
    pub fn failed_at(imported: f64, number: f64, line: f64, error: &str) -> String {
        format!(
            "Imported {} of {} keys, then at line {}: {error}",
            group_thousands(imported),
            group_thousands(number),
            js_number_text(line)
        )
    }

    /// *: this key was exported from a newer or a different server.*
    pub const NEWER_SERVER: &str = ": this key was exported from a newer or a different server.";
}

/// The texts of `importParse`.
pub mod import_parse {
    use datardo_shared::text_units::js_number_text;

    /// *unbalanced quotes*
    pub const UNBALANCED: &str = "unbalanced quotes";

    /// `only the commands Datardo exports can be imported (SET, APPEND, HSET, RPUSH, SADD, ZADD, XADD, RESTORE, PEXPIREAT): found ${found}`
    #[must_use]
    pub fn only(found: &str) -> String {
        format!(
            "only the commands Datardo exports can be imported (SET, APPEND, HSET, RPUSH, SADD, ZADD, XADD, RESTORE, PEXPIREAT): found {found}"
        )
    }

    /// *SET needs a key and a value*
    pub const SET: &str = "SET needs a key and a value";

    /// *APPEND needs a key and a value*
    pub const APPEND: &str = "APPEND needs a key and a value";

    /// `${name} has no SET before its APPEND`
    #[must_use]
    pub fn append_first(name: &str) -> String {
        format!("{name} has no SET before its APPEND")
    }

    /// *HSET needs a key and pairs of field and value*
    pub const HSET: &str = "HSET needs a key and pairs of field and value";

    /// *RPUSH needs a key and one or more elements*
    pub const RPUSH: &str = "RPUSH needs a key and one or more elements";

    /// *SADD needs a key and one or more members*
    pub const SADD: &str = "SADD needs a key and one or more members";

    /// *ZADD needs a key and pairs of score and member*
    pub const ZADD: &str = "ZADD needs a key and pairs of score and member";

    /// *XADD needs a key, an ID and pairs of field and value*
    pub const XADD: &str = "XADD needs a key, an ID and pairs of field and value";

    /// *XADD needs a full ID, not **
    pub const XADD_ID: &str = "XADD needs a full ID, not *";

    /// *RESTORE needs a key, 0 and a payload*
    pub const RESTORE: &str = "RESTORE needs a key, 0 and a payload";

    /// *PEXPIREAT needs a key and a number of milliseconds*
    pub const PEXPIREAT: &str = "PEXPIREAT needs a key and a number of milliseconds";

    /// `${name} has no value before its expiry`
    #[must_use]
    pub fn no_value(name: &str) -> String {
        format!("{name} has no value before its expiry")
    }

    /// `${name} is a ${type} earlier in the file`
    #[must_use]
    pub fn other_type(name: &str, type_: &str) -> String {
        format!("{name} is a {type_} earlier in the file")
    }

    /// `${name} is already set at line ${String(line)}`
    #[must_use]
    pub fn already_set(name: &str, line: f64) -> String {
        format!("{name} is already set at line {}", js_number_text(line))
    }

    /// `Line ${String(line)}: ${problem}.`
    #[must_use]
    pub fn line(line: f64, problem: &str) -> String {
        format!("Line {}: {problem}.", js_number_text(line))
    }
}

/// The texts of `scan`.
pub mod scan {
    /// *This server cannot filter keys by type.*
    pub const NO_TYPE_FILTER: &str = "This server cannot filter keys by type.";
}

/// The texts of `details`.
pub mod details {
    /// *This server does not report the size of a key.*
    pub const NO_SIZE: &str = "This server does not report the size of a key.";
}

/// The texts of `sort`.
pub mod sort {
    use crate::key::text::count;

    /// *Sort ascending*
    pub const ASCENDING: &str = "Sort ascending";

    /// *Sort descending*
    pub const DESCENDING: &str = "Sort descending";

    /// *Scan order*
    pub const SCAN_ORDER: &str = "Scan order";

    /// `Sort by ${column}`
    #[must_use]
    pub fn menu(column: &str) -> String {
        format!("Sort by {column}")
    }

    /// `Sorted among the ${count(loaded, 'key', 'keys')} loaded: scan the rest to sort them all.`
    #[must_use]
    pub fn among_loaded(loaded: f64) -> String {
        format!("Sorted among the {} loaded: scan the rest to sort them all.", count(loaded, "key", "keys"))
    }

    /// *Too many keys to sort: narrow the pattern. The largest keys are on the Server page.*
    pub const TOO_MANY: &str = "Too many keys to sort: narrow the pattern. The largest keys are on the Server page.";
}

/// The texts of `select`.
pub mod select {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Nothing selected*
    pub const NOTHING: &str = "Nothing selected";

    /// *Select a key to see its value here.*
    pub const NOTHING_LINE: &str = "Select a key to see its value here.";

    /// `${groupThousands(number)} selected`
    #[must_use]
    pub fn several(number: f64) -> String {
        format!("{} selected", group_thousands(number))
    }

    /// *Select one key to see its value.*
    pub const SEVERAL_LINE: &str = "Select one key to see its value.";

    /// `${count(number, 'key', 'keys')} selected`
    #[must_use]
    pub fn bar(number: f64) -> String {
        format!("{} selected", count(number, "key", "keys"))
    }

    /// *Copy names*
    pub const COPY_NAMES: &str = "Copy names";

    /// *Export…*
    pub const EXPORT: &str = "Export…";

    /// *Delete…*
    pub const DELETE: &str = "Delete…";

    /// *Clear*
    pub const CLEAR: &str = "Clear";

    /// `Copy ${groupThousands(number)} names`
    #[must_use]
    pub fn copy_count(number: f64) -> String {
        format!("Copy {} names", group_thousands(number))
    }

    /// `Export ${groupThousands(number)} keys…`
    #[must_use]
    pub fn export_count(number: f64) -> String {
        format!("Export {} keys…", group_thousands(number))
    }

    /// `Delete ${groupThousands(number)} keys…`
    #[must_use]
    pub fn delete_count(number: f64) -> String {
        format!("Delete {} keys…", group_thousands(number))
    }
}

/// The texts of `inspect`.
pub mod inspect {
    /// *Copy name*
    pub const COPY_NAME: &str = "Copy name";

    /// *Type*
    pub const TYPE: &str = "Type";

    /// *Expiry*
    pub const EXPIRY: &str = "Expiry";

    /// *Size*
    pub const SIZE: &str = "Size";

    /// *The memory the key takes on the server, as MEMORY USAGE reports it; for a large value it is an estimate.*
    pub const SIZE_TOOLTIP: &str =
        "The memory the key takes on the server, as MEMORY USAGE reports it; for a large value it is an estimate.";

    /// *Encoding*
    pub const ENCODING: &str = "Encoding";

    /// *Set expiry…*
    pub const SET_EXPIRY: &str = "Set expiry…";

    /// *Make persistent*
    pub const PERSIST: &str = "Make persistent";

    /// *Open in a tab*
    pub const OPEN: &str = "Open in a tab";

    /// *Rename…*
    pub const RENAME: &str = "Rename…";

    /// *Copy to…*
    pub const COPY: &str = "Copy to…";

    /// *Delete key…*
    pub const DELETE: &str = "Delete key…";

    /// *—*
    pub const REFUSED: &str = "—";
}

/// The texts of `show`.
pub mod show {
    use crate::key::text::count;
    use datardo_shared::text_units::group_thousands;

    /// *Open keys*
    pub const TITLE: &str = "Open keys";

    /// `open the keys tab of ${database} on ${connection}`
    #[must_use]
    pub fn step(database: &str, connection: &str) -> String {
        format!("open the keys tab of {database} on {connection}")
    }

    /// `make the keys tab of ${database} on ${connection} active`
    #[must_use]
    pub fn activate(database: &str, connection: &str) -> String {
        format!("make the keys tab of {database} on {connection} active")
    }

    /// *Pattern or text, for example orders:**
    pub const PLACEHOLDER: &str = "Pattern or text, for example orders:*";

    /// *Scan more*
    pub const SCAN_MORE: &str = "Scan more";

    /// *Every key was scanned.*
    pub const EVERY_KEY: &str = "Every key was scanned.";

    /// *100,000 keys loaded: narrow the pattern to see others.*
    pub const MOST_LOADED: &str = "100,000 keys loaded: narrow the pattern to see others.";

    /// *Refresh*
    pub const REFRESH: &str = "Refresh";

    /// *New key*
    pub const NEW_KEY: &str = "New key";

    /// *More*
    pub const MORE: &str = "More";

    /// *Delete by pattern…*
    pub const DELETE_BY_PATTERN: &str = "Delete by pattern…";

    /// *Export keys…*
    pub const EXPORT_KEYS: &str = "Export keys…";

    /// *Import keys…*
    pub const IMPORT_KEYS: &str = "Import keys…";

    /// *Connect*
    pub const CONNECT: &str = "Connect";

    /// *Retry*
    pub const RETRY: &str = "Retry";

    /// *Cancel*
    pub const CANCEL: &str = "Cancel";

    /// *Pattern*
    pub const PATTERN: &str = "Pattern";

    /// *Type*
    pub const TYPE_FILTER: &str = "Type";

    /// *Keys*
    pub const TABLE: &str = "Keys";

    /// The texts of `columns`.
    pub mod columns {
        /// *Key*
        pub const KEY: &str = "Key";

        /// *Type*
        pub const TYPE: &str = "Type";

        /// *Expiry*
        pub const EXPIRY: &str = "Expiry";

        /// *Size*
        pub const SIZE: &str = "Size";
    }

    /// *gone*
    pub const GONE: &str = "gone";

    /// The texts of `menu`.
    pub mod menu {
        /// *Open*
        pub const OPEN: &str = "Open";

        /// *Rename…*
        pub const RENAME: &str = "Rename…";

        /// *Copy to…*
        pub const COPY: &str = "Copy to…";

        /// *Set expiry…*
        pub const SET_EXPIRY: &str = "Set expiry…";

        /// *Make persistent*
        pub const PERSIST: &str = "Make persistent";

        /// *Copy name*
        pub const COPY_NAME: &str = "Copy name";

        /// *Export…*
        pub const EXPORT: &str = "Export…";

        /// *Pin*
        pub const PIN: &str = "Pin";

        /// *Delete key…*
        pub const DELETE: &str = "Delete key…";
    }

    /// `${database} has no keys.`
    #[must_use]
    pub fn empty_database(database: &str) -> String {
        format!("{database} has no keys.")
    }

    /// `No keys match \`${pattern}\`.`
    #[must_use]
    pub fn no_match(pattern: &str) -> String {
        format!("No keys match `{pattern}`.")
    }

    /// `No keys of type ${type} match \`${pattern}\`.`
    #[must_use]
    pub fn no_match_of_type(type_: &str, pattern: &str) -> String {
        format!("No keys of type {type_} match `{pattern}`.")
    }

    /// `No keys found among the about ${groupThousands(scanned)} scanned of ${groupThousands(total)}.`
    #[must_use]
    pub fn none_yet(scanned: f64, total: f64) -> String {
        format!("No keys found among the about {} scanned of {}.", group_thousands(scanned), group_thousands(total))
    }

    /// `${groupThousands(loaded)} of ${count(total, 'key', 'keys')}`
    #[must_use]
    pub fn count_incomplete(loaded: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(loaded), count(total, "key", "keys"))
    }

    /// count(loaded, 'key', 'keys')
    #[must_use]
    pub fn count_complete(loaded: f64) -> String {
        count(loaded, "key", "keys")
    }

    /// `${count(found, 'key', 'keys')} found · about ${groupThousands(scanned)} of ${groupThousands(total)} scanned`
    #[must_use]
    pub fn found_incomplete(found: f64, scanned: f64, total: f64) -> String {
        format!(
            "{} found · about {} of {} scanned",
            count(found, "key", "keys"),
            group_thousands(scanned),
            group_thousands(total)
        )
    }

    /// `${groupThousands(found)} of ${count(total, 'key', 'keys')}`
    #[must_use]
    pub fn found_complete(found: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(found), count(total, "key", "keys"))
    }
}
