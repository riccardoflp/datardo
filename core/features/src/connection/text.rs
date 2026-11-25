//! Ported from `src/features/connection/text.ts`
//! The text of the interface of the connection area, word for word as the cards write it (R10.1).

use datardo_shared::connection::ConnectionStateName;

/// The refusals of a Redis connection string (connection.redis-string).
pub mod redis_text {
    /// The scheme is neither `redis://` nor `rediss://`.
    pub const SCHEME: &str = "The connection string must start with redis:// or rediss://";
    /// It cannot be read.
    pub const INVALID: &str = "Invalid Redis connection string";
    /// It has no host.
    pub const NO_HOST: &str = "The connection string has no host";
    /// Its port is not a port.
    pub const PORT: &str = "The port must be a number from 1 to 65535";

    /// Its database is not a number.
    #[must_use]
    pub fn database(text: &str) -> String {
        format!("The database must be a number from 0: {text}")
    }
}

/// The refusals of the connection form (connection.read-form).
pub mod form_text {
    /// Not a MongoDB connection string.
    pub const MONGO_SCHEME: &str = "The connection string must start with mongodb:// or mongodb+srv://";
    /// No host.
    pub const NO_HOST: &str = "The connection string has no host";
    /// The Redis host is empty.
    pub const HOST_MISSING: &str = "The host is missing";
    /// The Redis port is not a port.
    pub const PORT: &str = "The port must be a number from 1 to 65535";
    /// A password without a user.
    pub const NO_USER: &str = "Write the user in the connection string: mongodb://user@host";
    /// The SSH host is empty.
    pub const SSH_HOST: &str = "The SSH host is missing";
    /// The SSH port is not a port.
    pub const SSH_PORT: &str = "The SSH port must be a number from 1 to 65535";
    /// The SSH user is empty.
    pub const SSH_USERNAME: &str = "The SSH username is missing";
    /// No private key chosen.
    pub const SSH_KEY: &str = "Choose the private key file";
    /// `mongodb+srv://` through a tunnel.
    pub const SRV_THROUGH_SSH: &str = "A mongodb+srv:// connection string can not go through an SSH tunnel: use the mongodb://host:port form of one of the servers.";
    /// redis-oplog on without a Redis connection.
    pub const NO_LINKED_CONNECTION: &str = "Choose the Redis connection";

    /// The CA file does not exist.
    #[must_use]
    pub fn ca_file_missing(path: &str) -> String {
        format!("The CA certificate file does not exist: {path}")
    }

    /// The client certificate does not exist.
    #[must_use]
    pub fn certificate_missing(path: &str) -> String {
        format!("The client certificate file does not exist: {path}")
    }

    /// The private key does not exist.
    #[must_use]
    pub fn private_key_missing(path: &str) -> String {
        format!("The private key file does not exist: {path}")
    }

    /// The queries folder does not exist.
    #[must_use]
    pub fn queries_folder_missing(path: &str) -> String {
        format!("The queries folder does not exist: {path}")
    }
}

/// What connecting says (connection.connect, connection.test).
pub mod connect_text {
    /// The connection string is not in the secret storage.
    pub const NO_CONNECTION_STRING: &str = "Connection string not found. Remove and re-add this connection.";
    /// A Redis Cluster.
    pub const REDIS_CLUSTER: &str = "Redis Cluster is not supported yet.";
    /// A Redis Sentinel.
    pub const REDIS_SENTINEL: &str = "Redis Sentinel is not supported yet.";

    /// A Redis older than 6.2.
    #[must_use]
    pub fn too_old(version: &str) -> String {
        format!("Redis {version} is too old: Datardo needs Redis 6.2 or later.")
    }

    /// The secrets were never written (no keychain).
    #[must_use]
    pub fn no_secrets(name: &str) -> String {
        format!("The secrets of {name} were not saved: open its form and enter them again.")
    }

    /// Connecting failed.
    #[must_use]
    pub fn could_not_connect(name: &str, reason: &str) -> String {
        format!("Could not connect to {name}: {reason}")
    }

    /// Not connected.
    #[must_use]
    pub fn not_connected(name: &str, reason: &str) -> String {
        format!("{name} is not connected: {reason}")
    }

    /// The connection was lost.
    #[must_use]
    pub fn lost(name: &str, reason: &str) -> String {
        format!("Lost the connection to {name}: {reason}")
    }
}

/// What a test of the form says (connection.test).
pub mod test_text {
    /// MongoDB answered.
    #[must_use]
    pub fn mongo_connected(host: &str, through: &str, version: &str) -> String {
        format!("Connected to {host}{through}: MongoDB {version}.")
    }

    /// Redis answered.
    #[must_use]
    pub fn redis_connected(host: &str, through: &str, version: &str) -> String {
        format!("Connected to {host}{through}: {version}.")
    }

    /// ` through <via>`, or nothing.
    #[must_use]
    pub fn through(via: Option<&str>) -> String {
        via.map_or_else(String::new, |via| format!(" through {via}"))
    }

    /// The linked Redis answered.
    #[must_use]
    pub fn redis_answers(host: &str) -> String {
        format!("Redis {host} answers.")
    }

    /// The linked Redis did not.
    #[must_use]
    pub fn redis_failed(reason: &str) -> String {
        format!("Could not connect to Redis: {reason}")
    }

    /// The test failed.
    #[must_use]
    pub fn failed(reason: &str) -> String {
        format!("Could not connect: {reason}")
    }
}

/// The questions, the steps and the confirmations of the operations of the area.
#[allow(missing_docs)]
pub mod plan_text {
    pub const ADD_TITLE: &str = "Add connection";
    pub const WHICH_ENGINE: &str = "Which engine?";
    pub const MONGO_CHOICE: &str = "MongoDB";
    pub const MONGO_DESCRIPTION: &str = "4.2 or later: standalone, replica set, sharded cluster, Atlas";
    pub const REDIS_CHOICE: &str = "Redis";
    pub const REDIS_DESCRIPTION: &str = "6.2 or later: standalone or one replica";
    pub const OPEN: &str = "Open";
    pub const EDIT_TITLE: &str = "Edit connection…";
    pub const WHICH_CONNECTION: &str = "Which connection?";
    pub const ALLOW_CHANGES_MONGO: &str =
        "Documents, indexes, collections and databases can then be modified from Datardo.";
    pub const ALLOW_CHANGES_REDIS: &str = "Keys and their values can then be modified from Datardo.";
    pub const ALLOW_CHANGES_BUTTON: &str = "Allow changes";
    pub const REMOVE_BUTTON: &str = "Remove";
    pub const DELETED_WITH_IT: &str = "Deleted with it:";
    pub const ITS_SECRETS: &str = "its connection string and passwords";
    pub const REMEMBERS: &str =
        "what Datardo remembers of it (recent queries, the layout of the columns, the history of the console)";
    pub const REMOVE_CANNOT_UNDO: &str = "This cannot be undone. The files of its queries folder, its backups, its exports and its scheduled tasks are kept.";
    pub const NOTHING_TO_UNDO: &str = "Nothing to undo.";
    pub const CANNOT_UNDO_SAVE: &str = "The previous settings and secrets are not kept.";
    pub const CANNOT_UNDO_SECRETS: &str = "A replaced or deleted secret is not kept anywhere.";
    pub const CANNOT_UNDO_REMOVE: &str = "The secrets and Datardo’s data of the connection are deleted.";
    pub const CANNOT_UNDO_READ_ONLY: &str = "Allow changes turns it off.";
    pub const CANNOT_UNDO_ALLOW_CHANGES: &str = "Make read-only turns it on again.";

    #[must_use]
    pub fn save_connection(name: &str) -> String {
        format!("save the connection {name}")
    }
    #[must_use]
    pub fn saved(name: &str) -> String {
        format!("Connection {name} saved")
    }
    #[must_use]
    pub fn connect(name: &str) -> String {
        format!("connect {name}")
    }
    #[must_use]
    pub fn connecting(host: &str) -> String {
        format!("Connecting to {host}…")
    }
    #[must_use]
    pub fn make_current(name: &str) -> String {
        format!("make {name} the current connection")
    }
    #[must_use]
    pub fn open_overview(name: &str) -> String {
        format!("open Overview of {name}")
    }
    #[must_use]
    pub fn disconnect(name: &str) -> String {
        format!("disconnect {name}")
    }
    #[must_use]
    pub fn save_secrets(name: &str) -> String {
        format!("save the secrets of {name}")
    }
    #[must_use]
    pub fn delete_secrets(name: &str) -> String {
        format!("delete the secrets of {name}")
    }
    #[must_use]
    pub fn make_read_only(name: &str) -> String {
        format!("make {name} read-only")
    }
    #[must_use]
    pub fn allow_changes(name: &str) -> String {
        format!("allow changes through {name}")
    }
    #[must_use]
    pub fn allow_changes_question(name: &str) -> String {
        format!("Allow changes through {name}?")
    }
    #[must_use]
    pub fn unlink(from: &str, to: &str) -> String {
        format!("unlink {from} from {to}")
    }
    #[must_use]
    pub fn remove_connection(name: &str) -> String {
        format!("remove the connection {name}")
    }
    #[must_use]
    pub fn remove_question(name: &str) -> String {
        format!("Remove connection \"{name}\"?")
    }
    #[must_use]
    pub fn saved_queries(count: usize) -> String {
        format!("{count} queries saved for me")
    }
    #[must_use]
    pub fn pins(count: usize) -> String {
        format!("{count} pins")
    }
    #[must_use]
    pub fn undo_operations(count: usize) -> String {
        format!("{count} operations of the undo history")
    }
    #[must_use]
    pub fn no_longer_publish(names: &str) -> String {
        format!("{names} will no longer publish their writes for redis-oplog.")
    }
    #[must_use]
    pub fn delete_undo(count: usize, name: &str) -> String {
        format!("delete the {count} operations of {name} from the undo history")
    }
    #[must_use]
    pub fn delete_saved_queries(count: usize, name: &str) -> String {
        format!("delete the {count} queries saved for me on {name}")
    }
    #[must_use]
    pub fn delete_pins(count: usize, name: &str) -> String {
        format!("delete the {count} pins of {name}")
    }
    #[must_use]
    pub fn delete_remembered(name: &str) -> String {
        format!("delete what Datardo remembers of {name}")
    }
}

/// A state of a connection as it is written (connection.state).
#[must_use]
pub fn state_text(state: ConnectionStateName) -> &'static str {
    match state {
        ConnectionStateName::NotConnected => "not connected",
        ConnectionStateName::Connecting => "connecting…",
        ConnectionStateName::Connected => "connected",
        ConnectionStateName::Reconnecting => "reconnecting…",
        ConnectionStateName::Failed => "failed",
    }
}

/// What the form says when the system has no keychain (connection.secrets).
pub const NO_KEYCHAIN_TEXT: &str = "Passwords are not saved on this computer: no keychain is available.";

/// The text of the connection form (connection.form).
#[allow(missing_docs)]
pub mod form_view_text {
    use datardo_shared::connection::SshAuthentication;
    use datardo_shared::engine_request::EngineName;

    pub const NEW_CONNECTION: &str = "New connection";
    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "Shown on Home and in the connection island (default: the host)";
    pub const CONNECTION_STRING: &str = "Connection string";
    pub const MONGO_PLACEHOLDER: &str = "mongodb://user@host:27017/?authSource=admin";
    pub const REDIS_PLACEHOLDER: &str = "redis://user@host:6379/0 (rediss:// for TLS)";
    pub const PASSWORD: &str = "Password";
    pub const SAVED_PLACEHOLDER: &str = "Saved — leave empty to keep it";
    pub const ENTER_AGAIN: &str = "The user or the host changed: enter the password again.";
    pub const REDIS_MODE: &str = "Address";
    pub const FIELDS: &str = "Fields";
    pub const HOST: &str = "Host";
    pub const PORT: &str = "Port";
    pub const USERNAME: &str = "Username";
    pub const USERNAME_PLACEHOLDER: &str = "Empty for the default user";
    pub const DATABASE: &str = "Database opened first";
    pub const FOLDER: &str = "Folder";
    pub const COLOR: &str = "Color";
    pub const NO_COLOR: &str = "None";
    pub const READ_ONLY: &str = "Read-only";
    pub const READ_ONLY_HINT: &str = "Datardo refuses every write through this connection.";
    pub const QUERIES_FOLDER: &str = "Queries folder";
    pub const BROWSE: &str = "Browse…";
    pub const TLS: &str = "TLS / SSL";
    pub const TLS_HINT_MONGO: &str = "Encrypts the connection. Without certificates the system’s trusted authorities are used (as with tls=true in the connection string).";
    pub const TLS_HINT_REDIS: &str =
        "Encrypts the connection. Without certificates the system’s trusted authorities are used (as with rediss://).";
    pub const CA_FILE: &str = "CA certificate";
    pub const CA_FILE_PLACEHOLDER: &str = "ca.pem — to trust a private certificate authority";
    pub const CERTIFICATE_KEY_FILE: &str = "Client certificate";
    pub const CERTIFICATE_KEY_FILE_PLACEHOLDER: &str =
        "client.pem — certificate and private key, when the server requires one";
    pub const KEY_PASSWORD: &str = "Key password";
    pub const KEY_PASSWORD_PLACEHOLDER: &str = "If the client key is encrypted";
    pub const ALLOW_INVALID_CERTIFICATES: &str = "Allow invalid certificates (insecure)";
    pub const ALLOW_INVALID_HOSTNAMES: &str = "Allow invalid host names (insecure)";
    pub const SSH: &str = "SSH tunnel";
    pub const SSH_HINT_MONGO: &str = "Connects through an SSH server (a bastion) that can reach the database. The tunnel goes to the first host of the connection string, as a direct connection to that server.";
    pub const SSH_HINT_REDIS: &str = "Connects through an SSH server (a bastion) that can reach the database. The tunnel goes to the host and port above.";
    pub const SSH_HOST: &str = "SSH server";
    pub const SSH_HOST_PLACEHOLDER: &str = "bastion.example.com";
    pub const SSH_PORT: &str = "Port";
    pub const SSH_USERNAME: &str = "Username";
    pub const AUTHENTICATION: &str = "Authentication";
    pub const PRIVATE_KEY: &str = "Private key";
    pub const PRIVATE_KEY_PLACEHOLDER: &str = "~/.ssh/id_ed25519";
    pub const PASSPHRASE: &str = "Passphrase";
    pub const PASSPHRASE_PLACEHOLDER: &str = "If the key is encrypted";
    pub const AGENT_HINT: &str =
        "Uses the keys loaded in the running agent (SSH_AUTH_SOCK, or the Windows OpenSSH agent).";
    pub const OPLOG: &str = "redis-oplog";
    pub const OPLOG_HINT: &str = "Publishes the writes made in Datardo to Redis as the Meteor package cultofcoders:redis-oplog does, so that the publications of the apps using it see them. Only Datardo’s own writes: edits, inserts, deletes, the playground and undo.";
    pub const REDIS_CONNECTION: &str = "Redis connection";
    pub const NO_REDIS_CONNECTION: &str = "None chosen";
    pub const ADD_REDIS_CONNECTION: &str = "Add Redis connection…";
    pub const TEST: &str = "Test connection";
    pub const TESTING: &str = "Testing…";
    pub const CANCEL: &str = "Cancel";
    pub const SAVE: &str = "Save";
    pub const SAVING: &str = "Saving…";
    pub const SAVE_AND_CONNECT: &str = "Save and connect";
    pub const CHOOSE_CA_FILE: &str = "Choose the CA certificate";
    pub const CHOOSE_CERTIFICATE: &str = "Choose the client certificate and key (PEM)";
    pub const CHOOSE_PRIVATE_KEY: &str = "Choose the SSH private key";
    pub const CHOOSE_QUERIES_FOLDER: &str = "Choose the queries folder";
    pub const CHOOSE: &str = "Choose";
    pub const CERTIFICATES: &str = "Certificates";
    pub const ALL_FILES: &str = "All files";

    #[must_use]
    pub fn heading(name: &str) -> String {
        format!("Connection {name}")
    }

    /// The name of an engine.
    #[must_use]
    pub fn engines(engine: EngineName) -> &'static str {
        match engine {
            EngineName::Mongodb => "MongoDB",
            EngineName::Redis => "Redis",
        }
    }

    /// The name of an authentication of the tunnel.
    #[must_use]
    pub fn authentications(authentication: SshAuthentication) -> &'static str {
        match authentication {
            SshAuthentication::Password => "Password",
            SshAuthentication::PrivateKey => "Private key",
            SshAuthentication::Agent => "SSH agent",
        }
    }
}

/// The text of the Overview page (connection.overview).
#[allow(missing_docs)]
pub mod overview_text {
    pub const TITLE: &str = "Overview";
    pub const REFRESH: &str = "Refresh";
    pub const EDIT: &str = "Edit connection…";
    pub const CONNECT: &str = "Connect";
    pub const DISCONNECT: &str = "Disconnect";
    pub const READ_ONLY: &str = "Read-only";
    pub const CONNECTION: &str = "Connection";
    pub const ADDRESS: &str = "Address";
    pub const FOLDER: &str = "Folder";
    pub const NO_FOLDER: &str = "None";
    pub const TLS_SET: &str = "TLS certificates or options set";
    pub const READ_ONLY_LINE: &str = "Read-only: Datardo refuses writes through this connection";
    pub const NO_UNDO: &str = "Changes aren’t kept in the undo history";
    pub const SERVER: &str = "Server";
    pub const LOADING: &str = "Loading…";
    pub const RETRY: &str = "Retry";
    pub const VERSION: &str = "Version";
    pub const TOPOLOGY: &str = "Topology";
    pub const STANDALONE: &str = "Standalone";
    pub const SHARDED: &str = "Sharded cluster";
    pub const HOSTS: &str = "Hosts";
    pub const HOST: &str = "Host";
    pub const ROLE: &str = "Role";
    pub const MODE: &str = "Mode";
    pub const MASTER: &str = "master";
    pub const UPTIME: &str = "Uptime";
    pub const MEMORY: &str = "Memory";
    pub const USED: &str = "Used";
    pub const PEAK: &str = "Peak";
    pub const LIMIT: &str = "Limit";
    pub const NO_LIMIT: &str = "no limit";
    pub const POLICY: &str = "Eviction policy";
    pub const CLIENTS: &str = "Clients";
    pub const CONNECTED: &str = "Connected";
    pub const BLOCKED: &str = "Blocked";

    #[must_use]
    pub fn through_ssh(at: &str) -> String {
        format!("Through the SSH tunnel {at}")
    }
    #[must_use]
    pub fn publishes(name: &str) -> String {
        format!("Publishes its writes to Redis for redis-oplog through {name}")
    }
    #[must_use]
    pub fn receives(names: &str) -> String {
        format!("Receives the writes of {names} for redis-oplog")
    }
    #[must_use]
    pub fn replica_set(name: &str) -> String {
        format!("Replica set {name}")
    }
    #[must_use]
    pub fn replica_of(at: &str) -> String {
        format!("replica of {at}")
    }
}

/// The entries of the menu of a connection (connection.menu).
#[allow(missing_docs)]
pub mod menu_text {
    pub const BUTTON: &str = "Connection menu";
    pub const CONNECT: &str = "Connect";
    pub const DISCONNECT: &str = "Disconnect";
    pub const RECONNECT: &str = "Reconnect";
    pub const OVERVIEW: &str = "Open overview";
    pub const EDIT: &str = "Edit connection…";
    pub const READ_ONLY: &str = "Make read-only";
    pub const ALLOW_CHANGES: &str = "Allow changes";
    pub const REMOVE: &str = "Remove connection";
    pub const DUPLICATE: &str = "Duplicate";
    pub const COPY_STRING: &str = "Copy connection string";
    pub const MOVE_TO_FOLDER: &str = "Move to folder…";
    pub const SET_COLOR: &str = "Set color…";
    pub const LINK_REDIS: &str = "Link a Redis connection…";

    #[must_use]
    pub fn label(name: &str) -> String {
        format!("Menu of {name}")
    }
    #[must_use]
    pub fn unlink(name: &str) -> String {
        format!("Unlink {name}")
    }
}

/// The entries of the menu of a folder (connection.folder-menu).
#[allow(missing_docs)]
pub mod folder_menu_text {
    pub const ADD: &str = "Add connection";
    pub const RENAME: &str = "Rename folder…";
    pub const REMOVE: &str = "Remove folder (keep connections)";
    pub const IMPORT_CONNECTIONS: &str = "Import connections…";
    pub const EXPORT_CONNECTIONS: &str = "Export connections…";

    #[must_use]
    pub fn label(folder: &str) -> String {
        format!("Menu of the folder {folder}")
    }
}

/// `1 SSH tunnel was`, `2 SSH tunnels were`.
fn was_were(count: usize, one: &str, many: &str) -> String {
    if count == 1 { format!("{count} {one} was") } else { format!("{count} {many} were") }
}

/// `1 connection`, `2 connections`.
fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The refusals and the notes of the files of connections (connection.read-file and the cards it uses).
#[allow(missing_docs)]
pub mod file_text {
    use super::was_were;

    pub const NEITHER: &str =
        "This JSON file is neither a Compass export (\"Compass Connections\") nor a Datardo or Mongoster export";
    pub const NO_LIST: &str = "The file has no list of connections";
    pub const TOO_LARGE: &str = "The file is too large: a file of connections has at most 10 MB";
    pub const TOO_DEEP: &str = "The file is nested too deeply to be a file of connections";
    pub const NO_PASSWORD: &str = "no password";
    pub const NO_SSH_PASSWORD: &str = "no SSH password";
    pub const ENCRYPTED: &str = "passwords not imported (encrypted)";
    pub const LINK_NOT_IN_FILE: &str = "redis-oplog link not imported: its Redis connection is not in the file";
    pub const SRV_TUNNEL: &str = "SSH tunnel not imported: a mongodb+srv:// connection string can't go through one";
    pub const FIRST_HOST_ONLY: &str = "the SSH tunnel goes to the first host only";
    pub const IN_USE_ENCRYPTION: &str = "In-Use Encryption settings not imported";
    pub const APPLICATION_PROXY: &str = "application proxy setting not imported";
    pub const TOO_SHORT: &str = "The encrypted data is too short";
    pub const WRONG_PASSPHRASE: &str = "Wrong passphrase, or the file is damaged";
    pub const NEED_PASSPHRASE: &str = "A passphrase is needed to encrypt the passwords";
    pub const LIST_CANNOT_ENCRYPT: &str = "A list of connection strings can't be encrypted";
    pub const LIST_HEADER: &str = "# Connections exported from Datardo: name = connection string";
    pub const WITHOUT_PASSWORDS: &str = " (without passwords)";
    pub const COMPASS_LEFT_OUT: &str = "folders, read-only and redis-oplog were left out (Compass doesn't have them)";
    pub const COLORS_LEFT_OUT: &str = "colors of databases and collections were left out (Compass doesn't have them)";
    pub const AGENT: &str = "Compass can't use the SSH agent: those tunnels have no password or key";
    pub const LIST_LEFT_OUT: &str = "folders, colors, read-only and redis-oplog were left out";

    #[must_use]
    pub fn not_json(reason: &str) -> String {
        format!("Not a valid JSON file: {reason}")
    }
    #[must_use]
    pub fn version(version: &str) -> String {
        format!("Unsupported version of the file: {version} (expected 1)")
    }
    #[must_use]
    pub fn unknown_version(version: u32) -> String {
        format!("Unknown encrypted data version: 0x{version:x}")
    }
    #[must_use]
    pub fn unreadable_secrets(reason: &str) -> String {
        format!("The encrypted passwords can't be read: {reason}")
    }
    #[must_use]
    pub fn redis_left_out(count: usize) -> String {
        format!("{} left out (Compass doesn't have them)", was_were(count, "Redis connection", "Redis connections"))
    }
    #[must_use]
    pub fn ssh_left_out(count: usize) -> String {
        format!("{} left out (a connection string can't hold one)", was_were(count, "SSH tunnel", "SSH tunnels"))
    }
    #[must_use]
    pub fn redis_files_left_out(count: usize) -> String {
        let connections = if count == 1 { "connection" } else { "connections" };
        format!(
            "the TLS certificate files of {count} Redis {connections} were left out (a redis:// connection string can't hold them)"
        )
    }
    #[must_use]
    pub fn linked_added(count: usize) -> String {
        format!("{} added", was_were(count, "linked Redis connection", "linked Redis connections"))
    }
}

/// The questions, steps and notifications of organizing connections (folders, colors, copies, redis-oplog).
#[allow(missing_docs)]
pub mod organize_text {
    pub const COPIED: &str = "Connection string copied (it may contain the password)";
    pub const EDIT: &str = "Edit connection…";
    pub const CANNOT_UNDO_DUPLICATE: &str = "Remove connection removes the copy.";
    pub const COLOR_PLACEHOLDER: &str = "Shown on its island, its group of tabs and its card, e.g. red for production";
    pub const CURRENT: &str = "current";
    pub const PICK: &str = "Choose";
    pub const CANNOT_UNDO_COLOR: &str = "Choose the previous color again.";
    pub const MOVE: &str = "Move";
    pub const NEW_FOLDER: &str = "New folder…";
    pub const NEW_FOLDER_TITLE: &str = "New folder";
    pub const FOLDER_NAME: &str = "Folder name";
    pub const ENTER_A_NAME: &str = "Enter a name";
    pub const NO_FOLDER: &str = "No folder";
    pub const CANNOT_UNDO_MOVE: &str = "Move it back.";
    pub const RENAME: &str = "Rename";
    pub const FOLDER_EXISTS: &str = "This folder already exists";
    pub const CANNOT_UNDO_RENAME: &str = "Rename it back.";
    pub const CANNOT_UNDO_REMOVE_FOLDER: &str = "Move the connections back with Move to folder….";
    pub const LINK_BUTTON: &str = "Link";
    pub const CANNOT_UNDO_LINK: &str = "Unlink removes the link.";
    pub const CANNOT_UNDO_UNLINK: &str = "Link a Redis connection… links it again.";

    #[must_use]
    pub fn copied_log(name: &str) -> String {
        format!("copied the connection string of {name}")
    }
    #[must_use]
    pub fn duplicate_title(name: &str) -> String {
        format!("Duplicate {name}")
    }
    #[must_use]
    pub fn added(name: &str) -> String {
        format!("Connection {name} added")
    }
    #[must_use]
    pub fn color_title(name: &str) -> String {
        format!("Color of {name}")
    }
    #[must_use]
    pub fn set_color(name: &str, color: &str) -> String {
        format!("set the color of {name} to {color}")
    }
    #[must_use]
    pub fn remove_color(name: &str) -> String {
        format!("remove the color of {name}")
    }
    #[must_use]
    pub fn move_title(name: &str) -> String {
        format!("Move {name} to folder")
    }
    #[must_use]
    pub fn move_to(name: &str, folder: &str) -> String {
        format!("move {name} to the folder {folder}")
    }
    #[must_use]
    pub fn move_out(name: &str) -> String {
        format!("move {name} out of its folder")
    }
    #[must_use]
    pub fn rename_title(folder: &str) -> String {
        format!("Rename folder {folder}")
    }
    #[must_use]
    pub fn rename_folder(folder: &str, name: &str) -> String {
        format!("rename the folder {folder} to {name}")
    }
    #[must_use]
    pub fn remove_folder_title(folder: &str) -> String {
        format!("Remove folder {folder}")
    }
    #[must_use]
    pub fn remove_folder(folder: &str) -> String {
        format!("remove the folder {folder}")
    }
    #[must_use]
    pub fn link_title(name: &str) -> String {
        format!("Publish the writes of {name} through")
    }
    #[must_use]
    pub fn link(name: &str, to: &str) -> String {
        format!("link {name} to {to}")
    }
    #[must_use]
    pub fn unlink_title(name: &str) -> String {
        format!("Unlink {name}")
    }
    #[must_use]
    pub fn unlinked(name: &str) -> String {
        format!("Writes through {name} are no longer published for redis-oplog.")
    }
}

/// What an item of **Import connections** says is allowed although invalid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InvalidWhat {
    /// Invalid certificates.
    Certificates,
    /// Invalid host names.
    HostNames,
}

/// The questions and the notifications of importing and exporting connections (connection.import,
/// connection.export).
#[allow(missing_docs)]
pub mod transfer_text {
    use super::{InvalidWhat, plural};
    use crate::connection::types::FileFormat;
    use crate::connection::write_file::{ExportFormat, ExportSecrets};

    pub const IMPORT_TITLE: &str = "Import connections";
    pub const WHERE: &str = "Where are the connections?";
    pub const FROM_FILE: &str = "From a file…";
    pub const FROM_CLIPBOARD: &str = "From the clipboard";
    pub const IMPORT_BUTTON: &str = "Import";
    pub const THE_CLIPBOARD: &str = "the clipboard";
    pub const PASSPHRASE_TITLE: &str = "Import connections: Passphrase";
    pub const PASSPHRASE: &str = "The passwords in this file are encrypted: enter the passphrase used to export it. Leave it empty to import without the passwords.";
    pub const WRONG_PASSPHRASE: &str =
        "Wrong passphrase: try again, or leave it empty to import without the passwords.";
    pub const EXISTS: &str = "✓ already exists";
    pub const SAME: &str = "✓ already exists (same connection string)";
    pub const TLS: &str = "TLS";
    pub const NO_UNDO_HISTORY: &str = "no undo history";
    pub const TAKEN_DETAIL: &str = "Skip: leave them out. Replace: the existing connections take the connection string and the settings of the imported ones. Keep both: the imported ones are added with a number after the name. Replace cannot be undone.";
    pub const SKIP: &str = "Skip";
    pub const REPLACE: &str = "Replace";
    pub const KEEP_BOTH: &str = "Keep both";
    pub const FOLDER_TITLE: &str = "Import connections: Folder";
    pub const FOLDER_PLACEHOLDER: &str = "Where to put the imported connections";
    pub const FOLDERS_FROM_FILE: &str = "Folders from the file";
    pub const NOTHING_IMPORTED: &str = "Nothing imported.";
    pub const CANNOT_UNDO_IMPORT: &str = "Replace overwrites the connection string, the secrets and the settings.";
    pub const EXPORT_TITLE: &str = "Export connections";
    pub const CHOOSE_EXPORT: &str = "Choose the connections to export";
    pub const FORMAT_TITLE: &str = "Export connections: Format";
    pub const PASSWORDS_TITLE: &str = "Export connections: Passwords";
    pub const INCLUDE_PASSWORDS: &str = "Include the passwords?";
    pub const PASSPHRASE_1: &str = "Export connections: Passphrase (1/2)";
    pub const PASSPHRASE_2: &str = "Export connections: Passphrase (2/2)";
    pub const AT_LEAST_8: &str = "At least 8 characters";
    pub const SAME_AGAIN: &str = "The same passphrase again";
    pub const NO_MATCH: &str = "The passphrases don't match";
    pub const EXPORT_BUTTON: &str = "Export";
    pub const NEXT: &str = "Next";
    pub const CLEAR_TITLE: &str = "Export the passwords in clear text?";
    pub const CLEAR_DETAIL: &str = "The file will contain the passwords of the connection strings and SSH as they are: whoever reads it can connect. Keep it safe, or export with a passphrase instead.";
    pub const CLEAR_BUTTON: &str = "Export with passwords";
    pub const NO_CONNECTIONS: &str = "There are no connections to export.";
    pub const CANNOT_UNDO_EXPORT: &str = "Nothing to undo in Datardo; the file is written where you chose.";

    #[must_use]
    pub fn choose_title(source: &str) -> String {
        format!("Import connections from {source}")
    }

    /// The name of a format of a file read.
    #[must_use]
    pub fn formats(format: FileFormat) -> &'static str {
        match format {
            FileFormat::Compass => "Compass export",
            FileFormat::Datardo => "Datardo export",
            FileFormat::Mongoster => "Mongoster export",
            FileFormat::List => "list",
        }
    }

    #[must_use]
    pub fn not_connections(count: usize, list: bool) -> String {
        let counted =
            if list { plural(count, "line was", "lines were") } else { plural(count, "entry was", "entries were") };
        format!(" ({counted} not a connection)")
    }
    #[must_use]
    pub fn found(format: &str, count: usize, skipped: &str) -> String {
        format!("{format}: {}{skipped}. Choose those to import", plural(count, "connection", "connections"))
    }
    #[must_use]
    pub fn invalid_allowed(what: InvalidWhat) -> String {
        let what = match what {
            InvalidWhat::Certificates => "certificates",
            InvalidWhat::HostNames => "host names",
        };
        format!("invalid {what} allowed")
    }
    #[must_use]
    pub fn proxy(host: &str) -> String {
        format!("proxy {host}")
    }
    #[must_use]
    pub fn ssh(user: &str, host: &str) -> String {
        format!("SSH {user}@{host}")
    }
    #[must_use]
    pub fn redis_oplog(host: Option<&str>) -> String {
        format!("redis-oplog → {}", host.unwrap_or("a host that could not be read"))
    }
    #[must_use]
    pub fn queries_folder(path: &str) -> String {
        format!("queries folder {path}")
    }
    #[must_use]
    pub fn one_taken(name: &str) -> String {
        format!("A connection named {name} already exists.")
    }
    #[must_use]
    pub fn many_taken(count: usize) -> String {
        format!("{count} connections with the same name already exist.")
    }
    #[must_use]
    pub fn replace_step(name: &str) -> String {
        format!("replace the connection {name}")
    }
    #[must_use]
    pub fn imported(added: usize, replaced: usize, skipped: usize) -> String {
        format!(
            "{} imported, {} replaced, {skipped} skipped.",
            plural(added, "connection", "connections"),
            plural(replaced, "connection", "connections")
        )
    }
    #[must_use]
    pub fn without_password(names: &str) -> String {
        format!(" Without a password: {names}; set it with Edit connection….")
    }
    #[must_use]
    pub fn nothing_found(source: &str, skipped: &str) -> String {
        format!("No connections found in {source}{skipped}.")
    }
    #[must_use]
    pub fn could_not_import(reason: &str) -> String {
        format!("Could not import the connections: {reason}")
    }

    /// The name of a format to export to.
    #[must_use]
    pub fn format_names(format: ExportFormat) -> &'static str {
        match format {
            ExportFormat::Datardo => "Datardo (JSON)",
            ExportFormat::Compass => "MongoDB Compass (JSON)",
            ExportFormat::List => "Connection strings (text)",
        }
    }

    /// The name of a way of exporting the passwords.
    #[must_use]
    pub fn modes(mode: ExportSecrets) -> &'static str {
        match mode {
            ExportSecrets::Remove => "Without passwords",
            ExportSecrets::Encrypt => "With passwords, encrypted with a passphrase",
            ExportSecrets::Include => "With passwords in clear text",
        }
    }

    #[must_use]
    pub fn write(path: &str) -> String {
        format!("write {path}")
    }
    #[must_use]
    pub fn exported(count: usize, file: &str) -> String {
        format!("{} exported to {file}.", plural(count, "connection", "connections"))
    }
    #[must_use]
    pub fn note(notes: &str) -> String {
        format!(" Note: {notes}.")
    }
    #[must_use]
    pub fn could_not_export(reason: &str) -> String {
        format!("Could not export the connections: {reason}")
    }
}
