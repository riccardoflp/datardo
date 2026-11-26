//! Ported from `src/features/home/card.ts`
//! Feature: home.card. One saved connection on Home: a band in its color, its name, its engine (and its version while
//! connected), its address without credentials (`home.address`), its marks, its state, and the one button its state
//! calls for. It is made from the connection as it is saved and from its state, never from the connection string.

use super::address::{AddressInput, address, address_hosts};
use super::text;
use crate::connection::server_info::server_text;
use datardo_shared::color::ConnectionColor;
use datardo_shared::connection::{ConnectionStateName, ConnectionView};
use datardo_shared::engine_request::EngineName;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::connections::{ConnectionsState, LiveConnection};
use serde::Serialize;

/// What the card is drawn from: the saved connections and their states, the current connection, and this one.
#[derive(Clone, Copy, Debug)]
pub struct CardInput<'a> {
    /// The saved connections and their states.
    pub connections: &'a ConnectionsState,
    /// The current connection.
    pub current: Option<&'a ConnectionId>,
    /// This one.
    pub connection: &'a ConnectionView,
}

/// What the button of a card does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CardButtonKind {
    /// **Connect**.
    Connect,
    /// **Cancel**, while connecting.
    Cancel,
    /// **Go to**, when connected or reconnecting.
    GoTo,
}

/// The button of a card, by the state of its connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CardButton {
    /// What it does.
    pub kind: CardButtonKind,
    /// Its text.
    pub label: String,
    /// Its element: `nav.switch-connection@home`, or `connection.connect@home` for **Cancel**.
    pub element: &'static str,
}

/// The state as the card shows it: nothing when it is not connected.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct CardState {
    /// The state.
    pub name: ConnectionStateName,
    /// *Connecting…*, *Connected*, *Reconnecting…*, *Failed*; empty when not connected.
    pub text: String,
    /// The first line of the reason of a failure, shown under the state.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// What is shown when the pointer rests on the state: the whole reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A card, as Home draws it.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    /// The connection.
    pub id: ConnectionId,
    /// `home.card@home`.
    pub element: &'static str,
    /// The color of the band; none for the grey one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<ConnectionColor>,
    /// Its name.
    pub name: String,
    /// **MongoDB** or **Redis**, with the version while connected: `MongoDB 8.0`.
    pub engine: String,
    /// Its address (`home.address`).
    pub address: String,
    /// Every host, one for each line of the tooltip of the address.
    pub hosts: Vec<String>,
    /// Its marks.
    pub marks: Vec<String>,
    /// Its state.
    pub state: CardState,
    /// Its one button.
    pub button: CardButton,
    /// The card of the current connection is marked with a line in its color.
    pub current: bool,
    /// The label of its menu.
    pub menu_label: String,
    /// What a screen reader says: the name, the engine, the address, the marks and the state.
    pub spoken: String,
}

fn engine_text(connection: &ConnectionView, live: Option<&LiveConnection>) -> String {
    let engine = match connection.saved.engine {
        EngineName::Mongodb => text::card::engines::MONGODB,
        EngineName::Redis => text::card::engines::REDIS,
    };
    let shown = live
        .filter(|live| matches!(live.state, ConnectionStateName::Connected | ConnectionStateName::Reconnecting))
        .and_then(|live| live.server.as_ref());
    match shown {
        None => engine.to_owned(),
        Some(server) => server_text(server).split(" · ").next().unwrap_or(engine).to_owned(),
    }
}

/// The marks, in the order of the card, each only when it applies.
#[must_use]
pub fn marks_of(connection: &ConnectionView) -> Vec<String> {
    let saved = &connection.saved;
    let mut marks = Vec::new();
    if saved.read_only {
        marks.push(text::card::marks::READ_ONLY.to_owned());
    }
    if saved.ssh.is_some() {
        marks.push(text::card::marks::SSH.to_owned());
    }
    if saved.engine == EngineName::Mongodb && saved.publishes_to.is_some() {
        marks.push(text::card::marks::OPLOG.to_owned());
    }
    if saved.excluded.is_some() {
        marks.push(text::card::marks::EXCLUDED.to_owned());
    }
    marks
}

/// The first line of a text, as `text.split(/\r?\n/u)[0]` gives it.
fn first_line(text: &str) -> &str {
    let line = text.split('\n').next().unwrap_or_default();
    if text.len() > line.len() { line.strip_suffix('\r').unwrap_or(line) } else { line }
}

/// The state of the card, without the latency.
#[must_use]
pub fn card_state(live: Option<&LiveConnection>) -> CardState {
    let name = live.map_or(ConnectionStateName::NotConnected, |live| live.state);
    let reason = live.and_then(|live| live.reason.as_deref()).unwrap_or_default();
    let state = |text: &str, line: Option<String>, tooltip: Option<String>| CardState {
        name,
        text: text.to_owned(),
        line,
        tooltip,
    };
    let whole = (!reason.is_empty()).then(|| reason.to_owned());
    match name {
        ConnectionStateName::NotConnected => state("", None, None),
        ConnectionStateName::Connecting => state(text::card::states::CONNECTING, None, None),
        ConnectionStateName::Connected => state(text::card::states::CONNECTED, None, None),
        ConnectionStateName::Reconnecting => state(text::card::states::RECONNECTING, None, whole),
        ConnectionStateName::Failed => {
            state(text::card::states::FAILED, whole.as_ref().map(|reason| first_line(reason).to_owned()), whole.clone())
        }
    }
}

/// The one button: **Connect**, **Cancel** while connecting, **Go to** when connected or reconnecting.
#[must_use]
pub fn button_of(state: ConnectionStateName) -> CardButton {
    let (kind, label, element) = match state {
        ConnectionStateName::Connecting => (CardButtonKind::Cancel, text::card::CANCEL, "connection.connect@home"),
        ConnectionStateName::Connected | ConnectionStateName::Reconnecting => {
            (CardButtonKind::GoTo, text::card::GO_TO, "nav.switch-connection@home")
        }
        ConnectionStateName::NotConnected | ConnectionStateName::Failed => {
            (CardButtonKind::Connect, text::card::CONNECT, "nav.switch-connection@home")
        }
    };
    CardButton { kind, label: label.to_owned(), element }
}

/// The card of a connection.
#[must_use]
pub fn view(input: &CardInput<'_>) -> CardView {
    let connection = input.connection;
    let live = input.connections.live.get(connection.saved.id.as_str());
    let state = card_state(live);
    let engine = engine_text(connection, live);
    let where_ = address(&AddressInput::from(connection));
    let marks = marks_of(connection);
    let spoken = [connection.saved.name.as_str(), engine.as_str(), where_.as_str()]
        .into_iter()
        .chain(marks.iter().map(String::as_str))
        .chain([state.text.as_str()])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    CardView {
        id: connection.saved.id.clone(),
        element: "home.card@home",
        color: connection.saved.color.clone(),
        name: connection.saved.name.clone(),
        engine,
        address: where_,
        hosts: address_hosts(&AddressInput::from(connection)),
        button: button_of(state.name),
        marks,
        state,
        current: input.current == Some(&connection.saved.id),
        menu_label: text::card::menu(&connection.saved.name),
        spoken,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::tab::testing::{local, saved};
    use datardo_shared::connection::{SshAuthentication, SshSettings};
    use datardo_shared::exclusion::True;
    use datardo_shared::json::to_json;
    use datardo_shared::state::connections::initial_connections_state;
    use serde_json::json;

    fn production() -> ConnectionView {
        let mut connection = saved("production", "Production", EngineName::Mongodb);
        connection.saved.folder = Some("Live".to_owned());
        connection.saved.color = ConnectionColor::from_kept("red");
        connection.saved.read_only = true;
        connection.saved.hosts = "db1.example.com:27017,db2.example.com:27017".to_owned();
        connection.saved.ssh = Some(SshSettings {
            host: "bastion.example.com".to_owned(),
            port: 22,
            username: "deploy".to_owned(),
            authentication: SshAuthentication::Agent,
            private_key_file: None,
        });
        connection
    }

    fn cache_local() -> ConnectionView {
        saved("cache-local", "Cache local", EngineName::Redis)
    }

    fn state_of(connections: &[ConnectionView]) -> ConnectionsState {
        let mut state = initial_connections_state();
        state.loaded = true;
        state.saved = connections.to_vec();
        state
    }

    fn with_live(mut state: ConnectionsState, connection: &str, live: Json) -> ConnectionsState {
        state.live.insert(connection, serde_json::from_value(live).unwrap());
        state
    }

    use datardo_shared::json::Json;

    fn card_of(state: &ConnectionsState, connection: &ConnectionView) -> CardView {
        view(&CardInput { connections: state, current: None, connection })
    }

    /// Whether `actual` holds every field of `expected`, as `toMatchObject` checks.
    fn matches(actual: &Json, expected: &Json) -> bool {
        match (actual, expected) {
            (Json::Object(actual), Json::Object(expected)) => {
                expected.iter().all(|(key, value)| actual.get(key).is_some_and(|field| matches(field, value)))
            }
            _ => actual == expected,
        }
    }

    mod home_card {
        use super::*;

        #[test]
        fn production_a_red_read_only_mongodb_connection_through_an_ssh_tunnel_shows_what_the_card_says() {
            let card = to_json(&card_of(&state_of(&[production(), local()]), &production()));
            let expected = json!({
                "color": "red",
                "name": "Production",
                "engine": "MongoDB",
                "address": "db1.example.com:27017 +1 via bastion.example.com",
                "marks": ["Read-only", "SSH"],
                "button": { "kind": "connect", "label": "Connect" },
            });
            assert!(matches(&card, &expected), "{card}");
        }

        #[test]
        fn the_card_of_archive_excluded_from_searches_shows_excluded_from_searches_after_its_other_marks() {
            // The part of `connection.menu` (Include in searches) belongs to that card.
            let mut archive = production();
            archive.saved.name = "Archive".to_owned();
            archive.saved.excluded = Some(True);
            let state = state_of(&[production()]);
            assert_eq!(card_of(&state, &archive).marks, ["Read-only", "SSH", "Excluded from searches"]);
            archive.saved.excluded = None;
            assert_eq!(card_of(&state, &archive).marks, ["Read-only", "SSH"]);
        }

        #[test]
        fn no_card_shows_a_user_name_a_password_or_the_options_of_a_connection_string() {
            let mut careless = saved("careless", "Careless", EngineName::Mongodb);
            careless.saved.hosts = "mongodb://ann:s3cret@db.example.com:27017/shop?authSource=admin".to_owned();
            let shown = to_json(&card_of(&state_of(std::slice::from_ref(&careless)), &careless)).to_string();
            for secret in ["ann", "s3cret", "authSource", "shop"] {
                assert!(!shown.contains(secret), "{shown}");
            }
        }

        #[test]
        fn while_connecting_the_card_shows_connecting_and_cancel_connected_connected_its_version_and_go_to() {
            let state = with_live(state_of(&[local()]), "local", json!({ "state": "connecting" }));
            let card = to_json(&card_of(&state, &local()));
            assert!(matches(&card, &json!({ "state": { "text": "Connecting…" }, "button": { "label": "Cancel" } })));
            let server =
                json!({ "engine": "mongodb", "version": "8.0.4", "topology": { "kind": "standalone" }, "hosts": [] });
            let state = with_live(state, "local", json!({ "state": "connected", "server": server }));
            let card = to_json(&card_of(&state, &local()));
            let expected = json!({
                "engine": "MongoDB 8.0",
                "state": { "text": "Connected" },
                "button": { "label": "Go to", "element": "nav.switch-connection@home" },
            });
            assert!(matches(&card, &expected), "{card}");
        }

        #[test]
        fn a_failed_connection_shows_failed_the_first_line_of_the_reason_and_connect() {
            let state = with_live(
                state_of(&[local()]),
                "local",
                json!({ "state": "failed", "reason": "connect ECONNREFUSED\nat line 2" }),
            );
            let card = to_json(&card_of(&state, &local()));
            let expected = json!({
                "state": {
                    "text": "Failed",
                    "line": "connect ECONNREFUSED",
                    "tooltip": "connect ECONNREFUSED\nat line 2",
                },
                "button": { "label": "Connect" },
            });
            assert!(matches(&card, &expected), "{card}");
        }

        #[test]
        fn a_lost_connection_shows_reconnecting_and_go_to_and_no_latency() {
            let state = with_live(state_of(&[local()]), "local", json!({ "state": "reconnecting", "reason": "drop" }));
            let card = to_json(&card_of(&state, &local()));
            let expected =
                json!({ "state": { "text": "Reconnecting…", "tooltip": "drop" }, "button": { "label": "Go to" } });
            assert!(matches(&card, &expected), "{card}");
            assert!(!card.to_string().contains(" ms"));
        }

        #[test]
        fn a_mongodb_connection_linked_to_a_redis_connection_shows_redis_oplog_the_redis_connection_does_not() {
            let mut linked = saved("linked", "Linked", EngineName::Mongodb);
            linked.saved.publishes_to = Some(ConnectionId::from("cache-local"));
            let state = state_of(&[linked.clone(), cache_local()]);
            assert_eq!(card_of(&state, &linked).marks, ["redis-oplog"]);
            assert!(card_of(&state, &cache_local()).marks.is_empty());
        }

        #[test]
        fn a_screen_reader_says_the_name_the_engine_the_address_the_marks_and_the_state() {
            assert_eq!(
                card_of(&state_of(&[production()]), &production()).spoken,
                "Production, MongoDB, db1.example.com:27017 +1 via bastion.example.com, Read-only, SSH"
            );
        }

        #[test]
        fn a_card_writes_the_json_of_typescript() {
            let card = to_json(&view(&CardInput {
                connections: &state_of(&[local()]),
                current: Some(&ConnectionId::from("local")),
                connection: &local(),
            }));
            assert_eq!(
                card,
                json!({
                    "id": "local",
                    "element": "home.card@home",
                    "color": "blue",
                    "name": "Local",
                    "engine": "MongoDB",
                    "address": "localhost:27017",
                    "hosts": ["localhost:27017"],
                    "marks": [],
                    "state": { "name": "not-connected", "text": "" },
                    "button": { "kind": "connect", "label": "Connect", "element": "nav.switch-connection@home" },
                    "current": true,
                    "menuLabel": "Menu of Local",
                    "spoken": "Local, MongoDB, localhost:27017",
                })
            );
        }
    }
}
