//! Themes: the whole palette, not a light/dark switch.
//!
//! Ported from the webview build's `themes.ts`, where colours were CSS custom
//! properties on `<html>`. Here they are plain `u32` values (`0xRRGGBB`) that
//! the view hands to `rgb()`, so nothing in the app has to know a theme exists:
//! a palette is data, and every surface reads its colours from it.

/// Chrome colours, one per surface role. The names match the CSS variables the
/// webview build used, so the two implementations stay comparable line for
/// line while both exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub bg: u32,
    pub panel: u32,
    pub panel2: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub selection: u32,
    pub error: u32,
    pub warn: u32,
    pub tooltip_bg: u32,
    pub tooltip_border: u32,
}

/// Editor colours. A theme paints the syntax too: a palette that only recolours
/// the chrome around hard-coded syntax reads as a skin, not a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxColors {
    pub keyword: u32,
    pub comment: u32,
    pub string: u32,
    pub type_name: u32,
    pub atom: u32,
    pub number: u32,
    pub meta: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    /// Whether the window should be treated as a dark surface by the platform.
    ///
    /// Read by the theme picker and by the native-appearance switch that lands
    /// with lane 5; the palette itself is already complete without it.
    #[allow(dead_code)]
    pub dark: bool,
    /// Take the accent from the desktop session rather than `tokens.accent`.
    pub system_accent: bool,
    pub tokens: ThemeTokens,
    pub syntax: SyntaxColors,
}

pub use crate::themes_data::THEMES;

/// Fallback for an id that no longer exists — an old `system` choice, a palette
/// dropped in a later version. A window must never end up unpainted.
pub fn default_theme() -> &'static Theme {
    THEMES
        .iter()
        .find(|theme| theme.id == "default-dark")
        .unwrap_or(&THEMES[0])
}

pub fn by_id(id: &str) -> &'static Theme {
    THEMES
        .iter()
        .find(|theme| theme.id == id)
        .unwrap_or_else(default_theme)
}

/// The desktop's accent, borrowed by the two default palettes only. Named
/// themes bring their own colour or they stop looking like the theme they are.
pub fn apply_system_accent(theme: &Theme, accent: Option<u32>) -> ThemeTokens {
    let mut tokens = theme.tokens;
    if theme.system_accent {
        if let Some(accent) = accent {
            tokens.accent = accent;
        }
    }
    tokens
}
