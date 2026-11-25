//! Ported from `src/features/settings/page.ts`
//! Feature: settings.page. One page lists every setting by group, with what it does, its value and its default; a
//! change takes effect at once. `view` says what the page shows for the settings and the filter typed; [`OPEN`] is
//! what `Ctrl+,`, **Settings** of the rail and Go to start, which shows the page, at a group when asked.

use super::change::settings_plan;
use super::read::{setting_value, settings_schema};
use super::reset::is_offered;
use super::text;
use super::types::{SettingDeclaration, SettingType, SettingValue, SettingsSchema};
use datardo_shared::feature::{After, Answers, Context, Decided, OperationFeature, Outcome, Plan, args_of, run};
use datardo_shared::json::Json;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::text_units::{is_js_space, js_trim};
use serde::{Deserialize, Serialize};

/// The groups of the page, in this order (settings.page, "Shows").
pub const SETTING_GROUPS: [&str; 10] = [
    "Window",
    "Tabs",
    "Notifications",
    "Queries",
    "Relationships",
    "Undo history",
    "Scheduled tasks",
    "MCP server",
    "Redis keys",
    "Redis console",
];

/// The control of a setting: a switch for on and off, a number field, a menu of choices, a text field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingControl {
    /// On or off.
    Switch,
    /// A number field.
    Number,
    /// A menu of choices.
    Menu,
    /// A text field.
    Text,
}

/// One setting as the page shows it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingRow {
    /// Its full name.
    pub name: String,
    /// Its title.
    pub title: String,
    /// What it does.
    pub description: String,
    /// Its control.
    pub control: SettingControl,
    /// Its value.
    pub value: SettingValue,
    /// Its default.
    pub default: SettingValue,
    /// Its value differs from its default: a dot before the title, and **Reset** beside the control.
    pub changed: bool,
    /// The values of a menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    /// The name the menu shows for each choice, in the same order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice_titles: Option<Vec<String>>,
}

/// One group of settings, under its heading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SettingGroup {
    /// Its heading.
    pub title: String,
    /// Its settings.
    pub rows: Vec<SettingRow>,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPageView {
    /// The groups with a setting left by the filter, in the page's order.
    pub groups: Vec<SettingGroup>,
    /// The list at the left: the groups shown.
    pub group_list: Vec<String>,
    /// Whether the controls are disabled.
    pub disabled: bool,
    /// **Reset all settings…** is enabled: a setting is not at its default.
    pub can_reset_all: bool,
    /// *No setting matches "…".* when the filter leaves nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The line at the top when `settings.json` was written by a newer Datardo; the controls are then disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newer_version: Option<String>,
}

/// What the page is drawn from: the settings and the filter typed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SettingsPageState {
    /// The settings.
    pub settings: SettingsState,
    /// The filter typed.
    pub filter: String,
}

/// Feature: settings.page. What the Settings page shows, with the schema Datardo is built with.
#[must_use]
pub fn view(state: &SettingsPageState) -> SettingsPageView {
    view_with_schema(state, &settings_schema())
}

/// What the Settings page shows, with a given schema.
#[must_use]
pub fn view_with_schema(state: &SettingsPageState, schema: &SettingsSchema) -> SettingsPageView {
    let lowered = state.filter.to_lowercase();
    let words: Vec<&str> = lowered.split(is_js_space).filter(|word| !word.is_empty()).collect();
    let rows: Vec<SettingRow> = schema
        .properties
        .iter()
        .map(|(name, declaration)| row(schema, &state.settings, name, declaration))
        .filter(|setting| {
            let text = match_text(setting);
            words.iter().all(|word| text.contains(word))
        })
        .collect();
    let groups: Vec<SettingGroup> = SETTING_GROUPS
        .iter()
        .map(|title| SettingGroup {
            title: (*title).to_owned(),
            rows: rows.iter().filter(|setting| group_of(schema, &setting.name) == *title).cloned().collect(),
        })
        .filter(|group| !group.rows.is_empty())
        .collect();
    let filter = js_trim(&state.filter);
    let writable = state.settings.writable;
    SettingsPageView {
        group_list: groups.iter().map(|group| group.title.clone()).collect(),
        disabled: !writable,
        can_reset_all: writable && is_offered(&state.settings),
        empty: groups.is_empty().then(|| text::no_match(filter)),
        newer_version: (!writable).then(|| text::NEWER_VERSION.to_owned()),
        groups,
    }
}

fn row(schema: &SettingsSchema, settings: &SettingsState, name: &str, declaration: &SettingDeclaration) -> SettingRow {
    let value = setting_value(schema, &settings.stored, name).unwrap_or_else(|_| declaration.default.clone());
    SettingRow {
        name: name.to_owned(),
        title: declaration.title.clone(),
        description: declaration.description.clone(),
        control: control_of(declaration),
        changed: value != declaration.default,
        value,
        default: declaration.default.clone(),
        choices: declaration.r#enum.clone(),
        choice_titles: declaration.enum_titles.clone(),
    }
}

fn control_of(declaration: &SettingDeclaration) -> SettingControl {
    match declaration.r#type {
        SettingType::Boolean => SettingControl::Switch,
        SettingType::Integer => SettingControl::Number,
        SettingType::String if declaration.r#enum.is_none() => SettingControl::Text,
        SettingType::String => SettingControl::Menu,
    }
}

fn group_of<'a>(schema: &'a SettingsSchema, name: &str) -> &'a str {
    schema.properties.get(name).map_or("", |declaration| declaration.group.as_str())
}

fn match_text(setting: &SettingRow) -> String {
    format!("{} {} {}", setting.title, setting.description, setting.name).to_lowercase()
}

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
    use datardo_shared::state::Record;
    use serde_json::json;

    fn page(stored: Record<Json>, writable: bool, filter: &str) -> SettingsPageView {
        view(&SettingsPageState { settings: SettingsState { stored, writable }, filter: filter.to_owned() })
    }

    fn rows(page: &SettingsPageView) -> Vec<SettingRow> {
        page.groups.iter().flat_map(|group| group.rows.clone()).collect()
    }

    mod settings_page {
        use super::*;

        #[test]
        fn lists_every_setting_under_its_group_in_the_order_of_the_page_with_its_default() {
            let shown = page(Record::new(), true, "");
            assert_eq!(shown.group_list, SETTING_GROUPS.map(str::to_owned).to_vec());
            let schema = settings_schema();
            let mut names: Vec<String> = rows(&shown).into_iter().map(|row| row.name).collect();
            names.sort();
            let mut declared: Vec<String> = schema.properties.keys().map(str::to_owned).collect();
            declared.sort();
            assert_eq!(names, declared);
            for row in rows(&shown) {
                assert_eq!(Some(&row.value), schema.properties.get(&row.name).map(|declaration| &declaration.default));
                assert!(!row.changed);
            }
        }

        #[test]
        fn leaves_days_to_keep_of_undo_history_for_the_filter_undo_days() {
            let shown = page(Record::new(), true, "undo days");
            assert_eq!(shown.groups.len(), 1);
            assert_eq!(shown.groups[0].title, "Undo history");
            assert_eq!(shown.groups[0].rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(), ["Days to keep"]);
        }

        #[test]
        fn says_no_setting_matches_a_filter_that_leaves_nothing() {
            assert_eq!(
                page(Record::new(), true, "nothing like it").empty.as_deref(),
                Some("No setting matches \"nothing like it\".")
            );
        }

        #[test]
        fn marks_a_setting_that_differs_from_its_default() {
            let shown = page(Record::new().with("datardo.undo.maxDays", json!(14)), true, "");
            let all = rows(&shown);
            let days = all.iter().find(|row| row.name == "datardo.undo.maxDays");
            assert_eq!(days.map(|row| (row.changed, row.value.clone())), Some((true, SettingValue::Number(14.0))));
            assert_eq!(all.iter().filter(|row| row.changed).count(), 1);
            assert!(shown.can_reset_all);
        }

        #[test]
        fn disables_the_controls_when_settings_json_was_written_by_a_newer_version() {
            let shown = page(Record::new(), false, "");
            assert!(shown.disabled);
            assert_eq!(
                shown.newer_version.as_deref(),
                Some(
                    "These settings were written by a newer version of Datardo. Changes are not saved until Datardo is updated."
                )
            );
        }

        #[test]
        fn gives_each_control_its_kind() {
            let all = rows(&page(Record::new(), true, ""));
            let control = |name: &str| all.iter().find(|row| row.name == name).map(|row| row.control);
            assert_eq!(control("datardo.undo.enabled"), Some(SettingControl::Switch));
            assert_eq!(control("datardo.undo.maxDays"), Some(SettingControl::Number));
            assert_eq!(control("datardo.window.theme"), Some(SettingControl::Menu));
            assert_eq!(control("datardo.key.separator"), Some(SettingControl::Text));
        }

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
