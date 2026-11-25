//! Ported from `src/features/connection/color-from-compass.ts`
//! Feature: connection.color-from-compass — the color of a connection in a file turned into one of Datardo's eleven
//! presets, or kept as a custom color in Datardo's and Mongoster's own formats, and a color turned back into Compass's
//! codes.

use super::color_presets::nearest_preset;
use datardo_shared::color::{ConnectionColor, PresetColor, color_of_text};
use datardo_shared::json::Json;
use datardo_shared::text_units::js_trim;

/// Compass's codes (`use-connection-color.ts`): Green, Teal, Blue, Iris, Purple, Red, Pink, Orange, Yellow, Gray.
fn from_compass(code: &str) -> Option<PresetColor> {
    Some(match code {
        "color1" => PresetColor::Green,
        "color2" => PresetColor::Teal,
        "color3" => PresetColor::Blue,
        "color4" | "iris" => PresetColor::Indigo,
        "color5" => PresetColor::Purple,
        "color6" => PresetColor::Red,
        "color7" => PresetColor::Pink,
        "color8" => PresetColor::Orange,
        "color9" => PresetColor::Yellow,
        "color10" => PresetColor::Gray,
        _ => return None,
    })
}

/// Compass's code of each preset; brown, which Compass lacks, is its orange.
fn to_compass(preset: PresetColor) -> &'static str {
    match preset {
        PresetColor::Red => "color6",
        PresetColor::Orange | PresetColor::Brown => "color8",
        PresetColor::Yellow => "color9",
        PresetColor::Green => "color1",
        PresetColor::Blue => "color3",
        PresetColor::Purple => "color5",
        PresetColor::Pink => "color7",
        PresetColor::Teal => "color2",
        PresetColor::Indigo => "color4",
        PresetColor::Gray => "color10",
    }
}

/// Whether a custom color is kept as it is, or turned into its nearest preset.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeepCustom {
    /// Datardo's and Mongoster's formats.
    KeepCustom,
    /// Compass's format.
    NearestPreset,
}

/// Feature: connection.color-from-compass — a preset from its name, a Compass code or name, any case; a hex color kept
/// as a custom color with [`KeepCustom::KeepCustom`] (Datardo's and Mongoster's formats), or its nearest preset
/// otherwise (older Compass wrote hex colors); `None` for anything else, or for what is not a string.
#[must_use]
pub fn color_from(value: Option<&Json>, keep_custom: KeepCustom) -> Option<ConnectionColor> {
    let text = js_trim(value?.as_str()?).to_lowercase();
    if let Some(code) = from_compass(&text) {
        return Some(ConnectionColor::Preset(code));
    }
    let color = color_of_text(&text)?;
    if matches!(color, ConnectionColor::Preset(_)) || keep_custom == KeepCustom::KeepCustom {
        return Some(color);
    }
    Some(ConnectionColor::Preset(nearest_preset(&color)))
}

/// Feature: connection.color-from-compass — Compass's code of a color: a custom color's is its nearest preset's.
#[must_use]
pub fn compass_color(color: &ConnectionColor) -> &'static str {
    to_compass(nearest_preset(color))
}

#[cfg(test)]
mod connection_color_from_compass {
    use super::*;
    use datardo_shared::color::PRESET_COLORS;
    use serde_json::json;

    fn nearest(value: Json) -> Option<String> {
        color_from(Some(&value), KeepCustom::NearestPreset).map(|color| color.as_str().to_owned())
    }

    fn color(text: &str) -> ConnectionColor {
        color_from(Some(&json!(text)), KeepCustom::KeepCustom).unwrap_or(ConnectionColor::Preset(PresetColor::Blue))
    }

    #[test]
    fn turns_names_codes_and_hex_colors_into_the_eleven_presets() {
        let cases = [
            ("color3", "blue"),
            ("color2", "teal"),
            ("iris", "indigo"),
            ("color7", "pink"),
            ("color10", "gray"),
            (" Blue ", "blue"),
            ("#ff0000", "red"),
            ("#00f", "blue"),
            ("ffa500", "orange"),
            ("#808080", "gray"),
        ];
        for (text, preset) in cases {
            assert_eq!(nearest(json!(text)).as_deref(), Some(preset), "{text}");
        }
        assert_eq!(nearest(json!("#xyz")), None);
        assert_eq!(nearest(json!(3)), None);
        assert_eq!(nearest(json!("constructor")), None);
    }

    #[test]
    fn keeps_a_custom_color_in_the_formats_of_datardo_and_mongoster() {
        let kept =
            |text: &str| color_from(Some(&json!(text)), KeepCustom::KeepCustom).map(|color| color.as_str().to_owned());
        assert_eq!(kept("#12ABEF").as_deref(), Some("#12abef"));
        assert_eq!(kept("color4").as_deref(), Some("indigo"));
    }

    #[test]
    fn writes_the_codes_of_compass_brown_as_orange_and_a_custom_color_as_its_nearest_preset() {
        assert_eq!(compass_color(&ConnectionColor::Preset(PresetColor::Teal)), "color2");
        assert_eq!(compass_color(&ConnectionColor::Preset(PresetColor::Brown)), "color8");
        assert_eq!(compass_color(&color("#12abef")), "color3");
        assert_eq!(compass_color(&color("#5c6bc0")), "color4");
        let codes: Vec<&str> =
            PRESET_COLORS.into_iter().map(|each| compass_color(&ConnectionColor::Preset(each))).collect();
        assert_eq!(
            codes,
            [
                "color6", "color8", "color9", "color1", "color3", "color5", "color7", "color2", "color4", "color8",
                "color10"
            ]
        );
    }

    #[test]
    fn reads_back_every_preset_written_to_compass_as_itself_and_brown_as_orange() {
        for preset in PRESET_COLORS {
            let back = nearest(json!(compass_color(&ConnectionColor::Preset(preset))));
            let expected = if preset == PresetColor::Brown { "orange" } else { preset.name() };
            assert_eq!(back.as_deref(), Some(expected));
        }
    }
}
