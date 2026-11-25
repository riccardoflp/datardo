//! Ported from `src/features/table/parts/formatting-text.ts`
//! The text of conditional formatting, word for word as the cards of the table area write it (R10.1): the Formatting
//! view and its sections, field rules and their legend, moving rules between sections, and the formatting files. It is
//! part of the area's `text` (`src/features/table/text.ts`), which spreads it.

use datardo_shared::text_units::js_number_text;

/// How many rules, as a list of scopes and a notification say it: *1 rule*, *3 rules*.
fn rules(count: f64) -> String {
    format!("{} rule{}", js_number_text(count), if count == 1.0 { "" } else { "s" })
}

/// The legend of a field rule (`table.format-field`).
pub mod legend {
    use datardo_shared::text_units::js_number_text;

    /// `${field} has ${String(count)} values on this page: the colors repeat.`
    #[must_use]
    pub fn repeats(field: &str, count: f64) -> String {
        format!("{field} has {} values on this page: the colors repeat.", js_number_text(count))
    }
}

/// The texts of `formatting`.
pub mod formatting {
    use datardo_shared::text_units::js_number_text;

    /// *Formatting rules*
    pub const TITLE: &str = "Formatting rules";

    /// *Add rule…*
    pub const ADD_RULE: &str = "Add rule…";

    /// *Condition…*
    pub const CONDITION: &str = "Condition…";

    /// *Color the row or a cell of the documents matching a filter*
    pub const CONDITION_TIP: &str = "Color the row or a cell of the documents matching a filter";

    /// `by ${field}`
    #[must_use]
    pub fn by_field(field: &str) -> String {
        format!("by {field}")
    }

    /// *By field…*
    pub const BY_FIELD_ENTRY: &str = "By field…";

    /// *Color by a field's values: true and false, a scale for numbers and dates, a color per value*
    pub const BY_FIELD_TIP: &str =
        "Color by a field's values: true and false, a scale for numbers and dates, a color per value";

    /// *Hide formatting*
    pub const HIDE: &str = "Hide formatting";

    /// *Show the tables without colors; the rules stay as they are*
    pub const HIDE_TIP: &str = "Show the tables without colors; the rules stay as they are";

    /// *Show formatting*
    pub const SHOW: &str = "Show formatting";

    /// *Color the tables again by the rules*
    pub const SHOW_TIP: &str = "Color the tables again by the rules";

    /// *More formatting actions*
    pub const MORE_HEAD: &str = "More formatting actions";

    /// *No formatting rules. Add one, or use Color by this field or Format cells… in a column header's menu.*
    pub const NONE: &str =
        "No formatting rules. Add one, or use Color by this field or Format cells… in a column header's menu.";

    /// *A collection keeps at most 100 formatting rules.*
    pub const TOO_MANY: &str = "A collection keeps at most 100 formatting rules.";

    /// *Formatting rules of the collection*
    pub const LIST: &str = "Formatting rules of the collection";

    /// *Row*
    pub const ROW: &str = "Row";

    /// *Turn off*
    pub const TURN_OFF: &str = "Turn off";

    /// *Turn on*
    pub const TURN_ON: &str = "Turn on";

    /// *Drag to reorder*
    pub const DRAG: &str = "Drag to reorder";

    /// `More actions for ${summary}`
    #[must_use]
    pub fn more(summary: &str) -> String {
        format!("More actions for {summary}")
    }

    /// *Move up*
    pub const MOVE_UP: &str = "Move up";

    /// *Move down*
    pub const MOVE_DOWN: &str = "Move down";

    /// *Remove*
    pub const REMOVE: &str = "Remove";

    /// *Remove rule*
    pub const REMOVE_RULE: &str = "Remove rule";

    /// `The row when the document matches ${condition}`
    #[must_use]
    pub fn row_tip(condition: &str) -> String {
        format!("The row when the document matches {condition}")
    }

    /// `The cell of ${field} when the document matches ${condition}`
    #[must_use]
    pub fn cell_tip(field: &str, condition: &str) -> String {
        format!("The cell of {field} when the document matches {condition}")
    }

    /// `The row by the value of ${field}`
    #[must_use]
    pub fn row_by_tip(field: &str) -> String {
        format!("The row by the value of {field}")
    }

    /// `The cell of ${cell} by the value of ${field}`
    #[must_use]
    pub fn cell_by_tip(cell: &str, field: &str) -> String {
        format!("The cell of {cell} by the value of {field}")
    }

    /// `No ${field} in this table.`
    #[must_use]
    pub fn absent(field: &str) -> String {
        format!("No {field} in this table.")
    }

    /// *Drag to reorder, or into another section: the first rule that gives a color wins · click to edit · F2 to name*
    pub const HOW_TO: &str =
        "Drag to reorder, or into another section: the first rule that gives a color wins · click to edit · F2 to name";

    /// *Name*
    pub const NAME: &str = "Name";

    /// *Name*
    pub const NAME_PLACEHOLDER: &str = "Name";

    /// *A name for the rule, shown in place of its condition or field*
    pub const NAME_TIP: &str = "A name for the rule, shown in place of its condition or field";

    /// *Color the cell of*
    pub const CELL_OF: &str = "Color the cell of";

    /// *The field whose cell is colored; empty: the document's whole row*
    pub const CELL_OF_TIP: &str = "The field whose cell is colored; empty: the document's whole row";

    /// *Row*
    pub const CELL_OF_PLACEHOLDER: &str = "Row";

    /// *When the document matches*
    pub const MATCHES: &str = "When the document matches";

    /// *{ status: "failed" } — a filter, as in the query bar*
    pub const MATCHES_PLACEHOLDER: &str = "{ status: \"failed\" } — a filter, as in the query bar";

    /// *Color*
    pub const COLOR: &str = "Color";

    /// *A field can not start with $.*
    pub const FIELD_DOLLAR: &str = "A field can not start with $.";

    /// `Formatting: ${rule} (${color})`
    #[must_use]
    pub fn tooltip_line(rule: &str, color: &str) -> String {
        format!("Formatting: {rule} ({color})")
    }

    /// *scale*
    pub const SCALE: &str = "scale";

    /// `Formatting (${String(count)})`
    #[must_use]
    pub fn count(count: f64) -> String {
        format!("Formatting ({})", js_number_text(count))
    }

    /// *Formatting (off)*
    pub const OFF: &str = "Formatting (off)";

    /// *Formatting*
    pub const BUTTON: &str = "Formatting";

    /// *Color the rows and cells by rules, in the inspector island*
    pub const BUTTON_TIP: &str = "Color the rows and cells by rules, in the inspector island";

    /// *Format cells…*
    pub const FORMAT_CELLS: &str = "Format cells…";

    /// `Color the cells of ${field} when the document matches a condition`
    #[must_use]
    pub fn format_cells_tip(field: &str) -> String {
        format!("Color the cells of {field} when the document matches a condition")
    }

    /// `save the formatting rules of ${collection}`
    #[must_use]
    pub fn save_step(collection: &str) -> String {
        format!("save the formatting rules of {collection}")
    }

    /// `save the formatting rules of the database ${database}`
    #[must_use]
    pub fn save_database_step(database: &str) -> String {
        format!("save the formatting rules of the database {database}")
    }

    /// `save the formatting rules of the connection ${connection}`
    #[must_use]
    pub fn save_connection_step(connection: &str) -> String {
        format!("save the formatting rules of the connection {connection}")
    }

    /// *save the formatting rules for everywhere*
    pub const SAVE_EVERYWHERE_STEP: &str = "save the formatting rules for everywhere";

    /// `leave ${rules} out of ${collection}`
    #[must_use]
    pub fn leave_out_step(rules: &str, collection: &str) -> String {
        format!("leave {rules} out of {collection}")
    }

    /// `color ${collection} by ${rules} again`
    #[must_use]
    pub fn take_again_step(collection: &str, rules: &str) -> String {
        format!("color {collection} by {rules} again")
    }

    /// *Add a formatting rule*
    pub const ADD_TITLE: &str = "Add a formatting rule";

    /// *Change the formatting rules*
    pub const EDIT_TITLE: &str = "Change the formatting rules";

    /// *hide formatting*
    pub const HIDE_STEP: &str = "hide formatting";

    /// *show formatting*
    pub const SHOW_STEP: &str = "show formatting";

    /// *It changes how the table is shown, not a deployment.*
    pub const CANNOT_UNDO: &str = "It changes how the table is shown, not a deployment.";

    /// *Add formatting rule…*
    pub const COMMAND_ADD: &str = "Add formatting rule…";

    /// What **Remove connection…** deletes of them (`connection.remove`).
    #[must_use]
    pub fn rules_count(count: f64) -> String {
        format!("{} formatting rules", js_number_text(count))
    }

    /// `delete the ${String(count)} formatting rules of ${name}`
    #[must_use]
    pub fn delete_of(count: f64, name: &str) -> String {
        format!("delete the {} formatting rules of {name}", js_number_text(count))
    }
}

/// The four sections of the Formatting view (`table.format-scopes`).
pub mod sections {
    use datardo_shared::text_units::js_number_text;

    /// *This collection*
    pub const COLLECTION: &str = "This collection";

    /// `Database ${name}`
    #[must_use]
    pub fn database(name: &str) -> String {
        format!("Database {name}")
    }

    /// `Connection ${name}`
    #[must_use]
    pub fn connection(name: &str) -> String {
        format!("Connection {name}")
    }

    /// *Everywhere*
    pub const GLOBAL: &str = "Everywhere";

    /// *Rules for this collection only*
    pub const COLLECTION_TIP: &str = "Rules for this collection only";

    /// *Rules for every collection of this database*
    pub const DATABASE_TIP: &str = "Rules for every collection of this database";

    /// *Rules for every collection of this connection*
    pub const CONNECTION_TIP: &str = "Rules for every collection of this connection";

    /// *Rules for every collection of every connection*
    pub const GLOBAL_TIP: &str = "Rules for every collection of every connection";

    /// *Leave these rules out of this collection's table*
    pub const LEAVE_OUT: &str = "Leave these rules out of this collection's table";

    /// *Color this collection's table by these rules too*
    pub const TAKE_AGAIN: &str = "Color this collection's table by these rules too";

    /// (count === 0 ? 'no rules' : String(count))
    #[must_use]
    pub fn count(count: f64) -> String {
        if count == 0.0 { "no rules".to_owned() } else { js_number_text(count) }
    }

    /// `${section} keeps at most 100 formatting rules.`
    #[must_use]
    pub fn full(section: &str) -> String {
        format!("{section} keeps at most 100 formatting rules.")
    }

    /// How a step names the rules of a section: `the rules of the database shop`.
    pub const OWN_RULES: &str = "its own rules";

    /// `the rules of the database ${name}`
    #[must_use]
    pub fn database_rules(name: &str) -> String {
        format!("the rules of the database {name}")
    }

    /// `the rules of the connection ${name}`
    #[must_use]
    pub fn connection_rules(name: &str) -> String {
        format!("the rules of the connection {name}")
    }

    /// *the rules for everywhere*
    pub const GLOBAL_RULES: &str = "the rules for everywhere";

    /// How a step names a section: `the database Local / shop`.
    #[must_use]
    pub fn database_place(place: &str) -> String {
        format!("the database {place}")
    }

    /// `the connection ${name}`
    #[must_use]
    pub fn connection_place(name: &str) -> String {
        format!("the connection {name}")
    }

    /// *everywhere*
    pub const GLOBAL_PLACE: &str = "everywhere";
}

/// Moving and copying a rule to another section (`table.move-format-rule`).
pub mod moves {
    /// *Move to*
    pub const MOVE_TO: &str = "Move to";

    /// *The rule leaves this scope for another*
    pub const MOVE_TO_TIP: &str = "The rule leaves this scope for another";

    /// *Copy to*
    pub const COPY_TO: &str = "Copy to";

    /// *A copy of the rule in another scope*
    pub const COPY_TO_TIP: &str = "A copy of the rule in another scope";

    /// *This collection*
    pub const THIS_COLLECTION: &str = "This collection";

    /// *This database*
    pub const THIS_DATABASE: &str = "This database";

    /// *This connection*
    pub const THIS_CONNECTION: &str = "This connection";

    /// *Everywhere*
    pub const EVERYWHERE: &str = "Everywhere";

    /// *Move a formatting rule*
    pub const MOVE_TITLE: &str = "Move a formatting rule";

    /// *Copy a formatting rule*
    pub const COPY_TITLE: &str = "Copy a formatting rule";

    /// `move a formatting rule from ${from} to ${to}`
    #[must_use]
    pub fn move_step(from: &str, to: &str) -> String {
        format!("move a formatting rule from {from} to {to}")
    }

    /// `copy a formatting rule from ${from} to ${to}`
    #[must_use]
    pub fn copy_step(from: &str, to: &str) -> String {
        format!("copy a formatting rule from {from} to {to}")
    }
}

/// An open field rule (`table.edit-field-rule`) and **Color by this field** (`table.color-by-field`).
pub mod field_rule {
    /// *Color by this field*
    pub const COLOR_BY_FIELD: &str = "Color by this field";

    /// `Color the table by the values of ${field}: true and false, a scale for numbers and dates, a color per value`
    #[must_use]
    pub fn color_by_field_tip(field: &str) -> String {
        format!(
            "Color the table by the values of {field}: true and false, a scale for numbers and dates, a color per value"
        )
    }

    /// *Color by a field*
    pub const ADD_TITLE: &str = "Color by a field";

    /// *Field*
    pub const FIELD: &str = "Field";

    /// *The field whose values choose the color*
    pub const FIELD_TIP: &str = "The field whose values choose the color";

    /// *field*
    pub const FIELD_PLACEHOLDER: &str = "field";

    /// *Type the field whose values choose the color.*
    pub const FIELD_EMPTY: &str = "Type the field whose values choose the color.";

    /// *Color*
    pub const TARGET: &str = "Color";

    /// *What the value colors*
    pub const TARGET_TIP: &str = "What the value colors";

    /// *The cell*
    pub const CELL: &str = "The cell";

    /// *The whole row*
    pub const ROW: &str = "The whole row";

    /// *As*
    pub const AS: &str = "As";

    /// *How the values are colored; Automatic decides from the values of the page*
    pub const AS_TIP: &str = "How the values are colored; Automatic decides from the values of the page";

    /// `Automatic (${chosen})`
    #[must_use]
    pub fn automatic(chosen: &str) -> String {
        format!("Automatic ({chosen})")
    }

    /// *A color per value*
    pub const VALUES: &str = "A color per value";

    /// *A scale, for numbers and dates*
    pub const SCALE: &str = "A scale, for numbers and dates";

    /// *True and false*
    pub const BOOLEAN: &str = "True and false";

    /// *Swap colors*
    pub const SWAP: &str = "Swap colors";

    /// *True and false exchange their colors*
    pub const SWAP_TIP: &str = "True and false exchange their colors";

    /// *Scale*
    pub const SCALE_KIND: &str = "Scale";

    /// *The colors of the scale*
    pub const SCALE_KIND_TIP: &str = "The colors of the scale";

    /// *One color, stronger as the value grows*
    pub const ONE_COLOR: &str = "One color, stronger as the value grows";

    /// *Red to green*
    pub const RED_TO_GREEN: &str = "Red to green";

    /// *Green to red*
    pub const GREEN_TO_RED: &str = "Green to red";

    /// *Scale color*
    pub const SCALE_COLOR: &str = "Scale color";

    /// *First end*
    pub const MIN: &str = "First end";

    /// *Last end*
    pub const MAX: &str = "Last end";

    /// *The value that gets the first color; smaller values get it too. Empty: the smallest of each page*
    pub const MIN_TIP: &str =
        "The value that gets the first color; smaller values get it too. Empty: the smallest of each page";

    /// *The value that gets the last color; larger values get it too. Empty: the largest of each page*
    pub const MAX_TIP: &str =
        "The value that gets the last color; larger values get it too. Empty: the largest of each page";

    /// *An end is a number or a date, such as 0 or ISODate("2024-01-01T00:00:00Z").*
    pub const END_PROBLEM: &str = "An end is a number or a date, such as 0 or ISODate(\"2024-01-01T00:00:00Z\").";

    /// *From this page*
    pub const FROM_PAGE: &str = "From this page";

    /// *Take the smallest and the largest value of this page as the scale's ends*
    pub const FROM_PAGE_TIP: &str = "Take the smallest and the largest value of this page as the scale's ends";

    /// `A scale from ${from} to ${to}`
    #[must_use]
    pub fn scale_bar(from: &str, to: &str) -> String {
        format!("A scale from {from} to {to}")
    }

    /// *Palette*
    pub const PALETTE: &str = "Palette";

    /// *Where the values that are not pinned take their colors*
    pub const PALETTE_TIP: &str = "Where the values that are not pinned take their colors";

    /// *All colors*
    pub const ALL_COLORS: &str = "All colors";

    /// `Shades of ${color.toLowerCase()}`
    #[must_use]
    pub fn shades_of(color: &str) -> String {
        format!("Shades of {}", color.to_lowercase())
    }

    /// `Values of ${field}`
    #[must_use]
    pub fn legend(field: &str) -> String {
        format!("Values of {field}")
    }

    /// *Pinned*
    pub const PINNED: &str = "Pinned";

    /// *Unpin*
    pub const UNPIN: &str = "Unpin";

    /// *The value takes a color of the palette again*
    pub const UNPIN_TIP: &str = "The value takes a color of the palette again";

    /// *Pin this value to a color*
    pub const PIN_TIP: &str = "Pin this value to a color";

    /// *Pinned to this color: choose another, or unpin*
    pub const PINNED_TIP: &str = "Pinned to this color: choose another, or unpin";

    /// `${tip}: ${value}`
    #[must_use]
    pub fn pin_choice(tip: &str, value: &str) -> String {
        format!("{tip}: {value}")
    }

    /// `Color of ${value}`
    #[must_use]
    pub fn color_of(value: &str) -> String {
        format!("Color of {value}")
    }

    /// *Pin a value…*
    pub const PIN_VALUE: &str = "Pin a value…";

    /// *Pin a value… "home", 42, true*
    pub const PIN_VALUE_PLACEHOLDER: &str = "Pin a value… \"home\", 42, true";

    /// *A value in mongosh syntax to give a color of its own (Enter); the page need not show it*
    pub const PIN_VALUE_TIP: &str =
        "A value in mongosh syntax to give a color of its own (Enter); the page need not show it";

    /// *A rule keeps at most 100 pinned values.*
    pub const TOO_MANY_PINS: &str = "A rule keeps at most 100 pinned values.";

    /// `No ${field} on this page.`
    #[must_use]
    pub fn no_values(field: &str) -> String {
        format!("No {field} on this page.")
    }
}

/// The texts of `formattingFile`.
pub mod formatting_file {
    /// *The file is larger than 1 MB: it is not a file of formatting rules.*
    pub const TOO_LARGE: &str = "The file is larger than 1 MB: it is not a file of formatting rules.";

    /// `The file is not JSON: ${message}`
    #[must_use]
    pub fn not_json(message: &str) -> String {
        format!("The file is not JSON: {message}")
    }

    /// *The file is not a file of formatting rules exported from Datardo or Mongoster.*
    pub const NOT_FORMATTING: &str = "The file is not a file of formatting rules exported from Datardo or Mongoster.";

    /// *The file was exported by a newer Datardo: update Datardo to import it.*
    pub const NEWER: &str = "The file was exported by a newer Datardo: update Datardo to import it.";

    /// How many rules: *1 rule*, *3 rules*.
    #[must_use]
    pub fn rules(count: f64) -> String {
        super::rules(count)
    }
}

/// *Export formatting…** (`table.export-formatting`).
pub mod export_file {
    use crate::table::parts::formatting_text::rules;

    /// *Export formatting…*
    pub const ENTRY: &str = "Export formatting…";

    /// *Write formatting rules to a file, to share them; nothing of the connection is in it*
    pub const TIP: &str = "Write formatting rules to a file, to share them; nothing of the connection is in it";

    /// *Export formatting*
    pub const TITLE: &str = "Export formatting";

    /// *Choose the rules to export*
    pub const CHOOSE: &str = "Choose the rules to export";

    /// *Next*
    pub const NEXT: &str = "Next";

    /// *Export*
    pub const BUTTON: &str = "Export";

    /// *Formatting rules (JSON)*
    pub const KIND: &str = "Formatting rules (JSON)";

    /// `Collection ${name}`
    #[must_use]
    pub fn collection(name: &str) -> String {
        format!("Collection {name}")
    }

    /// *There are no formatting rules to export.*
    pub const NO_RULES: &str = "There are no formatting rules to export.";

    /// `write ${path}`
    #[must_use]
    pub fn write(path: &str) -> String {
        format!("write {path}")
    }

    /// `${rules(count)} exported to ${file}. The file has nothing of the connection: no name, no address, no password.`
    #[must_use]
    pub fn exported(count: f64, file: &str) -> String {
        format!(
            "{} exported to {file}. The file has nothing of the connection: no name, no address, no password.",
            rules(count)
        )
    }

    /// `The formatting rules could not be exported: ${reason}`
    #[must_use]
    pub fn could_not_export(reason: &str) -> String {
        format!("The formatting rules could not be exported: {reason}")
    }

    /// *Nothing to undo in Datardo; the file is written where the user chose, replacing a file of that name.*
    pub const NOTHING_TO_UNDO: &str =
        "Nothing to undo in Datardo; the file is written where the user chose, replacing a file of that name.";
}

/// *Import formatting…** (`table.import-formatting`).
pub mod import_file {
    use datardo_shared::text_units::js_number_text;

    /// *Import formatting…*
    pub const ENTRY: &str = "Import formatting…";

    /// *Add the formatting rules of a file to the ones already here*
    pub const TIP: &str = "Add the formatting rules of a file to the ones already here";

    /// *Import formatting*
    pub const TITLE: &str = "Import formatting";

    /// *Import*
    pub const BUTTON: &str = "Import";

    /// *Formatting rules (JSON)*
    pub const KIND: &str = "Formatting rules (JSON)";

    /// *All files*
    pub const ALL_FILES: &str = "All files";

    /// *Choose the rules to import*
    pub const CHOOSE: &str = "Choose the rules to import";

    /// *Next*
    pub const NEXT: &str = "Next";

    /// *Where do the rules go? They are added after the ones already there*
    pub const WHERE: &str = "Where do the rules go? They are added after the ones already there";

    /// *Everywhere*
    pub const EVERYWHERE: &str = "Everywhere";

    /// *A connection*
    pub const A_CONNECTION: &str = "A connection";

    /// *A database*
    pub const A_DATABASE: &str = "A database";

    /// *A collection*
    pub const A_COLLECTION: &str = "A collection";

    /// `Collection shop.orders`, or `Collection orders` without a database.
    #[must_use]
    pub fn collection(database: Option<&str>, collection: &str) -> String {
        match database {
            None => format!("Collection {collection}"),
            Some(database) => format!("Collection {database}.{collection}"),
        }
    }

    /// *The same scopes*
    pub const SAME_SCOPES: &str = "The same scopes";

    /// `into ${collection}, ${database}, ${connection} and everywhere, each group in its own`
    #[must_use]
    pub fn same_scopes_tip(collection: &str, database: &str, connection: &str) -> String {
        format!("into {collection}, {database}, {connection} and everywhere, each group in its own")
    }

    /// `All into this collection`: the section's name with its first letter in lower case.
    #[must_use]
    pub fn all_into(section: &str) -> String {
        // `charAt(0)` of a character beyond the first plane is half of it, which `toLowerCase` leaves as it is.
        let mut characters = section.chars();
        match characters.next() {
            Some(first) if first.len_utf16() == 1 => {
                format!("All into {}{}", first.to_lowercase().collect::<String>(), characters.as_str())
            }
            _ => format!("All into {section}"),
        }
    }

    /// `add ${String(count)} formatting rule${count === 1 ? '' : 's'} to ${place}`
    #[must_use]
    pub fn add_step(count: f64, place: &str) -> String {
        format!("add {} formatting rule{} to {place}", js_number_text(count), if count == 1.0 { "" } else { "s" })
    }

    /// *The file has no formatting rules.*
    pub const NO_RULES: &str = "The file has no formatting rules.";

    /// `The file has no formatting rule that can be read (${String(count)} could not).`
    #[must_use]
    pub fn no_usable_rules(count: f64) -> String {
        format!("The file has no formatting rule that can be read ({} could not).", js_number_text(count))
    }

    /// `The file could not be read: ${reason}`
    #[must_use]
    pub fn unreadable(reason: &str) -> String {
        format!("The file could not be read: {reason}")
    }

    /// *the file is larger than 1 MB.*
    pub const TOO_LARGE_REASON: &str = "the file is larger than 1 MB.";

    /// *An imported rule is removed in the Formatting view.*
    pub const CANNOT_UNDO: &str = "An imported rule is removed in the Formatting view.";

    /// What the user reads after an import, as Mongoster says it (`importSummary`).
    #[must_use]
    pub fn summary(added: f64, already: f64, unreadable: f64, over: f64) -> String {
        let first =
            format!("Imported {} formatting rule{}", js_number_text(added), if added == 1.0 { "" } else { "s" });
        let already = if already == 0.0 {
            String::new()
        } else {
            format!(", {} {} already there", js_number_text(already), if already == 1.0 { "was" } else { "were" })
        };
        let mut parts = vec![format!("{first}{already}")];
        if unreadable != 0.0 {
            parts.push(format!("{} could not be read", super::rules(unreadable)));
        }
        if over != 0.0 {
            parts.push(format!("{} did not fit: a scope keeps at most 100", super::rules(over)));
        }
        format!("{}.", parts.join(". "))
    }
}
