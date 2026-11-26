//! Ported from `src/features/console/index.ts`
//! Redis's console: its sessions, the lines typed, the replies, and the server's commands. The Operations and the
//! Reads of the area, as the runner starts them, are in [`features`]; Derivations and views are not listed.

pub mod classify;
pub mod clear;
pub mod clear_history;
pub mod command_docs;
pub mod command_flags;
pub mod commands;
pub mod connect;
pub mod copy_reply;
pub mod history;
pub mod output;
pub mod parse_line;
pub mod reply;
pub mod run;
pub mod secret_arguments;
pub mod session;
pub mod show;
pub mod stop;
pub mod text;
pub mod types;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::SHOW),
        RunnableFeature::Operation(connect::CONNECT),
        RunnableFeature::Operation(run::RUN),
        RunnableFeature::Operation(stop::STOP),
        RunnableFeature::Operation(clear::CLEAR),
        RunnableFeature::Operation(clear_history::CLEAR_HISTORY),
        RunnableFeature::Operation(copy_reply::COPY_REPLY),
        RunnableFeature::Read(command_flags::COMMAND_FLAGS),
        RunnableFeature::Read(command_docs::COMMAND_DOCS),
        // The counts a confirmation of console.run names (`DBSIZE`, `INFO keyspace`): the card's Reads line, with no
        // card of its own yet.
        RunnableFeature::Read(run::KEY_COUNT),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_ten_features_of_the_console() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(
            ids,
            [
                "console.show",
                "console.connect",
                "console.run",
                "console.stop",
                "console.clear",
                "console.clear-history",
                "console.copy-reply",
                "console.command-flags",
                "console.command-docs",
                "console.key-count",
            ]
        );
    }
}
