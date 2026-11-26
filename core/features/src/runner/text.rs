//! Ported from `src/features/runner/text.ts`
//! The text of the interface of the runner area, word for word from its cards (R10.1).

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

/// *Cancel*
pub const CANCEL: &str = "Cancel";

/// *Cancelled*
pub const CANCELLED: &str = "Cancelled";

/// *Close*
pub const CLOSE: &str = "Close";

/// *Details*
pub const DETAILS: &str = "Details";

/// *Copy*
pub const COPY: &str = "Copy";

/// *Copied*
pub const COPIED: &str = "Copied";

/// *Show in log*
pub const SHOW_IN_LOG: &str = "Show in log";

/// *Reconnect*
pub const RECONNECT: &str = "Reconnect";

/// *Dismiss*
pub const DISMISS: &str = "Dismiss";

/// *Notifications*
pub const NOTIFICATIONS: &str = "Notifications";

/// *It can be undone from the Undo history.*
pub const CAN_BE_UNDONE: &str = "It can be undone from the Undo history.";

/// *if this fails:*
pub const IF_THIS_FAILS: &str = "if this fails:";

/// *if this fails: the next step runs*
pub const IF_THIS_FAILS_GO_ON: &str = "if this fails: the next step runs";

/// *Already sent to the server.*
pub const ALREADY_SENT: &str = "Already sent to the server.";

/// *A tool of the MCP server cannot answer a question.*
pub const NEEDS_A_PERSON: &str = "A tool of the MCP server cannot answer a question.";

/// *Filter*
pub const FILTER: &str = "Filter";

/// *Work in progress*
pub const WORK_IN_PROGRESS: &str = "Work in progress";

/// *Log*
pub const LOG: &str = "Log";

/// *Follow*
pub const FOLLOW: &str = "Follow";

/// *Clear*
pub const CLEAR: &str = "Clear";

/// *Export…*
pub const EXPORT: &str = "Export…";

/// *Filter the Log*
pub const LOG_FILTER: &str = "Filter the Log";

/// *All sources*
pub const ALL_SOURCES: &str = "All sources";

/// *All connections*
pub const ALL_CONNECTIONS: &str = "All connections";

/// *All kinds*
pub const ALL_KINDS: &str = "All kinds";

/// *Steps*
pub const KIND_STEPS: &str = "Steps";

/// *Refusals*
pub const KIND_REFUSALS: &str = "Refusals";

/// *Errors*
pub const KIND_ERRORS: &str = "Errors";

/// *Nothing has run yet.*
pub const EMPTY_LOG: &str = "Nothing has run yet.";

/// *No line matches.*
pub const NO_LINE_MATCHES: &str = "No line matches.";

/// *Lines of the Log*
pub const LOG_LINES: &str = "Lines of the Log";

/// *Nothing matches.*
pub const NO_CHOICE_MATCHES: &str = "Nothing matches.";

/// `The connection ${connection} is read-only.`
#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only.")
}

/// `${name} is a view: it cannot be written to.`
#[must_use]
pub fn is_view(name: &str) -> String {
    format!("{name} is a view: it cannot be written to.")
}

/// `${connection} is not connected.`
#[must_use]
pub fn not_connected(connection: &str) -> String {
    format!("{connection} is not connected.")
}

/// `Stopped at step ${String(step)} of ${String(of)}.`
#[must_use]
pub fn stopped_at(step: f64, of: f64) -> String {
    format!("Stopped at step {} of {}.", js_number_text(step), js_number_text(of))
}

/// `Stopped after step ${String(step)} of ${String(of)}.`
#[must_use]
pub fn stopped_after(step: f64, of: f64) -> String {
    format!("Stopped after step {} of {}.", js_number_text(step), js_number_text(of))
}

/// `${title}: ${steps.length === 1 ? 'this step' : 'these steps'} failed: ${steps.join('; ')}.`
#[must_use]
pub fn steps_failed(title: &str, steps: &[String]) -> String {
    format!(
        "{title}: {} failed: {}.",
        if steps.len() as f64 == 1.0 { "this step" } else { "these steps" },
        steps.join("; ")
    )
}

/// `and ${groupThousands(count)} more`
#[must_use]
pub fn and_more(count: f64) -> String {
    format!("and {} more", group_thousands(count))
}

/// `Type ${name} to confirm`
#[must_use]
pub fn type_to_confirm(name: &str) -> String {
    format!("Type {name} to confirm")
}

/// `${String(count)} ${count === 1 ? 'task' : 'tasks'} running`
#[must_use]
pub fn tasks_running(count: f64) -> String {
    format!("{} {} running", js_number_text(count), if count == 1.0 { "task" } else { "tasks" })
}

/// `${groupThousands(done)} of ${groupThousands(total)}${unit === '' ? '' : ` ${unit}`}`
#[must_use]
pub fn progress(done: f64, total: f64, unit: &str) -> String {
    format!(
        "{} of {}{}",
        group_thousands(done),
        group_thousands(total),
        if unit.is_empty() { "".to_owned() } else { format!(" {unit}") }
    )
}

/// `×${String(count)}`
#[must_use]
pub fn times(count: f64) -> String {
    format!("×{}", js_number_text(count))
}

/// `Filter ${label.toLowerCase()}`
#[must_use]
pub fn filter_choices(label: &str) -> String {
    format!("Filter {}", label.to_lowercase())
}
