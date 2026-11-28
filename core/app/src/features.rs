//! The features the runner starts: those of the registry of `datardo_features`, then, until their areas list them
//! there, the features of the areas this application carries out that are ported but not listed yet (connections,
//! playground, scheduled tasks).
//! A feature the registry has is always the registry's: this list only fills what it lacks, and goes once it has them.

use datardo_features::connection as c;
use datardo_features::playground as p;
use datardo_features::task as t;
use datardo_runner::ports::{Catalog, Features};
use datardo_shared::feature::RunnableFeature;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The features ported whose areas do not list them in the registry yet.
fn unlisted() -> Vec<RunnableFeature> {
    use RunnableFeature::{Operation, Read};
    vec![
        Operation(c::add::FEATURE),
        Operation(c::allow_changes::FEATURE),
        Operation(c::connect::FEATURE),
        Read(c::copy_string::FEATURE),
        Operation(c::disconnect::FEATURE),
        Operation(c::duplicate::FEATURE),
        Operation(c::edit::FEATURE),
        Operation(c::export::FEATURE),
        Read(c::form::FEATURE),
        Operation(c::import::FEATURE),
        Operation(c::link_redis::FEATURE),
        Operation(c::move_to_folder::FEATURE),
        Operation(c::read_only::FEATURE),
        Operation(c::reconnect::FEATURE),
        Operation(c::remove_folder::FEATURE),
        Operation(c::rename_folder::FEATURE),
        Operation(c::save::FEATURE),
        Operation(c::secrets::FEATURE),
        Read(c::server_info::FEATURE),
        Operation(c::set_color::FEATURE),
        Read(c::state::FEATURE),
        Read(c::test::FEATURE),
        Operation(c::trust_host_key::FEATURE),
        Operation(c::unlink_redis::FEATURE),
        Operation(p::run::RUN),
        Read(p::run::CONNECT_READ),
        Read(p::run::STATEMENTS_READ),
        Operation(p::stop::STOP),
        Read(p::target::DATABASES_READ),
        Operation(p::target::TARGET),
        Operation(t::cancel::CANCEL),
        Operation(t::delete::DELETE),
        Operation(t::enable::ENABLE),
        Operation(t::missed::MISSED),
        Operation(t::retention::RETENTION),
        Operation(t::run::RUN),
        Operation(t::show::OPEN),
    ]
}

/// The registry's features, and those it does not list yet.
pub struct AppFeatures;

impl Features for AppFeatures {
    fn get(&self, id: &str) -> Option<RunnableFeature> {
        static UNLISTED: OnceLock<HashMap<&'static str, RunnableFeature>> = OnceLock::new();
        Catalog.get(id).or_else(|| {
            UNLISTED
                .get_or_init(|| unlisted().into_iter().map(|feature| (feature.id(), feature)).collect())
                .get(id)
                .copied()
        })
    }

    fn ids(&self) -> Vec<String> {
        let mut ids = Catalog.ids();
        ids.extend(unlisted().into_iter().map(|feature| feature.id().to_owned()));
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_features {
        use super::*;

        #[test]
        fn are_the_registry_s_first() {
            assert!(AppFeatures.get("settings.change").is_some());
            assert!(AppFeatures.get("connection.save").is_some());
            assert!(AppFeatures.get("tab.open").is_some());
            assert!(AppFeatures.get("window.close").is_some());
            assert!(AppFeatures.get("nothing.at-all").is_none());
        }

        #[test]
        fn are_listed_once() {
            let all = unlisted();
            let ids: std::collections::HashSet<&str> = all.iter().map(RunnableFeature::id).collect();
            assert_eq!(ids.len(), all.len());
        }
    }
}
