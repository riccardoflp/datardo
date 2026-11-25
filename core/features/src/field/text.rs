//! Ported from `src/features/field/text.ts`
//! The text of the interface of the column actions, word for word as the cards of the field area write it (R10.1).

use datardo_shared::text_units::group_thousands;

/// `3 documents`, `1 document`, with thousands separators.
#[must_use]
pub fn documents_text(count: f64) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { "document" } else { "documents" })
}

/// The texts of `commands`.
pub mod commands {
    /// *Rename field…*
    pub const RENAME: &str = "Rename field…";

    /// *Remove field…*
    pub const REMOVE: &str = "Remove field…";

    /// *Convert type…*
    pub const CONVERT: &str = "Convert type…";
}

/// The texts of `tooltips`.
pub mod tooltips {
    /// *$rename in the documents matching the filter*
    pub const RENAME: &str = "$rename in the documents matching the filter";

    /// *$unset in the documents matching the filter*
    pub const REMOVE: &str = "$unset in the documents matching the filter";

    /// *Convert the values ($convert) in the documents matching the filter*
    pub const CONVERT: &str = "Convert the values ($convert) in the documents matching the filter";
}

/// `<scope>`: *of people* for an empty filter, *matching the filter* otherwise.
#[must_use]
pub fn scope(collection: &str, empty: bool) -> String {
    if empty { format!("of {collection}") } else { "matching the filter".to_owned() }
}

/// `The connection ${connection} is read-only.`
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}

/// *Views are read-only.*
pub const VIEW: &str = "Views are read-only.";

/// *Invalid query syntax — check the highlighted field.*
pub const INVALID_FILTER: &str = "Invalid query syntax — check the highlighted field.";

/// `${field}: ${reason}.`
#[must_use]
pub fn invalid_path(field: &str, reason: &str) -> String {
    format!("{field}: {reason}.")
}

/// `${label} is a field of the elements of the array ${array}: ${action} can't change fields inside arrays.`
#[must_use]
pub fn array_element(label: &str, array: &str, action: &str) -> String {
    format!("{label} is a field of the elements of the array {array}: {action} can't change fields inside arrays.")
}

/// *Use Update many with a pipeline that rewrites the array, e.g. [ { $set: { items: { $map: { input: "$items", in: … } } } } ].*
pub const ARRAY_ADVICE: &str = "Use Update many with a pipeline that rewrites the array, e.g. [ { $set: { items: { $map: { input: \"$items\", in: … } } } } ].";

/// `No document ${scope} has ${field}.`
#[must_use]
pub fn no_field(scope: &str, field: &str) -> String {
    format!("No document {scope} has {field}.")
}

/// *The filter is empty, so every document of the collection is affected.*
pub const EMPTY_FILTER: &str = "The filter is empty, so every document of the collection is affected.";

/// The texts of `paths`.
pub mod paths {
    /// *Enter a field name*
    pub const ENTER_NAME: &str = "Enter a field name";

    /// `"${path}" has an empty part: write names separated by single dots`
    #[must_use]
    pub fn empty_part(path: &str) -> String {
        format!("\"{path}\" has an empty part: write names separated by single dots")
    }

    /// *Field names can't start with $*
    pub const DOLLAR: &str = "Field names can't start with $";

    /// *_id can't be changed*
    pub const ID: &str = "_id can't be changed";

    /// *Enter a different name*
    pub const DIFFERENT: &str = "Enter a different name";

    /// `${from} and ${to} are on the same path: a field can't be moved inside itself or its parent`
    #[must_use]
    pub fn same_path(from: &str, to: &str) -> String {
        format!("{from} and {to} are on the same path: a field can't be moved inside itself or its parent")
    }
}

/// The texts of `rename`.
pub mod rename {
    use crate::field::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Rename ${field}`
    #[must_use]
    pub fn title(field: &str) -> String {
        format!("Rename {field}")
    }

    /// `New name of ${field} in the documents ${scope} (a dotted path moves it into a sub-document)`
    #[must_use]
    pub fn prompt(field: &str, scope: &str) -> String {
        format!("New name of {field} in the documents {scope} (a dotted path moves it into a sub-document)")
    }

    /// *Rename*
    pub const BUTTON: &str = "Rename";

    /// `Rename ${field} to ${to} in ${documentsText(count)} ${scope}?`
    #[must_use]
    pub fn question(field: &str, to: &str, count: f64, scope: &str) -> String {
        format!("Rename {field} to {to} in {} {scope}?", documents_text(count))
    }

    /// count === 1 ? `1 document already has ${to}: its value is replaced by that of ${field}.` : `${groupThousands(count)} documents already have ${to}: its value is replaced by that of ${field}.`
    #[must_use]
    pub fn overwrites(count: f64, to: &str, field: &str) -> String {
        if count == 1.0 {
            format!("1 document already has {to}: its value is replaced by that of {field}.")
        } else {
            format!("{} documents already have {to}: its value is replaced by that of {field}.", group_thousands(count))
        }
    }

    /// count === 1 ? `1 document with ${field} or ${to} inside an array is left out: $rename can't go through arrays.` : `${groupThousands(count)} documents with ${field} or ${to} inside an array are left out: $rename can't go through arrays.`
    #[must_use]
    pub fn left_out(count: f64, field: &str, to: &str) -> String {
        if count == 1.0 {
            format!("1 document with {field} or {to} inside an array is left out: $rename can't go through arrays.")
        } else {
            format!(
                "{} documents with {field} or {to} inside an array are left out: $rename can't go through arrays.",
                group_thousands(count)
            )
        }
    }

    /// *Rename*
    pub const CONFIRM: &str = "Rename";

    /// *Rename in all*
    pub const CONFIRM_ALL: &str = "Rename in all";

    /// *$rename*
    pub const ACTION: &str = "$rename";

    /// `Rename field ${field} to ${to}`
    #[must_use]
    pub fn undo(field: &str, to: &str) -> String {
        format!("Rename field {field} to {to}")
    }

    /// `Renamed ${field} to ${to} in ${documentsText(count)} of ${collection}.`
    #[must_use]
    pub fn done(field: &str, to: &str, count: f64, collection: &str) -> String {
        format!("Renamed {field} to {to} in {} of {collection}.", documents_text(count))
    }

    /// `move the column ${field} of ${namespace} to ${to} in its columns' layout`
    #[must_use]
    pub fn layout_step(field: &str, to: &str, namespace: &str) -> String {
        format!("move the column {field} of {namespace} to {to} in its columns' layout")
    }
}

/// The texts of `remove`.
pub mod remove {
    use crate::field::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Remove ${field} from ${documentsText(count)} ${scope}?`
    #[must_use]
    pub fn question(field: &str, count: f64, scope: &str) -> String {
        format!("Remove {field} from {} {scope}?", documents_text(count))
    }

    /// `Remove ${label} from the elements of ${array} in ${documentsText(count)} ${scope}?`
    #[must_use]
    pub fn question_elements(label: &str, array: &str, count: f64, scope: &str) -> String {
        format!("Remove {label} from the elements of {array} in {} {scope}?", documents_text(count))
    }

    /// count === 1 ? `1 document where ${field} is inside an array is left out: remove it from the elements with Update many and $[].` : `${groupThousands(count)} documents where ${field} is inside an array are left out: remove it from the elements with Update many and $[].`
    #[must_use]
    pub fn left_out(count: f64, field: &str) -> String {
        if count == 1.0 {
            format!(
                "1 document where {field} is inside an array is left out: remove it from the elements with Update many and $[]."
            )
        } else {
            format!(
                "{} documents where {field} is inside an array are left out: remove it from the elements with Update many and $[].",
                group_thousands(count)
            )
        }
    }

    /// count === 1 ? `1 document where ${array} isn't an array is left out.` : `${groupThousands(count)} documents where ${array} isn't an array are left out.`
    #[must_use]
    pub fn left_out_elements(count: f64, array: &str) -> String {
        if count == 1.0 {
            format!("1 document where {array} isn't an array is left out.")
        } else {
            format!("{} documents where {array} isn't an array are left out.", group_thousands(count))
        }
    }

    /// *Remove*
    pub const CONFIRM: &str = "Remove";

    /// *Remove in all*
    pub const CONFIRM_ALL: &str = "Remove in all";

    /// `Remove field ${label}`
    #[must_use]
    pub fn undo(label: &str) -> String {
        format!("Remove field {label}")
    }

    /// `Removed ${label} from ${documentsText(count)} of ${collection}.`
    #[must_use]
    pub fn done(label: &str, count: f64, collection: &str) -> String {
        format!("Removed {label} from {} of {collection}.", documents_text(count))
    }

    /// `remove the column ${label} from the columns' layout of ${namespace}`
    #[must_use]
    pub fn layout_step(label: &str, namespace: &str) -> String {
        format!("remove the column {label} from the columns' layout of {namespace}")
    }
}

/// The texts of `convert`.
pub mod convert {
    use crate::field::text::documents_text;
    use datardo_shared::text_units::group_thousands;

    /// `Convert ${field}`
    #[must_use]
    pub fn title(field: &str) -> String {
        format!("Convert {field}")
    }

    /// *Type to convert the values to*
    pub const LINE: &str = "Type to convert the values to";

    /// `now: string 1,204 · int 3`: the types of the values and how many of each.
    #[must_use]
    pub fn now(counts: &[(String, f64)]) -> String {
        let parts: Vec<String> =
            counts.iter().map(|(type_, count)| format!("{type_} {}", group_thousands(*count))).collect();
        format!("now: {}", parts.join(" · "))
    }

    /// *Convert*
    pub const BUTTON: &str = "Convert";

    /// `Convert ${field} to ${type} in ${documentsText(count)} ${scope}?`
    #[must_use]
    pub fn question(field: &str, type_: &str, count: f64, scope: &str) -> String {
        format!("Convert {field} to {type_} in {} {scope}?", documents_text(count))
    }

    /// *Values that can't be converted keep their value and type; null and arrays are left as they are.*
    pub const KEEP: &str =
        "Values that can't be converted keep their value and type; null and arrays are left as they are.";

    /// count === 1 ? `1 document where ${field} is inside an array is left out.` : `${groupThousands(count)} documents where ${field} is inside an array are left out.`
    #[must_use]
    pub fn left_out(count: f64, field: &str) -> String {
        if count == 1.0 {
            format!("1 document where {field} is inside an array is left out.")
        } else {
            format!("{} documents where {field} is inside an array are left out.", group_thousands(count))
        }
    }

    /// *Convert*
    pub const CONFIRM: &str = "Convert";

    /// *Convert in all*
    pub const CONFIRM_ALL: &str = "Convert in all";

    /// *Convert type*
    pub const ACTION: &str = "Convert type";

    /// `No value of ${field} ${scope} needs converting to ${type}: null, missing values and arrays are left as they are.`
    #[must_use]
    pub fn nothing(field: &str, scope: &str, type_: &str) -> String {
        format!(
            "No value of {field} {scope} needs converting to {type_}: null, missing values and arrays are left as they are."
        )
    }

    /// `Convert field ${field} to ${type}`
    #[must_use]
    pub fn undo(field: &str, type_: &str) -> String {
        format!("Convert field {field} to {type_}")
    }

    /// `Converted ${field} to ${type} in ${documentsText(count)} of ${collection}.`
    #[must_use]
    pub fn done(field: &str, type_: &str, count: f64, collection: &str) -> String {
        format!("Converted {field} to {type_} in {} of {collection}.", documents_text(count))
    }

    /// count === 1 ? "1 value couldn't be converted and kept its type." : `${groupThousands(count)} values couldn't be converted and kept their type.`
    #[must_use]
    pub fn not_converted(count: f64) -> String {
        if count == 1.0 {
            "1 value couldn't be converted and kept its type.".to_owned()
        } else {
            format!("{} values couldn't be converted and kept their type.", group_thousands(count))
        }
    }
}

/// *Undo*
pub const UNDO_BUTTON: &str = "Undo";
