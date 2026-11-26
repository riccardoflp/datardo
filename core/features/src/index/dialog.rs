//! Ported from `src/features/index/dialog.ts`
//! Feature: index.dialog
//!
//! The dialog where an index is defined, as a form or as the keys and options `createIndex` takes, with the command and
//! what saving takes shown while editing. `index.create`, `index.duplicate` and `index.edit` ask through it. The texts
//! typed in mongosh syntax are held with what `query.parse` read of them (`TextInput`).

use crate::index::change_plan::{
    IndexChange, TtlUnit, editable_definition, generated_name, index_change, index_name, normalized, ttl_parts,
    ttl_seconds,
};
use crate::index::command::index_command;
use crate::index::text;
use crate::index::types::{
    IndexDefinition, IndexList, JsonDocument, ParsedText, TextInput, as_document, empty_input, input_of, json_text_of,
};
use crate::index::wildcard_checks::wildcard_warnings;
use datardo_shared::js::{is_integer, js_entries, js_number_text, js_trim, json_text, string_to_number};
use datardo_shared::json::{Json, JsonObject, js_number};
use datardo_shared::mongosh_value::{WHOLE_VALUE, mongosh_value};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The directions and index types a field of the form takes, in the order of its list.
pub const FIELD_TYPES: [&str; 6] = ["1", "-1", "text", "2dsphere", "2d", "hashed"];

/// From this many documents, creating an index says that the build takes a while.
pub const LARGE_COLLECTION: f64 = 100_000.0;

/// The options with a control of their own in the form; the others go to **More options**.
const FORM_OPTIONS: [&str; 9] = [
    "name",
    "unique",
    "sparse",
    "hidden",
    "expireAfterSeconds",
    "partialFilterExpression",
    "collation",
    "weights",
    "default_language",
];

/// A row of **Fields**: the path, its direction or type, and the weight of a `text` field, as typed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FieldRow {
    /// The path.
    pub field: String,
    /// Its direction or type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The weight of a `text` field.
    pub weight: String,
}

/// An option of the form that is ticked and has a value typed in mongosh syntax.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TickedInput {
    /// Whether it is ticked.
    pub on: bool,
    /// What is typed.
    pub input: TextInput,
}

/// **TTL** of the form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TtlInput {
    /// Whether it is ticked.
    pub on: bool,
    /// The count, as typed.
    pub value: String,
    /// Its unit.
    pub unit: TtlUnit,
}

/// The **Form** of the dialog.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexForm {
    /// The rows of **Fields**.
    pub rows: Vec<FieldRow>,
    /// **Name**.
    pub name: String,
    /// **Unique**.
    pub unique: bool,
    /// **Sparse**.
    pub sparse: bool,
    /// **Hidden**.
    pub hidden: bool,
    /// **TTL**.
    pub ttl: TtlInput,
    /// **Partial**.
    pub partial: TickedInput,
    /// **Collation**.
    pub collation: TickedInput,
    /// **Language**.
    pub language: String,
    /// **More options**.
    pub more: TextInput,
}

/// The index being changed, as it is now.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Editing {
    /// Its name.
    pub name: String,
    /// Its definition.
    pub definition: IndexDefinition,
}

/// **Form** or **Text**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DialogMode {
    /// The form.
    Form,
    /// The keys and options as text.
    Text,
}

/// Everything the dialog is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct IndexDialogState {
    /// The collection.
    pub collection: String,
    /// The index being changed, as it is now; absent when creating one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<Editing>,
    /// The mode shown.
    pub mode: DialogMode,
    /// The form.
    pub form: IndexForm,
    /// **Keys** of **Text**.
    pub keys: TextInput,
    /// **Options** of **Text**.
    pub options: TextInput,
    /// The indexes and the documents of the collection (`index.list`), for the note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<IndexList>,
    /// The change is running.
    pub busy: bool,
    /// The error of the last attempt, or of a switch of mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What the dialog reads: a definition, or the message of what stops it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DefinitionRead {
    /// A definition.
    Definition {
        /// The definition.
        definition: IndexDefinition,
    },
    /// What stops it.
    Error {
        /// The message.
        message: String,
    },
}

fn empty_row() -> FieldRow {
    FieldRow { field: String::new(), type_: "1".to_owned(), weight: String::new() }
}

fn unticked() -> TickedInput {
    TickedInput { on: false, input: empty_input() }
}

/// An empty form, with one empty row.
#[must_use]
pub fn empty_form() -> IndexForm {
    IndexForm {
        rows: vec![empty_row()],
        name: String::new(),
        unique: false,
        sparse: false,
        hidden: false,
        ttl: TtlInput { on: false, value: String::new(), unit: TtlUnit::Days },
        partial: unticked(),
        collation: unticked(),
        language: String::new(),
        more: empty_input(),
    }
}

/// The input that shows a value in mongosh syntax.
fn shown(value: Json) -> TextInput {
    input_of(&mongosh_value(&value, WHOLE_VALUE), value)
}

fn shown_document(document: &JsonDocument) -> TextInput {
    shown(Json::Object(document.clone()))
}

fn ticked(value: Option<&Json>) -> TickedInput {
    match value.filter(|value| as_document(value).is_some()) {
        Some(value) => TickedInput { on: true, input: shown(value.clone()) },
        None => unticked(),
    }
}

fn text_weights(definition: &IndexDefinition) -> Option<&JsonDocument> {
    let weights = definition.options.get("weights").and_then(as_document)?;
    let usable = weights
        .iter()
        .all(|(field, weight)| definition.keys.get(field).and_then(Json::as_str) == Some("text") && weight.is_number());
    usable.then_some(weights)
}

/// What the form cannot show of the options: **More options**.
fn more_of(options: &JsonDocument, weights: Option<&JsonDocument>) -> JsonDocument {
    let mut more = JsonDocument::new();
    for (option, value) in js_entries(options) {
        let shown_by_form = FORM_OPTIONS.contains(&option.as_str())
            && match option.as_str() {
                "unique" | "sparse" | "hidden" => value.is_boolean(),
                "expireAfterSeconds" => value.is_number(),
                "partialFilterExpression" | "collation" => as_document(value).is_some(),
                "weights" => weights.is_some(),
                "name" | "default_language" => value.is_string(),
                _ => true,
            };
        if !shown_by_form {
            more.insert(option.clone(), value.clone());
        }
    }
    more
}

fn is_form_key(value: &Json) -> bool {
    value.is_string() || value.as_f64().is_some_and(|number| number == 1.0 || number == -1.0)
}

/// The form showing a definition; `None` when a key is neither `1`, `-1` nor text.
#[must_use]
pub fn form_of(definition: &IndexDefinition) -> Option<IndexForm> {
    let IndexDefinition { keys, options } = definition;
    let entries = js_entries(keys);
    if !entries.iter().all(|(_, value)| is_form_key(value)) {
        return None;
    }
    let weights = text_weights(definition);
    let parts = options.get("expireAfterSeconds").and_then(Json::as_f64).map(ttl_parts);
    let more = more_of(options, weights);
    let flag = |name: &str| options.get(name) == Some(&Json::Bool(true));
    let text_option = |name: &str| options.get(name).and_then(Json::as_str).unwrap_or("").to_owned();
    let rows = if entries.is_empty() {
        vec![empty_row()]
    } else {
        entries
            .iter()
            .map(|(field, type_)| FieldRow {
                field: (*field).clone(),
                type_: json_text_of(Some(type_)),
                weight: json_text_of(Some(
                    weights.and_then(|weights| weights.get(field.as_str())).unwrap_or(&Json::from("")),
                )),
            })
            .collect()
    };
    Some(IndexForm {
        rows,
        name: text_option("name"),
        unique: flag("unique"),
        sparse: flag("sparse"),
        hidden: flag("hidden"),
        ttl: TtlInput {
            on: parts.is_some(),
            value: parts.map(|parts| js_number_text(parts.value)).unwrap_or_default(),
            unit: parts.map_or(TtlUnit::Days, |parts| parts.unit),
        },
        partial: ticked(options.get("partialFilterExpression")),
        collation: ticked(options.get("collation")),
        language: text_option("default_language"),
        more: if more.is_empty() { empty_input() } else { shown_document(&more) },
    })
}

/// The **Text** inputs of a definition.
#[derive(Clone, PartialEq, Debug)]
pub struct TextInputs {
    /// **Keys**.
    pub keys: TextInput,
    /// **Options**.
    pub options: TextInput,
}

/// The **Text** inputs showing a definition.
#[must_use]
pub fn text_of(definition: &IndexDefinition) -> TextInputs {
    let input = |document: &JsonDocument| if document.is_empty() { empty_input() } else { shown_document(document) };
    TextInputs { keys: input(&definition.keys), options: input(&definition.options) }
}

/// An object of an input: `{}` when empty, or the message of a text that does not parse or is not an object.
fn object_of(input: &TextInput, name: &str) -> Result<JsonDocument, String> {
    match &input.parsed {
        ParsedText::Empty => Ok(JsonDocument::new()),
        ParsedText::Invalid { message } => Err(text::dialog::parse_error(name, message)),
        ParsedText::Value { value } => as_document(value).cloned().ok_or_else(|| text::dialog::not_object(name)),
    }
}

/// The keys and the weights of the rows of **Fields**.
struct RowKeys {
    keys: JsonDocument,
    weights: JsonDocument,
}

fn keys_of_rows(rows: &[FieldRow]) -> Result<RowKeys, String> {
    let mut keys = JsonDocument::new();
    let mut weights = JsonDocument::new();
    for row in rows {
        let field = js_trim(&row.field);
        if field.is_empty() {
            continue;
        }
        if keys.contains_key(field) {
            return Err(text::dialog::twice(field));
        }
        let key = if row.type_ == "1" || row.type_ == "-1" {
            js_number(string_to_number(&row.type_))
        } else {
            Json::from(row.type_.as_str())
        };
        keys.insert(field.to_owned(), key);
        if row.type_ == "text" && !js_trim(&row.weight).is_empty() {
            let weight = string_to_number(&row.weight);
            if !is_integer(weight) || weight < 1.0 {
                return Err(text::dialog::weight(field));
            }
            weights.insert(field.to_owned(), js_number(weight));
        }
    }
    if keys.is_empty() { Err(text::dialog::NO_FIELD.to_owned()) } else { Ok(RowKeys { keys, weights }) }
}

fn ticks(form: &IndexForm) -> Result<JsonDocument, String> {
    let ttl = string_to_number(&form.ttl.value);
    if form.ttl.on && (js_trim(&form.ttl.value).is_empty() || !is_integer(ttl) || ttl < 0.0) {
        return Err(text::dialog::TTL_WRONG.to_owned());
    }
    if form.partial.on && form.partial.input.parsed == ParsedText::Empty {
        return Err(text::dialog::PARTIAL_EMPTY.to_owned());
    }
    if form.collation.on && form.collation.input.parsed == ParsedText::Empty {
        return Err(text::dialog::COLLATION_EMPTY.to_owned());
    }
    let partial = if form.partial.on {
        object_of(&form.partial.input, text::dialog::inputs::PARTIAL)
    } else {
        Ok(JsonDocument::new())
    };
    let collation = if form.collation.on {
        object_of(&form.collation.input, text::dialog::inputs::COLLATION)
    } else {
        Ok(JsonDocument::new())
    };
    let (partial, collation) = (partial?, collation?);
    let mut options = JsonDocument::new();
    if form.ttl.on {
        options.insert("expireAfterSeconds".to_owned(), js_number(ttl_seconds(ttl, form.ttl.unit)));
    }
    if form.partial.on {
        options.insert("partialFilterExpression".to_owned(), Json::Object(partial));
    }
    if form.collation.on {
        options.insert("collation".to_owned(), Json::Object(collation));
    }
    Ok(options)
}

/// The definition the **Form** says, or what stops it.
#[must_use]
pub fn form_definition(form: &IndexForm) -> DefinitionRead {
    let read = || -> Result<IndexDefinition, String> {
        let fields = keys_of_rows(&form.rows);
        let more = object_of(&form.more, text::dialog::inputs::MORE);
        let (fields, mut options) = (fields?, more?);
        let ticked = ticks(form)?;
        let name = js_trim(&form.name);
        if !name.is_empty() {
            options.insert("name".to_owned(), Json::from(name));
        }
        for (flag, on) in [("unique", form.unique), ("sparse", form.sparse), ("hidden", form.hidden)] {
            if on {
                options.insert(flag.to_owned(), Json::Bool(true));
            }
        }
        options.extend(ticked);
        if !fields.weights.is_empty() {
            options.insert("weights".to_owned(), Json::Object(fields.weights));
        }
        let language = js_trim(&form.language);
        if !language.is_empty() {
            options.insert("default_language".to_owned(), Json::from(language));
        }
        Ok(IndexDefinition { keys: fields.keys, options })
    };
    match read() {
        Ok(definition) => DefinitionRead::Definition { definition },
        Err(message) => DefinitionRead::Error { message },
    }
}

/// The definition the **Text** says, or what stops it.
#[must_use]
pub fn text_definition(keys_input: &TextInput, options_input: &TextInput) -> DefinitionRead {
    let keys = object_of(keys_input, text::dialog::inputs::KEYS);
    let options = object_of(options_input, text::dialog::inputs::OPTIONS);
    match (keys, options) {
        (Err(message), _) | (Ok(_), Err(message)) => DefinitionRead::Error { message },
        (Ok(keys), Ok(_)) if keys.is_empty() => DefinitionRead::Error { message: text::dialog::NO_KEYS.to_owned() },
        (Ok(keys), Ok(options)) => DefinitionRead::Definition { definition: IndexDefinition { keys, options } },
    }
}

/// Feature: index.dialog — the definition the dialog says now, in the mode it shows.
#[must_use]
pub fn dialog_definition(state: &IndexDialogState) -> DefinitionRead {
    match state.mode {
        DialogMode::Form => form_definition(&state.form),
        DialogMode::Text => text_definition(&state.keys, &state.options),
    }
}

/// What the dialog is opened on.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DialogStart {
    /// The collection.
    pub collection: String,
    /// The definition shown.
    pub definition: Option<IndexDefinition>,
    /// The index being changed.
    pub editing: Option<Editing>,
    /// The indexes and the documents of the collection.
    pub list: Option<IndexList>,
}

/// The dialog opened on a definition: in **Text** when the form cannot show its keys.
#[must_use]
pub fn open_dialog(start: DialogStart) -> IndexDialogState {
    let definition = start
        .definition
        .clone()
        .or_else(|| start.editing.as_ref().map(|editing| editing.definition.clone()))
        .unwrap_or_default();
    let form = form_of(&definition);
    let inputs = text_of(&definition);
    IndexDialogState {
        collection: start.collection,
        editing: start.editing,
        mode: if form.is_none() { DialogMode::Text } else { DialogMode::Form },
        form: form.unwrap_or_else(empty_form),
        keys: inputs.keys,
        options: inputs.options,
        list: start.list,
        busy: false,
        error: None,
    }
}

/// Feature: index.dialog — the dialog switched to **Form** or **Text**; it stays where it is, with the error, when it
/// cannot.
#[must_use]
pub fn switched_mode(state: &IndexDialogState, mode: DialogMode) -> IndexDialogState {
    if mode == state.mode || state.busy {
        return state.clone();
    }
    let rest = IndexDialogState { error: None, ..state.clone() };
    if mode == DialogMode::Text {
        let inputs = match form_definition(&state.form) {
            DefinitionRead::Definition { definition } => text_of(&definition),
            DefinitionRead::Error { .. } => TextInputs { keys: empty_input(), options: empty_input() },
        };
        return IndexDialogState { mode, keys: inputs.keys, options: inputs.options, ..rest };
    }
    let empty = state.keys.parsed == ParsedText::Empty && state.options.parsed == ParsedText::Empty;
    let keys = object_of(&state.keys, text::dialog::inputs::KEYS);
    let options = object_of(&state.options, text::dialog::inputs::OPTIONS);
    let (keys, options) = match (keys, options) {
        (Err(error), _) | (Ok(_), Err(error)) => return IndexDialogState { error: Some(error), ..state.clone() },
        (Ok(keys), Ok(options)) => (keys, options),
    };
    let form = if empty { Some(empty_form()) } else { form_of(&IndexDefinition { keys, options }) };
    match form {
        None => IndexDialogState { error: Some(text::dialog::TEXT_ONLY.to_owned()), ..state.clone() },
        Some(form) => IndexDialogState { mode, form, ..rest },
    }
}

/// Typing the value of **TTL** ticks it; the unit stays when none is given.
#[must_use]
pub fn with_ttl_typed(form: &IndexForm, value: &str, unit: Option<TtlUnit>) -> IndexForm {
    IndexForm {
        ttl: TtlInput { on: true, value: value.to_owned(), unit: unit.unwrap_or(form.ttl.unit) },
        ..form.clone()
    }
}

/// The options of the form typed in mongosh syntax that a tick goes with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TickedOption {
    /// **Partial**.
    Partial,
    /// **Collation**.
    Collation,
}

/// Typing the filter of **Partial**, or the value of **Collation**, ticks it.
#[must_use]
pub fn with_typed(form: &IndexForm, option: TickedOption, input: TextInput) -> IndexForm {
    let ticked = TickedInput { on: true, input };
    match option {
        TickedOption::Partial => IndexForm { partial: ticked, ..form.clone() },
        TickedOption::Collation => IndexForm { collation: ticked, ..form.clone() },
    }
}

fn creating_note(state: &IndexDialogState, definition: &IndexDefinition) -> Option<String> {
    let indexes = state.list.as_ref().map(|list| list.indexes.as_slice()).unwrap_or_default();
    let name = index_name(definition);
    let keys = json_text(&Json::Object(definition.keys.clone()));
    let named = indexes.iter().find(|index| index.name == name);
    let same = indexes.iter().find(|index| {
        json_text(&Json::Object(editable_definition(&index.name, &index.key, &index.options).keys)) == keys
    });
    let documents = state.list.as_ref().and_then(|list| list.totals.documents).unwrap_or(0.0);
    if let Some(named) = named {
        return Some(text::dialog::named(&named.name));
    }
    if let Some(same) = same {
        return Some(text::dialog::same_keys(&same.name));
    }
    (documents >= LARGE_COLLECTION).then(|| text::dialog::large(&group_thousands(documents)))
}

/// Feature: index.dialog — the note: what creating meets, or what saving the change takes.
#[must_use]
pub fn dialog_note(state: &IndexDialogState, definition: &IndexDefinition) -> Option<String> {
    let Some(editing) = &state.editing else {
        return creating_note(state, definition);
    };
    Some(match index_change(&editing.definition, definition) {
        IndexChange::None => text::dialog::NO_CHANGES.to_owned(),
        IndexChange::Modify { .. } => text::dialog::IN_PLACE.to_owned(),
        IndexChange::Recreate { changed } => text::dialog::rebuild(&changed.join(", ")),
    })
}

/// What the dialog answers when its main button is pressed: the normalized keys and options, read.
#[must_use]
pub fn dialog_answers(state: &IndexDialogState) -> Option<JsonObject> {
    let DefinitionRead::Definition { definition } = dialog_definition(state) else {
        return None;
    };
    let IndexDefinition { keys, options } = normalized(&definition);
    let answers =
        json!({ "keys": { "kind": "value", "value": keys }, "options": { "kind": "value", "value": options } });
    answers.as_object().cloned()
}

/// The placeholder of **Name**: the name MongoDB would generate.
#[must_use]
pub fn name_placeholder(read: &DefinitionRead) -> String {
    match read {
        DefinitionRead::Definition { definition } => generated_name(&definition.keys),
        DefinitionRead::Error { .. } => text::dialog::NAME_PLACEHOLDER.to_owned(),
    }
}

/// The warnings of `index.wildcard-checks` for what the dialog says.
#[must_use]
pub fn dialog_warnings(read: &DefinitionRead) -> Vec<String> {
    match read {
        DefinitionRead::Definition { definition } => wildcard_warnings(definition),
        DefinitionRead::Error { .. } => Vec::new(),
    }
}

/// The command of `index.command` for what the dialog says; empty while it cannot be read.
#[must_use]
pub fn dialog_command(state: &IndexDialogState, read: &DefinitionRead) -> String {
    match read {
        DefinitionRead::Definition { definition } => index_command(&state.collection, definition),
        DefinitionRead::Error { .. } => String::new(),
    }
}

/// A choice of the list of directions and types.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TypeChoice {
    /// The value.
    pub value: String,
    /// What the list shows.
    pub label: String,
}

/// A row of **Fields** as drawn: the weight only for a `text` field.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FieldRowView {
    /// The row.
    #[serde(flatten)]
    pub row: FieldRow,
    /// The choices of its list.
    pub types: Vec<TypeChoice>,
    /// Whether it has a weight.
    pub weighted: bool,
}

/// **Cancel**, or **Close** with its tooltip while the change runs.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CancelButton {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// The main button.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MainButton {
    /// Its label.
    pub label: String,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// What the dialog shows, from the top.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexDialogView {
    /// The title.
    pub title: String,
    /// The mode.
    pub mode: DialogMode,
    /// The rows of **Fields**.
    pub rows: Vec<FieldRowView>,
    /// The placeholder of **Name**.
    pub name_placeholder: String,
    /// **Language** is shown only when a field is `text`.
    pub language: bool,
    /// The command.
    pub command: String,
    /// The warnings.
    pub warnings: Vec<String>,
    /// The note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether **Copy command** can be pressed.
    pub copy_enabled: bool,
    /// **Cancel**, or **Close** with its tooltip while the change runs.
    pub cancel: CancelButton,
    /// **Create index** or **Save changes**, **Creating…** or **Saving…** while it runs; `Ctrl+Enter` does the same.
    pub main: MainButton,
    /// The form cannot be changed while the change runs.
    pub locked: bool,
}

fn row_view(row: &FieldRow) -> FieldRowView {
    let mut values: Vec<&str> = FIELD_TYPES.to_vec();
    if !values.contains(&row.type_.as_str()) {
        values.push(&row.type_);
    }
    let types = values
        .into_iter()
        .map(|value| TypeChoice {
            value: value.to_owned(),
            label: text::dialog::type_label_of(value).unwrap_or(value).to_owned(),
        })
        .collect();
    FieldRowView { row: row.clone(), types, weighted: row.type_ == "text" }
}

/// Feature: index.dialog — what the dialog shows.
#[must_use]
pub fn view(state: &IndexDialogState) -> IndexDialogView {
    let read = dialog_definition(state);
    let note = match &read {
        DefinitionRead::Definition { definition } => dialog_note(state, definition),
        DefinitionRead::Error { .. } => None,
    };
    let editing = state.editing.as_ref();
    let unchanged = editing.is_some() && note.as_deref() == Some(text::dialog::NO_CHANGES);
    let idle = if editing.is_none() { text::create::BUTTON } else { text::edit::BUTTON };
    let busy = if editing.is_none() { text::dialog::CREATING } else { text::dialog::SAVING };
    IndexDialogView {
        title: editing
            .map_or_else(|| text::create::title(&state.collection), |editing| text::edit::title(&editing.name)),
        mode: state.mode,
        rows: state.form.rows.iter().map(row_view).collect(),
        name_placeholder: name_placeholder(&read),
        language: state.form.rows.iter().any(|row| row.type_ == "text"),
        command: dialog_command(state, &read),
        warnings: dialog_warnings(&read),
        note,
        error: state.error.clone(),
        copy_enabled: matches!(read, DefinitionRead::Definition { .. }),
        cancel: if state.busy {
            CancelButton { label: text::dialog::CLOSE.to_owned(), hint: Some(text::dialog::CLOSE_HINT.to_owned()) }
        } else {
            CancelButton { label: text::dialog::CANCEL.to_owned(), hint: None }
        },
        main: MainButton {
            label: (if state.busy { busy } else { idle }).to_owned(),
            enabled: !state.busy && !unchanged,
        },
        locked: state.busy,
    }
}

#[cfg(test)]
mod tests {
    mod index_dialog {
        use super::super::*;
        use crate::connection::testing::assert_json;
        use crate::index::parts::dialog_question::{DialogAbout, dialog_about_of, dialog_of_question, dialog_question};
        use crate::index::testing::recorded_list;
        use crate::index::types::IndexTotals;
        use datardo_shared::question::Question;

        fn with_rows(rows: &[(&str, &str, &str)]) -> IndexForm {
            IndexForm {
                rows: rows
                    .iter()
                    .map(|(field, type_, weight)| FieldRow {
                        field: (*field).to_owned(),
                        type_: (*type_).to_owned(),
                        weight: (*weight).to_owned(),
                    })
                    .collect(),
                ..empty_form()
            }
        }

        fn creating(form: IndexForm, list: Option<IndexList>) -> IndexDialogState {
            IndexDialogState {
                form,
                ..open_dialog(DialogStart { collection: "orders".to_owned(), list, ..DialogStart::default() })
            }
        }

        fn with_documents(documents: f64) -> IndexList {
            IndexList { indexes: vec![], totals: IndexTotals { documents: Some(documents), ..IndexTotals::default() } }
        }

        fn document(value: Json) -> JsonDocument {
            value.as_object().cloned().unwrap_or_default()
        }

        #[test]
        fn shows_the_create_index_command_of_the_form_and_the_generated_name_as_the_placeholder_of_name() {
            let form = IndexForm { unique: true, ..with_rows(&[("status", "1", ""), ("createdAt", "-1", "")]) };
            let shown = view(&creating(form, None));
            assert_eq!(
                shown.command,
                "db.getCollection(\"orders\").createIndex({ status: 1, createdAt: -1 }, { unique: true })"
            );
            assert_eq!(shown.name_placeholder, "status_1_createdAt_-1");
            assert_eq!(shown.title, "Create index · orders");
        }

        #[test]
        fn writes_a_ttl_of_2_hours_as_7200_seconds_and_90_seconds_as_90() {
            let hours = with_ttl_typed(&with_rows(&[("createdAt", "1", "")]), "2", Some(TtlUnit::Hours));
            assert!(view(&creating(hours, None)).command.contains("{ expireAfterSeconds: 7200 }"));
            let seconds = with_ttl_typed(&with_rows(&[("createdAt", "1", "")]), "90", Some(TtlUnit::Seconds));
            assert!(view(&creating(seconds, None)).command.contains("{ expireAfterSeconds: 90 }"));
        }

        #[test]
        fn ticks_ttl_when_a_number_is_typed_in_it() {
            assert!(!empty_form().ttl.on);
            assert_json(
                &with_ttl_typed(&empty_form(), "3", None).ttl,
                &json!({ "on": true, "value": "3", "unit": "days" }),
            );
        }

        #[test]
        fn shows_the_form_in_text_and_back_and_keeps_keys_the_form_cannot_show_in_text() {
            let state = creating(IndexForm { sparse: true, ..with_rows(&[("status", "1", "")]) }, None);
            let text = switched_mode(&state, DialogMode::Text);
            assert_eq!(
                (text.mode, text.keys.text.as_str(), text.options.text.as_str()),
                (DialogMode::Text, "{ status: 1 }", "{ sparse: true }")
            );
            assert_json(
                &switched_mode(&text, DialogMode::Form).form.rows[0],
                &json!({ "field": "status", "type": "1", "weight": "" }),
            );
            let nested =
                IndexDialogState { keys: input_of("{ a: { b: 1 } }", json!({ "a": { "b": 1 } })), ..text.clone() };
            let stays = switched_mode(&nested, DialogMode::Form);
            assert_eq!(stays.mode, DialogMode::Text);
            assert_eq!(
                stays.error.as_deref(),
                Some(
                    "These keys can only be edited as text: the form takes a direction (1, -1) or an index type for each field."
                )
            );
            let opened = open_dialog(DialogStart {
                collection: "orders".to_owned(),
                definition: Some(IndexDefinition {
                    keys: document(json!({ "a": { "b": 1 } })),
                    options: JsonDocument::new(),
                }),
                ..DialogStart::default()
            });
            assert_eq!(opened.mode, DialogMode::Text);
        }

        #[test]
        fn refuses_a_field_listed_twice_and_nothing_is_sent() {
            let state = creating(with_rows(&[("status", "1", ""), ("status", "-1", "")]), None);
            assert_json(
                &dialog_definition(&state),
                &json!({ "kind": "error", "message": "The field status is listed twice." }),
            );
            assert!(dialog_answers(&state).is_none());
        }

        #[test]
        fn refuses_a_weight_of_0_or_1_5_on_a_text_field() {
            for weight in ["0", "1.5"] {
                let state = creating(with_rows(&[("title", "text", weight)]), None);
                assert_json(
                    &dialog_definition(&state),
                    &json!({ "kind": "error", "message": "The weight of title must be a whole number from 1." }),
                );
            }
        }

        #[test]
        fn says_that_the_build_reads_the_documents_from_100_000_documents_not_under() {
            let form = with_rows(&[("status", "1", "")]);
            assert!(view(&creating(form.clone(), Some(with_documents(99_999.0)))).note.is_none());
            assert_eq!(
                view(&creating(form, Some(with_documents(100_000.0)))).note.as_deref(),
                Some(
                    "The build reads the 100,000 documents of the collection: it can take a while and loads the server."
                )
            );
        }

        #[test]
        fn disables_the_main_button_which_ctrl_enter_presses_while_editing_with_no_changes_yet() {
            let list = recorded_list();
            let email = list.indexes.iter().find(|index| index.name == "email_1");
            let definition = IndexDefinition {
                keys: email.map(|email| email.key.clone()).unwrap_or_default(),
                options: document(json!({ "unique": true })),
            };
            let state = open_dialog(DialogStart {
                collection: "orders".to_owned(),
                editing: Some(Editing { name: "email_1".to_owned(), definition }),
                list: Some(list.clone()),
                ..DialogStart::default()
            });
            assert_json(&view(&state).main, &json!({ "label": "Save changes", "enabled": false }));
            assert_eq!(view(&state).note.as_deref(), Some("No changes yet."));
            let hidden = IndexDialogState { form: IndexForm { hidden: true, ..state.form.clone() }, ..state.clone() };
            assert!(view(&hidden).main.enabled);
            assert_eq!(view(&hidden).note.as_deref(), Some("Applied to the existing index: nothing is built again."));
        }

        #[test]
        fn becomes_close_while_the_index_is_built_leaving_the_build_running() {
            let busy = IndexDialogState { busy: true, ..creating(with_rows(&[("status", "1", "")]), None) };
            assert_json(
                &view(&busy).cancel,
                &json!({
                    "label": "Close",
                    "hint": "The index keeps being built: the Indexes section shows when it is done",
                }),
            );
            assert_json(&view(&busy).main, &json!({ "label": "Creating…", "enabled": false }));
            assert!(view(&busy).locked);
        }

        // From `test/unit/index/window.test.ts`.

        fn where_() -> DialogAbout {
            DialogAbout {
                connection: "c-local".to_owned(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                definition: None,
                editing: None,
                list: None,
            }
        }

        #[test]
        fn is_asked_with_the_collection_the_definition_and_the_indexes_the_window_draws_it_from() {
            let definition = IndexDefinition {
                keys: document(json!({ "status": 1 })),
                options: document(json!({ "unique": true })),
            };
            let about = DialogAbout { definition: Some(definition.clone()), ..where_() };
            let question =
                dialog_question(&text::create::title("orders"), text::create::BUTTON, Some(&definition), Some(&about));
            assert_eq!(question.element.as_deref(), Some("index.dialog@dialog"));
            let read = dialog_about_of(&question);
            assert_json(
                &read,
                &json!({
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "orders",
                    "definition": { "keys": { "status": 1 }, "options": { "unique": true } },
                }),
            );
            let opened = dialog_of_question(&read.unwrap_or_else(where_));
            assert_eq!(opened.mode, DialogMode::Form);
            assert_json(&opened.form.rows, &json!([{ "field": "status", "type": "1", "weight": "" }]));
            assert!(opened.form.unique);
            assert!(opened.editing.is_none());
        }

        #[test]
        fn opens_on_the_index_being_changed_and_in_text_for_keys_the_form_cannot_show() {
            let definition =
                IndexDefinition { keys: document(json!({ "a": { "b": 1 } })), options: JsonDocument::new() };
            let opened = dialog_of_question(&DialogAbout {
                definition: Some(definition),
                editing: Some("a_b".to_owned()),
                ..where_()
            });
            assert_json(
                &opened.editing,
                &json!({ "name": "a_b", "definition": { "keys": { "a": { "b": 1 } }, "options": {} } }),
            );
            assert_eq!(opened.mode, DialogMode::Text);
        }

        #[test]
        fn is_not_drawn_for_a_question_of_another_dialog() {
            let other = Question {
                element: Some("runner.ask@dialog".to_owned()),
                ..dialog_question("t", "b", None, Some(&where_()))
            };
            assert!(dialog_about_of(&other).is_none());
            assert!(dialog_about_of(&dialog_question("t", "b", None, None)).is_none());
        }
    }
}
