//! Ported from `src/features/connection/remove.ts`
//! Feature: connection.remove — removes a saved connection, with its secrets and everything Datardo keeps for it.

use super::disconnect::{disconnect_step, has_client};
use super::secrets::delete_secrets_step;
use super::text::plan_text;
use super::types::{app_step, connections_of, nothing_to_do, target_connection};
use crate::tab::close::{changes_answer, close_steps, title_of};
use crate::tab::connection_gone::closed_by_removal;
use crate::tab::text as tab_text;
use crate::table::format_scopes::rules_of_connection;
use crate::table::text::formatting as table_formatting;
use crate::undo::forget_connection::operation_count;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    Answers, Context, Danger, Decided, OperationFeature, Outcome, Plan, Step, Undo, ask, need_read, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickOne, Question};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::connection_state;
use datardo_shared::state::tabs::Tab;
use serde_json::json;

/// What belongs to the connection in the other areas. The pins are counted in the app's state (`nav.pin`). The queries
/// saved for me (`saved-query.save`) and whether Datardo remembers anything else of it (its file of `state/`) are read
/// from the data folder by `connection.remove:counts`, which gives `answers.counts`; a count of 0 leaves its step
/// (`saved-query.forget-connection`, `connection.forget-state`) out of the plan. The operations of the undo history
/// (`undo.forget-connection`) and the formatting rules (`table.format-scopes`) are counted in the app's state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RemovalCounts {
    /// The queries saved for me.
    pub saved_queries: usize,
    /// The pins.
    pub pins: usize,
    /// The operations of the undo history.
    pub undo_operations: usize,
    /// The formatting rules of the connection, of its databases and of its collections (`table.format-scopes`).
    pub formatting_rules: usize,
    /// Whether Datardo remembers anything else of it: its file of `state/`.
    pub remembers: bool,
}

/// Nothing of the connection in the other areas.
pub const NOTHING_ELSE: RemovalCounts =
    RemovalCounts { saved_queries: 0, pins: 0, undo_operations: 0, formatting_rules: 0, remembers: false };

/// What the app's state counts: the pins, the operations of the undo history and the formatting rules.
struct StateCounts {
    pins: usize,
    undo_operations: usize,
    formatting_rules: usize,
}

/// A count of the read: a number, else 0. A count is whole; one that is not is taken down to the whole number.
fn count_of(value: Option<&Json>) -> usize {
    match value.and_then(Json::as_f64) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(count) if count > 0.0 => count as usize,
        _ => 0,
    }
}

fn counts_of(value: Option<&Json>, counted: &StateCounts) -> RemovalCounts {
    let Some(fields) = value.and_then(Json::as_object) else {
        return RemovalCounts {
            pins: counted.pins,
            undo_operations: counted.undo_operations,
            formatting_rules: counted.formatting_rules,
            ..NOTHING_ELSE
        };
    };
    RemovalCounts {
        saved_queries: count_of(fields.get("savedQueries")),
        pins: counted.pins,
        undo_operations: counted.undo_operations,
        formatting_rules: counted.formatting_rules,
        remembers: fields.get("remembers") == Some(&Json::Bool(true)),
    }
}

/// The confirmation's detail: what is deleted with it, each on its line and only when there is some.
#[must_use]
pub fn removal_text(counts: &RemovalCounts, publishers: &[&ConnectionView]) -> String {
    let mut lines = vec![plan_text::DELETED_WITH_IT.to_owned(), plan_text::ITS_SECRETS.to_owned()];
    if counts.saved_queries > 0 {
        lines.push(plan_text::saved_queries(counts.saved_queries));
    }
    if counts.pins > 0 {
        lines.push(plan_text::pins(counts.pins));
    }
    if counts.undo_operations > 0 {
        lines.push(plan_text::undo_operations(counts.undo_operations));
    }
    if counts.formatting_rules > 0 {
        #[allow(clippy::cast_precision_loss)]
        lines.push(table_formatting::rules_count(counts.formatting_rules as f64));
    }
    if counts.remembers {
        lines.push(plan_text::REMEMBERS.to_owned());
    }
    lines.push(plan_text::REMOVE_CANNOT_UNDO.to_owned());
    if !publishers.is_empty() {
        let names: Vec<&str> = publishers.iter().map(|each| each.saved.name.as_str()).collect();
        lines.push(plan_text::no_longer_publish(&names.join(", ")));
    }
    lines.join("\n")
}

fn removal_steps(
    connection: &ConnectionView,
    counts: &RemovalCounts,
    publishers: &[&ConnectionView],
    connected: bool,
) -> Vec<Step> {
    let id = json!({ "connection": connection.saved.id });
    let name = connection.saved.name.as_str();
    let mut steps = Vec::new();
    if connected {
        steps.push(Step::App(disconnect_step(connection)));
    }
    steps.push(Step::App(delete_secrets_step(connection)));
    if counts.undo_operations > 0 {
        let text = plan_text::delete_undo(counts.undo_operations, name);
        steps.push(Step::App(app_step("undo.forget-connection", id.clone(), text)));
    }
    if counts.saved_queries > 0 {
        let text = plan_text::delete_saved_queries(counts.saved_queries, name);
        steps.push(Step::App(app_step("saved-query.forget-connection", id.clone(), text)));
    }
    if counts.pins > 0 {
        steps.push(Step::App(app_step("nav.forget-pins", id.clone(), plan_text::delete_pins(counts.pins, name))));
    }
    if counts.remembers {
        steps.push(Step::App(app_step("connection.forget-state", id.clone(), plan_text::delete_remembered(name))));
    }
    if counts.formatting_rules > 0 {
        #[allow(clippy::cast_precision_loss)]
        let text = table_formatting::delete_of(counts.formatting_rules as f64, name);
        steps.push(Step::App(app_step("table.forget-formatting", id.clone(), text)));
    }
    for each in publishers {
        let text = plan_text::unlink(&each.saved.name, name);
        steps.push(Step::App(app_step("connection.unlink", json!({ "connection": each.saved.id }), text)));
    }
    steps.push(Step::App(app_step("connection.delete", id, plan_text::remove_connection(name))));
    steps
}

/// The key under which the answer to the question of an unsaved tab comes back.
fn changes_key(tab: &Tab) -> String {
    format!("changes:{}", tab.id.as_str())
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The confirmation, asked as a question when the connection has tabs with unsaved changes (`tab.connection-gone`):
/// the question of `tab.close` for each of them is a field of it, so that the confirmation comes first, as the card
/// says, and **Cancel** keeps everything.
fn confirm_with_tabs(state: &AppState, connection: &ConnectionView, detail: String, unsaved: &[&Tab]) -> Outcome {
    ask(Question {
        title: plan_text::remove_question(&connection.saved.name),
        text: Some(detail),
        button: plan_text::REMOVE_BUTTON.to_owned(),
        fields: unsaved
            .iter()
            .map(|tab| {
                Field::PickOne(PickOne {
                    key: changes_key(tab),
                    label: tab_text::question::title(&title_of(state, tab)),
                    choices: vec![
                        choice("save", tab_text::question::SAVE),
                        choice("discard", tab_text::question::DONT_SAVE),
                    ],
                    default: Some("save".to_owned()),
                })
            })
            .collect(),
        element: None,
        about: None,
        key: None,
    })
}

/// Feature: connection.remove — the confirmation **Remove connection "<name>"?**, with, for each tab of the connection
/// with unsaved changes, the question of `tab.close`, then the steps: disconnect, delete the secrets and what the other
/// areas keep of it, unlink the MongoDB connections that publish through it, remove it. **Cancel** on any question
/// keeps everything. `answers.counts` holds what the other areas counted, when they did.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_connection(context) else {
        return Ok(nothing_to_do("Remove connection", plan_text::CANNOT_UNDO_REMOVE));
    };
    let id = &connection.saved.id;
    if !answers.contains_key("counts") {
        return Ok(need_read("counts", "connection.remove:counts", json!({ "connection": id })));
    }
    let state = &context.state;
    let connections = connections_of(state);
    let pins = state.nav.pins.get(id.as_str()).map_or(0, Vec::len);
    let counts = counts_of(
        answers.get("counts"),
        &StateCounts {
            pins,
            undo_operations: operation_count(state, id),
            formatting_rules: rules_of_connection(&state.table.formatting.kept, id.as_str()),
        },
    );
    let publishers: Vec<&ConnectionView> = connections
        .saved
        .iter()
        .filter(|each| each.saved.engine == EngineName::Mongodb && each.saved.publishes_to.as_ref() == Some(id))
        .collect();
    let connected = has_client(connection_state(connections, id));
    let detail = removal_text(&counts, &publishers);
    let unsaved = closed_by_removal(state, id).unsaved;
    if unsaved.iter().any(|tab| changes_answer(answers, &changes_key(tab)).is_none()) {
        return Ok(confirm_with_tabs(state, connection, detail, &unsaved));
    }
    let saves = unsaved.iter().flat_map(|each| {
        close_steps(state, each, changes_answer(answers, &changes_key(each)))
            .into_iter()
            .filter(|step| !matches!(step, Step::App(app) if app.action == "tab.close"))
    });
    let mut steps: Vec<Step> = saves.collect();
    steps.extend(removal_steps(connection, &counts, &publishers, connected));
    let danger = if unsaved.is_empty() {
        Danger::Confirm { text: detail, button: plan_text::REMOVE_BUTTON.to_owned() }
    } else {
        Danger::None
    };
    Ok(run(Plan {
        title: plan_text::remove_question(&connection.saved.name),
        steps,
        danger,
        touches: None,
        undo: Undo::Cannot { cannot: plan_text::CANNOT_UNDO_REMOVE.to_owned() },
        publishes: false,
        after: Vec::new(),
    }))
}

/// Feature: connection.remove.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.remove", plan };

#[cfg(test)]
mod connection_remove {
    use super::*;
    use crate::connection::testing::{
        answers, assert_json, assert_match, context_of, decided, from_json, mongo_connection, on, redis_connection,
        state_with, steps_of,
    };
    use datardo_shared::state::undo::UndoEntry;

    fn local() -> ConnectionView {
        mongo_connection(&json!({}))
    }

    /// An operation of the undo history on Local.
    fn operation_on(id: &str) -> UndoEntry {
        from_json(json!({
            "id": id,
            "time": 0,
            "connection": "c-local",
            "connectionName": "Local",
            "title": "Update 1 document",
            "inserted": 0,
            "updated": 1,
            "deleted": 0,
            "size": 10,
            "engine": "mongodb",
            "database": "shop",
            "collection": "orders",
        }))
    }

    fn removed(state: AppState, connection: &ConnectionView, given: Json) -> Json {
        decided(plan(&context_of("connection.remove", state, on(connection)), &answers(given)))
    }

    fn danger_text(outcome: &Json) -> String {
        outcome["plan"]["danger"]["text"].as_str().unwrap_or_default().to_owned()
    }

    fn actions_of(outcome: &Json) -> Vec<Json> {
        outcome["plan"]["steps"].as_array().into_iter().flatten().map(|step| step["action"].clone()).collect()
    }

    #[test]
    fn reads_first_what_the_data_folder_keeps_of_the_connection() {
        let outcome = removed(state_with(&[local()], &[], true), &local(), json!({}));
        assert_json(
            &outcome,
            &json!({
                "kind": "read",
                "need": { "key": "counts", "read": "connection.remove:counts", "args": { "connection": "c-local" } },
            }),
        );
    }

    #[test]
    fn confirms_then_disconnects_deletes_the_secrets_and_removes_the_connection() {
        let state = state_with(&[local()], &[("c-local", "connected")], true);
        let outcome = removed(state, &local(), json!({ "counts": {} }));
        let text = [
            "Deleted with it:",
            "its connection string and passwords",
            "This cannot be undone. The files of its queries folder, its backups, its exports and its scheduled tasks are kept.",
        ]
        .join("\n");
        assert_match(
            &outcome,
            &json!({
                "kind": "run",
                "plan": {
                    "title": "Remove connection \"Local\"?",
                    "danger": {
                        "kind": "confirm",
                        "button": "Remove",
                        "text": text,
                    },
                    "undo": { "cannot": "The secrets and Datardo’s data of the connection are deleted." },
                },
            }),
        );
        assert_eq!(
            steps_of(&outcome),
            ["disconnect Local", "delete the secrets of Local", "remove the connection Local"]
        );
    }

    #[test]
    fn lists_what_the_other_areas_keep_of_it_only_when_there_is_some() {
        let mut state = state_with(&[local()], &[], true);
        state.undo.entries = ["a", "b", "c"].map(operation_on).to_vec();
        let outcome =
            removed(state, &local(), json!({ "counts": { "savedQueries": 12, "pins": 0, "remembers": true } }));
        assert_eq!(
            danger_text(&outcome),
            [
                "Deleted with it:",
                "its connection string and passwords",
                "12 queries saved for me",
                "3 operations of the undo history",
                "what Datardo remembers of it (recent queries, the layout of the columns, the history of the console)",
                "This cannot be undone. The files of its queries folder, its backups, its exports and its scheduled tasks are kept.",
            ]
            .join("\n")
        );
        assert_eq!(
            steps_of(&outcome),
            [
                "delete the secrets of Local",
                "delete the 3 operations of Local from the undo history",
                "delete the 12 queries saved for me on Local",
                "delete what Datardo remembers of Local",
                "remove the connection Local",
            ]
        );
    }

    #[test]
    fn unlinks_the_mongodb_connections_that_publish_through_a_redis_connection_it_removes() {
        let cache = redis_connection(&json!({}));
        let staging = mongo_connection(&json!({ "id": "c-staging", "name": "Staging", "publishesTo": "c-cache" }));
        let linked = mongo_connection(&json!({ "publishesTo": "c-cache" }));
        let state = state_with(&[linked, staging, cache.clone()], &[], true);
        let outcome = removed(state, &cache, json!({ "counts": {} }));
        assert_eq!(outcome["plan"]["danger"]["kind"], "confirm");
        assert_eq!(
            danger_text(&outcome).split('\n').next_back(),
            Some("Local, Staging will no longer publish their writes for redis-oplog.")
        );
        assert_eq!(
            steps_of(&outcome),
            [
                "delete the secrets of Cache local",
                "unlink Local from Cache local",
                "unlink Staging from Cache local",
                "remove the connection Cache local",
            ]
        );
    }

    #[test]
    fn keeps_the_linked_redis_connection_of_a_mongodb_connection_it_removes() {
        let cache = redis_connection(&json!({}));
        let linked = mongo_connection(&json!({ "publishesTo": "c-cache" }));
        let outcome = removed(state_with(&[linked.clone(), cache], &[], true), &linked, json!({ "counts": {} }));
        assert_eq!(steps_of(&outcome), ["delete the secrets of Local", "remove the connection Local"]);
    }

    #[test]
    fn counts_the_pins_of_the_connection_and_forgets_them() {
        let mut state = state_with(&[local()], &[], true);
        state.nav.pins =
            from_json(json!({ "c-local": [{ "kind": "collection", "database": "shop", "collection": "orders" }] }));
        let outcome = removed(state, &local(), json!({ "counts": {} }));
        assert!(danger_text(&outcome).contains("1 pins"));
        assert!(actions_of(&outcome).contains(&json!("nav.forget-pins")));
    }

    #[test]
    fn asks_about_each_tab_with_unsaved_changes_in_the_confirmation_then_saves_those_it_was_told_to() {
        let mut state = state_with(&[local()], &[], true);
        let tab: Tab = from_json(json!({
            "id": "t7",
            "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
            "lastActive": 0,
            "loaded": true,
            "unsaved": true,
        }));
        state.tabs.active = Some(tab.id.clone());
        state.tabs.tabs = vec![tab];
        let asked = removed(state.clone(), &local(), json!({ "counts": {} }));
        assert_match(
            &asked,
            &json!({
                "kind": "ask",
                "question": {
                    "title": "Remove connection \"Local\"?",
                    "button": "Remove",
                    "fields": [{ "kind": "pick-one", "key": "changes:t7", "default": "save" }],
                },
            }),
        );
        let outcome = removed(state, &local(), json!({ "counts": {}, "changes:t7": "save" }));
        assert_json(&outcome["plan"]["danger"], &json!({ "kind": "none" }));
        assert_eq!(actions_of(&outcome), [json!("tab.save"), json!("secrets.delete"), json!("connection.delete")]);
    }
}
