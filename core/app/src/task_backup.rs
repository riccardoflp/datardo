//! Ported from `src/main/task-backup.ts`
//!
//! What a run of a backup task backs up, read just before it writes, as `backup.create` reads it for **Back up…**: the
//! databases of the connection except `admin`, `local` and `config`, or the task's database; their collections except
//! those whose name starts with `system.` (or the task's collection); the indexes and the counts of each. Time series
//! collections are left out, which the run's details say.

use crate::task_actions::task_failure;
use crate::task_host::TaskHost;
use datardo_features::backup::create::{
    BackupWriterArgs, WriterRead, archive_args, details_parse, details_request, leave_out_time_series, list_parse,
    list_request,
};
use datardo_features::backup::types::{BackupChoice, BackupFormat, DatabaseCollections, SYSTEM_DATABASES};
use datardo_features::task::text::plan_text;
use datardo_features::tree::list_databases;
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::feature::{Context, Failure, ReadRequest, Reply, StartedBy};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// The source of a backup task, as its writer's arguments give it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BackupSource {
    /// The connection.
    pub connection: ConnectionId,
    /// The database, none for the whole connection.
    pub database: Option<String>,
    /// The collection, none for the whole database.
    pub collection: Option<String>,
    /// The format.
    pub format: BackupFormat,
}

impl BackupSource {
    /// The source of a writer's arguments: `{ connection, database, collection, format }`.
    #[must_use]
    pub fn of(args: &Json) -> Self {
        let text = |name: &str| args.get(name).and_then(Json::as_str).map(str::to_owned);
        let format = match text("format").as_deref() {
            Some("gzip") => BackupFormat::Gzip,
            Some("plain") => BackupFormat::Plain,
            _ => BackupFormat::Archive,
        };
        Self {
            connection: ConnectionId::from(text("connection").unwrap_or_default()),
            database: text("database"),
            collection: text("collection"),
            format,
        }
    }
}

/// What a backup task writes: the writer's arguments, and the note of the collections left out.
#[derive(Clone, PartialEq, Debug)]
pub struct PlannedBackup {
    /// The writer's arguments.
    pub args: BackupWriterArgs,
    /// The note of the collections left out.
    pub note: Option<String>,
}

struct Reading<'a> {
    host: &'a TaskHost,
    context: Context,
    cancel: &'a CancellationToken,
}

fn failed(failure: Failure) -> Thrown {
    Thrown::message(failure.message)
}

impl Reading<'_> {
    async fn replies(&self, request: &ReadRequest) -> Result<Vec<Reply>, Thrown> {
        let Some(runner) = self.host.system.runner() else {
            return Err(Thrown::message("Datardo is not ready yet."));
        };
        runner.send_read(request, self.cancel, None).await
    }
}

async fn databases_of(reading: &Reading<'_>, source: &BackupSource) -> Result<Vec<String>, Thrown> {
    if let Some(database) = &source.database {
        return Ok(vec![database.clone()]);
    }
    let args = list_databases::list_databases_args(&reading.context.state, &source.connection);
    let replies = reading.replies(&list_databases::request(&reading.context, &args)).await?;
    Ok(list_databases::parse(&replies, &args)
        .into_iter()
        .map(|each| each.name)
        .filter(|name| !SYSTEM_DATABASES.contains(&name.as_str()))
        .collect())
}

/// The collections the task backs up, before the time series are left out.
fn chosen_of(databases: Vec<DatabaseCollections>, source: &BackupSource) -> Result<BackupChoice, Thrown> {
    let choice: BackupChoice = databases
        .into_iter()
        .map(|each| DatabaseCollections {
            database: each.database,
            collections: match &source.collection {
                None => each.collections,
                Some(collection) => each.collections.into_iter().filter(|info| &info.name == collection).collect(),
            },
        })
        .collect();
    if let (Some(database), Some(collection)) = (&source.database, &source.collection)
        && choice.iter().all(|each| each.collections.is_empty())
    {
        return Err(task_failure("task.run/no-collection", plan_text::no_collection(database, collection)));
    }
    Ok(choice)
}

fn target_of(source: &BackupSource) -> Target {
    let connection = source.connection.clone();
    match (&source.database, &source.collection) {
        (None, _) => Target::Connection { connection },
        (Some(database), None) => Target::Database { connection, database: database.clone() },
        (Some(database), Some(collection)) => {
            Target::Collection { connection, database: database.clone(), collection: collection.clone() }
        }
    }
}

/// Reads what the backup of a task holds.
///
/// # Errors
/// The card's message when there is nothing to back up (`task.run/nothing`, `task.run/no-collection`), a read that
/// failed, or Cancel.
pub async fn planned_backup(
    host: &TaskHost,
    source: &BackupSource,
    cancel: &CancellationToken,
) -> Result<PlannedBackup, Thrown> {
    let context = Context {
        feature: "task.run".into(),
        now: host.now(),
        platform: host.platform,
        started_by: StartedBy::Task,
        place: None,
        target: Target::App,
        state: host.state.get(),
        zone: host.zone,
    };
    let reading = Reading { host, context, cancel };
    let databases = databases_of(&reading, source).await?;
    let list_args = json!({ "connection": source.connection, "databases": databases });
    let replies = reading.replies(&list_request(&reading.context, &list_args)).await?;
    let list = list_parse(&replies, &list_args).map_err(failed)?;
    let left_out = leave_out_time_series(&chosen_of(list.databases, source)?);
    if left_out.kept.iter().all(|each| each.collections.is_empty()) {
        let message = if left_out.left.is_empty() { plan_text::NOTHING_AT_ALL } else { plan_text::NOTHING_TIME_SERIES };
        return Err(task_failure("task.run/nothing", message));
    }
    let collections: Vec<Json> = left_out
        .kept
        .iter()
        .flat_map(|each| {
            each.collections
                .iter()
                .map(|info| json!({ "database": each.database, "collection": info.name, "type": info.type_ }))
        })
        .collect();
    let details_args = json!({ "connection": source.connection, "collections": collections });
    let replies = reading.replies(&details_request(&reading.context, &details_args)).await?;
    let details = details_parse(&replies, &details_args).map_err(failed)?;
    let read = WriterRead { server_version: &list.server_version, details: &details };
    let args = BackupWriterArgs {
        format: source.format,
        ..archive_args(&source.connection, &target_of(source), &left_out.kept, &read)
    };
    let note = (!left_out.left.is_empty()).then(|| plan_text::time_series_left_out(&left_out.left.join(", ")));
    Ok(PlannedBackup { args, note })
}
