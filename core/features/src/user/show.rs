//! Ported from `src/features/user/show.ts`
//! Feature: user.show
//!
//! The Users and roles page of a MongoDB connection, in a tab of its own, one per connection: the section bar
//! (**Users**, **Roles**), the toolbar (**Database**, the filter, **Refresh**), who the connection is signed in as, and
//! the table of each section with its count, its empty state and its error. The filter narrows both tables as it is
//! typed, without reading again. `view` says what is shown; `page/reads.rs` says what is read and when; `plan` is what
//! the tree's database menu and Go to start: the tab of the page, with the database asked for as its section (a tab of
//! the page is one per connection, and its section is what each request gives an open tab). Ported from Mongoster's
//! `UsersPanel`, `load`, `renderUsers` and `renderRoles`.

use super::privilege_summary::privilege_summary;
use super::role_reference::role_label;
use super::signed_in::{SignedInRead, signed_in_text};
use super::text;
use super::types::{
    ControlIds, JsonRecord, Role, Started, User, UserControl, UserRef, is_signed_in_as, role_key, start_args,
    start_control, text_of, user_key,
};
use crate::nav::types::app_plan;
use crate::palette::sources::connection_page_shows;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::{js_trim, locale_compare};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};

/// The page's name in a tab and in its path.
pub const USERS_PAGE: &str = "users";

/// The two sections of the page.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsersSection {
    /// **Users**.
    Users,
    /// **Roles**.
    Roles,
}

/// What a table of the page holds: what was read (kept while it is read again), or the server's message.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ListState<T> {
    /// What was read.
    pub items: Vec<T>,
    /// Whether it is being read.
    pub loading: bool,
    /// The server's message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsersPageState {
    /// The connection.
    pub connection: ConnectionId,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The section shown.
    pub section: UsersSection,
    /// The database chosen; `None` for **All databases**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The filter typed.
    pub filter: String,
    /// **Built-in roles**.
    pub built_in: bool,
    /// What `listDatabases` answered; `None` when it was refused or not read yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Vec<String>>,
    /// The users.
    pub users: ListState<User>,
    /// The roles.
    pub roles: ListState<Role>,
    /// Who the connection is signed in as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<SignedInRead>,
}

/// The databases **Database** offers: `admin`, those listed and those of the users and roles read, and the one chosen.
#[must_use]
pub fn databases_offered(state: &UsersPageState) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        if !names.iter().any(|each| each == name) {
            names.push(name.to_owned());
        }
    };
    add("admin");
    state.listed.iter().flatten().for_each(|name| add(name));
    state.users.items.iter().for_each(|user| add(&user.db));
    state.roles.items.iter().for_each(|role| add(&role.db));
    if let Some(database) = &state.database {
        add(database);
    }
    names.retain(|name| name != "local" && name != "config");
    names.sort_by(|a, b| locale_compare(a, b));
    names
}

/// `filter.trim().toLowerCase()`.
fn needle_of(filter: &str) -> String {
    js_trim(filter).to_lowercase()
}

/// Whether a user matches the filter: in its `name@database`, one of its roles written whole, or a mechanism.
#[must_use]
pub fn is_user_shown(user: &User, filter: &str) -> bool {
    let needle = needle_of(filter);
    needle.is_empty()
        || std::iter::once(user_key(&UserRef { user: user.user.clone(), db: user.db.clone() }))
            .chain(user.roles.iter().map(role_key))
            .chain(user.mechanisms.iter().cloned())
            .any(|each| each.to_lowercase().contains(&needle))
}

/// Whether a role matches the filter: in its `name@database`, a role it inherits, a resource or an action.
#[must_use]
pub fn is_role_shown(role: &Role, filter: &str) -> bool {
    let needle = needle_of(filter);
    let words = std::iter::once(role_key(&role.reference())).chain(role.roles.iter().map(role_key)).chain(
        role.privileges
            .iter()
            .flat_map(|privilege| std::iter::once(&privilege.resource).chain(&privilege.actions).cloned()),
    );
    needle.is_empty() || words.into_iter().any(|each| each.to_lowercase().contains(&needle))
}

/// A row of **Users**.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRow {
    /// The name.
    pub user: String,
    /// *you*, for the user the connection is signed in as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub you: Option<&'static str>,
    /// The database.
    pub database: String,
    /// The roles.
    pub roles: String,
    /// The roles whole, one per line.
    pub roles_tooltip: String,
    /// The mechanisms.
    pub mechanisms: String,
    /// **Password…** and **Delete**, in the row's menu and its `…` button; none on a read-only connection.
    pub menu: Vec<UserControl>,
}

/// A row of **Roles**.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRow {
    /// The name.
    pub role: String,
    /// *built-in*, for a role MongoDB provides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub built_in: Option<&'static str>,
    /// The database.
    pub database: String,
    /// The summary of its privileges.
    pub privileges: String,
    /// The same.
    pub privileges_tooltip: String,
    /// The roles it inherits.
    pub inherits: String,
    /// The roles it inherits whole, one per line.
    pub inherits_tooltip: String,
    /// How many of the users listed have it; empty for none.
    pub users: String,
    /// **Edit…** and **Delete** for a custom role on a connection that is not read-only.
    pub menu: Vec<UserControl>,
}

/// **Built-in roles**, in the section of the roles.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct BuiltInField {
    /// Its label.
    pub label: &'static str,
    /// Its tooltip.
    pub tooltip: &'static str,
    /// Whether it is ticked.
    pub checked: bool,
}

/// A section's table: its rows, or what takes their place.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionView<Row> {
    /// **Create user…** or **Create role…**; absent on a read-only connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create: Option<UserControl>,
    /// **Built-in roles**: in the section of the roles only, where it always is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub built_in: Option<BuiltInField>,
    /// The count.
    pub count: String,
    /// The rows.
    pub rows: Vec<Row>,
    /// The rows are dimmed while they are read again.
    pub dimmed: bool,
    /// What takes the place of the rows when there are none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The server's message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A section of the section bar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SectionChoice {
    /// The section.
    pub section: UsersSection,
    /// Its label.
    pub label: &'static str,
    /// Whether it is shown.
    pub chosen: bool,
}

/// A choice of **Database**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DatabaseChoice {
    /// The database; `''` for **All databases**.
    pub value: String,
    /// Its label.
    pub label: String,
}

/// **Database**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct DatabaseField {
    /// *Database*.
    pub label: &'static str,
    /// The database chosen; `''` for **All databases**.
    pub value: String,
    /// The choices.
    pub choices: Vec<DatabaseChoice>,
}

/// The filter.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FilterField {
    /// Its placeholder.
    pub placeholder: &'static str,
    /// What is typed.
    pub value: String,
}

/// **Refresh**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RefreshButton {
    /// Its label.
    pub label: &'static str,
    /// Its tooltip.
    pub tooltip: &'static str,
}

/// The toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Toolbar {
    /// **Database**.
    pub database: DatabaseField,
    /// The filter.
    pub filter: FilterField,
    /// **Refresh**.
    pub refresh: RefreshButton,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsersPageView {
    /// *Users and roles*.
    pub title: &'static str,
    /// **Users** and **Roles**.
    pub section_bar: Vec<SectionChoice>,
    /// The toolbar.
    pub toolbar: Toolbar,
    /// Who the connection is signed in as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<String>,
    /// **Users**.
    pub users: SectionView<UserRow>,
    /// **Roles**.
    pub roles: SectionView<RoleRow>,
    /// Whether the connection is read-only.
    pub read_only: bool,
}

fn record_of(name: &str, value: Json) -> JsonRecord {
    let mut record = JsonRecord::new();
    record.insert(name.to_owned(), value);
    record
}

fn user_row(state: &UsersPageState, user: &User) -> UserRow {
    let on = Started { connection: state.connection.clone(), database: user.db.clone() };
    let signed_in = match &state.signed_in {
        Some(SignedInRead::Read { signed_in }) => Some(signed_in),
        _ => None,
    };
    let args = || record_of("user", Json::String(user.user.clone()));
    let menu = if state.read_only {
        Vec::new()
    } else {
        vec![
            start_control(
                text::menu::PASSWORD,
                ControlIds {
                    element: "user.change-password@row-menu",
                    feature: "user.change-password",
                    tooltip: Some(text::menu::PASSWORD_TOOLTIP),
                },
                &on,
                args(),
            ),
            start_control(
                text::menu::DELETE,
                ControlIds {
                    element: "user.delete@row-menu",
                    feature: "user.delete",
                    tooltip: Some(text::menu::DELETE_USER_TOOLTIP),
                },
                &on,
                args(),
            ),
        ]
    };
    let reference = UserRef { user: user.user.clone(), db: user.db.clone() };
    UserRow {
        user: user.user.clone(),
        you: is_signed_in_as(signed_in, &reference).then_some(text::users::YOU),
        database: user.db.clone(),
        roles: if user.roles.is_empty() {
            text::users::NO_ROLES.to_owned()
        } else {
            user.roles.iter().map(|role| role_label(role, &user.db)).collect::<Vec<_>>().join(", ")
        },
        roles_tooltip: user.roles.iter().map(role_key).collect::<Vec<_>>().join("\n"),
        mechanisms: user.mechanisms.join(", "),
        menu,
    }
}

fn role_row(state: &UsersPageState, role: &Role) -> RoleRow {
    let on = Started { connection: state.connection.clone(), database: role.db.clone() };
    let key = role_key(&role.reference());
    let holders = state.users.items.iter().filter(|user| user.roles.iter().any(|each| role_key(each) == key)).count();
    let summary = privilege_summary(&role.privileges, &role.roles);
    let args = || record_of("role", Json::String(role.role.clone()));
    let menu = if state.read_only || role.is_builtin {
        Vec::new()
    } else {
        vec![
            start_control(
                text::menu::EDIT,
                ControlIds {
                    element: "user.edit-role@row-menu",
                    feature: "user.edit-role",
                    tooltip: Some(text::menu::EDIT_TOOLTIP),
                },
                &on,
                args(),
            ),
            start_control(
                text::menu::DELETE,
                ControlIds {
                    element: "user.delete-role@row-menu",
                    feature: "user.delete-role",
                    tooltip: Some(text::menu::DELETE_ROLE_TOOLTIP),
                },
                &on,
                args(),
            ),
        ]
    };
    RoleRow {
        role: role.role.clone(),
        built_in: role.is_builtin.then_some(text::roles::BUILT_IN),
        database: role.db.clone(),
        privileges: summary.clone(),
        privileges_tooltip: summary,
        inherits: role.roles.iter().map(|each| role_label(each, &role.db)).collect::<Vec<_>>().join(", "),
        inherits_tooltip: role.roles.iter().map(role_key).collect::<Vec<_>>().join("\n"),
        users: if holders == 0 { String::new() } else { holders.to_string() },
        menu,
    }
}

/// The error of a section, or its empty state once it is read.
fn empty_or_error(error: Option<&String>, empty: Option<String>, loading: bool) -> (Option<String>, Option<String>) {
    match error {
        Some(error) => (None, Some(error.clone())),
        None if loading => (None, None),
        None => (empty, None),
    }
}

/// The control that creates a user or a role in the database chosen (`null` for **All databases**).
fn create_control(state: &UsersPageState, label: &str, ids: ControlIds<'_>) -> Option<UserControl> {
    if state.read_only {
        return None;
    }
    let on = Started { connection: state.connection.clone(), database: state.database.clone().unwrap_or_default() };
    let database = state.database.clone().map_or(Json::Null, Json::String);
    Some(start_control(label, ids, &on, record_of("database", database)))
}

fn users_section(state: &UsersPageState) -> SectionView<UserRow> {
    let all = &state.users.items;
    let shown: Vec<&User> = all.iter().filter(|user| is_user_shown(user, &state.filter)).collect();
    let empty = if !shown.is_empty() {
        None
    } else if !all.is_empty() {
        Some(text::users::NO_MATCH.to_owned())
    } else {
        Some(state.database.as_deref().map_or_else(|| text::users::NONE.to_owned(), text::users::none_in))
    };
    let (empty, error) = empty_or_error(state.users.error.as_ref(), empty, state.users.loading);
    SectionView {
        create: create_control(
            state,
            text::users::CREATE,
            ControlIds { element: "user.create@toolbar", feature: "user.create", tooltip: None },
        ),
        built_in: None,
        count: if all.is_empty() { String::new() } else { text::users::count(shown.len() as u64, all.len() as u64) },
        rows: shown.iter().map(|user| user_row(state, user)).collect(),
        dimmed: state.users.loading,
        empty,
        error,
    }
}

fn roles_section(state: &UsersPageState) -> SectionView<RoleRow> {
    let all = &state.roles.items;
    let shown: Vec<&Role> = all.iter().filter(|role| is_role_shown(role, &state.filter)).collect();
    let custom = all.iter().filter(|role| !role.is_builtin).count();
    let empty = if !shown.is_empty() {
        None
    } else if !all.is_empty() {
        Some(text::roles::NO_MATCH.to_owned())
    } else {
        Some(state.database.as_deref().map_or_else(|| text::roles::NONE.to_owned(), text::roles::none_in))
    };
    let (empty, error) = empty_or_error(state.roles.error.as_ref(), empty, state.roles.loading);
    SectionView {
        create: create_control(
            state,
            text::roles::CREATE,
            ControlIds { element: "user.create-role@toolbar", feature: "user.create-role", tooltip: None },
        ),
        built_in: Some(BuiltInField {
            label: text::toolbar::BUILT_IN,
            tooltip: text::toolbar::BUILT_IN_TOOLTIP,
            checked: state.built_in,
        }),
        count: if all.is_empty() {
            String::new()
        } else {
            text::roles::count(custom as u64, (all.len() - custom) as u64)
        },
        rows: shown.iter().map(|role| role_row(state, role)).collect(),
        dimmed: state.roles.loading,
        empty,
        error,
    }
}

/// Feature: user.show — what the page shows.
#[must_use]
pub fn view(state: &UsersPageState) -> UsersPageView {
    let mut choices = vec![DatabaseChoice { value: String::new(), label: text::toolbar::ALL_DATABASES.to_owned() }];
    choices
        .extend(databases_offered(state).into_iter().map(|name| DatabaseChoice { value: name.clone(), label: name }));
    UsersPageView {
        title: text::PAGE,
        section_bar: [(UsersSection::Users, text::sections::USERS), (UsersSection::Roles, text::sections::ROLES)]
            .into_iter()
            .map(|(section, label)| SectionChoice { section, label, chosen: section == state.section })
            .collect(),
        toolbar: Toolbar {
            database: DatabaseField {
                label: text::toolbar::DATABASE,
                value: state.database.clone().unwrap_or_default(),
                choices,
            },
            filter: FilterField { placeholder: text::toolbar::FILTER, value: state.filter.clone() },
            refresh: RefreshButton { label: text::toolbar::REFRESH, tooltip: text::toolbar::REFRESH_TOOLTIP },
        },
        signed_in: state.signed_in.as_ref().map(signed_in_text),
        users: users_section(state),
        roles: roles_section(state),
        read_only: state.read_only,
    }
}

/// The database a tab of the page was asked for: its section; **All databases** when it has none.
#[must_use]
pub fn database_of_section(section: Option<&str>) -> Option<&str> {
    section.filter(|section| !section.is_empty())
}

/// Feature: user.show — the tab of the page of the connection, on the database asked for (`args.database`).
///
/// # Errors
/// Never: the signature is the runner's.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = start_args(answers);
    let id = text_of(&args, "connection")
        .map(ConnectionId::from)
        .or_else(|| context.target.connection().or(context.state.nav.current.as_ref()).cloned());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, &id));
    let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Mongodb) else {
        return Ok(run(app_plan(text::OPEN_PLAN, Vec::new(), Vec::new())));
    };
    let database = match (text_of(&args, "database"), &context.target) {
        (Some(database), _) => database.to_owned(),
        (None, Target::Database { database, .. }) => database.clone(),
        (None, _) => String::new(),
    };
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: connection_page_shows(&connection.saved.id, USERS_PAGE),
            background: false,
            section: Some(database),
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "user.show", plan };

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::user::list_roles::{RolesRead, roles_read};
    use crate::user::testing::{context_on, local_id, plan_of, recorded};
    use crate::user::types::{Privilege, RoleRef, SignedInUser};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;
    use serde_json::json;

    pub(crate) fn user(name: &str, db: &str, roles: Vec<RoleRef>) -> User {
        let mut document = JsonRecord::new();
        document.insert("user".to_owned(), json!(name));
        document.insert("db".to_owned(), json!(db));
        User {
            user: name.to_owned(),
            db: db.to_owned(),
            roles,
            mechanisms: vec!["SCRAM-SHA-256".to_owned()],
            custom_data: None,
            document,
        }
    }

    pub(crate) fn role(name: &str, db: &str) -> Role {
        let mut document = JsonRecord::new();
        document.insert("role".to_owned(), json!(name));
        document.insert("db".to_owned(), json!(db));
        Role {
            role: name.to_owned(),
            db: db.to_owned(),
            is_builtin: false,
            privileges: Vec::new(),
            roles: Vec::new(),
            document,
        }
    }

    fn privilege(resource: &str, actions: &[&str]) -> Privilege {
        Privilege {
            resource: resource.to_owned(),
            actions: actions.iter().map(|action| (*action).to_owned()).collect(),
            document: Json::Null,
        }
    }

    pub(crate) fn app() -> User {
        user("app", "shop", vec![RoleRef::new("readWrite", "shop"), RoleRef::new("read", "reporting")])
    }

    fn twelve() -> Vec<User> {
        (0..12)
            .map(|index| {
                let db = if index < 6 { "shop" } else { "crm" };
                let granted = if index % 4 == 0 { RoleRef::new("readWrite", db) } else { RoleRef::new("read", "shop") };
                user(&format!("u{index:02}"), db, vec![granted])
            })
            .collect()
    }

    fn listed<T>(items: Vec<T>) -> ListState<T> {
        ListState { items, loading: false, error: None }
    }

    /// The page on `shop` of Local, nothing read.
    pub(crate) fn page_state() -> UsersPageState {
        UsersPageState {
            connection: ConnectionId::from(local_id()),
            read_only: false,
            section: UsersSection::Users,
            database: Some("shop".to_owned()),
            filter: String::new(),
            built_in: false,
            listed: None,
            users: listed(Vec::new()),
            roles: listed(Vec::new()),
            signed_in: None,
        }
    }

    /// The elements of the controls a view shows, in the order of its JSON.
    fn controls_of(value: &Json) -> Vec<String> {
        match value {
            Json::Object(fields) => fields
                .iter()
                .flat_map(|(key, value)| match (key.as_str(), value) {
                    ("element", Json::String(element)) => vec![element.clone()],
                    _ => controls_of(value),
                })
                .collect(),
            Json::Array(values) => values.iter().flat_map(controls_of).collect(),
            _ => Vec::new(),
        }
    }

    mod user_show {
        use super::*;

        #[test]
        fn opens_the_page_on_the_database_it_is_started_from_and_on_all_databases_from_the_pages() {
            let args = json!({ "connection": local_id(), "database": "shop" });
            let from_shop = plan_of(plan(&context_on("user.show"), &first_answers(args)));
            assert!(to_json(&from_shop).to_string().contains("\"section\":\"shop\""));
            assert_eq!(database_of_section(Some("shop")), Some("shop"));
            assert_eq!(database_of_section(Some("")), None);
            assert_eq!(database_of_section(None), None);
        }

        #[test]
        fn never_offers_local_and_config_always_admin_and_reporting_when_a_user_is_defined_there() {
            let state = UsersPageState {
                listed: Some(vec!["local".to_owned(), "config".to_owned(), "shop".to_owned()]),
                users: listed(vec![user("r", "reporting", Vec::new())]),
                ..page_state()
            };
            let values: Vec<String> =
                view(&state).toolbar.database.choices.into_iter().map(|each| each.value).collect();
            assert_eq!(values, ["", "admin", "reporting", "shop"]);
            let all_databases = UsersPageState {
                database: None,
                users: listed(vec![user("r", "reporting", Vec::new())]),
                ..page_state()
            };
            assert_eq!(databases_offered(&all_databases), ["admin", "reporting"]);
        }

        #[test]
        fn narrows_12_users_to_those_having_read_write_and_says_3_of_12_users() {
            let shown =
                view(&UsersPageState { filter: "readwrite".to_owned(), users: listed(twelve()), ..page_state() });
            let names: Vec<&str> = shown.users.rows.iter().map(|row| row.user.as_str()).collect();
            assert_eq!(names, ["u00", "u04", "u08"]);
            assert_eq!(shown.users.count, "3 of 12 users");
        }

        #[test]
        fn narrows_the_roles_by_an_action_and_by_a_resource() {
            let find = Role { privileges: vec![privilege("shop.orders", &["find"])], ..role("finder", "shop") };
            let insert = Role { privileges: vec![privilege("shop.people", &["insert"])], ..role("writer", "shop") };
            let roles = || listed(vec![find.clone(), insert.clone()]);
            let names = |filter: &str| -> Vec<String> {
                view(&UsersPageState { filter: filter.to_owned(), roles: roles(), ..page_state() })
                    .roles
                    .rows
                    .into_iter()
                    .map(|row| row.role)
                    .collect()
            };
            assert_eq!(names("find"), ["finder"]);
            assert_eq!(names("shop.orders"), ["finder"]);
        }

        #[test]
        fn tags_the_user_the_connection_is_signed_in_as_with_you() {
            let signed_in = SignedInRead::Read {
                signed_in: SignedInUser {
                    users: vec![UserRef { user: "app".to_owned(), db: "shop".to_owned() }],
                    roles: Vec::new(),
                },
            };
            let state = UsersPageState {
                signed_in: Some(signed_in),
                users: listed(vec![app(), user("bob", "shop", Vec::new())]),
                ..page_state()
            };
            let you: Vec<Option<&str>> = view(&state).users.rows.iter().map(|row| row.you).collect();
            assert_eq!(you, [Some("you"), None]);
        }

        #[test]
        fn lists_the_built_in_roles_of_shop_after_its_custom_roles_and_says_2_custom_roles_6_built_in() {
            let read = roles_read(
                &[
                    recorded("rolesInfo-shop-builtin"),
                    json!({ "roles": [{ "role": "auditor", "db": "shop", "isBuiltin": false }] }),
                ],
                &json!({ "connection": local_id(), "database": "shop", "builtIn": true }),
            );
            let roles = match read {
                RolesRead::Roles { roles } => roles,
                RolesRead::CustomRoleDatabases { .. } => Vec::new(),
            };
            let shown = view(&UsersPageState { built_in: true, roles: listed(roles), ..page_state() });
            assert_eq!(shown.roles.count, "2 custom roles, 6 built-in");
            let first: Vec<(&str, Option<&str>)> =
                shown.roles.rows.iter().take(3).map(|row| (row.role.as_str(), row.built_in)).collect();
            assert_eq!(first, [("auditor", None), ("reader", None), ("dbAdmin", Some("built-in"))]);
        }

        #[test]
        fn shows_the_message_of_a_refused_users_info_in_users_and_the_table_of_roles() {
            let shown = view(&UsersPageState {
                users: ListState {
                    items: Vec::new(),
                    loading: false,
                    error: Some("not authorized on shop".to_owned()),
                },
                roles: listed(vec![role("reader", "shop")]),
                ..page_state()
            });
            assert_eq!(shown.users.error.as_deref(), Some("not authorized on shop"));
            assert!(shown.users.rows.is_empty());
            assert_eq!(shown.users.empty, None);
            assert_eq!(shown.roles.rows.len(), 1);
        }

        #[test]
        fn shows_no_control_that_writes_on_a_read_only_connection() {
            let read_only = view(&UsersPageState {
                read_only: true,
                users: listed(vec![app()]),
                roles: listed(vec![role("reader", "shop")]),
                ..page_state()
            });
            assert_eq!(controls_of(&to_json(&read_only)), Vec::<String>::new());
            let writable = view(&UsersPageState {
                users: listed(vec![app()]),
                roles: listed(vec![role("reader", "shop")]),
                ..page_state()
            });
            assert_eq!(
                controls_of(&to_json(&writable)),
                [
                    "user.create@toolbar",
                    "user.change-password@row-menu",
                    "user.delete@row-menu",
                    "user.create-role@toolbar",
                    "user.edit-role@row-menu",
                    "user.delete-role@row-menu",
                ]
            );
        }

        #[test]
        fn gives_a_built_in_role_neither_edit_nor_delete() {
            let built_in = Role { is_builtin: true, ..role("read", "shop") };
            let shown = view(&UsersPageState { roles: listed(vec![built_in]), ..page_state() });
            assert_eq!(shown.roles.rows[0].menu, Vec::new());
        }

        #[test]
        fn writes_a_role_of_another_database_whole_in_the_row_and_the_tooltip_of_privileges_as_the_cell() {
            let ops = Role { privileges: vec![privilege("cluster", &["serverStatus"])], ..role("ops", "shop") };
            let shown = view(&UsersPageState { users: listed(vec![app()]), roles: listed(vec![ops]), ..page_state() });
            assert_eq!(shown.users.rows[0].roles, "readWrite, read@reporting");
            assert_eq!(shown.roles.rows[0].privileges_tooltip, shown.roles.rows[0].privileges);
        }

        #[test]
        fn opens_nothing_on_a_connection_that_is_not_mongodb() {
            let shown = plan_of(plan(&context_on("user.show"), &first_answers(json!({ "connection": "c-missing" }))));
            assert!(shown.steps.is_empty());
        }

        /// Datardo's own check: the page crosses as the JSON the TypeScript writes (`tests/fixtures/user/show.json`).
        #[test]
        fn writes_the_page_and_the_plan_as_the_typescript_does() {
            let expected: Json = serde_json::from_str(include_str!("../../tests/fixtures/user/show.json")).unwrap();
            let state = UsersPageState {
                listed: Some(vec!["shop".to_owned(), "crm".to_owned()]),
                users: listed(vec![app(), user("bob", "crm", Vec::new())]),
                roles: listed(vec![
                    Role {
                        privileges: vec![privilege("shop.orders", &["find", "insert"])],
                        roles: vec![RoleRef::new("read", "shop")],
                        ..role("reader", "shop")
                    },
                    Role { is_builtin: true, ..role("read", "shop") },
                ]),
                signed_in: Some(SignedInRead::Failed { message: "denied".to_owned() }),
                ..page_state()
            };
            assert_eq!(to_json(&view(&state)), expected["view"]);
            let args = json!({ "connection": local_id(), "database": "shop" });
            assert_eq!(to_json(&plan(&context_on("user.show"), &first_answers(args)).unwrap()), expected["plan"]);
        }
    }
}
