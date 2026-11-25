//! Ported from `src/features/connection/form.ts`
//! Feature: connection.form — the app tab where a connection is written, with the fields of its engine, its TLS
//! settings, its SSH tunnel and, for MongoDB, its redis-oplog link, then tested and saved.
//!
//! No secret reaches it (R14.3): a saved connection comes as its settings, its connection string without secrets, and
//! which secrets are saved. An empty password field keeps the saved one (`connection.read-form`).

use super::add::{FORM_PAGE, new_form};
use super::edit::{by_folder, saved_form};
use super::parts::color_question::CUSTOM_VALUE;
use super::parts::color_text::{color_text, preset_label};
use super::read_form::{connection_from_form, identity_of};
use super::redis_string::{RedisFields, redis_from_string, redis_string_of_fields, redis_to_string};
use super::string_secrets::{SecretsMode, decoded, without_secrets};
use super::text::{NO_KEYCHAIN_TEXT, form_text, form_view_text as text};
use super::types::{json_fields, no_file_missing};
use crate::javascript::locale_compare;
use datardo_shared::color::{ConnectionColor, PRESET_COLORS};
use datardo_shared::connection::{ConnectionForm, ConnectionView, FormField, RedisMode, SshAuthentication};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::{ConnectionsState, saved_connection};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::text_units::js_trim;
use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::json;

/// What a form tab is for: a saved connection, or a new one of an engine, in a folder.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FormOpened {
    /// The engine.
    pub engine: EngineName,
    /// The saved connection it edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<ConnectionId>,
    /// The folder a new connection was started on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// The form a tab shows, from what the tab shows; `None` for any other tab or a connection no longer saved.
#[must_use]
pub fn opened_of(shows: &TabShows, connections: &ConnectionsState) -> Option<FormOpened> {
    let TabShows::App { page, edits, engine, folder } = shows else {
        return None;
    };
    if page != FORM_PAGE {
        return None;
    }
    if let Some(edits) = edits {
        let saved = saved_connection(connections, edits)?;
        return Some(FormOpened { engine: saved.saved.engine, edits: Some(saved.saved.id.clone()), folder: None });
    }
    engine.map(|engine| FormOpened { engine, edits: None, folder: folder.clone() })
}

/// The form a tab opens with.
#[must_use]
pub fn initial_form(opened: &FormOpened, connections: &ConnectionsState) -> ConnectionForm {
    match opened.edits.as_ref().and_then(|edits| saved_connection(connections, edits)) {
        None => new_form(opened.engine, opened.folder.as_deref().unwrap_or("")),
        Some(saved) => saved_form(saved),
    }
}

/// A password typed inside the connection string moves to **Password** when the field loses the focus.
#[must_use]
pub fn with_password_moved(form: &ConnectionForm) -> ConnectionForm {
    if form.engine == EngineName::Redis {
        let read = match redis_from_string(&form.connection_string) {
            Ok(read) if form.redis_mode == RedisMode::ConnectionString && !read.password.is_empty() => read,
            _ => return form.clone(),
        };
        return ConnectionForm {
            connection_string: redis_to_string(&RedisFields { password: String::new(), ..read.clone() }),
            password: read.password,
            ..form.clone()
        };
    }
    let without = without_secrets(&form.connection_string, SecretsMode::Shown);
    match without.secrets.password {
        None => form.clone(),
        Some(password) => ConnectionForm {
            password: decoded(&password),
            connection_string: without.connection_string,
            ..form.clone()
        },
    }
}

/// The address the form says now, without secrets, for comparing who and where with the saved one.
fn address_of(form: &ConnectionForm) -> String {
    if form.engine == EngineName::Mongodb {
        return without_secrets(js_trim(&form.connection_string), SecretsMode::Shown).connection_string;
    }
    if form.redis_mode == RedisMode::Fields {
        redis_string_of_fields(form)
    } else {
        js_trim(&form.connection_string).to_owned()
    }
}

/// A text that says a file is missing, from its path.
type Said = fn(&str) -> String;

/// The field a refusal marks: the one `connection.read-form` names, or the file it says is missing.
#[must_use]
pub fn refused_field(form: &ConnectionForm, saved: Option<&ConnectionView>, message: &str) -> Option<FormField> {
    if let Err(refusal) = connection_from_form(form, saved, &no_file_missing())
        && refusal.message == message
    {
        return Some(refusal.field);
    }
    let files: [(Said, FormField); 4] = [
        (form_text::ca_file_missing, FormField::CaFile),
        (form_text::certificate_missing, FormField::CertificateKeyFile),
        (form_text::private_key_missing, FormField::SshPrivateKey),
        (form_text::queries_folder_missing, FormField::QueriesFolder),
    ];
    files.into_iter().find(|(said, _)| message.contains(&said(""))).map(|(_, field)| field)
}

/// The button of the system's file dialog (connection.form, After).
pub const CHOOSE_BUTTON: &str = text::CHOOSE;

/// A filter of the dialog that chooses a certificate.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct FileFilter {
    /// Its name.
    pub name: &'static str,
    /// Its extensions.
    pub extensions: &'static [&'static str],
}

/// The filters of the dialog that chooses a certificate: the certificates, or all files.
pub const CERTIFICATE_FILTERS: [FileFilter; 2] = [
    FileFilter { name: text::CERTIFICATES, extensions: &["pem", "crt", "cer", "key"] },
    FileFilter { name: text::ALL_FILES, extensions: &["*"] },
];

/// Every field of the form, by the name the view and the window give it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum FieldName {
    ConnectionString,
    Password,
    Host,
    Port,
    Database,
    CaFile,
    CertificateKeyFile,
    SshHost,
    SshPort,
    SshUsername,
    SshPrivateKey,
    QueriesFolder,
    LinkedConnection,
    Name,
    Username,
    Folder,
    Color,
    ReadOnly,
    Tls,
    KeyPassword,
    AllowInvalidCertificates,
    AllowInvalidHostnames,
    Ssh,
    Authentication,
    SshPassword,
    Passphrase,
    Oplog,
}

impl From<FormField> for FieldName {
    fn from(field: FormField) -> Self {
        match field {
            FormField::ConnectionString => Self::ConnectionString,
            FormField::Password => Self::Password,
            FormField::Host => Self::Host,
            FormField::Port => Self::Port,
            FormField::Database => Self::Database,
            FormField::CaFile => Self::CaFile,
            FormField::CertificateKeyFile => Self::CertificateKeyFile,
            FormField::SshHost => Self::SshHost,
            FormField::SshPort => Self::SshPort,
            FormField::SshUsername => Self::SshUsername,
            FormField::SshPrivateKey => Self::SshPrivateKey,
            FormField::QueriesFolder => Self::QueriesFolder,
            FormField::LinkedConnection => Self::LinkedConnection,
        }
    }
}

/// What **Browse…** chooses.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowseKind {
    /// A certificate.
    Certificate,
    /// A file.
    File,
    /// A folder.
    Folder,
}

/// **Browse…** beside a file: the title of the system's dialog, and what it chooses.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct BrowseView {
    /// Its label.
    pub label: String,
    /// The title of the dialog.
    pub title: String,
    /// What it chooses.
    pub kind: BrowseKind,
}

/// A field as the form shows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FieldView {
    /// Its label.
    pub label: String,
    /// Whether it is disabled.
    pub disabled: bool,
    /// Marked by the refusal shown, until it is typed in.
    pub marked: bool,
    /// What it shows while empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// A line under the field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// **Browse…** beside it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browse: Option<BrowseView>,
    /// The element of the control, when it starts a feature of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// The fields shown, in their order, by their names.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FieldViews(pub Vec<(FieldName, FieldView)>);

impl FieldViews {
    /// The field of a name, when it is shown.
    #[must_use]
    pub fn get(&self, name: FieldName) -> Option<&FieldView> {
        self.0.iter().find(|(each, _)| *each == name).map(|(_, view)| view)
    }

    /// Sets a field, in its place when it is there, else at the end.
    fn set(&mut self, name: FieldName, view: FieldView) {
        match self.0.iter_mut().find(|(each, _)| *each == name) {
            Some(field) => field.1 = view,
            None => self.0.push((name, view)),
        }
    }

    fn extend(&mut self, others: Self) {
        for (name, view) in others.0 {
            self.set(name, view);
        }
    }
}

impl Serialize for FieldViews {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, view) in &self.0 {
            map.serialize_entry(name, view)?;
        }
        map.end()
    }
}

/// A choice of a list of the form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ChoiceView {
    /// Its value.
    pub value: String,
    /// Its label.
    pub label: String,
    /// The swatch drawn beside it, for **Color**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// The control's identifier, when it starts another feature: **Custom color…**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
}

/// A button of the form.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ButtonView {
    /// Its label.
    pub label: String,
    /// Its element.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// Whether it is disabled.
    pub disabled: bool,
}

/// A section with its checkbox: its title and its hint.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SectionView {
    /// Its title.
    pub label: String,
    /// Its hint.
    pub hint: String,
}

/// Redis: **Fields** or **Connection string**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RedisModes {
    /// The label.
    pub label: String,
    /// The two choices.
    pub choices: Vec<ChoiceView>,
}

/// The sections with a checkbox.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Sections {
    /// TLS.
    pub tls: SectionView,
    /// SSH.
    pub ssh: SectionView,
    /// redis-oplog, for MongoDB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oplog: Option<SectionView>,
}

/// **Add Redis connection…**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct AddRedis {
    /// Its label.
    pub label: String,
    /// Its element.
    pub element: String,
}

/// The message of the last test or save.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Message {
    /// Whether it succeeded.
    pub ok: bool,
    /// Its text.
    pub text: String,
}

/// The four buttons.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Buttons {
    /// **Test connection**.
    pub test: ButtonView,
    /// **Cancel**.
    pub cancel: ButtonView,
    /// **Save**.
    pub save: ButtonView,
    /// **Save and connect**.
    pub save_and_connect: ButtonView,
}

/// What the form shows (connection.form): the fields shown and the lists they offer.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormView {
    /// Its heading.
    pub heading: String,
    /// The engine.
    pub engine: String,
    /// The field that has the focus when the tab opens, or the field a refusal marks.
    pub focus: FieldName,
    /// The fields.
    pub fields: FieldViews,
    /// Redis: **Fields** or **Connection string**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redis_modes: Option<RedisModes>,
    /// The folders in use.
    pub folders: Vec<String>,
    /// The colors.
    pub colors: Vec<ChoiceView>,
    /// The authentications of SSH.
    pub authentications: Vec<ChoiceView>,
    /// The saved Redis connections.
    pub redis_connections: Vec<ChoiceView>,
    /// The sections.
    pub sections: Sections,
    /// What the agent does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_hint: Option<String>,
    /// **Add Redis connection…**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_redis: Option<AddRedis>,
    /// The message of the last try.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    /// That no keychain is available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_keychain: Option<String>,
    /// The buttons.
    pub buttons: Buttons,
}

/// What runs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Busy {
    /// A test.
    Testing,
    /// A save.
    Saving,
}

/// The result of the last test, or the refusal of the form, with the field it marks until it is typed in.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Shown {
    /// Whether it succeeded.
    pub ok: bool,
    /// Its text.
    pub text: String,
    /// The field it marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<FormField>,
}

/// What the form is drawn from: what the tab is for, the connections, what is typed, and how the last try went.
#[derive(Clone, PartialEq, Debug)]
pub struct FormState<'a> {
    /// What the tab is for.
    pub opened: FormOpened,
    /// The connections.
    pub connections: &'a ConnectionsState,
    /// What is typed.
    pub form: ConnectionForm,
    /// What runs.
    pub busy: Option<Busy>,
    /// How the last try went.
    pub result: Option<Shown>,
}

fn field(label: &str) -> FieldView {
    FieldView {
        label: label.to_owned(),
        placeholder: None,
        hint: None,
        disabled: false,
        marked: false,
        browse: None,
        element: None,
    }
}

fn placeholder(view: FieldView, placeholder: &str) -> FieldView {
    FieldView { placeholder: Some(placeholder.to_owned()), ..view }
}

fn browse(title: &str, kind: BrowseKind) -> Option<BrowseView> {
    Some(BrowseView { label: text::BROWSE.to_owned(), title: title.to_owned(), kind })
}

/// A secret field: always empty, with **Saved — leave empty to keep it** when one is saved.
fn secret(label: &str, saved: bool, shown: Option<&str>) -> FieldView {
    let shown = if saved { Some(text::SAVED_PLACEHOLDER) } else { shown };
    FieldView { placeholder: shown.map(str::to_owned), ..field(label) }
}

fn address_fields(form: &ConnectionForm, saved: Option<&ConnectionView>) -> FieldViews {
    let saved_password = saved.is_some_and(|saved| saved.secrets.password);
    let changed = saved.is_some_and(|saved| {
        identity_of(form.engine, saved.address.as_deref()) != identity_of(form.engine, Some(&address_of(form)))
    });
    let password = if saved_password && changed {
        FieldView { hint: Some(text::ENTER_AGAIN.to_owned()), ..field(text::PASSWORD) }
    } else {
        secret(text::PASSWORD, saved_password, None)
    };
    if form.engine == EngineName::Redis && form.redis_mode == RedisMode::Fields {
        return FieldViews(vec![
            (FieldName::Host, field(text::HOST)),
            (FieldName::Port, field(text::PORT)),
            (FieldName::Username, placeholder(field(text::USERNAME), text::USERNAME_PLACEHOLDER)),
            (FieldName::Password, password),
            (FieldName::Database, field(text::DATABASE)),
        ]);
    }
    let shown = if form.engine == EngineName::Mongodb { text::MONGO_PLACEHOLDER } else { text::REDIS_PLACEHOLDER };
    FieldViews(vec![
        (FieldName::ConnectionString, placeholder(field(text::CONNECTION_STRING), shown)),
        (FieldName::Password, password),
    ])
}

fn disabled(view: FieldView, disabled: bool) -> FieldView {
    FieldView { disabled, ..view }
}

fn tls_fields(form: &ConnectionForm, saved: Option<&ConnectionView>) -> FieldViews {
    let off = !form.tls.on;
    let key_password = secret(
        text::KEY_PASSWORD,
        saved.is_some_and(|saved| saved.secrets.key_password),
        Some(text::KEY_PASSWORD_PLACEHOLDER),
    );
    FieldViews(vec![
        (FieldName::Tls, field(text::TLS)),
        (
            FieldName::CaFile,
            FieldView {
                browse: browse(text::CHOOSE_CA_FILE, BrowseKind::Certificate),
                ..disabled(placeholder(field(text::CA_FILE), text::CA_FILE_PLACEHOLDER), off)
            },
        ),
        (
            FieldName::CertificateKeyFile,
            FieldView {
                browse: browse(text::CHOOSE_CERTIFICATE, BrowseKind::Certificate),
                ..disabled(placeholder(field(text::CERTIFICATE_KEY_FILE), text::CERTIFICATE_KEY_FILE_PLACEHOLDER), off)
            },
        ),
        (FieldName::KeyPassword, disabled(key_password, off)),
        (FieldName::AllowInvalidCertificates, disabled(field(text::ALLOW_INVALID_CERTIFICATES), off)),
        (FieldName::AllowInvalidHostnames, disabled(field(text::ALLOW_INVALID_HOSTNAMES), off)),
    ])
}

fn ssh_secrets(form: &ConnectionForm, saved: Option<&ConnectionView>) -> FieldViews {
    let off = !form.ssh.on;
    match form.ssh.authentication {
        SshAuthentication::Password => FieldViews(vec![(
            FieldName::SshPassword,
            disabled(secret(text::PASSWORD, saved.is_some_and(|saved| saved.secrets.ssh_password), None), off),
        )]),
        SshAuthentication::PrivateKey => {
            let passphrase = secret(
                text::PASSPHRASE,
                saved.is_some_and(|saved| saved.secrets.passphrase),
                Some(text::PASSPHRASE_PLACEHOLDER),
            );
            FieldViews(vec![
                (
                    FieldName::SshPrivateKey,
                    FieldView {
                        browse: browse(text::CHOOSE_PRIVATE_KEY, BrowseKind::File),
                        ..disabled(placeholder(field(text::PRIVATE_KEY), text::PRIVATE_KEY_PLACEHOLDER), off)
                    },
                ),
                (FieldName::Passphrase, disabled(passphrase, off)),
            ])
        }
        SshAuthentication::Agent => FieldViews::default(),
    }
}

fn ssh_fields(form: &ConnectionForm, saved: Option<&ConnectionView>) -> FieldViews {
    let off = !form.ssh.on;
    let mut fields = FieldViews(vec![
        (FieldName::Ssh, field(text::SSH)),
        (FieldName::SshHost, disabled(placeholder(field(text::SSH_HOST), text::SSH_HOST_PLACEHOLDER), off)),
        (FieldName::SshPort, disabled(field(text::SSH_PORT), off)),
        (FieldName::SshUsername, disabled(field(text::SSH_USERNAME), off)),
        (FieldName::Authentication, disabled(field(text::AUTHENTICATION), off)),
    ]);
    fields.extend(ssh_secrets(form, saved));
    fields
}

fn element(view: FieldView, element: &str) -> FieldView {
    FieldView { element: Some(element.to_owned()), ..view }
}

fn setting_fields(form: &ConnectionForm, saved: Option<&ConnectionView>) -> FieldViews {
    let allows_changes = saved.is_some_and(|saved| saved.saved.read_only) && !form.read_only;
    let mut fields = FieldViews(vec![
        (FieldName::Folder, element(field(text::FOLDER), "connection.move-to-folder@form")),
        (FieldName::Color, element(field(text::COLOR), "connection.set-color@form")),
        (
            FieldName::ReadOnly,
            element(
                FieldView { hint: Some(text::READ_ONLY_HINT.to_owned()), ..field(text::READ_ONLY) },
                if allows_changes { "connection.allow-changes@form" } else { "connection.read-only@form" },
            ),
        ),
    ]);
    if form.engine == EngineName::Mongodb {
        fields.set(
            FieldName::QueriesFolder,
            FieldView {
                browse: browse(text::CHOOSE_QUERIES_FOLDER, BrowseKind::Folder),
                ..field(text::QUERIES_FOLDER)
            },
        );
    }
    fields
}

fn oplog_fields(form: &ConnectionForm) -> FieldViews {
    if form.engine != EngineName::Mongodb {
        return FieldViews::default();
    }
    FieldViews(vec![
        (FieldName::Oplog, element(field(text::OPLOG), "connection.unlink-redis@form")),
        (
            FieldName::LinkedConnection,
            element(
                disabled(placeholder(field(text::REDIS_CONNECTION), text::NO_REDIS_CONNECTION), !form.oplog.on),
                "connection.link-redis@form",
            ),
        ),
    ])
}

fn marked(mut fields: FieldViews, name: Option<FieldName>) -> FieldViews {
    if let Some(name) = name
        && let Some((_, view)) = fields.0.iter_mut().find(|(each, _)| *each == name)
    {
        view.marked = true;
    }
    fields
}

fn first_focus(state: &FormState<'_>) -> FieldName {
    if let Some(refused) = state.result.as_ref().and_then(|result| result.field) {
        return refused.into();
    }
    if state.opened.edits.is_some() {
        return FieldName::Name;
    }
    if state.form.engine == EngineName::Redis && state.form.redis_mode == RedisMode::Fields {
        FieldName::Host
    } else {
        FieldName::ConnectionString
    }
}

fn button(label: &str, element: Option<&str>, disabled: bool) -> ButtonView {
    ButtonView { label: label.to_owned(), element: element.map(str::to_owned), disabled }
}

fn buttons(busy: Option<Busy>) -> Buttons {
    let disabled = busy.is_some();
    Buttons {
        test: button(
            if busy == Some(Busy::Testing) { text::TESTING } else { text::TEST },
            Some("connection.test@form"),
            disabled,
        ),
        cancel: button(text::CANCEL, None, disabled),
        save: button(
            if busy == Some(Busy::Saving) { text::SAVING } else { text::SAVE },
            Some("connection.save@form"),
            disabled,
        ),
        save_and_connect: button(text::SAVE_AND_CONNECT, Some("connection.save@form"), disabled),
    }
}

fn choice(value: &str, label: &str) -> ChoiceView {
    ChoiceView { value: value.to_owned(), label: label.to_owned(), color: None, element: None }
}

/// **Color**: **None**, the eleven presets, the custom color in use when there is one, then **Custom color…**, which
/// opens the dialog **Choose a color** (`connection.custom-color`).
fn color_choices(color: Option<&ConnectionColor>) -> Vec<ChoiceView> {
    let mut choices = vec![choice("", text::NO_COLOR)];
    choices.extend(PRESET_COLORS.into_iter().map(|preset| ChoiceView {
        color: Some(ConnectionColor::Preset(preset)),
        ..choice(preset.name(), preset_label(preset))
    }));
    if let Some(custom @ ConnectionColor::Custom(hex)) = color {
        choices.push(ChoiceView { color: Some(custom.clone()), ..choice(hex.as_str(), hex.as_str()) });
    }
    choices.push(ChoiceView {
        element: Some("connection.custom-color@form".to_owned()),
        ..choice(CUSTOM_VALUE, color_text::CUSTOM)
    });
    choices
}

/// Feature: connection.form — what the form shows, from what is typed and how the last test or save went.
#[must_use]
pub fn view(state: &FormState<'_>) -> FormView {
    let FormState { form, connections, .. } = state;
    let saved = state.opened.edits.as_ref().and_then(|edits| saved_connection(connections, edits));
    let mongo = form.engine == EngineName::Mongodb;
    let mut fields = FieldViews(vec![(FieldName::Name, placeholder(field(text::NAME), text::NAME_PLACEHOLDER))]);
    fields.extend(address_fields(form, saved));
    fields.extend(setting_fields(form, saved));
    fields.extend(tls_fields(form, saved));
    fields.extend(ssh_fields(form, saved));
    fields.extend(oplog_fields(form));
    let mut folders: Vec<String> = Vec::new();
    for folder in connections.saved.iter().filter_map(|each| each.saved.folder.as_ref()) {
        if !folders.contains(folder) {
            folders.push(folder.clone());
        }
    }
    folders.sort_by(|a, b| locale_compare(a, b));
    let redis_connections = by_folder(&connections.saved)
        .into_iter()
        .filter(|each| each.saved.engine == EngineName::Redis)
        .map(|each| {
            let label = each
                .saved
                .folder
                .as_ref()
                .map_or_else(|| each.saved.name.clone(), |folder| format!("{folder} / {}", each.saved.name));
            choice(each.saved.id.as_str(), &label)
        })
        .collect();
    FormView {
        heading: saved.map_or_else(|| text::NEW_CONNECTION.to_owned(), |saved| text::heading(&saved.saved.name)),
        engine: text::engines(form.engine).to_owned(),
        focus: first_focus(state),
        fields: marked(fields, state.result.as_ref().and_then(|result| result.field).map(FieldName::from)),
        redis_modes: (!mongo).then(|| RedisModes {
            label: text::REDIS_MODE.to_owned(),
            choices: vec![choice("fields", text::FIELDS), choice("connection-string", text::CONNECTION_STRING)],
        }),
        folders,
        colors: color_choices(form.color.as_ref()),
        authentications: [SshAuthentication::Password, SshAuthentication::PrivateKey, SshAuthentication::Agent]
            .into_iter()
            .map(|value| {
                let written = match value {
                    SshAuthentication::Password => "password",
                    SshAuthentication::PrivateKey => "private-key",
                    SshAuthentication::Agent => "agent",
                };
                choice(written, text::authentications(value))
            })
            .collect(),
        redis_connections,
        sections: Sections {
            tls: SectionView {
                label: text::TLS.to_owned(),
                hint: if mongo { text::TLS_HINT_MONGO } else { text::TLS_HINT_REDIS }.to_owned(),
            },
            ssh: SectionView {
                label: text::SSH.to_owned(),
                hint: if mongo { text::SSH_HINT_MONGO } else { text::SSH_HINT_REDIS }.to_owned(),
            },
            oplog: mongo.then(|| SectionView { label: text::OPLOG.to_owned(), hint: text::OPLOG_HINT.to_owned() }),
        },
        agent_hint: (form.ssh.authentication == SshAuthentication::Agent).then(|| text::AGENT_HINT.to_owned()),
        add_redis: mongo.then(|| AddRedis {
            label: text::ADD_REDIS_CONNECTION.to_owned(),
            element: "connection.add@form".to_owned(),
        }),
        message: state.result.as_ref().map(|result| Message { ok: result.ok, text: result.text.clone() }),
        no_keychain: (!connections.keychain).then(|| NO_KEYCHAIN_TEXT.to_owned()),
        buttons: buttons(state.busy),
    }
}

/// Feature: connection.form — **Browse…** beside a file: `args` is `{ title, kind }`; the main process opens the
/// system's file dialog and answers the path chosen, or null.
///
/// # Errors
///
/// None.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = json_fields(Some(args));
    let title = fields.get("title").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!(""));
    let kind = fields.get("kind").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!("file"));
    Ok(ReadStart::Request(ReadRequest::App {
        action: "connection.choose-file".to_owned(),
        args: json!({ "title": title, "kind": kind }),
    }))
}

/// Feature: connection.form — the path chosen, or null when the dialog was dismissed.
///
/// # Errors
///
/// None.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(chosen)) => Json::String(chosen),
        _ => Json::Null,
    })
}

/// Feature: connection.form.
pub const FEATURE: ReadFeature = ReadFeature { id: "connection.form", request, parse, after: None };

#[cfg(test)]
mod connection_form {
    use super::*;
    use crate::connection::redis_string::with_redis_mode;
    use crate::connection::testing::{
        app_context, assert_json, assert_match, decided, form_json, form_of, from_json, merged, mongo_connection,
        redis_connection, started, state_of,
    };
    use datardo_shared::json::to_json;

    fn local() -> ConnectionView {
        mongo_connection(&json!({
            "folder": "Work",
            "tls": { "caFile": "C:/certs/ca.pem" },
            "ssh": { "host": "bastion", "port": 22, "username": "ops", "authentication": "password" },
            "secrets": {
                "connectionString": true,
                "password": true,
                "secretOptions": [],
                "keyPassword": true,
                "sshPassword": true,
                "passphrase": false,
            },
        }))
    }

    fn connections() -> ConnectionsState {
        state_of(&[local(), redis_connection(&json!({ "folder": "Work" }))]).connections
    }

    fn opened(engine: EngineName) -> FormOpened {
        FormOpened { engine, edits: None, folder: None }
    }

    fn editing(id: &str) -> FormOpened {
        FormOpened { engine: EngineName::Mongodb, edits: Some(ConnectionId::from(id)), folder: None }
    }

    fn shown(connections: &ConnectionsState, form: ConnectionForm) -> Json {
        let opened = opened(form.engine);
        to_json(&view(&FormState { opened, connections, form, busy: None, result: None }))
    }

    fn form(engine: &str, overrides: Json) -> ConnectionForm {
        form_of(engine, &overrides)
    }

    fn with(form: &ConnectionForm, overrides: Json) -> ConnectionForm {
        from_json(merged(form_json(form), &overrides))
    }

    #[test]
    fn opens_a_new_mongodb_form_on_mongodb_localhost_27017_with_the_focus_on_the_connection_string() {
        let connections = connections();
        let form = initial_form(&opened(EngineName::Mongodb), &connections);
        assert_eq!(form, form_of("mongodb", &json!({})));
        let shown = shown(&connections, form.clone());
        assert_eq!(shown["heading"], "New connection");
        assert_eq!(shown["engine"], "MongoDB");
        assert_eq!(shown["focus"], "connection-string");
        assert_eq!(form.ssh.port, "22");
        assert_eq!(form.ssh.authentication, SshAuthentication::Password);
        assert_eq!(form.oplog.connection, "");
        assert_eq!(shown["fields"]["connection-string"]["placeholder"], "mongodb://user@host:27017/?authSource=admin");
    }

    #[test]
    fn opens_a_new_redis_form_on_fields_localhost_6379_database_0_and_tls_off_with_the_focus_on_host() {
        let connections = connections();
        let form = initial_form(&opened(EngineName::Redis), &connections);
        assert_match(
            &form,
            &json!({ "redisMode": "fields", "host": "localhost", "port": "6379", "username": "", "database": "0" }),
        );
        assert!(!form.tls.on);
        let shown = shown(&connections, form);
        assert_eq!(shown["focus"], "host");
        assert!(shown["fields"].get("connection-string").is_none());
        let labels: Vec<&Json> =
            shown["redisModes"]["choices"].as_array().into_iter().flatten().map(|choice| &choice["label"]).collect();
        assert_eq!(labels, [&json!("Fields"), &json!("Connection string")]);
        assert!(shown["sections"].get("oplog").is_none());
    }

    #[test]
    fn opens_a_new_form_in_the_folder_it_was_started_on() {
        let opened = FormOpened { engine: EngineName::Mongodb, edits: None, folder: Some("Work".to_owned()) };
        assert_eq!(initial_form(&opened, &connections()).folder, "Work");
    }

    #[test]
    fn opens_a_saved_connection_with_its_values_no_secret_and_the_focus_on_name() {
        let connections = connections();
        let form = initial_form(&editing("c-local"), &connections);
        assert_match(
            &form,
            &json!({ "name": "Local", "connectionString": "mongodb://ada@db1:27017/app", "password": "" }),
        );
        assert_eq!(form.folder, "Work");
        assert_match(&form.tls, &json!({ "on": true, "caFile": "C:/certs/ca.pem", "keyPassword": "" }));
        assert_match(
            &form.ssh,
            &json!({ "on": true, "host": "bastion", "port": "22", "username": "ops", "password": "" }),
        );
        let state = FormState { opened: editing("c-local"), connections: &connections, form, busy: None, result: None };
        let shown = to_json(&view(&state));
        assert_eq!(shown["heading"], "Connection Local");
        assert_eq!(shown["focus"], "name");
        assert_eq!(shown["fields"]["password"]["placeholder"], "Saved — leave empty to keep it");
        assert_eq!(shown["fields"]["key-password"]["placeholder"], "Saved — leave empty to keep it");
        assert_eq!(shown["fields"]["ssh-password"]["placeholder"], "Saved — leave empty to keep it");
    }

    #[test]
    fn asks_the_password_again_when_the_user_or_a_host_of_a_saved_connection_changes() {
        let connections = connections();
        let form = with(
            &initial_form(&editing("c-local"), &connections),
            json!({ "connectionString": "mongodb://bob@db1:27017/app" }),
        );
        let seen = |form: ConnectionForm| {
            to_json(&view(&FormState {
                opened: editing("c-local"),
                connections: &connections,
                form,
                busy: None,
                result: None,
            }))
        };
        let password = seen(form.clone())["fields"]["password"].clone();
        assert!(password.get("placeholder").is_none());
        assert_eq!(password["hint"], "The user or the host changed: enter the password again.");
        let same_user = with(&form, json!({ "connectionString": "mongodb://ada@db1:27017/other" }));
        assert_eq!(seen(same_user)["fields"]["password"]["placeholder"], "Saved — leave empty to keep it");
    }

    #[test]
    fn disables_the_fields_of_a_section_while_its_checkbox_is_off_and_shows_those_of_the_authentication() {
        let connections = connections();
        let form = form_of("mongodb", &json!({}));
        let off = shown(&connections, form.clone())["fields"].clone();
        assert_eq!(off["ca-file"]["disabled"], true);
        assert_eq!(off["ssh-host"]["disabled"], true);
        assert_eq!(off["linked-connection"]["disabled"], true);
        let json = form_json(&form);
        let on = shown(
            &connections,
            with(&form, json!({ "tls": merged(json["tls"].clone(), &json!({ "on": true })), "ssh": merged(json["ssh"].clone(), &json!({ "on": true })) })),
        )["fields"]
            .clone();
        assert_eq!(on["ca-file"]["disabled"], false);
        assert!(on.get("ssh-password").is_some());
        assert!(on.get("ssh-private-key").is_none());
        let key = shown(
            &connections,
            with(&form, json!({ "ssh": merged(json["ssh"].clone(), &json!({ "authentication": "private-key" })) })),
        );
        assert_eq!(key["fields"]["ssh-private-key"]["browse"]["title"], "Choose the SSH private key");
        assert_eq!(key["fields"]["passphrase"]["placeholder"], "If the key is encrypted");
        assert!(key["fields"].get("ssh-password").is_none());
        let agent = shown(
            &connections,
            with(&form, json!({ "ssh": merged(json["ssh"].clone(), &json!({ "authentication": "agent" })) })),
        );
        assert_eq!(
            agent["agentHint"],
            "Uses the keys loaded in the running agent (SSH_AUTH_SOCK, or the Windows OpenSSH agent)."
        );
    }

    #[test]
    fn turns_a_redis_connection_string_into_the_fields_and_back() {
        let typed = form(
            "redis",
            json!({ "redisMode": "connection-string", "connectionString": "rediss://cache.example.com:6380/2" }),
        );
        let fields = with_redis_mode(&typed, RedisMode::Fields);
        assert_match(&fields, &json!({ "host": "cache.example.com", "port": "6380", "database": "2" }));
        assert!(fields.tls.on);
        let mut off = fields.clone();
        off.tls.on = false;
        let back = with_redis_mode(&off, RedisMode::ConnectionString);
        assert_eq!(back.connection_string, "redis://cache.example.com:6380/2");
    }

    #[test]
    fn moves_a_password_typed_in_the_connection_string_to_password() {
        let redis =
            form("redis", json!({ "redisMode": "connection-string", "connectionString": "redis://:s3cret@cache" }));
        assert_match(
            &with_password_moved(&redis),
            &json!({ "connectionString": "redis://cache", "password": "s3cret" }),
        );
        let mongo = form("mongodb", json!({ "connectionString": "mongodb://ada:p%40ss@db1:27017/app" }));
        assert_match(
            &with_password_moved(&mongo),
            &json!({ "connectionString": "mongodb://ada@db1:27017/app", "password": "p@ss" }),
        );
        let none = form_of("mongodb", &json!({}));
        assert_eq!(with_password_moved(&none), none);
    }

    #[test]
    fn marks_and_focuses_the_field_a_refusal_names() {
        let connections = connections();
        let form = form("mongodb", json!({ "connectionString": "localhost:27017" }));
        let message = "The connection string must start with mongodb:// or mongodb+srv://";
        assert_eq!(refused_field(&form, None, message), Some(FormField::ConnectionString));
        let result = Shown { ok: false, text: message.to_owned(), field: Some(FormField::ConnectionString) };
        let state = FormState {
            opened: opened(EngineName::Mongodb),
            connections: &connections,
            form,
            busy: None,
            result: Some(result),
        };
        let shown = to_json(&view(&state));
        assert_eq!(shown["focus"], "connection-string");
        assert_eq!(shown["fields"]["connection-string"]["marked"], true);
        assert_json(&shown["message"], &json!({ "ok": false, "text": message }));
        let missing = "Stopped at step 1 of 2. The CA certificate file does not exist: C:/certs/ca.pem";
        assert_eq!(refused_field(&form_of("mongodb", &json!({})), None, missing), Some(FormField::CaFile));
    }

    #[test]
    fn disables_the_four_buttons_while_a_test_or_a_save_runs() {
        let connections = connections();
        let buttons = |busy: Option<Busy>| {
            let state = FormState {
                opened: opened(EngineName::Mongodb),
                connections: &connections,
                form: form_of("mongodb", &json!({})),
                busy,
                result: None,
            };
            view(&state).buttons
        };
        let testing = buttons(Some(Busy::Testing));
        assert_match(&testing.test, &json!({ "label": "Testing…", "disabled": true }));
        assert!([&testing.cancel, &testing.save, &testing.save_and_connect].iter().all(|button| button.disabled));
        assert_eq!(buttons(Some(Busy::Saving)).save.label, "Saving…");
        assert!(!buttons(None).save.disabled);
    }

    #[test]
    fn says_when_no_keychain_is_available() {
        let mut none = connections();
        none.keychain = false;
        assert_eq!(
            shown(&none, form_of("mongodb", &json!({})))["noKeychain"],
            "Passwords are not saved on this computer: no keychain is available."
        );
        assert!(shown(&connections(), form_of("mongodb", &json!({}))).get("noKeychain").is_none());
    }

    #[test]
    fn offers_the_folders_in_use_and_the_saved_redis_connections() {
        let shown = shown(&connections(), form_of("mongodb", &json!({})));
        assert_json(&shown["folders"], &json!(["Work"]));
        assert_json(&shown["redisConnections"], &json!([{ "value": "c-cache", "label": "Work / Cache local" }]));
        let labels: Vec<&Json> =
            shown["colors"].as_array().into_iter().flatten().map(|color| &color["label"]).collect();
        assert_eq!(
            labels,
            json!([
                "None",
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
                "Custom color…",
            ])
            .as_array()
            .map(|labels| labels.iter().collect::<Vec<_>>())
            .unwrap_or_default()
        );
    }

    #[test]
    fn lists_none_the_eleven_presets_and_custom_color_in_color_and_a_custom_color_chosen_as_its_own_item() {
        let shown = shown(&connections(), form("mongodb", json!({ "color": "#1e90ff" })));
        let colors = shown["colors"].as_array().cloned().unwrap_or_default();
        let labels: Vec<&Json> = colors.iter().map(|color| &color["label"]).collect();
        assert_eq!(labels[labels.len() - 3..], [&json!("Gray"), &json!("#1e90ff"), &json!("Custom color…")]);
        assert_json(&colors[colors.len() - 2], &json!({ "value": "#1e90ff", "label": "#1e90ff", "color": "#1e90ff" }));
        assert_eq!(colors[colors.len() - 1]["element"], "connection.custom-color@form");
    }

    #[test]
    fn gives_the_read_only_checkbox_of_a_read_only_connection_the_element_of_allow_changes_when_unchecked() {
        let state = state_of(&[mongo_connection(&json!({ "readOnly": true }))]).connections;
        let form = initial_form(&editing("c-local"), &state);
        let element = |form: ConnectionForm| {
            to_json(&view(&FormState {
                opened: editing("c-local"),
                connections: &state,
                form,
                busy: None,
                result: None,
            }))["fields"]["read-only"]["element"]
                .clone()
        };
        assert_eq!(element(form.clone()), "connection.read-only@form");
        assert_eq!(element(with(&form, json!({ "readOnly": false }))), "connection.allow-changes@form");
    }

    #[test]
    fn knows_the_form_a_tab_shows() {
        let connections = connections();
        let shows = |shows: Json| -> TabShows { from_json(shows) };
        assert_eq!(
            opened_of(
                &shows(json!({ "kind": "app", "page": "connection-form", "engine": "redis", "folder": "Work" })),
                &connections
            ),
            Some(FormOpened { engine: EngineName::Redis, edits: None, folder: Some("Work".to_owned()) })
        );
        assert_eq!(
            opened_of(&shows(json!({ "kind": "app", "page": "connection-form", "edits": "c-local" })), &connections),
            Some(editing("c-local"))
        );
        assert_eq!(opened_of(&shows(json!({ "kind": "app", "page": "settings" })), &connections), None);
    }

    #[test]
    fn asks_the_main_process_for_a_file_with_browse_and_gives_the_path_chosen() {
        let context = app_context("connection.form", state_of(&[]));
        assert_json(
            &started(request(&context, &json!({ "title": "Choose the CA certificate", "kind": "certificate" }))),
            &json!({
                "kind": "app",
                "action": "connection.choose-file",
                "args": { "title": "Choose the CA certificate", "kind": "certificate" },
            }),
        );
        assert_eq!(decided(parse(&[Reply::App(json!("C:/certs/ca.pem"))], &Json::Null)), json!("C:/certs/ca.pem"));
        assert_eq!(decided(parse(&[Reply::App(Json::Null)], &Json::Null)), Json::Null);
    }
}
