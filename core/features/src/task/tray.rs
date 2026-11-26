//! Ported from `src/features/task/tray.ts`
//! Feature: task.tray — whether closing the window leaves Datardo running in the tray, so that the tasks keep running.

use crate::settings::read::setting;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::tasks::ScheduledTask;

/// Feature: task.tray — true when `datardo.task.keepRunningInTray` is on and at least one task is enabled, whatever
/// its schedule. Worked out again each time the window is closed.
#[must_use]
pub fn keeps_running(settings: &SettingsState, tasks: &[ScheduledTask]) -> bool {
    // The setting is declared, so it always has a value; a schema without it keeps nothing running.
    let on = setting(settings, "datardo.task.keepRunningInTray").ok().and_then(|value| value.as_bool());
    on == Some(true) && tasks.iter().any(|task| task.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::testing::task;
    use datardo_shared::state::settings::initial_settings_state;
    use datardo_shared::state::tasks::task_id;

    fn on() -> SettingsState {
        let mut settings = initial_settings_state();
        settings.stored.insert("datardo.task.keepRunningInTray", serde_json::json!(true));
        settings
    }

    fn enabled() -> ScheduledTask {
        task(|_| {})
    }

    fn disabled() -> ScheduledTask {
        task(|task| {
            task.id = task_id("t-2");
            task.enabled = false;
        })
    }

    fn with_id(scheduled: ScheduledTask, id: &str) -> ScheduledTask {
        ScheduledTask { id: task_id(id), ..scheduled }
    }

    mod task_tray {
        use super::*;

        #[test]
        fn keeps_running_with_the_setting_on_and_one_task_enabled() {
            assert!(keeps_running(&on(), &[enabled(), disabled()]));
        }

        #[test]
        fn quits_with_the_setting_on_and_every_task_disabled_or_no_task() {
            assert!(!keeps_running(&on(), &[disabled(), with_id(disabled(), "t-3")]));
            assert!(!keeps_running(&on(), &[]));
        }

        #[test]
        fn quits_with_the_setting_off_whatever_the_tasks() {
            let tasks = [enabled(), with_id(enabled(), "t-3"), with_id(enabled(), "t-4")];
            assert!(!keeps_running(&initial_settings_state(), &tasks));
        }
    }
}
