//! The clipboards Datardo keeps until it quits (`tree.copy`, `connection.copy`): what **Copy** or **Cut** put there,
//! in the runner's remembered values, one for the tree and one for the connections. **Paste** reads them in the
//! state; these actions put a value there, and empty it once what was cut has moved.

use super::at_once;
use crate::services::Services;
use datardo_features::connection::copy::CONNECTION_CLIPBOARD;
use datardo_features::tree::copy::TREE_CLIPBOARD;
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::RunnerEvent;
use std::sync::Arc;

fn remember(services: &Services, key: &str, value: Json) {
    services.state.dispatch(AppEvent::Runner(RunnerEvent::Remembered { key: key.to_owned(), value }));
}

/// `<area>.put-on-clipboard` `{ clipboard }`: what was copied or cut, in place of what was there.
fn put(services: &Services, key: &str, args: &Json) -> Result<Json, Thrown> {
    let Some(clipboard) = args.get("clipboard").filter(|value| value.is_object()) else {
        return Err(Thrown::message("The action needs what is put on the clipboard in clipboard."));
    };
    remember(services, key, clipboard.clone());
    Ok(Json::Null)
}

/// `<area>.empty-clipboard` `{ if }`: the clipboard emptied when it still holds what was cut, so that what was copied
/// meanwhile stays.
fn empty(services: &Services, key: &str, args: &Json) -> Json {
    let held = services.state.get().runner.remembered.get(key).cloned();
    let emptied = held.is_some_and(|held| Some(&held) == args.get("if"));
    if emptied {
        remember(services, key, Json::Null);
    }
    Json::Bool(emptied)
}

/// The actions of the clipboards.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let on = |run: fn(&Services, &str, &Json) -> Result<Json, Thrown>, key: &'static str| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, key, args))
    };
    let emptying = |key: &'static str| {
        let services = Arc::clone(services);
        at_once(move |args| Ok(empty(&services, key, args)))
    };
    vec![
        ("tree.put-on-clipboard", on(put, TREE_CLIPBOARD)),
        ("tree.empty-clipboard", emptying(TREE_CLIPBOARD)),
        ("connection.put-on-clipboard", on(put, CONNECTION_CLIPBOARD)),
        ("connection.empty-clipboard", emptying(CONNECTION_CLIPBOARD)),
    ]
}
