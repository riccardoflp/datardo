//! Ported from `src/features/window/app-menu.ts`
//! Feature: window.app-menu
//!
//! On macOS the system's menu bar stays, with the commands a Mac user looks for there. Each entry that is not the
//! system's own is one command of Go to, with its title and its key.

use super::full_screen::full_screen_title;
use super::size::{SizeVariant, is_size_offered};
use super::text::{APP_NAME, window_text};
use super::theme::{ThemeChoice, theme_choice, theme_name};
use super::zoom::{ZoomVariant, is_zoom_offered, zoom_in_use};
use crate::command::Command;
use datardo_shared::bridge::Intent;
use datardo_shared::ids::{FeatureId, Place};
use datardo_shared::json::Json;
use datardo_shared::product::{PRODUCT, Product};
use datardo_shared::state::AppState;
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;

/// The intent a command sends: the feature before `:`, the variant after it as the intent's arguments.
#[must_use]
pub fn command_intent(id: &str, place: Option<Place>) -> Intent {
    let mut parts = id.split(':');
    let feature = parts.next().unwrap_or(id);
    Intent { feature: FeatureId::from(feature), target: Target::App, place, args: parts.next().map(Json::from) }
}

/// Whether a command of the window area is offered now; the commands of other areas say so on their own cards.
#[must_use]
pub fn is_window_command_offered(state: &AppState, id: &str) -> bool {
    let mut parts = id.split(':');
    let feature = parts.next().unwrap_or(id);
    let variant = parts.next().unwrap_or("");
    match feature {
        // A variant that is none of the three is offered, as `nextZoom` gives `undefined` for it.
        "window.zoom" => {
            ZoomVariant::from_name(variant).is_none_or(|variant| is_zoom_offered(zoom_in_use(&state.settings), variant))
        }
        "window.size" => {
            let variant = match variant {
                "minimize" => Some(SizeVariant::Minimize),
                "maximize" => Some(SizeVariant::Maximize),
                "restore" => Some(SizeVariant::Restore),
                _ => None,
            };
            variant.is_some_and(|variant| is_size_offered(&state.window, variant))
        }
        _ => true,
    }
}

/// An entry of a menu: a command, a system role, a separator or a submenu.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[allow(clippy::large_enum_variant)]
pub enum MenuEntry {
    /// A command of Go to.
    Command {
        /// Its title.
        title: String,
        /// The key as the cards write it (`Ctrl+K`); the main process writes it as macOS does.
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        /// The control's identifier; none while the card of its command does not list the menu bar among its places.
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
        /// What it starts.
        intent: Intent,
        /// Whether it is enabled.
        enabled: bool,
        /// Whether it is checked.
        #[serde(skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
    },
    /// An entry of the system.
    Role {
        /// Its role.
        role: String,
        /// The control's identifier, for a system entry whose feature's card lists the menu bar among its places.
        #[serde(skip_serializing_if = "Option::is_none")]
        element: Option<String>,
    },
    /// A separator.
    Separator,
    /// A submenu.
    Submenu {
        /// Its title.
        title: String,
        /// Its entries.
        entries: Vec<MenuEntry>,
    },
}

/// One menu of the bar.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Menu {
    /// The identifier of the menus of the bar, which this feature draws: `window.app-menu@app-menu`.
    pub element: &'static str,
    /// Its title.
    pub title: String,
    /// Whether its entries stay enabled while a dialog is open (Datardo, Edit, Window).
    pub while_dialog: bool,
    /// Its entries.
    pub entries: Vec<MenuEntry>,
}

/// What one entry is made of: its command, the identifier of its control, and what to show while it is unregistered.
#[derive(Default)]
struct EntrySpec<'a> {
    command: &'a str,
    element: Option<&'a str>,
    title: &'a str,
    key: Option<&'a str>,
    args: Option<Json>,
    checked: Option<bool>,
    /// A title that wins over the command's: the theme's name in its submenu, a title that changes with the state.
    shown_title: Option<&'a str>,
    /// A key that wins over the command's: macOS's own key for full screen.
    shown_key: Option<&'a str>,
}

const SEPARATOR: MenuEntry = MenuEntry::Separator;

fn role(name: &str, element: Option<&str>) -> MenuEntry {
    MenuEntry::Role { role: name.to_owned(), element: element.map(str::to_owned) }
}

/// A menu of the bar, with the identifier every menu of the bar carries.
fn menu(title: &str, while_dialog: bool, entries: Vec<MenuEntry>) -> Menu {
    Menu { element: "window.app-menu@app-menu", title: title.to_owned(), while_dialog, entries }
}

/// The menus as they are now.
struct Now<'a> {
    state: &'a AppState,
    registered: HashMap<&'a str, &'a Command>,
    dialog_open: bool,
}

fn entry(now: &Now<'_>, spec: EntrySpec<'_>, while_dialog: bool) -> MenuEntry {
    let command = now.registered.get(spec.command).copied();
    let offered = command.is_some() && is_window_command_offered(now.state, spec.command);
    let mut intent = command_intent(spec.command, Some(Place::AppMenu));
    if spec.args.is_some() {
        intent.args = spec.args;
    }
    let key = spec.shown_key.map(str::to_owned).or_else(|| command.and_then(|command| command.key.clone()));
    MenuEntry::Command {
        title: spec
            .shown_title
            .map(str::to_owned)
            .or_else(|| command.map(|command| command.title.clone()))
            .unwrap_or_else(|| spec.title.to_owned()),
        key: key.or_else(|| spec.key.map(str::to_owned)),
        element: spec.element.map(str::to_owned),
        intent,
        enabled: offered && (while_dialog || !now.dialog_open),
        checked: spec.checked,
    }
}

fn app_menu(now: &Now<'_>) -> Menu {
    let spec = |command, element, title| EntrySpec { command, element: Some(element), title, ..EntrySpec::default() };
    menu(
        APP_NAME,
        true,
        vec![
            entry(now, spec("window.about", "window.about@app-menu", window_text::ABOUT_TITLE), true),
            SEPARATOR,
            entry(now, spec("settings.page", "settings.page@app-menu", "Settings…"), true),
            SEPARATOR,
            role("services", None),
            SEPARATOR,
            role("hide", None),
            role("hideOthers", None),
            role("unhide", None),
            SEPARATOR,
            entry(now, spec("window.quit", "window.quit@app-menu", window_text::QUIT_TITLE), true),
        ],
    )
}

fn file_menu(now: &Now<'_>) -> Menu {
    menu(
        "File",
        false,
        vec![
            // The cards of connection.add, playground.open, nav.switch-connection and tab.activate do not list the menu
            // bar among their places yet: their entries have no element.
            entry(
                now,
                EntrySpec { command: "connection.add", title: "Add connection…", ..EntrySpec::default() },
                false,
            ),
            entry(
                now,
                EntrySpec { command: "playground.open", title: "New playground", ..EntrySpec::default() },
                false,
            ),
            SEPARATOR,
            entry(
                now,
                EntrySpec {
                    command: "tab.close",
                    element: Some("tab.close@app-menu"),
                    title: "Close tab",
                    key: Some("Ctrl+W"),
                    ..EntrySpec::default()
                },
                false,
            ),
            entry(
                now,
                EntrySpec {
                    command: "tab.reopen",
                    element: Some("tab.reopen@app-menu"),
                    title: "Reopen closed tab",
                    key: Some("Ctrl+Shift+T"),
                    ..EntrySpec::default()
                },
                false,
            ),
        ],
    )
}

fn edit_menu() -> Menu {
    menu(
        "Edit",
        true,
        vec![
            role("undo", None),
            role("redo", None),
            SEPARATOR,
            role("cut", None),
            role("copy", None),
            role("paste", None),
            role("selectAll", None),
        ],
    )
}

fn theme_entries(now: &Now<'_>) -> Vec<MenuEntry> {
    let choice = theme_choice(&now.state.settings);
    [
        ("window.theme:system", ThemeChoice::System),
        ("window.theme:dark", ThemeChoice::Dark),
        ("window.theme:light", ThemeChoice::Light),
    ]
    .into_iter()
    .map(|(command, value)| {
        entry(
            now,
            EntrySpec {
                command,
                element: Some("window.theme@app-menu"),
                title: theme_name(value),
                shown_title: Some(theme_name(value)),
                checked: Some(choice == value),
                ..EntrySpec::default()
            },
            false,
        )
    })
    .collect()
}

fn view_menu(now: &Now<'_>) -> Menu {
    let nav = &now.state.nav;
    let explorer = if nav.explorer_hidden { "Show explorer" } else { "Hide explorer" };
    let inspector = if nav.inspector_hidden { "Show inspector" } else { "Hide inspector" };
    let zoom = |command: &str, title: &str| -> MenuEntry {
        entry(now, EntrySpec { command, element: Some("window.zoom@app-menu"), title, ..EntrySpec::default() }, false)
    };
    let full_screen = full_screen_title(&now.state.window);
    menu(
        "View",
        false,
        vec![
            entry(
                now,
                EntrySpec {
                    command: "palette.open",
                    element: Some("palette.open@app-menu"),
                    title: "Go to…",
                    key: Some("Ctrl+K"),
                    ..EntrySpec::default()
                },
                false,
            ),
            entry(
                now,
                EntrySpec {
                    command: "nav.toggle-explorer",
                    element: Some("nav.toggle-explorer@app-menu"),
                    title: explorer,
                    shown_title: Some(explorer),
                    ..EntrySpec::default()
                },
                false,
            ),
            entry(
                now,
                EntrySpec {
                    command: "nav.toggle-inspector",
                    element: Some("nav.toggle-inspector@app-menu"),
                    title: inspector,
                    shown_title: Some(inspector),
                    ..EntrySpec::default()
                },
                false,
            ),
            SEPARATOR,
            MenuEntry::Submenu { title: "Theme".to_owned(), entries: theme_entries(now) },
            SEPARATOR,
            zoom("window.zoom:in", "Zoom in"),
            zoom("window.zoom:out", "Zoom out"),
            zoom("window.zoom:reset", "Reset zoom"),
            SEPARATOR,
            entry(
                now,
                EntrySpec {
                    command: "window.full-screen",
                    element: Some("window.full-screen@app-menu"),
                    title: full_screen,
                    shown_title: Some(full_screen),
                    shown_key: Some("Ctrl+Cmd+F"),
                    ..EntrySpec::default()
                },
                false,
            ),
        ],
    )
}

fn go_menu(now: &Now<'_>) -> Menu {
    let keyed = |command, element, title, key| EntrySpec {
        command,
        element: Some(element),
        title,
        key: Some(key),
        ..EntrySpec::default()
    };
    menu(
        "Go",
        false,
        vec![
            entry(now, keyed("nav.back:back", "nav.back@app-menu", "Back", "Ctrl+["), false),
            entry(now, keyed("nav.back:forward", "nav.back@app-menu", "Forward", "Ctrl+]"), false),
            entry(now, keyed("home.show", "home.show@app-menu", "Home", "Ctrl+Shift+H"), false),
            entry(
                now,
                EntrySpec {
                    command: "nav.switch-connection",
                    title: "Switch connection…",
                    key: Some("Ctrl+Shift+O"),
                    ..EntrySpec::default()
                },
                false,
            ),
            SEPARATOR,
            entry(now, EntrySpec { command: "tab.activate:next", title: "Next tab", ..EntrySpec::default() }, false),
            entry(
                now,
                EntrySpec { command: "tab.activate:previous", title: "Previous tab", ..EntrySpec::default() },
                false,
            ),
        ],
    )
}

/// The system's own **Minimize** and **Zoom**, which minimize, maximize and restore the window (`window.size`).
fn window_menu() -> Menu {
    menu(
        "Window",
        true,
        vec![
            role("minimize", Some("window.size@app-menu")),
            role("zoom", Some("window.size@app-menu")),
            SEPARATOR,
            role("front", None),
        ],
    )
}

fn help_menu(now: &Now<'_>, repository: Option<&str>) -> Menu {
    let Some(repository) = repository else {
        return menu("Help", false, Vec::new());
    };
    let link = |title: &str, address: String| -> MenuEntry {
        let mut intent = command_intent("window.open-link", Some(Place::AppMenu));
        intent.args = Some(json!({ "address": address }));
        MenuEntry::Command {
            title: title.to_owned(),
            key: None,
            element: Some("window.open-link@app-menu".to_owned()),
            intent,
            enabled: !now.dialog_open,
            checked: None,
        }
    };
    menu(
        "Help",
        false,
        vec![
            link(window_text::ABOUT_DOCUMENTATION, documentation_address(repository)),
            link(window_text::ABOUT_REPORT_ISSUE, issues_address(repository)),
        ],
    )
}

/// The address of the documentation: the repository's README.
#[must_use]
pub fn documentation_address(repository: &str) -> String {
    format!("{repository}#readme")
}

/// The address where an issue is reported.
#[must_use]
pub fn issues_address(repository: &str) -> String {
    format!("{repository}/issues")
}

/// Feature: window.app-menu
///
/// The menus **Datardo**, **File**, **Edit**, **View**, **Go**, **Window** and **Help**, in this order, from the
/// commands given. An entry whose command is not offered now, or not registered yet, is disabled; while a dialog is
/// open only the entries of **Datardo**, **Edit** and **Window** stay enabled.
#[must_use]
pub fn view_of(state: &AppState, commands: &[Command], known: &Product) -> Vec<Menu> {
    let now = Now {
        state,
        registered: commands.iter().map(|command| (command.id.as_str(), command)).collect(),
        dialog_open: !state.runner.dialogs.is_empty(),
    };
    vec![
        app_menu(&now),
        file_menu(&now),
        edit_menu(),
        view_menu(&now),
        go_menu(&now),
        window_menu(),
        help_menu(&now, known.repository),
    ]
}

/// Feature: window.app-menu — the menus of the bar from every command of Datardo ([`crate::command::commands`]).
#[must_use]
pub fn view(state: &AppState) -> Vec<Menu> {
    view_of(state, &crate::command::commands(), &PRODUCT)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod window_app_menu {
        use super::super::*;
        use crate::command::{command, commands};
        use crate::window::testing::state_with;
        use datardo_shared::feature::Platform;
        use datardo_shared::ids::QuestionId;
        use datardo_shared::json::to_json;
        use datardo_shared::question::Question;
        use datardo_shared::state::runner::OpenDialog;

        const REPOSITORY: Product = Product { repository: Some("https://github.com/riccardoflp/datardo") };

        fn titles(menu: Option<&Menu>) -> Vec<String> {
            menu.map(|menu| &menu.entries)
                .into_iter()
                .flatten()
                .filter_map(|entry| match entry {
                    MenuEntry::Command { title, .. } => Some(title.clone()),
                    _ => None,
                })
                .collect()
        }

        fn find<'a>(menus: &'a [Menu], wanted: &str) -> Option<&'a MenuEntry> {
            for entry in menus.iter().flat_map(|menu| &menu.entries) {
                match entry {
                    MenuEntry::Command { title, .. } if title == wanted => return Some(entry),
                    MenuEntry::Submenu { entries, .. } => {
                        let inside = entries
                            .iter()
                            .find(|item| matches!(item, MenuEntry::Command { title, .. } if title == wanted));
                        if inside.is_some() {
                            return inside;
                        }
                    }
                    _ => {}
                }
            }
            None
        }

        fn field(entry: Option<&MenuEntry>, name: &str) -> Json {
            to_json(&entry.expect("the entry")).get(name).cloned().unwrap_or(Json::Null)
        }

        fn mac() -> AppState {
            state_with(Platform::Macos, |_| {})
        }

        fn plain() -> AppState {
            state_with(Platform::Windows, |_| {})
        }

        fn with_settings(settings: &Json) -> AppState {
            state_with(Platform::Windows, |state| {
                state.settings.stored = settings.as_object().cloned().unwrap_or_default().into_iter().collect();
            })
        }

        #[test]
        fn shows_datardo_file_edit_view_go_window_and_help_in_this_order() {
            let menus = view_of(&mac(), &commands(), &REPOSITORY);
            let shown: Vec<&str> = menus.iter().map(|menu| menu.title.as_str()).collect();
            assert_eq!(shown, ["Datardo", "File", "Edit", "View", "Go", "Window", "Help"]);
        }

        #[test]
        fn carries_its_identifier_on_every_menu_and_window_size_s_on_the_system_s_minimize_and_zoom() {
            let menus = view_of(&mac(), &commands(), &REPOSITORY);
            assert!(menus.iter().all(|menu| menu.element == "window.app-menu@app-menu"));
            let roles: Vec<Json> =
                menus[5].entries.iter().filter(|entry| matches!(entry, MenuEntry::Role { .. })).map(to_json).collect();
            assert_eq!(
                roles,
                [
                    json!({ "kind": "role", "role": "minimize", "element": "window.size@app-menu" }),
                    json!({ "kind": "role", "role": "zoom", "element": "window.size@app-menu" }),
                    json!({ "kind": "role", "role": "front" }),
                ]
            );
        }

        #[test]
        fn gives_each_entry_of_a_registered_command_its_title_and_key_from_go_to() {
            let all = commands();
            let menus = view_of(&mac(), &all, &REPOSITORY);
            let zoom_in = find(&menus, "Zoom in");
            assert_eq!(field(zoom_in, "key"), json!("Ctrl+="));
            assert_eq!(field(zoom_in, "enabled"), json!(true));
            assert_eq!(field(zoom_in, "element"), json!("window.zoom@app-menu"));
            let quit = find(&menus, "Quit Datardo");
            assert_eq!(field(quit, "key"), json!("Ctrl+Q"));
            assert_eq!(field(quit, "element"), json!("window.quit@app-menu"));
            for registered in &all {
                if let Some(MenuEntry::Command { key, .. }) = find(&menus, &registered.title)
                    && registered.id != "window.full-screen"
                {
                    assert_eq!(key, &registered.key, "{}", registered.id);
                }
            }
        }

        #[test]
        fn with_the_explorer_hidden_reads_show_explorer_with_it_shown_hide_explorer() {
            let hidden = state_with(Platform::Windows, |state| state.nav.explorer_hidden = true);
            assert!(titles(view_of(&hidden, &commands(), &PRODUCT).get(3)).contains(&"Show explorer".to_owned()));
            assert!(titles(view_of(&plain(), &commands(), &PRODUCT).get(3)).contains(&"Hide explorer".to_owned()));
        }

        #[test]
        fn disables_an_entry_whose_command_is_not_registered_or_not_offered() {
            let without: Vec<Command> = commands().into_iter().filter(|each| each.id != "playground.open").collect();
            let menus = view_of(&with_settings(&json!({ "datardo.window.zoom": 200 })), &without, &REPOSITORY);
            assert_eq!(field(find(&menus, "Zoom in"), "enabled"), json!(false));
            assert_eq!(field(find(&menus, "New playground"), "enabled"), json!(false));
            let mut with = without;
            with.push(command("playground.open", "New playground", None));
            assert_eq!(field(find(&view_of(&plain(), &with, &REPOSITORY), "New playground"), "enabled"), json!(true));
        }

        #[test]
        fn marks_the_theme_in_use_in_view_theme() {
            let menus = view_of(&with_settings(&json!({ "datardo.window.theme": "light" })), &commands(), &REPOSITORY);
            assert_eq!(field(find(&menus, "Light"), "checked"), json!(true));
            assert_eq!(field(find(&menus, "Dark"), "checked"), json!(false));
            assert_eq!(
                field(find(&menus, "Follow the system"), "intent"),
                to_json(&command_intent("window.theme:system", Some(Place::AppMenu)))
            );
        }

        #[test]
        fn while_a_dialog_is_open_keeps_enabled_only_the_entries_of_datardo_edit_and_window() {
            let state = state_with(Platform::Windows, |state| {
                state.runner.dialogs = vec![OpenDialog::Question {
                    id: QuestionId::from("d1"),
                    feature: FeatureId::from("connection.add"),
                    question: Question {
                        title: "Add".to_owned(),
                        text: None,
                        button: "Add".to_owned(),
                        fields: vec![],
                        element: None,
                        about: None,
                        key: None,
                    },
                }];
            });
            let menus = view_of(&state, &commands(), &REPOSITORY);
            assert_eq!(field(find(&menus, "About Datardo"), "enabled"), json!(true));
            assert_eq!(field(find(&menus, "Zoom in"), "enabled"), json!(false));
            assert_eq!(field(find(&menus, "Documentation"), "enabled"), json!(false));
        }

        #[test]
        fn opens_documentation_and_report_an_issue_in_the_browser_and_has_no_help_entries_without_a_repository() {
            let menus = view_of(&plain(), &commands(), &REPOSITORY);
            assert_eq!(
                field(find(&menus, "Report an issue"), "intent")["args"],
                json!({ "address": "https://github.com/riccardoflp/datardo/issues" })
            );
            let none = Product { repository: None };
            assert!(titles(view_of(&plain(), &commands(), &none).get(6)).is_empty());
        }

        #[test]
        fn reads_exit_full_screen_while_in_full_screen() {
            let state = state_with(Platform::Windows, |state| state.window.full_screen = true);
            assert!(find(&view_of(&state, &commands(), &PRODUCT), "Exit full screen").is_some());
        }

        #[test]
        fn turns_a_command_into_the_intent_of_its_feature_with_its_variant_as_arguments() {
            assert_eq!(
                to_json(&command_intent("window.zoom:in", Some(Place::AppMenu))),
                json!({ "feature": "window.zoom", "target": { "kind": "app" }, "place": "app-menu", "args": "in" })
            );
            assert_eq!(
                to_json(&command_intent("window.quit", None)),
                json!({ "feature": "window.quit", "target": { "kind": "app" } })
            );
        }
    }
}
