//! Ported from `src/main/transfer-steps.ts`
//!
//! The file steps of a backup (`backup.create`), as the runner's file writer carries them out: the writer of
//! `transfer_writers.rs`, then the notification of its card, done, cancelled or failed, which the writer sends itself
//! (as `key.export` does); the runner then says nothing of its own. The export (`transfer.export`) joins them once
//! its writer is ported.

use crate::connections::connection_name;
use crate::services::Services;
use crate::transfer_writers::{WriteRun, write_backup};
use datardo_features::backup::create::BackupWriterArgs;
use datardo_features::backup::creating::message::{BackupEnded, MessageArgs, backup_message, backup_what};
use datardo_features::backup::text::create_text;
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::{CancellationToken, EndsWithOwnMessage, Progress};
use datardo_shared::feature::{After, FileAction, FileStep, Plan, Step};
use datardo_shared::target::Target;
use std::sync::Arc;

/// The writers whose notification their writer sends.
const OWN_MESSAGES: [&str; 1] = ["backup.create"];

/// Whether a plan writes a file with one of these writers: the runner then says nothing of its own.
#[must_use]
pub fn ends_with_own_message(plan: &Plan) -> bool {
    plan.steps.iter().any(|step| match step {
        Step::File(file) => {
            file.content.as_ref().is_some_and(|content| OWN_MESSAGES.contains(&content.writer.as_str()))
        }
        _ => false,
    })
}

/// [`ends_with_own_message`], as the runner's port.
#[must_use]
pub fn own_message_port() -> EndsWithOwnMessage {
    Arc::new(ends_with_own_message)
}

/// Sends a notification of a card's `after`.
fn notify(services: &Services, feature: &str, after: After) {
    if let After::Notify { level, text, actions, details, element } = after {
        services.notify(Notice { actions, details, element, ..Notice::new(feature, level, text) });
    }
}

/// What a backup is of, by name, from its writer's arguments.
fn backup_what_of(args: &BackupWriterArgs, name: &str) -> String {
    let connection = args.connection.clone();
    let target = match (&args.database, &args.collection) {
        (Some(database), Some(collection)) => {
            Target::Collection { connection, database: database.clone(), collection: collection.clone() }
        }
        (Some(database), None) => Target::Database { connection, database: database.clone() },
        _ => Target::Connection { connection },
    };
    backup_what(&target, name)
}

/// Carries out a file step of a backup, and sends its notification; `None` for a step of another writer. Cancel and a
/// failure are given again, after their notification, for the runner to end the plan.
pub async fn carry_out_transfer_step(
    services: &Services,
    step: &FileStep,
    cancel: &CancellationToken,
    progress: Progress,
) -> Option<Result<(), Thrown>> {
    let content = step.content.as_ref()?;
    if step.action != FileAction::Write || !OWN_MESSAGES.contains(&content.writer.as_str()) {
        return None;
    }
    let args: BackupWriterArgs = match serde_json::from_value(content.args.clone()) {
        Ok(args) => args,
        Err(error) => return Some(Err(Thrown::message(error.to_string()))),
    };
    let what = backup_what_of(&args, &connection_name(services, &args.connection));
    let message = MessageArgs { connection: args.connection.clone(), format: args.format };
    let started = services.now();
    let run = WriteRun { engines: &services.engines, cancel, progress: Some(progress) };
    match write_backup(&run, &create_text::progress_title(&what), &step.path, &args).await {
        Ok(totals) => {
            let ended = BackupEnded::Done { totals, path: step.path.clone(), milliseconds: services.now() - started };
            notify(services, "backup.create", backup_message(&what, &message, &ended));
            Some(Ok(()))
        }
        Err(error) => {
            let ended =
                if error.is_cancelled() { BackupEnded::Cancelled } else { BackupEnded::Failed { error: error.text() } };
            notify(services, "backup.create", backup_message(&what, &message, &ended));
            Some(Err(error))
        }
    }
}
