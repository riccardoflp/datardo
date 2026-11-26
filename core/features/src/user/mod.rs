//! Ported from `src/features/user/index.ts`
//! The user area: the users and the roles of a MongoDB deployment, as the Users and roles page reads and changes them.
//! [`features`] lists the Operations and the Reads of the user area, as the runner starts them. Derivations and the
//! inspector are not listed; `user.show` is, for the tree's database menu and Go to, which open the page.

pub mod change_password;
pub mod commands;
pub mod create;
pub mod create_role;
pub mod delete;
pub mod delete_role;
pub mod edit_role;
pub mod grant_role;
pub mod list;
pub mod list_roles;
pub mod page;
pub mod privilege_summary;
pub mod revoke_role;
pub mod role_reference;
pub mod show;
pub mod signed_in;
pub mod text;
pub mod types;
pub mod write;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::FEATURE),
        RunnableFeature::Read(page::reads::DATABASES_READ),
        RunnableFeature::Read(list::LIST),
        RunnableFeature::Read(list_roles::LIST_ROLES),
        RunnableFeature::Read(signed_in::SIGNED_IN),
        RunnableFeature::Operation(create::CREATE),
        RunnableFeature::Operation(change_password::CHANGE_PASSWORD),
        RunnableFeature::Operation(grant_role::GRANT_ROLE),
        RunnableFeature::Operation(revoke_role::REVOKE_ROLE),
        RunnableFeature::Operation(delete::DELETE),
        RunnableFeature::Operation(create_role::CREATE_ROLE),
        RunnableFeature::Operation(edit_role::EDIT_ROLE),
        RunnableFeature::Operation(delete_role::DELETE_ROLE),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the tests of the user area start the features from (`test/unit/user/context.ts`): the database `shop` of
    //! Local, the replies of MongoDB 8.2 recorded in `test/fixtures/replies`, and readers of what a feature returns.

    use datardo_shared::connection::{ConnectionView, no_secrets_saved};
    use datardo_shared::engine_request::EngineRequest;
    use datardo_shared::feature::{
        After, Answers, Context, Decided, Outcome, Plan, Platform, ReadRequest, ReadStart, StartedBy, Step,
        first_answers,
    };
    use datardo_shared::ids::{ConnectionId, FeatureId};
    use datardo_shared::json::Json;
    use datardo_shared::question::{Field, Question};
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
            now: 1_794_992_400_000.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::Database { connection: ConnectionId::from(local_id()), database: "shop".to_owned() },
            state: Arc::new(state),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// Production, a read-only MongoDB connection.
    pub fn production() -> ConnectionView {
        let mut production = local();
        production.saved.name = "Production".to_owned();
        production.saved.read_only = true;
        production
    }

    /// A context of the feature on `shop` of a connection.
    pub fn context_with(feature: &str, connection: ConnectionView) -> Context {
        let mut context = context_on(feature);
        let mut state = initial_state();
        state.connections.saved = vec![connection];
        context.state = Arc::new(state);
        context
    }

    /// The answers of a feature started with these arguments, and the answers and reads given so far.
    pub fn started(args: Json, more: Json) -> Answers {
        let mut answers = first_answers(args);
        if let Json::Object(more) = more {
            answers.extend(more);
        }
        answers
    }

    /// The arguments of a feature started on a user or a role of `shop` of Local, with more.
    pub fn on_shop(more: Json) -> Json {
        let mut args = json!({ "connection": local_id(), "database": "shop" });
        if let (Json::Object(args), Json::Object(more)) = (&mut args, more) {
            args.extend(more);
        }
        args
    }

    /// Who a connection signed in as `app@shop` is, as `user.signed-in` returns it.
    pub fn signed_in_as_app() -> Json {
        json!({ "users": [{ "user": "app", "db": "shop" }], "roles": [{ "role": "readWrite", "db": "shop" }] })
    }

    /// A connection that did not sign in.
    pub fn not_signed_in() -> Json {
        json!({ "users": [], "roles": [] })
    }

    /// The plan of an outcome, which must be one.
    pub fn plan_of(outcome: Decided<Outcome>) -> Plan {
        match outcome.unwrap() {
            Outcome::Run { plan } => *plan,
            other => panic!("Expected a plan, got {other:?}"),
        }
    }

    /// The question of an outcome, which must be one.
    pub fn question_of(outcome: Decided<Outcome>) -> Question {
        match outcome.unwrap() {
            Outcome::Ask { question } => question,
            other => panic!("Expected a question, got {other:?}"),
        }
    }

    /// The code and message of a refusal, which the outcome must be.
    pub fn refusal_of(outcome: Decided<Outcome>) -> (String, String) {
        match outcome.unwrap() {
            Outcome::Refuse { code, message } => (code.as_str().to_owned(), message),
            other => panic!("Expected a refusal, got {other:?}"),
        }
    }

    /// The texts of the steps of a plan.
    pub fn step_texts(plan: &Plan) -> Vec<String> {
        plan.steps.iter().map(|step| step.text().to_owned()).collect()
    }

    /// The command a plan's only step sends, and the database it is sent to.
    pub fn sent_command(plan: &Plan) -> Json {
        let Some(Step::Engine(step)) = plan.steps.first() else { panic!("Expected an engine step") };
        let EngineRequest::Mongodb(request) = &step.request else { panic!("Expected a command") };
        assert_eq!(request.method, "runCommand", "Expected a command");
        json!({ "database": request.database, "command": request.arguments.first().cloned().unwrap_or(Json::Null) })
    }

    /// The default of each field of a question, by its key; `null` for a field without one.
    pub fn defaults_of(question: &Question) -> Vec<(String, Json)> {
        question
            .fields
            .iter()
            .map(|field| match field {
                Field::Text(text) => (text.key.clone(), text.default.clone().map_or(Json::Null, Json::String)),
                Field::PickOne(pick) => (pick.key.clone(), pick.default.clone().map_or(Json::Null, Json::String)),
                Field::PickMany(pick) => (pick.key.clone(), datardo_shared::json::to_json(&pick.default)),
            })
            .collect()
    }

    /// Everything of a plan a person or the Log can read: its title, its steps' texts, its danger and its
    /// notifications.
    pub fn readable(plan: &Plan) -> String {
        let notes: Vec<String> = plan
            .after
            .iter()
            .flat_map(|after| match after {
                After::Notify { text, details, .. } => vec![text.clone(), details.clone().unwrap_or_default()],
                _ => vec![],
            })
            .collect();
        json!([plan.title, step_texts(plan), plan.danger, plan.undo, notes]).to_string()
    }

    /// What TypeScript returns for a feature in `tests/fixtures/user/outcomes.json`: whether the connection is
    /// read-only, the answers, and the outcome.
    pub fn typescript_outcomes(feature: &str) -> Vec<(bool, Answers, Json)> {
        let cases: Json = serde_json::from_str(include_str!("../../tests/fixtures/user/outcomes.json")).unwrap();
        cases
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["feature"] == json!(feature))
            .map(|case| {
                (case["readOnly"] == json!(true), case["answers"].as_object().unwrap().clone(), case["outcome"].clone())
            })
            .collect()
    }

    /// Asserts that a feature returns, for each case of the fixture, what TypeScript returns.
    pub fn assert_typescript_outcomes(feature: &str, plan: fn(&Context, &Answers) -> Decided<Outcome>) {
        let cases = typescript_outcomes(feature);
        assert!(!cases.is_empty(), "no case of {feature}");
        for (read_only, answers, expected) in cases {
            let connection = if read_only { production() } else { local() };
            let outcome = plan(&context_with(feature, connection), &answers).unwrap();
            assert_eq!(datardo_shared::json::to_json(&outcome), expected, "{}", Json::Object(answers));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_operations_and_the_reads_of_the_area_as_the_runner_starts_them() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(
            ids,
            [
                "user.show",
                "user.show:databases",
                "user.list",
                "user.list-roles",
                "user.signed-in",
                "user.create",
                "user.change-password",
                "user.grant-role",
                "user.revoke-role",
                "user.delete",
                "user.create-role",
                "user.edit-role",
                "user.delete-role",
            ]
        );
    }
}
