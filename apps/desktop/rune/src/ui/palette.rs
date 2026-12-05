use std::sync::LazyLock;

use rune::{color::hex, Color};
use serde_json::Value;

const PALETTE: &str =
    include_str!("../../../../../packages/design-tokens/src/opencode-palette.json");

static PAINT: LazyLock<[Paint; 2]> = LazyLock::new(|| {
    let colors: Value = serde_json::from_str(PALETTE).expect("valid shared LiSCA palette");
    [
        Paint::from_palette(&colors, false),
        Paint::from_palette(&colors, true),
    ]
});

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub card: Color,
    pub layer: Color,
    pub card_border: Color,
    pub control_track: Color,
    pub selected_surface: Color,
    pub selected_tile_surface: Color,
    pub separator: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub success: Color,
}

/// Paint roles shared by native controls and the instrument shell.
#[derive(Clone, Copy)]
pub struct Paint {
    pub t: Palette,
    pub accent: Color,
    pub primary_action: Color,
    pub primary_action_foreground: Color,
    pub primary_action_hover: Color,
    pub focus: Color,
    pub dark: bool,
}

impl Paint {
    pub fn for_theme(dark: bool) -> Self {
        PAINT[usize::from(dark)]
    }

    fn from_palette(colors: &Value, dark: bool) -> Self {
        let scheme = &colors[if dark { "dark" } else { "light" }];
        let color = |key| rgb(scheme, key);
        Self {
            t: Palette {
                bg: color("deep"),
                card: color("base"),
                layer: color("layer"),
                card_border: color("border"),
                control_track: color("control"),
                selected_surface: color("selectedSurface"),
                selected_tile_surface: color("selectedTileSurface"),
                separator: color("border"),
                text: color("text"),
                text_secondary: color("mutedText"),
                success: color("success"),
            },
            accent: rgb(colors, "accent"),
            primary_action: color("primaryAction"),
            primary_action_foreground: rgb(colors, "primaryActionForeground"),
            primary_action_hover: color("primaryActionHover"),
            focus: color("focus"),
            dark,
        }
    }
}

fn rgb(colors: &Value, key: &str) -> Color {
    colors[key]
        .as_str()
        .and_then(hex)
        .unwrap_or_else(|| panic!("LiSCA palette role {key} must be a valid sRGB color"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instrument_paint_uses_shared_gui_roles_in_both_schemes() {
        let light = Paint::for_theme(false);
        let dark = Paint::for_theme(true);
        for (paint, base, deep, text, focus, primary, selected, selected_tile) in [
            (
                light, "#ffffff", "#fafafa", "#161616", "#3b5cf6", "#242424", "#f2f2f2", "#eeeeee",
            ),
            (
                dark, "#161616", "#080808", "#fafafa", "#a2bcff", "#5c5c5c", "#2e2e2e", "#3a3a3a",
            ),
        ] {
            assert_eq!(paint.t.card, hex(base).unwrap());
            assert_eq!(paint.t.bg, hex(deep).unwrap());
            assert_eq!(paint.t.text, hex(text).unwrap());
            assert_eq!(paint.focus, hex(focus).unwrap());
            assert_eq!(paint.accent, hex("#3b5cf6").unwrap());
            assert_eq!(paint.primary_action, hex(primary).unwrap());
            assert_eq!(paint.primary_action_foreground, Color::WHITE);
            assert_eq!(paint.t.selected_surface, hex(selected).unwrap());
            assert_eq!(paint.t.selected_tile_surface, hex(selected_tile).unwrap());
            assert_ne!(paint.t.selected_tile_surface, paint.t.layer);
            assert!(contrast(paint.primary_action, paint.primary_action_foreground) >= 4.5);
            assert!(contrast(paint.primary_action_hover, paint.primary_action_foreground) >= 4.5);
            assert!(contrast(paint.t.selected_surface, paint.t.text) >= 4.5);
            assert!(contrast(paint.t.selected_tile_surface, paint.t.text_secondary) >= 4.5);
            assert!(contrast(paint.focus, paint.t.selected_surface) >= 3.0);
            assert!(contrast(paint.focus, paint.t.selected_tile_surface) >= 3.0);
        }
    }

    fn contrast(a: Color, b: Color) -> f32 {
        // Rune colors use linear sRGB channels.
        let luma = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (a, b) = (luma(a) + 0.05, luma(b) + 0.05);
        a.max(b) / a.min(b)
    }
}
