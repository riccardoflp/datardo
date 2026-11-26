//! Ported from `src/features/mcp/tool/redis-tabs.ts`
//! The tools that open Datardo's tabs on a Redis connection (`mcp.tab-tools`): the keys of a pattern, one key, the
//! Server page. The tab shows the user the values; the tool returns none of them.

use super::program::{ToolResult, ToolSession, problem, reply_at};
use super::redis::{RedisWhere, key_text, redis_call, redis_reply, reply_text, utf8_text};
use super::tabs::{TabOpening, open_tab};
use crate::key::types::KNOWN_TYPES;
use crate::mcp::arguments::{key_arg, one_of_arg, redis_database_arg, string_arg, tool_connection};
use crate::palette::sources::connection_page_shows;
use crate::server::show::SERVER_PAGE;
use crate::server::types::{SERVER_SECTIONS, ServerSection};
use crate::settings::read::setting;
use datardo_shared::engine_request::EngineName;
use datardo_shared::json::Bytes;
use datardo_shared::state::tabs::{TabMemory, TabShows};
use std::fmt::Write as _;

fn separator_of(session: &ToolSession<'_>) -> ToolResult<String> {
    Ok(setting(&session.context.state.settings, "datardo.key.separator")?.as_text().unwrap_or("").to_owned())
}

/// The sections of the Server page, as `redis_open_server` takes them.
#[must_use]
pub fn server_section_names() -> [&'static str; 6] {
    SERVER_SECTIONS.map(ServerSection::as_str)
}

/// `redis_open_keys`: the keys tab of the database, with the pattern and the type filter, which scans by itself.
///
/// # Errors
/// `Stop::Problem` for a wrong argument; `Stop::Waiting` while the tab opens.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn open_keys(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let database = redis_database_arg(session.args, &connection)? as u32;
    let pattern = string_arg(session.args, "pattern")?.unwrap_or_else(|| "*".to_owned());
    let kind = one_of_arg(session.args, "type", &KNOWN_TYPES)?;
    let shows = TabShows::Keys {
        connection: connection.saved.id.clone(),
        database,
        namespace: None,
        separator: separator_of(session)?,
    };
    let memory =
        TabMemory { pattern: Some(pattern.clone()), type_filter: kind.map(str::to_owned), ..TabMemory::default() };
    let of_type = kind.map_or_else(String::new, |kind| format!(" (type {kind})"));
    let sentence =
        format!("Opened the keys of db{database} on {} with the pattern {pattern}{of_type}.", connection.saved.name);
    open_tab(session, &TabOpening { memory: Some(memory), ..TabOpening::of(shows) }, &sentence)
}

fn hex_of(bytes: &[u8]) -> String {
    let mut written = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(written, "{byte:02x}");
    }
    written
}

/// `redis_open_key`: the key tab of a key that exists (`TYPE <key>` tells one that does not).
///
/// # Errors
/// `Stop::Problem` for a wrong argument or a key that does not exist; `Stop::Waiting` while reading.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn open_key(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let database = redis_database_arg(session.args, &connection)? as u32;
    let key = key_arg(session.args)?;
    let replies = session.send(vec![redis_call(
        &connection.saved.id,
        database,
        vec![Bytes::from("TYPE"), Bytes(key.clone())],
    )])?;
    let at = RedisWhere { connection_name: connection.saved.name.clone(), database };
    if reply_text(redis_reply(reply_at(&replies, 0), &at)?) == "none" {
        return Err(problem(format!(
            "The key {} doesn't exist in db{database} of {}: use redis_scan_keys.",
            key_text(&key),
            connection.saved.name
        )));
    }
    let text = utf8_text(&key);
    let shows = TabShows::Key {
        connection: connection.saved.id.clone(),
        database,
        key: text.map_or_else(|| key_text(&key), str::to_owned),
        key_hex: text.is_none().then(|| hex_of(&key)),
        separator: separator_of(session)?,
    };
    let sentence = format!("Opened the key {} of db{database} on {}.", key_text(&key), connection.saved.name);
    open_tab(session, &TabOpening::of(shows), &sentence)
}

/// `redis_open_server`: the Server page on a section; without one, the page as it opens (`server.show`).
///
/// # Errors
/// `Stop::Problem` for a wrong argument; `Stop::Waiting` while the tab opens.
pub fn open_server(session: &mut ToolSession<'_>) -> ToolResult<String> {
    let connection = tool_connection(session, EngineName::Redis)?;
    let section = one_of_arg(session.args, "section", &server_section_names())?;
    let on = section.map_or_else(String::new, |section| format!(" on {section}"));
    let opening = TabOpening {
        section: section.map(str::to_owned),
        ..TabOpening::of(connection_page_shows(&connection.saved.id, SERVER_PAGE))
    };
    open_tab(session, &opening, &format!("Opened the Server page of {}{on}.", connection.saved.name))
}
