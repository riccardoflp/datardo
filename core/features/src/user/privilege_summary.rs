//! Ported from `src/features/user/privilege-summary.ts`
//! Feature: user.privilege-summary — the text of a resource (`shop.orders`, `shop.*`, `cluster`, `any resource`), and
//! the one line that says what a role grants: `shop.orders: find, insert · shop.*: find, insert, update, remove +3`.
//! Ported from Mongoster's `resourceText` and `privilegeSummary`.

use super::types::{Privilege, RoleRef};
use datardo_shared::json::Json;

/// A privilege shows its first 4 actions in the summary, then `+N`.
pub const SUMMARY_ACTIONS: usize = 4;

/// A part of a resource, `*` when it is empty or missing (rule 3).
fn part(value: Option<&Json>) -> &str {
    value.and_then(Json::as_str).filter(|text| !text.is_empty()).unwrap_or("*")
}

/// Feature: user.privilege-summary — the text of a resource, by the first rule that applies.
#[must_use]
pub fn resource_text(resource: &Json) -> String {
    if let Some(record) = resource.as_object() {
        if record.get("cluster") == Some(&Json::Bool(true)) {
            return "cluster".to_owned();
        }
        if record.get("anyResource") == Some(&Json::Bool(true)) {
            return "any resource".to_owned();
        }
        if record.contains_key("db") || record.contains_key("collection") {
            return format!("{}.{}", part(record.get("db")), part(record.get("collection")));
        }
    }
    resource.to_string()
}

/// One privilege in the summary: `shop.*: find, insert, update, remove +3`.
fn privilege_text(resource: &str, actions: &[String]) -> String {
    let shown = actions.iter().take(SUMMARY_ACTIONS).map(String::as_str).collect::<Vec<_>>().join(", ");
    match actions.len().checked_sub(SUMMARY_ACTIONS).filter(|more| *more > 0) {
        Some(more) => format!("{resource}: {shown} +{more}"),
        None => format!("{resource}: {shown}"),
    }
}

/// Feature: user.privilege-summary — what a role grants on one line, its privileges in the order the server reports
/// them; `(inherited only)` or `(none)` for a role with no privileges of its own.
#[must_use]
pub fn privilege_summary(privileges: &[Privilege], roles: &[RoleRef]) -> String {
    if privileges.is_empty() {
        return if roles.is_empty() { "(none)" } else { "(inherited only)" }.to_owned();
    }
    privileges
        .iter()
        .map(|privilege| privilege_text(&privilege.resource, &privilege.actions))
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_privilege_summary {
        use super::super::*;
        use serde_json::json;

        fn privilege(resource: &str, actions: &[&str]) -> Privilege {
            Privilege {
                resource: resource.to_owned(),
                actions: actions.iter().map(|each| (*each).to_owned()).collect(),
                document: Json::Null,
            }
        }

        #[test]
        fn writes_the_resource_as_its_text() {
            for (resource, shown) in [
                (json!({ "db": "shop", "collection": "orders" }), "shop.orders"),
                (json!({ "db": "shop", "collection": "" }), "shop.*"),
                (json!({ "db": "", "collection": "users" }), "*.users"),
                (json!({ "db": "", "collection": "" }), "*.*"),
                (json!({ "cluster": true }), "cluster"),
                (json!({ "anyResource": true }), "any resource"),
                (json!({ "system_buckets": "metrics" }), "{\"system_buckets\":\"metrics\"}"),
            ] {
                assert_eq!(resource_text(&resource), shown);
            }
        }

        #[test]
        fn gives_the_summaries_of_the_examples() {
            let orders = privilege("shop.orders", &["find", "insert"]);
            let seven =
                privilege("shop.*", &["find", "insert", "update", "remove", "createIndex", "dropIndex", "listIndexes"]);
            let four = privilege("shop.*", &["find", "insert", "update", "remove"]);
            assert_eq!(privilege_summary(std::slice::from_ref(&orders), &[]), "shop.orders: find, insert");
            assert_eq!(
                privilege_summary(&[orders, seven], &[]),
                "shop.orders: find, insert · shop.*: find, insert, update, remove +3"
            );
            assert_eq!(privilege_summary(&[four], &[]), "shop.*: find, insert, update, remove");
            assert_eq!(privilege_summary(&[], &[RoleRef::new("read", "shop")]), "(inherited only)");
            assert_eq!(privilege_summary(&[], &[]), "(none)");
        }
    }
}
