//! A question the runner asks in a dialog (`runner.ask`).

use crate::color::ConnectionColor;
use crate::json::Json;
use serde::{Deserialize, Serialize};

/// A choice of a [`PickOne`] or a [`PickMany`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Choice {
    /// What the answer holds.
    pub value: String,
    /// What is shown.
    pub label: String,
    /// A line under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A color shown beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Its identifier, when its feature's card names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// Where the text of a field starts selected.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Selection {
    /// The first character.
    pub start: u32,
    /// After the last.
    pub end: u32,
}

/// A rule a text must keep before the dialog can be answered.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TextRule {
    /// The text is not blank.
    NotEmpty {
        /// What is shown when it is.
        message: String,
    },
    /// The text matches a pattern (JavaScript syntax, flag `u`).
    Pattern {
        /// The pattern.
        pattern: String,
        /// What is shown when it does not.
        message: String,
    },
    /// The text is none of these.
    NotOneOf {
        /// The values.
        values: Vec<String>,
        /// What is shown when it is.
        message: String,
    },
    /// The text is this one.
    Equals {
        /// The value.
        value: String,
        /// What is shown when it is not.
        message: String,
    },
}

/// A field of text.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextField {
    /// The key of its answer.
    pub key: String,
    /// Its label.
    pub label: String,
    /// The text it starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// What it shows while empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// Whether its text is hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<bool>,
    /// What starts selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    /// Its rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<TextRule>>,
}

/// A choice of one.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PickOne {
    /// The key of its answer.
    pub key: String,
    /// Its label.
    pub label: String,
    /// The choices.
    pub choices: Vec<Choice>,
    /// The value chosen at first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// A choice of many.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PickMany {
    /// The key of its answer.
    pub key: String,
    /// Its label.
    pub label: String,
    /// The choices.
    pub choices: Vec<Choice>,
    /// The values chosen at first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Vec<String>>,
}

/// A field of a question.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Field {
    /// A text.
    Text(TextField),
    /// A choice of one.
    PickOne(PickOne),
    /// A choice of many.
    PickMany(PickMany),
}

/// A question to the user.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Question {
    /// The dialog's title.
    pub title: String,
    /// The text under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The button that answers.
    pub button: String,
    /// The fields.
    pub fields: Vec<Field>,
    /// The element that draws it, when a feature draws it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// What the element is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<Json>,
    /// The key its answer comes back under, when it is one value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}
