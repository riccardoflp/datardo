//! Ported from `src/features/user/write/plan.ts`
//! What every write of the user area is made of: one command run on the database of the user or of the role, written
//! with that database named whole (`db.getSiblingDB("shop").runCommand({ dropUser: "app" })`) and a password as `***`
//! (`runner.step-text`); a plan that is never recorded in the undo history nor published for redis-oplog, and that
//! reads the lists again; and the refusal of a read-only connection, its code written whole by the caller (R4.2).

use crate::runner::step_text::{StepToWrite, step_text};
use crate::user::text;
use crate::user::types::{UserPlace, command_request};
use datardo_shared::feature::{
    After, Danger, EngineStep, Level, NotificationAction, Outcome, Plan, Step, Undo, refuse,
};
use datardo_shared::json::Json;

/// The step that runs a command on the database of the place, as the confirmation and the Log write it.
#[must_use]
pub fn command_step(place: &UserPlace, body: Json) -> EngineStep {
    let request = command_request(&place.database, body);
    EngineStep {
        text: step_text(StepToWrite::Engine(&request), None),
        on_failure: None,
        group: None,
        connection: place.connection.clone(),
        request,
        writes: true,
        fed: None,
    }
}

/// The refusal of a write through a read-only connection, with the code of the card that raises it.
#[must_use]
pub fn refused_read_only(place: &UserPlace, code: &str) -> Option<Outcome> {
    place.read_only.then(|| refuse(code, text::read_only(&place.connection_name)))
}

/// Reads the lists of the page again.
#[must_use]
pub fn refresh_after(place: &UserPlace) -> After {
    After::Refresh { connection: Some(place.connection.clone()) }
}

/// The notification of a write that ran, with its buttons when it has some.
#[must_use]
pub fn notify_success(message: String, actions: Vec<NotificationAction>) -> After {
    After::Notify {
        level: Level::Success,
        text: message,
        actions: (!actions.is_empty()).then_some(actions),
        details: None,
        element: None,
    }
}

/// What a write of this area says besides its steps.
#[derive(Clone, PartialEq, Debug)]
pub struct WritePlan {
    /// As the confirmation, the Log and the undo history show it.
    pub title: String,
    /// The steps.
    pub steps: Vec<EngineStep>,
    /// What the runner asks first.
    pub danger: Danger,
    /// Why it cannot be undone, as its card says: the confirmation says so.
    pub cannot_undo: String,
    /// The notification once it ran.
    pub done: After,
}

/// The plan of a write: not recorded, not published, the lists read again after its notification.
#[must_use]
pub fn write_plan(place: &UserPlace, write: WritePlan) -> Plan {
    Plan {
        title: write.title,
        steps: write.steps.into_iter().map(Step::Engine).collect(),
        danger: write.danger,
        touches: None,
        undo: Undo::Cannot { cannot: write.cannot_undo },
        publishes: false,
        after: vec![write.done, refresh_after(place)],
    }
}
