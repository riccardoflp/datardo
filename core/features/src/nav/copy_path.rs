//! Ported from `src/features/nav/copy-path.ts`
//! Feature: nav.copy-path. Copies the name of what the active tab shows, as the engine writes it, never naming the
//! connection: `shop.orders`, `orders:2026:*`, `orders:2026:42`, `Monitor`.

use super::path::path_segments;
use super::text::copy_path as text;
use super::types::{NavInput, app_plan, app_step, nav_input};
use datardo_shared::feature::{After, Answers, Context, Decided, Level, OperationFeature, Outcome, run};
use datardo_shared::js::{js_slice, utf16_length};
use datardo_shared::state::tabs::TabShows;
use serde_json::json;

/// How much of the copied text the notification shows (Datardo's choice).
pub const NOTIFICATION_LENGTH: usize = 80;

/// The text Copy path copies for what a tab shows, or `None` for a tab of the app, which has none.
#[must_use]
pub fn copied_text(tab: &TabShows) -> Option<String> {
    match tab {
        TabShows::App { .. } => None,
        TabShows::Collection { database, collection, .. } | TabShows::Document { database, collection, .. } => {
            Some(format!("{database}.{collection}"))
        }
        TabShows::Keys { database, namespace, .. } => Some(match namespace {
            None => format!("db{database}"),
            Some(namespace) => format!("{namespace}*"),
        }),
        TabShows::Key { key, .. } => Some(key.clone()),
        TabShows::Page { .. } | TabShows::Playground { .. } | TabShows::Console { .. } => Some(
            path_segments(tab, &[])
                .iter()
                .skip(1)
                .map(|segment| segment.label.as_str())
                .collect::<Vec<_>>()
                .join(" / "),
        ),
    }
}

/// Whether Copy path is offered: the active tab belongs to a connection.
#[must_use]
pub fn is_offered(tab: &TabShows) -> bool {
    copied_text(tab).is_some()
}

/// The text as the notification says it: cut at 80 characters.
#[must_use]
pub fn notified(copied: &str) -> String {
    if utf16_length(copied) > NOTIFICATION_LENGTH {
        format!("{}…", js_slice(copied, NOTIFICATION_LENGTH))
    } else {
        copied.to_owned()
    }
}

/// The plan for the nav input given: nothing on a tab of the app.
#[must_use]
pub fn plan_for(input: &NavInput) -> Outcome {
    let Some(copied) = copied_text(&input.active_tab.shows) else {
        return run(app_plan("Copy path", Vec::new(), Vec::new()));
    };
    run(app_plan(
        "Copy path",
        vec![app_step(&format!("copy {copied} to the clipboard"), "nav.copy", json!({ "text": copied }))],
        vec![After::Notify {
            level: Level::Success,
            text: text::copied(&notified(&copied)),
            actions: None,
            details: None,
            element: None,
        }],
    ))
}

/// Copies the path of the active tab.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(plan_for(&nav_input(&context.state)))
}

/// The feature, as the runner starts it.
pub const COPY_PATH: OperationFeature = OperationFeature { id: "nav.copy-path", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_copy_path {
        use super::super::*;
        use crate::nav::testing::{cache_local, input, keys_of, local, orders_tab, outcome_json};

        #[test]
        fn on_the_collection_tab_of_orders_in_shop_copies_shop_orders_and_says_copied_shop_orders() {
            let nav = NavInput { connections: vec![local()], active_tab: orders_tab(), ..input() };
            let outcome = outcome_json(&plan_for(&nav));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(
                outcome["plan"]["steps"],
                json!([{
                    "kind": "app",
                    "text": "copy shop.orders to the clipboard",
                    "action": "nav.copy",
                    "args": { "text": "shop.orders" }
                }])
            );
            assert_eq!(
                outcome["plan"]["after"],
                json!([{ "kind": "notify", "level": "success", "text": "Copied shop.orders" }])
            );
        }

        #[test]
        fn on_the_document_tab_of_a_document_of_shop_orders_copies_shop_orders() {
            let tab = TabShows::Document {
                connection: local().id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                id: "65f1…a2c".to_owned(),
                id_json: None,
                new_document: None,
                view: None,
            };
            assert_eq!(copied_text(&tab).as_deref(), Some("shop.orders"));
        }

        #[test]
        fn on_the_keys_tab_of_orders_2026_copies_orders_2026_on_the_key_tab_of_orders_2026_42_the_name() {
            assert_eq!(
                copied_text(&keys_of(&cache_local(), 0, Some("orders:2026:"))).as_deref(),
                Some("orders:2026:*")
            );
            assert_eq!(copied_text(&keys_of(&cache_local(), 3, None)).as_deref(), Some("db3"));
            let key = TabShows::Key {
                connection: cache_local().id,
                database: 0,
                key: "orders:2026:42".to_owned(),
                key_hex: None,
                separator: ":".to_owned(),
            };
            assert_eq!(copied_text(&key).as_deref(), Some("orders:2026:42"));
        }

        #[test]
        fn on_the_monitor_page_of_local_copies_monitor_on_a_page_of_a_database_the_path_without_the_connection() {
            let page = |page: &str, title: &str, database: Option<&str>| TabShows::Page {
                connection: local().id,
                title: title.to_owned(),
                page: page.to_owned(),
                database: database.map(str::to_owned),
                of: None,
            };
            assert_eq!(copied_text(&page("monitor", "Monitor", None)).as_deref(), Some("Monitor"));
            assert_eq!(
                copied_text(&page("diagram", "Relationship diagram", Some("shop"))).as_deref(),
                Some("shop / Relationship diagram")
            );
        }

        /// The TypeScript also reads the scope bar, which the window draws (D76).
        #[test]
        fn on_home_is_not_shown_and_copies_nothing() {
            assert!(!is_offered(&input().active_tab.shows));
            let outcome = outcome_json(&plan_for(&input()));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["steps"], json!([]));
        }

        #[test]
        fn cuts_the_notification_at_80_characters() {
            assert_eq!(notified(&"x".repeat(100)), format!("{}…", "x".repeat(80)));
        }
    }
}
