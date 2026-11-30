//! Feature: manage.rename-database
//!
//! Gives a database another name. MongoDB has no such command: its collections and views are moved to the new
//! database on the server, as `transfer.move` moves them on the same connection, without copying their documents, and
//! the old one is dropped once empty. Ported from Mongoster 0.12.0's `src/paste.ts › TreeClipboard.renameDatabase`.

#![allow(
    clippy::result_large_err,
    reason = "a question or a refusal comes back once, as the outcome the TypeScript returned"
)]

use crate::manage::name_rules::{NameKind, name_error, name_rules};
use crate::manage::types::{pick_database, place_of};
use crate::task::types::nothing_to_do;
use crate::transfer::r#move::{move_steps, touched};
use crate::transfer::paste::prepare::{HIDDEN_DATABASES, Refusals, prepare};
use crate::transfer::paste::text as paste_text;
use crate::transfer::paste::text::move_text;
use crate::transfer::paste::{confirmation_lines, pasting};
use crate::transfer::text::destination_text;
use crate::transfer::types::answer_text;
use crate::tree::list_databases::list_databases_args;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Undo, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;

/// The texts of the card.
pub mod text {
    /// The command.
    pub const COMMAND: &str = "Rename database…";
    /// The title of the pick of Go to, with no tab of a database.
    pub const PICK_TITLE: &str = "Rename database";
    /// The label of the name.
    pub const NEW_NAME: &str = "New name";
    /// The same name typed.
    pub const ANOTHER_NAME: &str = "Enter another name";
    /// Another database's name typed.
    pub const EXISTS: &str = "This database already exists";
    /// The button.
    pub const BUTTON: &str = "Rename";
    /// What cannot be undone.
    pub const CANNOT_UNDO: &str = "Rename it back.";

    /// The question.
    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Rename the database {database}")
    }

    /// The question of the confirmation.
    #[must_use]
    pub fn confirm(database: &str, connection: &str, name: &str) -> String {
        format!("Rename the database {database} of {connection} to {name}?")
    }

    /// What MongoDB cannot do.
    #[must_use]
    pub fn moved(database: &str, name: &str) -> String {
        format!(
            "MongoDB can't rename a database: its collections are moved to the new database {name}, then {database} is dropped."
        )
    }

    /// `/server-database`.
    #[must_use]
    pub fn server_database(database: &str) -> String {
        format!("The database {database} is the server's own: it can't be renamed.")
    }

    /// `/read-only`.
    #[must_use]
    pub fn read_only(connection: &str, database: &str) -> String {
        format!("The connection {connection} is read-only: the database {database} can't be renamed.")
    }

    /// `/empty`.
    #[must_use]
    pub fn empty(database: &str) -> String {
        format!("The database {database} has no collections: there is nothing to rename.")
    }
}

fn refusals() -> Refusals {
    Refusals {
        verb: paste_text::MOVE_BUTTON,
        empty: || refuse("manage.rename-database/empty", ""),
        source_removed: || refuse("manage.rename-database/empty", ""),
        no_destination: || refuse("manage.rename-database/empty", ""),
        read_only: |name| refuse("manage.rename-database/read-only", name.to_owned()),
        not_connected: |message| refuse("manage.rename-database/not-connected", message),
        empty_database: |database| refuse("manage.rename-database/empty", text::empty(database)),
        nothing_left: |place| refuse("manage.rename-database/empty", place.to_owned()),
    }
}

/// The new name, once typed: valid, another than the current one, and no other database's.
fn new_name(
    context: &Context,
    answers: &Answers,
    on: &datardo_shared::ids::ConnectionId,
    database: &str,
) -> Result<String, Outcome> {
    let Some(listed) = answers.get("destination-databases").and_then(Json::as_array) else {
        let args = list_databases_args(&context.state, on);
        return Err(need_read("destination-databases", "tree.list-databases", args));
    };
    let others: Vec<String> = listed
        .iter()
        .filter_map(|each| each.get("name").and_then(Json::as_str))
        .filter(|name| *name != database)
        .map(str::to_owned)
        .collect();
    let typed = answer_text(answers.get("name"));
    if !typed.is_empty()
        && typed != database
        && !others.contains(&typed)
        && name_error(NameKind::Database, &typed).is_none()
    {
        return Ok(typed);
    }
    let mut rules = name_rules(NameKind::Database);
    rules.push(TextRule::NotOneOf { values: vec![database.to_owned()], message: text::ANOTHER_NAME.to_owned() });
    rules.push(TextRule::NotOneOf { values: others, message: text::EXISTS.to_owned() });
    let field = TextField {
        key: "name".to_owned(),
        label: text::NEW_NAME.to_owned(),
        default: Some(database.to_owned()),
        placeholder: None,
        secret: None,
        selection: None,
        rules: Some(rules),
    };
    Err(ask(Question {
        title: text::title(database),
        text: None,
        button: text::BUTTON.to_owned(),
        fields: vec![Field::Text(field)],
        element: None,
        about: None,
        key: None,
    }))
}

/// What is refused before anything is asked.
fn refused_first(context: &Context, database: &str) -> Option<Outcome> {
    let Target::Database { connection, .. } = &context.target else { return None };
    let on = saved_connection(&context.state.connections, connection)?;
    if HIDDEN_DATABASES.contains(&database) {
        return Some(refuse("manage.rename-database/server-database", text::server_database(database)));
    }
    if on.saved.read_only {
        return Some(refuse("manage.rename-database/read-only", text::read_only(&on.saved.name, database)));
    }
    let live = context.state.connections.live.get(on.saved.id.as_str());
    if live.map(|live| live.state) != Some(ConnectionStateName::Connected) {
        let reason = live.and_then(|live| live.reason.as_deref()).unwrap_or(destination_text::NOT_CONNECTED_ERROR);
        let message = destination_text::not_connected(&on.saved.name, reason);
        return Some(refuse("manage.rename-database/not-connected", message));
    }
    None
}

/// From Go to, the database of the active tab, or the one picked; none while it is asked, or with no connection.
fn on_database(context: &Context, answers: &Answers) -> Result<Context, Outcome> {
    if matches!(context.target, Target::Database { .. }) {
        return Ok(context.clone());
    }
    let Some(place) = place_of(context, answers) else {
        return Err(nothing_to_do(text::COMMAND.to_owned(), ""));
    };
    if place.connection.saved.read_only {
        let name = place.database.as_deref().unwrap_or_default();
        return Err(refuse("manage.rename-database/read-only", text::read_only(&place.connection.saved.name, name)));
    }
    if let Some(picking) = pick_database(&place, answers, text::PICK_TITLE) {
        return Err(picking);
    }
    let target = Target::Database {
        connection: place.connection.saved.id.clone(),
        database: place.database.clone().unwrap_or_default(),
    };
    Ok(Context { target, ..context.clone() })
}

/// Feature: manage.rename-database — on a database: its new name, then its collections and views moved. From Go to,
/// on the database of the active tab, or on one picked first.
///
/// # Errors
/// When a setting is not declared, which the schema rules out.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let context = match on_database(context, answers) {
        Ok(context) => context,
        Err(outcome) => return Ok(outcome),
    };
    let context = &context;
    let Target::Database { connection, database } = &context.target else {
        return Ok(nothing_to_do(text::COMMAND.to_owned(), ""));
    };
    if let Some(refused) = refused_first(context, database) {
        return Ok(refused);
    }
    let name = match new_name(context, answers, connection, database) {
        Ok(name) => name,
        Err(outcome) => return Ok(outcome),
    };
    let mut given = answers.clone();
    let dragged = json!({ "connection": connection, "kind": "databases", "databases": [database], "cut": true });
    given.insert("args".to_owned(), json!({ "dragged": dragged }));
    let prepared = match prepare(context, &given, &refusals()) {
        Ok(prepared) => prepared,
        Err(outcome) => return Ok(outcome),
    };
    let pasting = pasting(&prepared, true);
    let question = text::confirm(database, &prepared.source.saved.name, &name);
    let mut lines = vec![question.clone()];
    lines.extend(confirmation_lines(&prepared, &pasting));
    lines.push(text::moved(database, &name));
    lines.push(move_text::TABS_CLOSED.to_owned());
    Ok(run(Plan {
        title: question.replace('?', ""),
        steps: move_steps(context, &prepared, &pasting),
        danger: Danger::Confirm { text: lines.join("\n"), button: text::BUTTON.to_owned() },
        touches: Some(touched(&pasting)),
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: true,
        after: vec![After::Refresh { connection: Some(connection.clone()) }],
    }))
}

/// `manage.rename-database`.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.rename-database", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, reason = "what a test does not expect fails it")]
mod manage_rename_database {
    use super::*;
    use crate::transfer::paste::summary::paste_summary;
    use crate::transfer::paste::tests::{details, listed, on_database};
    use crate::transfer::testing::{adding, context_on, default_state, mongo_of, plan_of};
    use datardo_shared::feature::Step;
    use datardo_shared::feed::{FedEnd, FedIndexes, FedTotals};
    use datardo_shared::json::to_json;

    fn renaming(database: &str, connection: &str, more: &[(&str, Json)]) -> Outcome {
        let context = context_on(on_database(connection, database), "manage.rename-database", default_state());
        plan(&context, &adding(&Answers::new(), more)).unwrap()
    }

    fn answers() -> Vec<(&'static str, Json)> {
        vec![
            ("destination-databases", json!([{ "name": "shop" }, { "name": "crm" }])),
            ("name", json!("store")),
            ("listed", listed(&[("orders", "collection"), ("paid", "view"), ("people", "collection")], &[])),
            ("details", details(&[("orders", 2500.0), ("people", 3.0)])),
        ]
    }

    #[test]
    fn go_to_with_no_tab_of_a_database_asks_for_the_database_then_renames_the_one_picked() {
        let context = context_on(Target::App, "manage.rename-database", default_state());
        let started = adding(&Answers::new(), &[("args", json!({ "connection": "c-local" }))]);
        let reading = to_json(&plan(&context, &started).unwrap());
        assert_eq!(reading["kind"], "read");
        let databases = json!([{ "name": "shop" }, { "name": "crm" }]);
        let asked = to_json(&plan(&context, &adding(&started, &[("databases", databases.clone())])).unwrap());
        assert_eq!(asked["question"]["title"], text::PICK_TITLE);
        let picked = adding(&started, &[("databases", databases), ("database", json!("shop"))]);
        let more: Vec<(&str, Json)> = answers();
        let renamed = plan_of(Ok(plan(&context, &adding(&picked, &more)).unwrap()));
        assert!(renamed.title.starts_with("Rename the database shop of Local to store"));
    }

    #[test]
    fn shop_renamed_to_store_moves_every_collection_and_view_then_drops_shop() {
        let renamed = plan_of(Ok(renaming("shop", "c-local", &answers())));
        let text = to_json(&renamed.danger)["text"].as_str().unwrap().to_owned();
        assert!(text.starts_with("Rename the database shop of Local to store?\norders, people, paid\n"));
        let actions: Vec<&str> = renamed
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::App(step) => Some(step.action.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(actions, ["transfer.drop-emptied-database", "transfer.move-database-kept"]);
        let context = context_on(on_database("c-local", "shop"), "manage.rename-database", default_state());
        let totals = FedTotals {
            milliseconds: 400.0,
            steps: vec![],
            indexes: FedIndexes::default(),
            ended: FedEnd::Done,
            error: None,
            recorded: 0,
            not_recorded: None,
            failed_groups: vec![],
        };
        let said = to_json(&paste_summary(&context, &renamed, &totals, paste_text::RENAMED));
        assert_eq!(
            said[0]["text"],
            "Renamed the database shop to store: moved 2 collections (2,503 documents) and 1 view in 0.4 s."
        );
    }

    #[test]
    fn the_documents_are_not_copied_one_rename_collection_for_each_collection() {
        let renamed = plan_of(Ok(renaming("shop", "c-local", &answers())));
        let texts: Vec<String> = renamed
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Engine(step) if mongo_of(Some(&Step::Engine(step.clone()))).method == "runCommand" => {
                    Some(step.text.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            [
                r#"db.adminCommand({ renameCollection: "shop.orders", to: "store.orders", dropTarget: false })"#,
                r#"db.adminCommand({ renameCollection: "shop.people", to: "store.people", dropTarget: false })"#,
            ]
        );
        assert!(renamed.steps.iter().all(|step| !matches!(step, Step::Engine(engine) if engine.fed.is_some())));
    }

    #[test]
    fn refuses_crm_which_exists_and_shop_itself_in_the_question() {
        let asked = to_json(&renaming(
            "shop",
            "c-local",
            &[("destination-databases", json!([{ "name": "shop" }, { "name": "crm" }]))],
        ));
        assert_eq!(asked["question"]["title"], "Rename the database shop");
        let rules = asked["question"]["fields"][0]["rules"].as_array().unwrap().clone();
        assert!(
            rules.contains(&json!({ "kind": "not-one-of", "values": ["shop"], "message": "Enter another name" })),
            "{rules:?}"
        );
        assert!(
            rules.contains(
                &json!({ "kind": "not-one-of", "values": ["crm"], "message": "This database already exists" })
            )
        );
    }

    #[test]
    fn moves_what_datardo_keeps_for_shop_to_store_closing_its_tabs() {
        let renamed = plan_of(Ok(renaming("shop", "c-local", &answers())));
        let kept = renamed.steps.iter().find_map(|step| match step {
            Step::App(step) if step.action == "transfer.move-database-kept" => Some(step.clone()),
            _ => None,
        });
        let kept = kept.unwrap();
        assert_eq!(kept.text, "move what Datardo keeps for shop to store");
        assert_eq!(kept.args["to"], json!({ "connection": "c-local", "database": "store" }));
    }

    #[test]
    fn admin_is_the_server_s_own() {
        let refused = to_json(&renaming("admin", "c-local", &[]));
        assert_eq!(refused["code"], "manage.rename-database/server-database");
        assert_eq!(refused["message"], "The database admin is the server's own: it can't be renamed.");
    }

    #[test]
    fn a_read_only_connection_is_refused_before_asking() {
        let refused = to_json(&renaming("shop", "c-prod", &[]));
        assert_eq!(refused["message"], "The connection Production is read-only: the database shop can't be renamed.");
    }
}
