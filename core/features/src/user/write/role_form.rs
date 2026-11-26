//! Ported from `src/features/user/write/role-form.ts`
//! The dialog of a custom role, shared by `user.create-role` (**New role**) and `user.edit-role` (**Edit reader@shop**):
//! its name and its database, its privileges as a list in mongosh syntax, and the roles it inherits as rows. What the
//! privileges field holds is read with `query.parse`; an empty field is no privileges.

use crate::aggregate::mongosh::format::{Layout, formatted_value};
use crate::user::text;
use crate::user::types::Privilege;
use crate::user::write::parsed::value_of_text;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::question::{Field, Question, TextField, TextRule};
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// Why the privileges typed cannot be sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrivilegesProblem {
    /// The parser cannot read them (`/privileges`).
    Privileges,
    /// They are not a list (`/not-a-list`).
    NotAList,
}

/// The privileges typed, or why they cannot be sent: `/privileges` with the parser's error, or `/not-a-list`.
#[derive(Clone, PartialEq, Debug)]
pub enum TypedPrivileges {
    /// The privileges, as they are sent.
    Privileges(Vec<Json>),
    /// Why they cannot be sent.
    Problem {
        /// The reason, which the caller turns into its refusal code.
        reason: PrivilegesProblem,
        /// What the user is shown.
        message: String,
    },
}

/// The privileges of the field: `[]` when it is empty.
#[must_use]
pub fn privileges_of(typed: &str, now: f64) -> TypedPrivileges {
    if js_trim(typed).is_empty() {
        return TypedPrivileges::Privileges(vec![]);
    }
    match value_of_text(typed, now) {
        Err(error) => TypedPrivileges::Problem {
            reason: PrivilegesProblem::Privileges,
            message: text::create_role::privileges_error(&error.message),
        },
        Ok(Json::Array(privileges)) => TypedPrivileges::Privileges(privileges),
        Ok(_) => TypedPrivileges::Problem {
            reason: PrivilegesProblem::NotAList,
            message: text::create_role::NOT_A_LIST.to_owned(),
        },
    }
}

/// The privileges as the field starts for a role read from the server: in mongosh syntax, one privilege per line, and
/// empty when it has none.
#[must_use]
pub fn privileges_text(privileges: &[Privilege]) -> String {
    if privileges.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = privileges
        .iter()
        .map(|privilege| format!("  {}", formatted_value(&privilege.document, Layout::OneLine)))
        .collect();
    format!("[\n{}\n]", lines.join(",\n"))
}

/// What the dialog starts with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RoleFormStart {
    /// The connection, for the names the rows of **Inherits** suggest (its custom roles).
    pub connection: ConnectionId,
    /// The dialog's title.
    pub title: String,
    /// Its button.
    pub button: String,
    /// The name of the role.
    pub name: String,
    /// Its database.
    pub database: String,
    /// Its privileges, as text.
    pub privileges: String,
    /// The roles it inherits, written whole and separated by commas.
    pub inherits: String,
}

fn text_field(key: &str, label: &str, default: String) -> TextField {
    TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: Some(default),
        placeholder: None,
        secret: None,
        selection: None,
        rules: None,
    }
}

/// The dialog, its fields answering `name`, `database`, `privileges` and `inherits`; the editor of **Privileges** shows
/// the example while it is empty, and **Inherits** answers its rows as `user.create`'s **Roles** do.
#[must_use]
pub fn role_question(start: RoleFormStart) -> Question {
    let fields = vec![
        Field::Text(TextField {
            placeholder: Some(text::create_role::NAME_PLACEHOLDER.to_owned()),
            rules: Some(vec![TextRule::NotEmpty { message: text::create_role::EMPTY_NAME.to_owned() }]),
            ..text_field("name", text::create_role::NAME, start.name)
        }),
        Field::Text(text_field("database", text::create_role::DATABASE, start.database)),
        Field::Text(TextField {
            placeholder: Some(text::create_role::PRIVILEGES_EXAMPLE.to_owned()),
            ..text_field("privileges", text::create_role::PRIVILEGES, start.privileges)
        }),
        Field::Text(text_field("inherits", text::create_role::INHERITS, start.inherits)),
    ];
    Question {
        title: start.title,
        text: None,
        button: start.button,
        fields,
        element: None,
        about: Some(json!({ "connection": start.connection })),
        key: None,
    }
}
