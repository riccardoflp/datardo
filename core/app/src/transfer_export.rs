//! Ported from `src/main/transfer-writers.ts` (`writeExport`) and `src/main/transfer-steps.ts`
//!
//! The writer of an export (`transfer.export`): the documents of the export's read, a batch at a time through the
//! connection's client and written as they come, never a whole collection in memory, to `<file>.part` in the export's
//! format, then renamed to the file once complete. Cancel stops after the batch being written, and a cancel or a
//! failure deletes the part. A CSV export of the tree, which shows no table, reads the documents twice: first for the
//! top-level fields of every document, its columns.

use crate::transfer_writers::{Batches, Sink, WriteRun};
use datardo_engines::mongodb::document_of_bytes;
use datardo_features::backup::types::BATCH_DOCUMENTS;
use datardo_features::transfer::csv_write::{CsvColumn, csv_table, plain_columns, to_csv};
use datardo_features::transfer::export::{ExportWriterArgs, export_end, export_pieces, export_request, relaxed};
use datardo_features::transfer::text::export_text;
use datardo_features::transfer::types::is_plain_object;
use datardo_runner::Thrown;
use datardo_shared::engine_request::MongoRequest;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::WorkChange;
use datardo_shared::state::tasks::ExportFormat;
use std::path::PathBuf;

/// The writer of the file of an export.
pub const EXPORT_WRITER: &str = "transfer.export";

fn say(run: &WriteRun<'_>, change: WorkChange) {
    if let Some(progress) = &run.progress {
        progress(change);
    }
}

fn documents_of(batch: &[Vec<u8>]) -> Result<Vec<Json>, Thrown> {
    batch.iter().map(|bytes| document_of_bytes(bytes).map_err(|error| Thrown::message(error.message))).collect()
}

fn stop_if_cancelled(run: &WriteRun<'_>) -> Result<(), Thrown> {
    if run.cancel.is_cancelled() { Err(Thrown::cancelled()) } else { Ok(()) }
}

/// The columns of a CSV export of the tree, which shows no table: the top-level fields of every document, read first.
async fn all_columns(
    run: &WriteRun<'_>,
    args: &ExportWriterArgs,
    request: &MongoRequest,
) -> Result<Vec<CsvColumn>, Thrown> {
    let mut keys = JsonObject::new();
    let mut batches = Batches::open(run.engines, &args.connection, request, BATCH_DOCUMENTS, run.cancel).await?;
    let read = async {
        while let Some(batch) = batches.next(run.cancel).await? {
            stop_if_cancelled(run)?;
            let rows: Vec<Json> = documents_of(&batch)?.into_iter().filter(is_plain_object).collect();
            for column in plain_columns(&rows) {
                keys.insert(column.key, Json::Null);
            }
        }
        Ok::<(), Thrown>(())
    }
    .await;
    batches.close().await;
    read?;
    Ok(plain_columns(&[Json::Object(keys)]))
}

/// The documents of the read written to the sink; how many.
async fn write_documents(
    run: &WriteRun<'_>,
    sink: &mut Sink,
    args: &ExportWriterArgs,
    request: &MongoRequest,
) -> Result<usize, Thrown> {
    let columns = match (&args.format, &args.columns) {
        (ExportFormat::Csv, Some(columns)) => Some(columns.clone()),
        (ExportFormat::Csv, None) => Some(all_columns(run, args, request).await?),
        _ => None,
    };
    if let Some(columns) = &columns {
        sink.write(format!("\u{FEFF}{}", to_csv(&csv_table(&[], columns))).as_bytes()).await?;
    }
    let format = if args.format == ExportFormat::Json { ExportFormat::Json } else { ExportFormat::Jsonl };
    let mut count = 0;
    let mut batches = Batches::open(run.engines, &args.connection, request, BATCH_DOCUMENTS, run.cancel).await?;
    let read = async {
        while let Some(batch) = batches.next(run.cancel).await? {
            let documents = documents_of(&batch)?;
            match &columns {
                None => sink.write(export_pieces(format, &documents, count).as_bytes()).await?,
                Some(columns) => {
                    let rows: Vec<Json> = documents.iter().map(relaxed).filter(is_plain_object).collect();
                    let table = csv_table(&rows, columns);
                    sink.write(to_csv(&table[1.min(table.len())..]).as_bytes()).await?;
                }
            }
            count += documents.len();
            #[allow(clippy::cast_precision_loss)]
            say(run, WorkChange { detail: Some(export_text::progress(count as f64)), ..WorkChange::default() });
            stop_if_cancelled(run)?;
        }
        Ok::<(), Thrown>(())
    }
    .await;
    batches.close().await;
    read?;
    if columns.is_none() {
        sink.write(export_end(format, count).as_bytes()).await?;
    }
    Ok(count)
}

/// `transfer.export`: the documents of the export's read written to `<path>.part` in its format, a batch at a time,
/// then renamed to `path`; the part is deleted when it fails or is cancelled. Gives the documents written.
///
/// # Errors
/// A text of the arguments that does not parse, the server's or the system's error, or [`Thrown::Cancelled`].
pub async fn write_export(run: &WriteRun<'_>, path: &str, args: &ExportWriterArgs) -> Result<u64, Thrown> {
    let request = export_request(args).map_err(|failure| Thrown::message(failure.message))?;
    let part = PathBuf::from(format!("{path}.part"));
    let mut sink = Sink::create(&part, false).await?;
    say(
        run,
        WorkChange {
            title: Some(export_text::progress_title(args.collection.as_deref().unwrap_or(""))),
            detail: Some(export_text::progress(0.0)),
            ..WorkChange::default()
        },
    );
    let written = match write_documents(run, &mut sink, args, &request).await {
        Ok(count) => match sink.close().await {
            Ok(()) => {
                tokio::fs::rename(&part, path).await.map(|()| count).map_err(|error| crate::files::io_thrown(&error))
            }
            Err(error) => Err(error),
        },
        Err(error) => {
            drop(sink);
            Err(error)
        }
    };
    match written {
        Ok(count) => Ok(count as u64),
        Err(error) => {
            // What was written is of no use: the part goes, and the error is what the user is told.
            let _ = tokio::fs::remove_file(&part).await;
            Err(if run.cancel.is_cancelled() { Thrown::cancelled() } else { error })
        }
    }
}
