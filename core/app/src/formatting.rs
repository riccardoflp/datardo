//! Ported from `src/main/formatting.ts`
//!
//! Conditional formatting in the core: the changes the runner's app steps make to `formatting.json` (data.md; D72),
//! each through a pure function of `table.format-scopes`: a collection's own rules saved (`table.add-format-rule`,
//! `table.edit-format-rule`), the rules of any scope saved (`table.edit-field-rule`, `table.move-format-rule`,
//! `table.import-formatting`), the scopes a collection leaves out (a section's checkbox), formatting hidden or shown
//! (`table.toggle-formatting`), the rules of a connection deleted (`connection.remove`), those of a collection or a
//! database forgotten after a drop made from Datardo (`manage.drop-collection`, `manage.drop-database`,
//! `gridfs.drop-bucket`), and those of a collection moved after its rename (`manage.rename-collection`). The file is
//! loaded at start and written after each change by `crate::areas::load_formatting`.

use crate::actions::fields;
use crate::services::Services;
use datardo_features::table::format_copy::{with_collection_moved, with_connection_copied, with_database_moved};
use datardo_features::table::format_scopes::{
    ScopePlace, with_collection_rules, with_place_rules, with_renamed_collection, with_scopes_off, without_collection,
    without_connection, without_database,
};
use datardo_features::table::types::TableCollection;
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_shared::formatting_rules::{FormatScope, KeptFormatting, StoredFormatting, read_format_rules};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::table::TableEvent;

/// A text field the action needs, not empty.
fn text_field(args: &Json, name: &str) -> Result<String, Thrown> {
    match fields(args).get(name).and_then(Json::as_str) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => Err(Thrown::message(format!("The action needs {name}."))),
    }
}

fn collection_of(args: &Json) -> Result<TableCollection, Thrown> {
    Ok(TableCollection {
        connection: text_field(args, "connection")?,
        database: text_field(args, "database")?,
        collection: text_field(args, "collection")?,
    })
}

/// Changes the rules kept, through the one reducer; the store writes them a moment later.
fn change_rules(services: &Services, change: impl FnOnce(&KeptFormatting) -> KeptFormatting) {
    let before = services.state.get().table.formatting.clone();
    let after = change(&before.kept);
    if after != before.kept {
        let formatting = StoredFormatting { hidden: before.hidden, kept: after };
        services.state.dispatch(AppEvent::Table(TableEvent::FormattingChanged { formatting }));
    }
}

/// The place of a scope of `{ scope, connection?, database?, collection? }`.
fn place_of(args: &Json) -> Result<ScopePlace, Thrown> {
    match fields(args).get("scope").and_then(Json::as_str) {
        Some("global") => Ok(ScopePlace::Global),
        Some("connection") => Ok(ScopePlace::Connection { connection: text_field(args, "connection")? }),
        Some("database") => Ok(ScopePlace::Database {
            connection: text_field(args, "connection")?,
            database: text_field(args, "database")?,
        }),
        Some("collection") => {
            let place = collection_of(args)?;
            Ok(ScopePlace::Collection {
                connection: place.connection,
                database: place.database,
                collection: place.collection,
            })
        }
        _ => Err(Thrown::message("The action needs scope.")),
    }
}

/// `table.save-formatting` `{ connection, database, collection, rules }`: a collection's own rules, in their order; or
/// `{ saves: [{ scope, connection?, database?, collection?, rules }] }`: the rules of each scope given, all at once.
///
/// # Errors
/// When a place is missing.
pub fn save_collection_rules(services: &Services, args: &Json) -> Result<(), Thrown> {
    if let Some(Json::Array(saves)) = fields(args).get("saves") {
        let places = saves
            .iter()
            .map(|save| Ok((place_of(save)?, read_format_rules(fields(save).get("rules")).rules)))
            .collect::<Result<Vec<_>, Thrown>>()?;
        change_rules(services, |kept| {
            places.into_iter().fold(kept.clone(), |each, (place, rules)| with_place_rules(&each, &place, rules))
        });
        return Ok(());
    }
    let place = collection_of(args)?;
    let rules = read_format_rules(fields(args).get("rules")).rules;
    change_rules(services, |kept| with_collection_rules(kept, &place, rules));
    Ok(())
}

/// `table.set-formatting-off` `{ connection, database, collection, off }`: the scopes a collection leaves out.
///
/// # Errors
/// When the collection is missing.
pub fn set_formatting_off(services: &Services, args: &Json) -> Result<(), Thrown> {
    let place = collection_of(args)?;
    let off: Vec<FormatScope> = match fields(args).get("off") {
        Some(Json::Array(given)) => given.iter().filter_map(Json::as_str).filter_map(FormatScope::from_name).collect(),
        _ => Vec::new(),
    };
    change_rules(services, |kept| with_scopes_off(kept, &place, &off));
    Ok(())
}

/// `table.set-formatting-hidden` `{ hidden }`: every table without its colors, or colored again.
pub fn set_formatting_hidden(services: &Services, args: &Json) {
    let formatting = services.state.get().table.formatting.clone();
    let hidden = fields(args).get("hidden") == Some(&Json::Bool(true));
    if formatting.hidden != hidden {
        let formatting = StoredFormatting { hidden, kept: formatting.kept };
        services.state.dispatch(AppEvent::Table(TableEvent::FormattingChanged { formatting }));
    }
}

/// `table.forget-formatting` `{ connection }`: the rules of a connection removed, of its databases and collections.
///
/// # Errors
/// When the connection is missing.
pub fn forget_connection_formatting(services: &Services, args: &Json) -> Result<(), Thrown> {
    let connection = text_field(args, "connection")?;
    change_rules(services, |kept| without_connection(kept, &connection));
    Ok(())
}

/// What a drop made from Datardo dropped, for its rules: collections of a database, or the whole database.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DroppedCollections {
    /// These collections.
    Some(Vec<String>),
    /// The whole database.
    WholeDatabase,
}

/// The rules of what was dropped are forgotten (`tree.forget-colors`, which forgets the colors of the same).
pub fn forget_dropped_formatting(services: &Services, connection: &str, database: &str, dropped: &DroppedCollections) {
    change_rules(services, |kept| match dropped {
        DroppedCollections::WholeDatabase => without_database(kept, connection, database),
        DroppedCollections::Some(collections) => collections.iter().fold(kept.clone(), |each, collection| {
            let place = TableCollection {
                connection: connection.to_owned(),
                database: database.to_owned(),
                collection: collection.clone(),
            };
            without_collection(&each, &place)
        }),
    });
}

/// The rules of a collection renamed from Datardo follow its new name (`manage.rename-collection`).
pub fn move_formatting(services: &Services, place: &TableCollection, to: &str) {
    change_rules(services, |kept| with_renamed_collection(kept, place, to));
}

/// The rules of a connection and of its databases, given to its copy (`connection.duplicate`, `connection.paste`).
pub fn copy_connection_formatting(services: &Services, from: &str, to: &str) {
    change_rules(services, |kept| with_connection_copied(kept, from, to));
}

/// The rules of a collection moved to another database or connection follow it (`transfer.move`).
pub fn move_collection_formatting(services: &Services, from: &TableCollection, to: &TableCollection) {
    change_rules(services, |kept| with_collection_moved(kept, from, to));
}

/// The rules of a database moved or renamed follow it (`transfer.move`, `manage.rename-database`).
pub fn move_database_formatting(services: &Services, from: (&str, &str), to: (&str, &str)) {
    change_rules(services, |kept| with_database_moved(kept, from, to.0, to.1));
}
