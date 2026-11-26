//! The user area: the users and the roles of a MongoDB deployment, as the Users and roles page reads and changes them.

pub mod list;
pub mod list_roles;
pub mod page;
pub mod privilege_summary;
pub mod role_reference;
pub mod signed_in;
pub mod text;
pub mod types;
pub mod write;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! What the tests of the user area start the features from (`test/unit/user/context.ts`): the database `shop` of
    //! Local, the replies of MongoDB 8.2 recorded in `test/fixtures/replies`, and readers of what a feature returns.

    use datardo_shared::connection::{ConnectionView, no_secrets_saved};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::{Context, Platform, ReadRequest, ReadStart, StartedBy};
    use datardo_shared::ids::{ConnectionId, FeatureId};
    use datardo_shared::json::Json;
    use datardo_shared::state::initial_state;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    /// The identifier of Local.
    pub fn local_id() -> &'static str {
        "c-local"
    }

    /// Local, a MongoDB connection that writes.
    pub fn local() -> ConnectionView {
        let mut local: ConnectionView = serde_json::from_value(json!({
            "id": "c-local",
            "name": "Local",
            "engine": "mongodb",
            "hosts": "db1:27017",
            "readOnly": false,
            "keepsUndo": true,
            "address": "mongodb://ada@db1:27017/app",
            "secrets": datardo_shared::json::to_json(&no_secrets_saved()),
        }))
        .unwrap();
        local.secrets.connection_string = true;
        local.secrets.password = true;
        local
    }

    /// A context of the feature on `shop` of Local, at a fixed time.
    pub fn context_on(feature: &str) -> Context {
        let mut state = initial_state();
        state.connections.saved = vec![local()];
        Context {
            feature: FeatureId::from(feature),
            now: 1_779_094_800_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::Database { connection: ConnectionId::from(local_id()), database: "shop".to_owned() },
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// A reply of MongoDB 8.2 recorded in `test/fixtures/replies`.
    pub fn recorded(name: &str) -> Json {
        let path = format!("{}/../../test/fixtures/replies/mongodb-8.2-user-{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// The database and the command of each request of a read (its method, for a request that is not a command).
    pub fn sent(start: ReadStart) -> Vec<(String, Json)> {
        let ReadStart::Request(ReadRequest::Engine { requests, .. }) = start else {
            panic!("Expected a read of an engine")
        };
        requests
            .into_iter()
            .map(|each| match each.request {
                EngineRequest::Mongodb(mongo) if mongo.method == "runCommand" => {
                    (mongo.database, mongo.arguments.into_iter().next().unwrap_or(Json::Null))
                }
                EngineRequest::Mongodb(mongo) => (mongo.database, Json::String(mongo.method)),
                EngineRequest::Redis(_) => panic!("Expected a request to MongoDB"),
            })
            .collect()
    }
}
