//! Ported from `src/features/user/show.ts`
//! Feature: user.show
//!
//! The Users and roles page of a MongoDB connection, in a tab of its own, one per connection: the section bar
//! (**Users**, **Roles**), the toolbar (**Database**, the filter, **Refresh**), who the connection is signed in as, and
//! the table of each section with its count, its empty state and its error. The filter narrows both tables as it is
//! typed, without reading again. The window draws the page (`src/features/user/show.ts`); `page/reads.rs` says what is
//! read and when; `plan` is what the tree's database menu and Go to start: the tab of the page, with the database asked
//! for as its section (a tab of the page is one per connection, and its section is what each request gives an open
//! tab). Ported from Mongoster's `UsersPanel`, `load`, `renderUsers` and `renderRoles`.

use super::text;
use super::types::{start_args, text_of};
use crate::nav::types::app_plan;
use crate::palette::sources::connection_page_shows;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;

/// The page's name in a tab and in its path.
pub const USERS_PAGE: &str = "users";

/// Feature: user.show — the tab of the page of the connection, on the database asked for (`args.database`).
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let id = text_of(&args, "connection")
        .map(ConnectionId::from)
        .or_else(|| context.target.connection().or(context.state.nav.current.as_ref()).cloned());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, &id));
    let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Mongodb) else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    let database = match (text_of(&args, "database"), &context.target) {
        (Some(database), _) => database.to_owned(),
        (None, Target::Database { database, .. }) => database.clone(),
        (None, _) => String::new(),
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: connection_page_shows(&connection.saved.id, USERS_PAGE),
            background: false,
            section: Some(database),
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "user.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user::testing::{context_on, local_id, plan_of};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;

    mod user_show {
        use super::*;

        #[test]
        fn opens_the_page_on_the_database_it_is_started_from() {
            let args = json!({ "connection": local_id(), "database": "shop" });
            let from_shop = plan_of(plan(&context_on("user.show"), &first_answers(args)));
            assert!(to_json(&from_shop).to_string().contains("\"section\":\"shop\""));
        }

        #[test]
        fn opens_nothing_on_a_connection_that_is_not_mongodb() {
            let shown = plan_of(plan(&context_on("user.show"), &first_answers(json!({ "connection": "c-missing" }))));
            assert!(shown.steps.is_empty());
        }

        /// Datardo's own check: the plan crosses as the JSON the TypeScript writes (`tests/fixtures/user/show.json`).
        #[test]
        fn writes_the_plan_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/user/show.json")).unwrap();
            let args = json!({ "connection": local_id(), "database": "shop" });
            assert_eq!(to_json(&plan(&context_on("user.show"), &first_answers(args)).unwrap()), expected["plan"]);
        }
    }
}
