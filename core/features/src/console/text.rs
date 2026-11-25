//! Ported from `src/features/console/text.ts`
//! The text of the interface of the console area, word for word as its cards write it (R10.1). Each group of the
//! TypeScript `text` object is a module here: `text.parseLine.unclosed` is `text::parse_line::unclosed`.

use datardo_shared::text_units::group_thousands;

fn keys_text(count: f64) -> String {
    format!("{} {}", group_thousands(count), if count == 1.0 { "key" } else { "keys" })
}

/// `text.parseLine`.
pub mod parse_line {
    /// The quote opened at a column is never closed.
    #[must_use]
    pub fn unclosed(column: usize) -> String {
        format!("The quote opened at column {column} is never closed.")
    }

    /// A closing quote not followed by a space.
    #[must_use]
    pub fn closing_quote(column: usize) -> String {
        format!("The closing quote at column {column} must be followed by a space.")
    }
}

/// `text.classify`.
pub mod classify {
    /// A command that would make the console's connection a subscriber.
    #[must_use]
    pub fn subscribe(name: &str) -> String {
        format!(
            "{name} would turn the console's connection into a subscriber, which runs no other command. Follow channels in the Pub/Sub page."
        )
    }

    /// The button that opens the Pub/Sub page.
    pub const OPEN_PUB_SUB: &str = "Open Pub/Sub";

    /// `MONITOR`.
    pub const MONITOR: &str = "MONITOR sends every command the server runs, without end, and slows the server down. The console does not run it.";

    /// A command that starts a replication stream.
    #[must_use]
    pub fn replication_stream(name: &str) -> String {
        format!("{name} starts a replication stream, which the console cannot read.")
    }

    /// A command that changes how the console's connection reads replies.
    #[must_use]
    pub fn connection_state(title: &str) -> String {
        format!(
            "{title} changes how the console's connection reads replies, so the console does not send it. Close the tab and open the console again to start afresh."
        )
    }

    /// A command refused on a read-only connection.
    #[must_use]
    pub fn read_only(connection: &str, doing: &str) -> String {
        format!("The connection {connection} is read-only. {doing}, so the console did not send it.")
    }

    /// What to use to read instead.
    #[must_use]
    pub fn use_to_read(command: &str) -> String {
        format!(" Use {command} to read.")
    }

    /// A command that writes.
    #[must_use]
    pub fn writes(title: &str) -> String {
        format!("{title} writes")
    }

    /// A command that may write.
    #[must_use]
    pub fn may_write(title: &str) -> String {
        format!("{title} may write")
    }

    /// A command that sends a message to other clients.
    #[must_use]
    pub fn sends_message(title: &str) -> String {
        format!("{title} sends a message to other clients")
    }

    /// A command that changes the server.
    #[must_use]
    pub fn changes_server(title: &str) -> String {
        format!("{title} changes the server")
    }

    /// A command Datardo cannot tell about, on a read-only connection.
    #[must_use]
    pub fn unknown_command(connection: &str, title: &str) -> String {
        format!(
            "The connection {connection} is read-only, and Datardo cannot tell whether {title} writes. The console did not send it."
        )
    }

    /// A blocking command with the timeout 0.
    #[must_use]
    pub fn blocks_forever(name: &str, example: &str) -> String {
        format!(
            "{name} with the timeout 0 waits until another client pushes, however long, and holds the console's connection. Give it a timeout, for example {example}."
        )
    }
}

/// `text.confirm`.
pub mod confirm {
    use super::keys_text;
    use datardo_shared::text_units::group_thousands;

    /// The title of the confirmation.
    #[must_use]
    pub fn title(command: &str, connection: &str) -> String {
        format!("Run {command} on {connection}?")
    }

    /// Its button.
    #[must_use]
    pub fn button(command: &str) -> String {
        format!("Run {command}")
    }

    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str =
        "This cannot be undone: commands run in the console are not recorded in the undo history.";
    /// `FLUSHALL`.
    pub const FLUSH_ALL: &str = "FLUSHALL deletes every key of every database of this server, for every client.";

    /// `FLUSHDB`.
    #[must_use]
    pub fn flush_db(database: u32) -> String {
        format!("FLUSHDB deletes every key of db{database}, for every client.")
    }

    /// `SHUTDOWN`.
    pub const SHUTDOWN: &str = "The server stops and every client is disconnected. Datardo cannot start it again.";
    /// `SHUTDOWN NOSAVE`.
    pub const NO_SAVE: &str = "What changed since the last save is lost.";

    /// `REPLICAOF host port`.
    #[must_use]
    pub fn replica_of(address: &str) -> String {
        format!("The server deletes its own keys and copies those of {address}.")
    }

    /// `FUNCTION FLUSH`.
    pub const FUNCTION_FLUSH: &str = "FUNCTION FLUSH deletes every library of functions of this server.";
    /// `DEBUG` that stops the server.
    pub const DEBUG_STOPS: &str = "This command stops or restarts the server.";
    /// `DEBUG`.
    pub const DEBUG: &str = "DEBUG commands are made for developing Redis: some block the server or change its data.";

    /// `SWAPDB`.
    #[must_use]
    pub fn swap_db(first: &str, second: &str) -> String {
        format!("Every client connected to db{first} sees the keys of db{second} at once, and the other way round.")
    }

    /// `REPLICAOF NO ONE`.
    pub const REPLICA_OF_NO_ONE: &str = "The server stops copying its master and accepts writes.";
    /// `FAILOVER`.
    pub const FAILOVER: &str = "A replica takes the place of this master; its clients must follow.";
    /// `CONFIG SET`.
    pub const CONFIG_SET: &str = "The change applies at once, for every client. It is lost when the server restarts, unless CONFIG REWRITE saves it.";
    /// `CONFIG REWRITE`.
    pub const CONFIG_REWRITE: &str = "The server writes its current configuration over its configuration file.";
    /// `CONFIG RESETSTAT`.
    pub const CONFIG_RESET_STAT: &str =
        "The counters of INFO, the latency data and the statistics of the commands start again from zero.";
    /// `SCRIPT FLUSH`.
    pub const SCRIPT_FLUSH: &str =
        "Every cached script is removed: clients that call EVALSHA get NOSCRIPT until they load their scripts again.";
    /// `FUNCTION DELETE`, `FUNCTION LOAD REPLACE`, `FUNCTION RESTORE`.
    pub const FUNCTION_DELETE: &str = "Libraries of functions are deleted or replaced, for every client.";
    /// `ACL`.
    pub const ACL: &str =
        "This changes who may connect and what they may run. The user of this connection can lock itself out.";
    /// `MODULE`.
    pub const MODULE: &str = "This loads code into the server, or removes it.";
    /// `CLIENT KILL`.
    pub const CLIENT_KILL: &str = "The connections of other clients are closed.";
    /// `CLIENT PAUSE`.
    pub const CLIENT_PAUSE: &str = "The server stops serving its clients for the time given.";
    /// `MIGRATE`.
    pub const MIGRATE: &str = "The keys are deleted from this server once the other one has them.";
    /// `SAVE`.
    pub const SAVE: &str = "The server serves no client until the whole dataset is written to disk.";

    /// `KEYS`.
    #[must_use]
    pub fn keys(database: u32) -> String {
        format!(
            "KEYS reads every key of db{database} in one command, and the server serves no other client meanwhile. The keys tab lists the same keys a page at a time."
        )
    }

    /// The keys of the console's database: `1,204 keys`.
    #[must_use]
    pub fn database_keys(count: f64) -> String {
        keys_text(count)
    }

    /// The keys of the server: `1,204 keys in 3 databases`.
    #[must_use]
    pub fn server_keys(keys: f64, databases: f64) -> String {
        format!(
            "{} in {} {}",
            keys_text(keys),
            group_thousands(databases),
            if databases == 1.0 { "database" } else { "databases" }
        )
    }
}

/// `text.run`.
pub mod run {
    /// A command is still running.
    #[must_use]
    pub fn busy(name: &str) -> String {
        format!("Wait for {name} to answer, or stop it.")
    }

    /// More than 500 lines.
    pub const TOO_MANY_LINES: &str =
        "The console runs up to 500 lines at a time. To load many keys, use Import in the keys tab.";

    /// The connection is not connected.
    #[must_use]
    pub fn not_connected(connection: &str) -> String {
        format!("{connection} is not connected.")
    }

    /// The connection closed before the reply.
    pub const CLOSED_BEFORE_REPLY: &str =
        "The connection closed before the reply arrived. The server may have run the command.";
}

/// `text.session`.
pub mod session {
    /// The prompt: `db0>`.
    #[must_use]
    pub fn prompt(database: u32) -> String {
        format!("db{database}>")
    }

    /// The prompt in a transaction: `db0 (MULTI, 2 queued)>`.
    #[must_use]
    pub fn queued(database: u32, count: usize) -> String {
        format!("db{database} (MULTI, {count} queued)>")
    }

    /// The prompt in a rejected transaction.
    #[must_use]
    pub fn rejected(database: u32) -> String {
        format!("db{database} (MULTI, rejected)>")
    }

    /// `EXEC` answered nil.
    pub const WATCHED_KEY_CHANGED: &str = "The transaction did not run: a watched key changed.";

    /// The connection was opened again.
    #[must_use]
    pub fn connected_again(database: u32) -> String {
        format!("Connected again on db{database}.")
    }

    /// A transaction discarded with the connection.
    pub const TRANSACTION_DISCARDED: &str = "The transaction was discarded: the console's connection closed.";
    /// The connection closed.
    pub const CLOSED: &str = "The console's connection closed.";
}

/// `text.connect`.
pub mod connect {
    /// The title of the plan.
    #[must_use]
    pub fn title(connection: &str) -> String {
        format!("Open the console of {connection}")
    }

    /// The step that opens the connection.
    #[must_use]
    pub fn open(hosts: &str) -> String {
        format!("open a connection to {hosts} for the console")
    }

    /// Why nothing is undone.
    pub const NOTHING_WRITTEN: &str = "Nothing is written. Closing the tab closes the connection.";
}

/// `text.show`.
pub mod show {
    /// The title of the tab.
    pub const TITLE: &str = "Console";
    /// The database menu.
    pub const DATABASE: &str = "Database";
    /// **Clear output**.
    pub const CLEAR_OUTPUT: &str = "Clear output";
    /// The notice of the toolbar.
    pub const NOTICE: &str = "Commands run here are not recorded in the undo history.";
    /// The notice of a read-only connection.
    pub const READ_ONLY_NOTICE: &str = "This connection is read-only: commands that write are refused.";
    /// With nothing run.
    pub const EMPTY: &str = "Type a Redis command and press Enter. Up and Down go through the commands you ran before.";
    /// While connecting.
    pub const CONNECTING: &str = "Connecting…";
    /// **Read-only**.
    pub const READ_ONLY: &str = "Read-only";

    /// The status line: `db0 · RESP3 · 12 ms`.
    #[must_use]
    pub fn status(database: u32, protocol: u8, took: Option<&str>) -> String {
        let mut parts = vec![format!("db{database}"), format!("RESP{protocol}")];
        parts.extend(took.map(str::to_owned));
        parts.join(" · ")
    }
}

/// `text.input`.
pub mod input {
    /// The input's label.
    pub const LABEL: &str = "Command";
    /// Its placeholder.
    pub const PLACEHOLDER: &str = "Type a command, for example GET orders:42";
    /// **Run**.
    pub const RUN: &str = "Run";
    /// **Stop**.
    pub const STOP: &str = "Stop";
}

/// `text.output`.
pub mod output {
    use datardo_shared::text_units::group_thousands;

    /// The output's label.
    pub const LABEL: &str = "Output";
    /// **Copy reply**.
    pub const COPY_REPLY: &str = "Copy reply";
    /// **Copy value**.
    pub const COPY_VALUE: &str = "Copy value";
    /// **Copy command**.
    pub const COPY_COMMAND: &str = "Copy command";
    /// **Run again**.
    pub const RUN_AGAIN: &str = "Run again";

    /// **Show 1,000 more**.
    #[must_use]
    pub fn show_more(count: f64) -> String {
        format!("Show {} more", group_thousands(count))
    }

    /// *1,000 of 12,500*.
    #[must_use]
    pub fn shown_of(shown: f64, total: f64) -> String {
        format!("{} of {}", group_thousands(shown), group_thousands(total))
    }

    /// **Show all**.
    pub const SHOW_ALL: &str = "Show all";

    /// *Cut at 16 MB of 512.0 MB.*
    #[must_use]
    pub fn cut_at(kept: &str, total: &str) -> String {
        format!("Cut at {kept} of {total}.")
    }

    /// **Newest**.
    pub const NEWEST: &str = "Newest";
}

/// `text.copy`.
pub mod copy {
    /// The step that copies a reply.
    #[must_use]
    pub fn reply(command: &str) -> String {
        format!("copy the reply of {command} to the clipboard")
    }

    /// The step that copies a value.
    #[must_use]
    pub fn value(command: &str) -> String {
        format!("copy a value of the reply of {command} to the clipboard")
    }

    /// The step that copies a command.
    #[must_use]
    pub fn command(command: &str) -> String {
        format!("copy the command {command} to the clipboard")
    }

    /// The title of the plan.
    pub const TITLE: &str = "Copy";
    /// The notification.
    pub const COPIED: &str = "Copied.";
    /// Why nothing is undone.
    pub const CANNOT_UNDO: &str = "It changes only the clipboard.";
}

/// `text.clear`.
pub mod clear {
    /// The title of the plan.
    pub const TITLE: &str = "Clear console output";

    /// Its step.
    #[must_use]
    pub fn step(connection: &str) -> String {
        format!("clear the output of the console of {connection}")
    }

    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The replies are not kept anywhere else.";
}

/// `text.clearHistory`.
pub mod clear_history {
    use datardo_shared::text_units::group_thousands;

    /// The title of the confirmation.
    #[must_use]
    pub fn title(connection: &str) -> String {
        format!("Clear the console history of {connection}?")
    }

    /// How many commands are forgotten.
    #[must_use]
    pub fn forgotten(count: f64) -> String {
        format!(
            "The {} {} kept for this connection are forgotten.",
            group_thousands(count),
            if count == 1.0 { "command" } else { "commands" }
        )
    }

    /// Its button.
    pub const BUTTON: &str = "Clear history";

    /// Its step.
    #[must_use]
    pub fn step(connection: &str) -> String {
        format!("clear the console history of {connection}")
    }

    /// The notification.
    #[must_use]
    pub fn cleared(connection: &str) -> String {
        format!("Cleared the console history of {connection}.")
    }

    /// The refusal of an empty history.
    #[must_use]
    pub fn empty(connection: &str) -> String {
        format!("The console history of {connection} is already empty.")
    }

    /// Why it cannot be undone.
    pub const CANNOT_UNDO: &str = "The commands are kept nowhere else.";
}

/// `text.stop`.
pub mod stop {
    /// The title of the plan.
    pub const TITLE: &str = "Stop console command";

    /// The step that closes the connection.
    #[must_use]
    pub fn close(connection: &str) -> String {
        format!("close the console's connection to {connection}")
    }

    /// The note under a stopped command.
    #[must_use]
    pub fn stopped(took: &str) -> String {
        format!(
            "Stopped after {took}. The console's connection was closed and opened again; the server may still finish the command."
        )
    }

    /// A command already sent.
    pub const ALREADY_SENT: &str = "Already sent to the server.";
    /// Why nothing is undone.
    pub const NOTHING_TO_PUT_BACK: &str =
        "There is nothing to put back. What the command had already written stays written.";
}

/// `text.autocomplete`.
pub mod autocomplete {
    /// A deprecated command.
    #[must_use]
    pub fn deprecated(since: &str, replaced_by: &str) -> String {
        format!("deprecated since {since}: use {replaced_by}")
    }
}

/// `text.argumentHint`.
pub mod argument_hint {
    /// The version an argument came in.
    #[must_use]
    pub fn since(version: &str) -> String {
        format!("Since {version}")
    }
}

/// `text.commands`: the commands of Go to.
pub mod commands {
    /// `console.show`.
    pub const SHOW: &str = "Console";
    /// `console.run`.
    pub const RUN: &str = "Run console command";
    /// `console.clear`.
    pub const CLEAR: &str = "Clear console output";
    /// `console.clear-history`.
    pub const CLEAR_HISTORY: &str = "Clear console history";
    /// `console.stop`.
    pub const STOP: &str = "Stop console command";
    /// `console.copy-reply`, the reply.
    pub const COPY_REPLY: &str = "Copy console reply";
    /// `console.copy-reply`, a value.
    pub const COPY_VALUE: &str = "Copy console value";
    /// `console.copy-reply`, the command.
    pub const COPY_COMMAND: &str = "Copy console command";
}
