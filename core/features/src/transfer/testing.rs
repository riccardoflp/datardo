//! What the unit tests of the transfer area start from (`test/unit/transfer/harness.ts`): the connections and the
//! contexts of `crate::backup::testing`, which ports the same harness, the collection `shop.orders`, and answers
//! gathered one by one.

#![allow(clippy::panic, clippy::unwrap_used, reason = "what a test does not expect fails it")]
#![allow(dead_code, unused_imports, reason = "each test module takes what it needs")]

pub(crate) use crate::backup::testing::{context_on, default_state, local, next, plan_of, production, staging, state_with};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Step};
use datardo_shared::json::Json;
use datardo_shared::target::Target;

/// The collection `shop.orders` on a connection.
pub(crate) fn orders_on(on: &ConnectionView) -> Target {
    Target::Collection { connection: on.saved.id.clone(), database: "shop".to_owned(), collection: "orders".to_owned() }
}

/// The MongoDB request of a step, or a failure that shows what the step was.
pub(crate) fn mongo_of(step: Option<&Step>) -> MongoRequest {
    match step {
        Some(Step::Engine(step)) => match &step.request {
            EngineRequest::Mongodb(request) => request.clone(),
            EngineRequest::Redis(_) => panic!("Expected a MongoDB step, got {step:?}"),
        },
        other => panic!("Expected a MongoDB step, got {other:?}"),
    }
}

/// Answers with more answers.
pub(crate) fn adding(answers: &Answers, more: &[(&str, Json)]) -> Answers {
    let mut all = answers.clone();
    for (key, value) in more {
        all.insert((*key).to_owned(), value.clone());
    }
    all
}
