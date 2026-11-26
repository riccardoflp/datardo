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
pub mod gridfs;
pub mod known_hosts;
pub mod opened_files;
pub mod playground_host;
pub mod ports;
pub mod pubsub;
pub mod pubsub_commands;
pub mod real_core;
pub mod secrets_kept;
pub mod services;
pub mod shell;
pub mod state;
pub mod stored;
pub mod stores;
pub mod tab_rules;
pub mod tabs;
pub mod task_actions;
pub mod task_backup;
pub mod task_host;
pub mod task_runs;
pub mod task_scheduler;
pub mod task_store;
pub mod task_writer;
pub mod tasks;
pub mod tauri_shell;
pub mod transfer_feeds;
pub mod transfer_files;
pub mod transfer_steps;
pub mod transfer_writers;
pub mod wake;
pub mod watch;
pub mod watch_facts;
pub mod watch_streams;
pub mod zone;
