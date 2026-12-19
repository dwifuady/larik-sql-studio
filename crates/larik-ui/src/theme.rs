#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::{App, Hsla, Window};
use larik_core::ThemePreference;
#[cfg(test)]
use studio_shell::theme::studio_highlight_theme;
pub use studio_shell::theme::{ArcSpaceTheme, StudioPalette, parse_hex_color_or};
use studio_shell::theme::{StudioThemeConfig, apply_studio_theme};

pub const LARIK_THEME_CONFIG: StudioThemeConfig = StudioThemeConfig {
    mono_font_size: 13.5,
    dark_property_color: "#E2E4EC",
    light_property_color: "#262626",
    dark_theme_name: "Larik Dark",
    light_theme_name: "Larik Light",
};

#[cfg(test)]
pub fn larik_highlight_theme(mode: ThemePreference) -> Arc<HighlightTheme> {
    studio_highlight_theme(mode, &LARIK_THEME_CONFIG)
}

pub fn apply_larik_theme(mode: ThemePreference, window: Option<&mut Window>, cx: &mut App) {
    apply_studio_theme(mode, &LARIK_THEME_CONFIG, window, cx);
}

pub fn parse_hex_color(hex: &str) -> Hsla {
    parse_hex_color_or(hex, 0x2FD3A0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_highlight_themes_deserialize() {
        let dark = larik_highlight_theme(ThemePreference::Dark);
        assert_eq!(dark.name, "Larik Dark");
        let dark_bg = dark.style.editor_background.expect("dark editor bg");
        assert_eq!(
            dark_bg.a, 0.0,
            "dark editor bg must be transparent for Mica"
        );
        assert!(dark.style.syntax.keyword.is_some());

        let light = larik_highlight_theme(ThemePreference::Light);
        assert_eq!(light.name, "Larik Light");
        let light_bg = light.style.editor_background.expect("light editor bg");
        assert_eq!(
            light_bg.a, 0.0,
            "light editor bg must be transparent for Mica"
        );
        assert!(light.style.syntax.keyword.is_some());
    }
}
