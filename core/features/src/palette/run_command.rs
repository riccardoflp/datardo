//! Ported from `src/features/palette/run-command.ts`
//! Feature: palette.run-command
//!
//! Starts the feature of a command on what the user is looking at: the current connection, the active tab and what is
//! selected in it. A command started with a key and one started from Go to do exactly the same. A command is listed,
//! and its key works, when its feature is for every engine or for the engine of the current connection, and when its
//! own card offers it now.

use super::commands::{CommandEngine, CommandEntry, active_pin, commands, engine_of};
use super::text;
use crate::command::Command;
use crate::key::types::{bytes_of_hex, name_of_text};
use crate::nav::back::{HistoryDirection, can_go};
use crate::nav::pin::pin_of_tab;
use crate::nav::types::{app_plan, app_step, nav_input, start_args};
use crate::undo::per_connection::{KeepVariant, is_variant_offered};
use datardo_shared::bridge::Intent;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, Platform, run};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::nav::InspectorView;
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde_json::json;

/// The commands whose key keeps acting while it is held down; every other ignores the keyboard's repeats.
pub const REPEATED_COMMANDS: [&str; 6] = [
    "tab.activate:next",
    "tab.activate:previous",
    "nav.back:back",
    "nav.back:forward",
    "window.zoom:in",
    "window.zoom:out",
];

/// Whether a command keeps acting while its key is held down.
#[must_use]
pub fn is_repeated(id: &str) -> bool {
    REPEATED_COMMANDS.contains(&id)
}

/// The current connection, when there is one.
fn current_connection_of(state: &AppState) -> Option<&ConnectionView> {
    state.nav.current.as_ref().and_then(|current| saved_connection(&state.connections, current))
}

/// The engine of the current connection, when there is one.
fn current_engine(state: &AppState) -> Option<EngineName> {
    current_connection_of(state).map(|connection| connection.saved.engine)
}

/// **Stop keeping undo history** and **Keep undo history** for the current connection: the one that changes it, and
/// both on a read-only connection, whose refusal says why nothing is recorded through it.
fn is_keep_undo_offered(state: &AppState, variant: KeepVariant) -> bool {
    current_connection_of(state)
        .is_some_and(|connection| connection.saved.read_only || is_variant_offered(connection, variant))
}

/// The commands of a collection tab: the query bar's; the pipeline editor's, which shows the editor first when Find is
/// shown; the document commands, which act on the selected row or on the collection; and the queries of the query bar.
/// With no collection tab active, there is nothing for them to act on.
const COLLECTION_TAB_COMMANDS: [&str; 27] = [
    "query.bar",
    "query.run",
    "query.reset",
    "query.mode:find",
    "query.builder",
    "query.mode:aggregate",
    "aggregate.add-stage",
    "aggregate.move-stage:left",
    "aggregate.move-stage:right",
    "aggregate.clear",
    "aggregate.edit-as-text:text",
    "aggregate.edit-as-text:stages",
    "aggregate.copy",
    "aggregate.run",
    "aggregate.save-as-view",
    "document.inspect",
    "document.open",
    "document.inline-edit",
    "document.insert",
    "document.duplicate",
    "document.delete",
    "document.update-many",
    "document.delete-many",
    "saved-query.show",
    "saved-query.save",
    "saved-query.save:folder",
    "saved-query.clear-recent",
];

/// What the active tab shows, when a tab is active.
fn active_shows(state: &AppState) -> Option<&TabShows> {
    active_tab_of(&state.tabs).map(|tab| &tab.shows)
}

/// Whether the active tab is a collection tab.
fn is_collection_active(state: &AppState) -> bool {
    matches!(active_shows(state), Some(TabShows::Collection { .. }))
}

/// **Compare with…** acts on the collection of the active tab; **Compare structure with…** on its database, that of a
/// collection tab or of a page of a database.
fn is_compare_offered(state: &AppState, id: &str) -> bool {
    let shows = active_shows(state);
    if id == "compare.show" {
        return matches!(shows, Some(TabShows::Collection { .. }));
    }
    matches!(shows, Some(TabShows::Collection { .. }) | Some(TabShows::Page { database: Some(_), .. }))
}

/// What the cards of an area that decides for its commands say of whether one is offered now; `None` for others.
fn is_offered_by_its_area(state: &AppState, id: &str) -> Option<bool> {
    if id.starts_with("manage.") {
        return Some(crate::manage::commands::is_offered(state, id));
    }
    if id.starts_with("user.") {
        return Some(crate::user::commands::is_offered(state, id));
    }
    if id.starts_with("query.position:") {
        return Some(crate::query::position::is_offered(state, id));
    }
    if id.starts_with("tree.set-") || id == "tree.exclude-from-searches" {
        return Some(crate::tree::commands::is_offered(state, id).unwrap_or(false));
    }
    if id.starts_with("index.") {
        return Some(crate::index::commands::is_offered(state, id));
    }
    if id == "compare.show" || id == "structure.show" {
        return Some(is_compare_offered(state, id));
    }
    if id.starts_with("schema.") {
        return Some(crate::schema::commands::is_offered(state, id));
    }
    if id.starts_with("explain.") {
        return Some(crate::explain::commands::is_offered(state));
    }
    if id.starts_with("chart.") {
        return Some(crate::chart::commands::is_offered(state, id));
    }
    if id.starts_with("codegen.") {
        return Some(crate::codegen::commands::is_offered(state, id));
    }
    if id.starts_with("monitor.") {
        return Some(crate::monitor::commands::is_offered(state, id));
    }
    if id.starts_with("advisor.") {
        return Some(crate::advisor::commands::is_offered(state, id));
    }
    id.starts_with("field.").then(|| crate::field::commands::is_offered(state))
}

/// Whether a command of an area that decides it alone is offered now: those of GridFS, and of the window.
fn is_offered_otherwise(state: &AppState, id: &str) -> bool {
    if id.starts_with("gridfs.") {
        crate::gridfs::commands::is_grid_fs_command_offered(state, id)
    } else {
        crate::window::app_menu::is_window_command_offered(state, id)
    }
}

/// What a command's own card says of whether it is offered now.
fn is_offered_by_its_card(state: &AppState, id: &str) -> bool {
    let active = active_tab_of(&state.tabs);
    if COLLECTION_TAB_COMMANDS.contains(&id) {
        return is_collection_active(state);
    }
    match id {
        "nav.back:back" => can_go(&nav_input(state), HistoryDirection::Back),
        "nav.back:forward" => can_go(&nav_input(state), HistoryDirection::Forward),
        "nav.toggle-inspector" => crate::nav::toggle_inspector::is_offered(&nav_input(state)),
        "nav.toggle-inspector:formatting" => {
            crate::nav::toggle_inspector::is_view_offered(&nav_input(state), InspectorView::Formatting)
        }
        "nav.toggle-inspector:selection" => {
            crate::nav::toggle_inspector::is_view_offered(&nav_input(state), InspectorView::Selection)
        }
        "nav.copy-path" => active.is_some_and(|active| crate::nav::copy_path::is_offered(&active.shows)),
        "nav.pin" => active_pin(state).is_some(),
        "tab.reopen" => crate::tab::reopen::is_offered(state),
        "tab.close" => active.is_some_and(|active| crate::tab::close::is_offered(state, active)),
        "settings.reset" => crate::settings::reset::is_offered(&state.settings),
        "undo.per-connection:stop" => is_keep_undo_offered(state, KeepVariant::Stop),
        "undo.per-connection:keep" => is_keep_undo_offered(state, KeepVariant::Keep),
        // A document tab of an existing document, with unsaved changes.
        "document.save" => active.is_some_and(|active| {
            matches!(active.shows, TabShows::Document { new_document: None, .. }) && active.unsaved == Some(true)
        }),
        // The tree island shows the current connection: with none, there is nothing to refresh or filter.
        "saved-query.choose-folder" | "tree.refresh" | "tree.filter" => state.nav.current.is_some(),
        // The search is the Memory section's: it is offered while the Server page is the active tab.
        "server.largest-keys" => matches!(active_shows(state), Some(TabShows::Page { page, .. }) if page == "server"),
        // The page of the current connection, which the engine of the area already makes a MongoDB one.
        "search.show" => state.nav.current.is_some(),
        // The diagram of the database of the active tab: a database must be known.
        "relation.diagram" => matches!(
            target_now(state, ""),
            Target::Database { .. } | Target::Collection { .. } | Target::RedisDatabase { .. } | Target::Key { .. }
        ),
        // The reference of the selected cell of the table: the table says when there is none.
        "relation.open-referenced" => is_collection_active(state),
        "server.slow-log-reset" => current_connection_of(state).is_some_and(|connection| !connection.saved.read_only),
        // The commands of the table act on the active collection tab: with none, there is no table. Those of values
        // act on the value of the active key tab.
        _ if id.starts_with("value.") => matches!(active_shows(state), Some(TabShows::Key { .. })),
        _ if id.starts_with("table.") => is_collection_active(state),
        _ => is_offered_otherwise(state, id),
    }
}

/// The commands of export, import, copy and backups; `None` for another command.
fn is_transfer_offered(state: &AppState, id: &str) -> Option<bool> {
    match id {
        // They act on the collection of the active collection tab.
        "transfer.export" | "transfer.import" | "transfer.copy-collection" | "transfer.generate" => {
            Some(is_collection_active(state))
        }
        // They act on the current connection.
        "backup.create" | "backup.restore" => Some(state.nav.current.is_some()),
        // Cut, Copy and Paste act on the nodes of the tree and the cards of Home: Go to does not list them.
        "tree.copy" | "tree.cut" | "transfer.paste" | "transfer.move" | "connection.copy" | "connection.cut"
        | "connection.paste" => Some(false),
        _ => None,
    }
}

/// Whether a command is offered now: for every engine or the current connection's, and offered by its card.
#[must_use]
pub fn is_offered(state: &AppState, id: &str) -> bool {
    let engine = engine_of(id);
    let of_engine = match engine {
        CommandEngine::Any => true,
        CommandEngine::Mongodb => current_engine(state) == Some(EngineName::Mongodb),
        CommandEngine::Redis => current_engine(state) == Some(EngineName::Redis),
    };
    of_engine
        && is_offered_by_its_area(state, id)
            .or_else(|| is_transfer_offered(state, id))
            .unwrap_or_else(|| is_offered_by_its_card(state, id))
}

/// The commands Go to lists after `>`, with the title that applies now, in the order they are registered.
#[must_use]
pub fn offered_commands(registered: &[Command], state: &AppState, platform: Platform) -> Vec<CommandEntry> {
    commands(registered, platform, Some(state)).into_iter().filter(|entry| is_offered(state, &entry.id)).collect()
}

/// What a tab shows, as the target of a feature started on it.
fn target_of_shows(shows: &TabShows, current: Option<&ConnectionId>) -> Target {
    match shows {
        TabShows::App { .. } => {
            current.map_or(Target::App, |current| Target::Connection { connection: current.clone() })
        }
        TabShows::Collection { connection, database, collection, .. }
        | TabShows::Document { connection, database, collection, .. } => Target::Collection {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.clone(),
        },
        TabShows::Keys { connection, database, .. } | TabShows::Key { connection, database, .. } => {
            Target::RedisDatabase { connection: connection.clone(), database: *database }
        }
        TabShows::Page { connection, database, .. } => match database {
            None => Target::Connection { connection: connection.clone() },
            Some(database) => Target::Database { connection: connection.clone(), database: database.clone() },
        },
        TabShows::Playground { connection, .. } | TabShows::Console { connection } => {
            Target::Connection { connection: connection.clone() }
        }
    }
}

/// The key a key tab shows, as the target of the features of values; none for another tab.
fn key_target_of(shows: &TabShows) -> Option<Target> {
    let TabShows::Key { connection, database, key, key_hex, .. } = shows else {
        return None;
    };
    let key = match key_hex {
        None => name_of_text(key),
        Some(hex) => bytes_of_hex(hex)?,
    };
    Some(Target::Key { connection: connection.clone(), database: *database, key })
}

/// What a command is started on: the active tab, else the current connection, else the app. `feature` is the
/// feature started (`""` for none): a feature of values is started on the key of a key tab.
#[must_use]
pub fn target_now(state: &AppState, feature: &str) -> Target {
    let active = active_tab_of(&state.tabs);
    if feature.starts_with("value.")
        && let Some(key) = active.and_then(|active| key_target_of(&active.shows))
    {
        return key;
    }
    if let Some(active) = active {
        return target_of_shows(&active.shows, state.nav.current.as_ref());
    }
    state.nav.current.as_ref().map_or(Target::App, |current| Target::Connection { connection: current.clone() })
}

/// The arguments of a variant, for the features that take them as an object rather than as the variant itself.
fn args_of(state: &AppState, feature: &str, variant: Option<&str>) -> Option<Json> {
    if feature == "nav.back" {
        return Some(json!({ "direction": if variant == Some("forward") { "forward" } else { "back" } }));
    }
    if feature == "nav.resize" && variant == Some("reset") {
        return Some(json!({ "reset": true }));
    }
    if feature == "nav.pin" {
        let pin = active_tab_of(&state.tabs).and_then(|active| pin_of_tab(&active.shows))?;
        let found = active_pin(state)?;
        return Some(json!({
            "pin": to_json(&pin),
            "connection": found.connection.as_str(),
            "action": if found.pinned { "unpin" } else { "pin" },
        }));
    }
    variant.map(|variant| Json::String(variant.to_owned()))
}

/// The intent a command sends: its feature, started on what the user is looking at, with its variant as the
/// arguments; `None` when it is not offered now, in which case its key does nothing.
#[must_use]
pub fn intent_of(state: &AppState, id: &str) -> Option<Intent> {
    if !is_offered(state, id) {
        return None;
    }
    // `id.split(':')`: the feature and the variant, a third part left out.
    let mut parts = id.split(':');
    let feature = parts.next().unwrap_or(id);
    let variant = parts.next();
    let args = args_of(state, feature, variant);
    // The undo history of a connection is the current connection's, whatever tab is active (`undo.per-connection`).
    // A backup and a restore from Go to are of the current connection, whatever tab is active (`backup.create`), and
    // so is the Index advisor (`advisor.show`, "Entry points").
    let on_connection = matches!(feature, "undo.per-connection" | "backup.create" | "backup.restore" | "advisor.show");
    let target = match (&state.nav.current, on_connection) {
        (Some(current), true) => Target::Connection { connection: current.clone() },
        _ => target_now(state, feature),
    };
    Some(Intent { feature: FeatureId::from(feature), target, place: None, args })
}

/// The command asked for: `args.command`.
fn command_asked(answers: &Answers) -> Option<String> {
    start_args(answers).get("command").and_then(Json::as_str).map(str::to_owned)
}

/// Runs the command `args.command`: one app step that starts its feature, as its key would; nothing when it is not
/// offered now.
///
/// # Errors
///
/// Never: every command asked for gives a plan.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let id = command_asked(answers);
    let Some((id, intent)) = id.and_then(|id| intent_of(&context.state, &id).map(|intent| (id, intent))) else {
        return Ok(run(app_plan(text::plans::OPEN_RESULT, vec![], vec![])));
    };
    let registered: Vec<Command> = crate::command::commands().into_iter().filter(|each| each.id == id).collect();
    let title = commands(&registered, context.platform, Some(&context.state))
        .into_iter()
        .next()
        .map_or_else(|| id.clone(), |entry| entry.title);
    let step = app_step(&text::steps::run_command(&title), "palette.run-command", to_json(&intent));
    Ok(run(app_plan(&text::plans::run_command(&title), vec![step], vec![])))
}

/// The feature, as the runner starts it.
pub const RUN_COMMAND: OperationFeature = OperationFeature { id: "palette.run-command", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::palette::testing::{PaletteHarness, cache_local, harness, local, orders, registered_commands};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::tabs::{Draft, TabsEvent};

    /// The identifiers of the commands Go to lists after `>` in this state, on Windows.
    fn offered_ids(state: &AppState) -> Vec<String> {
        offered_commands(&registered_commands(), state, Platform::Windows).into_iter().map(|entry| entry.id).collect()
    }

    /// Those of them that start with `prefix`.
    fn offered_starting(state: &AppState, prefix: &str) -> Vec<String> {
        offered_ids(state).into_iter().filter(|id| id.starts_with(prefix)).collect()
    }

    mod palette_run_command {
        use super::*;

        #[test]
        fn with_a_redis_connection_current_lists_no_command_of_a_mongodb_area_and_those_of_the_window_the_tabs_and_home()
         {
            let mut h = PaletteHarness::new();
            h.connect(&cache_local().saved.id);
            h.make_current(&cache_local().saved.id);
            let ids = offered_ids(&h.tabs.state);
            for id in ["window.zoom:in", "tab.activate:next", "home.show", "palette.open"] {
                assert!(ids.iter().any(|each| each == id), "{id} is not offered");
            }
            let mongodb = ["query.", "document.", "index.", "monitor."];
            assert!(!ids.iter().any(|id| mongodb.iter().any(|area| id.starts_with(area))));
        }

        #[test]
        fn with_no_connection_current_index_lists_nothing() {
            let ids = offered_ids(&harness());
            assert_eq!(ids.into_iter().filter(|id| id.contains("index")).collect::<Vec<_>>(), Vec::<String>::new());
        }

        #[test]
        fn refresh_the_tree_and_filter_the_tree_are_offered_while_a_connection_is_current_for_both_engines() {
            let mut h = PaletteHarness::new();
            assert_eq!(offered_starting(&h.tabs.state, "tree."), Vec::<String>::new());
            h.connect(&cache_local().saved.id);
            h.make_current(&cache_local().saved.id);
            assert_eq!(offered_starting(&h.tabs.state, "tree."), ["tree.refresh", "tree.filter"]);
        }

        #[test]
        fn a_command_not_offered_now_is_not_listed_and_its_key_does_nothing() {
            let state = harness();
            assert_eq!(intent_of(&state, "nav.back:back"), None);
            assert_eq!(intent_of(&state, "window.zoom:reset"), None);
        }

        #[test]
        fn a_command_is_started_on_what_the_user_is_looking_at_the_active_tab() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            h.open(&orders());
            assert_match(
                &intent_of(&h.tabs.state, "tab.close"),
                &json!({
                    "feature": "tab.close",
                    "target": { "kind": "collection", "connection": "local", "database": "shop", "collection": "orders" },
                }),
            );
            assert_match(
                &intent_of(&h.tabs.state, "window.zoom:in"),
                &json!({ "feature": "window.zoom", "args": "in" }),
            );
        }

        #[test]
        fn offers_the_commands_of_the_document_area_on_a_collection_tab_and_save_document_on_an_unsaved_document_tab() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            h.make_current(&local().saved.id);
            assert_eq!(offered_starting(&h.tabs.state, "document."), Vec::<String>::new());
            h.open(&orders());
            assert_eq!(
                offered_starting(&h.tabs.state, "document."),
                [
                    "document.inspect",
                    "document.open",
                    "document.inline-edit",
                    "document.insert",
                    "document.duplicate",
                    "document.delete",
                    "document.update-many",
                    "document.delete-many",
                ]
            );
            h.open(&TabShows::Document {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                id: "7".to_owned(),
                id_json: None,
                new_document: None,
                view: None,
            });
            assert_eq!(offered_starting(&h.tabs.state, "document."), Vec::<String>::new());
            let tab = h.tabs.state.tabs.active.clone().unwrap();
            let draft = Draft { text: "{ _id: 7 }".to_owned(), original: None };
            h.tabs.dispatch(TabsEvent::Changed {
                tab,
                section: None,
                memory: None,
                unsaved: Some(true),
                draft: Some(Some(draft)),
            });
            assert_eq!(offered_starting(&h.tabs.state, "document."), ["document.save"]);
        }

        #[test]
        fn is_one_app_step_that_starts_the_command_with_the_title_of_the_command() {
            let h = PaletteHarness::new();
            let outcome =
                plan(&h.tabs.context("palette.run-command"), &first_answers(json!({ "command": "window.zoom:in" })))
                    .unwrap();
            assert_match(
                &outcome,
                &json!({
                    "kind": "run",
                    "plan": {
                        "title": "Zoom in",
                        "steps": [{ "text": "run the command Zoom in", "action": "palette.run-command" }],
                    },
                }),
            );
        }

        #[test]
        fn holding_ctrl_w_down_closes_one_tab_not_all_holding_ctrl_tab_down_keeps_moving_through_the_tabs() {
            assert!(!is_repeated("tab.close"));
            for id in ["tab.activate:next", "tab.activate:previous", "nav.back:back", "nav.back:forward"] {
                assert!(is_repeated(id), "{id}");
            }
            assert!(is_repeated("window.zoom:in") && is_repeated("window.zoom:out"));
        }
    }
}
