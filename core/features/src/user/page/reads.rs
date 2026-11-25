//! Ported from `src/features/user/page/reads.ts`
//! What the Users and roles page reads, and when (`user.show`, **Reads**): the databases, the users, the roles in one
//! or two rounds, and who the connection is signed in as. The users and the roles are read apart, so that one refused
//! leaves the other shown; a reply that arrives after a newer request of its part was sent is dropped.

use crate::user::list_roles::RolesRead;
use crate::user::types::{command_request, connection_of_args, one, records_of};
use datardo_shared::engine_request::ConnectionRequest;
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadNeed, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The identifier of the read of the databases: `db.adminCommand({ listDatabases: 1, nameOnly: true })`.
pub const DATABASES_READ_ID: &str = "user.show:databases";

/// Why the page reads: it opened, **Database** or **Built-in roles** changed, **Refresh**, or a change was made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum PageReadReason {
    Opened,
    Database,
    BuiltIn,
    Refresh,
    Changed,
    ConnectionEdited,
}

/// The parts of the page whose replies are kept apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum PagePart {
    Databases,
    Users,
    Roles,
    SignedIn,
}

impl PagePart {
    /// The part's name, the key of its read.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Databases => "databases",
            Self::Users => "users",
            Self::Roles => "roles",
            Self::SignedIn => "signed-in",
        }
    }
}

/// What the reads are made from.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageReadInput {
    /// The connection.
    pub connection: ConnectionId,
    /// The database chosen; `None` for **All databases**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Whether the built-in roles are listed.
    pub built_in: bool,
    /// The databases the page lists, for the roles of **All databases** when `admin.system.roles` is refused.
    pub known: Vec<String>,
}

fn need(key: PagePart, read: &str, args: Json) -> ReadNeed {
    ReadNeed { key: key.key().to_owned(), read: FeatureId::from(read), args }
}

/// The reads of a reason, each under the name of its part: the databases, the users and the roles every time; who
/// the connection is signed in as when the page opens and when the connection is edited.
#[must_use]
pub fn page_reads(reason: PageReadReason, input: &PageReadInput) -> Vec<ReadNeed> {
    let connection = &input.connection;
    let database = &input.database;
    let mut reads = vec![
        need(PagePart::Databases, DATABASES_READ_ID, json!({ "connection": connection })),
        need(PagePart::Users, "user.list", json!({ "connection": connection, "database": database })),
        need(
            PagePart::Roles,
            "user.list-roles",
            json!({ "connection": connection, "database": database, "builtIn": input.built_in, "known": input.known }),
        ),
    ];
    if matches!(reason, PageReadReason::Opened | PageReadReason::ConnectionEdited) {
        reads.push(need(PagePart::SignedIn, "user.signed-in", json!({ "connection": connection })));
    }
    reads
}

/// The second round of the roles of **All databases**, once the first answered the databases that have custom roles,
/// or failed (`None`): `rolesInfo` to `admin` and those, or to every database the page lists.
#[must_use]
pub fn second_roles_read(input: &PageReadInput, first: Option<&RolesRead>) -> Option<ReadNeed> {
    let custom = match first {
        None => Json::Null,
        Some(RolesRead::CustomRoleDatabases { databases }) => json!(databases),
        Some(RolesRead::Roles { .. }) => return None,
    };
    Some(need(
        PagePart::Roles,
        "user.list-roles",
        json!({
            "connection": input.connection,
            "database": null,
            "builtIn": input.built_in,
            "known": input.known,
            "customRoleDatabases": custom,
        }),
    ))
}

/// The requests of each part: the number of the last one sent.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[allow(missing_docs)]
pub struct PageRequests {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub databases: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub users: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles: Option<u64>,
    #[serde(rename = "signed-in", default, skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<u64>,
}

impl PageRequests {
    fn of(&self, part: PagePart) -> Option<u64> {
        match part {
            PagePart::Databases => self.databases,
            PagePart::Users => self.users,
            PagePart::Roles => self.roles,
            PagePart::SignedIn => self.signed_in,
        }
    }

    fn with(&self, part: PagePart, number: u64) -> Self {
        let mut requests = self.clone();
        match part {
            PagePart::Databases => requests.databases = Some(number),
            PagePart::Users => requests.users = Some(number),
            PagePart::Roles => requests.roles = Some(number),
            PagePart::SignedIn => requests.signed_in = Some(number),
        }
        requests
    }
}

/// The requests once one more of a part is sent, and its number.
#[must_use]
pub fn send_page_request(requests: &PageRequests, part: PagePart) -> (PageRequests, u64) {
    let number = requests.of(part).unwrap_or(0) + 1;
    (requests.with(part, number), number)
}

/// Whether the reply of request `number` of a part is kept: one older than the last request of its part is dropped.
#[must_use]
pub fn is_latest_page_reply(requests: &PageRequests, part: PagePart, number: u64) -> bool {
    requests.of(part) == Some(number)
}

fn databases_request(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: connection_of_args(args, context)?,
            request: command_request("admin", json!({ "listDatabases": one(), "nameOnly": true })),
        }],
        failed_requests: None,
    }))
}

/// The names of the databases of a reply of `listDatabases`.
#[must_use]
pub fn database_names(reply: Option<&Json>) -> Vec<String> {
    records_of(reply.and_then(|reply| reply.get("databases")))
        .into_iter()
        .filter_map(|each| each.get("name").and_then(Json::as_str).map(str::to_owned))
        .collect()
}

fn databases_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let reply = replies.first().map(Reply::to_json);
    Ok(json!(database_names(reply.as_ref())))
}

/// The databases of the connection: `listDatabases` with `nameOnly`, which a user without the privilege is refused.
pub const DATABASES_READ: ReadFeature =
    ReadFeature { id: "user.show:databases", request: databases_request, parse: databases_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::user::testing::{context_on, local_id, sent};
    use datardo_shared::json::to_json;

    fn input(database: Option<&str>) -> PageReadInput {
        PageReadInput {
            connection: ConnectionId::from(local_id()),
            database: database.map(str::to_owned),
            built_in: true,
            known: vec!["shop".into()],
        }
    }

    #[test]
    fn reads_the_parts_of_the_page_with_their_arguments() {
        assert_eq!(
            to_json(&page_reads(PageReadReason::Refresh, &input(None))),
            json!([
                { "key": "databases", "read": "user.show:databases", "args": { "connection": "c-local" } },
                { "key": "users", "read": "user.list", "args": { "connection": "c-local", "database": null } },
                {
                    "key": "roles",
                    "read": "user.list-roles",
                    "args": { "connection": "c-local", "database": null, "builtIn": true, "known": ["shop"] },
                },
            ])
        );
        let read = second_roles_read(&input(None), Some(&RolesRead::Roles { roles: vec![] }));
        assert_eq!(read, None);
        assert_eq!(DATABASES_READ.id, DATABASES_READ_ID);
    }

    #[test]
    fn keeps_only_the_reply_of_the_last_request_of_a_part() {
        let (requests, first) = send_page_request(&PageRequests::default(), PagePart::Users);
        let (requests, second) = send_page_request(&requests, PagePart::Users);
        assert_eq!((first, second), (1, 2));
        assert!(!is_latest_page_reply(&requests, PagePart::Users, first));
        assert!(is_latest_page_reply(&requests, PagePart::Users, second));
        assert!(!is_latest_page_reply(&requests, PagePart::Roles, 1));
        assert_eq!(to_json(&requests), json!({ "users": 2 }));
    }

    #[test]
    fn reads_the_names_of_the_databases() {
        let context = context_on("user.show:databases");
        assert_eq!(
            sent(databases_request(&context, &json!({ "connection": local_id() })).unwrap()),
            vec![("admin".to_owned(), json!({ "listDatabases": { "$numberInt": "1" }, "nameOnly": true }))]
        );
        let reply = Reply::Mongo(json!({ "databases": [{ "name": "admin" }, { "size": 1 }, { "name": "shop" }] }));
        assert_eq!(databases_parse(&[reply], &json!(null)).unwrap(), json!(["admin", "shop"]));
    }
}
