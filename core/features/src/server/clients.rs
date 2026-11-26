//! Ported from `src/features/server/clients.ts`
//! Feature: server.clients
//!
//! The Clients section of the Server page: who is connected to the server, what each is doing, and **Disconnect…** on
//! each. The table is sorted by **ID** to start with; the filter looks, without case, in the address, the name, the
//! user, the command and the state; a row selected stays selected across refreshes by its `id`.

use super::kill_client::disconnect_control;
use super::read_clients::ServerClient;
use super::text;
use super::types::{
    Inspection, PartRead, ServerControl, bytes_tooltip, clock_text, copy_control, count_text, holds_without_case,
    number_of_text, sentence_of, size_or_missing, time_or_missing, value_of,
};
use datardo_shared::connection::ConnectionView;
use datardo_shared::js::{js_trim, locale_compare};
use datardo_shared::json::to_json;
use datardo_shared::zone::LocalZone;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// The columns of the table, in their order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ClientColumn {
    Id,
    Address,
    Name,
    User,
    Db,
    Age,
    Idle,
    Command,
    State,
    Subscriptions,
    Memory,
}

impl ClientColumn {
    /// The column as the TypeScript writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Address => "address",
            Self::Name => "name",
            Self::User => "user",
            Self::Db => "db",
            Self::Age => "age",
            Self::Idle => "idle",
            Self::Command => "command",
            Self::State => "state",
            Self::Subscriptions => "subscriptions",
            Self::Memory => "memory",
        }
    }
}

/// The columns, in the order of the table.
pub const CLIENT_COLUMNS: [ClientColumn; 11] = [
    ClientColumn::Id,
    ClientColumn::Address,
    ClientColumn::Name,
    ClientColumn::User,
    ClientColumn::Db,
    ClientColumn::Age,
    ClientColumn::Idle,
    ClientColumn::Command,
    ClientColumn::State,
    ClientColumn::Subscriptions,
    ClientColumn::Memory,
];

/// The order of a column.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    /// The direction as the TypeScript writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ascending => "ascending",
            Self::Descending => "descending",
        }
    }
}

/// How the table is sorted.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ClientSort {
    /// The column.
    pub column: ClientColumn,
    /// The direction.
    pub direction: SortDirection,
}

/// The sort to start with: by **ID**.
pub const INITIAL_CLIENT_SORT: ClientSort =
    ClientSort { column: ClientColumn::Id, direction: SortDirection::Ascending };

/// The columns a first click sorts the largest first: the times, the subscriptions, the memory (Datardo's choice).
const LARGEST_FIRST: [ClientColumn; 4] =
    [ClientColumn::Age, ClientColumn::Idle, ClientColumn::Subscriptions, ClientColumn::Memory];

/// The sort after a click on a column header: by it, or the other way on a second click.
#[must_use]
pub fn sorted_by(sort: ClientSort, column: ClientColumn) -> ClientSort {
    if sort.column == column {
        let direction = match sort.direction {
            SortDirection::Ascending => SortDirection::Descending,
            SortDirection::Descending => SortDirection::Ascending,
        };
        return ClientSort { column, direction };
    }
    let direction = if LARGEST_FIRST.contains(&column) { SortDirection::Descending } else { SortDirection::Ascending };
    ClientSort { column, direction }
}

/// **State**: the letters of `flags` as words, separated by commas; `N` is nothing; a letter not known as it is.
#[must_use]
pub fn state_words(flags: Option<&str>) -> String {
    let mut words: Vec<String> = Vec::new();
    for letter in flags.unwrap_or_default().chars() {
        if letter == 'N' {
            continue;
        }
        let word = text::state(letter).map_or_else(|| letter.to_string(), str::to_owned);
        if !words.contains(&word) {
            words.push(word);
        }
    }
    words.join(", ")
}

/// The subscriptions of a client: `sub` + `psub` + `ssub`.
#[must_use]
pub fn subscriptions_of(client: &ServerClient) -> f64 {
    client.channels.unwrap_or(0.0) + client.patterns.unwrap_or(0.0) + client.shard_channels.unwrap_or(0.0)
}

/// A count of a client that JavaScript holds true: present, not 0 and not NaN.
fn truthy(value: Option<f64>) -> Option<f64> {
    value.filter(|value| *value != 0.0 && !value.is_nan())
}

/// The tooltip of **Subscriptions**: *2 channels, 1 pattern*.
#[must_use]
pub fn subscriptions_tooltip(client: &ServerClient) -> String {
    [
        truthy(client.channels).map(text::clients::channels),
        truthy(client.patterns).map(text::clients::patterns),
        truthy(client.shard_channels).map(text::clients::shard_channels),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

/// What the Clients section is drawn from: the clients read, and what the tab keeps of the section.
#[derive(Clone, PartialEq, Debug)]
pub struct ClientsState {
    /// The connection.
    pub connection: ConnectionView,
    /// The clients read.
    pub clients: Option<PartRead<Vec<ServerClient>>>,
    /// When the clients were read, in milliseconds since 1970.
    pub read_at: Option<f64>,
    /// The filter.
    pub filter: String,
    /// **Idle ≤**, as typed; empty for every client.
    pub idle_at_most: String,
    /// The sort.
    pub sort: ClientSort,
    /// The `id` of the client selected.
    pub selected: Option<String>,
    /// The `id` of the clients whose disconnection runs.
    pub disconnecting: Vec<String>,
}

/// A row of the table.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientRow {
    /// Its id.
    pub id: String,
    /// **Address**.
    pub address: String,
    /// **Name**.
    pub name: String,
    /// **Datardo** and **this page**.
    pub marks: Vec<String>,
    /// **User**.
    pub user: String,
    /// **DB**.
    pub db: String,
    /// **Age**.
    pub age: String,
    /// **Idle**.
    pub idle: String,
    /// **Command**.
    pub command: String,
    /// **State**.
    pub state: String,
    /// **Subscriptions**.
    pub subscriptions: String,
    /// Its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscriptions_tooltip: Option<String>,
    /// **Memory**.
    pub memory: String,
    /// Its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_tooltip: Option<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// **Disconnect…**, **Copy address**, **Copy row**: the context menu and the `…` button.
    pub menu: Vec<ServerControl>,
}

/// The filter of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FilterView {
    /// Its placeholder.
    pub placeholder: String,
    /// Its value.
    pub value: String,
}

/// A field of the toolbar with its label.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LabeledValue {
    /// Its label.
    pub label: String,
    /// Its value.
    pub value: String,
}

/// The toolbar of the Clients section.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ClientsToolbar {
    /// The filter.
    pub filter: FilterView,
    /// **Idle ≤**.
    pub idle: LabeledValue,
    /// `3 of 340 clients · 14:02:11`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<String>,
}

/// A column header.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ClientHeader {
    /// The column.
    pub column: ClientColumn,
    /// Its label.
    pub label: String,
    /// Its direction, when the table is sorted by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sorted: Option<SortDirection>,
}

/// The table of the clients.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ClientsTable {
    /// The columns.
    pub columns: Vec<ClientHeader>,
    /// The rows.
    pub rows: Vec<ClientRow>,
}

/// What the Clients section shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientsView {
    /// The toolbar.
    pub toolbar: ClientsToolbar,
    /// The sentence of `CLIENT LIST` refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The table, once the clients were read: none when `CLIENT LIST` was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<ClientsTable>,
    /// No client matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_match: Option<String>,
    /// The inspector island.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspector: Option<Inspection>,
}

fn text_or_missing(value: Option<&str>) -> String {
    match value {
        None | Some("") => text::MISSING.to_owned(),
        Some(value) => value.to_owned(),
    }
}

/// A value to sort by: a number or a text.
enum SortValue {
    Number(f64),
    Text(String),
}

fn sort_value(client: &ServerClient, column: ClientColumn) -> SortValue {
    let text = |value: &Option<String>| SortValue::Text(value.clone().unwrap_or_default());
    match column {
        ClientColumn::Id => SortValue::Number(number_of_text(Some(&client.id)).unwrap_or(0.0)),
        ClientColumn::Address => text(&client.address),
        ClientColumn::Name => text(&client.name),
        ClientColumn::User => text(&client.user),
        ClientColumn::Db => SortValue::Number(client.database.unwrap_or(-1.0)),
        ClientColumn::Age => SortValue::Number(client.age_seconds.unwrap_or(-1.0)),
        ClientColumn::Idle => SortValue::Number(client.idle_seconds.unwrap_or(-1.0)),
        ClientColumn::Command => text(&client.command),
        ClientColumn::State => SortValue::Text(state_words(client.flags.as_deref())),
        ClientColumn::Subscriptions => SortValue::Number(subscriptions_of(client)),
        ClientColumn::Memory => SortValue::Number(client.memory_bytes.unwrap_or(-1.0)),
    }
}

fn ordering_of(difference: f64) -> Ordering {
    difference.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

/// The clients in the order of the sort; two equal values by `id`.
#[must_use]
pub fn sorted_clients(clients: &[ServerClient], sort: ClientSort) -> Vec<ServerClient> {
    let id = |client: &ServerClient| number_of_text(Some(&client.id)).unwrap_or(0.0);
    let mut sorted = clients.to_vec();
    sorted.sort_by(|one, other| {
        let compared = match (sort_value(one, sort.column), sort_value(other, sort.column)) {
            (SortValue::Number(first), SortValue::Number(second)) => ordering_of(first - second),
            (SortValue::Text(first), SortValue::Text(second)) => locale_compare(&first, &second),
            (first, second) => locale_compare(&value_text(first), &value_text(second)),
        };
        let signed = if sort.direction == SortDirection::Ascending { compared } else { compared.reverse() };
        signed.then_with(|| ordering_of(id(one) - id(other)))
    });
    sorted
}

fn value_text(value: SortValue) -> String {
    match value {
        SortValue::Number(number) => datardo_shared::js::js_number_text(number),
        SortValue::Text(text) => text,
    }
}

/// Whether a client is shown with the filter and **Idle ≤**.
#[must_use]
pub fn is_client_shown(client: &ServerClient, filter: &str, idle_at_most: &str) -> bool {
    if let Some(most) = number_of_text(Some(js_trim(idle_at_most)))
        && client.idle_seconds.is_none_or(|idle| idle > most)
    {
        return false;
    }
    let needle = js_trim(filter);
    let state = state_words(client.flags.as_deref());
    let haystack = [
        client.address.as_deref(),
        client.name.as_deref(),
        client.user.as_deref(),
        client.command.as_deref(),
        Some(&state),
    ];
    needle.is_empty() || haystack.into_iter().flatten().any(|each| holds_without_case(each, needle))
}

fn client_row(state: &ClientsState, client: &ServerClient) -> ClientRow {
    let subscriptions = subscriptions_of(client);
    let mut marks = Vec::new();
    if client.datardo || client.own {
        marks.push(text::clients::DATARDO.to_owned());
    }
    if client.own {
        marks.push(text::clients::THIS_PAGE.to_owned());
    }
    let row_text = client.fields.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join(" ");
    ClientRow {
        id: client.id.clone(),
        address: text_or_missing(client.address.as_deref()),
        name: text_or_missing(client.name.as_deref()),
        marks,
        user: text_or_missing(client.user.as_deref()),
        db: count_text(client.database),
        age: time_or_missing(client.age_seconds),
        idle: time_or_missing(client.idle_seconds),
        command: text_or_missing(client.command.as_deref()),
        state: state_words(client.flags.as_deref()),
        subscriptions: if subscriptions == 0.0 { String::new() } else { count_text(Some(subscriptions)) },
        subscriptions_tooltip: (subscriptions != 0.0).then(|| subscriptions_tooltip(client)),
        memory: size_or_missing(client.memory_bytes),
        memory_tooltip: bytes_tooltip(client.memory_bytes),
        selected: state.selected.as_deref() == Some(client.id.as_str()),
        menu: vec![
            disconnect_control(
                &state.connection,
                &to_json(client),
                "server.kill-client@row-menu",
                state.disconnecting.contains(&client.id),
            ),
            copy_control(text::clients::COPY_ADDRESS, client.address.as_deref().unwrap_or_default()),
            copy_control(text::clients::COPY_ROW, &row_text),
        ],
    }
}

/// **Disconnect…** of the inspector island, for the client selected.
#[must_use]
pub fn inspector_disconnect(state: &ClientsState, client: &ServerClient) -> ServerControl {
    disconnect_control(
        &state.connection,
        &to_json(client),
        "server.kill-client@inspector",
        state.disconnecting.contains(&client.id),
    )
}

/// Feature: server.clients — what the Clients section shows.
#[must_use]
pub fn view(state: &ClientsState, zone: &LocalZone) -> ClientsView {
    let error = sentence_of(state.clients.as_ref());
    let read = value_of(state.clients.as_ref());
    let clients: &[ServerClient] = read.map_or(&[], Vec::as_slice);
    let filtered: Vec<ServerClient> =
        clients.iter().filter(|client| is_client_shown(client, &state.filter, &state.idle_at_most)).cloned().collect();
    let shown = sorted_clients(&filtered, state.sort);
    let selected = clients.iter().find(|client| state.selected.as_deref() == Some(client.id.as_str()));
    let count = match (read, state.read_at) {
        (Some(_), Some(read_at)) => {
            Some(text::clients::count(shown.len() as f64, clients.len() as f64, &clock_text(read_at, zone)))
        }
        _ => None,
    };
    let columns = CLIENT_COLUMNS
        .iter()
        .map(|column| ClientHeader {
            column: *column,
            label: text::clients::column(*column).to_owned(),
            sorted: (state.sort.column == *column).then_some(state.sort.direction),
        })
        .collect();
    ClientsView {
        toolbar: ClientsToolbar {
            filter: FilterView { placeholder: text::clients::FILTER.to_owned(), value: state.filter.clone() },
            idle: LabeledValue { label: text::clients::IDLE.to_owned(), value: state.idle_at_most.clone() },
            count,
        },
        error,
        table: read
            .map(|_| ClientsTable { columns, rows: shown.iter().map(|client| client_row(state, client)).collect() }),
        no_match: (!clients.is_empty() && shown.is_empty()).then(|| text::clients::NO_MATCH.to_owned()),
        inspector: selected.map(|client| Inspection { title: client.id.clone(), fields: client.fields.clone() }),
    }
}

#[cfg(test)]
mod tests {
    mod server_clients {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::server::read_clients::{client_of_line, parse_part};
        use crate::server::testing::{ZONE, at, cache_local, cache_production, failed, json_of};
        use crate::server::types::read_part;
        use datardo_shared::json::Json;
        use serde_json::json;

        fn client(id: u32, fields: &str) -> ServerClient {
            client_of_line(&format!("id={id} {fields}"), Some("149"))
        }

        /// 340 clients: 3 blocked on blpop, idle 2, 9 and 30 seconds; the others on get, idle 100.
        fn many() -> Vec<ServerClient> {
            (1..=340)
                .map(|id| {
                    if id <= 3 {
                        let idle = [2, 9, 30][(id - 1) as usize];
                        client(
                            id,
                            &format!(
                                "addr=10.0.0.{id}:5000 name=worker idle={idle} flags=b cmd=blpop tot-mem={}",
                                1000 * id
                            ),
                        )
                    } else {
                        client(
                            id,
                            &format!("addr=10.0.1.{}:5000 name=api idle=100 flags=N cmd=get tot-mem={id}", id % 250),
                        )
                    }
                })
                .collect()
        }

        fn state(clients: Vec<ServerClient>, change: impl FnOnce(&mut ClientsState)) -> ClientsState {
            let mut state = ClientsState {
                connection: cache_local(),
                clients: Some(read_part(clients)),
                read_at: Some(at(14, 2, 11)),
                filter: String::new(),
                idle_at_most: String::new(),
                sort: INITIAL_CLIENT_SORT,
                selected: None,
                disconnecting: Vec::new(),
            };
            change(&mut state);
            state
        }

        fn rows(state: &ClientsState) -> Vec<ClientRow> {
            view(state, &ZONE).table.map(|table| table.rows).unwrap_or_default()
        }

        #[test]
        fn flags_xb_shows_in_a_transaction_blocked_flags_n_nothing_flags_nq_q() {
            assert_eq!(state_words(Some("xb")), "in a transaction, blocked");
            assert_eq!(state_words(Some("N")), "");
            assert_eq!(state_words(Some("Nq")), "q");
        }

        #[test]
        fn the_filter_blpop_shows_the_clients_whose_last_command_is_blpop_and_the_count_reads_3_of_340_clients() {
            let shown = view(&state(many(), |state| state.filter = "BLPOP".to_owned()), &ZONE);
            let commands: Vec<String> = shown.table.unwrap().rows.into_iter().map(|row| row.command).collect();
            assert_eq!(commands, ["blpop", "blpop", "blpop"]);
            assert_eq!(shown.toolbar.count.as_deref(), Some("3 of 340 clients · 14:02:11"));
        }

        #[test]
        fn idle_10_shows_the_clients_idle_for_10_seconds_or_less() {
            let ids: Vec<String> = rows(&state(many(), |state| state.idle_at_most = "10".to_owned()))
                .into_iter()
                .map(|row| row.id)
                .collect();
            assert_eq!(ids, ["1", "2"]);
        }

        #[test]
        fn age_3725_is_shown_as_1_h_2_min() {
            assert_eq!(rows(&state(vec![client(5, "age=3725")], |_| ()))[0].age, "1 h 2 min");
        }

        #[test]
        fn the_page_s_own_row_has_the_marks_datardo_and_this_page_and_its_disconnect_is_disabled_with_its_sentence() {
            let own = client(149, "addr=172.17.0.1:35768 name=datardo cmd=client|list");
            let shown = rows(&state(vec![own.clone(), client(150, "name=datardo-console")], |_| ()));
            let marks: Vec<Vec<String>> = shown.iter().map(|row| row.marks.clone()).collect();
            assert_eq!(marks, vec![vec!["Datardo", "this page"], vec!["Datardo"]]);
            assert_match(
                &shown[0].menu[0],
                &json!({ "kind": "start", "label": "Disconnect…", "element": "server.kill-client@row-menu",
                         "feature": "server.kill-client", "enabled": false,
                         "disabledBecause": "This is the connection Datardo reads this page with. Use Disconnect in the connection island." }),
            );
            assert_match(
                &inspector_disconnect(&state(vec![own.clone()], |_| ()), &own),
                &json!({ "element": "server.kill-client@inspector", "enabled": false }),
            );
            assert_match(&shown[1].menu[0], &json!({ "enabled": true }));
        }

        #[test]
        fn disconnect_is_disabled_on_a_read_only_connection_and_while_the_disconnection_of_its_client_runs() {
            let other = client(7, "addr=10.0.0.7:1");
            assert_match(
                &rows(&state(vec![other.clone()], |state| state.connection = cache_production()))[0].menu[0],
                &json!({ "enabled": false, "disabledBecause": "The connection Cache production is read-only." }),
            );
            assert_match(
                &rows(&state(vec![other], |state| state.disconnecting = vec!["7".to_owned()]))[0].menu[0],
                &json!({ "enabled": false }),
            );
        }

        #[test]
        fn sorting_by_memory_puts_the_largest_first_and_a_second_click_the_other_way() {
            let sort = sorted_by(INITIAL_CLIENT_SORT, ClientColumn::Memory);
            assert_eq!(json_of(&sort), json!({ "column": "memory", "direction": "descending" }));
            let ids: Vec<String> =
                rows(&state(many(), |state| state.sort = sort)).into_iter().take(3).map(|row| row.id).collect();
            assert_eq!(ids, ["3", "2", "1"]);
            assert_eq!(
                json_of(&sorted_by(sort, ClientColumn::Memory)),
                json!({ "column": "memory", "direction": "ascending" })
            );
            assert_eq!(rows(&state(many(), |_| ()))[0].id, "1");
        }

        #[test]
        fn subscriptions_add_sub_psub_and_ssub_with_2_channels_1_pattern_as_tooltip_empty_when_0() {
            let shown = rows(&state(vec![client(1, "sub=2 psub=1 ssub=0"), client(2, "sub=0 psub=0")], |_| ()));
            let pairs: Vec<(String, Option<String>)> =
                shown.into_iter().map(|row| (row.subscriptions, row.subscriptions_tooltip)).collect();
            assert_eq!(pairs, [("3".to_owned(), Some("2 channels, 1 pattern".to_owned())), (String::new(), None)]);
        }

        #[test]
        fn on_redis_6_0_with_no_laddr_the_table_is_the_same_and_the_inspector_island_has_no_local_address() {
            let without = client(42, "addr=10.0.0.7:52144 name=orders-api age=3600 idle=3 flags=b db=0 cmd=blpop");
            let with_local = client(
                42,
                "addr=10.0.0.7:52144 laddr=10.0.0.2:6379 name=orders-api age=3600 idle=3 flags=b db=0 cmd=blpop",
            );
            let without_menu = |state: &ClientsState| -> Vec<Json> {
                rows(state)
                    .iter()
                    .map(|row| {
                        let mut row = json_of(row);
                        row.as_object_mut().map(|row| row.remove("menu"));
                        row
                    })
                    .collect()
            };
            let first = state(vec![without], |state| state.selected = Some("42".to_owned()));
            let second = state(vec![with_local], |state| state.selected = Some("42".to_owned()));
            assert_eq!(without_menu(&first), without_menu(&second));
            let names: Vec<String> =
                view(&first, &ZONE).inspector.unwrap().fields.into_iter().map(|(name, _)| name).collect();
            assert!(!names.contains(&"laddr".to_owned()));
        }

        #[test]
        fn a_selected_client_stays_selected_by_its_id_and_leaves_the_inspector_island_when_it_is_gone() {
            let selected = |clients: Vec<ServerClient>| {
                view(&state(clients, |state| state.selected = Some("2".to_owned())), &ZONE).inspector
            };
            assert_eq!(selected(many()).unwrap().title, "2");
            assert_eq!(selected(vec![client(5, "age=1")]), None);
        }

        #[test]
        fn a_user_whose_acl_denies_client_sees_client_list_needs_a_user_that_may_run_it_and_no_table() {
            let refused = parse_part(
                &[failed("NOPERM User app has no permissions to run the 'client|list' command")],
                &Json::Null,
            );
            let shown = view(&state(Vec::new(), |state| state.clients = Some(refused)), &ZONE);
            assert!(shown.error.unwrap().starts_with("CLIENT LIST needs a user that may run it: NOPERM"));
            assert!(shown.table.is_none());
        }
    }
}
