//! Datardo, the application (D75): one window without the system's frame, which the page draws itself (D5,
//! `window.frame`), the bridge between the page and the core (`bridge`), and the core behind it ([`real_core`]): the
//! app's state, the runner with its ports, the stored files of the data folder, the secret storage and the engines.
//! It wires the parts together and holds no feature's logic (architecture).

pub mod actions;
pub mod app;
pub mod areas;
pub mod bridge;
pub mod connection_states;
pub mod connections;
pub mod console_commands;
pub mod consoles;
pub mod core;
pub mod data_folder;
pub mod features;
pub mod files;
pub mod formatting;
pub mod known_hosts;
pub mod opened_files;
pub mod palette;
pub mod playground_host;
pub mod ports;
pub mod pubsub;
pub mod pubsub_commands;
pub mod real_core;
pub mod saved_queries;
pub mod secrets_kept;
pub mod services;
pub mod shell;
pub mod state;
pub mod stored;
pub mod stores;
pub mod tab_rules;
pub mod table;
pub mod tabs;
pub mod tauri_shell;
pub mod undo;
pub mod undo_actions;
pub mod undo_reads;
pub mod wake;
pub mod watch;
pub mod watch_facts;
pub mod watch_streams;
pub mod window_recover;
pub mod zone;
