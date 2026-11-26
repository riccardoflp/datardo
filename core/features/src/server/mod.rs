//! Ported from `src/features/server/index.ts`
//! The Operations and the Reads of the Server area, as the runner starts them. Derivations and the views of the
//! sections are not listed; `server.show` and `server.slow-log` are, for the tree and Go to, which open the page.

pub mod clients;
pub mod commands;
pub mod kill_client;
pub mod largest_keys;
pub mod rank_keys;
pub mod read_clients;
pub mod read_config;
pub mod read_info;
pub mod read_memory;
pub mod read_slow_log;
pub mod show;
pub mod slow_log;
pub mod slow_log_reset;
pub mod text;
pub mod types;
pub mod unavailable;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::{OperationFeature, ReadFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    let read = |id, request, parse| RunnableFeature::Read(ReadFeature { id, request, parse, after: None });
    let operation = |id, plan| RunnableFeature::Operation(OperationFeature { id, plan });
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(show::CLIENT_ID_READ),
        RunnableFeature::Operation(slow_log::FEATURE),
        read("server.read-info", read_info::request, read_info::parse),
        read("server.read-clients", read_clients::request, read_clients::parse),
        operation("server.kill-client", kill_client::plan),
        read("server.read-slow-log", read_slow_log::request, read_slow_log::parse),
        operation("server.slow-log-reset", slow_log_reset::plan),
        read("server.read-memory", read_memory::request, read_memory::parse),
        read("server.largest-keys", largest_keys::request, largest_keys::parse),
        read("server.read-config", read_config::request, read_config::parse),
    ]
}
