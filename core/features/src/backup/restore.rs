//! Ported from `src/features/backup/restore.ts`
//! Feature: backup.restore
//!
//! Writes the collections of a backup, Datardo's or mongodump's, archive or folder, back into a connection, a database
//! or a collection: per collection, a drop (with **Drop and restore**), a `createCollection` with the backup's options,
//! the documents as stored, batch by batch from a feed, and the indexes. The creations come first and the indexes
//! last, so that the documents of an archive are read in one pass, also when its collections alternate.
//!
//! The reads it asks for are those of `restoring/reads.rs` (`ARCHIVE_LIST_READ`, `FOLDER_LIST_READ`,
//! `METADATA_READ`, `EXISTING_READ`, `parse_metadata`), which the TypeScript exported from here too.

use super::restoring::choose::{
    BackupKind, ChosenBackup, RestoreMode, RestoredDatabase, choose_backup, choose_mode, choose_restored,
    databases_left_out, split_path,
};
use super::restoring::guards::{OwnIndexes, has_same_ttl, is_ttl_index};
use super::restoring::reads::{Existing, ExistingCollection, Metadata};
use super::text::restore_text as text;
use super::types::{BATCH_BYTES, BATCH_DOCUMENTS, JsonDocument, is_json_document, type_of};
use crate::task::run::path_in;
use crate::task::types::nothing_to_do;
use crate::transfer::ends::totals::sentences;
use crate::transfer::types::{
    Fed, FedMethod, Namespace, copied_options, create_collection_step, drop_step, fed_step, index_steps, insert_undo,
    view_options,
};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, need_read,
    refuse, run,
};
use datardo_shared::feed::{DocumentsFeed, FedWork, FeedBatches};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::string_of;
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde::de::DeserializeOwned;
use serde_json::json;

/// The connection a restore goes into.
struct Into {
    id: ConnectionId,
    name: String,
}

/// What the plan is made of: where it goes, from what, how.
struct Restore {
    connection: Into,
    backup: ChosenBackup,
    restored: Vec<RestoredDatabase>,
    existing: Existing,
    metadata: Metadata,
    mode: RestoreMode,
    place: String,
    /// The indexes of the existing collections whose backup has a TTL index, with **Add documents**.
    own: OwnIndexes,
    /// The databases of the backup left out, with why.
    left_out: Vec<String>,
}

/// Where a restore goes, as its titles say it: `<connection>`, `<connection> › <database>`, or with the collection.
#[must_use]
pub fn where_of(context: &Context, connection: &str) -> String {
    match &context.target {
        Target::Database { database, .. } => format!("{connection} › {database}"),
        Target::Collection { database, collection, .. } => format!("{connection} › {database}.{collection}"),
        Target::App
        | Target::Tab { .. }
        | Target::Connection { .. }
        | Target::RedisDatabase { .. }
        | Target::Key { .. } => connection.to_owned(),
    }
}

fn exists_in<'a>(existing: &'a Existing, database: &str, collection: &str) -> Option<&'a ExistingCollection> {
    existing.get(database)?.iter().find(|each| each.name == collection)
}

/// The metadata file of a folder's collection, as a path.
fn metadata_path(context: &Context, database: &RestoredDatabase, file: Option<&str>) -> Option<String> {
    let folder = database.source.folder.as_deref()?;
    Some(path_in(folder, file?, context.platform))
}

/// The metadata of a restored collection: the archive's, or its file's (none for a `.bson` without one).
fn meta_of(context: &Context, how: &Restore, database: &RestoredDatabase, index: usize) -> JsonDocument {
    let from = database.collections.get(index).map(|each| &each.from);
    if let Some(meta) = from.and_then(|from| from.meta.as_ref()) {
        return meta.clone();
    }
    let path = metadata_path(context, database, from.and_then(|from| from.metadata.as_deref()));
    path.and_then(|path| how.metadata.get(&path).cloned().flatten()).unwrap_or_default()
}

/// The documents of a field that is an array, those that are documents.
fn documents_in(value: Option<&Json>) -> Vec<JsonDocument> {
    match value {
        Some(Json::Array(items)) => items
            .iter()
            .filter(|item| is_json_document(Some(item)))
            .filter_map(|item| item.as_object().cloned())
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Default)]
struct CollectionSteps {
    before: Vec<Step>,
    documents: Vec<Step>,
    /// Where each step of `documents` inserts.
    inserted: Vec<Namespace>,
    indexes: Vec<Step>,
    left: Vec<String>,
    titles: Vec<String>,
    drops: Vec<String>,
    /// The collections a view of the backup replaces, `<database>.<collection>`.
    replaced: Vec<String>,
    /// The TTL indexes kept off a collection that was already there, as their warning says them.
    kept_off: Vec<String>,
}

/// The indexes of a collection's metadata to create, and those kept off: on a collection that was already there and
/// is not dropped, a TTL index is kept off, unless the collection already has the same one; those are said in the
/// result.
fn indexes_of(
    meta: &JsonDocument,
    exists: bool,
    own: Option<&Vec<JsonDocument>>,
) -> (Vec<JsonDocument>, Vec<JsonDocument>) {
    let own = own.map_or(&[][..], Vec::as_slice);
    documents_in(meta.get("indexes"))
        .into_iter()
        .partition(|index| !(exists && is_ttl_index(index) && !has_same_ttl(index, own)))
}

fn collection_steps(context: &Context, how: &Restore) -> CollectionSteps {
    let mut all = CollectionSteps::default();
    let target = &context.target;
    for database in &how.restored {
        for (index, each) in database.collections.iter().enumerate() {
            let on = Namespace {
                connection: how.connection.id.clone(),
                database: database.database.clone(),
                collection: each.name.clone(),
            };
            let meta = meta_of(context, how, database, index);
            let type_ = type_of(Some(&meta));
            let exists = exists_in(&how.existing, &database.database, &each.name);
            let name = format!("{}.{}", database.database, each.name);
            if type_ == "timeseries" || (type_ == "view" && exists.is_some() && how.mode == RestoreMode::Add) {
                let why = if type_ == "timeseries" { text::TIME_SERIES } else { text::VIEW_EXISTS };
                all.left.push(format!("{name} ({why})"));
                continue;
            }
            let drop = exists.is_some() && how.mode == RestoreMode::Drop;
            let options = meta.get("options").and_then(Json::as_object).cloned().unwrap_or_default();
            let created = if type_ == "view" { view_options(Some(&options)) } else { copied_options(Some(&options)) };
            if drop {
                all.before.push(Step::Engine(drop_step(&on, target)));
            }
            if drop || exists.is_none() {
                all.before.push(Step::Engine(create_collection_step(&on, created, target)));
            }
            if drop {
                all.drops.push(name.clone());
            }
            if drop && type_ == "view" && exists.is_some_and(|exists| exists.kind != "view") {
                all.replaced.push(name.clone());
            }
            if type_ != "view" {
                all.documents.push(documents_step(
                    context,
                    how,
                    &on,
                    database,
                    &each.from.name,
                    each.from.bson.as_deref(),
                ));
                all.inserted.push(on.clone());
                let (created, kept_off) = indexes_of(&meta, exists.is_some() && !drop, how.own.get(&name));
                all.indexes.extend(index_steps(&on, &created, target).into_iter().map(Step::Engine));
                all.kept_off.extend(kept_off.iter().map(|index| {
                    let index_name = index.get("name").and_then(Json::as_str).unwrap_or_default();
                    text::ttl_kept_off(&format!("{}.{index_name}", each.name))
                }));
                all.titles.push(if how.backup.kind == BackupKind::Archive {
                    text::undo_title_archive(&each.name, &split_path(&how.backup.path).name)
                } else {
                    text::undo_title_folder(each.from.bson.as_deref().unwrap_or(&each.name))
                });
            }
        }
    }
    all
}

fn documents_step(
    context: &Context,
    how: &Restore,
    on: &Namespace,
    database: &RestoredDatabase,
    from: &str,
    bson: Option<&str>,
) -> Step {
    let feed = if how.backup.kind == BackupKind::Archive {
        DocumentsFeed::Archive {
            path: how.backup.path.clone(),
            database: database.source.name.clone(),
            collection: from.to_owned(),
        }
    } else {
        let file = bson.map_or_else(|| format!("{from}.bson"), str::to_owned);
        DocumentsFeed::Bson {
            path: path_in(database.source.folder.as_deref().unwrap_or_default(), &file, context.platform),
        }
    };
    let mut options = JsonDocument::new();
    options.insert("ordered".to_owned(), Json::Bool(false));
    options.insert("bypassDocumentValidation".to_owned(), Json::Bool(true));
    let fed = Fed { method: FedMethod::InsertMany, options, from: format!("documents of {from}"), feed };
    let work = FedWork { title: text::progress_title(&how.place), total: None, unit: None, before: None };
    let mut step = fed_step(on, fed, &context.target, Some(work));
    if let Some(fed) = step.fed.as_mut() {
        fed.batches = FeedBatches { documents: BATCH_DOCUMENTS, bytes: Some(BATCH_BYTES) };
    }
    Step::Engine(step)
}

/// One operation of the undo history per collection, with **Add documents**; none with **Drop and restore**.
fn restore_undo(context: &Context, how: &Restore, steps: &CollectionSteps) -> Decided<Undo> {
    let connection = saved_connection(&context.state.connections, &how.connection.id);
    let Some(connection) = connection.filter(|_| how.mode != RestoreMode::Drop) else {
        return Ok(Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() });
    };
    let mut operations = Vec::new();
    for (index, on) in steps.inserted.iter().enumerate() {
        let title = steps.titles.get(index).map_or("", String::as_str);
        operations.push(insert_undo(context, connection, 0, on, title, None)?);
    }
    let kept: Vec<Json> = operations
        .iter()
        .filter_map(|undo| match undo {
            Undo::Keeps { keeps } => Some(keeps.clone()),
            Undo::Cannot { .. } => None,
        })
        .collect();
    if kept.len() == operations.len() {
        return Ok(Undo::Keeps { keeps: json!({ "kind": "per-collection", "operations": kept }) });
    }
    Ok(operations.into_iter().next().unwrap_or_else(|| Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() }))
}

/// The values of a list without repeats, in their order (`[...new Set(list)]`).
fn distinct(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for each in list {
        if !seen.contains(&each) {
            seen.push(each);
        }
    }
    seen
}

fn restore_plan(context: &Context, how: &Restore) -> Decided<Plan> {
    let steps = collection_steps(context, how);
    let databases = distinct(how.restored.iter().map(|each| each.database.clone()));
    let count = how.restored.iter().map(|each| each.collections.len()).sum::<usize>() - steps.left.len();
    #[allow(clippy::cast_precision_loss)]
    let mut lines = vec![
        text::confirm(count as f64, &how.connection.name, &databases.join(", ")),
        text::from(&how.backup.path),
        if how.mode == RestoreMode::Drop { text::DROPPED } else { text::ADDED }.to_owned(),
    ];
    if !steps.replaced.is_empty() {
        lines.push(text::views_replace(&steps.replaced));
    }
    if !how.left_out.is_empty() {
        lines.push(format!("{}.", text::not_restored(&how.left_out)));
    }
    if how.mode == RestoreMode::Add {
        lines.push(text::UNDOABLE.to_owned());
    }
    let not_restored: Vec<String> = steps.left.iter().chain(&how.left_out).cloned().collect();
    let mut notes = steps.kept_off.clone();
    if !not_restored.is_empty() {
        notes.push(text::not_restored(&not_restored));
    }
    let name = match &context.target {
        Target::Collection { collection, .. } => collection.clone(),
        _ if databases.len() == 1 => databases.first().cloned().unwrap_or_default(),
        _ => how.connection.name.clone(),
    };
    let confirm = lines.join("\n");
    let danger = if steps.drops.is_empty() {
        Danger::Confirm { text: confirm, button: text::RESTORE.to_owned() }
    } else {
        Danger::Destructive { text: confirm, button: text::RESTORE.to_owned(), name }
    };
    let mut after = vec![After::Refresh { connection: Some(how.connection.id.clone()) }];
    if let Some((first, more)) = notes.split_first() {
        after.push(After::Notify {
            level: Level::Warning,
            text: sentences(first, more),
            actions: None,
            details: None,
            element: None,
        });
    }
    let undo = restore_undo(context, how, &steps)?;
    let CollectionSteps { before, documents, indexes, .. } = steps;
    Ok(Plan {
        title: text::plan_title(&how.place),
        steps: before.into_iter().chain(documents).chain(indexes).collect(),
        danger,
        touches: None,
        undo,
        publishes: false,
        after,
    })
}

/// The existing collections, not views, whose backup has a TTL index: their own indexes are read (`backup.restore`).
fn with_ttl_indexes(context: &Context, how: &Restore) -> Vec<Json> {
    how.restored
        .iter()
        .flat_map(|database| {
            database.collections.iter().enumerate().filter_map(move |(index, each)| {
                let meta = meta_of(context, how, database, index);
                let indexes = documents_in(meta.get("indexes"));
                let exists = exists_in(&how.existing, &database.database, &each.name);
                (exists.is_some_and(|exists| exists.kind == "collection") && indexes.iter().any(is_ttl_index))
                    .then(|| json!({ "database": database.database, "collection": each.name }))
            })
        })
        .collect()
}

/// The paths of the metadata files of a folder's chosen collections.
fn metadata_paths(context: &Context, restored: &[RestoredDatabase]) -> Vec<String> {
    restored
        .iter()
        .flat_map(|database| {
            database
                .collections
                .iter()
                .filter_map(|each| metadata_path(context, database, each.from.metadata.as_deref()))
        })
        .collect()
}

/// A backup that cannot be restored: unreadable, empty, or a folder without backup files.
fn backup_refusal(chosen: &ChosenBackup, listing: Option<&Json>) -> Option<Outcome> {
    if let Some(error) = listing.and_then(|listing| listing.get("error")) {
        let error = string_of(Some(error));
        return Some(refuse("backup.restore/unreadable", text::unreadable(&split_path(&chosen.path).name, &error)));
    }
    if !chosen.databases.is_empty() {
        return None;
    }
    Some(if chosen.kind == BackupKind::Folder {
        refuse("backup.restore/no-backup", text::no_backup(&chosen.path))
    } else {
        refuse("backup.restore/empty", text::empty(&split_path(&chosen.path).name))
    })
}

/// An answer as what the read that gave it gives; `None` when there is none.
fn answer_of<T: DeserializeOwned>(answers: &Answers, key: &str) -> Decided<Option<T>> {
    answers
        .get(key)
        .map(|value| {
            serde_json::from_value(value.clone()).map_err(|error| Failure::new(format!("The answer {key}: {error}")))
        })
        .transpose()
}

/// Feature: backup.restore — on a connection, a database or a collection: the backup, what of it, how; then the plan.
///
/// # Errors
/// An answer that is not what its read gives, or a setting of the undo history that is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let target = &context.target;
    let connection = target.connection().and_then(|id| saved_connection(&context.state.connections, id));
    let on_place = matches!(target, Target::Connection { .. } | Target::Database { .. } | Target::Collection { .. });
    let Some(connection) = connection.filter(|_| on_place) else {
        return Ok(nothing_to_do(text::COMMAND.to_owned(), text::CANNOT_UNDO));
    };
    if connection.saved.read_only {
        return Ok(refuse("backup.restore/read-only", text::read_only(&connection.saved.name)));
    }
    let place = where_of(context, &connection.saved.name);
    let title = |step: &str| text::title(&place, step);
    let chosen = match choose_backup(context, answers, &title)? {
        Ok(chosen) => chosen,
        Err(outcome) => return Ok(outcome),
    };
    if let Some(refusal) = backup_refusal(&chosen, answers.get("listing")) {
        return Ok(refusal);
    }
    let restored = match choose_restored(context, &chosen, answers, &title) {
        Ok(restored) => restored,
        Err(outcome) => return Ok(outcome),
    };
    let Some(existing) = answer_of::<Existing>(answers, "existing")? else {
        let databases = distinct(restored.iter().map(|each| each.database.clone()));
        return Ok(need_read(
            "existing",
            "backup.restore:existing",
            json!({ "connection": connection.saved.id, "databases": databases }),
        ));
    };
    let any_exists = restored.iter().any(|database| {
        database.collections.iter().any(|each| exists_in(&existing, &database.database, &each.name).is_some())
    });
    let mode = match choose_mode(answers, any_exists, &title) {
        Ok(mode) => mode,
        Err(outcome) => return Ok(outcome),
    };
    let how = Restore {
        connection: Into { id: connection.saved.id.clone(), name: connection.saved.name.clone() },
        backup: chosen,
        restored,
        existing,
        metadata: Metadata::new(),
        mode,
        place,
        own: OwnIndexes::new(),
        left_out: Vec::new(),
    };
    planned(context, answers, how)
}

/// Once everything is chosen: the metadata of a folder's collections and the indexes TTL needs, read; then the plan.
fn planned(context: &Context, answers: &Answers, mut how: Restore) -> Decided<Outcome> {
    let paths =
        if how.backup.kind == BackupKind::Archive { Vec::new() } else { metadata_paths(context, &how.restored) };
    let metadata = answer_of::<Metadata>(answers, "metadata")?;
    if metadata.is_none() && !paths.is_empty() {
        return Ok(need_read("metadata", "backup.restore:metadata", json!({ "paths": paths })));
    }
    how.metadata = metadata.unwrap_or_default();
    how.left_out = databases_left_out(context, &how.backup);
    let ttl = if how.mode == RestoreMode::Add { with_ttl_indexes(context, &how) } else { Vec::new() };
    let own = answer_of::<OwnIndexes>(answers, "own-indexes")?;
    if own.is_none() && !ttl.is_empty() {
        return Ok(need_read(
            "own-indexes",
            "backup.restore:indexes",
            json!({ "connection": how.connection.id, "namespaces": ttl }),
        ));
    }
    how.own = own.unwrap_or_default();
    Ok(run(restore_plan(context, &how)?))
}

/// The feature, as the runner starts it.
pub const RESTORE: OperationFeature = OperationFeature { id: "backup.restore", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::testing::{context_on, default_state, local, next, plan_of, state_with};
    use crate::connection::testing::{assert_json, assert_match};
    use datardo_shared::json::to_json;
    use std::sync::OnceLock;

    /// The fixture of `scripts/fixtures/backup-restore.ts`: what the TypeScript returned for each call.
    pub(super) fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/backup/restore.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// The call of the fixture, run, checked against what the TypeScript returned.
    fn call(name: &str) -> Outcome {
        let recorded = &fixture()["calls"][name];
        assert!(recorded.is_object(), "no call {name}");
        let target: Target = serde_json::from_value(recorded["target"].clone()).unwrap();
        let state = if recorded["state"] == "quiet" {
            let mut quiet = local();
            quiet.saved.keeps_undo = false;
            state_with(&[quiet], &[])
        } else {
            default_state()
        };
        let answers = recorded["answers"].as_object().cloned().unwrap_or_default();
        let outcome = plan(&context_on(target, "backup.restore", state), &answers).unwrap();
        assert_json(&outcome, &recorded["outcome"]);
        outcome
    }

    fn json_of(name: &str) -> Json {
        to_json(&call(name))
    }

    fn texts(plan: &Plan) -> Vec<String> {
        plan.steps.iter().map(|step| step.text().to_owned()).collect()
    }

    fn danger_text(plan: &Plan) -> String {
        match &plan.danger {
            Danger::Confirm { text, .. } | Danger::Destructive { text, .. } => text.clone(),
            Danger::None => String::new(),
        }
    }

    fn after_of(plan: &Plan) -> Json {
        to_json(&plan.after)
    }

    fn planned(name: &str) -> Plan {
        plan_of(Ok(call(name)))
    }

    mod backup_restore {
        use super::*;

        #[test]
        fn is_refused_on_a_read_only_connection() {
            assert_json(
                &json_of("read-only"),
                &json!({
                    "kind": "refuse",
                    "code": "backup.restore/read-only",
                    "message": "The connection Production is read-only: nothing can be restored into it.",
                }),
            );
        }

        #[test]
        fn asks_for_the_backup_then_its_file_titled_restore_into_where() {
            assert_eq!(json_of("ask-kind")["question"]["title"], "Restore into Local › shop: backup");
            assert_match(
                &json_of("ask-archive")["need"],
                &json!({
                    "key": "path",
                    "read": "backup.restore:path",
                    "args": {
                        "mode": "open",
                        "title": "Restore into Local › shop: archive",
                        "button": "Restore",
                        "filters": [
                            { "name": "mongodump archive", "extensions": ["agz", "archive", "gz"] },
                            { "name": "All files", "extensions": ["*"] },
                        ],
                    },
                }),
            );
            assert_match(&json_of("ask-folder")["need"]["args"], &json!({ "mode": "folder", "button": "Restore" }));
            assert_eq!(next(&call("dialog-closed")), "run");
            assert_json(
                &json_of("read-archive"),
                &json!({
                    "kind": "read",
                    "need": { "key": "listing", "read": "backup.restore:archive", "args": { "path": "D:\\b\\shop.agz" } },
                }),
            );
            assert_eq!(next(&call("read-folder")), "read:listing");
        }

        #[test]
        fn refuses_an_unreadable_archive_one_without_collections_a_folder_without_backup_files() {
            assert_match(
                &json_of("unreadable"),
                &json!({ "code": "backup.restore/unreadable", "message": "Can't read shop.agz: unexpected end of file" }),
            );
            assert_match(
                &json_of("empty"),
                &json!({ "code": "backup.restore/empty", "message": "shop.agz has no collections to restore." }),
            );
            assert_match(&json_of("no-backup"), &json!({ "code": "backup.restore/no-backup" }));
        }

        #[test]
        fn asks_which_collections_then_reads_the_existing_ones_then_asks_how_to_restore_over_them() {
            assert_match(
                &json_of("ask-collections")["question"]["fields"][0],
                &json!({ "kind": "pick-many", "key": "collections-of-shop" }),
            );
            assert_json(
                &json_of("read-existing"),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "existing",
                        "read": "backup.restore:existing",
                        "args": { "connection": "c-local", "databases": ["shop"] },
                    },
                }),
            );
            assert_match(
                &json_of("ask-mode")["question"]["fields"][0],
                &json!({
                    "key": "mode",
                    "choices": [{ "value": "add", "label": "Add documents" }, { "value": "drop", "label": "Drop and restore" }],
                }),
            );
        }

        #[test]
        fn drops_creates_with_the_options_inserts_then_builds_the_indexes_and_asks_to_type_shop() {
            let restored = planned("drop");
            let texts = texts(&restored);
            assert_eq!(texts.len(), 4);
            assert_eq!(texts[0], "db.orders.drop()");
            assert!(texts[1].starts_with("db.createCollection(\"orders\", { capped: true, size: 4096, validator:"));
            assert_eq!(
                texts[2],
                "db.orders.insertMany([<documents of orders>], { ordered: false, bypassDocumentValidation: true })"
            );
            assert_eq!(texts[3], "db.orders.createIndexes([{ key: { at: -1 }, name: \"at_-1\" }])");
            assert_match(&restored.danger, &json!({ "kind": "destructive", "name": "shop", "button": "Restore" }));
            assert_json(
                &restored.undo,
                &json!({ "cannot": "Existing collections are dropped first: this can't be undone." }),
            );
        }

        #[test]
        fn reads_the_archive_once_every_insert_is_fed_from_it_in_batches_of_1000_or_8_mb_validation_bypassed() {
            let restored = to_json(&planned("add").steps);
            let insert = &restored[1];
            assert_eq!(
                insert["feed"],
                json!({ "kind": "archive", "path": "D:\\b\\shop.agz", "database": "shop", "collection": "orders" })
            );
            assert_eq!(insert["batches"], json!({ "documents": 1000, "bytes": 8 * 1024 * 1024 }));
            assert_eq!(
                insert["request"]["arguments"],
                json!([[], { "ordered": false, "bypassDocumentValidation": true }])
            );
        }

        #[test]
        fn asks_to_type_nothing_when_none_of_the_collections_exists() {
            let restored = planned("add");
            assert!(matches!(restored.danger, Danger::Confirm { .. }));
            assert_eq!(
                danger_text(&restored),
                [
                    "Restore 1 collection into Local › shop?",
                    "From D:\\b\\shop.agz.",
                    "Documents are added; those whose _id already exists are skipped.",
                    "It can be undone from the Undo history, for collections of up to 10,000 documents.",
                ]
                .join("\n")
            );
        }

        #[test]
        fn records_one_operation_per_collection_with_add_documents() {
            assert_json(
                &planned("add-two").undo,
                &json!({
                    "keeps": {
                        "kind": "per-collection",
                        "operations": [{
                            "kind": "inserted",
                            "connection": "c-local",
                            "database": "shop",
                            "collection": "orders",
                            "title": "Restore orders from shop.agz",
                        }],
                    },
                }),
            );
        }

        #[test]
        fn says_the_undo_history_is_off_for_a_connection_that_does_not_keep_it() {
            assert_json(
                &planned("quiet").undo,
                &json!({ "cannot": "The undo history is off for this connection: this can't be undone." }),
            );
        }

        #[test]
        fn does_not_restore_a_time_series_collection_nor_with_add_documents_a_view_that_exists() {
            assert_json(
                &after_of(&planned("left-out")),
                &json!([
                    { "kind": "refresh", "connection": "c-local" },
                    {
                        "kind": "notify",
                        "level": "warning",
                        "text": "Not restored: shop.events (a time series collection (use mongorestore)), shop.recent (a view that already exists)",
                    },
                ]),
            );
        }

        #[test]
        fn restores_a_bson_file_into_a_collection_with_the_metadata_next_to_it() {
            assert_json(
                &json_of("bson-read"),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "metadata",
                        "read": "backup.restore:metadata",
                        "args": { "paths": ["D:\\dump\\shop\\orders.metadata.json.gz"] },
                    },
                }),
            );
            let restored = planned("bson");
            assert_eq!(
                to_json(&restored.steps)[1]["feed"],
                json!({ "kind": "bson", "path": "D:\\dump\\shop\\orders.bson.gz" })
            );
            assert_eq!(restored.steps.len(), 3);
        }

        #[test]
        fn asks_the_collection_of_an_archive_restored_into_a_collection_the_same_name_first() {
            assert_match(
                &json_of("archive-collection")["question"]["fields"][0],
                &json!({ "key": "archive-collection", "choices": [{ "value": "shop.orders" }, { "value": "shop.carts" }] }),
            );
        }

        #[test]
        fn asks_the_databases_on_a_connection_and_the_name_of_the_one_chosen() {
            assert_eq!(next(&call("ask-databases")), "databases");
            assert_match(
                &json_of("ask-name")["question"],
                &json!({
                    "text": "Database on Local to restore crm into",
                    "fields": [{ "key": "database-name", "default": "crm" }],
                }),
            );
            assert_match(&json_of("named-copy"), &json!({ "need": { "args": { "databases": ["crm_copy"] } } }));
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn on_a_connection_offers_logs_and_shop_of_admin_logs_and_shop_and_says_admin_is_not_restored() {
            assert_match(
                &json_of("admin-asked")["question"],
                &json!({
                    "text": "Not offered: admin (a system database)",
                    "fields": [{ "key": "databases", "choices": [{ "value": "logs" }, { "value": "shop" }], "default": ["logs", "shop"] }],
                }),
            );
            let restored = planned("admin-planned");
            assert!(danger_text(&restored).contains("\nNot restored: admin (a system database).\n"));
            let after = after_of(&restored);
            let notice =
                json!({ "kind": "notify", "level": "warning", "text": "Not restored: admin (a system database)" });
            assert!(after.as_array().unwrap().contains(&notice));
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn with_admin_and_shop_does_not_ask_which_it_asks_the_database_name_with_shop() {
            assert_match(
                &json_of("admin-shop-asked")["question"],
                &json!({
                    "text": "Database on Local to restore shop into",
                    "fields": [{ "key": "database-name", "default": "shop" }],
                }),
            );
            let after = after_of(&planned("admin-shop-planned"));
            assert!(
                after.as_array().unwrap().iter().any(|each| each["text"] == "Not restored: admin (a system database)")
            );
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn refuses_a_backup_of_config_and_local_only_and_asks_nothing_more() {
            assert_json(
                &json_of("system-only"),
                &json!({
                    "kind": "refuse",
                    "code": "backup.restore/system-databases",
                    "message": "Nothing of dump.agz is restored under the names it gives: Config (a system database), local (a system database). To restore one of them, use Restore from backup… on the database to restore it into.",
                }),
            );
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn with_the_only_database_admin_asks_the_name_with_an_empty_field_and_restores_nothing_until_one_is_typed() {
            assert_match(
                &json_of("admin-only-asked")["question"],
                &json!({
                    "text": "Database on Local to restore admin into (its own name isn't proposed: a system database)",
                    "fields": [{ "key": "database-name", "default": "", "rules": [{ "kind": "not-empty" }] }],
                }),
            );
            assert_eq!(next(&call("admin-only-blank")), "database-name");
            assert_match(
                &json_of("admin-only-named"),
                &json!({ "need": { "key": "existing", "args": { "databases": ["restored"] } } }),
            );
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn on_the_database_scratch_restores_the_admin_database_of_a_backup_into_scratch() {
            let restored = planned("scratch");
            assert_eq!(texts(&restored)[0], "db.createCollection(\"things\", {})");
            assert_json(&restored.after, &json!([{ "kind": "refresh", "connection": "c-local" }]));
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn with_add_documents_keeps_a_ttl_index_of_the_backup_off_an_existing_collection_and_says_so() {
            assert_json(
                &json_of("ttl-read"),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "own-indexes",
                        "read": "backup.restore:indexes",
                        "args": { "connection": "c-local", "namespaces": [{ "database": "shop", "collection": "orders" }] },
                    },
                }),
            );
            let restored = planned("ttl-kept-off");
            assert_eq!(
                texts(&restored),
                [
                    "db.orders.insertMany([<documents of orders>], { ordered: false, bypassDocumentValidation: true })",
                    "db.orders.createIndexes([{ key: { sku: 1 }, name: \"sku_1\" }])",
                ]
            );
            let notice = json!({
                "kind": "notify",
                "level": "warning",
                "text": "Index not created — orders.at_ttl: a TTL index (expireAfterSeconds) would make the server delete documents that were already in the collection; create it from the Indexes section if it's wanted",
            });
            assert!(after_of(&restored).as_array().unwrap().contains(&notice));
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn creates_the_ttl_index_on_a_collection_it_creates_after_a_drop_or_that_has_the_same_ttl_index() {
            let ttl_step = "db.orders.createIndexes([{ key: { at: 1 }, name: \"at_ttl\", expireAfterSeconds: 60 }])";
            assert!(texts(&planned("ttl-created")).iter().any(|text| text == ttl_step));
            assert!(texts(&planned("ttl-dropped")).iter().any(|text| text == ttl_step));
            let kept = planned("ttl-same");
            assert!(texts(&kept).iter().any(|text| text == ttl_step));
            assert_json(&kept.after, &json!([{ "kind": "refresh", "connection": "c-local" }]));
        }

        // From test/unit/backup/restore-guards.test.ts.
        #[test]
        fn names_in_the_confirmation_of_drop_and_restore_the_collection_a_view_of_the_backup_replaces() {
            let restored = planned("view-replaces");
            assert_match(&restored.danger, &json!({ "kind": "destructive", "name": "shop" }));
            assert!(danger_text(&restored).contains(
                "The backup has a view in place of this collection, which is dropped with its documents: shop.orders."
            ));
        }
    }
}
