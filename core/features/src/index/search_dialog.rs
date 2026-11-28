//! Ported from `src/features/index/search-dialog.ts`
//! Feature: index.search-dialog
//!
//! The dialog where a search index is named and defined: the definition as text, with a form above it that follows
//! what is typed and rewrites the parts of it that it shows. `index.create-search` and `index.edit-search` ask through
//! it. The text typed is read by `query.parse` in the window and arrives here as `ParsedText`.

use crate::index::change_plan::stable;
use crate::index::search_checks::default_search_name;
use crate::index::search_form::{
    VectorForm, dynamic_definition, static_definition, vector_form, with_field_mapped, with_vector_form,
};
use crate::index::text;
use crate::index::types::{
    JsonDocument, ParsedText, SampledField, SearchIndexList, SearchIndexType, TextInput, as_document, input_of,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField};
use serde::{Deserialize, Serialize};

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

#[cfg(test)]
mod tests {
    mod index_search_dialog {
        use super::super::*;
        use crate::connection::testing::{assert_json, from_json};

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
            assert_json(
                &typed_definition(&state),
                &json!({ "fields": [{ "type": "vector", "path": "embedding", "numDimensions": 1536, "similarity": "cosine" }] }),
            );
        }

        #[test]
        fn adds_title_to_the_fields_when_ticked_and_keeps_dynamic_true() {
            let state = with_field_ticked(&opened(None), "title", true);
            assert_json(
                &typed_definition(&state),
                &json!({ "mappings": { "dynamic": true, "fields": { "title": { "type": "string" } } } }),
            );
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
            assert_eq!(
                typed_definition(&state).map(|typed| vector_form(typed).quantization),
                Some("scalar".to_owned())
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
        fn keeps_the_type_when_editing() {
            let editing: EditedSearchIndex = from_json(
                json!({ "name": "titles", "type": "search", "definition": { "mappings": { "dynamic": true } } }),
            );
            let state = opened(Some(editing));
            assert_eq!(switched_type(&state, SearchIndexType::VectorSearch), state);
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
