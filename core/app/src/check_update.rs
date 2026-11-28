//! The check for a newer version in the application (`window.check-update`): the request itself, the only one Datardo
//! sends to the network by itself (R14.9), and the timer that starts the check 10 seconds after the window shows,
//! then every 24 hours, and at once when `datardo.window.checkForUpdates` is turned on. Ported from
//! `src/main/check-update.ts`.
//!
//! In a test run (`DATARDO_TEST=1`) and only then, `DATARDO_TEST_UPDATE_ADDRESS` replaces the address of the request,
//! so that a server of the test answers it and no test reaches GitHub; `DATARDO_TEST_UPDATE_DELAY_MS` shortens the
//! wait after the window shows.

use crate::actions::action;
use crate::real_core::RealCore;
use datardo_engines::transport::http::{HttpFailure, get};
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_features::window::check_update::{ReleaseError, ReleaseReply, ReleaseRequest};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::json::Json;
use datardo_shared::state::{AppEvent, AppState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// The first check, 10 seconds after the window shows (Datardo's choice).
pub const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10);

/// Then every 24 hours (Datardo's choice).
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// The feature the timer starts.
const CHECK_UPDATE: &str = "window.check-update";

/// The setting that turns the check by itself on and off.
const CHECK_FOR_UPDATES: &str = "datardo.window.checkForUpdates";

fn testing() -> bool {
    std::env::var("DATARDO_TEST").is_ok_and(|value| value == "1")
}

/// The address of the request in a test run, read only when `DATARDO_TEST=1`.
fn test_address() -> Option<String> {
    testing().then(|| std::env::var("DATARDO_TEST_UPDATE_ADDRESS").ok()).flatten()
}

/// The wait after the window shows: `DATARDO_TEST_UPDATE_DELAY_MS` in a test run, else 10 seconds.
fn first_delay() -> Duration {
    testing()
        .then(|| std::env::var("DATARDO_TEST_UPDATE_DELAY_MS").ok())
        .flatten()
        .and_then(|asked| asked.trim().parse::<u64>().ok())
        .map_or(FIRST_CHECK_AFTER, Duration::from_millis)
}

/// The reply of the action, from what the request gave.
fn reply_of(got: Result<datardo_engines::transport::http::HttpReply, HttpFailure>) -> ReleaseReply {
    match got {
        Ok(reply) => ReleaseReply::Reply { status: f64::from(reply.status), body: reply.body },
        Err(HttpFailure::TimedOut) => ReleaseReply::Error { reason: ReleaseError::TimedOut },
        Err(HttpFailure::TooLarge) => ReleaseReply::Error { reason: ReleaseError::TooLarge },
        Err(HttpFailure::Network) => ReleaseReply::Error { reason: ReleaseError::Network },
    }
}

/// `window.fetch-latest-release`: sends `GET` to the address with `Accept` and `User-Agent` and nothing else, and
/// reads at most the largest reply asked.
#[must_use]
pub fn fetch_latest_release() -> AppAction {
    action(|args: Json, cancel, _progress| async move {
        let asked: ReleaseRequest = serde_json::from_value(args).map_err(|error| Thrown::message(error.to_string()))?;
        let Some(url) = test_address().or(asked.url).filter(|url| !url.is_empty()) else {
            return serde_json::to_value(ReleaseReply::NoRequest).map_err(|error| Thrown::message(error.to_string()));
        };
        let headers = [("Accept", "application/vnd.github+json"), ("User-Agent", asked.user_agent.as_str())];
        let limit = Duration::from_millis(asked.time_limit_ms);
        let reply = tokio::select! {
            got = get(&url, &headers, asked.largest_reply_bytes, limit) => reply_of(got),
            () = cancel.cancelled() => ReleaseReply::Error { reason: ReleaseError::Network },
        };
        serde_json::to_value(reply).map_err(|error| Thrown::message(error.to_string()))
    })
}

fn is_on(state: &AppState) -> bool {
    !matches!(setting(&state.settings, CHECK_FOR_UPDATES), Ok(SettingValue::Boolean(false)))
}

/// Starts the check by itself, as **Check for updates** would, but saying nothing when it fails.
fn check_by_itself(core: &Arc<RealCore>) {
    core.start_soon(CHECK_UPDATE, Some(serde_json::json!({ "by": "start" })));
}

/// Starts the timer once the window shows: the first check after its wait, then every 24 hours, each only while the
/// setting is on; and a check at once when the setting is turned on.
pub fn start_timer(core: &Arc<RealCore>) {
    let weak: Weak<RealCore> = Arc::downgrade(core);
    tokio::spawn(async move {
        tokio::time::sleep(first_delay()).await;
        loop {
            let Some(core) = weak.upgrade() else { return };
            if is_on(&core.services().state.get()) {
                check_by_itself(&core);
            }
            drop(core);
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
    let was_on = Arc::new(AtomicBool::new(is_on(&core.services().state.get())));
    let weak = Arc::downgrade(core);
    core.services().state.listen(Arc::new(move |event, state| {
        if !matches!(event, AppEvent::Settings(_)) {
            return;
        }
        let on = is_on(state);
        if on && !was_on.swap(on, Ordering::SeqCst) {
            if let Some(core) = weak.upgrade() {
                check_by_itself(&core);
            }
        } else {
            was_on.store(on, Ordering::SeqCst);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_of_the_action_names_why_nothing_came_back() {
        let reply = reply_of(Ok(datardo_engines::transport::http::HttpReply { status: 200, body: "{}".to_owned() }));
        assert_eq!(reply, ReleaseReply::Reply { status: 200.0, body: "{}".to_owned() });
        assert_eq!(reply_of(Err(HttpFailure::TimedOut)), ReleaseReply::Error { reason: ReleaseError::TimedOut });
        assert_eq!(reply_of(Err(HttpFailure::TooLarge)), ReleaseReply::Error { reason: ReleaseError::TooLarge });
    }
}
