//! Ported from `src/features/index/search-dialog.ts`
//! Feature: index.search-dialog
//!
//! The dialog where a search index is named and defined: the definition as text, with a form above it that follows
//! what is typed and rewrites the parts of it that it shows. `index.create-search` and `index.edit-search` ask through
//! it. The text typed is read by `query.parse` in the window and arrives here as `ParsedText`.

use crate::index::change_plan::stable;
use crate::index::command::{SearchCommandInput, search_index_command};
use crate::index::search_checks::default_search_name;
use crate::index::search_form::{
    QUANTIZATIONS, SIMILARITIES, VectorForm, dynamic_definition, mapped_paths, search_field_types, static_definition,
    vector_form, with_field_mapped, with_vector_form,
};
use crate::index::search_summary::mapped_fields;
use crate::index::text;
use crate::index::types::{
    JsonDocument, ParsedText, SampledField, SearchIndexList, SearchIndexType, TextInput, as_document, input_of,
};
use datardo_shared::js::{js_trim, math_round};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField};
use serde::{Deserialize, Serialize};

/// The BSON types of the fields `$vectorSearch` can pre-filter on.
const FILTER_TYPES: [&str; 9] = ["string", "int", "long", "double", "decimal", "bool", "date", "objectId", "binData"];

/// The index being edited: its name and type cannot change.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct EditedSearchIndex {
    /// Its name.
    pub name: String,
    /// Its type.
    #[serde(rename = "type")]
    pub type_: SearchIndexType,
    /// Its definition.
    pub definition: JsonDocument,
}

/// What was written for each type, put back when switching to it again.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct KeptDefinitions {
    /// What was written for a search index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<TextInput>,
    /// What was written for a vector search index.
    #[serde(default, rename = "vectorSearch", skip_serializing_if = "Option::is_none")]
    pub vector_search: Option<TextInput>,
}

impl KeptDefinitions {
    /// What was written for the type.
    #[must_use]
    pub fn get(&self, type_: SearchIndexType) -> Option<&TextInput> {
        match type_ {
            SearchIndexType::Search => self.search.as_ref(),
            SearchIndexType::VectorSearch => self.vector_search.as_ref(),
        }
    }

    /// These, with `input` kept for the type.
    #[must_use]
    pub fn with(&self, type_: SearchIndexType, input: TextInput) -> Self {
        let mut kept = self.clone();
        match type_ {
            SearchIndexType::Search => kept.search = Some(input),
            SearchIndexType::VectorSearch => kept.vector_search = Some(input),
        }
        kept
    }
}

/// What the search index dialog holds.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchDialogState {
    /// The collection.
    pub collection: String,
    /// The index being edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<EditedSearchIndex>,
    /// The name typed.
    pub name: String,
    /// The type.
    #[serde(rename = "type")]
    pub type_: SearchIndexType,
    /// The definition typed.
    pub definition: TextInput,
    /// What was written for the other type, put back when switching to it again.
    pub kept: KeptDefinitions,
    /// The sampled fields; `None` before the sample has arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<SampledField>>,
    /// Whether the user typed the dimensions: until then they follow the longest sampled array of the path.
    pub dimensions_typed: bool,
    /// The search indexes of the collection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_indexes: Option<SearchIndexList>,
    /// Whether the main button's work is running.
    pub busy: bool,
    /// The error of the last attempt, or of a change through the form while the definition does not parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn shown(definition: JsonDocument) -> TextInput {
    let value = Json::Object(definition);
    input_of(&mongosh_value(&value, WHOLE_VALUE), value)
}

/// The arrays of numbers among the sampled fields.
#[must_use]
pub fn vector_paths(fields: Option<&[SampledField]>) -> Vec<&SampledField> {
    fields.unwrap_or_default().iter().filter(|field| field.vector.is_some()).collect()
}

/// Feature: index.search-dialog — the template of a type: dynamic mapping, or a vector field on the first array found.
#[must_use]
pub fn template(type_: SearchIndexType, fields: Option<&[SampledField]>) -> JsonDocument {
    if type_ == SearchIndexType::Search {
        return dynamic_definition();
    }
    let first = vector_paths(fields).into_iter().next();
    with_vector_form(
        &JsonDocument::new(),
        &VectorForm {
            path: first.map(|field| field.path.clone()).unwrap_or_default(),
            num_dimensions: first.and_then(|field| field.vector).map(|vector| vector.max),
            similarity: "cosine".to_owned(),
            quantization: "none".to_owned(),
            filters: Vec::new(),
        },
    )
}

/// What the dialog is opened with.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SearchDialogStart {
    /// The collection.
    pub collection: String,
    /// The index to edit.
    pub editing: Option<EditedSearchIndex>,
    /// The sampled fields, when they have arrived.
    pub fields: Option<Vec<SampledField>>,
    /// The search indexes of the collection, when they were read.
    pub search_indexes: Option<SearchIndexList>,
}

/// Feature: index.search-dialog — the dialog to create a search index, or to change the definition of one.
#[must_use]
pub fn open_search_dialog(start: SearchDialogStart) -> SearchDialogState {
    let SearchDialogStart { collection, editing, fields, search_indexes } = start;
    let type_ = editing.as_ref().map_or(SearchIndexType::Search, |editing| editing.type_);
    let definition = match &editing {
        Some(editing) => editing.definition.clone(),
        None => template(type_, fields.as_deref()),
    };
    SearchDialogState {
        collection,
        name: editing.as_ref().map(|editing| editing.name.clone()).unwrap_or_default(),
        editing,
        type_,
        definition: shown(definition),
        kept: KeptDefinitions::default(),
        fields,
        dimensions_typed: false,
        search_indexes,
        busy: false,
        error: None,
    }
}

/// The sampled fields arrived: a new vector index without a path takes the first array of numbers found.
#[must_use]
pub fn with_fields(state: &SearchDialogState, fields: Vec<SampledField>) -> SearchDialogState {
    let untouched = state.editing.is_none()
        && typed_definition(state).is_some_and(|typed| {
            stable(&Json::Object(typed.clone())) == stable(&Json::Object(template(state.type_, None)))
        });
    let mut next = SearchDialogState { fields: Some(fields), ..state.clone() };
    if untouched {
        next.definition = shown(template(state.type_, next.fields.as_deref()));
    }
    next
}

/// Feature: index.search-dialog — the other type: what was written for each is kept and put back.
#[must_use]
pub fn switched_type(state: &SearchDialogState, type_: SearchIndexType) -> SearchDialogState {
    if state.editing.is_some() || type_ == state.type_ {
        return state.clone();
    }
    let definition = match state.kept.get(type_) {
        Some(kept) => kept.clone(),
        None => shown(template(type_, state.fields.as_deref())),
    };
    SearchDialogState {
        type_,
        definition,
        kept: state.kept.with(state.type_, state.definition.clone()),
        error: None,
        ..state.clone()
    }
}

/// What was typed in **Definition**, as `query.parse` read it.
#[must_use]
pub fn with_definition_typed(state: &SearchDialogState, definition: TextInput) -> SearchDialogState {
    SearchDialogState { definition, error: None, ..state.clone() }
}

/// The definition typed when it is an object, the form can then change it.
#[must_use]
pub fn typed_definition(state: &SearchDialogState) -> Option<&JsonDocument> {
    match &state.definition.parsed {
        ParsedText::Value { value } => as_document(value),
        _ => None,
    }
}

/// Feature: index.search-dialog — a change through the form, written into the definition; while the definition does
/// not parse it changes nothing and says *Fix the definition before changing it with the form: …*.
#[must_use]
pub fn changed_by_form(
    state: &SearchDialogState,
    change: impl FnOnce(&JsonDocument) -> JsonDocument,
) -> SearchDialogState {
    let Some(definition) = typed_definition(state) else {
        let message = match &state.definition.parsed {
            ParsedText::Invalid { message } => message.as_str(),
            _ => text::search::NOT_AN_OBJECT,
        };
        return SearchDialogState { error: Some(text::search_dialog::fix_first(message)), ..state.clone() };
    };
    with_definition_typed(state, shown(change(definition)))
}

/// The choice of **Dynamic mapping** or **Static mappings**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MappingChoice {
    /// **Dynamic mapping**.
    Dynamic,
    /// **Static mappings**.
    Static,
}

/// **Dynamic mapping** or **Static mappings**: the definition replaced with the template.
#[must_use]
pub fn with_mapping(state: &SearchDialogState, mapping: MappingChoice) -> SearchDialogState {
    changed_by_form(state, |_| match mapping {
        MappingChoice::Dynamic => dynamic_definition(),
        MappingChoice::Static => static_definition(state.fields.as_deref().unwrap_or_default()),
    })
}

/// A box of **Fields** ticked or unticked.
#[must_use]
pub fn with_field_ticked(state: &SearchDialogState, path: &str, on: bool) -> SearchDialogState {
    changed_by_form(state, |definition| {
        with_field_mapped(definition, path, on, state.fields.as_deref().unwrap_or_default())
    })
}

/// A change of the vector part of the form: what it sets, the rest as it is.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorFormChange {
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The dimensions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_dimensions: Option<f64>,
    /// The similarity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similarity: Option<String>,
    /// The quantization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantization: Option<String>,
    /// The filter fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<String>>,
}

impl VectorFormChange {
    /// The form with this change.
    #[must_use]
    pub fn applied(&self, form: VectorForm) -> VectorForm {
        VectorForm {
            path: self.path.clone().unwrap_or(form.path),
            num_dimensions: self.num_dimensions.or(form.num_dimensions),
            similarity: self.similarity.clone().unwrap_or(form.similarity),
            quantization: self.quantization.clone().unwrap_or(form.quantization),
            filters: self.filters.clone().unwrap_or(form.filters),
        }
    }
}

/// The vector part of the form changed; a new path takes its dimensions until the user typed some. `dimensions_typed`
/// is, when `None`, whether they were typed before or by this change.
#[must_use]
pub fn with_vector(
    state: &SearchDialogState,
    change: &VectorFormChange,
    dimensions_typed: Option<bool>,
) -> SearchDialogState {
    let dimensions_typed = dimensions_typed.unwrap_or(state.dimensions_typed || change.num_dimensions.is_some());
    let next = changed_by_form(state, |definition| {
        let form = change.applied(vector_form(definition));
        let seen = vector_paths(state.fields.as_deref())
            .into_iter()
            .find(|field| field.path == form.path)
            .and_then(|field| field.vector);
        match seen {
            Some(seen) if !dimensions_typed && change.path.is_some() => {
                with_vector_form(definition, &VectorForm { num_dimensions: Some(seen.max), ..form })
            }
            _ => with_vector_form(definition, &form),
        }
    });
    if next.error.is_none() { SearchDialogState { dimensions_typed, ..next } } else { next }
}

/// The name an empty **Name** gets.
#[must_use]
pub fn search_name(state: &SearchDialogState) -> String {
    let name = js_trim(&state.name);
    if name.is_empty() { default_search_name(state.type_).to_owned() } else { name.to_owned() }
}

fn vector_notes(state: &SearchDialogState, definition: &JsonDocument) -> Vec<String> {
    let form = vector_form(definition);
    let field = state.fields.as_deref().unwrap_or_default().iter().find(|each| each.path == form.path);
    let Some(field) = field.filter(|_| !form.path.is_empty()) else {
        return Vec::new();
    };
    let Some(vector) = field.vector else {
        return vec![text::search_dialog::not_vector(&form.path)];
    };
    let Some(typed) = form.num_dimensions else {
        return Vec::new();
    };
    if vector.min == vector.max && typed == vector.max {
        return Vec::new();
    }
    vec![text::search_dialog::other_length(
        &form.path,
        &text::search_dialog::seen_lengths(vector.min, vector.max),
        typed,
    )]
}

fn nothing_mapped(definition: &JsonDocument) -> bool {
    definition.get("mappings").and_then(as_document).is_some_and(|mappings| {
        mappings.get("dynamic") != Some(&Json::Bool(true)) && mapped_fields(definition).is_none()
    })
}

/// Whether the definition typed differs from the one of the index being edited.
#[must_use]
pub fn has_changes(state: &SearchDialogState) -> bool {
    let (Some(editing), Some(definition)) = (&state.editing, typed_definition(state)) else {
        return true;
    };
    stable(&Json::Object(definition.clone())) != stable(&Json::Object(editing.definition.clone()))
}

/// Feature: index.search-dialog — the notes, which warn without refusing.
#[must_use]
pub fn search_dialog_notes(state: &SearchDialogState) -> Vec<String> {
    let mut notes = Vec::new();
    let name = search_name(state);
    if state.editing.is_none()
        && let Some(SearchIndexList::Indexes { indexes }) = &state.search_indexes
        && indexes.iter().any(|index| index.name == name)
    {
        notes.push(text::search_dialog::name_taken(&name));
    }
    let definition = typed_definition(state);
    if let Some(definition) = definition {
        if state.type_ == SearchIndexType::VectorSearch {
            notes.extend(vector_notes(state, definition));
        }
        if state.type_ == SearchIndexType::Search && nothing_mapped(definition) {
            notes.push(text::search_dialog::NO_FIELD_MAPPED.to_owned());
        }
    }
    if state.editing.is_some() {
        notes.push(
            if has_changes(state) { text::search_dialog::REBUILT } else { text::search_dialog::NO_CHANGES }.to_owned(),
        );
    }
    notes
}

fn text_field(key: &str, label: &str, default: String, placeholder: Option<&str>) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(default),
        placeholder: placeholder.map(str::to_owned),
        secret: None,
        selection: None,
        rules: None,
    })
}

fn choice(value: SearchIndexType, label: &str) -> Choice {
    Choice { value: value.as_str().to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// The question `index.create-search` and `index.edit-search` ask, drawn by the window from `about` (the collection and
/// the index being edited, `index.search-dialog@dialog`); a generic form shows its fields.
#[must_use]
pub fn search_dialog_question(
    title: &str,
    button: &str,
    editing: Option<&EditedSearchIndex>,
    about: Option<&JsonObject>,
) -> Question {
    let mut shown_about = about.cloned().unwrap_or_default();
    if let Some(editing) = editing {
        shown_about.insert("editing".to_owned(), to_json(editing));
    }
    let definition = editing.map_or_else(dynamic_definition, |editing| editing.definition.clone());
    Question {
        title: title.to_owned(),
        text: None,
        button: button.to_owned(),
        fields: vec![
            text_field(
                "name",
                text::search_dialog::NAME,
                editing.map(|editing| editing.name.clone()).unwrap_or_default(),
                Some(default_search_name(SearchIndexType::Search)),
            ),
            Field::PickOne(PickOne {
                key: "type".to_owned(),
                label: text::search_dialog::TYPE.to_owned(),
                choices: vec![
                    choice(SearchIndexType::Search, text::search_dialog::type_labels::SEARCH),
                    choice(SearchIndexType::VectorSearch, text::search_dialog::type_labels::VECTOR_SEARCH),
                ],
                default: Some(editing.map_or(SearchIndexType::Search, |editing| editing.type_).as_str().to_owned()),
            }),
            text_field(
                "definition",
                text::search_dialog::DEFINITION,
                mongosh_value(&Json::Object(definition), WHOLE_VALUE),
                None,
            ),
        ],
        element: Some("index.search-dialog@dialog".to_owned()),
        about: Some(Json::Object(shown_about)),
        key: None,
    }
}

/// What the dialog answers when its main button is pressed: the name, the type and the definition read.
#[must_use]
pub fn search_dialog_answers(state: &SearchDialogState) -> JsonObject {
    let mut answers = JsonObject::new();
    answers.insert("name".to_owned(), Json::from(js_trim(&state.name)));
    answers.insert("type".to_owned(), Json::from(state.type_.as_str()));
    answers.insert("definition".to_owned(), to_json(&state.definition.parsed));
    answers
}

/// A box of **Fields** or **Filter fields**.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchFieldRow {
    /// The path.
    pub path: String,
    /// Whether it is ticked.
    pub ticked: bool,
    /// The search types it would get, for **Fields**.
    pub types: Vec<String>,
    /// Its tooltip.
    pub tooltip: String,
    /// Whether it can be ticked.
    pub enabled: bool,
}

/// An array of numbers **Path** suggests, with its length.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct VectorPath {
    /// The path.
    pub path: String,
    /// Its label: `1536 numbers`.
    pub label: String,
}

/// The **Name** of the dialog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchNameView {
    /// The name typed.
    pub value: String,
    /// What it shows while empty.
    pub placeholder: String,
    /// Whether it cannot change.
    pub locked: bool,
    /// Why it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// The **Type** of the dialog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchTypeView {
    /// The type.
    pub value: SearchIndexType,
    /// Whether it cannot change.
    pub locked: bool,
}

/// The vector part of the dialog: the form, the arrays **Path** suggests and the rows of **Filter fields**.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchVectorView {
    /// The form.
    #[serde(flatten)]
    pub form: VectorForm,
    /// The arrays of numbers sampled.
    pub paths: Vec<VectorPath>,
    /// The rows of **Filter fields**.
    pub filter_rows: Vec<SearchFieldRow>,
}

/// The main button of the dialog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SearchDialogButton {
    /// Its label.
    pub label: String,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// What the search index dialog shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchDialogView {
    /// The title.
    pub title: String,
    /// **Name**.
    pub name: SearchNameView,
    /// **Type**.
    #[serde(rename = "type")]
    pub type_: SearchTypeView,
    /// The rows of **Fields**.
    pub fields: Vec<SearchFieldRow>,
    /// What the list of fields says when it is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields_empty: Option<String>,
    /// The vector part, for a vector search index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<SearchVectorView>,
    /// The similarities to choose from.
    pub similarities: Vec<String>,
    /// The quantizations to choose from.
    pub quantizations: Vec<String>,
    /// The definition as typed.
    pub definition: String,
    /// The command, to copy.
    pub command: String,
    /// The notes.
    pub notes: Vec<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The main button.
    pub button: SearchDialogButton,
}

fn field_row(field: Option<&SampledField>, path: &str, ticked: bool, enabled: bool) -> SearchFieldRow {
    let types = search_field_types(field);
    let tooltip = match field {
        None => text::search_dialog::NOT_SAMPLED.to_owned(),
        Some(field) => {
            let sampled: Vec<&str> = field.types.iter().map(String::as_str).collect();
            text::search_dialog::sampled(&sampled, math_round(field.ratio.unwrap_or(1.0) * 100.0))
        }
    };
    SearchFieldRow { path: path.to_owned(), ticked, types, tooltip, enabled }
}

/// The rows of **Fields**: the sampled fields that can be indexed, then those mapped and not sampled.
#[must_use]
pub fn search_field_rows(state: &SearchDialogState, definition: Option<&JsonDocument>) -> Vec<SearchFieldRow> {
    let mapped = definition.map(mapped_paths).unwrap_or_default();
    let sampled: Vec<&SampledField> = state
        .fields
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|field| !search_field_types(Some(field)).is_empty())
        .collect();
    let enabled = definition.is_some();
    let mut rows: Vec<SearchFieldRow> = sampled
        .iter()
        .map(|field| field_row(Some(field), &field.path, mapped.contains(&field.path), enabled))
        .collect();
    rows.extend(
        mapped
            .iter()
            .filter(|path| !sampled.iter().any(|field| &field.path == *path))
            .map(|path| field_row(None, path, true, enabled)),
    );
    rows
}

/// The rows of **Filter fields**: the sampled fields of a type that can be filtered on, not vectors.
#[must_use]
pub fn filter_rows(state: &SearchDialogState, form: &VectorForm, enabled: bool) -> Vec<SearchFieldRow> {
    let sampled: Vec<&SampledField> = state
        .fields
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|field| {
            field.vector.is_none() && field.types.iter().any(|type_| FILTER_TYPES.contains(&type_.as_str()))
        })
        .collect();
    let mut rows: Vec<SearchFieldRow> = sampled
        .iter()
        .map(|field| field_row(Some(field), &field.path, form.filters.contains(&field.path), enabled))
        .collect();
    rows.extend(
        form.filters
            .iter()
            .filter(|path| !sampled.iter().any(|field| &field.path == *path))
            .map(|path| field_row(None, path, true, enabled)),
    );
    rows
}

fn vector_part(state: &SearchDialogState, definition: Option<&JsonDocument>) -> SearchVectorView {
    let form = vector_form(definition.unwrap_or(&JsonDocument::new()));
    let paths = vector_paths(state.fields.as_deref())
        .into_iter()
        .map(|field| VectorPath {
            path: field.path.clone(),
            label: text::search_dialog::numbers(
                field.vector.map_or(0.0, |vector| vector.min),
                field.vector.map_or(0.0, |vector| vector.max),
            ),
        })
        .collect();
    let filter_rows = filter_rows(state, &form, definition.is_some());
    SearchVectorView { form, paths, filter_rows }
}

/// Feature: index.search-dialog — what the dialog shows for its state.
#[must_use]
pub fn view(state: &SearchDialogState) -> SearchDialogView {
    let definition = typed_definition(state);
    let editing = state.editing.is_some();
    let search = state.type_ == SearchIndexType::Search;
    let fields = if search { search_field_rows(state, definition) } else { Vec::new() };
    let fields_empty = if state.fields.is_none() {
        Some(text::search_dialog::SAMPLING)
    } else if fields.is_empty() {
        Some(text::search_dialog::NO_FIELD_TO_LIST)
    } else {
        None
    };
    let label = match (editing, state.busy) {
        (true, true) => text::search_dialog::SAVING,
        (true, false) => text::search_dialog::SAVE,
        (false, true) => text::search_dialog::CREATING,
        (false, false) => text::search_dialog::CREATE,
    };
    SearchDialogView {
        title: if editing {
            text::search_dialog::edit_title(&state.name)
        } else {
            text::search_dialog::create_title(&state.collection)
        },
        name: SearchNameView {
            value: state.name.clone(),
            placeholder: default_search_name(state.type_).to_owned(),
            locked: editing,
            hint: editing.then(|| text::search_dialog::NAME_LOCKED.to_owned()),
        },
        type_: SearchTypeView { value: state.type_, locked: editing },
        fields_empty: fields_empty.filter(|_| search).map(str::to_owned),
        fields,
        vector: (state.type_ == SearchIndexType::VectorSearch).then(|| vector_part(state, definition)),
        similarities: SIMILARITIES.iter().map(|each| (*each).to_owned()).collect(),
        quantizations: QUANTIZATIONS.iter().map(|each| (*each).to_owned()).collect(),
        definition: state.definition.text.clone(),
        command: search_index_command(
            &state.collection,
            &SearchCommandInput {
                name: search_name(state),
                type_: state.type_,
                definition: definition.cloned().unwrap_or_default(),
                update: editing,
            },
        ),
        notes: search_dialog_notes(state),
        error: state.error.clone(),
        button: SearchDialogButton { label: label.to_owned(), enabled: !state.busy && has_changes(state) },
    }
}

#[cfg(test)]
mod tests {
    mod index_search_dialog {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, from_json};
        use crate::index::types::VectorLengths;
        use datardo_shared::js::json_text;
        use serde_json::json;

        fn fields() -> Vec<SampledField> {
            from_json(json!([
                { "path": "title", "types": ["string"], "ratio": 0.87 },
                { "path": "embedding", "types": ["array"], "vector": { "min": 1536, "max": 1536 } },
            ]))
        }

        fn typed(definition: Json) -> TextInput {
            input_of(&json_text(&definition), definition)
        }

        fn opened(editing: Option<EditedSearchIndex>) -> SearchDialogState {
            open_search_dialog(SearchDialogStart {
                collection: "movies".to_owned(),
                editing,
                fields: Some(fields()),
                search_indexes: None,
            })
        }

        #[test]
        fn fills_a_new_vector_index_with_the_path_embedding_and_its_1536_dimensions() {
            let state = switched_type(&opened(None), SearchIndexType::VectorSearch);
            let shown = view(&state);
            let vector = shown.vector.clone().unwrap();
            assert_eq!(vector.form.path, "embedding");
            assert_eq!(vector.form.num_dimensions, Some(1536.0));
            assert_json(&vector.paths, &json!([{ "path": "embedding", "label": "1536 numbers" }]));
            assert_json(
                &typed_definition(&state),
                &json!({ "fields": [{ "type": "vector", "path": "embedding", "numDimensions": 1536, "similarity": "cosine" }] }),
            );
            assert_eq!(
                shown.definition,
                "{ fields: [{ type: \"vector\", path: \"embedding\", numDimensions: 1536, similarity: \"cosine\" }] }"
            );
        }

        #[test]
        fn adds_title_to_the_fields_when_ticked_and_keeps_dynamic_true() {
            let state = with_field_ticked(&opened(None), "title", true);
            assert_json(
                &typed_definition(&state),
                &json!({ "mappings": { "dynamic": true, "fields": { "title": { "type": "string" } } } }),
            );
            let shown = view(&state);
            let row = shown.fields.iter().find(|each| each.path == "title");
            assert_match(&row, &json!({ "ticked": true, "tooltip": "string · in 87% of the documents sampled" }));
        }

        #[test]
        fn sets_quantization_to_scalar_when_it_is_typed_into_the_vector_field() {
            let vector = json!({
                "type": "vector",
                "path": "embedding",
                "numDimensions": 1536,
                "similarity": "cosine",
                "quantization": "scalar",
            });
            let state = with_definition_typed(
                &switched_type(&opened(None), SearchIndexType::VectorSearch),
                typed(json!({ "fields": [vector] })),
            );
            assert_eq!(view(&state).vector.map(|vector| vector.form.quantization), Some("scalar".to_owned()));
        }

        #[test]
        fn notes_vectors_of_another_length_and_still_lets_the_index_be_saved() {
            let state = with_vector(
                &switched_type(&opened(None), SearchIndexType::VectorSearch),
                &VectorFormChange { num_dimensions: Some(768.0), ..VectorFormChange::default() },
                None,
            );
            assert_eq!(
                search_dialog_notes(&state),
                [
                    "The vectors of embedding in the documents sampled have 1536 numbers, not 768: documents whose vector has another length aren't indexed."
                ]
            );
            assert_json(&view(&state).button, &json!({ "label": "Create search index", "enabled": true }));
            let ranged = SearchDialogState {
                fields: Some(vec![SampledField {
                    path: "embedding".to_owned(),
                    types: vec!["array".to_owned()],
                    ratio: None,
                    vector: Some(VectorLengths { min: 384.0, max: 1536.0 }),
                }]),
                ..state
            };
            assert!(search_dialog_notes(&ranged)[0].contains("have 384 to 1536 numbers, not 768"));
        }

        #[test]
        fn notes_that_nothing_is_mapped_for_mappings_dynamic_false() {
            let state = with_definition_typed(&opened(None), typed(json!({ "mappings": { "dynamic": false } })));
            assert_eq!(
                search_dialog_notes(&state),
                ["No field is mapped: the index would find nothing. Turn on the dynamic mapping or tick some fields."]
            );
        }

        #[test]
        fn shows_the_search_definition_as_it_was_typed_after_switching_to_vector_search_and_back() {
            let custom =
                typed(json!({ "mappings": { "dynamic": false, "fields": { "title": { "type": "string" } } } }));
            let state = with_definition_typed(&opened(None), custom.clone());
            let back = switched_type(&switched_type(&state, SearchIndexType::VectorSearch), SearchIndexType::Search);
            assert_eq!(back.definition, custom);
        }

        #[test]
        fn fixes_the_name_and_the_type_when_editing_and_enables_save_changes_once_the_definition_differs() {
            let editing: EditedSearchIndex = from_json(
                json!({ "name": "titles", "type": "search", "definition": { "mappings": { "dynamic": true } } }),
            );
            let state = opened(Some(editing));
            let shown = view(&state);
            assert_eq!(shown.title, "Edit search index · titles");
            assert!(shown.name.locked && shown.type_.locked);
            assert_eq!(switched_type(&state, SearchIndexType::VectorSearch), state);
            assert_json(&shown.button, &json!({ "label": "Save changes", "enabled": false }));
            assert_eq!(shown.notes, ["No changes yet."]);
            let changed = with_definition_typed(&state, typed(json!({ "mappings": { "dynamic": false } })));
            assert!(view(&changed).button.enabled);
            assert_eq!(
                view(&changed).command,
                "db.getCollection(\"movies\").updateSearchIndex(\"titles\", { mappings: { dynamic: false } })"
            );
        }

        // From `test/unit/index/window.test.ts`.

        #[test]
        fn is_asked_with_the_collection_and_the_index_being_changed() {
            use crate::index::parts::dialog_question::search_dialog_about_of;
            let where_ = json!({ "connection": "c-local", "database": "shop", "collection": "orders" });
            let editing: EditedSearchIndex = from_json(
                json!({ "name": "titles", "type": "search", "definition": { "mappings": { "dynamic": true } } }),
            );
            let about: JsonObject = from_json(where_.clone());
            let question = search_dialog_question("t", "b", Some(&editing), Some(&about));
            assert_eq!(question.element.as_deref(), Some("index.search-dialog@dialog"));
            let mut expected = where_;
            expected["editing"] = to_json(&editing);
            assert_json(&search_dialog_about_of(&question), &expected);
            assert!(search_dialog_about_of(&search_dialog_question("t", "b", None, None)).is_none());
        }
    }
}
