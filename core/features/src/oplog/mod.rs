//! Ported from `src/features/oplog/index.ts`
//! Publishing the writes for redis-oplog: the Operations and the Read of the area, as the runner starts them, are in
//! [`features`]; Derivations and views are not listed. The read of the documents by `_id` (`oplog.read-documents`) has
//! no card of its own: it is on the **Reads** line of `oplog.publish`.

pub mod changes;
pub mod message;
pub mod playground_writes;
pub mod publish;
pub mod publish_error;
pub mod reads;
pub mod scope;
pub mod text;
pub mod types;
pub mod updated_fields;

use datardo_shared::feature::{ReadFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(publish::PUBLISH),
        RunnableFeature::Operation(playground_writes::PLAYGROUND_WRITES),
        RunnableFeature::Read(ReadFeature {
            id: "oplog.read-documents",
            request: reads::documents::request,
            parse: reads::documents::parse,
            after: None,
        }),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the unit tests of redis-oplog start from (`test/unit/undo/harness.ts`): the saved connections Local
    //! (MongoDB) and Cache local (Redis), the app's state that holds them, and a context of a feature.

    use datardo_shared::connection::{ConnectionView, SecretsSaved, no_secrets_saved};
    use datardo_shared::feature::{Answers, Context, Outcome, Platform, StartedBy, Step};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::json::{Json, to_json};
    use datardo_shared::state::{AppState, initial_state};
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    /// A saved connection, MongoDB unless `more` says otherwise, with the fields of `more` over its own.
    pub fn connection(id: &str, name: &str, more: Json) -> ConnectionView {
        let mut saved = json!({
            "id": id,
            "name": name,
            "engine": "mongodb",
            "hosts": "db1:27017",
            "readOnly": false,
            "keepsUndo": true,
            "secrets": to_json(&SecretsSaved { connection_string: true, ..no_secrets_saved() }),
        });
        if let (Some(saved), Json::Object(more)) = (saved.as_object_mut(), more) {
            saved.extend(more);
        }
        serde_json::from_value(saved).unwrap()
    }

    /// Cache local, the Redis connection.
    pub fn cache_connection() -> ConnectionView {
        connection("c-cache", "Cache local", json!({ "engine": "redis", "hosts": "cache:6379" }))
    }

    /// The app's state with these saved connections.
    pub fn app_state_with(connections: Vec<ConnectionView>) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.saved = connections;
        state
    }

    /// A context of the feature, on the app, at 14:00 on 19 November 2026 in Europe/Rome.
    pub fn context_of(feature: &str, state: AppState) -> Context {
        Context {
            feature: FeatureId::from(feature),
            now: 1_795_093_200_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state),
        }
    }

    /// The steps of a plan, or none when the outcome is not a plan.
    pub fn steps_of(outcome: &Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Run { plan } => plan.steps.clone(),
            _ => vec![],
        }
    }

    /// Answers with these arguments, and the other answers of `more`.
    pub fn with_args(args: Json, more: Json) -> Answers {
        let mut answers = Answers::new();
        answers.insert("args".to_owned(), args);
        if let Json::Object(more) = more {
            answers.extend(more);
        }
        answers
    }
}
