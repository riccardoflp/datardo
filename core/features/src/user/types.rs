//! Ported from `src/features/user/types.ts`
//! What the cards of the user area share: a user and a role as the reads return them, where a feature acts (the
//! connection, how it is now, and the database where the user or the role is defined), and the readers of the
//! arguments a feature is started with.
//!
//! A feature of this area is started with `args.connection` and `args.database`, the database of the user or of the
//! role, and `args.user` or `args.role`, its name; or on the target, a database of a connection. Values cross as
//! canonical Extended JSON (R5.5).

use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{Answers, Context, Decided, Failure};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::target::Target;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A JSON object, as a reader of arguments and replies sees it.
pub type JsonRecord = JsonObject;

/// Whether a value is a JSON object (not an array, not null).
#[must_use]
pub fn is_record(value: &Json) -> bool {
    value.is_object()
}

/// One role, by its name and the database where it is defined: `read@reporting`.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct RoleRef {
    /// Its name.
    pub role: String,
    /// Its database.
    pub db: String,
}

impl RoleRef {
    /// A role of a database.
    #[must_use]
    pub fn new(role: &str, db: &str) -> Self {
        Self { role: role.to_owned(), db: db.to_owned() }
    }
}

/// A user by its name and its database: `app@shop`.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct UserRef {
    /// Its name.
    pub user: String,
    /// Its database.
    pub db: String,
}

/// What a role allows on one resource: the text of the resource (`shop.*`), its actions, and the resource as sent.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Privilege {
    /// The text of the resource.
    pub resource: String,
    /// The actions.
    pub actions: Vec<String>,
    /// The privilege as the server reported it, `{ resource, actions }`, to be sent back the same.
    pub document: Json,
}

/// A server user, as `user.list` returns it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    /// Its name.
    pub user: String,
    /// Its database.
    pub db: String,
    /// Its roles.
    pub roles: Vec<RoleRef>,
    /// Its mechanisms.
    pub mechanisms: Vec<String>,
    /// Its custom data, when it has some, as canonical Extended JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data: Option<Json>,
    /// The whole document the server returned, as canonical Extended JSON.
    pub document: JsonRecord,
}

/// A role, built-in or custom, as `user.list-roles` returns it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    /// Its name.
    pub role: String,
    /// Its database.
    pub db: String,
    /// Whether MongoDB provides it.
    pub is_builtin: bool,
    /// Its own privileges, without those it inherits.
    pub privileges: Vec<Privilege>,
    /// The roles it inherits directly.
    pub roles: Vec<RoleRef>,
    /// The whole document the server returned.
    pub document: JsonRecord,
}

impl Role {
    /// The role as a reference.
    #[must_use]
    pub fn reference(&self) -> RoleRef {
        RoleRef::new(&self.role, &self.db)
    }
}

/// Who the connection is signed in as, as `user.signed-in` returns it; both empty when it did not sign in.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct SignedInUser {
    /// The users.
    pub users: Vec<UserRef>,
    /// Their roles.
    pub roles: Vec<RoleRef>,
}

/// `role@database`, the whole name of a role (`user.role-reference`, rule 1).
#[must_use]
pub fn role_key(role: &RoleRef) -> String {
    format!("{}@{}", role.role, role.db)
}

/// `name@database`, the whole name of a user.
#[must_use]
pub fn user_key(user: &UserRef) -> String {
    format!("{}@{}", user.user, user.db)
}

/// Whether two references name the same role.
#[must_use]
pub fn is_same_role(first: &RoleRef, second: &RoleRef) -> bool {
    first.role == second.role && first.db == second.db
}

/// Whether the connection is signed in as the user; "no" when it is not known (`user.signed-in`).
#[must_use]
pub fn is_signed_in_as(signed_in: Option<&SignedInUser>, user: &UserRef) -> bool {
    signed_in.is_some_and(|signed_in| signed_in.users.iter().any(|each| each.user == user.user && each.db == user.db))
}

/// Where a feature of this area acts: a database of a saved connection, with how the connection is now (D14).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPlace {
    /// The connection.
    pub connection: ConnectionId,
    /// The name of the connection, or its identifier when it is no longer saved.
    pub connection_name: String,
    /// Whether it is read-only.
    pub read_only: bool,
    /// The database where the user or the role is defined.
    pub database: String,
}

/// The arguments a feature was started with, as an object; empty when there are none.
#[must_use]
pub fn start_args(answers: &Answers) -> JsonRecord {
    answers.get("args").and_then(Json::as_object).cloned().unwrap_or_default()
}

/// A text of an object, or `None`.
#[must_use]
pub fn text_of<'a>(fields: &'a JsonRecord, name: &str) -> Option<&'a str> {
    fields.get(name).and_then(Json::as_str)
}

/// A text answer, or `None` when the question was not answered.
#[must_use]
pub fn answer_text<'a>(answers: &'a Answers, key: &str) -> Option<&'a str> {
    answers.get(key).and_then(Json::as_str)
}

/// The database and the connection a feature acts on: `args.connection` and `args.database`, else the target's.
/// Every control that starts a feature of this area names them, so a start without them is a fault of the caller.
///
/// # Errors
/// When there is no connection, or no database.
pub fn required_place(context: &Context, answers: &Answers) -> Decided<UserPlace> {
    let place = connection_place(context, answers)?;
    if place.database.is_empty() {
        return Err(Failure::new(format!("{} is started on a database of a connection.", context.feature)));
    }
    Ok(place)
}

/// The connection a feature acts on, with the database chosen in the page as its database: empty with **All
/// databases**, for the dialogs that ask where to create a user or a role.
///
/// # Errors
/// When there is no connection.
pub fn connection_place(context: &Context, answers: &Answers) -> Decided<UserPlace> {
    let args = start_args(answers);
    let target = &context.target;
    let connection =
        text_of(&args, "connection").map(str::to_owned).or_else(|| target.connection().map(|id| id.0.clone()));
    let database = if args.get("database") == Some(&Json::Null) {
        String::new()
    } else {
        text_of(&args, "database").map(str::to_owned).unwrap_or_else(|| match target {
            Target::Database { database, .. } => database.clone(),
            _ => String::new(),
        })
    };
    let Some(connection) = connection else {
        return Err(Failure::new(format!("{} is started on a connection.", context.feature)));
    };
    let saved = context.state.connections.saved.iter().find(|each| each.saved.id.0 == connection);
    Ok(UserPlace {
        connection_name: saved.map_or_else(|| connection.clone(), |saved| saved.saved.name.clone()),
        read_only: saved.is_some_and(|saved| saved.saved.read_only),
        connection: ConnectionId::from(connection),
        database,
    })
}

/// A text argument the feature cannot do without, such as the name of the user it is started on.
///
/// # Errors
/// When the argument is missing.
pub fn required_text(context: &Context, answers: &Answers, name: &str) -> Decided<String> {
    text_of(&start_args(answers), name)
        .map(str::to_owned)
        .ok_or_else(|| Failure::new(format!("{} is started with {name}.", context.feature)))
}

/// A role of arguments or answers: `{ role, db }`, `"read"` in `database`, or `read@reporting`.
#[must_use]
pub fn role_of(value: &Json, database: &str) -> Option<RoleRef> {
    if let Json::String(text) = value {
        let text = js_trim(text);
        if text.is_empty() {
            return None;
        }
        return Some(match text.rfind('@') {
            Some(at) if at > 0 => {
                let db = js_trim(text.get(at + 1..).unwrap_or(""));
                RoleRef::new(js_trim(text.get(..at).unwrap_or("")), if db.is_empty() { database } else { db })
            }
            _ => RoleRef::new(text, database),
        });
    }
    let record = value.as_object()?;
    let role = record.get("role").and_then(Json::as_str).map_or("", js_trim);
    let db = record.get("db").and_then(Json::as_str).map(js_trim).filter(|db| !db.is_empty()).unwrap_or(database);
    (!role.is_empty()).then(|| RoleRef::new(role, db))
}

/// The rows of roles of a dialog (`user.create`'s **Roles**, `user.create-role`'s **Inherits**): an array of `{ role,
/// db }` from the rows, or a text of roles written whole and separated by commas (`readWrite@shop,
/// clusterMonitor@admin`, a bare name being in `database`). Rows with no role are left out.
#[must_use]
pub fn roles_of(value: &Json, database: &str) -> Vec<RoleRef> {
    let items: Vec<Json> = match value {
        Json::Array(items) => items.clone(),
        Json::String(text) => text.split(',').map(|part| Json::String(part.to_owned())).collect(),
        _ => vec![],
    };
    items.iter().filter_map(|item| role_of(item, database)).collect()
}

/// How long a command of this area may take on the server, in milliseconds (Datardo's choice, R9.2).
pub const COMMAND_TIME_LIMIT_MS: u64 = 30_000;

/// A command run on a database: `db.getSiblingDB("shop").runCommand({ usersInfo: 1 })`.
#[must_use]
pub fn command_request(database: &str, body: Json) -> EngineRequest {
    EngineRequest::Mongodb(MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "runCommand".to_owned(),
        arguments: vec![body],
        limit: None,
        time_limit_ms: Some(COMMAND_TIME_LIMIT_MS),
        session: None,
    })
}

/// `1` as canonical Extended JSON, as the commands of this area send it.
#[must_use]
pub fn one() -> Json {
    json!({ "$numberInt": "1" })
}

/// The texts of a list of a reply; empty when it is not one.
#[must_use]
pub fn texts_of(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map_or_else(Vec::new, |items| items.iter().filter_map(Json::as_str).map(str::to_owned).collect())
}

/// The objects of a list of a reply; empty when it is not one.
#[must_use]
pub fn records_of(value: Option<&Json>) -> Vec<&JsonRecord> {
    value.and_then(Json::as_array).map_or_else(Vec::new, |items| items.iter().filter_map(Json::as_object).collect())
}

/// A connection of a Read's arguments.
///
/// # Errors
/// When neither the arguments nor the target name one.
pub fn connection_of_args(args: &Json, context: &Context) -> Decided<ConnectionId> {
    args.get("connection")
        .and_then(Json::as_str)
        .map(ConnectionId::from)
        .or_else(|| context.target.connection().cloned())
        .ok_or_else(|| Failure::new(format!("{} is read on a connection.", context.feature)))
}

/// A control of the page or the inspector: a feature it starts, or a text it copies.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum UserControl {
    /// A control that starts a feature.
    Start {
        /// Its text.
        label: String,
        /// Its tooltip.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        /// The control's identifier, written whole, as `data-feature` carries it.
        element: String,
        /// The feature.
        feature: String,
        /// On what.
        target: Target,
        /// With what.
        args: Json,
    },
    /// A control that copies a text.
    Copy {
        /// Its text.
        label: String,
        /// What it copies.
        text: String,
    },
}

/// What the controls of a user or a role start with: its connection, its database and its name.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Started {
    /// The connection.
    pub connection: ConnectionId,
    /// The database.
    pub database: String,
}

/// The identifiers of a control: its element, its feature, and its tooltip.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ControlIds<'a> {
    /// The element, written whole.
    pub element: &'a str,
    /// The feature.
    pub feature: &'a str,
    /// The tooltip.
    pub tooltip: Option<&'a str>,
}

/// A control that starts a feature on the database of a user or a role, named in its arguments. Its target is the
/// connection, so that the Log names the database of each step whole: `db.getSiblingDB("shop")`.
#[must_use]
pub fn start_control(label: &str, ids: ControlIds<'_>, on: &Started, args: JsonRecord) -> UserControl {
    let mut all = JsonRecord::new();
    all.insert("connection".to_owned(), Json::String(on.connection.0.clone()));
    all.insert("database".to_owned(), Json::String(on.database.clone()));
    all.extend(args);
    UserControl::Start {
        label: label.to_owned(),
        tooltip: ids.tooltip.map(str::to_owned),
        element: ids.element.to_owned(),
        feature: ids.feature.to_owned(),
        target: Target::Connection { connection: on.connection.clone() },
        args: Json::Object(all),
    }
}

/// Roles written whole and separated by commas, as the rows of a dialog start: `readWrite@shop, read@reporting`.
#[must_use]
pub fn roles_text(roles: &[RoleRef]) -> String {
    roles.iter().map(role_key).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::json::to_json;

    #[test]
    fn reads_a_role_from_a_text_or_an_object() {
        assert_eq!(role_of(&json!(" read@reporting "), "shop"), Some(RoleRef::new("read", "reporting")));
        assert_eq!(role_of(&json!("read@ "), "shop"), Some(RoleRef::new("read", "shop")));
        assert_eq!(role_of(&json!("@admin"), "shop"), Some(RoleRef::new("@admin", "shop")));
        assert_eq!(role_of(&json!("readWrite"), "shop"), Some(RoleRef::new("readWrite", "shop")));
        assert_eq!(role_of(&json!(" "), "shop"), None);
        assert_eq!(role_of(&json!({ "role": " read ", "db": "" }), "shop"), Some(RoleRef::new("read", "shop")));
        assert_eq!(role_of(&json!({ "role": "" }), "shop"), None);
        assert_eq!(
            roles_of(&json!("readWrite@shop, clusterMonitor@admin,, read"), "crm"),
            vec![
                RoleRef::new("readWrite", "shop"),
                RoleRef::new("clusterMonitor", "admin"),
                RoleRef::new("read", "crm"),
            ]
        );
    }

    #[test]
    fn starts_a_control_on_the_connection_with_the_database_in_its_arguments() {
        let on = Started { connection: ConnectionId::from("c-local"), database: "shop".to_owned() };
        let mut args = JsonRecord::new();
        args.insert("user".to_owned(), json!("app"));
        let ids = ControlIds { element: "user.delete@row-menu", feature: "user.delete", tooltip: None };
        assert_eq!(
            to_json(&start_control("Delete", ids, &on, args)),
            json!({
                "kind": "start",
                "label": "Delete",
                "element": "user.delete@row-menu",
                "feature": "user.delete",
                "target": { "kind": "connection", "connection": "c-local" },
                "args": { "connection": "c-local", "database": "shop", "user": "app" },
            })
        );
        assert_eq!(
            to_json(&command_request("shop", json!({ "usersInfo": one() }))),
            json!({
                "engine": "mongodb",
                "database": "shop",
                "method": "runCommand",
                "arguments": [{ "usersInfo": { "$numberInt": "1" } }],
                "timeLimitMs": 30_000,
            })
        );
    }
}
