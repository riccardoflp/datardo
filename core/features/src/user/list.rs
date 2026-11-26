//! Ported from `src/features/user/list.ts`
//! Feature: user.list — the users of one database, `db.getSiblingDB("shop").runCommand({ usersInfo: 1 })`, or of all
//! of them, `db.getSiblingDB("admin").runCommand({ usersInfo: { forAllDBs: true } })`, sorted by database and then by
//! name. Started with `{ connection, database }`, the database `null` (or absent) for **All databases**. The server
//! returns no password and no credentials with these commands. A server that refuses the command gives its message as
//! the error of the users, which the page shows in place of their table; the roles are read apart
//! (`user.list-roles`). Ported from Mongoster's `load`, `toUser` and `roleRef`.

use datardo_shared::js::locale_compare;
use super::types::{JsonRecord, RoleRef, User, command_request, connection_of_args, one, records_of, texts_of};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;
use serde_json::json;
use std::cmp::Ordering;

/// The database asked for: a name, or `None` for **All databases**.
#[must_use]
pub fn database_of_args(args: &Json) -> Option<&str> {
    args.get("database").and_then(Json::as_str).filter(|database| !database.is_empty())
}

/// Feature: user.list — `usersInfo: 1` to the database chosen, or `usersInfo: { forAllDBs: true }` to `admin`.
///
/// # Errors
/// When no connection is named.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = connection_of_args(args, context)?;
    let database = database_of_args(args);
    let body = match database {
        None => json!({ "usersInfo": { "forAllDBs": true } }),
        Some(_) => json!({ "usersInfo": one() }),
    };
    let request = command_request(database.unwrap_or("admin"), body);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection, request }],
        failed_requests: None,
    }))
}

/// A role of a reply: a bare name is in the database of the user or the role that has it.
#[must_use]
pub fn role_of_reply(value: &Json, database: &str) -> RoleRef {
    if let Json::String(role) = value {
        return RoleRef::new(role, database);
    }
    let text = |name: &str| value.get(name).and_then(Json::as_str);
    RoleRef::new(text("role").unwrap_or(""), text("db").unwrap_or(database))
}

/// The roles of a reply's list, each with its database.
#[must_use]
pub fn roles_of_reply(value: Option<&Json>, database: &str) -> Vec<RoleRef> {
    value
        .and_then(Json::as_array)
        .map_or_else(Vec::new, |items| items.iter().map(|item| role_of_reply(item, database)).collect())
}

fn user_of(document: &JsonRecord) -> User {
    let text = |name: &str| document.get(name).and_then(Json::as_str).unwrap_or("").to_owned();
    let db = text("db");
    User {
        user: text("user"),
        roles: roles_of_reply(document.get("roles"), &db),
        db,
        mechanisms: texts_of(document.get("mechanisms")),
        custom_data: document.get("customData").cloned(),
        document: document.clone(),
    }
}

/// Sorted by database, then by name, as the page lists them.
#[must_use]
pub fn by_database_and_name(first: &User, second: &User) -> Ordering {
    locale_compare(&first.db, &second.db).then_with(|| locale_compare(&first.user, &second.user))
}

/// The users of the replies, sorted by database and then by name.
#[must_use]
pub fn users(replies: &[Json]) -> Vec<User> {
    let mut users: Vec<User> =
        records_of(replies.first().and_then(|reply| reply.get("users"))).into_iter().map(user_of).collect();
    users.sort_by(by_database_and_name);
    users
}

/// Feature: user.list — the users of the reply, sorted by database and then by name.
///
/// # Errors
/// None: a reply that is not one gives no users.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(serde_json::to_value(users(&replies))?)
}

/// The feature, as the runner starts it.
pub const LIST: ReadFeature = ReadFeature { id: "user.list", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_list {
        use super::super::*;
        use crate::user::testing::{context_on, local_id, recorded, sent};

        #[test]
        fn sends_users_info_1_to_shop_and_users_info_for_all_dbs_to_admin_with_all_databases() {
            let context = context_on("user.list");
            assert_eq!(
                sent(request(&context, &json!({ "connection": local_id(), "database": "shop" })).unwrap()),
                vec![("shop".to_owned(), json!({ "usersInfo": { "$numberInt": "1" } }))]
            );
            assert_eq!(
                sent(request(&context, &json!({ "connection": local_id(), "database": null })).unwrap()),
                vec![("admin".to_owned(), json!({ "usersInfo": { "forAllDBs": true } }))]
            );
        }

        #[test]
        fn returns_the_users_sorted_by_database_and_then_by_name() {
            let listed = users(&[recorded("usersInfo-all")]);
            let names: Vec<String> = listed.iter().map(|user| format!("{}@{}", user.user, user.db)).collect();
            assert_eq!(names, vec!["app@admin", "bob@admin", "zoe@admin", "app@shop"]);
        }

        #[test]
        fn keeps_the_roles_of_a_user_and_gives_no_mechanisms_to_one_reported_without() {
            let listed = users(&[recorded("usersInfo-shop")]);
            let app = &listed[0];
            assert_eq!(
                app.roles,
                vec![
                    RoleRef::new("reader", "shop"),
                    RoleRef::new("readWrite", "shop"),
                    RoleRef::new("read", "reporting"),
                ]
            );
            assert_eq!(app.mechanisms, vec!["SCRAM-SHA-1", "SCRAM-SHA-256"]);
            let bare = users(&[json!({ "users": [{ "user": "old", "db": "shop", "roles": ["read"] }] })]);
            assert!(bare[0].mechanisms.is_empty());
            assert_eq!(bare[0].roles, vec![RoleRef::new("read", "shop")]);
        }

        #[test]
        fn returns_the_custom_data_with_its_date_as_a_date() {
            let listed = users(&[recorded("usersInfo-shop")]);
            assert_eq!(
                listed[0].custom_data,
                Some(json!({ "team": "billing", "since": { "$date": { "$numberLong": "1768003200000" } } }))
            );
            let written = serde_json::to_string(&listed[0].document).unwrap();
            assert!(!written.contains("credentials") && !written.contains("pwd"));
        }

        #[test]
        fn writes_a_user_as_typescript_does() {
            let parsed = parse(
                &[Reply::Mongo(json!({ "users": [{ "user": "old", "db": "shop", "roles": ["read"] }] }))],
                &json!(null),
            );
            assert_eq!(
                parsed.unwrap(),
                json!([{
                    "user": "old",
                    "db": "shop",
                    "roles": [{ "role": "read", "db": "shop" }],
                    "mechanisms": [],
                    "document": { "user": "old", "db": "shop", "roles": ["read"] },
                }])
            );
        }
    }
}
