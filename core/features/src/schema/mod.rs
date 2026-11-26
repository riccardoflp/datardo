//! Ported from `src/features/schema/index.ts`
//! The schema area: what a sample of documents is made of (`schema.analyze`), the ranges of its numbers and dates
//! (`schema.histogram`), the shares the Schema section writes (`schema.share`), and the Operations and the Reads the
//! runner starts. Derivations and views are not listed in [`features`]. `schema.sample` is an app read: the main
//! process carries out its [`SAMPLE_ACTION`] (`schema.sample`'s module says how), with the analysis on a worker
//! thread.

pub mod analysis;
pub mod analyze;
pub mod commands;
pub mod filter_from_value;
pub mod histogram;
pub mod sample;
pub mod share;
pub mod show;
pub mod text;
pub mod types;
pub mod view;

use datardo_shared::feature::RunnableFeature;

pub use sample::SAMPLE_ACTION;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::SHOW),
        RunnableFeature::Read(sample::SAMPLE),
        RunnableFeature::Operation(filter_from_value::FILTER_FROM_VALUE),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the tests of the schema area read (`test/unit/schema/context.ts`): the replies recorded from MongoDB 8.2
    //! (`test/fixtures/replies/`, R11.3), and the contexts of `shop.orders` on Local, on the read-only Production, or
    //! in a collection tab of a view.

    use crate::connection::testing::{mongo_connection, state_of};
    use datardo_shared::feature::{Context, Platform, StartedBy};
    use datardo_shared::ids::{FeatureId, TabId};
    use datardo_shared::json::Json;
    use datardo_shared::state::tabs::{Tab, TabShows};
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    /// `Date.UTC(2026, 10, 18, 9)`.
    pub const NOW: f64 = 1_794_992_400_000.0;

    /// A recorded reply of the schema area: `worked-example-documents`, `paid-count`, `every-type-documents`, …
    pub fn schema_reply(name: &str) -> Json {
        let path = format!("{}/../../test/fixtures/replies/mongodb-8.2-schema-{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The documents of a recorded sample.
    pub fn schema_documents(name: &str) -> Vec<Json> {
        match schema_reply(&format!("{name}-documents")) {
            Json::Array(documents) => documents,
            _ => panic!("The recorded documents of {name} are not a list"),
        }
    }

    /// An Int32 of canonical Extended JSON.
    pub fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// A context of the feature on `shop.orders` of Local, or of Production when `read_only`, without a tab.
    pub fn context_on(feature: &str, read_only: bool) -> Context {
        let saved = if read_only {
            mongo_connection(&json!({ "name": "Production", "readOnly": true }))
        } else {
            mongo_connection(&json!({}))
        };
        Context {
            feature: FeatureId::from(feature),
            now: NOW,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::Collection {
                connection: saved.saved.id.clone(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            },
            state: Arc::new(state_of(&[saved])),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// A context of the feature with the collection tab `t1` active, of `shop.orders`, or of a view when `view`.
    pub fn context_in_tab(feature: &str, view: bool) -> Context {
        let local = mongo_connection(&json!({}));
        let tab = Tab {
            id: TabId::from("t1"),
            shows: TabShows::Collection {
                connection: local.saved.id.clone(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: Some(view),
            },
            section: None,
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        };
        let mut state = state_of(&[local]);
        state.tabs.tabs = vec![tab];
        state.tabs.active = Some(TabId::from("t1"));
        Context {
            feature: FeatureId::from(feature),
            now: NOW,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }
}
