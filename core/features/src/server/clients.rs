//! Ported from `src/features/server/clients.ts`
//! Feature: server.clients
//!
//! The Clients section of the Server page: who is connected to the server, what each is doing, and **Disconnect…** on
//! each. The table is sorted by **ID** to start with; the filter looks, without case, in the address, the name, the
//! user, the command and the state; a row selected stays selected across refreshes by its `id`.

use super::kill_client::disconnect_control;
use super::read_clients::ServerClient;
use super::types::{PartRead, ServerControl};
use datardo_shared::connection::ConnectionView;
use datardo_shared::json::to_json;
use serde::{Deserialize, Serialize};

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
