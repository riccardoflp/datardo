//! Ported from `src/features/structure/show.ts`
//! Feature: structure.show
//!
//! The structure comparison page of two databases: the left database (the model) and the right one with its two
//! lists, the counts of what differs, the notes on what was not compared, the toolbar, and the differences grouped by
//! collection; the inspector island shows the selected difference. The window draws the page
//! (`src/features/structure/show.ts`); [`plan`] is what the tree's **Compare structure with…** and Go to start: the
//! page tab on the database.

use super::model::memory::keep_plan;
use super::text::show;
use crate::nav::types::{app_plan, start_args};
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::JsonObject;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;

/// The page's name in its tab.
pub const STRUCTURE_PAGE: &str = "structure";

/// The tab's title: `Structure: shop`, or `Structure: shop ↔ shop2` when the right database has another name.
#[must_use]
pub fn structure_title(left: &str, right: Option<&str>) -> String {
    show::title(left, right)
}

/// The database the page is opened on: the target's, the tree node's (`{ connection, database }`), or the active tab's.
fn database_of(context: &Context, args: &JsonObject) -> Option<(ConnectionId, String)> {
    if let Target::Database { connection, database } | Target::Collection { connection, database, .. } = &context.target
    {
        return Some((connection.clone(), database.clone()));
    }
    let given = (
        args.get("connection").and_then(|value| value.as_str()),
        args.get("database").and_then(|value| value.as_str()),
    );
    if let (Some(connection), Some(database)) = given
        && !database.is_empty()
    {
        return Some((ConnectionId::from(connection), database.to_owned()));
    }
    match &active_tab_of(&context.state.tabs)?.shows {
        TabShows::Collection { connection, database, .. } => Some((connection.clone(), database.clone())),
        TabShows::Page { connection, database: Some(database), .. } => Some((connection.clone(), database.clone())),
        _ => None,
    }
}

/// Feature: structure.show — **Compare structure with…**: the page tab of the database, on the left. The page starts
/// it with `{ keep }` to keep its sides and choices with its tab (`model/memory.rs`).
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    if let Some(keep) = args.get("keep") {
        return Ok(keep_plan(context, keep));
    }
    let place = database_of(context, &args);
    let saved = place
        .as_ref()
        .and_then(|(connection, _)| context.state.connections.saved.iter().find(|each| &each.saved.id == connection));
    let Some((connection, database)) =
        place.filter(|_| saved.is_some_and(|saved| saved.saved.engine == EngineName::Mongodb))
    else {
        return Ok(run(app_plan(show::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection,
                title: structure_title(&database, None),
                page: STRUCTURE_PAGE.to_owned(),
                database: Some(database),
                of: None,
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "structure.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{context_with, difference_of, plan_of as planned};
    use crate::structure::types::{DifferenceKind, StructureDifference};
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;
    use std::sync::OnceLock;

    fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../tests/fixtures/structure/show.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// The outcome of a call of the fixture, checked against what the TypeScript returned.
    fn call(name: &str) -> Outcome {
        let recorded = &fixture()["calls"][name];
        let mut context = context_with("structure.show", None);
        context.target = serde_json::from_value(recorded["target"].clone()).unwrap();
        let answers = recorded["answers"].as_object().cloned().unwrap_or_default();
        let outcome = plan(&context, &answers).unwrap();
        assert_eq!(to_json(&outcome), recorded["outcome"], "{name}");
        outcome
    }

    fn differences(name: &str) -> Vec<StructureDifference> {
        serde_json::from_value(fixture()["swap"][name].clone()).unwrap()
    }

    mod structure_show {
        use super::*;

        #[test]
        fn opens_a_tab_titled_structure_shop_on_shop_of_dev() {
            let outcome = call("database");
            let steps = to_json(&planned(&outcome).steps);
            assert_eq!(steps[0]["action"], "tab.open");
            assert_eq!(
                steps[0]["args"]["shows"],
                json!({ "kind": "page", "connection": "c-dev", "page": "structure", "title": "Structure: shop", "database": "shop" })
            );
            assert_eq!(structure_title("shop", Some("shop_staging")), "Structure: shop ↔ shop_staging");
        }

        #[test]
        fn makes_production_the_model_after_what_was_only_left_is_only_right() {
            let before = differences("before");
            let after = differences("after");
            assert_eq!(difference_of(&before, "recent", "view", None).kind, DifferenceKind::OnlyLeft);
            assert_eq!(difference_of(&after, "recent", "view", None).kind, DifferenceKind::OnlyRight);
            assert_eq!(difference_of(&after, "legacy", "collection", None).kind, DifferenceKind::OnlyLeft);
        }

        #[test]
        fn opens_nothing_on_a_connection_that_is_not_mongodb_or_with_no_database() {
            assert!(planned(&call("app")).steps.is_empty());
        }

        #[test]
        fn opens_on_the_database_of_the_node_of_the_tree_it_was_chosen_on() {
            let steps = serde_json::to_string(&planned(&call("node")).steps).unwrap();
            assert!(steps.contains("\"page\":\"structure\""));
            assert!(steps.contains("Structure: shop"));
        }
    }
}
