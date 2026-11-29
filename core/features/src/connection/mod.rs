//! Ported from `src/features/connection/index.ts`
//! The connection area: adding, editing, connecting and organizing the saved connections, and the files of
//! connections that import and export read and write (`src/features/connection`). Its Operations and its Reads are
//! listed in [`features`], as the runner starts them; Derivations and views are not listed. The reads of the main
//! process that import and export ask for (`connection.import:source`, `connection.import:parse`,
//! `connection.export:path`) and what a removal deletes (`connection.remove:counts`) are listed here too: each answers
//! what its app action returns.

use datardo_shared::feature::{
    Context, Decided, OperationFeature, ReadFeature, ReadRequest, ReadStart, Reply, RunnableFeature,
};
use datardo_shared::json::Json;

pub mod add;
pub mod allow_changes;
pub mod color_from_compass;
pub mod color_presets;
pub mod commands;
pub mod connect;
pub mod copy;
pub mod copy_string;
pub mod cut;
pub mod disconnect;
pub mod duplicate;
pub mod edit;
pub mod encryption;
pub mod export;
pub mod form;
pub mod import;
pub mod importing;
pub mod link_redis;
pub mod move_to_folder;
pub mod overview;
pub mod parts;
pub mod paste;
pub mod read_compass;
pub mod read_file;
pub mod read_form;
pub mod read_list;
pub mod read_only;
pub mod reconnect;
pub mod redis_string;
pub mod remove;
pub mod remove_folder;
pub mod rename_folder;
pub mod save;
pub mod secrets;
pub mod server_info;
pub mod set_color;
pub mod ssh_tunnel_target;
pub mod state;
pub mod string_secrets;
pub mod test;
#[cfg(test)]
pub(crate) mod testing;
pub mod text;
pub mod tls_in_uri;
pub mod trust_host_key;
pub mod types;
pub mod unlink_redis;
pub mod write_file;

/// The reply of a read the main process answers with its app action, as it is: the first, or `null`.
fn main_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// The request of a read the main process answers with its app action of the same name.
fn main_request(action: &str, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: action.to_owned(), args: args.clone() }))
}

fn import_source_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    main_request("connection.import-source", args)
}

fn import_parse_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    main_request("connection.import-parse", args)
}

fn export_path_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    main_request("connection.export-path", args)
}

fn removal_counts_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    main_request("connection.removal-counts", args)
}

/// `connection.import:source`: the file the main process read, answered by its app action.
pub const IMPORT_SOURCE_READ: ReadFeature =
    ReadFeature { id: "connection.import:source", request: import_source_request, parse: main_parse, after: None };

/// `connection.import:parse`: the connections of the file, parsed by the main process.
pub const IMPORT_PARSE_READ: ReadFeature =
    ReadFeature { id: "connection.import:parse", request: import_parse_request, parse: main_parse, after: None };

/// `connection.export:path`: the path the system's dialog answered.
pub const EXPORT_PATH_READ: ReadFeature =
    ReadFeature { id: "connection.export:path", request: export_path_request, parse: main_parse, after: None };

/// `connection.remove:counts`: what the data folder keeps of a connection.
pub const REMOVAL_COUNTS_READ: ReadFeature =
    ReadFeature { id: "connection.remove:counts", request: removal_counts_request, parse: main_parse, after: None };

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(add::FEATURE),
        RunnableFeature::Operation(edit::FEATURE),
        RunnableFeature::Operation(save::FEATURE),
        RunnableFeature::Operation(connect::FEATURE),
        RunnableFeature::Operation(disconnect::FEATURE),
        RunnableFeature::Operation(reconnect::FEATURE),
        RunnableFeature::Operation(remove::FEATURE),
        RunnableFeature::Operation(OperationFeature { id: "connection.overview", plan: overview::plan }),
        RunnableFeature::Operation(secrets::FEATURE),
        RunnableFeature::Operation(read_only::FEATURE),
        RunnableFeature::Operation(allow_changes::FEATURE),
        RunnableFeature::Operation(duplicate::FEATURE),
        RunnableFeature::Operation(copy::FEATURE),
        RunnableFeature::Operation(cut::FEATURE),
        RunnableFeature::Operation(paste::FEATURE),
        RunnableFeature::Operation(set_color::FEATURE),
        RunnableFeature::Operation(move_to_folder::FEATURE),
        RunnableFeature::Operation(rename_folder::FEATURE),
        RunnableFeature::Operation(remove_folder::FEATURE),
        RunnableFeature::Operation(link_redis::FEATURE),
        RunnableFeature::Operation(unlink_redis::FEATURE),
        RunnableFeature::Operation(trust_host_key::FEATURE),
        RunnableFeature::Operation(import::FEATURE),
        RunnableFeature::Operation(export::FEATURE),
        RunnableFeature::Read(copy_string::FEATURE),
        RunnableFeature::Read(IMPORT_SOURCE_READ),
        RunnableFeature::Read(IMPORT_PARSE_READ),
        RunnableFeature::Read(EXPORT_PATH_READ),
        RunnableFeature::Read(REMOVAL_COUNTS_READ),
        RunnableFeature::Read(test::FEATURE),
        RunnableFeature::Read(server_info::FEATURE),
        RunnableFeature::Read(state::FEATURE),
        RunnableFeature::Read(form::FEATURE),
    ]
}
