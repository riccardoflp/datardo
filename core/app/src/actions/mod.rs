//! The actions of the app the runner carries out for app steps and app reads, by name (`window.set-zoom`). Ported from
//! `src/main/actions/index.ts`.
//!
//! Each area that has some writes them in `actions/<area>.rs` as a function of the [`Services`] that returns its
//! actions by name ([`AreaActions`]); a new area adds its module below and one line to [`AREAS`]. Two areas never name
//! an action alike. An action no area has yet is answered with the failure *Not yet ported: <action>*, so that an app
//! step of an area still to be ported says so rather than that Datardo has no such action.

pub mod aggregate;
pub mod chart;
pub mod clipboard;
pub mod compare;
pub mod connection;
pub mod connection_organize;
pub mod console;
pub mod field;
pub mod gridfs;
pub mod history;
pub mod home;
pub mod key;
pub mod manage;
pub mod mcp;
pub mod monitor;
pub mod moving;
pub mod nav;
pub mod palette;
pub mod playground;
pub mod pubsub;
pub mod relation;
pub mod runner;
pub mod save_tab;
pub mod saved_query;
pub mod schema;
pub mod search;
pub mod settings;
pub mod tab;
pub mod table;
pub mod task;
pub mod transfer;
pub mod tree;
pub mod undo;
pub mod user;
pub mod watch;
pub mod window;

use crate::services::Services;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, AppActions, CancellationToken, Progress};
use datardo_shared::json::{Json, JsonObject};
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

/// The actions of one area, by name.
pub type AreaActions = fn(&Arc<Services>) -> Vec<(&'static str, AppAction)>;

/// The areas that have actions.
const AREAS: &[AreaActions] = &[
    window::actions,
    nav::actions,
    runner::actions,
    settings::actions,
    connection::actions,
    connection_organize::actions,
    tab::actions,
    palette::actions,
    home::actions,
    undo::actions,
    table::actions,
    playground::actions,
    save_tab::actions,
    task::actions,
    transfer::actions,
    transfer::backup_actions,
    key::actions,
    gridfs::actions,
    console::actions,
    saved_query::actions,
    manage::actions,
    field::actions,
    pubsub::actions,
    watch::actions,
    history::actions,
    compare::actions,
    search::actions,
    relation::actions,
    schema::actions,
    aggregate::actions,
    chart::actions,
    monitor::actions,
    user::actions,
    tree::actions,
    mcp::actions,
    clipboard::actions,
    moving::actions,
];

/// An action from an asynchronous function of its arguments, its cancel and its progress.
pub fn action<F, R>(run: F) -> AppAction
where
    F: Fn(Json, CancellationToken, Option<Progress>) -> R + Send + Sync + 'static,
    R: Future<Output = Result<Json, Thrown>> + Send + 'static,
{
    Arc::new(move |args, cancel, progress| Box::pin(run(args, cancel, progress)))
}

/// An action that is done at once, from its arguments.
pub fn at_once<F>(run: F) -> AppAction
where
    F: Fn(&Json) -> Result<Json, Thrown> + Send + Sync + 'static,
{
    Arc::new(move |args, _cancel, _progress| {
        let done = run(&args);
        Box::pin(async move { done })
    })
}

/// The failure of an action that no area has yet.
#[must_use]
pub fn not_yet_ported(name: &str) -> AppAction {
    let message = format!("Not yet ported: {name}");
    Arc::new(move |_args, _cancel, _progress| {
        let message = message.clone();
        Box::pin(async move { Err(Thrown::message(message)) })
    })
}

/// The fields of the arguments, empty when they are not an object.
#[must_use]
pub fn fields(args: &Json) -> &JsonObject {
    datardo_features::connection::types::json_fields(Some(args))
}

/// A text field of the arguments.
#[must_use]
pub fn text<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    fields(args).get(name).and_then(Json::as_str)
}

/// A text field the action needs.
///
/// # Errors
/// *The action needs `name`.* when it is missing.
pub fn needed<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    text(args, name).ok_or_else(|| Thrown::message(format!("The action needs {name}.")))
}

/// Every action of every area, by name.
#[derive(Clone, Default)]
pub struct ActionRegistry {
    actions: HashMap<String, AppAction>,
}

impl ActionRegistry {
    /// No action yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the actions of an area.
    ///
    /// # Errors
    /// *Two areas name an action <name>.*, when one of them is already there.
    pub fn add(&mut self, actions: Vec<(&'static str, AppAction)>) -> Result<(), String> {
        for (name, action) in actions {
            if self.actions.insert(name.to_owned(), action).is_some() {
                return Err(format!("Two areas name an action {name}."));
            }
        }
        Ok(())
    }

    /// Whether an area has an action of this name.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.actions.contains_key(name)
    }

    /// The names of the actions, in no order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.actions.keys().map(String::as_str)
    }
}

impl AppActions for ActionRegistry {
    fn get(&self, name: &str) -> Option<AppAction> {
        Some(self.actions.get(name).cloned().unwrap_or_else(|| not_yet_ported(name)))
    }
}

/// Every action of every area of [`AREAS`].
///
/// # Errors
/// When two areas name an action alike.
pub fn app_actions(services: &Arc<Services>) -> Result<ActionRegistry, String> {
    let mut registry = ActionRegistry::new();
    for area in AREAS {
        registry.add(area(services))?;
    }
    Ok(registry)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    mod the_action_registry {
        use super::*;

        #[tokio::test]
        async fn carries_out_an_action_by_its_name() {
            let mut registry = ActionRegistry::new();
            registry.add(vec![("test.echo", at_once(|args| Ok(args.clone())))]).unwrap();
            assert!(registry.has("test.echo"));
            let echo = registry.get("test.echo").unwrap();
            assert_eq!(echo(json!({ "a": 1 }), CancellationToken::new(), None).await, Ok(json!({ "a": 1 })));
        }

        #[tokio::test]
        async fn answers_an_action_no_area_has_with_not_yet_ported() {
            let registry = ActionRegistry::new();
            let missing = registry.get("aggregate.keep-pipeline").unwrap();
            let failed = missing(Json::Null, CancellationToken::new(), None).await.unwrap_err();
            assert_eq!(failed.text(), "Not yet ported: aggregate.keep-pipeline");
        }

        #[test]
        fn refuses_two_areas_that_name_an_action_alike() {
            let mut registry = ActionRegistry::new();
            registry.add(vec![("test.one", at_once(|_| Ok(Json::Null)))]).unwrap();
            assert_eq!(
                registry.add(vec![("test.one", at_once(|_| Ok(Json::Null)))]),
                Err("Two areas name an action test.one.".to_owned())
            );
        }

        #[test]
        fn needs_the_text_fields_it_is_given() {
            let args = json!({ "connection": "c-1", "count": 2 });
            assert_eq!(needed(&args, "connection"), Ok("c-1"));
            assert_eq!(needed(&args, "count").unwrap_err().text(), "The action needs count.");
        }
    }
}
