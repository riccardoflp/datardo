//! Ported from `src/features/playground/open.ts`
//! Feature: playground.open. Opens a new, unsaved playground on a connection and a database, with an example script or
//! with a script another feature wrote (the structure comparison opens its script so). Nothing of it is run. Ported
//! from Mongoster's `src/playground/playground.ts` (`Playgrounds.create`).

use super::plans::common::{app_plan, app_step, mongo_connection, mongo_connections};
use super::runtime::is_database_method;
use super::target::{TargetChoice, TargetFeature, chosen_target, refuse_no_connection};
use super::text;
use super::types::{start_args, text_argument};
use crate::tab::title::new_playground_title;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome};
use datardo_shared::js::json_quoted;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, connection_of_shows};
use datardo_shared::target::Target;
use serde_json::json;

/// The default database of a playground started on a connection: `test`, as mongosh's.
pub const CONNECTION_DATABASE: &str = "test";

/// What a playground is started on: a connection, a database of it, or a collection of that.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OpenedOn {
    /// A connection.
    Connection,
    /// A database.
    Database {
        /// The database.
        database: String,
    },
    /// A collection.
    Collection {
        /// Its database.
        database: String,
        /// The collection.
        collection: String,
    },
}

/// Whether a name is an identifier of JavaScript in ASCII: `^[A-Za-z_$][\w$]*$`.
fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|each| each.is_ascii_alphanumeric() || each == '_' || each == '$')
}

/// `db.orders`, or `db.getCollection("order-items")` for a name that is not an identifier or is a method of `db`.
#[must_use]
pub fn collection_reference(collection: &str) -> String {
    if is_identifier(collection) && !is_database_method(collection, false) {
        format!("db.{collection}")
    } else {
        format!("db.getCollection({})", json_quoted(collection))
    }
}

/// The example script of a new playground, as the card writes it.
#[must_use]
pub fn example_script(on: &OpenedOn) -> String {
    let mut lines = vec![text::open::FIRST_COMMENT.to_owned(), text::open::SECOND_COMMENT.to_owned(), String::new()];
    match on {
        OpenedOn::Connection => lines.push("db.getMongo().getDBNames();".to_owned()),
        OpenedOn::Database { database } => {
            lines.extend([
                format!("use({});", json_quoted(database)),
                String::new(),
                "db.getCollectionNames();".to_owned(),
            ]);
        }
        OpenedOn::Collection { database, collection } => lines.extend([
            format!("use({});", json_quoted(database)),
            String::new(),
            format!("{}.find({{}}).limit(20);", collection_reference(collection)),
        ]),
    }
    lines.join("\n")
}

fn opened_on(target: &Target) -> OpenedOn {
    match target {
        Target::Database { database, .. } => OpenedOn::Database { database: database.clone() },
        Target::Collection { database, collection, .. } => {
            OpenedOn::Collection { database: database.clone(), collection: collection.clone() }
        }
        Target::App
        | Target::Tab { .. }
        | Target::Connection { .. }
        | Target::RedisDatabase { .. }
        | Target::Key { .. } => OpenedOn::Connection,
    }
}

fn database_of(on: &OpenedOn) -> String {
    match on {
        OpenedOn::Connection => CONNECTION_DATABASE.to_owned(),
        OpenedOn::Database { database } | OpenedOn::Collection { database, .. } => database.clone(),
    }
}

/// The connection a playground is started on: the target's, else the current one, when it is a MongoDB one.
fn started_connection(context: &Context) -> Option<&ConnectionView> {
    let from_target = context.target.connection().or(context.state.nav.current.as_ref());
    mongo_connection(&context.state, from_target.map(|connection| connection.as_str()))
}

/// The title of a new playground: **Playground** and the lowest number free in the group of its connection.
#[must_use]
pub fn new_title(state: &AppState, connection: &str) -> String {
    let siblings: Vec<TabShows> = state
        .tabs
        .tabs
        .iter()
        .filter(|tab| connection_of_shows(&tab.shows).is_some_and(|of| of == connection))
        .map(|tab| tab.shows.clone())
        .collect();
    new_playground_title(&siblings)
}

/// Feature: playground.open — `open the playground Playground <n>`, an app step that opens the tab with the example
/// (the caret at the end of its last line) or with the script `args.script` (the caret at its first line). From Go to
/// with no MongoDB connection current, the connection and the database are asked as `playground.target` asks them.
///
/// # Errors
/// When the answer of the read of the databases is not what the read gives.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if mongo_connections(&context.state).is_empty() {
        return Ok(refuse_no_connection(TargetFeature::Open));
    }
    let started = started_connection(context);
    let on = opened_on(if started.is_none() { &Target::App } else { &context.target });
    let (connection, database) = match started {
        Some(connection) => (connection, database_of(&on)),
        None => match chosen_target(&context.state, answers, None, TargetFeature::Open)? {
            TargetChoice::Outcome(outcome) => return Ok(outcome),
            TargetChoice::Chosen { connection, database } => (connection, database),
        },
    };
    let args = start_args(answers);
    let script = text_argument(&args, "script");
    let title = new_title(&context.state, connection.saved.id.as_str());
    let step = app_step(
        text::open::step(&title),
        "playground.open",
        json!({
            "connection": connection.saved.id,
            "database": text_argument(&args, "database").map_or(database, str::to_owned),
            "title": title,
            "text": script.map_or_else(|| example_script(&on), str::to_owned),
            "caret": if script.is_none() { "end" } else { "start" },
        }),
    );
    Ok(app_plan(text::open::TITLE, vec![step], text::open::CANNOT_UNDO, Vec::new()))
}

/// The feature, as the runner starts it.
pub const OPEN: OperationFeature = OperationFeature { id: "playground.open", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod playground_open {
        use super::super::*;
        use crate::playground::testing::{
            Setup, args_of, cache, context_of, local, plan_of, playground_tab_of, production, question_of, state_of,
        };
        use datardo_shared::feature::{Danger, Undo, first_answers, refuse};
        use datardo_shared::json::Json;

        const EXAMPLE: &str = "// Datardo playground: Ctrl+Enter runs the script (or the selected lines) on the connection shown above.\n// mongosh syntax; the value of the last expression is shown below, print() and printjson() write to the output.\n\nuse(\"shop\");\n\ndb.orders.find({}).limit(20);";

        fn on(state: AppState, target: Target) -> Context {
            Context { target, ..context_of("playground.open", state) }
        }

        fn planned(context: &Context, answers: &Answers) -> datardo_shared::feature::Plan {
            plan_of(plan(context, answers).unwrap())
        }

        #[test]
        fn opens_playground_1_on_a_collection_with_the_example() {
            let target = Target::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            let found = planned(&on(state_of(Setup::default()), target), &Answers::new());
            assert_eq!(found.steps[0].text(), "open the playground Playground 1");
            assert_eq!(
                args_of(&found, "playground.open"),
                json!({
                    "connection": local().saved.id,
                    "database": "shop",
                    "title": "Playground 1",
                    "text": EXAMPLE,
                    "caret": "end"
                })
            );
            assert_eq!(found.danger, Danger::None);
            assert_eq!(
                found.undo,
                Undo::Cannot { cannot: "Cannot be undone, and needs none: the tab is closed.".to_owned() }
            );
        }

        #[test]
        fn numbers_the_next_playground_with_the_lowest_number_free() {
            let target = Target::Connection { connection: local().saved.id };
            let title = |tab: &str, title: &str| {
                let state = state_of(Setup { tabs: vec![playground_tab_of(tab, title, &local())], ..Setup::default() });
                args_of(&planned(&on(state, target.clone()), &Answers::new()), "playground.open")["title"].clone()
            };
            assert_eq!(title("t1", "Playground 1"), "Playground 2");
            assert_eq!(title("t2", "Playground 2"), "Playground 1");
        }

        #[test]
        fn ends_with_db_get_collection_names_on_a_database_and_db_get_mongo_get_db_names_on_test_for_a_connection() {
            let on_database = example_script(&OpenedOn::Database { database: "shop".to_owned() });
            assert_eq!(on_database.split('\n').next_back(), Some("db.getCollectionNames();"));
            let target = Target::Connection { connection: local().saved.id };
            let found = args_of(&planned(&on(state_of(Setup::default()), target), &Answers::new()), "playground.open");
            assert_eq!(found["database"], "test");
            let text = found["text"].as_str().unwrap();
            assert!(!text.contains("use("));
            assert_eq!(text.split('\n').next_back(), Some("db.getMongo().getDBNames();"));
        }

        #[test]
        fn writes_db_get_collection_for_a_name_that_is_not_an_identifier_or_is_a_method_of_db() {
            assert_eq!(collection_reference("orders"), "db.orders");
            for name in ["order-items", "getCollection", "getName", "aggregate", "stats", "version"] {
                assert_eq!(collection_reference(name), format!("db.getCollection(\"{name}\")"));
            }
        }

        #[test]
        fn holds_the_script_another_feature_gives_with_the_caret_at_its_first_line() {
            let target = Target::Database { connection: local().saved.id, database: "shop".to_owned() };
            let found =
                planned(&on(state_of(Setup::default()), target), &first_answers(json!({ "script": "db.a.find()" })));
            let args = args_of(&found, "playground.open");
            assert_eq!(args["text"], "db.a.find()");
            assert_eq!(args["caret"], "start");
        }

        #[test]
        fn opens_on_a_read_only_connection() {
            let target = Target::Database { connection: production().saved.id, database: "shop".to_owned() };
            let found = planned(&on(state_of(Setup::default()), target), &Answers::new());
            assert_eq!(args_of(&found, "playground.open")["connection"], Json::from(production().saved.id.as_str()));
        }

        #[test]
        fn opens_on_the_current_mongodb_connection_from_go_to_and_asks_for_one_when_there_is_none() {
            let mut state = state_of(Setup::default());
            state.nav.current = Some(local().saved.id);
            let current = args_of(&planned(&context_of("playground.open", state), &Answers::new()), "playground.open");
            assert_eq!(current["connection"], Json::from(local().saved.id.as_str()));
            assert_eq!(current["database"], "test");
            let mut state = state_of(Setup { saved: vec![local(), cache()], ..Setup::default() });
            state.nav.current = Some(cache().saved.id);
            let question = question_of(plan(&context_of("playground.open", state), &Answers::new()).unwrap());
            assert_eq!(question.title, "Playground connection");
        }

        #[test]
        fn refuses_with_only_redis_connections_saved() {
            let state = state_of(Setup { saved: vec![cache()], connected: Vec::new(), ..Setup::default() });
            assert_eq!(
                plan(&context_of("playground.open", state), &Answers::new()).unwrap(),
                refuse("playground.open/no-connection", "Add a MongoDB connection first.")
            );
        }
    }
}
