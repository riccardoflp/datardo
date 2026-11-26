//! Ported from `src/features/palette/recent.ts`
//! Feature: palette.recent
//!
//! The things used last, most recent first: what Go to lists before anything is typed, and what Home offers under
//! **Jump back in**. A place is added, or moved to the front, each time a tab of a connection becomes active; the list
//! keeps 50 and holds names only. Nothing is asked of a deployment: the list is in Datardo's own data.

use crate::nav::path::path_segments;
use crate::nav::types::{ConnectionStatus, SavedConnection};
use crate::tab::same_target::target_key;
use crate::tab::strip::icon_of;
use crate::tab::title::tab_title;
use crate::tab::types::read_tab_shows;
use datardo_shared::color::ConnectionColor;
use datardo_shared::feature::{Context, Decided, Platform, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::palette::RecentPlace;
use datardo_shared::state::tabs::{TabShows, active_tab_of, connection_of_shows};
use serde::Serialize;

/// How many recent places are kept, across starts (Datardo's choice).
pub const RECENT_KEPT: usize = 50;

/// How many Go to lists with nothing typed (Datardo's choice).
pub const RECENT_IN_GO_TO: usize = 12;

/// The app read that answers with the stored list.
pub const RECENT_ACTION: &str = "palette.recent";

/// The connection of a recent place, with the name and the color it has now.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RecentConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
    /// Its color.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
}

/// A recent place as Go to and Home show it.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentEntry {
    /// The place.
    pub place: RecentPlace,
    /// What it shows, as `tab.same-target` compares it.
    pub key: String,
    /// Its title, as the strip would write it (`tab.title`).
    pub title: String,
    /// Its icon.
    pub icon: String,
    /// Its connection.
    pub connection: RecentConnection,
    /// Its path as the scope bar writes it: `Local / shop / orders`.
    pub path: String,
    /// The same without the connection: `shop / orders`.
    pub path_in_connection: String,
    /// Where it is, as Go to writes the context of a row: the path without its last part, `Local / shop`.
    pub context: String,
}

/// Whether what a tab shows can be a recent place: never a tab of the app, nor a playground never saved.
#[must_use]
pub fn is_recent_place(shows: &TabShows) -> bool {
    match shows {
        TabShows::App { .. } => false,
        TabShows::Playground { file, .. } => file.is_some(),
        _ => true,
    }
}

/// The list with a place at its front, once, and no more than [`RECENT_KEPT`]; the list as it is when the place
/// cannot be a recent one.
#[must_use]
pub fn with_place(recent: &[RecentPlace], place: RecentPlace, platform: Platform) -> Vec<RecentPlace> {
    if !is_recent_place(&place.shows) {
        return recent.to_vec();
    }
    let key = target_key(&place.shows, platform);
    let others = recent.iter().filter(|each| target_key(&each.shows, platform) != key).cloned();
    std::iter::once(place).chain(others).take(RECENT_KEPT).collect()
}

/// The list without the places of some keys (`home.forget-recent`).
#[must_use]
pub fn without_places(recent: &[RecentPlace], keys: &[String], platform: Platform) -> Vec<RecentPlace> {
    recent.iter().filter(|each| !keys.contains(&target_key(&each.shows, platform))).cloned().collect()
}

/// The list without the places of the connections that are not saved (`tab.connection-gone`).
#[must_use]
pub fn with_saved_only(recent: &[RecentPlace], is_saved: impl Fn(&ConnectionId) -> bool) -> Vec<RecentPlace> {
    recent.iter().filter(|each| connection_of_shows(&each.shows).is_some_and(&is_saved)).cloned().collect()
}

/// A stored place, or `None` when it is not one (it is then left out, and the others are kept).
#[must_use]
pub fn read_recent_place(value: &Json) -> Option<RecentPlace> {
    let object = value.as_object()?;
    let shows = object.get("shows").and_then(read_tab_shows)?;
    let at = object.get("at").and_then(Json::as_f64).filter(|at| at.is_finite())?;
    if !is_recent_place(&shows) {
        return None;
    }
    let section = object.get("section").and_then(Json::as_str).map(str::to_owned);
    Some(RecentPlace { shows, section, at })
}

/// Asks Datardo's own data for the list. Nothing is sent to a deployment.
#[must_use]
pub fn request(_context: &Context, _args: &Json) -> ReadRequest {
    ReadRequest::App { action: RECENT_ACTION.to_owned(), args: Json::Null }
}

/// The places of the reply, most recent first, at most [`RECENT_KEPT`]; what is not a place is left out.
#[must_use]
pub fn parse(replies: &[Json]) -> Vec<RecentPlace> {
    match replies.first() {
        Some(Json::Array(list)) => list.iter().filter_map(read_recent_place).take(RECENT_KEPT).collect(),
        _ => Vec::new(),
    }
}

fn start(context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(request(context, args)))
}

fn parse_replies(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&parse(&replies)))
}

/// `palette.recent`: the stored list, by [`request`] and [`parse`], as the area's index registers it.
pub const RECENT: ReadFeature = ReadFeature { id: "palette.recent", request: start, parse: parse_replies, after: None };

/// The saved connections as the path needs them.
fn path_connections(state: &AppState) -> Vec<SavedConnection> {
    state
        .connections
        .saved
        .iter()
        .map(|saved| SavedConnection {
            id: saved.saved.id.clone(),
            name: saved.saved.name.clone(),
            engine: saved.saved.engine,
            read_only: saved.saved.read_only,
            status: ConnectionStatus::NotConnected,
            folder: None,
            color: None,
            publishes_to: None,
            keeps_undo: None,
        })
        .collect()
}

/// A place as Go to and Home show it, with the name and the color its connection has now.
#[must_use]
pub fn entry_of(state: &AppState, place: &RecentPlace) -> Option<RecentEntry> {
    let id = connection_of_shows(&place.shows)?;
    let saved = saved_connection(&state.connections, id)?;
    let names = |connection: &ConnectionId| {
        saved_connection(&state.connections, connection).map(|saved| saved.saved.name.clone())
    };
    let segments: Vec<String> =
        path_segments(&place.shows, &path_connections(state)).into_iter().map(|segment| segment.label).collect();
    Some(RecentEntry {
        place: place.clone(),
        key: target_key(&place.shows, state.app.platform),
        title: tab_title(&place.shows, &[], &names).text,
        icon: icon_of(&place.shows).to_owned(),
        connection: RecentConnection {
            id: id.clone(),
            name: saved.saved.name.clone(),
            color: saved.saved.color.clone(),
        },
        path: segments.join(" / "),
        path_in_connection: segments.get(1..).unwrap_or_default().join(" / "),
        context: segments.get(..segments.len().saturating_sub(1)).unwrap_or_default().join(" / "),
    })
}

/// Every recent place of a saved connection, most recent first.
#[must_use]
pub fn recent_entries(state: &AppState) -> Vec<RecentEntry> {
    parse(&[to_json(&state.palette.recent)]).iter().filter_map(|place| entry_of(state, place)).collect()
}

/// What Go to lists under **Recent**: the first 12, leaving out what the active tab shows.
#[must_use]
pub fn recent_in_go_to_of(state: &AppState) -> Vec<RecentEntry> {
    let active_key = active_tab_of(&state.tabs).map(|active| target_key(&active.shows, state.app.platform));
    recent_entries(state)
        .into_iter()
        .filter(|entry| Some(&entry.key) != active_key.as_ref())
        .take(RECENT_IN_GO_TO)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_json;
    use crate::palette::testing::{PaletteHarness, collection, home, orders, staging, users};
    use crate::tab::testing::app_page;
    use serde_json::json;

    fn titles(h: &PaletteHarness) -> Vec<String> {
        recent_entries(&h.tabs.state).into_iter().map(|entry| entry.title).collect()
    }

    mod palette_recent {
        use super::*;

        #[test]
        fn after_making_active_orders_then_users_then_orders_again_the_list_starts_with_orders_then_users() {
            let mut h = PaletteHarness::new();
            h.open(&orders());
            h.open(&users());
            let tab = h.tabs.on("orders");
            h.start(crate::tab::activate::FEATURE, tab);
            assert_eq!(titles(&h), ["orders", "users"]);
        }

        #[test]
        fn with_orders_active_go_to_with_nothing_typed_starts_with_users_not_with_orders() {
            let mut h = PaletteHarness::new();
            h.open(&users());
            h.open(&orders());
            let listed: Vec<String> = recent_in_go_to_of(&h.tabs.state).into_iter().map(|entry| entry.title).collect();
            assert_eq!(listed, ["users"]);
        }

        #[test]
        fn settings_and_home_never_appear_among_the_recent_places() {
            let mut h = PaletteHarness::new();
            h.open(&home());
            h.open(&app_page("settings"));
            h.open(&orders());
            h.open(&home());
            assert_eq!(titles(&h), ["orders"]);
        }

        #[test]
        fn after_51_different_collections_were_opened_the_first_one_is_no_longer_listed() {
            let mut h = PaletteHarness::new();
            for index in 1..=51 {
                h.open(&collection(&format!("c{index}"), "shop", None));
            }
            assert_eq!(titles(&h).len(), 50);
            assert!(!titles(&h).iter().any(|title| title == "c1"));
        }

        #[test]
        fn removing_the_connection_staging_removes_every_recent_place_of_staging() {
            let mut h = PaletteHarness::new();
            h.open(&collection("orders", "shop", Some(staging().saved.id)));
            h.open(&orders());
            h.remove_connection(&staging().saved.id);
            let shown: Vec<TabShows> =
                recent_entries(&h.tabs.state).into_iter().map(|entry| entry.place.shows).collect();
            assert_eq!(shown, [orders()]);
        }

        #[test]
        fn is_read_from_datardo_s_own_data_and_asks_nothing_of_a_deployment() {
            let h = PaletteHarness::new();
            assert_json(
                &request(&h.tabs.context("palette.recent"), &Json::Null),
                &json!({ "kind": "app", "action": "palette.recent", "args": null }),
            );
            let reply = json!([{ "shows": to_json(&orders()), "at": 1 }, { "shows": to_json(&home()), "at": 2 }, "not a place"]);
            assert_json(&parse(&[reply]), &json!([{ "shows": to_json(&orders()), "at": 1 }]));
        }
    }
}
