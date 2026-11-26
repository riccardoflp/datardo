//! Ported from `src/features/mcp/tool/deployment.ts`
//! What `hello` and `buildInfo` tell about a MongoDB deployment, read in one round by the tools that depend on it:
//! a standalone server, a replica set member or a mongos, and the server's version.

use super::mongo::{MongoPlace, mongo_command, record_of, text_in};
use super::program::{ToolResult, ToolSession, reply_at, reply_or_problem};
use crate::mcp::types::{failed_reply, is_failed};
use datardo_shared::connection::ConnectionView;
use datardo_shared::js::parse_int;
use datardo_shared::json::{Json, JsonObject};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The kinds of deployment.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum DeploymentKind {
    Standalone,
    ReplicaSet,
    Mongos,
}

/// The deployment as `hello` and `buildInfo` describe it.
#[derive(Clone, PartialEq, Debug)]
pub struct Deployment {
    /// `hello`.
    pub hello: JsonObject,
    /// `buildInfo`, empty when it could not be read.
    pub build: JsonObject,
    /// Its kind.
    pub kind: DeploymentKind,
    /// The name of the replica set.
    pub set_name: Option<String>,
    /// The version, `8.0.4`, or `None` when `buildInfo` could not be read.
    pub version: Option<String>,
    /// The major version, 0 when unknown.
    pub major: f64,
}

/// The kind of a deployment from its `hello`.
#[must_use]
pub fn deployment_kind(hello: &JsonObject) -> DeploymentKind {
    if hello.get("msg").and_then(Json::as_str) == Some("isdbgrid") {
        return DeploymentKind::Mongos;
    }
    if text_in(hello.get("setName")).is_none() { DeploymentKind::Standalone } else { DeploymentKind::ReplicaSet }
}

/// The major version of `8.0.4`: 8; 0 when unknown.
#[must_use]
pub fn major_of(version: Option<&str>) -> f64 {
    let major = parse_int(version.unwrap_or_default());
    if major.is_nan() { 0.0 } else { major }
}

fn command_of(value: Json) -> JsonObject {
    value.as_object().cloned().unwrap_or_default()
}

/// The deployment of a connection: `hello` must answer, `buildInfo` may fail.
///
/// # Errors
/// [`super::program::Stop`] while waiting for the replies, or when `hello` failed.
pub fn deployment_of(session: &mut ToolSession<'_>, connection: &ConnectionView) -> ToolResult<Deployment> {
    let place = MongoPlace::database(&connection.saved.id, "admin");
    let replies = session.send(vec![
        mongo_command(&place, command_of(json!({ "hello": 1 }))),
        mongo_command(&place, command_of(json!({ "buildInfo": 1 }))),
    ])?;
    let prefix = format!("{} did not answer hello: ", connection.saved.name);
    let hello = record_of(Some(reply_or_problem(reply_at(&replies, 0), &prefix)?));
    let build_reply = reply_at(&replies, 1);
    let build = if is_failed(build_reply) { JsonObject::new() } else { record_of(Some(build_reply)) };
    let version = text_in(build.get("version")).map(str::to_owned);
    let set_name = text_in(hello.get("setName")).map(str::to_owned);
    Ok(Deployment {
        kind: deployment_kind(&hello),
        major: major_of(version.as_deref()),
        hello,
        build,
        set_name,
        version,
    })
}

/// Whether a failed reply says that the user lacks a privilege: code 13 or the server's words.
#[must_use]
pub fn not_authorized(reply: &Json) -> bool {
    let Some(failure) = failed_reply(reply) else {
        return false;
    };
    let lower = failure.message.to_lowercase();
    failure.code.as_ref().and_then(Json::as_f64) == Some(13.0)
        || failure.code.as_ref().and_then(Json::as_str) == Some("Unauthorized")
        || lower.contains("not authorized")
        || lower.contains("unauthorized")
}

/// The code of a failed reply as a number, when it has one.
#[must_use]
pub fn code_of(reply: &Json) -> Option<f64> {
    failed_reply(reply)?.code.as_ref().and_then(Json::as_f64)
}
