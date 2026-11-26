//! Ported from `src/features/manage/definition.ts`
//! Feature: manage.definition
//!
//! The Definition section of a view's tab: the source and the pipeline of the view in an editor, in mongosh syntax,
//! where they are changed and saved (`manage.edit-view`). `view` says what the section shows from its state; `plan` is
//! what **Edit view definition…** starts: the view's tab opens on this section. The toolbar and the states are shared
//! with the Validation section (`manage.validation`).

use super::read_options::{CollectionOptions, view_definition};
use super::text;
use super::types::{
    JsonDocument, KnownPlace, ManagePlace, connection_target, editor_text, known_place, namespace_of, pick_collection,
    place_of,
};
use crate::nav::types::app_plan;
use datardo_shared::feature::{After, Answers, Context, Decided, Failure, OperationFeature, Outcome, run};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The section's name, as `tab.open` and `tab.activate` take it.
pub const DEFINITION_SECTION: &str = "definition";

/// What `manage.read-options` gave the section: nothing yet, an error, or the options.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum OptionsRead {
    /// Nothing yet.
    Loading,
    /// An error.
    Error {
        /// The server's message.
        message: String,
    },
    /// The options.
    Read {
        /// What was read.
        options: CollectionOptions,
    },
}

/// A save that was refused: the text it was for, and the message shown under the editor until the text changes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct RefusedSave {
    /// The text saved.
    pub text: String,
    /// The message.
    pub message: String,
}

/// What the Definition section is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionState {
    /// The database.
    pub database: String,
    /// The view.
    pub view: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// What was read.
    pub read: OptionsRead,
    /// The text typed and not saved, kept while the tab is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<String>,
    /// The last save that was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<RefusedSave>,
}

/// **Save** of a section's toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SaveButton {
    /// *Save*.
    pub label: String,
    /// Its key, *Ctrl+S*.
    pub key: String,
    /// Whether it can be pressed.
    pub enabled: bool,
    /// `manage.edit-view@toolbar` or `manage.edit-validation@toolbar`.
    pub element: String,
}

/// **Discard changes** of a section's toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DiscardButton {
    /// *Discard changes*.
    pub label: String,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// What **Reload** asks first, with unsaved changes.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReloadConfirm {
    /// The question.
    pub title: String,
    /// Its button.
    pub button: String,
}

/// **Reload** of a section's toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ReloadButton {
    /// *Reload*.
    pub label: String,
    /// With unsaved changes, **Reload** asks first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ReloadConfirm>,
}

/// The toolbar of a section that edits a definition.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SectionToolbar {
    /// **Save**, unless the connection is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveButton>,
    /// **Discard changes**, unless the connection is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discard: Option<DiscardButton>,
    /// **Reload**.
    pub reload: ReloadButton,
}

/// The states of a section.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SectionState {
    Loading,
    Error,
    Gone,
    Ready,
}

/// The editor of a section.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionEditor {
    /// The text shown.
    pub text: String,
    /// The text **Discard changes** puts back.
    pub initial: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// `manage.edit-view@editor` or `manage.edit-validation@editor`, unless read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<String>,
}

/// What a section that edits a definition shows.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionView {
    /// Its state.
    pub state: SectionState,
    /// The text of the state: *Reading…*, the server's message, *The view shop.recent no longer exists.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The toolbar.
    pub toolbar: SectionToolbar,
    /// The editor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<SectionEditor>,
    /// The note above the editor (the rules generated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The message of the last save that was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The status line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_line: Option<String>,
}

impl SectionView {
    /// A section without its editor: loading, an error, gone.
    #[must_use]
    pub fn without_editor(state: SectionState, message: String) -> Self {
        Self {
            state,
            message: Some(message),
            toolbar: reload_only(),
            editor: None,
            note: None,
            refused: None,
            status_line: None,
        }
    }
}

/// What [`editor_view`] gives: a [`SectionView`] without its state.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditorView {
    /// The toolbar.
    pub toolbar: SectionToolbar,
    /// The editor.
    pub editor: SectionEditor,
    /// The message of the last save that was refused.
    pub refused: Option<String>,
    /// The status line.
    pub status_line: Option<String>,
}

impl EditorView {
    /// The section ready, with this editor and the note given.
    #[must_use]
    pub fn ready(self, note: Option<String>) -> SectionView {
        SectionView {
            state: SectionState::Ready,
            message: None,
            toolbar: self.toolbar,
            editor: Some(self.editor),
            note,
            refused: self.refused,
            status_line: self.status_line,
        }
    }
}

/// The ids of the elements of a section's save.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SaveElements {
    /// `manage.edit-view@toolbar` or `manage.edit-validation@toolbar`.
    pub toolbar: &'static str,
    /// `manage.edit-view@editor` or `manage.edit-validation@editor`.
    pub editor: &'static str,
}

/// What the editor and the toolbar of a section are drawn from, once the definition was read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditorInput {
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The text of what the server has: **Save** is enabled while the text differs from it.
    pub read: String,
    /// The text the editor starts with: what was read, or the rules generated.
    pub initial: String,
    /// The text typed.
    pub typed: Option<String>,
    /// The last save that was refused.
    pub refused: Option<RefusedSave>,
    /// The elements of the save.
    pub elements: SaveElements,
    /// The question of **Reload** with unsaved changes.
    pub discard_title: String,
}

/// Feature: manage.definition — the toolbar, the editor and the message under it, shared with the Validation section.
#[must_use]
pub fn editor_view(input: &EditorInput) -> EditorView {
    let current = input.typed.clone().unwrap_or_else(|| input.initial.clone());
    let changed = current != input.initial;
    let (save, discard) = if input.read_only {
        (None, None)
    } else {
        (
            Some(SaveButton {
                label: text::section::SAVE.to_owned(),
                key: text::section::SAVE_SHORTCUT.to_owned(),
                enabled: current != input.read,
                element: input.elements.toolbar.to_owned(),
            }),
            Some(DiscardButton { label: text::section::DISCARD.to_owned(), enabled: changed }),
        )
    };
    let confirm = changed.then(|| ReloadConfirm {
        title: input.discard_title.clone(),
        button: text::section::DISCARD_BUTTON.to_owned(),
    });
    let refused =
        input.refused.as_ref().filter(|refused| refused.text == current).map(|refused| refused.message.clone());
    EditorView {
        toolbar: SectionToolbar {
            save,
            discard,
            reload: ReloadButton { label: text::section::RELOAD.to_owned(), confirm },
        },
        editor: SectionEditor {
            text: current,
            initial: input.initial.clone(),
            read_only: input.read_only,
            save: (!input.read_only).then(|| input.elements.editor.to_owned()),
        },
        refused,
        status_line: input.read_only.then(|| text::section::READ_ONLY.to_owned()),
    }
}

/// The toolbar while nothing can be edited: **Reload** only.
#[must_use]
pub fn reload_only() -> SectionToolbar {
    SectionToolbar {
        save: None,
        discard: None,
        reload: ReloadButton { label: text::section::RELOAD.to_owned(), confirm: None },
    }
}

/// Feature: manage.definition — the text of a view's definition in the editor.
#[must_use]
pub fn definition_text(options: &JsonDocument) -> String {
    let definition = view_definition(options);
    let mut shown = JsonDocument::new();
    shown.insert("viewOn".to_owned(), Json::from(definition.view_on));
    shown.insert("pipeline".to_owned(), Json::Array(definition.pipeline));
    editor_text(&shown)
}

/// Feature: manage.definition — what the Definition section shows.
#[must_use]
pub fn view(state: &DefinitionState) -> SectionView {
    let namespace = namespace_of(&state.database, &state.view);
    let options = match &state.read {
        OptionsRead::Loading => {
            return SectionView::without_editor(SectionState::Loading, text::section::LOADING.to_owned());
        }
        OptionsRead::Error { message } => return SectionView::without_editor(SectionState::Error, message.clone()),
        OptionsRead::Read { options } => options,
    };
    let CollectionOptions::Found { options, .. } = options else {
        return SectionView::without_editor(SectionState::Gone, text::section::view_gone(&namespace));
    };
    let definition = definition_text(options);
    editor_view(&EditorInput {
        read_only: state.read_only,
        read: definition.clone(),
        initial: definition,
        typed: state.typed.clone(),
        refused: state.refused.clone(),
        elements: SaveElements { toolbar: "manage.edit-view@toolbar", editor: "manage.edit-view@editor" },
        discard_title: text::section::discard_title(&namespace),
    })
    .ready(None)
}

/// The message under the editor when MongoDB refused a save: *Not applied: …*.
#[must_use]
pub fn not_applied(message: &str) -> String {
    text::definition::not_applied(message)
}

/// The After that opens a collection's tab on one of its sections.
#[must_use]
pub fn open_section(place: &KnownPlace, section: &str, view: bool) -> After {
    let mut shows = json!({
        "kind": "collection",
        "connection": place.connection.saved.id,
        "database": place.database,
        "collection": place.collection,
    });
    if view && let Some(shows) = shows.as_object_mut() {
        shows.insert("view".to_owned(), Json::Bool(true));
    }
    After::Start {
        feature: FeatureId::from("tab.open"),
        target: connection_target(place),
        args: Some(json!({ "shows": shows, "section": section })),
    }
}

/// The place without its collection when the collection is known to be of the other kind (a collection where a view is
/// edited, or the reverse), so that one of the right kind is picked.
#[must_use]
pub fn other_kind(place: ManagePlace, other: bool) -> ManagePlace {
    if place.view != Some(other) {
        return place;
    }
    ManagePlace { collection: None, view: None, tab: None, ..place }
}

/// Feature: manage.definition — **Edit view definition…**: the view's tab opens on its Definition section.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(started) = place_of(context, answers) else {
        return Err(Failure::new("manage.definition needs a connection."));
    };
    let on_view = other_kind(started, false);
    if let Some(picking) = pick_collection(&on_view, answers, text::section::PICK_VIEW, &["view"]) {
        return Ok(picking);
    }
    let place = known_place(on_view)?;
    let title = text::section::definition_title(&namespace_of(&place.database, &place.collection));
    Ok(run(app_plan(&title, vec![], vec![open_section(&place, DEFINITION_SECTION, true)])))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "manage.definition", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of, question_of};
    use crate::manage::read_options::parse;
    use crate::manage::testing::{collection_tab, manage_context, recorded_options, started};
    use datardo_shared::feature::Reply;
    use datardo_shared::target::Target;

    const SHOWN: &str = "{\n  viewOn: \"orders\",\n  pipeline: [\n    { $match: { status: \"paid\" } }\n  ]\n}";

    fn read_of(name: &str) -> OptionsRead {
        OptionsRead::Read { options: parse(&[Reply::Mongo(recorded_options(name))]).unwrap() }
    }

    fn state() -> DefinitionState {
        DefinitionState {
            database: "shop".to_owned(),
            view: "recent".to_owned(),
            read_only: false,
            read: read_of("view"),
            typed: None,
            refused: None,
        }
    }

    fn typed(text: String) -> DefinitionState {
        DefinitionState { typed: Some(text), ..state() }
    }

    fn document(value: &Json) -> JsonDocument {
        value.as_object().unwrap().clone()
    }

    mod manage_definition {
        use super::*;

        #[test]
        fn shows_view_on_and_the_pipeline_two_space_indented() {
            assert_eq!(view(&state()).editor.unwrap().text, SHOWN);
        }

        #[test]
        fn writes_values_in_mongosh_syntax() {
            let options = json!({
                "viewOn": "orders",
                "pipeline": [
                    { "$match": { "at": { "$date": { "$numberLong": "1704067200000" } }, "by": { "$oid": "65f1c0de9a7b4e00012f3a2c" } } },
                ],
            });
            assert_eq!(
                definition_text(&document(&options)),
                "{\n  viewOn: \"orders\",\n  pipeline: [\n    { $match: { at: ISODate(\"2024-01-01T00:00:00.000Z\"), by: ObjectId(\"65f1c0de9a7b4e00012f3a2c\") } }\n  ]\n}"
            );
            assert_eq!(
                definition_text(&document(&json!({ "viewOn": "orders" }))),
                "{\n  viewOn: \"orders\",\n  pipeline: []\n}"
            );
        }

        #[test]
        fn enables_save_only_once_a_character_of_the_text_changes_and_not_after_a_save() {
            assert_json(
                &view(&state()).toolbar.save,
                &json!({ "label": "Save", "key": "Ctrl+S", "enabled": false, "element": "manage.edit-view@toolbar" }),
            );
            let changed = view(&typed(SHOWN.replace("paid", "new")));
            assert!(changed.toolbar.save.unwrap().enabled);
            assert_json(&changed.toolbar.discard, &json!({ "label": "Discard changes", "enabled": true }));
            assert_json(
                &changed.toolbar.reload.confirm,
                &json!({ "title": "Discard your changes to the definition of shop.recent?", "button": "Discard" }),
            );
            let options = json!({ "viewOn": "orders", "pipeline": [{ "$match": { "status": "new" } }] });
            let reread = OptionsRead::Read {
                options: CollectionOptions::Found {
                    type_: crate::manage::read_options::CollectionType::View,
                    options: document(&options),
                },
            };
            let after_save = view(&DefinitionState { read: reread, ..typed(SHOWN.replace("paid", "new")) });
            assert!(!after_save.toolbar.save.unwrap().enabled);
        }

        #[test]
        fn shows_the_text_as_typed_kept_in_the_state_while_another_section_is_shown() {
            let text = SHOWN.replace("paid", "new");
            assert_eq!(view(&typed(text.clone())).editor.unwrap().text, text);
        }

        #[test]
        fn on_a_read_only_connection_the_editor_is_read_only_and_there_is_no_save() {
            let read_only = view(&DefinitionState { read_only: true, ..state() });
            assert!(read_only.editor.unwrap().read_only);
            assert!(read_only.toolbar.save.is_none());
            assert!(read_only.toolbar.discard.is_none());
            assert_eq!(read_only.status_line.as_deref(), Some("Read-only"));
        }

        #[test]
        fn shows_the_message_of_a_refused_save_until_the_text_changes() {
            let text = SHOWN.replace("paid", "new");
            let refused =
                RefusedSave { text: text.clone(), message: "Not applied: $out is not allowed in a view".to_owned() };
            let shown = view(&DefinitionState { refused: Some(refused.clone()), ..typed(text.clone()) });
            assert_eq!(shown.refused.as_deref(), Some("Not applied: $out is not allowed in a view"));
            let changed = view(&DefinitionState { refused: Some(refused), ..typed(format!("{text} ")) });
            assert!(changed.refused.is_none());
        }

        #[test]
        fn shows_loading_the_error_with_reload_and_a_view_that_no_longer_exists() {
            assert_match(
                &view(&DefinitionState { read: OptionsRead::Loading, ..state() }),
                &json!({ "state": "loading" }),
            );
            let error = OptionsRead::Error { message: "not authorized".to_owned() };
            assert_match(
                &view(&DefinitionState { read: error, ..state() }),
                &json!({ "state": "error", "message": "not authorized", "toolbar": { "reload": { "label": "Reload" } } }),
            );
            let gone = view(&DefinitionState { read: read_of("missing"), ..state() });
            assert_match(&gone, &json!({ "state": "gone", "message": "The view shop.recent no longer exists." }));
        }

        #[test]
        fn opens_the_view_tab_on_its_definition_section() {
            let context = manage_context("manage.definition", vec![], None);
            let opened = plan_of(&decided(plan(
                &context,
                &started(json!({ "database": "shop", "collection": "recent" }), json!({})),
            )));
            assert_eq!(
                opened["after"],
                json!([
                    {
                        "kind": "start",
                        "feature": "tab.open",
                        "target": { "kind": "connection", "connection": "c-local" },
                        "args": {
                            "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "recent", "view": true },
                            "section": "definition",
                        },
                    },
                ])
            );
        }

        #[test]
        fn from_go_to_on_a_collection_tab_asks_to_pick_a_view_a_collection_has_no_definition_section() {
            let context =
                manage_context("manage.definition", vec![collection_tab(1, "orders", false)], Some(Target::App));
            let read = decided(plan(&context, &Answers::new()));
            assert_match(
                &read,
                &json!({ "kind": "read", "need": { "key": "collections", "read": "tree.list-collections" } }),
            );
            let collections = json!({
                "buckets": [],
                "entries": [
                    { "name": "orders", "kind": "collection", "system": false },
                    { "name": "recent", "kind": "view", "system": false },
                ],
            });
            let mut answers = Answers::new();
            answers.insert("collections".to_owned(), collections);
            let pick = question_of(&decided(plan(&context, &answers)));
            assert_match(&pick["fields"][0], &json!({ "key": "collection", "choices": [{ "value": "recent" }] }));
        }
    }
}
