//! Ported from `src/features/window/index.ts`
//! The window area: Datardo's one window, its frame, size and place, the tray icon, quitting, and the check for a
//! newer version. [`features`] lists the Operations and the Reads as the runner starts them; Derivations and views are
//! not listed.

pub mod app_menu;
pub mod check_update;
pub mod close;
pub mod commands;
pub mod frame;
pub mod full_screen;
pub mod open_data_folder;
pub mod open_link;
pub mod placement;
pub mod quit;
pub mod recover;
pub mod remember;
pub mod single_instance;
pub mod size;
pub mod text;
pub mod theme;
pub mod tray;
pub mod types;
pub mod zoom;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(remember::REMEMBER),
        RunnableFeature::Operation(size::SIZE),
        RunnableFeature::Operation(theme::THEME),
        RunnableFeature::Operation(zoom::ZOOM),
        RunnableFeature::Operation(quit::QUIT),
        RunnableFeature::Operation(open_data_folder::OPEN_DATA_FOLDER),
        RunnableFeature::Operation(open_link::OPEN_LINK),
        RunnableFeature::Operation(full_screen::FULL_SCREEN),
        RunnableFeature::Operation(single_instance::SINGLE_INSTANCE),
        RunnableFeature::Operation(close::CLOSE),
        RunnableFeature::Read(check_update::CHECK_UPDATE),
    ]
}

#[cfg(test)]
pub(crate) mod testing {
    //! What the unit tests of the window area share (`test/unit/window/context.ts`): a context made from a state, and
    //! the texts of a plan's steps.

    use datardo_shared::feature::{Answers, Context, Outcome, Plan, Platform, StartedBy, first_answers};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::json::Json;
    use datardo_shared::state::runner::Work;
    use datardo_shared::state::{AppState, initial_state};
    use datardo_shared::target::Target;
    use std::sync::Arc;

    /// The app's state on `platform`, changed by `change`.
    pub fn state_with(platform: Platform, change: impl FnOnce(&mut AppState)) -> AppState {
        let mut state = initial_state();
        state.app.platform = platform;
        change(&mut state);
        state
    }

    /// A context for `feature` on Windows, at a fixed time, with the state changed by `change`.
    pub fn context_for(feature: &str, change: impl FnOnce(&mut AppState)) -> Context {
        context_on(feature, Platform::Windows, change)
    }

    /// A context for `feature` on `platform`, at a fixed time.
    pub fn context_on(feature: &str, platform: Platform, change: impl FnOnce(&mut AppState)) -> Context {
        Context {
            feature: FeatureId::from(feature),
            now: 1_700_000_000_000.0,
            platform,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(state_with(platform, change)),
            zone: datardo_shared::zone::LocalZone::UTC,
        }
    }

    /// The answers of a feature started with `args`.
    pub fn started_with(args: Json) -> Answers {
        first_answers(args)
    }

    /// The plan of an outcome that runs.
    pub fn plan_of(outcome: Outcome) -> Plan {
        match outcome {
            Outcome::Run { plan } => *plan,
            other => panic!("Expected a plan, got {other:?}"),
        }
    }

    /// The texts of the steps of an outcome that runs.
    pub fn step_texts(outcome: Outcome) -> Vec<String> {
        plan_of(outcome).steps.iter().map(|step| step.text().to_owned()).collect()
    }

    /// An item of work in progress.
    pub fn work(id: &str, feature: &str, title: &str, started: f64) -> Work {
        serde_json::from_value(serde_json::json!({ "id": id, "feature": feature, "title": title, "started": started }))
            .unwrap()
    }

    /// Nothing changed in the state.
    pub fn nothing(_: &mut AppState) {}
}
