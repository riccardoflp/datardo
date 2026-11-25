//! Ported from `src/features/connection/parts/color-text.ts`
//! The text of the colors, wherever something is colored: the names of the presets, the items of the lists of
//! `connection.set-color`, `tree.set-database-color` and `tree.set-collection-color`, and the dialog **Choose a
//! color** (`connection.custom-color`). The cards' words, word for word (R10.1).

use datardo_shared::color::PresetColor;

/// The name of a preset, as every list shows it.
#[must_use]
pub fn preset_label(color: PresetColor) -> &'static str {
    match color {
        PresetColor::Red => "Red",
        PresetColor::Orange => "Orange",
        PresetColor::Yellow => "Yellow",
        PresetColor::Green => "Green",
        PresetColor::Blue => "Blue",
        PresetColor::Purple => "Purple",
        PresetColor::Pink => "Pink",
        PresetColor::Teal => "Teal",
        PresetColor::Indigo => "Indigo",
        PresetColor::Brown => "Brown",
        PresetColor::Gray => "Gray",
    }
}

/// The items and descriptions of the lists of colors (`colorText` of the TypeScript core).
#[allow(clippy::module_inception)]
pub mod color_text {
    /// **None**.
    pub const NONE: &str = "None";
    /// **Custom color…**.
    pub const CUSTOM: &str = "Custom color…";
    /// The description of the current choice.
    pub const CURRENT: &str = "current";
    /// The connection's or the database's color, or **none**, as the description of what is followed.
    pub const NO_COLOR: &str = "none";
    /// What a collection or a database follows.
    pub const CONNECTIONS_COLOR: &str = "Connection's color";
    /// What a collection follows.
    pub const DATABASES_COLOR: &str = "Database's color";
    /// **None** of a collection.
    pub const COLLECTION_NONE: &str = "Plain, even in a colored database";
    /// **None** of a database.
    pub const DATABASE_NONE: &str = "No color of its own";
    /// The button of the list.
    pub const PICK: &str = "Choose";

    /// A description that also says the item is the current choice: `#1e90ff · current`.
    #[must_use]
    pub fn and_current(description: &str) -> String {
        format!("{description} · current")
    }

    /// What an item of **Import connections** says of the colors of databases a connection brings.
    #[must_use]
    pub fn database_colors(count: usize) -> String {
        format!("{count} database {}", if count == 1 { "color" } else { "colors" })
    }

    /// What an item of **Import connections** says of the colors of collections a connection brings.
    #[must_use]
    pub fn collection_colors(count: usize) -> String {
        format!("{count} collection {}", if count == 1 { "color" } else { "colors" })
    }
}

/// The dialog **Choose a color**.
pub mod custom_color_text {
    /// Its title.
    pub const TITLE: &str = "Choose a color";
    /// Its picker.
    pub const PICKER: &str = "Color picker";
    /// Its field.
    pub const FIELD: &str = "Color";
    /// What its field shows while empty.
    pub const PLACEHOLDER: &str = "#rrggbb";
    /// What it says of a text that is no color.
    pub const INVALID: &str = "Enter a color as #rrggbb";
    /// The presets.
    pub const SWATCHES: &str = "Presets";
    /// The preview.
    pub const PREVIEW: &str = "Preview";
    /// The tab of the preview.
    pub const PREVIEW_TAB: &str = "Tab";
    /// **Cancel**.
    pub const CANCEL: &str = "Cancel";
    /// **Apply**.
    pub const APPLY: &str = "Apply";
    /// Whose color the form's dialog chooses while the connection has no name yet.
    pub const NEW_CONNECTION: &str = "the new connection";

    /// Its line.
    #[must_use]
    pub fn line(name: &str) -> String {
        format!("Color of {name}")
    }
}

/// How many colors of databases and of collections a connection brings: **1 database color**, **2 collection colors**.
#[must_use]
pub fn color_counts_of(databases: usize, collections: usize) -> Vec<String> {
    let mut counts = Vec::new();
    if databases != 0 {
        counts.push(color_text::database_colors(databases));
    }
    if collections != 0 {
        counts.push(color_text::collection_colors(collections));
    }
    counts
}
