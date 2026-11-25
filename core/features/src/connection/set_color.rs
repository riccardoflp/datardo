//! Ported from `src/features/connection/set-color.ts`
//! Feature: connection.set-color — marks everything of a connection with one of eleven preset colors or a custom one,
//! for example red for production: its island, its group of tabs, its card and its line in the connection switcher.

use super::color_presets::color_label;
use super::parts::color_question::{
    ColorChoice, ColorList, CurrentColor, CustomColorStart, chosen_color, color_question, custom_color_question,
};
use super::text::organize_text;
use super::types::{app_step, arguments_of, nothing_to_do, plan_that_cannot_undo, target_or_current};
use datardo_shared::color::{ConnectionColor, OwnColor, PresetColor};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Step};
use serde_json::json;

fn question(connection: &ConnectionView) -> Outcome {
    color_question(&ColorList {
        title: organize_text::color_title(&connection.saved.name),
        placeholder: organize_text::COLOR_PLACEHOLDER.to_owned(),
        current: CurrentColor::Own(connection.saved.color.clone().map_or(OwnColor::None, OwnColor::Color)),
        none_description: None,
        follow: None,
    })
}

fn plan_of(connection: &ConnectionView, color: Option<ConnectionColor>) -> Outcome {
    let title = organize_text::color_title(&connection.saved.name);
    if connection.saved.color == color {
        return nothing_to_do(&title, organize_text::CANNOT_UNDO_COLOR);
    }
    let text = match &color {
        None => organize_text::remove_color(&connection.saved.name),
        Some(color) => organize_text::set_color(&connection.saved.name, &color_label(color).to_lowercase()),
    };
    let step = app_step("connection.set-color", json!({ "connection": connection.saved.id, "color": color }), text);
    plan_that_cannot_undo(title, vec![Step::App(step)], NO_DANGER, organize_text::CANNOT_UNDO_COLOR)
}

/// Feature: connection.set-color — asks the color, and for **Custom color…** the dialog **Choose a color**, then
/// `set the color of <name> to <color>` or `remove the color of <name>`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = target_or_current(context) else {
        return Ok(nothing_to_do("Set color", organize_text::CANNOT_UNDO_COLOR));
    };
    Ok(match chosen_color(answers, arguments_of(answers)) {
        None | Some(ColorChoice::Follow) => question(connection),
        Some(ColorChoice::Custom) => custom_color_question(&CustomColorStart {
            name: connection.saved.name.clone(),
            start: connection.saved.color.clone().unwrap_or(ConnectionColor::Preset(PresetColor::Blue)),
        }),
        Some(ColorChoice::None) => plan_of(connection, None),
        Some(ColorChoice::Color(color)) => plan_of(connection, Some(color)),
    })
}

/// Feature: connection.set-color.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.set-color", plan };

#[cfg(test)]
mod connection_set_color {
    use super::*;
    use crate::connection::testing::{
        answers, assert_json, assert_match, context_of, decided, mongo_connection, on, plan_of as plan_json,
        question_of, state_of,
    };
    use serde_json::{Value, json};

    fn on_connection(connection: &ConnectionView) -> Context {
        context_of("connection.set-color", state_of(std::slice::from_ref(connection)), on(connection))
    }

    fn local() -> Context {
        on_connection(&mongo_connection(&json!({})))
    }

    fn outcome(context: &Context, given: Value) -> Value {
        decided(plan(context, &answers(given)))
    }

    fn labels(outcome: &Value) -> Vec<String> {
        question_of(outcome)["fields"][0]["choices"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|each| each["label"].as_str().unwrap_or("").to_owned())
            .collect()
    }

    fn choice(outcome: &Value, value: &str) -> Value {
        question_of(outcome)["fields"][0]["choices"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|each| each["value"] == value)
            .cloned()
            .unwrap_or(Value::Null)
    }

    #[test]
    fn offers_the_colors_and_none_the_current_one_said() {
        let red = on_connection(&mongo_connection(&json!({ "color": "red" })));
        assert_eq!(choice(&outcome(&red, json!({})), "red")["description"], "current");
        let all = labels(&outcome(&local(), json!({})));
        assert_eq!(all[all.len() - 2..], ["None", "Custom color…"]);
    }

    #[test]
    fn sets_the_color_chosen_and_none_removes_it() {
        assert_match(
            &plan_json(&outcome(&local(), json!({ "color": "red" })))["steps"][0],
            &json!({
                "action": "connection.set-color",
                "args": { "connection": "c-local", "color": "red" },
                "text": "set the color of Local to red",
            }),
        );
        let red = on_connection(&mongo_connection(&json!({ "color": "red" })));
        assert_match(
            &plan_json(&outcome(&red, json!({ "color": "none" })))["steps"][0],
            &json!({ "args": { "color": null } }),
        );
    }

    #[test]
    fn changes_nothing_for_the_color_it_has() {
        assert_json(&plan_json(&outcome(&local(), json!({ "color": "none" })))["steps"], &json!([]));
    }

    #[test]
    fn lists_the_eleven_presets_in_their_order_then_none_and_custom_color_each_preset_with_its_swatch() {
        let asked = outcome(&local(), json!({}));
        assert_eq!(
            labels(&asked),
            [
                "Red",
                "Orange",
                "Yellow",
                "Green",
                "Blue",
                "Purple",
                "Pink",
                "Teal",
                "Indigo",
                "Brown",
                "Gray",
                "None",
                "Custom color…"
            ]
        );
        assert_eq!(choice(&asked, "teal")["color"], "teal");
    }

    #[test]
    fn describes_custom_color_with_the_custom_color_of_a_connection_colored_1e90ff_and_current() {
        let custom = on_connection(&mongo_connection(&json!({ "color": "#1e90ff" })));
        let field = question_of(&outcome(&custom, json!({})))["fields"][0].clone();
        let last = field["choices"].as_array().and_then(|all| all.last()).cloned().unwrap_or(Value::Null);
        assert_match(
            &last,
            &json!({ "label": "Custom color…", "description": "#1e90ff · current", "color": "#1e90ff" }),
        );
        assert_eq!(field["default"], "custom");
    }

    #[test]
    fn opens_choose_a_color_on_the_color_in_use_for_custom_color_and_sets_the_color_applied() {
        let red = on_connection(&mongo_connection(&json!({ "color": "red" })));
        let dialog = question_of(&outcome(&red, json!({ "color": "custom" })));
        assert_match(&dialog, &json!({ "title": "Choose a color", "text": "Color of Local", "button": "Apply" }));
        assert_json(&dialog["about"], &json!({ "name": "Local", "start": "red" }));
        assert_json(
            &question_of(&outcome(&local(), json!({ "color": "custom" })))["about"],
            &json!({ "name": "Local", "start": "blue" }),
        );
        assert_match(
            &plan_json(&outcome(&red, json!({ "color": "custom", "customColor": "#1E90FF" })))["steps"][0],
            &json!({ "args": { "connection": "c-local", "color": "#1e90ff" }, "text": "set the color of Local to #1e90ff" }),
        );
        assert_match(
            &plan_json(&outcome(&red, json!({ "color": "custom", "customColor": "#abc" })))["steps"][0],
            &json!({ "args": { "color": "#aabbcc" } }),
        );
    }
}
