//! Ported from `src/features/connection/form.ts`
//! Feature: connection.form — the app tab where a connection is written, with the fields of its engine, its TLS
//! settings, its SSH tunnel and, for MongoDB, its redis-oplog link, then tested and saved.
//!
//! No secret reaches it (R14.3): a saved connection comes as its settings, its connection string without secrets, and
//! which secrets are saved. An empty password field keeps the saved one (`connection.read-form`).

use super::text::form_view_text as text;
use super::types::json_fields;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;
use serde::Serialize;
use serde_json::json;

/// The button of the system's file dialog (connection.form, After).
pub const CHOOSE_BUTTON: &str = text::CHOOSE;

/// A filter of the dialog that chooses a certificate.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct FileFilter {
    /// Its name.
    pub name: &'static str,
    /// Its extensions.
    pub extensions: &'static [&'static str],
}

/// The filters of the dialog that chooses a certificate: the certificates, or all files.
pub const CERTIFICATE_FILTERS: [FileFilter; 2] = [
    FileFilter { name: text::CERTIFICATES, extensions: &["pem", "crt", "cer", "key"] },
    FileFilter { name: text::ALL_FILES, extensions: &["*"] },
];

/// Feature: connection.form — **Browse…** beside a file: `args` is `{ title, kind }`; the main process opens the
/// system's file dialog and answers the path chosen, or null.
///
/// # Errors
///
/// None.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_fields(Some(args));
    let title = fields.get("title").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!(""));
    let kind = fields.get("kind").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!("file"));
    Ok(ReadStart::Request(ReadRequest::App {
        action: "connection.choose-file".to_owned(),
        args: json!({ "title": title, "kind": kind }),
    }))
}

/// Feature: connection.form — the path chosen, or null when the dialog was dismissed.
///
/// # Errors
///
/// None.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(chosen)) => Json::String(chosen),
        _ => Json::Null,
    })
}

/// Feature: connection.form.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.form", request, parse, after: None };

#[cfg(test)]
mod connection_form {
    use super::*;
    use crate::connection::testing::{app_context, assert_json, decided, started, state_of};

    #[test]
    fn asks_the_main_process_for_a_file_with_browse_and_gives_the_path_chosen() {
        let context = app_context("connection.form", state_of(&[]));
        assert_json(
            &started(request(&context, &json!({ "title": "Choose the CA certificate", "kind": "certificate" }))),
            &json!({
                "kind": "app",
                "action": "connection.choose-file",
                "args": { "title": "Choose the CA certificate", "kind": "certificate" },
            }),
        );
        assert_eq!(decided(parse(&[Reply::App(json!("C:/certs/ca.pem"))], &Json::Null)), json!("C:/certs/ca.pem"));
        assert_eq!(decided(parse(&[Reply::App(Json::Null)], &Json::Null)), Json::Null);
    }
}
