//! Ported from `src/features/monitor/parts/failure.ts`
//! A request of a read that failed, given to `parse` in place of its reply: `{ kind: 'error', message, code }`, the
//! server's message and its error code when it has one. Each part of a section reads its own requests, so a part that
//! fails leaves the others as they are (`monitor.show`, "States").

use super::ejson::record_of;
use datardo_shared::feature::Reply;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// What a failed request left: the server's message, without secrets, and its code.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Failure {
    /// The server's message.
    pub message: String,
    /// The server's error code, when it has one.
    #[serde(
        default,
        serialize_with = "datardo_shared::js::serialize_opt_js_number",
        skip_serializing_if = "Option::is_none"
    )]
    pub code: Option<f64>,
}

/// What a part of a page read: its value, or the failure of its request.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PartRead<T> {
    /// The part was read.
    Read {
        /// Its value.
        value: T,
    },
    /// Its request failed.
    Failed {
        /// The failure.
        failure: Failure,
    },
}

/// A part that was read.
#[must_use]
pub fn read_value<T>(value: T) -> PartRead<T> {
    PartRead::Read { value }
}

/// A part whose request failed.
#[must_use]
pub fn failed_part<T>(failure: Failure) -> PartRead<T> {
    PartRead::Failed { failure }
}

/// The value of a part, when it was read.
#[must_use]
pub fn value_of_part<T>(part: Option<&PartRead<T>>) -> Option<&T> {
    match part {
        Some(PartRead::Read { value }) => Some(value),
        _ => None,
    }
}

/// The failure of a reply that is one, or `None` for a reply. A failed request reaches `parse` as
/// `{ kind: 'error', message, code? }` (`Reply::to_json`).
#[must_use]
pub fn failure_of(reply: &Json) -> Option<Failure> {
    let record = record_of(reply)?;
    if record.get("kind").and_then(Json::as_str) != Some("error") {
        return None;
    }
    let message = record.get("message")?.as_str()?.to_owned();
    let code = record.get("code").and_then(Json::as_f64);
    Some(Failure { message, code })
}

/// The failure of a reply given to `parse`: a failed request ([`Reply::Failed`]) with the server's code when it is a
/// number, as the TypeScript's `failureOf` keeps it; or a reply whose JSON is a failure.
#[must_use]
pub fn failure_of_reply(reply: &Reply) -> Option<Failure> {
    match reply {
        Reply::Failed { message, code } => Some(Failure {
            message: message.clone(),
            code: code.as_ref().filter(|code| code.is_number()).and_then(Json::as_f64),
        }),
        other => failure_of(&other.to_json()),
    }
}

/// A reply as a part: the failure it is, or the value `read` makes of it.
pub fn part_of<T>(reply: &Json, read: impl FnOnce(&Json) -> T) -> PartRead<T> {
    match failure_of(reply) {
        Some(failure) => failed_part(failure),
        None => read_value(read(reply)),
    }
}

/// The codes of a server that does not allow a command: an Atlas tier, a command not supported, one not found.
const NOT_ALLOWED_CODES: [f64; 3] = [8000.0, 115.0, 59.0];

/// The code of a command that needs a role the user does not have (`Unauthorized`).
const UNAUTHORIZED_CODE: f64 = 13.0;

/// Why a command could not be read, as the page says it (`monitor.show`, "A command the server does not allow").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefusalKind {
    /// A missing role.
    NeedsRole,
    /// A command the server does not allow.
    NotAllowed,
    /// Another error.
    Other,
}

/// The kind of a failure: a missing role, a command the server does not allow, or another error.
#[must_use]
pub fn refusal_kind_of(failure: &Failure) -> RefusalKind {
    match failure.code {
        Some(code) if code == UNAUTHORIZED_CODE => RefusalKind::NeedsRole,
        Some(code) if NOT_ALLOWED_CODES.contains(&code) => RefusalKind::NotAllowed,
        _ => RefusalKind::Other,
    }
}

/// The message without the command some servers append to it: *not authorized on config to execute command { … }*.
#[must_use]
pub fn short_message(message: &str) -> String {
    match message.find(" to execute command {") {
        Some(index) => message.get(..index).unwrap_or(message).to_owned(),
        None => message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_failed_request_and_its_kind() {
        let failure = failure_of(&json!({ "kind": "error", "message": "no", "code": 13 }));
        assert_eq!(failure.as_ref().map(refusal_kind_of), Some(RefusalKind::NeedsRole));
        assert_eq!(failure_of(&json!({ "ok": 1 })), None);
        assert_eq!(short_message("not authorized on config to execute command { a: 1 }"), "not authorized on config");
        let part: PartRead<Json> = part_of(&json!({ "kind": "error", "message": "x" }), Clone::clone);
        assert_eq!(serde_json::to_value(&part).ok(), Some(json!({ "kind": "failed", "failure": { "message": "x" } })));
    }

    #[test]
    fn tells_a_missing_role_from_a_command_the_server_does_not_allow_by_the_code_of_the_reply() {
        let failed = |code: Option<Json>| Reply::Failed { message: "no".to_owned(), code };
        let kind = |reply: &Reply| failure_of_reply(reply).as_ref().map(refusal_kind_of);
        assert_eq!(kind(&failed(Some(json!(13)))), Some(RefusalKind::NeedsRole));
        for code in [8000, 115, 59] {
            assert_eq!(kind(&failed(Some(json!(code)))), Some(RefusalKind::NotAllowed), "{code}");
        }
        assert_eq!(kind(&failed(Some(json!(11_600)))), Some(RefusalKind::Other));
        assert_eq!(kind(&failed(Some(json!("13")))), Some(RefusalKind::Other));
        assert_eq!(kind(&failed(None)), Some(RefusalKind::Other));
        assert_eq!(failure_of_reply(&failed(Some(json!("ECONNRESET")))).and_then(|failure| failure.code), None);
        assert_eq!(kind(&Reply::Mongo(json!({ "ok": 1 }))), None);
        // The JSON `parse` is given, as the runner of the TypeScript wrote it.
        assert_eq!(failed(Some(json!(13))).to_json(), json!({ "kind": "error", "message": "no", "code": 13 }));
        assert_eq!(failed(Some(json!("ERR"))).to_json(), json!({ "kind": "error", "message": "no", "code": "ERR" }));
        assert_eq!(failed(None).to_json(), json!({ "kind": "error", "message": "no" }));
    }
}
