//! Ported from `src/features/tab/text.ts`
//! The text of the interface of the tab area, word for word as its cards write it (R10.1).

/// The texts of `strip`.
pub mod strip {
    use datardo_shared::text_units::js_number_text;

    /// *Tabs*
    pub const LABEL: &str = "Tabs";

    /// *All tabs*
    pub const ALL_TABS: &str = "All tabs";

    /// `Close ${title}`
    #[must_use]
    pub fn close(title: &str) -> String {
        format!("Close {title}")
    }

    /// *unsaved changes*
    pub const UNSAVED: &str = "unsaved changes";

    /// `${String(count)} ${count === 1 ? 'tab' : 'tabs'}`
    #[must_use]
    pub fn tabs_count(count: f64) -> String {
        format!("{} {}", js_number_text(count), if count == 1.0 { "tab" } else { "tabs" })
    }

    /// `${name}, ${String(count)} ${count === 1 ? 'tab' : 'tabs'}`
    #[must_use]
    pub fn collapsed_label(name: &str, count: f64) -> String {
        format!("{name}, {} {}", js_number_text(count), if count == 1.0 { "tab" } else { "tabs" })
    }

    /// The state a group's dot says.
    pub mod states {
        /// *connected*
        pub const FILLED: &str = "connected";

        /// *not connected*
        pub const RING: &str = "not connected";

        /// *failed*
        pub const ERROR: &str = "failed";
    }
}

/// The texts of `kinds`.
pub mod kinds {
    /// *app tab*
    pub const APP: &str = "app tab";

    /// *collection tab*
    pub const COLLECTION: &str = "collection tab";

    /// *document tab*
    pub const DOCUMENT: &str = "document tab";

    /// *keys tab*
    pub const KEYS: &str = "keys tab";

    /// *key tab*
    pub const KEY: &str = "key tab";

    /// *page tab*
    pub const PAGE: &str = "page tab";

    /// *playground tab*
    pub const PLAYGROUND: &str = "playground tab";

    /// *console tab*
    pub const CONSOLE: &str = "console tab";
}

/// The texts of `titles`.
pub mod titles {
    use datardo_shared::text_units::js_number_text;

    /// *Keys*
    pub const KEYS: &str = "Keys";

    /// *Console*
    pub const CONSOLE: &str = "Console";

    /// `Playground ${String(number)}`
    #[must_use]
    pub fn playground(number: f64) -> String {
        format!("Playground {}", js_number_text(number))
    }

    /// *New connection*
    pub const NEW_CONNECTION: &str = "New connection";

    /// `Edit ${name}`
    #[must_use]
    pub fn edit_connection(name: &str) -> String {
        format!("Edit {name}")
    }
}

/// The texts of `menu`.
pub mod menu {
    /// `Menu of ${title}`
    #[must_use]
    pub fn label(title: &str) -> String {
        format!("Menu of {title}")
    }

    /// *Close*
    pub const CLOSE: &str = "Close";

    /// *Close others*
    pub const CLOSE_OTHERS: &str = "Close others";

    /// `Close tabs of ${connection}`
    #[must_use]
    pub fn close_tabs_of(connection: &str) -> String {
        format!("Close tabs of {connection}")
    }

    /// *Close all*
    pub const CLOSE_ALL: &str = "Close all";

    /// *Reopen closed tab*
    pub const REOPEN: &str = "Reopen closed tab";

    /// *Pin*
    pub const PIN: &str = "Pin";

    /// *Unpin*
    pub const UNPIN: &str = "Unpin";

    /// *Copy path*
    pub const COPY_PATH: &str = "Copy path";

    /// *Open on another connection…*
    pub const OPEN_ON_ANOTHER: &str = "Open on another connection…";

    /// *Save as…*
    pub const SAVE_AS: &str = "Save as…";

    /// *Collapse group*
    pub const COLLAPSE_GROUP: &str = "Collapse group";

    /// *Expand group*
    pub const EXPAND_GROUP: &str = "Expand group";
}

/// The texts of `plans`.
pub mod plans {
    /// *Open tab*
    pub const OPEN: &str = "Open tab";

    /// *Make tab active*
    pub const ACTIVATE: &str = "Make tab active";

    /// *Close tab*
    pub const CLOSE: &str = "Close tab";

    /// *Close other tabs*
    pub const CLOSE_OTHERS: &str = "Close other tabs";

    /// `Close tabs of ${connection}`
    #[must_use]
    pub fn close_tabs_of(connection: &str) -> String {
        format!("Close tabs of {connection}")
    }

    /// *Close all tabs*
    pub const CLOSE_ALL: &str = "Close all tabs";

    /// *Reopen closed tab*
    pub const REOPEN: &str = "Reopen closed tab";

    /// *Move tab*
    pub const MOVE: &str = "Move tab";

    /// *Collapse group*
    pub const COLLAPSE: &str = "Collapse group";

    /// *Expand group*
    pub const EXPAND: &str = "Expand group";

    /// *Restore tabs*
    pub const RESTORE: &str = "Restore tabs";
}

/// The texts of `steps`.
pub mod steps {
    use datardo_shared::text_units::js_number_text;

    /// `open the tab ${name}`
    #[must_use]
    pub fn open(name: &str) -> String {
        format!("open the tab {name}")
    }

    /// `make the tab ${name} active`
    #[must_use]
    pub fn activate(name: &str) -> String {
        format!("make the tab {name} active")
    }

    /// `remember ${name} as a recent place`
    #[must_use]
    pub fn remember_place(name: &str) -> String {
        format!("remember {name} as a recent place")
    }

    /// `close the tab ${name}`
    #[must_use]
    pub fn close(name: &str) -> String {
        format!("close the tab {name}")
    }

    /// `save the tab ${name}`
    #[must_use]
    pub fn save(name: &str) -> String {
        format!("save the tab {name}")
    }

    /// `move the tab ${name} to place ${String(place)}`
    #[must_use]
    pub fn move_(name: &str, place: f64) -> String {
        format!("move the tab {name} to place {}", js_number_text(place))
    }

    /// `collapse the group of ${connection}`
    #[must_use]
    pub fn collapse(connection: &str) -> String {
        format!("collapse the group of {connection}")
    }

    /// `expand the group of ${connection}`
    #[must_use]
    pub fn expand(connection: &str) -> String {
        format!("expand the group of {connection}")
    }

    /// *save the open tabs*
    pub const SAVE_SESSION: &str = "save the open tabs";

    /// *open the saved tabs*
    pub const OPEN_SAVED: &str = "open the saved tabs";

    /// `keep the unsaved changes of ${name}`
    #[must_use]
    pub fn keep_draft(name: &str) -> String {
        format!("keep the unsaved changes of {name}")
    }

    /// `forget the draft of ${name}`
    #[must_use]
    pub fn drop_draft(name: &str) -> String {
        format!("forget the draft of {name}")
    }

    /// `${name} of ${connection}`
    #[must_use]
    pub fn of(name: &str, connection: &str) -> String {
        format!("{name} of {connection}")
    }
}

/// The texts of `question`.
pub mod question {
    /// `Do you want to save the changes you made to ${title}?`
    #[must_use]
    pub fn title(title: &str) -> String {
        format!("Do you want to save the changes you made to {title}?")
    }

    /// *Your changes will be lost if you don't save them.*
    pub const LINE: &str = "Your changes will be lost if you don't save them.";

    /// *Changes*
    pub const FIELD: &str = "Changes";

    /// *Save*
    pub const SAVE: &str = "Save";

    /// *Don't save*
    pub const DONT_SAVE: &str = "Don't save";

    /// *Close*
    pub const BUTTON: &str = "Close";
}

/// The texts of `refusals`.
pub mod refusals {
    /// *That connection no longer exists.*
    pub const NO_CONNECTION: &str = "That connection no longer exists.";
}

/// The texts of `commands`.
pub mod commands {
    use datardo_shared::text_units::js_number_text;

    /// *Next tab*
    pub const NEXT: &str = "Next tab";

    /// *Previous tab*
    pub const PREVIOUS: &str = "Previous tab";

    /// `Go to tab ${String(number)}`
    #[must_use]
    pub fn go_to(number: f64) -> String {
        format!("Go to tab {}", js_number_text(number))
    }

    /// *Go to last tab*
    pub const LAST: &str = "Go to last tab";

    /// *Close tab*
    pub const CLOSE: &str = "Close tab";

    /// *Close other tabs*
    pub const CLOSE_OTHERS: &str = "Close other tabs";

    /// *Close tabs of this connection*
    pub const CLOSE_CONNECTION: &str = "Close tabs of this connection";

    /// *Close all tabs*
    pub const CLOSE_ALL: &str = "Close all tabs";

    /// *Reopen closed tab*
    pub const REOPEN: &str = "Reopen closed tab";

    /// *Move tab left*
    pub const MOVE_LEFT: &str = "Move tab left";

    /// *Move tab right*
    pub const MOVE_RIGHT: &str = "Move tab right";

    /// *Collapse group*
    pub const COLLAPSE_GROUP: &str = "Collapse group";
}
