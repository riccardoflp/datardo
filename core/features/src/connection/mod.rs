//! The connection area: adding, editing, connecting and organizing the saved connections, and the files of
//! connections that import and export read and write. Ported from `src/features/connection`.

pub mod add;
pub mod allow_changes;
pub mod color_from_compass;
pub mod color_presets;
pub mod commands;
pub mod connect;
pub mod copy_string;
pub mod disconnect;
pub mod duplicate;
pub mod edit;
pub mod encryption;
pub mod export;
pub mod form;
pub mod import;
pub mod importing;
pub mod link_redis;
pub mod move_to_folder;
pub mod overview;
pub mod parts;
pub mod read_compass;
pub mod read_file;
pub mod read_form;
pub mod read_list;
pub mod read_only;
pub mod reconnect;
pub mod redis_string;
pub mod remove_folder;
pub mod rename_folder;
pub mod save;
pub mod secrets;
pub mod server_info;
pub mod set_color;
pub mod ssh_tunnel_target;
pub mod state;
pub mod string_secrets;
pub mod test;
#[cfg(test)]
pub(crate) mod testing;
pub mod text;
pub mod tls_in_uri;
pub mod trust_host_key;
pub mod types;
pub mod unlink_redis;
pub mod write_file;
