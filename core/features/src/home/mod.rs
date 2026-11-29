//! Ported from `src/features/home/index.ts`
//! The Home page (`src/features/home`). [`features`] lists the Operations of the Home area, as the runner starts them;
//! Derivations and views are not listed.

pub mod address;
pub mod commands;
pub mod drag_card;
pub mod filter;
pub mod forget_recent;
pub mod show;
pub mod text;

use datardo_shared::feature::RunnableFeature;

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(show::OPEN),
        RunnableFeature::Operation(forget_recent::FEATURE),
        RunnableFeature::Operation(drag_card::FEATURE),
    ]
}

/// What the tests of Home start from (`test/unit/home/home.test.ts`): the connections of the cards (Production in the
/// folder Live, Staging in the folder Dev, Local and Cache local), and the harness of Go to whose plans also carry out
/// the actions of Home and `palette.forget-places`, as `src/main/actions/home.ts` and `palette.ts` do.
#[cfg(test)]
pub(crate) mod testing {
    use crate::palette::recent::without_places;
    use crate::palette::testing::PaletteHarness;
    use crate::tab::testing::{local, saved};
    use datardo_shared::color::ConnectionColor;
    use datardo_shared::connection::{ConnectionView, SshAuthentication, SshSettings};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::feature::{OperationFeature, Outcome, Step};
    use datardo_shared::js::utf16_cmp;
    use datardo_shared::json::Json;
    use datardo_shared::state::palette::EngineChoice;

    /// Production: red, read-only, on two hosts through an SSH tunnel, in the folder Live.
    pub(crate) fn production() -> ConnectionView {
        let mut connection = saved("production", "Production", EngineName::Mongodb);
        connection.saved.folder = Some("Live".to_owned());
        connection.saved.color = ConnectionColor::from_kept("red");
        connection.saved.read_only = true;
        connection.saved.hosts = "db1.example.com:27017,db2.example.com:27017".to_owned();
        connection.saved.ssh = Some(SshSettings {
            host: "bastion.example.com".to_owned(),
            port: 22,
            username: "deploy".to_owned(),
            authentication: SshAuthentication::Agent,
            private_key_file: None,
        });
        connection
    }

    /// Staging, in the folder Dev.
    pub(crate) fn staging_dev() -> ConnectionView {
        let mut connection = saved("staging", "Staging", EngineName::Mongodb);
        connection.saved.folder = Some("Dev".to_owned());
        connection.saved.hosts = "staging.example.com:27017".to_owned();
        connection
    }

    /// Cache local, on Redis, with no color.
    pub(crate) fn cache_local() -> ConnectionView {
        saved("cache-local", "Cache local", EngineName::Redis)
    }

    /// The connections of the cards.
    pub(crate) fn cards() -> Vec<ConnectionView> {
        vec![production(), staging_dev(), local(), cache_local()]
    }

    /// The harness of Go to with these connections saved, nothing open, nothing connected.
    pub(crate) fn harness(connections: Vec<ConnectionView>) -> PaletteHarness {
        let mut h = PaletteHarness::new();
        h.tabs.state.connections.saved = connections;
        h
    }

    /// Plans with the feature, started with `args`, and carries out its app steps: those of the tab area and Go to,
    /// then those of Home and `palette.forget-places`.
    pub(crate) fn start(h: &mut PaletteHarness, feature: OperationFeature, args: Json) -> Outcome {
        let outcome = h.start(feature, args);
        if let Outcome::Run { plan } = &outcome {
            for step in &plan.steps {
                if let Step::App(step) = step {
                    carry_out(h, &step.action, &step.args);
                }
            }
        }
        outcome
    }

    fn carry_out(h: &mut PaletteHarness, action: &str, args: &Json) {
        let state = &mut h.tabs.state;
        match action {
            "palette.forget-places" => {
                state.palette.recent = if args["all"] == true {
                    Vec::new()
                } else {
                    let keys: Vec<String> = args["keys"]
                        .as_array()
                        .map(|keys| keys.iter().filter_map(Json::as_str).map(str::to_owned).collect())
                        .unwrap_or_default();
                    without_places(&state.palette.recent, &keys, state.app.platform)
                };
            }
            "home.choose-engine" => {
                state.palette.home.engine = match args["engine"].as_str() {
                    Some("mongodb") => EngineChoice::Mongodb,
                    Some("redis") => EngineChoice::Redis,
                    _ => EngineChoice::All,
                };
            }
            "home.collapse-folder" => {
                let folder = args["folder"].as_str().unwrap_or_default();
                let collapsed = &mut state.palette.home.collapsed;
                collapsed.retain(|each| each != folder);
                if args["collapsed"] == true {
                    collapsed.push(folder.to_owned());
                    collapsed.sort_by(|one, other| utf16_cmp(one, other));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_operations_of_the_area_as_the_runner_starts_them() {
        let ids: Vec<&str> = features().iter().map(RunnableFeature::id).collect();
        assert_eq!(ids, ["home.show", "home.forget-recent", "home.drag-card"]);
    }
}
