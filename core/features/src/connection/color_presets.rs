//! Ported from `src/features/connection/color-presets.ts`
//! Feature: connection.color-presets — the eleven colors offered wherever something is colored, a color of the user's
//! own as `#rrggbb`, how a color read from a text is told, and the preset nearest to a custom color, which a Compass
//! file needs. A preset is drawn with its token of the theme in use, `--color-connection-<name>`; a custom color as it
//! is, in both themes.

use datardo_shared::color::{ConnectionColor, HexColor, PresetColor, color_of_value};
use datardo_shared::json::Json;

pub use datardo_shared::color::PRESET_COLORS;

/// The hue of each preset but gray, brown and indigo, which the nearest preset tells apart otherwise.
const HUES: [(PresetColor, f64); 8] = [
    (PresetColor::Red, 0.0),
    (PresetColor::Orange, 30.0),
    (PresetColor::Yellow, 55.0),
    (PresetColor::Green, 125.0),
    (PresetColor::Teal, 170.0),
    (PresetColor::Blue, 215.0),
    (PresetColor::Purple, 280.0),
    (PresetColor::Pink, 330.0),
];

/// The difference between the largest and the smallest channel under which a color is gray.
const GRAY_UNDER: f64 = 0.12;

/// The largest channel under which a color of a hue from 10° to 45° is brown.
const BROWN_UNDER: f64 = 0.65;

/// The largest channel under which a blue of a hue of 220° or more is indigo.
const INDIGO_UNDER: f64 = 0.8;

/// Feature: connection.color-presets — a color read from a field, a file or a setting: a preset by its name, any case,
/// spaces around; `#rrggbb` and `#rgb`, with or without `#`, as `#rrggbb` in lower case; otherwise none.
#[must_use]
pub fn read_color(value: &Json) -> Option<ConnectionColor> {
    color_of_value(value)
}

fn channels_of(color: &HexColor) -> (f64, f64, f64) {
    let channel = |at: usize| {
        color.as_str().get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()).map_or(0.0, f64::from) / 255.0
    };
    (channel(1), channel(3), channel(5))
}

fn hue_of(red: f64, green: f64, blue: f64) -> f64 {
    let max = red.max(green).max(blue);
    let spread = max - red.min(green).min(blue);
    #[allow(clippy::float_cmp)]
    let sixth = if max == red {
        ((green - blue) / spread) % 6.0
    } else if max == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    (sixth * 60.0 + 360.0) % 360.0
}

fn nearest_hue(hue: f64) -> PresetColor {
    let distance = |preset_hue: f64| {
        let apart = (hue - preset_hue).abs();
        apart.min(360.0 - apart)
    };
    let mut best = HUES[0];
    for each in HUES.into_iter().skip(1) {
        if distance(each.1) < distance(best.1) {
            best = each;
        }
    }
    best.0
}

/// Feature: connection.color-presets — the preset nearest to a color: a preset is itself; a custom color with almost
/// no saturation is gray, a dark orange brown, a deep blue indigo, and otherwise the preset of the nearest hue.
#[must_use]
pub fn nearest_preset(color: &ConnectionColor) -> PresetColor {
    let hex = match color {
        ConnectionColor::Preset(preset) => return *preset,
        ConnectionColor::Custom(hex) => hex,
    };
    let (red, green, blue) = channels_of(hex);
    let max = red.max(green).max(blue);
    if max - red.min(green).min(blue) < GRAY_UNDER {
        return PresetColor::Gray;
    }
    let hue = hue_of(red, green, blue);
    if max < BROWN_UNDER && (10.0..=45.0).contains(&hue) {
        return PresetColor::Brown;
    }
    let nearest = nearest_hue(hue);
    if nearest == PresetColor::Blue && hue >= 220.0 && max < INDIGO_UNDER { PresetColor::Indigo } else { nearest }
}

/// Feature: connection.color-presets — the name a color is shown with: **Pink**, or a custom color as it is kept.
#[must_use]
pub fn color_label(color: &ConnectionColor) -> String {
    match color {
        ConnectionColor::Preset(preset) => {
            let name = preset.name();
            let mut characters = name.chars();
            characters
                .next()
                .map_or_else(String::new, |first| format!("{}{}", first.to_uppercase(), characters.as_str()))
        }
        ConnectionColor::Custom(hex) => hex.as_str().to_owned(),
    }
}

#[cfg(test)]
mod connection_color_presets {
    use super::*;
    use crate::connection::testing::from_json;
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn read(value: Json) -> Option<String> {
        read_color(&value).map(|color| to_json(&color).as_str().unwrap_or("").to_owned())
    }

    #[test]
    fn has_the_eleven_presets_in_their_order() {
        let names: Vec<&str> = PRESET_COLORS.iter().map(|preset| preset.name()).collect();
        assert_eq!(
            names,
            ["red", "orange", "yellow", "green", "blue", "purple", "pink", "teal", "indigo", "brown", "gray"]
        );
    }

    #[test]
    fn reads_a_color_from_a_text_as_the_examples_say() {
        assert_eq!(read(json!(" Teal ")).as_deref(), Some("teal"));
        assert_eq!(read(json!("#1E90FF")).as_deref(), Some("#1e90ff"));
        assert_eq!(read(json!("abc")).as_deref(), Some("#aabbcc"));
        assert_eq!(read(json!("#12345")), None);
        assert_eq!(read(json!("chartreuse")), None);
        assert_eq!(read(json!(7)), None);
    }

    #[test]
    fn gives_the_nearest_preset_of_each_example() {
        let examples = [
            ("#ff0000", "red"),
            ("#ffa500", "orange"),
            ("#20b2aa", "teal"),
            ("#1e90ff", "blue"),
            ("#5c6bc0", "indigo"),
            ("#4b0082", "purple"),
            ("#ff69b4", "pink"),
            ("#8b4513", "brown"),
            ("#808080", "gray"),
            ("#12abef", "blue"),
        ];
        for (color, preset) in examples {
            let color: ConnectionColor = from_json(json!(color));
            assert_eq!(nearest_preset(&color).name(), preset, "{color:?}");
        }
        let pink: ConnectionColor = from_json(json!("pink"));
        assert_eq!(nearest_preset(&pink).name(), "pink");
    }

    #[test]
    fn labels_a_preset_by_its_name_and_a_custom_color_as_it_is_kept() {
        assert_eq!(color_label(&from_json(json!("pink"))), "Pink");
        assert_eq!(color_label(&from_json(json!("#12abef"))), "#12abef");
    }
}
