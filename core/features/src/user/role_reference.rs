//! Ported from `src/features/user/role-reference.ts`
//! Feature: user.role-reference — one role in the three forms the area needs, the label of a table (`read@reporting`,
//! or `readWrite` beside a user of its database), the whole name, and the argument of a command (`"readWrite"` or
//! `{ role: "read", db: "reporting" }`), and the names a field for a role suggests. Ported from Mongoster's
//! `rolesArg`, `refText`, `roleLabel`, `roleKey` and `ADMIN_ONLY`.

use super::types::{RoleRef, role_key};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;
use serde_json::json;

/// The built-in roles a field for a role suggests, in this order (rule 4).
pub const BUILT_IN_ROLE_NAMES: [&str; 17] = [
    "read",
    "readWrite",
    "dbAdmin",
    "dbOwner",
    "userAdmin",
    "clusterAdmin",
    "clusterManager",
    "clusterMonitor",
    "hostManager",
    "backup",
    "restore",
    "readAnyDatabase",
    "readWriteAnyDatabase",
    "userAdminAnyDatabase",
    "dbAdminAnyDatabase",
    "enableSharding",
    "root",
];

/// The built-in roles that exist in every database; the others exist only in `admin` (rule 5).
const IN_EVERY_DATABASE: [&str; 5] = ["read", "readWrite", "dbAdmin", "dbOwner", "userAdmin"];

/// Feature: user.role-reference — the whole name of a role: `read@reporting` (rule 1).
#[must_use]
pub fn role_name(role: &RoleRef) -> String {
    role_key(role)
}

/// Feature: user.role-reference — the label of a role beside a user or a role of `database`: the role alone when it
/// is of that database, the whole name otherwise (rule 2).
#[must_use]
pub fn role_label(role: &RoleRef, database: &str) -> String {
    if role.db == database { role.role.clone() } else { role_name(role) }
}

/// Feature: user.role-reference — the role as an argument of a command sent to `database`: its name when it is of
/// that database, `{ role, db }` otherwise (rule 3).
#[must_use]
pub fn role_argument(role: &RoleRef, database: &str) -> Json {
    if role.db == database { Json::String(role.role.clone()) } else { json!({ "role": role.role, "db": role.db }) }
}

/// The roles as the `roles` of a command sent to `database`.
#[must_use]
pub fn role_arguments(roles: &[RoleRef], database: &str) -> Json {
    Json::Array(roles.iter().map(|role| role_argument(role, database)).collect())
}

/// Feature: user.role-reference — the names suggested: the built-in roles in their order, then the custom roles read
/// (each given as its name and whether it is built in), each name once (rule 4).
#[must_use]
pub fn suggested_roles<'a>(custom_roles: impl IntoIterator<Item = (&'a str, bool)>) -> Vec<String> {
    let mut suggested: Vec<String> = BUILT_IN_ROLE_NAMES.iter().map(|name| (*name).to_owned()).collect();
    for (role, is_builtin) in custom_roles {
        if !is_builtin && !suggested.iter().any(|each| each == role) {
            suggested.push(role.to_owned());
        }
    }
    suggested
}

/// Feature: user.role-reference — whether a built-in role exists only in `admin`, which its field then chooses
/// (rule 5).
#[must_use]
pub fn exists_only_in_admin(name: &str) -> bool {
    let trimmed = js_trim(name);
    BUILT_IN_ROLE_NAMES.contains(&trimmed) && !IN_EVERY_DATABASE.contains(&trimmed)
}

/// The database beside a field for a role once its name is typed: `admin` for a role that exists only there.
#[must_use]
pub fn database_for_role<'a>(name: &str, database: &'a str) -> &'a str {
    if exists_only_in_admin(name) { "admin" } else { database }
}

/// Whether a role is one MongoDB provides, which cannot be changed or deleted. Outside `admin`, the built-in roles
/// are those `rolesInfo` lists with `showBuiltinRoles`: those of every database and `enableSharding`.
#[must_use]
pub fn is_built_in_role(role: &RoleRef) -> bool {
    let name = role.role.as_str();
    if role.db == "admin" {
        BUILT_IN_ROLE_NAMES.contains(&name)
    } else {
        IN_EVERY_DATABASE.contains(&name) || name == "enableSharding"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_role_reference {
        use super::super::*;

        #[test]
        fn gives_beside_a_user_or_a_role_of_a_database_the_label_and_the_argument_shown() {
            for (role, beside, label, argument) in [
                (RoleRef::new("readWrite", "shop"), "shop", "readWrite", json!("readWrite")),
                (
                    RoleRef::new("read", "reporting"),
                    "shop",
                    "read@reporting",
                    json!({ "role": "read", "db": "reporting" }),
                ),
                (
                    RoleRef::new("clusterMonitor", "admin"),
                    "shop",
                    "clusterMonitor@admin",
                    json!({ "role": "clusterMonitor", "db": "admin" }),
                ),
                (RoleRef::new("clusterMonitor", "admin"), "admin", "clusterMonitor", json!("clusterMonitor")),
                (RoleRef::new("read", "shop"), "shop", "read", json!("read")),
            ] {
                assert_eq!(role_label(&role, beside), label);
                assert_eq!(role_argument(&role, beside), argument);
            }
        }

        #[test]
        fn writes_the_whole_name_as_role_database() {
            assert_eq!(role_name(&RoleRef::new("read", "reporting")), "read@reporting");
        }

        #[test]
        fn knows_root_backup_and_read_any_database_exist_only_in_admin_and_db_owner_and_user_admin_do_not() {
            assert!(["root", "backup", "readAnyDatabase"].into_iter().all(exists_only_in_admin));
            assert!(!["dbOwner", "userAdmin", "read", "reader"].into_iter().any(exists_only_in_admin));
            assert_eq!(database_for_role("clusterMonitor", "shop"), "admin");
            assert_eq!(database_for_role("read", "shop"), "shop");
        }

        #[test]
        fn suggests_the_built_in_roles_in_order_then_reader_once_after_root() {
            let suggested = suggested_roles([("reader", false), ("reader", false), ("read", true)]);
            let mut expected: Vec<String> = BUILT_IN_ROLE_NAMES.iter().map(|name| (*name).to_owned()).collect();
            expected.push("reader".to_owned());
            assert_eq!(suggested, expected);
            let at = |name: &str| suggested.iter().position(|each| each == name);
            assert_eq!(at("reader"), at("root").map(|root| root + 1));
        }

        #[test]
        fn knows_the_roles_mongodb_provides() {
            assert!(is_built_in_role(&RoleRef::new("root", "admin")));
            assert!(is_built_in_role(&RoleRef::new("enableSharding", "shop")));
            assert!(!is_built_in_role(&RoleRef::new("root", "shop")));
            assert!(!is_built_in_role(&RoleRef::new("reader", "shop")));
        }
    }
}
