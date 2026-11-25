//! Ported from `src/features/user/text.ts`
//! The text of the interface of the Users and roles page, word for word from the cards of `docs/features/user.md`
//! (R10.1). Each object of the TypeScript `text` is a module; each text that takes values is a function.
#![allow(missing_docs)]

use datardo_shared::text_units::group_thousands;

/// `12 users`, `1 user`.
#[allow(clippy::cast_precision_loss)]
fn counted(count: u64, one: &str, many: &str) -> String {
    format!("{} {}", group_thousands(count as f64), if count == 1 { one } else { many })
}

#[allow(clippy::cast_precision_loss)]
fn thousands(count: u64) -> String {
    group_thousands(count as f64)
}

pub const PAGE: &str = "Users and roles";
pub const OPEN_PLAN: &str = "Open Users and roles";

pub mod sections {
    pub const USERS: &str = "Users";
    pub const ROLES: &str = "Roles";
}

pub mod toolbar {
    pub const DATABASE: &str = "Database";
    pub const ALL_DATABASES: &str = "All databases";
    pub const FILTER: &str = "Filter by name, role or privilege";
    pub const REFRESH: &str = "Refresh";
    pub const REFRESH_TOOLTIP: &str = "Reload the users and roles";
    pub const BUILT_IN: &str = "Built-in roles";
    pub const BUILT_IN_TOOLTIP: &str = "Also list the roles MongoDB provides (read, readWrite, dbAdmin…)";
}

pub mod signed_in {
    #[must_use]
    pub fn as_(users: &str, roles: &str) -> String {
        if roles.is_empty() {
            format!("Connected as {users}")
        } else {
            format!("Connected as {users} · roles {roles}")
        }
    }

    pub const ANONYMOUS: &str = "Connected without signing in: access control may be disabled on this server, so users and roles take effect only once it is enabled.";

    #[must_use]
    pub fn unknown(message: &str) -> String {
        format!("Signed-in user unknown: {message}")
    }
}

pub mod users {
    use super::{counted, thousands};

    pub const CREATE: &str = "Create user…";

    #[must_use]
    pub fn count(shown: u64, total: u64) -> String {
        if shown == total {
            counted(total, "user", "users")
        } else {
            format!("{} of {}", thousands(shown), counted(total, "user", "users"))
        }
    }

    pub mod columns {
        pub const USER: &str = "User";
        pub const DATABASE: &str = "Database";
        pub const ROLES: &str = "Roles";
        pub const MECHANISMS: &str = "Mechanisms";
    }

    pub const NO_ROLES: &str = "(no roles)";
    pub const YOU: &str = "you";

    #[must_use]
    pub fn none_in(database: &str) -> String {
        format!("No users in {database}.")
    }

    pub const NONE: &str = "No users.";
    pub const NO_MATCH: &str = "No user matches the filter.";
}

pub mod roles {
    use super::{counted, thousands};

    pub const CREATE: &str = "Create role…";

    #[must_use]
    pub fn count(custom: u64, built_in: u64) -> String {
        let built_in = if built_in == 0 { String::new() } else { format!(", {} built-in", thousands(built_in)) };
        format!("{}{built_in}", counted(custom, "custom role", "custom roles"))
    }

    pub mod columns {
        pub const ROLE: &str = "Role";
        pub const DATABASE: &str = "Database";
        pub const PRIVILEGES: &str = "Privileges";
        pub const INHERITS: &str = "Inherits";
        pub const USERS: &str = "Users";
    }

    pub const BUILT_IN: &str = "built-in";

    #[must_use]
    pub fn none_in(database: &str) -> String {
        format!("No custom roles in {database}: Create role… defines one, Built-in roles lists those of MongoDB.")
    }

    pub const NONE: &str = "No custom roles: Create role… defines one, Built-in roles lists those of MongoDB.";
    pub const NO_MATCH: &str = "No role matches the filter.";
}

pub mod menu {
    pub const PASSWORD: &str = "Password…";
    pub const PASSWORD_TOOLTIP: &str = "Set a new password";
    pub const DELETE: &str = "Delete";
    pub const DELETE_USER_TOOLTIP: &str = "Delete the user";
    pub const EDIT: &str = "Edit…";
    pub const EDIT_TOOLTIP: &str = "Change its privileges and inherited roles";
    pub const DELETE_ROLE_TOOLTIP: &str = "Delete the role";
}

pub mod inspector {
    pub const ROLES: &str = "Roles";
    pub const NONE: &str = "none";

    #[must_use]
    pub fn revoke(role: &str) -> String {
        format!("Revoke {role}")
    }

    pub const GRANT: &str = "Grant";
    pub const GRANT_PLACEHOLDER: &str = "role to grant";
    pub const IN: &str = "in";
    pub const CUSTOM_DATA: &str = "Custom data";
    pub const RAW: &str = "Raw";
    pub const COPY: &str = "Copy";
    pub const PRIVILEGES: &str = "Privileges";
    pub const RESOURCE: &str = "Resource";
    pub const ACTIONS: &str = "Actions";
    pub const INHERITS: &str = "Inherits";
    pub const USERS: &str = "Users";

    #[must_use]
    pub fn inherits_line(roles: &str) -> String {
        format!("inherits {roles}")
    }
}

pub mod password {
    pub const LABEL: &str = "Password";
    pub const PLACEHOLDER: &str = "password";
    pub const GENERATE: &str = "Generate";
    pub const GENERATE_TOOLTIP: &str = "A random password of 24 letters and digits";
    pub const SHOW: &str = "Show";
    pub const HIDE: &str = "Hide";
    pub const COPY: &str = "Copy";
    pub const COPY_PASSWORD: &str = "Copy password";
    pub const COPY_PASSWORD_TOOLTIP: &str = "Copy the new password: it can't be read back from MongoDB";
    pub const COPY_PLAN: &str = "Copy password";
    pub const EMPTY: &str = "Enter a password, or generate one.";
}

pub mod role_rows {
    pub const PLACEHOLDER: &str = "role (readWrite, read, dbAdmin…)";
    pub const REMOVE: &str = "Remove";
    pub const ADD: &str = "+ Role";
    pub const ADD_TOOLTIP: &str = "Add a role";
}

pub mod create {
    pub const TITLE: &str = "New user";
    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "user name";
    pub const DATABASE: &str = "Database";
    pub const DATABASE_NOTE: &str = "Where the user is defined (authSource in the connection string)";
    pub const ROLES: &str = "Roles";
    pub const CUSTOM_DATA: &str = "Custom data";
    pub const CUSTOM_DATA_PLACEHOLDER: &str = "{ team: \"billing\" }  (optional)";
    pub const BUTTON: &str = "Create user";

    #[must_use]
    pub fn plan(user: &str) -> String {
        format!("Create the user {user}")
    }

    pub const EMPTY_NAME: &str = "Enter the name of the user.";

    #[must_use]
    pub fn custom_data_error(message: &str) -> String {
        format!("Custom data: {message}")
    }

    pub const CUSTOM_DATA_NOT_OBJECT: &str = "Custom data must be an object";

    #[must_use]
    pub fn created_with(user: &str, roles: &str) -> String {
        format!("Created the user {user} with {roles}.")
    }

    #[must_use]
    pub fn created_without(user: &str) -> String {
        format!("Created the user {user} without roles.")
    }

    pub const UNDO: &str =
        "It cannot be undone from the undo history: a user is not a document Datardo writes. Delete removes it.";
}

pub mod change_password {
    #[must_use]
    pub fn title(user: &str) -> String {
        format!("New password for {user}")
    }

    pub const OWN_NOTE: &str =
        "This connection signs in as this user: Datardo offers to save the new password in it afterwards.";
    pub const BUTTON: &str = "Change password";

    #[must_use]
    pub fn plan(user: &str) -> String {
        format!("Change the password of {user}")
    }

    #[must_use]
    pub fn changed(user: &str) -> String {
        format!("Changed the password of {user}.")
    }

    #[must_use]
    pub fn changed_own(user: &str) -> String {
        format!("Changed the password of {user}. This connection signs in as that user.")
    }

    pub const SAVE_IN_CONNECTION: &str = "Save in the connection";

    #[must_use]
    pub fn save_plan(connection: &str) -> String {
        format!("Save the new password in the connection {connection}")
    }

    #[must_use]
    pub fn save_step(connection: &str) -> String {
        format!("save the new password in the connection {connection}")
    }

    #[must_use]
    pub fn saved(connection: &str) -> String {
        format!("Saved the new password in the connection {connection}.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: the old password cannot be read from the server, so it cannot be kept or put back.";
}

pub mod grant {
    #[must_use]
    pub fn plan(role: &str, user: &str) -> String {
        format!("Grant {role} to {user}")
    }

    pub const NO_ROLE: &str = "Choose a role to grant.";

    #[must_use]
    pub fn granted(role: &str, user: &str) -> String {
        format!("Granted {role} to {user}.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: a user is not a document Datardo writes. Revoking the role reverses it.";
}

pub mod revoke {
    #[must_use]
    pub fn question(role: &str, user: &str) -> String {
        format!("Revoke {role} from {user}?")
    }

    pub const LOSES: &str = "The user loses the privileges of the role.";
    pub const OWN_LOSES: &str = "This connection signs in as that user: it may lose access.";
    pub const BUTTON: &str = "Revoke";

    #[must_use]
    pub fn plan(role: &str, user: &str) -> String {
        format!("Revoke {role} from {user}")
    }

    #[must_use]
    pub fn revoked(role: &str, user: &str) -> String {
        format!("Revoked {role} from {user}.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: a user is not a document Datardo writes. Granting the role again reverses it.";
}

pub mod delete_user {
    #[must_use]
    pub fn question(user: &str) -> String {
        format!("Delete the user {user}?")
    }

    pub const DETAIL: &str = "Applications that use it can no longer sign in. This can't be undone.";
    pub const OWN: &str = "This connection signs in as that user.";
    pub const BUTTON: &str = "Delete";

    #[must_use]
    pub fn plan(user: &str) -> String {
        format!("Delete the user {user}")
    }

    #[must_use]
    pub fn deleted(user: &str) -> String {
        format!("Deleted the user {user}.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: a user is not a document Datardo writes, and its password cannot be read back to create it again as it was.";
}

pub mod create_role {
    pub const TITLE: &str = "New role";
    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "role name";
    pub const DATABASE: &str = "Database";
    pub const DATABASE_NOTE: &str = "Roles defined in admin can grant privileges on every database";
    pub const PRIVILEGES: &str = "Privileges";
    pub const PRIVILEGES_NOTE: &str = "mongosh syntax; collection \"\" means every collection of the database";
    pub const PRIVILEGES_EXAMPLE: &str = "[\n  { resource: { db: \"shop\", collection: \"orders\" }, actions: [\"find\", \"insert\", \"update\"] },\n  { resource: { db: \"shop\", collection: \"\" }, actions: [\"find\"] }\n]";
    pub const INHERITS: &str = "Inherits";
    pub const BUTTON: &str = "Create role";

    #[must_use]
    pub fn plan(role: &str) -> String {
        format!("Create the role {role}")
    }

    pub const EMPTY_NAME: &str = "Enter the name of the role.";

    #[must_use]
    pub fn privileges_error(message: &str) -> String {
        format!("Privileges: {message}")
    }

    pub const NOT_A_LIST: &str =
        "Privileges must be an array: [{ resource: { db: \"shop\", collection: \"\" }, actions: [\"find\"] }]";

    #[must_use]
    pub fn created(role: &str) -> String {
        format!("Created the role {role}.")
    }

    pub const UNDO: &str =
        "It cannot be undone from the undo history: a role is not a document Datardo writes. Delete removes it.";
}

pub mod edit_role {
    #[must_use]
    pub fn title(role: &str) -> String {
        format!("Edit {role}")
    }

    pub const BUTTON: &str = "Save role";

    #[must_use]
    pub fn plan(role: &str) -> String {
        format!("Update the role {role}")
    }

    #[must_use]
    pub fn updated(role: &str) -> String {
        format!("Updated the role {role}.")
    }

    pub const BUILT_IN: &str = "Built-in roles can't be changed.";

    #[must_use]
    pub fn gone(role: &str) -> String {
        format!("The role {role} no longer exists.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: a role is not a document Datardo writes. The role's Raw, copied before, has the privileges and the roles it had.";
}

pub mod delete_role {
    #[must_use]
    pub fn question(role: &str) -> String {
        format!("Delete the role {role}?")
    }

    pub const DETAIL: &str = "The users and roles that have it lose its privileges. This can't be undone.";
    pub const BUTTON: &str = "Delete";

    #[must_use]
    pub fn plan(role: &str) -> String {
        format!("Delete the role {role}")
    }

    #[must_use]
    pub fn deleted(role: &str) -> String {
        format!("Deleted the role {role}.")
    }

    pub const UNDO: &str = "It cannot be undone from the undo history: a role is not a document Datardo writes, and the server forgets who had it.";
}

#[must_use]
pub fn read_only(connection: &str) -> String {
    format!("The connection {connection} is read-only: users and roles can't be changed.")
}

/// What only the window says: the names of its regions and of the controls that have no text of their own.
pub mod window {
    pub const SECTION_BAR: &str = "Sections of Users and roles";
    pub const TOOLBAR: &str = "Users and roles";
    pub const ROW_MENU: &str = "Actions of";
    pub const EMPTY_LINE: &str = "Select a user or a role to see it here.";
    pub const ROLE: &str = "Role";
    pub const ROLE_DATABASE: &str = "Database of the role";
    pub const GRANT_DATABASE: &str = "Database of the role to grant";
}

pub mod commands {
    pub const SHOW: &str = "Users and roles";
    pub const CREATE: &str = "Create user…";
    pub const CHANGE_PASSWORD: &str = "Change password…";
    pub const GRANT_ROLE: &str = "Grant role";
    pub const REVOKE_ROLE: &str = "Revoke role…";
    pub const DELETE: &str = "Delete user…";
    pub const CREATE_ROLE: &str = "Create role…";
    pub const EDIT_ROLE: &str = "Edit role…";
    pub const DELETE_ROLE: &str = "Delete role…";
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn counts_users_and_roles_with_thousands() {
        assert_eq!(users::count(12, 12), "12 users");
        assert_eq!(users::count(1, 1), "1 user");
        assert_eq!(users::count(3, 1200), "3 of 1,200 users");
        assert_eq!(roles::count(2, 6), "2 custom roles, 6 built-in");
        assert_eq!(roles::count(1, 0), "1 custom role");
        assert_eq!(signed_in::as_("app@admin", ""), "Connected as app@admin");
    }
}
