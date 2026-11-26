//! Ported from `src/features/backup/creating/message.ts`
//! The notification that ends a backup (`backup.create`), which the writer of the main process sends once it knows how
//! the backup ended, what its buttons do when the feature is started again with them, and what a backup is of, by name.

use crate::backup::folder_layout::mongorestore_command;
use crate::backup::text::{BackupTotals, create_text as text};
use crate::backup::types::BackupFormat;
use crate::transfer::ask::choose_path::{PathAction, path_step};
use crate::tree::types::is_object;
use datardo_shared::feature::{After, Answers, Level, NotificationAction, Step};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::js::to_fixed;
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the backup is of, by name: the connection, the database, or `<database>.<collection>`.
#[must_use]
pub fn backup_what(target: &Target, connection_name: &str) -> String {
    match target {
        Target::Database { database, .. } => database.clone(),
        Target::Collection { database, collection, .. } => format!("{database}.{collection}"),
        Target::App
        | Target::Tab { .. }
        | Target::Connection { .. }
        | Target::RedisDatabase { .. }
        | Target::Key { .. } => connection_name.to_owned(),
    }
}

/// What a button of the notification does: the steps and what follows.
#[derive(Clone, PartialEq, Debug)]
pub struct ShownAction {
    /// The steps.
    pub steps: Vec<Step>,
    /// What follows.
    pub after: Vec<After>,
}

/// **Copy mongorestore command** and **Reveal file** or **Reveal folder** of the notification: `args.copy`, `args.reveal`.
#[must_use]
pub fn notification_action(answers: &Answers) -> Option<ShownAction> {
    let args = answers.get("args").filter(|args| is_object(args));
    let field =
        |name: &str| args.and_then(|args| args.get(name)).and_then(Json::as_str).filter(|text| !text.is_empty());
    if let Some(copy) = field("copy") {
        return Some(ShownAction { steps: Vec::new(), after: vec![After::Copy { text: copy.to_owned() }] });
    }
    field("reveal")
        .map(|reveal| ShownAction { steps: vec![Step::App(path_step(PathAction::Reveal, reveal))], after: Vec::new() })
}

/// How the writer of a backup ended: what it wrote, or that it was cancelled, or its error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BackupEnded {
    /// It wrote the backup.
    Done {
        /// What it wrote.
        totals: BackupTotals,
        /// Where.
        path: String,
        /// How long it took.
        #[serde(serialize_with = "serialize_js_number")]
        milliseconds: f64,
    },
    /// It was cancelled.
    Cancelled,
    /// It failed.
    Failed {
        /// Its error.
        error: String,
    },
}

/// The connection and the format of a backup, for its notification.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MessageArgs {
    /// The connection.
    pub connection: ConnectionId,
    /// The format.
    pub format: BackupFormat,
}

/// The notification that ends a backup, which its writer sends: *Backed up \<what\> (…) to \<path\> in \<s\> s.*, with
/// **Copy mongorestore command** and **Reveal file** or **Reveal folder**; *Backup of \<what\> cancelled: …*; or *Backup
/// of \<what\> failed: \<error\>*.
#[must_use]
pub fn backup_message(what: &str, args: &MessageArgs, ended: &BackupEnded) -> After {
    let notify = |level: Level, text: String, actions: Option<Vec<NotificationAction>>| After::Notify {
        level,
        text,
        actions,
        details: None,
        element: None,
    };
    match ended {
        BackupEnded::Cancelled => notify(Level::Info, text::cancelled(what), None),
        BackupEnded::Failed { error } => notify(Level::Error, text::failed(what, error), None),
        BackupEnded::Done { totals, path, milliseconds } => {
            let target = Target::Connection { connection: args.connection.clone() };
            let seconds = to_fixed(milliseconds / 1000.0, 1);
            let button = |label: &str, args: Json| NotificationAction {
                label: label.to_owned(),
                element: None,
                feature: FeatureId::from("backup.create"),
                target: target.clone(),
                args: Some(args),
            };
            let reveal = if args.format == BackupFormat::Archive { text::REVEAL_FILE } else { text::REVEAL_FOLDER };
            notify(
                Level::Success,
                text::done(what, totals, path, &seconds),
                Some(vec![
                    button(text::COPY_COMMAND, json!({ "copy": mongorestore_command(path, args.format) })),
                    button(reveal, json!({ "reveal": path })),
                ]),
            )
        }
    }
}
