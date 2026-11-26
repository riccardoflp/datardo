//! Ported from `src/features/tree/exclude-from-searches.ts`
//! Feature: tree.exclude-from-searches
//!
//! Leaves a database, a collection, a view or a GridFS bucket, or a whole connection, out of searches, or puts it
//! back. Started from the menu of the tree with `{ connection, action, nodes: [{ database, collection?, view?,
//! bucket? }] }`, from the menu of a connection with `{ connection, action, scope: 'connection' }`, and from Go to on
//! the collection, view or bucket of the active tab, which it excludes, or includes when it is excluded.

use super::color_of::ColorTarget;
use super::parts::color_plan::{arguments_of, collection_of_shows};
use super::parts::exclusion_plan::{
    ExclusionAction, ExclusionNode, connection_plan, exclusion_nodes_of, is_own_excluded, nodes_plan,
};
use super::text;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{active_tab_of, tab_connection_of};

fn nothing() -> Outcome {
    run(Plan {
        title: text::menu::EXCLUDE_FROM_SEARCHES.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::exclusions::cannot_undo::EXCLUDE.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

fn connection_of<'a>(context: &'a Context, given: Option<&Json>) -> Option<&'a ConnectionView> {
    let id = match given {
        Some(Json::String(given)) => ConnectionId::from(given.as_str()),
        _ => context.state.nav.current.clone()?,
    };
    saved_connection(&context.state.connections, &id)
}

/// The collection, view or bucket of the active tab, and its connection: what Go to acts on.
#[derive(Clone, PartialEq, Debug)]
pub struct ActiveTabNode<'a> {
    /// The connection of the active tab.
    pub connection: &'a ConnectionView,
    /// What it shows.
    pub node: ExclusionNode,
}

/// The collection, view or bucket of the active tab, and its connection: what Go to acts on; `None` when the active
/// tab shows none of a MongoDB connection.
#[must_use]
pub fn active_tab_node(state: &AppState) -> Option<ActiveTabNode<'_>> {
    let active = active_tab_of(&state.tabs)?;
    let target = collection_of_shows(&active.shows)?;
    let connection = saved_connection(&state.connections, tab_connection_of(active)?)?;
    if connection.saved.engine != EngineName::Mongodb {
        return None;
    }
    let node = match target {
        ColorTarget::Collection { database, collection } => {
            ExclusionNode { database, collection: Some(collection), view: None, bucket: None }
        }
        ColorTarget::Bucket { database, bucket } => {
            ExclusionNode { database, collection: None, view: None, bucket: Some(bucket) }
        }
        ColorTarget::Database { .. } => return None,
    };
    Some(ActiveTabNode { connection, node })
}

fn action_of(value: Option<&Json>) -> Option<ExclusionAction> {
    match value.and_then(Json::as_str) {
        Some("exclude") => Some(ExclusionAction::Exclude),
        Some("include") => Some(ExclusionAction::Include),
        _ => None,
    }
}

/// Feature: tree.exclude-from-searches — one app step that adds the keys of the nodes to the connection's
/// `exclusions` or removes them, or writes or removes the connection's `excluded`; nothing to do when nothing changes.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = arguments_of(answers);
    if args.get("scope").and_then(Json::as_str) == Some("connection") {
        let Some(connection) = connection_of(context, args.get("connection")) else {
            return Ok(nothing());
        };
        let action = action_of(args.get("action")).unwrap_or(if connection.saved.excluded.is_some() {
            ExclusionAction::Include
        } else {
            ExclusionAction::Exclude
        });
        return Ok(connection_plan(connection, action));
    }
    let nodes = exclusion_nodes_of(args.get("nodes"));
    if !nodes.is_empty() {
        let action = action_of(args.get("action")).unwrap_or(ExclusionAction::Exclude);
        return Ok(match connection_of(context, args.get("connection")) {
            Some(connection) if connection.saved.engine == EngineName::Mongodb => {
                nodes_plan(connection, &nodes, action)
            }
            _ => nothing(),
        });
    }
    let Some(active) = active_tab_node(&context.state) else {
        return Ok(nothing());
    };
    let action = if is_own_excluded(active.connection, &active.node) {
        ExclusionAction::Include
    } else {
        ExclusionAction::Exclude
    };
    Ok(nodes_plan(active.connection, &[active.node], action))
}

/// Feature: tree.exclude-from-searches.
pub const FEATURE: OperationFeature = OperationFeature { id: "tree.exclude-from-searches", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of};
    use crate::tree::commands::{exclusion_title, is_offered};
    use crate::tree::testing::{context_of, mongo_connection, redis_connection, state_of, state_with_tab};
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::tabs::TabShows;
    use serde_json::json;

    fn outcome(state: AppState, args: Json) -> Json {
        decided(plan(&context_of("tree.exclude-from-searches", state), &first_answers(args)))
    }

    fn steps_of(connection: &ConnectionView, args: Json) -> Vec<Json> {
        steps_in(state_of(std::slice::from_ref(connection), "connected"), args)
    }

    fn steps_in(state: AppState, args: Json) -> Vec<Json> {
        plan_of(&outcome(state, args))["steps"].as_array().cloned().unwrap_or_default()
    }

    fn local() -> ConnectionView {
        mongo_connection(json!({}))
    }

    /// The arguments **Exclude from searches** or **Include in searches** of the menu of the tree gives on a node
    /// (`tree.menu-mongodb`).
    fn menu_args(action: &str, nodes: Json) -> Json {
        json!({ "connection": "c-local", "action": action, "nodes": nodes })
    }

    fn logs_tab() -> TabShows {
        TabShows::Collection {
            connection: local().saved.id,
            database: "shop".to_owned(),
            collection: "logs".to_owned(),
            view: None,
        }
    }

    mod tree_exclude_from_searches {
        use super::*;

        // The menu's part of this case (its arguments, its entries) is `tree.menu-mongodb`'s, ported with it.
        #[test]
        fn exclude_from_searches_on_shop_logs_writes_exclusions_shop_logs_once_excluded_it_offers_include_in_searches_alone()
         {
            let args = menu_args("exclude", json!([{ "database": "shop", "collection": "logs" }]));
            assert_json(
                &steps_of(&local(), args)[0],
                &json!({
                    "kind": "app",
                    "action": "tree.exclude-from-searches",
                    "args": { "connection": "c-local", "keys": ["shop.logs"], "excluded": true },
                    "text": "exclude from searches on Local: the collection shop.logs",
                }),
            );
        }

        #[test]
        fn with_shop_logs_and_archive_selected_writes_archive_shop_logs_in_one_step_databases_first() {
            let steps = steps_of(
                &local(),
                menu_args(
                    "exclude",
                    json!([
                        { "database": "shop", "collection": "logs" },
                        { "database": "archive" },
                        { "database": "media", "bucket": "fs" },
                    ]),
                ),
            );
            assert_eq!(steps.len(), 1);
            assert_json(
                &steps[0]["args"],
                &json!({ "connection": "c-local", "keys": ["archive", "shop.logs", "media.fs.files"], "excluded": true }),
            );
            assert_eq!(
                steps[0]["text"],
                "exclude from searches on Local: the database archive, the collection shop.logs, the GridFS bucket \
                 media.fs"
            );
        }

        // The menu's part of this case (its entries) is `tree.menu-mongodb`'s, ported with it.
        #[test]
        fn offers_exclude_from_searches_on_a_collection_of_an_excluded_database_and_including_archive_leaves_archive_old()
         {
            let excluded = mongo_connection(json!({ "exclusions": ["archive"] }));
            let old = menu_args("exclude", json!([{ "database": "archive", "collection": "old" }]));
            assert_json(
                &steps_of(&excluded, old)[0]["args"],
                &json!({ "connection": "c-local", "keys": ["archive.old"], "excluded": true }),
            );
            let both = mongo_connection(json!({ "exclusions": ["archive", "archive.old"] }));
            let include = menu_args("include", json!([{ "database": "archive" }]));
            assert_json(
                &steps_of(&both, include)[0]["args"],
                &json!({ "connection": "c-local", "keys": ["archive"], "excluded": false }),
            );
        }

        #[test]
        fn writes_media_fs_files_for_the_bucket_fs_of_media() {
            let bucket = menu_args("exclude", json!([{ "database": "media", "bucket": "fs" }]));
            assert_json(
                &steps_of(&local(), bucket)[0]["args"],
                &json!({ "connection": "c-local", "keys": ["media.fs.files"], "excluded": true }),
            );
        }

        #[test]
        fn with_archive_excluded_and_crm_not_both_selected_offers_both_entries_each_on_the_node_it_changes() {
            let excluded = mongo_connection(json!({ "exclusions": ["archive"] }));
            let nodes = json!([{ "database": "archive" }, { "database": "crm" }]);
            let exclude = steps_of(&excluded, menu_args("exclude", nodes.clone()));
            assert_json(&exclude[0]["args"], &json!({ "connection": "c-local", "keys": ["crm"], "excluded": true }));
            let include = steps_of(&excluded, menu_args("include", nodes));
            assert_json(
                &include[0]["args"],
                &json!({ "connection": "c-local", "keys": ["archive"], "excluded": false }),
            );
            assert_eq!(include[0]["text"], "include in searches on Local: the database archive");
        }

        #[test]
        fn removes_the_last_key_with_include_in_searches_and_does_nothing_when_nothing_changes() {
            let excluded = mongo_connection(json!({ "exclusions": ["shop.logs"] }));
            let logs = json!([{ "database": "shop", "collection": "logs" }]);
            assert_json(
                &steps_of(&excluded, menu_args("include", logs.clone()))[0]["args"],
                &json!({ "connection": "c-local", "keys": ["shop.logs"], "excluded": false }),
            );
            assert_eq!(steps_of(&local(), menu_args("include", logs)), Vec::<Json>::new());
        }

        #[test]
        fn writes_excluded_true_on_cache_local_from_the_menu_of_the_connection_and_removes_it() {
            let cache = redis_connection(json!({}));
            let step =
                &steps_of(&cache, json!({ "connection": "c-cache", "action": "exclude", "scope": "connection" }))[0];
            assert_json(
                step,
                &json!({
                    "kind": "app",
                    "action": "tree.exclude-from-searches",
                    "args": { "connection": "c-cache", "excluded": true },
                    "text": "exclude the connection Cache local from searches",
                }),
            );
            let excluded = redis_connection(json!({ "excluded": true }));
            let include =
                &steps_of(&excluded, json!({ "connection": "c-cache", "action": "include", "scope": "connection" }))[0];
            assert_eq!(include["text"], "include the connection Cache local in searches");
        }

        #[test]
        fn names_a_view_the_view_and_has_no_danger_and_an_undo_that_says_how_to_put_it_back() {
            let view = menu_args("exclude", json!([{ "database": "shop", "collection": "recent", "view": true }]));
            let plan = plan_of(&outcome(state_of(&[local()], "connected"), view));
            assert_eq!(plan["steps"][0]["text"], "exclude from searches on Local: the view shop.recent");
            assert_eq!(plan["title"], "Exclude from searches");
            assert_eq!(plan["danger"]["kind"], "none");
            assert_json(&plan["undo"], &json!({ "cannot": "Include in searches puts it back." }));
        }

        // The menu's part of this case (its entries) is `tree.menu-mongodb`'s, ported with it.
        #[test]
        fn offers_the_entries_on_a_read_only_connection_and_its_step_writes_nothing_to_the_server() {
            let read_only = mongo_connection(json!({ "readOnly": true }));
            let steps =
                steps_of(&read_only, menu_args("exclude", json!([{ "database": "shop", "collection": "logs" }])));
            let kinds: Vec<&Json> = steps.iter().map(|step| &step["kind"]).collect();
            assert_eq!(kinds, [&json!("app")]);
        }

        #[test]
        fn from_go_to_excludes_the_collection_of_the_active_tab_or_includes_it_when_it_is_excluded() {
            let state = state_with_tab(&local(), Some(logs_tab()));
            assert_eq!(is_offered(&state, "tree.exclude-from-searches"), Some(true));
            assert_eq!(exclusion_title(&state), "Exclude from searches");
            assert_json(
                &steps_in(state, Json::Null)[0]["args"],
                &json!({ "connection": "c-local", "keys": ["shop.logs"], "excluded": true }),
            );
            let excluded = mongo_connection(json!({ "exclusions": ["shop.logs"] }));
            let excluded_state = state_with_tab(&excluded, Some(logs_tab()));
            assert_eq!(exclusion_title(&excluded_state), "Include in searches");
            assert_match(&steps_in(excluded_state, Json::Null)[0]["args"], &json!({ "excluded": false }));
            assert_eq!(is_offered(&state_of(&[local()], "connected"), "tree.exclude-from-searches"), Some(false));
        }
    }
}
