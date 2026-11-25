//! Ported from `src/features/window/check-update.ts`
//! Feature: window.check-update — asks GitHub which is the latest release of Datardo, and says when it is newer than
//! the one that runs. Datardo downloads nothing and installs nothing (D44). This is the only request Datardo makes to
//! the network by itself (R14.9): the address is a constant of this module, and the tests give `request` another one.

use datardo_shared::feature::{
    After, Context, Decided, Level, NotificationAction, ReadFeature, ReadRequest, ReadStart, Reply,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::product::PRODUCT;
use datardo_shared::state::record::Record;
use datardo_shared::target::Target;
use datardo_shared::text_units::{js_number_text, js_trim};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The address of GitHub's API for the repositories.
pub const GITHUB_API: &str = "https://api.github.com/repos/";

/// The app action of the application that sends the request and reads the reply.
pub const FETCH_RELEASE_ACTION: &str = "window.fetch-latest-release";

/// A time limit of 10 seconds (Datardo's choice).
pub const TIME_LIMIT_MS: u64 = 10_000;

/// A reply over 1 MB is dropped (Datardo's choice).
pub const LARGEST_REPLY_BYTES: u64 = 1_048_576;

/// The key under which the newer version found is kept until Datardo quits, for About.
pub const NEWER_VERSION_KEY: &str = "window.check-update";

/// Who asked: Datardo by itself (at start, every 24 hours, when the setting is turned on), or the user.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum CheckBy {
    Start,
    User,
}

/// What the check is started with. The tests give the address and the repository; nothing else does.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CheckArgs {
    /// Who asked.
    pub by: CheckBy,
    /// The address to ask, in place of GitHub's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The repository, in place of Datardo's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
}

/// What the application sends, as the app action receives it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRequest {
    /// `null` when no repository is known: nothing is sent.
    pub url: Option<String>,
    /// `Datardo/<version>`.
    pub user_agent: String,
    /// The time limit.
    pub time_limit_ms: u64,
    /// The largest reply read.
    pub largest_reply_bytes: u64,
}

/// Why the app action has no reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum ReleaseError {
    Network,
    TimedOut,
    TooLarge,
}

/// What the app action replies: the status and the text of the reply, or why there is none.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ReleaseReply {
    /// GitHub answered.
    Reply {
        /// The status.
        status: f64,
        /// The text of the reply.
        body: String,
    },
    /// Nothing was sent.
    NoRequest,
    /// Nothing came back.
    Error {
        /// Why.
        reason: ReleaseError,
    },
}

/// A version, number by number: 1.10.0 is `[1, 10, 0]`.
pub type Version = [f64; 3];

/// What the check found.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CheckResult {
    /// The latest release.
    Release {
        /// Who asked.
        by: CheckBy,
        /// Its version, `1.3.0`.
        version: String,
        /// Its page.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page: Option<String>,
    },
    /// The check failed.
    Failed {
        /// Who asked.
        by: CheckBy,
        /// Why.
        reason: String,
    },
    /// Nothing was asked.
    NotAsked {
        /// Who asked.
        by: CheckBy,
    },
}

/// The texts of the check, word for word from its card (`checkUpdateText`).
#[allow(missing_docs)]
pub mod check_update_text {
    use datardo_shared::text_units::js_number_text;

    pub const DOWNLOAD: &str = "Download";
    pub const NO_REPOSITORY: &str = "this build of Datardo does not know its repository";
    pub const NETWORK: &str = "the network could not be reached";
    pub const TIMED_OUT: &str = "GitHub did not answer within 10 seconds";
    pub const TOO_LARGE: &str = "the reply is over 1 MB";
    pub const NO_VERSION: &str = "the reply gives no version";

    #[must_use]
    pub fn available(version: &str, current: &str) -> String {
        format!("Datardo {version} is available. You have {current}.")
    }

    #[must_use]
    pub fn latest(current: &str) -> String {
        format!("Datardo {current} is the latest version.")
    }

    #[must_use]
    pub fn could_not_check(reason: &str) -> String {
        format!("Could not check for a newer version: {reason}.")
    }

    #[must_use]
    pub fn status(status: f64) -> String {
        format!("GitHub answered with the status {}", js_number_text(status))
    }
}

/// The check's arguments, from what the feature was started with.
#[must_use]
pub fn check_args(args: &Json) -> CheckArgs {
    let empty = JsonObject::new();
    let record = args.as_object().unwrap_or(&empty);
    let text = |name: &str| record.get(name).and_then(Json::as_str).map(str::to_owned);
    CheckArgs {
        by: if record.get("by").and_then(Json::as_str) == Some("start") { CheckBy::Start } else { CheckBy::User },
        address: text("address"),
        repository: text("repository"),
    }
}

/// Whether a text is one or more of `[\w.-]`, ASCII.
fn is_name(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|each| each.is_ascii_alphanumeric() || matches!(each, '_' | '.' | '-'))
}

/// The address of the latest release of a repository: `https://api.github.com/repos/<owner>/<name>/releases/latest`.
#[must_use]
pub fn release_address(repository: &str) -> Option<String> {
    let path = repository.strip_prefix("https://github.com/")?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    (is_name(owner) && is_name(name)).then(|| format!("{GITHUB_API}{owner}/{name}/releases/latest"))
}

/// The repository asked about: the one given, or Datardo's.
fn repository_of(check: &CheckArgs) -> Option<String> {
    check.repository.clone().or_else(|| PRODUCT.repository.map(str::to_owned))
}

/// Feature: window.check-update — `GET …/releases/latest`, with `Datardo/<version>` and nothing that names the user.
///
/// # Errors
/// None: it always asks.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let check = check_args(args);
    let url =
        check.address.clone().or_else(|| repository_of(&check).and_then(|repository| release_address(&repository)));
    let sent = ReleaseRequest {
        url,
        user_agent: format!("Datardo/{}", context.state.app.version),
        time_limit_ms: TIME_LIMIT_MS,
        largest_reply_bytes: LARGEST_REPLY_BYTES,
    };
    Ok(ReadStart::Request(ReadRequest::App {
        action: FETCH_RELEASE_ACTION.to_owned(),
        args: serde_json::to_value(sent)?,
    }))
}

/// The result of the check, from the reply of the app action.
#[must_use]
pub fn check_result(reply: Option<&ReleaseReply>, args: &Json) -> CheckResult {
    let check = check_args(args);
    let by = check.by;
    let (status, body) = match reply {
        None | Some(ReleaseReply::NoRequest) => return CheckResult::NotAsked { by },
        Some(ReleaseReply::Error { reason }) => {
            let reason = match reason {
                ReleaseError::Network => check_update_text::NETWORK,
                ReleaseError::TimedOut => check_update_text::TIMED_OUT,
                ReleaseError::TooLarge => check_update_text::TOO_LARGE,
            };
            return CheckResult::Failed { by, reason: reason.to_owned() };
        }
        Some(ReleaseReply::Reply { status, body }) => (*status, body),
    };
    if status != 200.0 {
        return CheckResult::Failed { by, reason: check_update_text::status(status) };
    }
    let Some((tag, page)) = release_of(body) else {
        return CheckResult::Failed { by, reason: check_update_text::NO_VERSION.to_owned() };
    };
    let Some(version) = version_of(&tag) else {
        return CheckResult::Failed { by, reason: check_update_text::NO_VERSION.to_owned() };
    };
    let page = repository_of(&check).map(|repository| page_of(&repository, page.as_deref()));
    CheckResult::Release { by, version: version_text(version), page }
}

/// Feature: window.check-update — the version of the latest release and its page, or why there is none.
///
/// # Errors
/// When the reply of the app action is not one it gives.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let reply: Option<ReleaseReply> =
        replies.first().map(|reply| serde_json::from_value(reply.to_json())).transpose()?;
    Ok(serde_json::to_value(check_result(reply.as_ref(), args))?)
}

/// The tag and the page of a release, from the text of GitHub's reply.
fn release_of(body: &str) -> Option<(String, Option<String>)> {
    // A reply that is not JSON gives no version: the check says so.
    let value: Json = serde_json::from_str(body).ok()?;
    let record = value.as_object()?;
    let tag = record.get("tag_name")?.as_str()?;
    let page = record.get("html_url").and_then(Json::as_str).map(str::to_owned);
    Some((tag.to_owned(), page))
}

/// `html_url` when it is a page of the repository, the releases page of the repository otherwise.
fn page_of(repository: &str, page: Option<&str>) -> String {
    match page {
        Some(page) if page.starts_with(&format!("{repository}/")) => page.to_owned(),
        _ => format!("{repository}/releases"),
    }
}

/// A version written as its numbers joined by dots, as JavaScript's `join('.')` writes them.
fn version_text(version: Version) -> String {
    version.iter().map(|number| js_number_text(*number)).collect::<Vec<_>>().join(".")
}

/// A tag read as a version, `v1.3.0` as 1.3.0; a tag that is not three numbers gives none.
#[must_use]
pub fn version_of(tag: &str) -> Option<Version> {
    let tag = js_trim(tag);
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    let mut numbers = tag.split('.');
    let mut number = || {
        numbers
            .next()
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|each| each.is_ascii_digit()))
            .and_then(|digits| digits.parse::<f64>().ok())
    };
    let version = [number()?, number()?, number()?];
    numbers.next().is_none().then_some(version)
}

/// Whether `version` is newer than `current`, number by number: 1.10.0 is newer than 1.9.0.
#[must_use]
pub fn is_newer(version: Version, current: Version) -> bool {
    for (one, other) in version.iter().zip(current.iter()) {
        if one != other {
            return one > other;
        }
    }
    false
}

/// The newer version kept for About until Datardo quits: *Datardo 1.3.0 is available. You have 1.2.0.*
#[must_use]
pub fn newer_version_line(remembered: &Record<Json>) -> Option<String> {
    let kept = remembered.get(NEWER_VERSION_KEY)?.as_object()?;
    let version = kept.get("version")?.as_str()?;
    let current = kept.get("current")?.as_str()?;
    Some(check_update_text::available(version, current))
}

/// What follows the check: the notification of a newer version once for each version in a run (always when the user
/// asked), the answer to **Check for updates**, or one line in the Log for a check by itself that failed.
#[must_use]
pub fn after(result: &Json, context: &Context) -> Vec<After> {
    let Ok(found) = serde_json::from_value::<CheckResult>(result.clone()) else {
        return vec![];
    };
    let current = context.state.app.version.as_str();
    match found {
        CheckResult::NotAsked { by } => {
            if by == CheckBy::User {
                vec![answer(Level::Warning, check_update_text::could_not_check(check_update_text::NO_REPOSITORY))]
            } else {
                vec![]
            }
        }
        CheckResult::Failed { by, reason } => {
            let text = check_update_text::could_not_check(&reason);
            if by == CheckBy::User { vec![answer(Level::Warning, text)] } else { vec![After::Log { text }] }
        }
        CheckResult::Release { by, version, page } => release_after(by, &version, page, current, context),
    }
}

fn release_after(by: CheckBy, found: &str, page: Option<String>, current: &str, context: &Context) -> Vec<After> {
    let newer = match (version_of(found), version_of(current)) {
        (Some(version), Some(running)) => is_newer(version, running),
        _ => false,
    };
    if !newer {
        return if by == CheckBy::User {
            vec![answer(Level::Success, check_update_text::latest(current))]
        } else {
            vec![]
        };
    }
    let told = context
        .state
        .runner
        .remembered
        .get(NEWER_VERSION_KEY)
        .and_then(Json::as_object)
        .is_some_and(|kept| kept.get("version").and_then(Json::as_str) == Some(found));
    if told && by == CheckBy::Start {
        return vec![];
    }
    let download = page
        .iter()
        .map(|page| NotificationAction {
            label: check_update_text::DOWNLOAD.to_owned(),
            element: Some("window.open-link@notification".to_owned()),
            feature: FeatureId::from("window.open-link"),
            target: Target::App,
            args: Some(json!({ "address": page })),
        })
        .collect();
    vec![
        After::Notify {
            level: Level::Info,
            text: check_update_text::available(found, current),
            actions: Some(download),
            details: None,
            element: None,
        },
        After::Remember {
            key: NEWER_VERSION_KEY.to_owned(),
            value: json!({ "version": found, "current": current, "page": page }),
        },
    ]
}

fn answer(level: Level, text: String) -> After {
    After::Notify { level, text, actions: None, details: None, element: None }
}

/// Feature: window.check-update.
pub const CHECK_UPDATE: ReadFeature = ReadFeature { id: "window.check-update", request, parse, after: Some(after) };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_check_update {
        use super::super::*;
        use crate::window::testing::context_for;
        use datardo_shared::json::to_json;

        const REPOSITORY: &str = "https://github.com/owner/datardo";

        fn running(remembered: Option<Json>) -> Context {
            context_for("window.check-update", |state| {
                state.app.version = "1.2.0".to_owned();
                if let Some(kept) = remembered {
                    state.runner.remembered.insert(NEWER_VERSION_KEY, kept);
                }
            })
        }

        fn reply(body: &Json, status: f64) -> Reply {
            Reply::App(json!({ "kind": "reply", "status": status, "body": body.to_string() }))
        }

        fn text_reply(body: &str) -> Reply {
            Reply::App(json!({ "kind": "reply", "status": 200, "body": body }))
        }

        fn args(by: &str) -> Json {
            json!({ "by": by, "repository": REPOSITORY })
        }

        /// What a check started by `by` shows, with GitHub answering `answer`, after what was remembered before.
        fn check(by: &str, answer: Reply, remembered: Option<Json>) -> Vec<After> {
            let result = parse(&[answer], &args(by)).unwrap();
            after(&result, &running(remembered))
        }

        #[test]
        fn asks_the_latest_release_of_the_repository_with_datardo_version_and_nothing_that_names_the_user() {
            let asked = request(&running(None), &json!({ "by": "start", "repository": REPOSITORY })).unwrap();
            let ReadStart::Request(asked) = asked else { panic!("Expected a request") };
            assert_eq!(
                to_json(&asked),
                json!({
                    "kind": "app",
                    "action": "window.fetch-latest-release",
                    "args": {
                        "url": "https://api.github.com/repos/owner/datardo/releases/latest",
                        "userAgent": "Datardo/1.2.0",
                        "timeLimitMs": 10_000,
                        "largestReplyBytes": 1_048_576,
                    },
                })
            );
            let ReadStart::Request(asked) = request(&running(None), &json!({ "by": "start" })).unwrap() else {
                panic!("Expected a request")
            };
            let expected = PRODUCT.repository.and_then(release_address);
            assert_eq!(to_json(&asked)["args"]["url"], json!(expected));
        }

        #[test]
        fn says_datardo_1_3_0_is_available_with_download_when_1_2_0_runs_and_nothing_for_v1_2_0_or_v1_1_9() {
            for (tag, shown) in [("v1.3.0", 1), ("v1.2.0", 0), ("v1.1.9", 0)] {
                let page = format!("{REPOSITORY}/releases/tag/{tag}");
                let followed = check("start", reply(&json!({ "tag_name": tag, "html_url": page }), 200.0), None);
                let notified = followed.iter().filter(|each| matches!(each, After::Notify { .. })).count();
                assert_eq!(notified, shown, "{tag}");
            }
            let page = format!("{REPOSITORY}/releases/tag/v1.3.0");
            let followed = check("start", reply(&json!({ "tag_name": "v1.3.0", "html_url": page }), 200.0), None);
            assert_eq!(
                to_json(&followed),
                json!([
                    {
                        "kind": "notify",
                        "level": "info",
                        "text": "Datardo 1.3.0 is available. You have 1.2.0.",
                        "actions": [{
                            "label": "Download",
                            "element": "window.open-link@notification",
                            "feature": "window.open-link",
                            "target": { "kind": "app" },
                            "args": { "address": page },
                        }],
                    },
                    {
                        "kind": "remember",
                        "key": "window.check-update",
                        "value": { "version": "1.3.0", "current": "1.2.0", "page": page },
                    },
                ])
            );
            let After::Remember { key, value } = &followed[1] else { panic!("Expected a value to keep") };
            let remembered = Record::new().with(key.clone(), value.clone());
            assert_eq!(newer_version_line(&remembered).as_deref(), Some("Datardo 1.3.0 is available. You have 1.2.0."));
        }

        #[test]
        fn says_1_10_0_is_newer_than_1_9_0_and_gives_no_version_for_a_tag_a_text_or_a_reply_that_has_none() {
            assert!(is_newer([1.0, 10.0, 0.0], [1.0, 9.0, 0.0]));
            assert!(!is_newer([1.0, 9.0, 0.0], [1.0, 10.0, 0.0]));
            assert_eq!(version_of("nightly"), None);
            let failed = |answer: Reply| parse(&[answer], &args("user")).unwrap()["kind"].clone();
            assert_eq!(failed(reply(&json!({ "tag_name": "nightly" }), 200.0)), "failed");
            assert_eq!(failed(text_reply("not JSON")), "failed");
            assert_eq!(failed(reply(&json!({ "name": "Release" }), 200.0)), "failed");
        }

        #[test]
        fn opens_html_url_when_it_is_a_page_of_the_repository_and_the_releases_page_otherwise() {
            let page = format!("{REPOSITORY}/releases/tag/v1.3.0");
            let found = parse(&[reply(&json!({ "tag_name": "v1.3.0", "html_url": page }), 200.0)], &args("user"));
            assert_eq!(found.unwrap()["page"], json!(page));
            let found = parse(
                &[reply(&json!({ "tag_name": "v1.3.0", "html_url": "https://example.com/x" }), 200.0)],
                &args("user"),
            );
            assert_eq!(found.unwrap()["page"], json!(format!("{REPOSITORY}/releases")));
        }

        #[test]
        fn writes_one_line_in_the_log_for_a_check_at_start_with_no_network_and_answers_check_for_updates() {
            let network = || Reply::App(json!({ "kind": "error", "reason": "network" }));
            assert_eq!(
                to_json(&check("start", network(), None)),
                json!([{
                    "kind": "log",
                    "text": "Could not check for a newer version: the network could not be reached.",
                }])
            );
            assert_eq!(
                to_json(&check("user", network(), None)),
                json!([{
                    "kind": "notify",
                    "level": "warning",
                    "text": "Could not check for a newer version: the network could not be reached.",
                }])
            );
        }

        #[test]
        fn shows_one_notification_for_two_checks_in_one_run_that_find_1_3_0() {
            let answer = || reply(&json!({ "tag_name": "v1.3.0" }), 200.0);
            let first = check("start", answer(), None);
            let After::Remember { value, .. } = &first[1] else { panic!("Expected a value to keep") };
            assert!(check("start", answer(), Some(value.clone())).is_empty());
            assert_eq!(check("user", answer(), Some(value.clone())).len(), 2);
        }

        #[test]
        fn says_the_latest_version_when_the_user_asks_and_nothing_at_start() {
            let answer = || reply(&json!({ "tag_name": "v1.2.0" }), 200.0);
            assert_eq!(
                to_json(&check("user", answer(), None)),
                json!([{ "kind": "notify", "level": "success", "text": "Datardo 1.2.0 is the latest version." }])
            );
            assert!(check("start", answer(), None).is_empty());
        }

        #[test]
        fn says_why_when_github_answers_with_another_status_or_nothing_was_asked() {
            let found = parse(&[reply(&json!({}), 403.0)], &args("user")).unwrap();
            assert_eq!(
                found,
                json!({ "kind": "failed", "by": "user", "reason": "GitHub answered with the status 403" })
            );
            let found = parse(&[Reply::App(json!({ "kind": "no-request" }))], &args("user")).unwrap();
            assert_eq!(found, json!({ "kind": "not-asked", "by": "user" }));
            assert_eq!(
                to_json(&after(&found, &running(None))),
                json!([{
                    "kind": "notify",
                    "level": "warning",
                    "text": "Could not check for a newer version: this build of Datardo does not know its repository.",
                }])
            );
            assert_eq!(parse(&[], &json!(null)).unwrap(), json!({ "kind": "not-asked", "by": "user" }));
        }

        #[test]
        fn reads_a_tag_as_three_numbers() {
            assert_eq!(version_of(" v01.2.3 "), Some([1.0, 2.0, 3.0]));
            assert_eq!(version_of("1.2"), None);
            assert_eq!(version_of("1.2.3.4"), None);
            assert_eq!(version_of("vv1.2.3"), None);
            assert_eq!(
                release_address("https://github.com/owner/datardo/").as_deref(),
                Some("https://api.github.com/repos/owner/datardo/releases/latest")
            );
            assert_eq!(release_address("https://github.com/owner/da/tardo"), None);
            assert_eq!(release_address("https://gitlab.com/owner/datardo"), None);
        }
    }
}
