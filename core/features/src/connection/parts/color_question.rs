//! Ported from `src/features/connection/parts/color-question.ts`
//! The list of colors that `connection.set-color`, `tree.set-database-color` and `tree.set-collection-color` ask
//! (`runner.ask`), and the dialog **Choose a color** that its **Custom color…** opens (`connection.custom-color`): the
//! eleven presets, **None**, for a collection what it follows, and **Custom color…**; then how the answer is read.

use super::color_text::{color_text, custom_color_text, preset_label};
use crate::connection::types::json_fields;
use datardo_shared::color::{ConnectionColor, OwnColor, PRESET_COLORS, color_of_value};
use datardo_shared::feature::{Answers, Outcome, ask};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField};
use serde_json::json;

/// The value of the item that follows what is above: **Connection's color** or **Database's color**.
pub const FOLLOW_VALUE: &str = "follow";

/// The value of **Custom color…**.
pub const CUSTOM_VALUE: &str = "custom";

/// The value of **None**.
pub const NONE_VALUE: &str = "none";

/// The current choice of a list: an own color, **None**, or what is above it (`follow`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CurrentColor {
    /// An own color, or **None**.
    Own(OwnColor),
    /// What is above it.
    Follow,
}

impl CurrentColor {
    fn value(&self) -> &str {
        match self {
            Self::Own(own) => own.as_str(),
            Self::Follow => FOLLOW_VALUE,
        }
    }

    fn custom(&self) -> Option<&ConnectionColor> {
        match self {
            Self::Own(OwnColor::Color(color @ ConnectionColor::Custom(_))) => Some(color),
            _ => None,
        }
    }
}

/// The item that follows, with its label and the color it describes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Follow {
    /// Its label.
    pub label: String,
    /// The color it describes.
    pub color: String,
}

/// What the list is asked about.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ColorList {
    /// Its title.
    pub title: String,
    /// What its field says.
    pub placeholder: String,
    /// The current choice.
    pub current: CurrentColor,
    /// The description of **None**, when it has one.
    pub none_description: Option<String>,
    /// For a collection: the item that follows.
    pub follow: Option<Follow>,
}

/// What the user chose: a color, **None**, what is above, or **Custom color…** before its dialog answered.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ColorChoice {
    /// A color.
    Color(ConnectionColor),
    /// **None**.
    None,
    /// What is above.
    Follow,
    /// **Custom color…**, its dialog not answered.
    Custom,
}

fn described(description: Option<&str>, current: bool) -> Option<String> {
    if !current {
        return description.map(str::to_owned);
    }
    Some(description.map_or_else(|| color_text::CURRENT.to_owned(), color_text::and_current))
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The items of the list, in their order.
#[must_use]
pub fn color_choices(list: &ColorList) -> Vec<Choice> {
    let custom = list.current.custom();
    let current = list.current.value();
    let mut choices: Vec<Choice> = PRESET_COLORS
        .into_iter()
        .map(|color| Choice {
            color: Some(ConnectionColor::Preset(color)),
            description: described(None, current == color.name()),
            ..choice(color.name(), preset_label(color))
        })
        .collect();
    choices.push(Choice {
        description: described(list.none_description.as_deref(), current == NONE_VALUE),
        ..choice(NONE_VALUE, color_text::NONE)
    });
    if let Some(follow) = &list.follow {
        choices.push(Choice {
            description: described(Some(&follow.color), list.current == CurrentColor::Follow),
            ..choice(FOLLOW_VALUE, &follow.label)
        });
    }
    choices.push(Choice {
        color: custom.cloned(),
        description: described(custom.map(ConnectionColor::as_str), custom.is_some()),
        element: Some("connection.custom-color@dialog".to_owned()),
        ..choice(CUSTOM_VALUE, color_text::CUSTOM)
    });
    choices
}

/// The list to pick from, titled **Color of <name>**.
#[must_use]
pub fn color_question(list: &ColorList) -> Outcome {
    let current = if list.current.custom().is_some() { CUSTOM_VALUE } else { list.current.value() };
    ask(Question {
        title: list.title.clone(),
        text: None,
        button: color_text::PICK.to_owned(),
        fields: vec![Field::PickOne(PickOne {
            key: "color".to_owned(),
            label: list.placeholder.clone(),
            choices: color_choices(list),
            default: Some(current.to_owned()),
        })],
        element: None,
        about: None,
        key: None,
    })
}

/// What the dialog **Choose a color** is opened with: the name on its line, and the color it starts on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CustomColorStart {
    /// The name on its line.
    pub name: String,
    /// The color it starts on.
    pub start: ConnectionColor,
}

/// The dialog **Choose a color**, whose answer is the color under `customColor`.
#[must_use]
pub fn custom_color_question(start: &CustomColorStart) -> Outcome {
    ask(Question {
        title: custom_color_text::TITLE.to_owned(),
        text: Some(custom_color_text::line(&start.name)),
        button: custom_color_text::APPLY.to_owned(),
        fields: vec![Field::Text(TextField {
            key: "customColor".to_owned(),
            label: custom_color_text::FIELD.to_owned(),
            default: Some(start.start.as_str().to_owned()),
            placeholder: Some(custom_color_text::PLACEHOLDER.to_owned()),
            secret: None,
            selection: None,
            rules: None,
        })],
        element: Some("connection.custom-color@dialog".to_owned()),
        about: Some(json!({ "name": start.name, "start": start.start.as_str() })),
        key: None,
    })
}

/// Whether a question is the dialog **Choose a color**, which the window draws with its own dialog.
#[must_use]
pub fn is_custom_color_question(question: &Question) -> bool {
    question.element.as_deref() == Some("connection.custom-color@dialog")
}

/// What the dialog **Choose a color** of a question is opened with; `None` for another question.
#[must_use]
pub fn custom_color_about_of(question: &Question) -> Option<CustomColorStart> {
    if !is_custom_color_question(question) {
        return None;
    }
    let about = json_fields(question.about.as_ref());
    let name = about.get("name").and_then(Json::as_str)?;
    let start = about.get("start").and_then(color_of_value)?;
    Some(CustomColorStart { name: name.to_owned(), start })
}

fn choice_of_value(value: Option<&Json>) -> Option<ColorChoice> {
    match value {
        Some(Json::Null) => Some(ColorChoice::None),
        Some(Json::String(text)) if text == NONE_VALUE => Some(ColorChoice::None),
        Some(Json::String(text)) if text == FOLLOW_VALUE => Some(ColorChoice::Follow),
        Some(Json::String(text)) if text == CUSTOM_VALUE => Some(ColorChoice::Custom),
        Some(value) => color_of_value(value).map(ColorChoice::Color),
        None => None,
    }
}

/// What was chosen, from the answers (`color`, then `customColor` for **Custom color…**) or from the arguments the
/// feature was started with (`color`); `None` while nothing is chosen.
#[must_use]
pub fn chosen_color(answers: &Answers, args: &JsonObject) -> Option<ColorChoice> {
    let answered = answers.get("color").filter(|value| !value.is_null());
    let choice = choice_of_value(answered.or_else(|| args.get("color")))?;
    if choice != ColorChoice::Custom {
        return Some(choice);
    }
    Some(answers.get("customColor").and_then(color_of_value).map_or(choice, ColorChoice::Color))
}
