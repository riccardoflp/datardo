//! Ported from `src/features/settings/page.ts`
//! Feature: settings.page. One page lists every setting by group, with what it does, its value and its default; a
//! change takes effect at once. The window draws the page (`src/features/settings/page.ts`); [`OPEN`] is what
//! `Ctrl+,`, **Settings** of the rail and Go to start, which shows the page, at a group when asked.

use super::change::settings_plan;
use super::text;
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, Plan, args_of, run};
use datardo_shared::json::Json;

/// What opening the page is started with: the group to show, when one is asked (`{ group: 'Undo history' }`).
fn group_asked(args: &Json) -> Option<String> {
    args.as_object()?.get("group")?.as_str().map(str::to_owned)
}

fn open_plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let group = group_asked(args_of(answers));
    Ok(run(Plan {
        after: vec![After::Open { page: "settings".to_owned(), at: group }],
        ..settings_plan(text::TITLE, Vec::new())
    }))
}

/// Feature: settings.page. Opening the page: no step; what follows shows it, at a group when one is asked.
pub const OPEN: OperationFeature = OperationFeature { id: "settings.page", plan: open_plan };

#[cfg(test)]
mod tests {
    use super::super::change::tests::{context, plan_of};
    use super::*;
    use datardo_shared::feature::first_answers;
    use datardo_shared::state::settings::SettingsState;
    use serde_json::json;

    mod settings_page {
        use super::*;

        #[test]
        fn opens_at_a_group_when_one_is_asked() {
            let outcome =
                (OPEN.plan)(&context(SettingsState::default()), &first_answers(json!({ "group": "Undo history" })));
            let plan = plan_of(
                outcome.unwrap_or_else(|failure| datardo_shared::feature::refuse("test/failed", failure.message)),
            );
            assert_eq!(
                plan.after,
                vec![After::Open { page: "settings".to_owned(), at: Some("Undo history".to_owned()) }]
            );
        }
    }
}
