//! Ported from `src/features/gridfs/commands.ts`
//! The commands of the GridFS area, each on the Commands line of its card (R2.3), which the list of every command
//! gathers. Those that act on a file act on the selected row of the page of a bucket, or on what the inspector shows.

use super::text;
use super::types::BucketRef;
use crate::command::{Command, command};
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of};

/// The commands of the GridFS area, in the order Go to lists them.
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("gridfs.show", text::commands::SHOW, None),
        command("gridfs.upload", text::commands::UPLOAD, None),
        command("gridfs.create-bucket", text::commands::CREATE_BUCKET, None),
        command("gridfs.download", text::commands::DOWNLOAD, None),
        command("gridfs.open", text::commands::OPEN, None),
        command("gridfs.rename", text::commands::RENAME, None),
        command("gridfs.edit-metadata", text::commands::EDIT_METADATA, None),
        command("gridfs.delete", text::commands::DELETE, None),
        command("gridfs.drop-bucket", text::commands::DROP_BUCKET, None),
    ]
}

/// The bucket of a tab, when it shows the page of a bucket.
#[must_use]
pub fn bucket_of_shows(shows: &TabShows) -> Option<BucketRef> {
    let TabShows::Page { connection, page, database: Some(database), of, .. } = shows else {
        return None;
    };
    if page != "gridfs" {
        return None;
    }
    let bucket = of.as_ref()?.first()?;
    Some(BucketRef { connection: connection.clone(), database: database.clone(), bucket: bucket.clone() })
}

/// The database a tab shows something of.
fn database_of_shows(shows: &TabShows) -> Option<&str> {
    match shows {
        TabShows::Collection { database, .. } | TabShows::Document { database, .. } => Some(database),
        TabShows::Page { database, .. } => database.as_deref(),
        _ => None,
    }
}

/// Whether a command of this area is offered now. **Upload files to GridFS…** of `gridfs.create-bucket` is for the
/// database of the active tab when it is not the page of a bucket, whose own **Upload files to GridFS…** is
/// `gridfs.upload`; every other acts on the bucket of the active tab, and those of a file on its selected file. A
/// read-only connection does not hide them: the feature refuses, and says why.
#[must_use]
pub fn is_grid_fs_command_offered(state: &AppState, id: &str) -> bool {
    let Some(tab) = active_tab_of(&state.tabs) else {
        return false;
    };
    let bucket = bucket_of_shows(&tab.shows);
    if id == "gridfs.create-bucket" {
        return bucket.is_none() && database_of_shows(&tab.shows).is_some();
    }
    bucket.is_some()
}
