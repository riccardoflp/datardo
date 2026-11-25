//! Ported from `src/features/user/signed-in.ts`
//! Feature: user.signed-in — who the connection is signed in as: `db.adminCommand({ connectionStatus: 1 })`, its
//! `authInfo.authenticatedUsers` and `authInfo.authenticatedUserRoles`, both empty on a connection that did not sign
//! in. The page says it in one line; `user.change-password`, `user.revoke-role` and `user.delete` read it to know
//! whether a user is the connection's own, and take "no" for an answer when the read fails: the question never stops
//! a write. Started with `{ connection }`. Ported from Mongoster's `me`.

use super::text;
use super::types::{
    RoleRef, SignedInUser, UserRef, command_request, connection_of_args, one, records_of, role_key, user_key,
};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Feature: user.signed-in — `connectionStatus: 1` to `admin`.
///
/// # Errors
/// When no connection is named.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let connection = connection_of_args(args, context)?;
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection,
            request: command_request("admin", json!({ "connectionStatus": one() })),
        }],
        failed_requests: None,
    }))
}

/// The users and the roles the connection signed in with, from the reply of `connectionStatus`.
#[must_use]
pub fn signed_in_user(replies: &[Json]) -> SignedInUser {
    let auth_info = replies.first().and_then(|reply| reply.get("authInfo")).filter(|info| info.is_object());
    let field = |name: &str| auth_info.and_then(|info| info.get(name));
    let text = |record: &serde_json::Map<String, Json>, name: &str| {
        record.get(name).and_then(Json::as_str).unwrap_or("").to_owned()
    };
    SignedInUser {
        users: records_of(field("authenticatedUsers"))
            .into_iter()
            .map(|user| UserRef { user: text(user, "user"), db: text(user, "db") })
            .collect(),
        roles: records_of(field("authenticatedUserRoles"))
            .into_iter()
            .map(|role| RoleRef { role: text(role, "role"), db: text(role, "db") })
            .collect(),
    }
}

/// Feature: user.signed-in — the users and the roles the connection signed in with.
///
/// # Errors
/// None: a reply that is not one gives no user.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(serde_json::to_value(signed_in_user(&replies))?)
}

/// What the read gave: who the connection is signed in as, or the server's message when it failed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum SignedInRead {
    /// It was read.
    Read {
        /// Who.
        signed_in: SignedInUser,
    },
    /// It failed.
    Failed {
        /// The server's message.
        message: String,
    },
}

/// The line of the page: *Connected as app@admin · roles readWrite@shop*, *Connected without signing in: …*, or
/// *Signed-in user unknown: <the server's message>*.
#[must_use]
pub fn signed_in_text(read: &SignedInRead) -> String {
    match read {
        SignedInRead::Failed { message } => text::signed_in::unknown(message),
        SignedInRead::Read { signed_in } if signed_in.users.is_empty() => text::signed_in::ANONYMOUS.to_owned(),
        SignedInRead::Read { signed_in } => {
            let users = signed_in.users.iter().map(user_key).collect::<Vec<_>>().join(", ");
            let roles = signed_in.roles.iter().map(role_key).collect::<Vec<_>>().join(", ");
            text::signed_in::as_(&users, &roles)
        }
    }
}

/// What a write asks: the result of the read under `key` of its answers; `None` when it failed or is missing.
#[must_use]
pub fn signed_in_of(value: &Json) -> Option<SignedInUser> {
    let users = value.get("users").filter(|users| users.is_array())?;
    let roles = value.get("roles").cloned().unwrap_or_else(|| json!([]));
    Some(signed_in_user(&[json!({
        "authInfo": { "authenticatedUsers": users, "authenticatedUserRoles": roles },
    })]))
}

/// The feature, as the runner starts it.
pub const SIGNED_IN: ReadFeature = ReadFeature { id: "user.signed-in", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod user_signed_in {
        use super::super::*;
        use crate::user::page::reads::{PageReadInput, PageReadReason, page_reads};
        use crate::user::testing::{context_on, local_id, recorded, sent};
        use datardo_shared::ids::ConnectionId;

        #[test]
        fn gives_app_admin_and_read_write_shop_and_the_page_says_so() {
            let read = signed_in_user(&[recorded("connectionStatus-app")]);
            assert_eq!(
                read,
                SignedInUser {
                    users: vec![UserRef { user: "app".into(), db: "admin".into() }],
                    roles: vec![RoleRef::new("readWrite", "shop")],
                }
            );
            assert_eq!(
                signed_in_text(&SignedInRead::Read { signed_in: read }),
                "Connected as app@admin · roles readWrite@shop"
            );
        }

        #[test]
        fn gives_no_user_without_credentials() {
            let read = signed_in_user(&[recorded("connectionStatus-anonymous")]);
            assert!(read.users.is_empty());
            assert_eq!(
                signed_in_text(&SignedInRead::Read { signed_in: read }),
                "Connected without signing in: access control may be disabled on this server, so users and roles take effect only once it is enabled."
            );
        }

        #[test]
        fn says_the_user_is_unknown_when_the_command_fails_and_the_lists_are_read_all_the_same() {
            assert_eq!(
                signed_in_text(&SignedInRead::Failed { message: "not authorized".into() }),
                "Signed-in user unknown: not authorized"
            );
            let input = PageReadInput {
                connection: ConnectionId::from(local_id()),
                database: Some("shop".into()),
                built_in: false,
                known: vec![],
            };
            let reads = page_reads(PageReadReason::Opened, &input);
            assert_eq!(
                reads.iter().map(|each| each.key.as_str()).collect::<Vec<_>>(),
                vec!["databases", "users", "roles", "signed-in"]
            );
            assert_eq!(signed_in_of(&json!({ "message": "not authorized" })), None);
        }

        #[test]
        fn sends_connection_status_to_admin() {
            let context = context_on("user.list");
            assert_eq!(
                sent(request(&context, &json!({ "connection": local_id() })).unwrap()),
                vec![("admin".to_owned(), json!({ "connectionStatus": { "$numberInt": "1" } }))]
            );
        }

        #[test]
        fn reads_back_what_the_read_gave() {
            let given = json!({ "users": [{ "user": "app", "db": "shop" }], "roles": [] });
            assert_eq!(
                signed_in_of(&given).map(|signed_in| signed_in.users),
                Some(vec![UserRef { user: "app".into(), db: "shop".into() }])
            );
        }
    }
}
