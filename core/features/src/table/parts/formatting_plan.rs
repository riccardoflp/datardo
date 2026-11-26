//! Ported from `src/features/table/parts/formatting-plan.ts`
//! What the operations of conditional formatting share (`table.add-format-rule`, `table.edit-format-rule`,
//! `table.color-by-field`, `table.edit-field-rule`, `table.move-format-rule`, `table.import-formatting`): the
//! collection a rule belongs to, the rules of a scope from the app's state, new rule ids, and the app steps that save
//! the rules of a scope (`save the formatting rules of Local / shop / orders`, `… of the database Local / shop`, `… for
//! everywhere`) or what a collection leaves out, which the main process carries out in `formatting.json`
//! (`table.save-formatting`, `table.set-formatting-off`).

use crate::table::format_scopes::{ScopePlace, collection_rules, rule_ids};
use crate::table::text;
use crate::table::types::{TableCollection, collection_label};
use datardo_shared::feature::{AppStep, Context};
use datardo_shared::formatting_rules::{FormatRule, FormatScope, written_rules};
use datardo_shared::json::{Json, JsonObject, to_json};

/// The collection's own rules, as the app's state holds them now.
#[must_use]
pub fn own_rules(context: &Context, place: &TableCollection) -> Vec<FormatRule> {
    collection_rules(&context.state.table.formatting.kept, place)
}

fn app_step(text: String, action: &str, args: Json) -> AppStep {
    AppStep { text, on_failure: None, group: None, action: action.to_owned(), args }
}

/// The arguments that name a collection: its connection, database and name.
fn collection_args(place: &TableCollection) -> JsonObject {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::String(place.connection.clone()));
    args.insert("database".to_owned(), Json::String(place.database.clone()));
    args.insert("collection".to_owned(), Json::String(place.collection.clone()));
    args
}

/// The step that saves a collection's own rules, in their order.
#[must_use]
pub fn save_rules_step(context: &Context, place: &TableCollection, rules: &[FormatRule]) -> AppStep {
    let mut args = collection_args(place);
    args.insert("rules".to_owned(), Json::Array(written_rules(rules)));
    app_step(
        text::formatting::save_step(&collection_label(context, place)),
        "table.save-formatting",
        Json::Object(args),
    )
}

/// The name of a connection, as the steps and the sections say it: its saved name, else its id.
#[must_use]
pub fn connection_name(context: &Context, connection: &str) -> String {
    context
        .state
        .connections
        .saved
        .iter()
        .find(|each| each.saved.id.as_str() == connection)
        .map_or_else(|| connection.to_owned(), |each| each.saved.name.clone())
}

/// The collection of a scope's place of a collection.
fn collection_of_place(connection: &str, database: &str, collection: &str) -> TableCollection {
    TableCollection {
        connection: connection.to_owned(),
        database: database.to_owned(),
        collection: collection.to_owned(),
    }
}

/// How a step names the place of a scope: `Local / shop / orders`, `the database Local / shop`, `everywhere`.
#[must_use]
pub fn place_label(context: &Context, place: &ScopePlace) -> String {
    match place {
        ScopePlace::Collection { connection, database, collection } => {
            collection_label(context, &collection_of_place(connection, database, collection))
        }
        ScopePlace::Database { connection, database } => {
            text::sections::database_place(&format!("{} / {database}", connection_name(context, connection)))
        }
        ScopePlace::Connection { connection } => {
            text::sections::connection_place(&connection_name(context, connection))
        }
        ScopePlace::Global => text::sections::GLOBAL_PLACE.to_owned(),
    }
}

/// The rules of a scope's place that a step saves.
#[derive(Clone, PartialEq, Debug)]
pub struct ScopeSave {
    /// The place.
    pub place: ScopePlace,
    /// Its rules after the step, in their order.
    pub rules: Vec<FormatRule>,
}

/// A scope's place and its rules as the action `table.save-formatting` reads them.
fn saved_place(save: &ScopeSave) -> Json {
    let mut saved = match to_json(&save.place) {
        Json::Object(place) => place,
        _ => JsonObject::new(),
    };
    saved.insert("rules".to_owned(), Json::Array(written_rules(&save.rules)));
    Json::Object(saved)
}

/// The step that saves the rules of several scopes at once, with its text: a move saves the two it changes.
#[must_use]
pub fn save_scopes_step(step_text: &str, saves: &[ScopeSave]) -> AppStep {
    let mut args = JsonObject::new();
    args.insert("saves".to_owned(), Json::Array(saves.iter().map(saved_place).collect()));
    app_step(step_text.to_owned(), "table.save-formatting", Json::Object(args))
}

/// The step that saves the rules of one scope: `save the formatting rules of the database Local / shop`.
#[must_use]
pub fn save_scope_step(context: &Context, place: &ScopePlace, rules: &[FormatRule]) -> AppStep {
    let step_text = match place {
        ScopePlace::Collection { connection, database, collection } => {
            return save_rules_step(context, &collection_of_place(connection, database, collection), rules);
        }
        ScopePlace::Database { connection, database } => {
            text::formatting::save_database_step(&format!("{} / {database}", connection_name(context, connection)))
        }
        ScopePlace::Connection { connection } => {
            text::formatting::save_connection_step(&connection_name(context, connection))
        }
        ScopePlace::Global => text::formatting::SAVE_EVERYWHERE_STEP.to_owned(),
    };
    save_scopes_step(&step_text, &[ScopeSave { place: place.clone(), rules: rules.to_vec() }])
}

/// How a step names the rules of a section a collection leaves out or takes again: `the rules of the database shop`.
fn rules_words(context: &Context, scope: FormatScope, place: &TableCollection) -> String {
    match scope {
        FormatScope::Collection => text::sections::OWN_RULES.to_owned(),
        FormatScope::Database => text::sections::database_rules(&place.database),
        FormatScope::Connection => text::sections::connection_rules(&connection_name(context, &place.connection)),
        FormatScope::Global => text::sections::GLOBAL_RULES.to_owned(),
    }
}

/// A change of a section's checkbox: the scope, whether it is now left out, and every scope then left out.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OffChange {
    /// The scope of the section.
    pub scope: FormatScope,
    /// Whether its rules are now left out.
    pub left_out: bool,
    /// Every scope the collection then leaves out.
    pub off: Vec<FormatScope>,
}

/// The step of a section's checkbox: `leave the rules of the database shop out of Local / shop / orders`, or `color
/// Local / shop / orders by the rules of the database shop again`; `off` is every scope the collection then leaves
/// out.
#[must_use]
pub fn scopes_off_step(context: &Context, place: &TableCollection, change: &OffChange) -> AppStep {
    let label = collection_label(context, place);
    let words = rules_words(context, change.scope, place);
    let step_text = if change.left_out {
        text::formatting::leave_out_step(&words, &label)
    } else {
        text::formatting::take_again_step(&label, &words)
    };
    let mut args = collection_args(place);
    args.insert("off".to_owned(), to_json(&change.off));
    app_step(step_text, "table.set-formatting-off", Json::Object(args))
}

/// A whole number written in base 36, as `toString(36)` writes it.
fn base36(mut value: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut written = Vec::new();
    loop {
        written.push(DIGITS[usize::try_from(value % 36).unwrap_or_default()]);
        value /= 36;
        if value == 0 {
            break;
        }
    }
    written.reverse();
    String::from_utf8(written).unwrap_or_default()
}

/// `count` new rule ids that no rule Datardo keeps has, from the time: `f-<time in base 36>-1`, `-2`… A feature reads
/// no randomness (R3.1); the window gives the rules it makes random ids itself.
#[must_use]
pub fn new_rule_ids(context: &Context, count: usize) -> Vec<String> {
    let taken = rule_ids(&context.state.table.formatting.kept);
    // The time is a whole number of milliseconds well within the range of `u64`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let time = context.now.floor().max(0.0) as u64;
    let base = format!("f-{}", base36(time));
    let mut ids = Vec::with_capacity(count);
    let mut suffix = 1;
    while ids.len() < count {
        let id = format!("{base}-{suffix}");
        if !taken.contains(&id) {
            ids.push(id);
        }
        suffix += 1;
    }
    ids
}

/// The names a section's title says: the collection's database, and its connection's name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SectionNames<'a> {
    /// The database.
    pub database: &'a str,
    /// The connection's name.
    pub connection: &'a str,
}

/// The title of a section of the Formatting view: **This collection**, **Database shop**, **Connection Local**.
#[must_use]
pub fn section_title(scope: FormatScope, names: SectionNames<'_>) -> String {
    match scope {
        FormatScope::Collection => text::sections::COLLECTION.to_owned(),
        FormatScope::Database => text::sections::database(names.database),
        FormatScope::Connection => text::sections::connection(names.connection),
        FormatScope::Global => text::sections::GLOBAL.to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_time_in_base_36() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(1_763_400_000_000), "mi3etw5c");
    }
}
