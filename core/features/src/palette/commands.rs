//! Ported from `src/features/palette/commands.ts`
//! Feature: palette.commands
//!
//! The one list of what can be started from Go to or with a key: every command with its title, its keys on the
//! platform, the engine of its feature and where its keys work. Go to shows it after `>`, and `palette.key-press` reads
//! its keys. Keys cannot be changed in the first release: no setting and no file changes them.
//!
//! This module also declares the commands of the palette area (R2.3), which the list of every command gathers.

use super::text;
use crate::command::{Command, command};
use crate::nav::pin::{is_same_pin, pin_of_tab};
use crate::nav::text::commands as nav_text;
use crate::tab::collapse_group::is_collapsed;
use crate::tab::text::menu as tab_text;
use crate::table::toggle_formatting::toggle_title;
use crate::tree::commands::exclusion_title;
use crate::window::full_screen::full_screen_title;
use datardo_shared::feature::Platform;
use datardo_shared::ids::ConnectionId;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::{TabShows, active_tab_of, tab_connection_of};
use serde::{Deserialize, Serialize};

/// The commands of the palette area, each on the Commands line of its card (R2.3).
#[must_use]
pub fn area_commands() -> Vec<Command> {
    vec![
        command("palette.open", text::commands::OPEN, Some("Ctrl+K")),
        command("palette.open:commands", text::commands::OPEN_COMMANDS, Some("Ctrl+Shift+P")),
        command("palette.open:tabs", text::commands::OPEN_TABS, None),
    ]
}

/// The engine of a command's feature.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandEngine {
    /// Every engine.
    Any,
    /// MongoDB.
    Mongodb,
    /// Redis.
    Redis,
}

/// Where the keys of a command work: every key of the list is a key of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandScope {
    /// It works wherever the focus is.
    Window,
}

/// A command as the list gives it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandEntry {
    /// The command's identifier.
    pub id: String,
    /// The title that applies now: **Hide explorer** while the explorer is shown.
    pub title: String,
    /// Its keys on the platform, as the cards write them (`Cmd+K` on macOS); none when it has no key.
    pub keys: Vec<String>,
    /// The first key as it is shown: `Ctrl+K`, or the system's signs on macOS (`⌘K`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_key: Option<String>,
    /// The engine of its feature.
    pub engine: CommandEngine,
    /// Every key of this list is a key of the window: it works wherever the focus is.
    pub scope: CommandScope,
}

/// The areas of MongoDB (feature-contract.md, "Areas").
const MONGODB_AREAS: [&str; 26] = [
    "query",
    "table",
    "aggregate",
    "saved-query",
    "document",
    "field",
    "history",
    "manage",
    "schema",
    "chart",
    "explain",
    "codegen",
    "index",
    "advisor",
    "search",
    "relation",
    "playground",
    "monitor",
    "user",
    "gridfs",
    "watch",
    "transfer",
    "backup",
    "compare",
    "structure",
    "oplog",
];

/// The areas of Redis; every other area is for every engine.
const REDIS_AREAS: [&str; 5] = ["key", "value", "console", "pubsub", "server"];

/// The engine of a command, from the area of its feature.
#[must_use]
pub fn engine_of(id: &str) -> CommandEngine {
    let area = id.split('.').next().unwrap_or("");
    if MONGODB_AREAS.contains(&area) {
        CommandEngine::Mongodb
    } else if REDIS_AREAS.contains(&area) {
        CommandEngine::Redis
    } else {
        CommandEngine::Any
    }
}

/// The second keys the table of the card gives beside a command's own (Windows and Linux).
fn second_keys(id: &str) -> &'static [&'static str] {
    match id {
        "tab.activate:next" => &["Ctrl+PageDown"],
        "tab.activate:previous" => &["Ctrl+PageUp"],
        "window.zoom:in" => &["Ctrl++"],
        _ => &[],
    }
}

/// The keys of macOS that are not the key with `Cmd` in the place of `Ctrl` (the last column of the card's table).
fn mac_keys(id: &str) -> Option<&'static [&'static str]> {
    Some(match id {
        "home.show" => &["Cmd+Shift+H"],
        "nav.back:back" => &["Cmd+["],
        "nav.back:forward" => &["Cmd+]"],
        "tab.activate:next" => &["Ctrl+Tab", "Cmd+Option+Right"],
        "tab.activate:previous" => &["Ctrl+Shift+Tab", "Cmd+Option+Left"],
        "tab.reorder:left" => &["Cmd+Shift+Option+Left"],
        "tab.reorder:right" => &["Cmd+Shift+Option+Right"],
        "window.zoom:in" => &["Cmd+=", "Cmd++"],
        "window.full-screen" => &["Ctrl+Cmd+F"],
        _ => return None,
    })
}

/// Whether a character ends a line, which `.` of a JavaScript pattern does not match.
fn is_line_terminator(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The parts of a key, as `key.split(/\+(?=.)/u)` cuts it: at each `+` that something follows, so that `Ctrl++` is
/// `Ctrl` and `+`.
fn parts_of(key: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut characters = key.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '+' && characters.peek().is_some_and(|next| !is_line_terminator(*next)) {
            parts.push(std::mem::take(&mut part));
        } else {
            part.push(character);
        }
    }
    parts.push(part);
    parts
}

/// A key of Windows written for macOS: `Cmd` in the place of `Ctrl`, `Option` in the place of `Alt`.
fn for_mac(key: &str) -> String {
    parts_of(key)
        .into_iter()
        .map(|part| match part.as_str() {
            "Ctrl" => "Cmd".to_owned(),
            "Alt" => "Option".to_owned(),
            _ => part,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// The keys of a command on a platform.
#[must_use]
pub fn keys_of(registered: &Command, platform: Platform) -> Vec<String> {
    let Some(key) = &registered.key else {
        return Vec::new();
    };
    let mut own = vec![key.clone()];
    own.extend(second_keys(&registered.id).iter().map(|each| (*each).to_owned()));
    if platform != Platform::Macos {
        return own;
    }
    match mac_keys(&registered.id) {
        Some(keys) => keys.iter().map(|each| (*each).to_owned()).collect(),
        None => own.iter().map(|each| for_mac(each)).collect(),
    }
}

/// The sign of a modifier on macOS.
fn mac_sign(part: &str) -> &str {
    match part {
        "Ctrl" => "⌃",
        "Option" => "⌥",
        "Shift" => "⇧",
        "Cmd" => "⌘",
        _ => part,
    }
}

/// The order of the modifiers on macOS.
const MAC_ORDER: [&str; 4] = ["Ctrl", "Option", "Shift", "Cmd"];

/// The name of a key on macOS: the arrows as their signs.
fn mac_key_name(key: &str) -> &str {
    match key {
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        _ => key,
    }
}

/// A key as it is shown: as written on Windows and Linux; with the system's signs on macOS (`⇧⌘P`).
#[must_use]
pub fn shown_key_of(key: &str, platform: Platform) -> String {
    if platform != Platform::Macos {
        return key.to_owned();
    }
    let mut parts = parts_of(key);
    let last = parts.pop().unwrap_or_default();
    let signs: String =
        MAC_ORDER.iter().filter(|part| parts.iter().any(|each| each == *part)).map(|part| mac_sign(part)).collect();
    format!("{signs}{}", mac_key_name(&last))
}

/// The pin of the active tab, and whether it is pinned.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ActivePin {
    /// Whether it is pinned.
    pub pinned: bool,
    /// The connection of the tab.
    pub connection: ConnectionId,
}

/// The pin of the active tab, and whether it is pinned, when the active tab can be pinned.
#[must_use]
pub fn active_pin(state: &AppState) -> Option<ActivePin> {
    let active = active_tab_of(&state.tabs)?;
    let pin = pin_of_tab(&active.shows)?;
    if matches!(active.shows, TabShows::App { .. }) {
        return None;
    }
    let connection = tab_connection_of(active)?.clone();
    let pinned =
        state.nav.pins.get(connection.as_str()).is_some_and(|pins| pins.iter().any(|each| is_same_pin(each, &pin)));
    Some(ActivePin { pinned, connection })
}

/// The title of a command that switches between two states, for the state the window is in now.
fn title_now(registered: &Command, state: Option<&AppState>) -> String {
    let Some(state) = state else {
        return registered.title.clone();
    };
    match registered.id.as_str() {
        "nav.toggle-explorer" => {
            if state.nav.explorer_hidden { nav_text::SHOW_EXPLORER } else { nav_text::HIDE_EXPLORER }.to_owned()
        }
        "nav.toggle-inspector" => {
            if state.nav.inspector_hidden { nav_text::SHOW_INSPECTOR } else { nav_text::HIDE_INSPECTOR }.to_owned()
        }
        "table.toggle-formatting" => toggle_title(state.table.formatting.hidden).to_owned(),
        "window.full-screen" => full_screen_title(&state.window).to_owned(),
        "nav.pin" => {
            if active_pin(state).is_some_and(|pin| pin.pinned) { tab_text::UNPIN } else { tab_text::PIN }.to_owned()
        }
        "tree.exclude-from-searches" => exclusion_title(state).to_owned(),
        "tab.collapse-group" => {
            let connection = active_tab_of(&state.tabs).and_then(tab_connection_of);
            if connection.is_some_and(|connection| is_collapsed(state, connection)) {
                tab_text::EXPAND_GROUP
            } else {
                tab_text::COLLAPSE_GROUP
            }
            .to_owned()
        }
        _ => registered.title.clone(),
    }
}

/// Every command, with the title that applies in `state` (or its registered title without one), its keys on the
/// platform and the engine of its feature, in the order the features are given.
#[must_use]
pub fn commands(features: &[Command], platform: Platform, state: Option<&AppState>) -> Vec<CommandEntry> {
    features
        .iter()
        .map(|registered| {
            let keys = keys_of(registered, platform);
            CommandEntry {
                id: registered.id.clone(),
                title: title_now(registered, state),
                shown_key: keys.first().map(|first| shown_key_of(first, platform)),
                keys,
                engine: engine_of(&registered.id),
                scope: CommandScope::Window,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::testing::{harness, registered_commands};
    use std::collections::{HashMap, HashSet};

    /// The table of the card: command, title, keys on Windows and Linux, keys on macOS.
    const TABLE: &[(&str, &str, &[&str], &[&str])] = &[
        ("palette.open", "Go to…", &["Ctrl+K"], &["Cmd+K"]),
        ("palette.open:commands", "Show all commands", &["Ctrl+Shift+P"], &["Cmd+Shift+P"]),
        ("palette.open:tabs", "Show open tabs", &[], &[]),
        ("home.show", "Home", &["Alt+Home"], &["Cmd+Shift+H"]),
        ("nav.switch-connection", "Switch connection…", &["Ctrl+Shift+O"], &["Cmd+Shift+O"]),
        ("nav.toggle-explorer", "Hide explorer", &["Ctrl+B"], &["Cmd+B"]),
        ("nav.toggle-inspector", "Hide inspector", &["Ctrl+Shift+B"], &["Cmd+Shift+B"]),
        ("nav.resize:reset", "Reset island widths", &[], &[]),
        ("nav.focus-island:next", "Focus next island", &["F6"], &["F6"]),
        ("nav.focus-island:previous", "Focus previous island", &["Shift+F6"], &["Shift+F6"]),
        ("nav.back:back", "Back", &["Alt+Left"], &["Cmd+["]),
        ("nav.back:forward", "Forward", &["Alt+Right"], &["Cmd+]"]),
        ("nav.copy-path", "Copy path", &[], &[]),
        ("nav.open-on-another-connection", "Open on another connection…", &[], &[]),
        ("tab.activate:next", "Next tab", &["Ctrl+Tab", "Ctrl+PageDown"], &["Ctrl+Tab", "Cmd+Option+Right"]),
        (
            "tab.activate:previous",
            "Previous tab",
            &["Ctrl+Shift+Tab", "Ctrl+PageUp"],
            &["Ctrl+Shift+Tab", "Cmd+Option+Left"],
        ),
        ("tab.activate:1", "Go to tab 1", &["Ctrl+1"], &["Cmd+1"]),
        ("tab.activate:8", "Go to tab 8", &["Ctrl+8"], &["Cmd+8"]),
        ("tab.activate:last", "Go to last tab", &["Ctrl+9"], &["Cmd+9"]),
        ("tab.close", "Close tab", &["Ctrl+W"], &["Cmd+W"]),
        ("tab.close-many:others", "Close other tabs", &[], &[]),
        ("tab.close-many:connection", "Close tabs of this connection", &[], &[]),
        ("tab.close-many:all", "Close all tabs", &[], &[]),
        ("tab.reopen", "Reopen closed tab", &["Ctrl+Shift+T"], &["Cmd+Shift+T"]),
        ("tab.reorder:left", "Move tab left", &["Ctrl+Shift+PageUp"], &["Cmd+Shift+Option+Left"]),
        ("tab.reorder:right", "Move tab right", &["Ctrl+Shift+PageDown"], &["Cmd+Shift+Option+Right"]),
        ("window.zoom:in", "Zoom in", &["Ctrl+=", "Ctrl++"], &["Cmd+=", "Cmd++"]),
        ("window.zoom:out", "Zoom out", &["Ctrl+-"], &["Cmd+-"]),
        ("window.zoom:reset", "Reset zoom", &["Ctrl+0"], &["Cmd+0"]),
        ("window.full-screen", "Enter full screen", &["F11"], &["Ctrl+Cmd+F"]),
        ("window.theme:system", "Theme: follow the system", &[], &[]),
        ("window.theme:dark", "Theme: dark", &[], &[]),
        ("window.theme:light", "Theme: light", &[], &[]),
        ("window.size:minimize", "Minimize window", &[], &[]),
        ("window.size:maximize", "Maximize window", &[], &[]),
        ("window.size:restore", "Restore window", &[], &[]),
        ("window.close", "Close window", &[], &[]),
        ("window.quit", "Quit Datardo", &["Ctrl+Q"], &["Cmd+Q"]),
        ("window.about", "About Datardo", &[], &[]),
        ("window.open-data-folder", "Open data folder", &[], &[]),
    ];

    fn by_id(entries: Vec<CommandEntry>) -> HashMap<String, CommandEntry> {
        entries.into_iter().map(|entry| (entry.id.clone(), entry)).collect()
    }

    mod palette_commands {
        use super::*;

        #[test]
        fn every_command_of_the_table_is_listed_with_exactly_that_title_and_those_keys_on_each_platform() {
            let state = harness();
            let on_windows = by_id(commands(&registered_commands(), Platform::Windows, Some(&state)));
            let on_mac = by_id(commands(&registered_commands(), Platform::Macos, Some(&state)));
            for (id, title, keys, mac) in TABLE {
                let entry = on_windows.get(*id).unwrap_or_else(|| panic!("{id} is not listed"));
                assert_eq!(entry.title, *title, "{id}");
                assert_eq!(entry.keys, *keys, "{id}");
                assert_eq!(on_mac.get(*id).map(|entry| entry.keys.clone()).unwrap_or_default(), *mac, "{id}");
            }
        }

        #[test]
        fn in_go_to_lists_every_command_of_every_area_by_title_each_with_its_key_when_it_has_one() {
            let state = harness();
            let registered = registered_commands();
            let listed = commands(&registered, Platform::Windows, Some(&state));
            assert_eq!(
                listed.iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(),
                registered.iter().map(|command| command.id.as_str()).collect::<Vec<_>>()
            );
            let open = listed.iter().find(|entry| entry.id == "palette.open");
            assert_eq!(open.and_then(|entry| entry.shown_key.as_deref()), Some("Ctrl+K"));
        }

        #[test]
        fn no_two_rows_of_the_list_have_the_same_title_and_no_two_the_same_key() {
            let listed = commands(&registered_commands(), Platform::Windows, Some(&harness()));
            let titles: Vec<&str> = listed.iter().map(|entry| entry.title.as_str()).collect();
            assert_eq!(titles.iter().collect::<HashSet<_>>().len(), titles.len());
            let keys: Vec<&String> = listed.iter().flat_map(|entry| &entry.keys).collect();
            assert_eq!(keys.iter().collect::<HashSet<_>>().len(), keys.len());
        }

        #[test]
        fn with_the_explorer_shown_the_list_has_hide_explorer_and_not_show_explorer() {
            let titles: Vec<String> = commands(&registered_commands(), Platform::Windows, Some(&harness()))
                .into_iter()
                .map(|entry| entry.title)
                .collect();
            assert!(titles.iter().any(|title| title == "Hide explorer"));
            assert!(!titles.iter().any(|title| title == "Show explorer"));
        }

        #[test]
        fn on_macos_go_to_is_shown_with_the_sign_of_cmd_and_k_and_next_tab_with_the_sign_of_ctrl_and_tab() {
            let listed = by_id(commands(&registered_commands(), Platform::Macos, Some(&harness())));
            assert_eq!(listed.get("palette.open").and_then(|entry| entry.shown_key.as_deref()), Some("⌘K"));
            assert_eq!(listed.get("tab.activate:next").and_then(|entry| entry.shown_key.as_deref()), Some("⌃Tab"));
        }
    }
}
