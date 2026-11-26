//! Ported from `src/main/actions/task.ts`
//!
//! The actions of the scheduled tasks area (`src/main/task-actions.ts`), each carried out by the host of the tasks,
//! which is there once the area has started, before the window opens.

use super::at_once;
use crate::services::Services;
use crate::task_actions as carried;
use crate::task_host::TaskHost;
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::json::Json;
use std::sync::{Arc, Weak};

/// What an action of the area does with the host and its arguments.
type Carried = fn(&TaskHost, &Json) -> Result<Json, Thrown>;

fn on_the_host(services: &Arc<Services>, carry: Carried) -> AppAction {
    let services: Weak<Services> = Arc::downgrade(services);
    at_once(move |args| {
        let host = services.upgrade().and_then(|services| services.tasks.get().cloned());
        let Some(host) = host else {
            return Err(Thrown::message("The scheduled tasks are not loaded yet."));
        };
        carry(&host, args)
    })
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    vec![
        ("task.save", on_the_host(services, carried::save)),
        ("task.delete", on_the_host(services, carried::delete)),
        ("task.set-enabled", on_the_host(services, carried::set_enabled)),
        ("task.start-run", on_the_host(services, |host, args| Ok(carried::start_run(host, args)))),
        ("task.record-run", on_the_host(services, |host, args| Ok(carried::record_run(host, args)))),
        ("task.forget-outputs", on_the_host(services, |host, args| Ok(carried::forget_outputs(host, args)))),
        ("task.record-missed", on_the_host(services, |host, args| Ok(carried::record_missed_run(host, args)))),
        ("task.cancel-run", on_the_host(services, |host, args| Ok(carried::cancel_run(host, args)))),
        ("task.default-folder", on_the_host(services, |host, _| Ok(carried::default_folder(host)))),
    ]
}
