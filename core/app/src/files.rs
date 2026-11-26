//! The file steps the runner carries out: a file the user chose, written with the content its writer builds. The
//! writers run in the core, so what they read (the passwords of an export) never reaches the window. Ported from
//! `src/main/files.ts`; the writers of the areas not yet ported (exports, backups, tasks, keys, GridFS, charts,
//! saved queries) fail with *Not yet ported*.

use crate::connections::{full_connection_string, option_secrets, saved_connections};
use crate::saved_queries::{FileChange, QUERY_FILE_WRITER, query_file};
use crate::services::Services;
use datardo_features::connection::encryption::{FileCrypto, Sealed};
use datardo_features::connection::text::transfer_text;
use datardo_features::connection::types::{file_of_connection, json_fields};
use datardo_features::connection::write_file::{ExportFormat, ExportOptions, ExportSecrets, connections_to_text};
use datardo_features::playground::text::save as playground_save;
use datardo_features::relation::text::svg;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, FileWriter, PortFuture, Progress};
use datardo_shared::feature::{FileAction, FileStep};
use datardo_shared::json::Json;
use datardo_storage::{file_crypto, write_atomically};
use std::path::{Path, PathBuf};
use std::sync::Weak;

/// The cryptography of `connection.encryption`, from the storage's: PBKDF2-SHA512, AES-256-GCM, random bytes.
pub struct StorageCrypto;

impl FileCrypto for StorageCrypto {
    fn pbkdf2(&self, passphrase: &[u8], salt: &[u8], iterations: u32, length: usize) -> Vec<u8> {
        file_crypto::pbkdf2(passphrase, salt, iterations, length)
    }

    fn seal(&self, key: &[u8], iv: &[u8], plaintext: &[u8]) -> Sealed {
        // A key or an IV of the wrong size is a mistake of the feature: it seals nothing, which no file can open.
        file_crypto::seal(key, iv, plaintext).map_or_else(
            |_| Sealed { ciphertext: Vec::new(), tag: Vec::new() },
            |sealed| Sealed { ciphertext: sealed.ciphertext, tag: sealed.tag },
        )
    }

    fn open(&self, key: &[u8], iv: &[u8], tag: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
        file_crypto::open(key, iv, tag, ciphertext)
    }

    fn random(&self, size: usize) -> Vec<u8> {
        file_crypto::random(size).unwrap_or_else(|_| vec![0; size])
    }
}

/// An error of the system as the runner gives it to `runner.error`: its message, and its code when it has one.
#[must_use]
pub fn io_thrown(error: &std::io::Error) -> Thrown {
    match error.raw_os_error() {
        Some(code) => Thrown::with_code(error.to_string(), Json::from(code)),
        None => Thrown::message(error.to_string()),
    }
}

fn text_of(args: &Json, name: &str) -> String {
    json_fields(Some(args)).get(name).and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// `connection.write-file` `{ ids, format, secrets, passphrase }`: the connections as a file of connections.
fn connections_file(services: &Services, args: &Json) -> Result<String, Thrown> {
    let fields = json_fields(Some(args));
    let ids: Vec<&str> = fields
        .get("ids")
        .and_then(Json::as_array)
        .map(|ids| ids.iter().filter_map(Json::as_str).collect())
        .unwrap_or_default();
    let format = match fields.get("format").and_then(Json::as_str) {
        Some("compass") => ExportFormat::Compass,
        Some("list") => ExportFormat::List,
        _ => ExportFormat::Datardo,
    };
    let secrets = match fields.get("secrets").and_then(Json::as_str) {
        Some("include") => ExportSecrets::Include,
        Some("encrypt") => ExportSecrets::Encrypt,
        _ => ExportSecrets::Remove,
    };
    let passphrase = fields.get("passphrase").and_then(Json::as_str).unwrap_or_default().to_owned();
    let connections: Vec<_> = saved_connections(services)
        .iter()
        .filter(|each| ids.contains(&each.id.as_str()))
        .map(|each| {
            let full = full_connection_string(services, &each.id);
            file_of_connection(
                each,
                full.as_ref().map_or("", |full| full.expose()),
                &option_secrets(services, &each.id),
            )
        })
        .collect();
    let options = ExportOptions { format, secrets, passphrase: Some(passphrase) };
    connections_to_text(&connections, &options, &StorageCrypto)
        .map(|written| written.text)
        .map_err(|problem| Thrown::message(transfer_text::could_not_export(&problem.problem)))
}

/// The writers of the content of a file, by name: the text they write, or `None` for a writer not yet ported.
fn content(services: &Services, writer: &str, args: &Json) -> Option<Result<String, Thrown>> {
    match writer {
        "connection.write-file" => Some(connections_file(services, args)),
        "pubsub.messages" => Some(crate::pubsub_commands::messages_file(services, args)),
        // The text was made when the plan was: the script, the change events, the picture, the rules.
        "playground.text" | "watch.export" | "relation.svg" | "table.formatting-file" => {
            Some(Ok(text_of(args, "text")))
        }
        _ => None,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The message a file that could not be written ends with, for the writers whose card words it.
fn failure_of(writer: &str, path: &Path, error: &std::io::Error) -> Thrown {
    match writer {
        "playground.text" => Thrown::message(playground_save::failed(&file_name(path), &error.to_string())),
        "relation.svg" => Thrown::message(svg::not_saved(&error.to_string())),
        _ => io_thrown(error),
    }
}

/// Carries out the file steps, recording the files a write wrote: only such a file may be opened with the system's
/// program (R14.10).
pub struct Files(pub Weak<Services>);

impl Files {
    fn carry_out(&self, step: &FileStep) -> Result<(), Thrown> {
        let services = self.0.upgrade().ok_or_else(|| Thrown::message("Datardo is quitting."))?;
        let path = PathBuf::from(&step.path);
        match step.action {
            FileAction::Delete => match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(io_thrown(&error)),
            },
            FileAction::CreateFolder => std::fs::create_dir_all(&path).map_err(|error| io_thrown(&error)),
            FileAction::Rename => {
                // `content.args.to` is the new path; a file already there is never replaced.
                let to = step.content.as_ref().map(|content| text_of(&content.args, "to")).unwrap_or_default();
                if to.is_empty() {
                    return Err(Thrown::message(format!("Datardo has no new name for {}.", step.path)));
                }
                if Path::new(&to).exists() {
                    return Err(Thrown::message(format!("{to} already exists.")));
                }
                std::fs::rename(&path, &to).map_err(|error| io_thrown(&error))
            }
            FileAction::Write => {
                let Some(content) = &step.content else {
                    return Err(Thrown::message(format!("Datardo has no writer for {}.", step.path)));
                };
                let Some(text) = self::content(&services, &content.writer, &content.args) else {
                    return Err(Thrown::message(format!("Not yet ported: {}", content.writer)));
                };
                write_atomically(&path, text?.as_bytes(), false)
                    .map_err(|error| failure_of(&content.writer, &path, &error))?;
                services.record_written(path, &content.writer);
                Ok(())
            }
        }
    }
}

impl FileWriter for Files {
    fn write<'a>(
        &'a self,
        step: &'a FileStep,
        _cancel: &'a CancellationToken,
        _progress: Progress,
    ) -> PortFuture<'a, Result<(), Thrown>> {
        Box::pin(async move {
            // The files of a queries folder, which the saved-query area writes, renames and deletes.
            if let Some(content) = step.content.as_ref().filter(|content| content.writer == QUERY_FILE_WRITER) {
                let services = self.0.upgrade().ok_or_else(|| Thrown::message("Datardo is quitting."))?;
                let change = match step.action {
                    FileAction::Write => Some(FileChange::Write),
                    FileAction::Rename => Some(FileChange::Rename),
                    FileAction::Delete => Some(FileChange::Delete),
                    FileAction::CreateFolder => None,
                };
                return query_file(&services, change, &step.path, &content.args).await;
            }
            self.carry_out(step)
        })
    }
}
