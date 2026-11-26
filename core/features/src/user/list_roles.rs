//! Ported from `src/features/user/list-roles.ts`
//! Feature: user.list-roles — the roles of one database or of all of them, custom roles first, then by database and
//! by name. With **All databases** it is read in two rounds: first
//! `db.getSiblingDB("admin").system.roles.distinct("db")`, the databases that have custom roles, then one `rolesInfo`
//! for each database asked, `admin` and those (or every database the page knows, when `admin.system.roles` cannot be
//! read). With one database chosen there is one round.
//!
//! Started with `{ connection, database, builtIn, known, customRoleDatabases }`: `database` `null` for **All
//! databases**; `known` the databases the page lists; `customRoleDatabases` what the first round answered, `null`
//! when it was refused, absent before it was read. Ported from Mongoster's `load`, `toRole` and `resourceText`.

use super::list::{database_of_args, roles_of_reply};
use datardo_shared::js::locale_compare;
use super::privilege_summary::resource_text;
use super::types::{
    COMMAND_TIME_LIMIT_MS, JsonRecord, Privilege, Role, command_request, connection_of_args, one, records_of, texts_of,
};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::cmp::Ordering;

/// What a round of the read answers: the databases that have custom roles, or the roles.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RolesRead {
    /// The databases that have custom roles.
    CustomRoleDatabases {
        /// The databases.
        databases: Vec<String>,
    },
    /// The roles.
    Roles {
        /// The roles.
        roles: Vec<Role>,
    },
}

/// What the read is started with, read from its arguments.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RolesArgs {
    /// The database chosen; `None` for **All databases**.
    pub database: Option<String>,
    /// Whether the built-in roles are listed.
    pub built_in: bool,
    /// The databases the page lists.
    pub known: Vec<String>,
    /// `Some(None)` when `admin.system.roles` could not be read; `None` before the first round.
    pub custom_role_databases: Option<Option<Vec<String>>>,
}

/// The arguments as the read takes them.
#[must_use]
pub fn roles_args(args: &Json) -> RolesArgs {
    let custom = match args.get("customRoleDatabases") {
        Some(Json::Null) => Some(None),
        Some(custom @ Json::Array(_)) => Some(Some(texts_of(Some(custom)))),
        _ => None,
    };
    RolesArgs {
        database: database_of_args(args).map(str::to_owned),
        built_in: args.get("builtIn") == Some(&Json::Bool(true)),
        known: texts_of(args.get("known")),
        custom_role_databases: custom,
    }
}

/// Whether the read is in its first round: **All databases**, before the databases with custom roles are known.
#[must_use]
pub fn is_first_round(asked: &RolesArgs) -> bool {
    asked.database.is_none() && asked.custom_role_databases.is_none()
}

/// The databases `rolesInfo` is sent to, in order, each once.
#[must_use]
pub fn databases_asked(asked: &RolesArgs) -> Vec<String> {
    if let Some(database) = &asked.database {
        return vec![database.clone()];
    }
    let others = match &asked.custom_role_databases {
        Some(None) => asked.known.as_slice(),
        Some(Some(databases)) => databases.as_slice(),
        None => &[],
    };
    let mut asked_to: Vec<String> = vec!["admin".to_owned()];
    for database in others {
        if !asked_to.contains(database) {
            asked_to.push(database.clone());
        }
    }
    asked_to
}

/// The `rolesInfo` of one database: the built-in roles with one database chosen, or of `admin` alone with all.
#[must_use]
pub fn roles_info_body(asked: &RolesArgs, database: &str) -> Json {
    let show_builtin_roles = asked.built_in && (asked.database.is_some() || database == "admin");
    json!({ "rolesInfo": one(), "showPrivileges": true, "showBuiltinRoles": show_builtin_roles })
}

fn distinct_request(connection: ConnectionId) -> ReadRequest {
    ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection,
            request: EngineRequest::Mongodb(MongoRequest {
                database: "admin".to_owned(),
                collection: Some("system.roles".to_owned()),
                method: "distinct".to_owned(),
                arguments: vec![json!("db")],
                limit: None,
                time_limit_ms: Some(COMMAND_TIME_LIMIT_MS),
                session: None,
            }),
        }],
        failed_requests: None,
    }
}

/// Feature: user.list-roles — the `distinct` of the first round, or one `rolesInfo` for each database asked.
///
/// # Errors
/// When no connection is named.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = connection_of_args(args, context)?;
    let asked = roles_args(args);
    if is_first_round(&asked) {
        return Ok(ReadStart::Request(distinct_request(connection)));
    }
    let requests = databases_asked(&asked)
        .iter()
        .map(|database| ConnectionRequest {
            connection: connection.clone(),
            request: command_request(database, roles_info_body(&asked, database)),
        })
        .collect();
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

fn privilege_of(document: &JsonRecord) -> Privilege {
    Privilege {
        resource: resource_text(document.get("resource").unwrap_or(&Json::Null)),
        actions: texts_of(document.get("actions")),
        document: Json::Object(document.clone()),
    }
}

fn role_of(document: &JsonRecord) -> Role {
    let text = |name: &str| document.get(name).and_then(Json::as_str).unwrap_or("").to_owned();
    let db = text("db");
    Role {
        role: text("role"),
        is_builtin: document.get("isBuiltin") == Some(&Json::Bool(true)),
        privileges: records_of(document.get("privileges")).into_iter().map(privilege_of).collect(),
        roles: roles_of_reply(document.get("roles"), &db),
        db,
        document: document.clone(),
    }
}

/// Custom roles first, then by database and by name, as the page lists them.
#[must_use]
pub fn by_kind_database_and_name(first: &Role, second: &Role) -> Ordering {
    first
        .is_builtin
        .cmp(&second.is_builtin)
        .then_with(|| locale_compare(&first.db, &second.db))
        .then_with(|| locale_compare(&first.role, &second.role))
}

/// The databases of the first round, or the roles of every reply, in the page's order.
#[must_use]
pub fn roles_read(replies: &[Json], args: &Json) -> RolesRead {
    if is_first_round(&roles_args(args)) {
        let databases =
            replies.first().filter(|reply| reply.is_array()).map_or_else(Vec::new, |reply| texts_of(Some(reply)));
        return RolesRead::CustomRoleDatabases { databases };
    }
    let mut roles: Vec<Role> = replies
        .iter()
        .flat_map(|reply| records_of(reply.get("roles")).into_iter().map(role_of).collect::<Vec<_>>())
        .collect();
    roles.sort_by(by_kind_database_and_name);
    RolesRead::Roles { roles }
}

/// Feature: user.list-roles — the databases of the first round, or the roles of every reply, in the page's order.
///
/// # Errors
/// None: a reply that is not one gives nothing.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(serde_json::to_value(roles_read(&replies, args))?)
}

/// The feature, as the runner starts it.
pub const LIST_ROLES: ReadFeature = ReadFeature { id: "user.list-roles", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::user::testing::{context_on, local_id, recorded, sent};

    fn args(more: Json) -> Json {
        let mut all = json!({ "connection": local_id(), "builtIn": false, "known": ["shop", "crm", "reporting"] });
        if let (Some(all), Json::Object(more)) = (all.as_object_mut(), more) {
            all.extend(more);
        }
        all
    }

    fn roles(read: RolesRead) -> Vec<Role> {
        match read {
            RolesRead::Roles { roles } => roles,
            RolesRead::CustomRoleDatabases { .. } => panic!("Expected roles"),
        }
    }

    mod user_list_roles {
        use super::*;
        use crate::user::page::reads::{PageReadInput, second_roles_read};

        fn input(built_in: bool) -> PageReadInput {
            PageReadInput {
                connection: ConnectionId::from(local_id()),
                database: None,
                built_in,
                known: vec!["shop".into(), "crm".into(), "reporting".into()],
            }
        }

        #[test]
        fn sends_one_roles_info_to_shop_without_the_built_in_roles() {
            let context = context_on("user.list");
            assert_eq!(
                sent(request(&context, &args(json!({ "database": "shop" }))).unwrap()),
                vec![(
                    "shop".to_owned(),
                    json!({ "rolesInfo": { "$numberInt": "1" }, "showPrivileges": true, "showBuiltinRoles": false })
                )]
            );
        }

        #[test]
        fn reads_the_databases_with_custom_roles_first_then_sends_roles_info_to_admin_shop_and_crm() {
            let context = context_on("user.list");
            let ReadStart::Request(first) = request(&context, &args(json!({ "database": null }))).unwrap() else {
                panic!("Expected a request")
            };
            let first = datardo_shared::json::to_json(&first);
            let asked = &first["requests"][0]["request"];
            assert_eq!(
                (&asked["database"], &asked["collection"], &asked["method"]),
                (&json!("admin"), &json!("system.roles"), &json!("distinct"))
            );
            let databases = roles_read(&[recorded("system-roles-distinct")], &args(json!({ "database": null })));
            assert_eq!(
                databases,
                RolesRead::CustomRoleDatabases { databases: vec!["admin".into(), "crm".into(), "shop".into()] }
            );
            let second = second_roles_read(&input(true), Some(&databases)).unwrap();
            let built_in = sent(request(&context, &second.args).unwrap());
            assert_eq!(
                built_in.iter().map(|(database, _)| database.as_str()).collect::<Vec<_>>(),
                vec!["admin", "crm", "shop"]
            );
            assert_eq!(
                built_in.iter().map(|(_, command)| command["showBuiltinRoles"].clone()).collect::<Vec<_>>(),
                vec![json!(true), json!(false), json!(false)]
            );
        }

        #[test]
        fn sends_roles_info_to_every_database_the_page_lists_when_admin_system_roles_cannot_be_read() {
            let context = context_on("user.list");
            let second = second_roles_read(&input(false), None).unwrap();
            let asked = sent(request(&context, &second.args).unwrap());
            assert_eq!(
                asked.iter().map(|(database, _)| database.as_str()).collect::<Vec<_>>(),
                vec!["admin", "shop", "crm", "reporting"]
            );
        }

        #[test]
        fn returns_custom_roles_first_then_by_database_and_name() {
            let asked = args(json!({ "database": null, "customRoleDatabases": ["shop"] }));
            let read = roles_read(&[recorded("rolesInfo-admin"), recorded("rolesInfo-shop-builtin")], &asked);
            let built_in_read = json!({
                "roles": [{ "role": "read", "db": "admin", "isBuiltin": true, "privileges": [], "roles": [] }],
            });
            let with_read =
                roles_read(&[recorded("rolesInfo-admin"), recorded("rolesInfo-shop"), built_in_read], &asked);
            assert!(matches!(read, RolesRead::Roles { .. }));
            let names: Vec<String> = roles(with_read).iter().map(|role| format!("{}@{}", role.role, role.db)).collect();
            assert_eq!(names, vec!["auditor@admin", "reader@shop", "read@admin"]);
        }

        #[test]
        fn gives_a_role_that_only_inherits_the_roles_it_inherits_each_with_its_database() {
            let read = roles(roles_read(&[recorded("rolesInfo-crm")], &args(json!({ "database": "crm" }))));
            let viewer = read.iter().find(|role| role.role == "viewer").unwrap();
            assert_eq!(viewer.roles, vec![crate::user::types::RoleRef::new("read", "crm")]);
            assert!(viewer.privileges.is_empty());
        }

        #[test]
        fn gives_the_resource_shop_star_to_a_privilege_on_the_collection_empty() {
            let read = roles(roles_read(&[recorded("rolesInfo-admin")], &args(json!({ "database": "admin" }))));
            let privileges: Vec<(String, Vec<String>)> =
                read[0].privileges.iter().map(|each| (each.resource.clone(), each.actions.clone())).collect();
            assert_eq!(
                privileges,
                vec![
                    ("cluster".to_owned(), vec!["serverStatus".to_owned()]),
                    ("shop.*".to_owned(), vec!["find".to_owned(), "listIndexes".to_owned()]),
                ]
            );
        }
    }

    mod user_create_role {
        use super::*;
        use crate::user::privilege_summary::privilege_summary;

        #[test]
        fn lists_the_role_created_among_the_custom_roles_with_the_summary_shop_orders_find() {
            let read = roles(roles_read(
                &[recorded("rolesInfo-shop")],
                &json!({ "connection": local_id(), "database": "shop" }),
            ));
            let reader = read.iter().find(|role| role.role == "reader").unwrap();
            assert!(!reader.is_builtin);
            assert_eq!(privilege_summary(&reader.privileges, &reader.roles), "shop.orders: find");
        }
    }
}
