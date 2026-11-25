//! Identifiers. Each is written whole where it is used (`"document.delete"`, `"document.delete/read-only"`), never
//! built from parts, so that the checks and a search find it (AGENTS.md).

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// The identifier as text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{:?}", self.0)
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }
    };
}

identifier!(
    /// The identifier of a feature: `document.delete`.
    FeatureId
);
identifier!(
    /// The code of a refusal: `document.delete/read-only`.
    RefusalCode
);
identifier!(
    /// The identifier of a saved connection.
    ConnectionId
);
identifier!(
    /// The identifier of a tab.
    TabId
);
identifier!(
    /// The identifier of an item of work in progress.
    WorkId
);
identifier!(
    /// The identifier of a question the runner opened in the window.
    QuestionId
);

/// Where a control that starts a feature is (feature-contract.md, "Places").
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum Place {
    TopBar,
    Rail,
    ConnectionIsland,
    ConnectionSwitcher,
    Tree,
    TreeMenu,
    TabStrip,
    TabMenu,
    ScopeBar,
    SectionBar,
    Inspector,
    StatusLine,
    Home,
    Notification,
    Tray,
    AppMenu,
    Toolbar,
    QueryBar,
    Table,
    ColumnMenu,
    RowMenu,
    CellMenu,
    SelectionBar,
    List,
    ItemMenu,
    Editor,
    Form,
    Dialog,
    EmptyState,
    Paging,
    Chart,
}
