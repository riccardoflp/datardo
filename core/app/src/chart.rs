//! Ported from `src/main/chart.ts`
//!
//! What the chart area does in the core: a collection tab keeps the type, the fields and the options of its Chart
//! section once a chart is drawn (`chart.draw`, After), in `TabMemory.choices`, which the session saves
//! (`tab.restore`). The writer of **Save picture…** (`chart.picture`) is in `files.rs`.

use crate::query::argument;
use crate::services::Services;
use datardo_features::chart::show::kept_chart_memory;
use datardo_features::chart::types::ChartInput;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::tabs::{TabShows, TabsEvent};

/// Keeps the options of the Chart section of a tab after `chart.draw` read its chart.
pub fn keep_chart_choices(services: &Services, intent: &Intent, result: &IntentResult) {
    if intent.feature.as_str() != "chart.draw" || !matches!(result, IntentResult::Read { .. }) {
        return;
    }
    let (Some(tab), Some(input @ Json::Object(_))) = (argument(intent, "tab"), argument(intent, "input")) else {
        return;
    };
    let state = services.state.get();
    let Some(open) = state.tabs.tabs.iter().find(|each| Some(each.id.as_str()) == tab.as_str()) else { return };
    if !matches!(open.shows, TabShows::Collection { .. }) {
        return;
    }
    // What the window sends is the section's input; one it cannot be read as keeps nothing.
    let Ok(input) = serde_json::from_value::<ChartInput>(input.clone()) else { return };
    let memory = kept_chart_memory(open.memory.as_ref(), &input);
    let before = open.memory.as_ref().and_then(|memory| memory.choices.as_ref());
    let same = memory.choices.as_ref().is_none_or(|choices| {
        choices.iter().all(|(key, value)| before.and_then(|before| before.get(key)) == Some(value))
    });
    if !same {
        services.state.dispatch(AppEvent::Tabs(TabsEvent::Changed {
            tab: open.id.clone(),
            section: None,
            memory: Some(memory),
            unsaved: None,
            draft: None,
        }));
    }
}
