//! Ported from `src/features/index/parts/dialog-question.ts`
//! The questions `index.create` and `index.edit` ask through the index dialog (`index.dialog`), and what the window
//! draws the dialog with: the collection, the definition it opens on, the index being changed, and the indexes read for
//! the note (`index.list`). A generic form shows the same question as its **Text**: the keys and the options.

use crate::index::dialog::{DialogStart, Editing, IndexDialogState, TextInputs, open_dialog, text_of};
use crate::index::search_dialog::EditedSearchIndex;
use crate::index::text;
use crate::index::types::{IndexDefinition, IndexList, as_document, empty_input};
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Field, Question, TextField};
use serde::{Deserialize, Serialize};

/// What the window draws the index dialog of a question with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct DialogAbout {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The definition the dialog opens on: suggested keys, a copy, or the index being changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<IndexDefinition>,
    /// The name of the index being changed; absent when creating one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<String>,
    /// The indexes read for the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<IndexList>,
}

fn text_field(key: &str, label: &str, default: String, placeholder: &str) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(default),
        placeholder: Some(placeholder.to_owned()),
        secret: None,
        selection: None,
        rules: None,
    })
}

/// The question of the index dialog, drawn by the window from `about` (`index.dialog@dialog`).
#[must_use]
pub fn dialog_question(
    title: &str,
    button: &str,
    definition: Option<&IndexDefinition>,
    about: Option<&DialogAbout>,
) -> Question {
    let inputs = definition.map_or_else(|| TextInputs { keys: empty_input(), options: empty_input() }, text_of);
    Question {
        title: title.to_owned(),
        text: None,
        button: button.to_owned(),
        fields: vec![
            text_field("keys", text::dialog::KEYS, inputs.keys.text, text::dialog::KEYS_PLACEHOLDER),
            text_field("options", text::dialog::OPTIONS, inputs.options.text, text::dialog::OPTIONS_PLACEHOLDER),
        ],
        element: Some("index.dialog@dialog".to_owned()),
        about: about.map(to_json),
        key: None,
    }
}

/// Whether `about` names a collection: its `connection`, `database` and `collection` are texts.
fn names_collection(about: &Json) -> bool {
    as_document(about).is_some_and(|about| {
        ["connection", "database", "collection"].iter().all(|name| about.get(*name).is_some_and(Json::is_string))
    })
}

/// What a question gave the window to draw the index dialog; `None` when it is not this dialog's.
#[must_use]
pub fn dialog_about_of(question: &Question) -> Option<DialogAbout> {
    let about = question.about.as_ref()?;
    if question.element.as_deref() != Some("index.dialog@dialog") || !names_collection(about) {
        return None;
    }
    serde_json::from_value(about.clone()).ok()
}

/// What the window draws the search index dialog of a question with.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchDialogAbout {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
    /// The search index being changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<EditedSearchIndex>,
}

/// What a question gave the window to draw the search index dialog; `None` when it is not this dialog's.
#[must_use]
pub fn search_dialog_about_of(question: &Question) -> Option<SearchDialogAbout> {
    let about = question.about.as_ref()?;
    if question.element.as_deref() != Some("index.search-dialog@dialog") || !names_collection(about) {
        return None;
    }
    serde_json::from_value(about.clone()).ok()
}

/// The dialog a question opens: on the definition it was given, or on the index being changed.
#[must_use]
pub fn dialog_of_question(about: &DialogAbout) -> IndexDialogState {
    let definition = about.definition.clone().unwrap_or_default();
    let (definition, editing) = match &about.editing {
        None => (Some(definition), None),
        Some(name) => (None, Some(Editing { name: name.clone(), definition })),
    };
    open_dialog(DialogStart { collection: about.collection.clone(), definition, editing, list: about.list.clone() })
}
