//! Ported from `src/features/compare/page/keep.ts`
//! `compare.show` started by its page with `{ keep: { tab, choices } }`: the app step `compare.keep` gives the tab the
//! title of its sides and keeps the sides and the options in its memory, so that a restored tab compares them again
//! (`tab.restore`). It is an Operation with an app step, as D57 says of what Datardo remembers.

use super::memory::{choices_of, kept_of};
use crate::compare::text;
use crate::nav::types::{app_plan, app_step};
use datardo_shared::feature::{Context, Outcome, run};
use datardo_shared::js::js_entries;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::Record;
use serde_json::json;

/// The app action that keeps the sides and the options of a comparison with its tab (`src/main/actions/compare.ts`).
pub const KEEP_ACTION: &str = "compare.keep";

fn choices_record(value: Option<&Json>) -> Option<Record<String>> {
    let Some(Json::Object(fields)) = value else {
        return None;
    };
    Some(
        js_entries(fields)
            .into_iter()
            .filter_map(|(key, value)| value.as_str().map(|text| (key.clone(), text.to_owned())))
            .collect(),
    )
}

/// The plan that keeps what the page shows with its tab; nothing when the tab is gone.
#[must_use]
pub fn keep_plan(context: &Context, keep: Option<&Json>) -> Outcome {
    let fields = keep.and_then(Json::as_object);
    let asked = fields.and_then(|fields| fields.get("tab")).and_then(Json::as_str);
    let tab = asked.and_then(|asked| context.state.tabs.tabs.iter().find(|each| each.id.as_str() == asked));
    let choices = choices_record(fields.and_then(|fields| fields.get("choices")));
    let found = tab.zip(choices.as_ref()).and_then(|(tab, choices)| Some((tab, kept_of(&tab.shows, Some(choices))?)));
    let Some((tab, kept)) = found else {
        return run(app_plan(text::KEEP_PLAN, Vec::new(), Vec::new()));
    };
    let title = text::title(&kept.left.collection, kept.right.as_ref().map(|right| right.collection.as_str()));
    let step = app_step(
        &text::keep_step(&title),
        KEEP_ACTION,
        json!({ "tab": tab.id, "title": title, "choices": to_json(&choices_of(&kept)) }),
    );
    run(app_plan(text::KEEP_PLAN, vec![step], Vec::new()))
}
