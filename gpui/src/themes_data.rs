//! The palette table: every theme the app offers, as data.
//!
//! One entry per theme, ported from the webview build's `themes.ts` so the two
//! builds paint the same colours. Ids are the persisted user choice — renaming
//! one silently moves everyone who picked it to a different palette — so they
//! are copied verbatim, and the order here is the order the gallery shows.
//!
//! No two themes share a palette, so each `Palette` const below holds exactly
//! one theme's colours. They exist anyway: the table stays a readable list of
//! seven-line entries, and a palette change shows up as a small local diff
//! instead of a reshuffle inside a nested literal.

use crate::theme::{SyntaxColors, Theme, ThemeTokens};

/// One theme's colours. `theme.rs` keeps tokens and syntax apart because the
/// view uses them for different things; here they are bundled only so a palette
/// can be declared once and referenced twice.
#[derive(Clone, Copy)]
struct Palette {
    tokens: ThemeTokens,
    syntax: SyntaxColors,
}

/// The `default-dark` palette, chrome and syntax together — no other theme uses it.
const DEFAULT_DARK: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x1b1b1e,
        panel: 0x232327,
        panel2: 0x2b2b31,
        text: 0xe7e7ea,
        muted: 0x9a9aa3,
        border: 0x3a3a42,
        accent: 0x6f9bff,
        accent_text: 0x10131a,
        selection: 0x6b5a1f,
        error: 0xff8a80,
        warn: 0xf0b35e,
        tooltip_bg: 0x383844,
        tooltip_border: 0x616173,
    },
    syntax: SyntaxColors {
        keyword: 0xc792ea,
        comment: 0x7f848e,
        string: 0x8bd49c,
        type_name: 0x82aaff,
        atom: 0xffcb6b,
        number: 0xf78c6c,
        meta: 0xe2b93d,
    },
};

/// The `default-light` palette, chrome and syntax together — no other theme uses it.
const DEFAULT_LIGHT: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0xffffff,
        panel: 0xf7f7f8,
        panel2: 0xefeff1,
        text: 0x1d1d1f,
        muted: 0x6b6b73,
        border: 0xd9d9de,
        accent: 0x2f6fed,
        accent_text: 0xffffff,
        selection: 0xffe58a,
        error: 0xb3261e,
        warn: 0xb45309,
        tooltip_bg: 0xffffff,
        tooltip_border: 0xb9b9c4,
    },
    syntax: SyntaxColors {
        keyword: 0xa626a4,
        comment: 0x8a8a94,
        string: 0x1f7a4d,
        type_name: 0x2f6fed,
        atom: 0xb45309,
        number: 0xb45309,
        meta: 0x8a5a00,
    },
};

/// The `one-dark` palette, chrome and syntax together — no other theme uses it.
const ONE_DARK: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x282c34,
        panel: 0x21252b,
        panel2: 0x2c313a,
        text: 0xabb2bf,
        muted: 0x7f848e,
        border: 0x3e4451,
        accent: 0x61afef,
        accent_text: 0x1b1f27,
        selection: 0x3e4451,
        error: 0xe06c75,
        warn: 0xd19a66,
        tooltip_bg: 0x21252b,
        tooltip_border: 0x4b5263,
    },
    syntax: SyntaxColors {
        keyword: 0xc678dd,
        comment: 0x5c6370,
        string: 0x98c379,
        type_name: 0xe5c07b,
        atom: 0xd19a66,
        number: 0xd19a66,
        meta: 0x56b6c2,
    },
};

/// The `dracula` palette, chrome and syntax together — no other theme uses it.
const DRACULA: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x282a36,
        panel: 0x21222c,
        panel2: 0x44475a,
        text: 0xf8f8f2,
        muted: 0x6272a4,
        border: 0x44475a,
        accent: 0xbd93f9,
        accent_text: 0x21222c,
        selection: 0x44475a,
        error: 0xff5555,
        warn: 0xffb86c,
        tooltip_bg: 0x21222c,
        tooltip_border: 0x6272a4,
    },
    syntax: SyntaxColors {
        keyword: 0xff79c6,
        comment: 0x6272a4,
        string: 0xf1fa8c,
        type_name: 0x8be9fd,
        atom: 0xbd93f9,
        number: 0xbd93f9,
        meta: 0x50fa7b,
    },
};

/// The `nord` palette, chrome and syntax together — no other theme uses it.
const NORD: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x2e3440,
        panel: 0x272c36,
        panel2: 0x3b4252,
        text: 0xe5e9f0,
        muted: 0x7b88a1,
        border: 0x434c5e,
        accent: 0x88c0d0,
        accent_text: 0x2e3440,
        selection: 0x434c5e,
        error: 0xbf616a,
        warn: 0xebcb8b,
        tooltip_bg: 0x3b4252,
        tooltip_border: 0x4c566a,
    },
    syntax: SyntaxColors {
        keyword: 0x81a1c1,
        comment: 0x616e88,
        string: 0xa3be8c,
        type_name: 0x8fbcbb,
        atom: 0xb48ead,
        number: 0xb48ead,
        meta: 0x5e81ac,
    },
};

/// The `gruvbox-dark` palette, chrome and syntax together — no other theme uses it.
const GRUVBOX_DARK: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x282828,
        panel: 0x1d2021,
        panel2: 0x32302f,
        text: 0xebdbb2,
        muted: 0x928374,
        border: 0x3c3836,
        accent: 0xfabd2f,
        accent_text: 0x282828,
        selection: 0x504945,
        error: 0xfb4934,
        warn: 0xfe8019,
        tooltip_bg: 0x1d2021,
        tooltip_border: 0x3c3836,
    },
    syntax: SyntaxColors {
        keyword: 0xfb4934,
        comment: 0x928374,
        string: 0xb8bb26,
        type_name: 0xfabd2f,
        atom: 0xd3869b,
        number: 0xd3869b,
        meta: 0x8ec07c,
    },
};

/// The `tokyo-night` palette, chrome and syntax together — no other theme uses it.
const TOKYO_NIGHT: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x1a1b26,
        panel: 0x16161e,
        panel2: 0x292e42,
        text: 0xc0caf5,
        muted: 0x565f89,
        border: 0x2f334d,
        accent: 0x7aa2f7,
        accent_text: 0x16161e,
        selection: 0x33467c,
        error: 0xf7768e,
        warn: 0xe0af68,
        tooltip_bg: 0x16161e,
        tooltip_border: 0x414868,
    },
    syntax: SyntaxColors {
        keyword: 0xbb9af7,
        comment: 0x565f89,
        string: 0x9ece6a,
        type_name: 0x2ac3de,
        atom: 0xff9e64,
        number: 0xff9e64,
        meta: 0x7dcfff,
    },
};

/// The `catppuccin-mocha` palette, chrome and syntax together — no other theme uses it.
const CATPPUCCIN_MOCHA: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x1e1e2e,
        panel: 0x181825,
        panel2: 0x313244,
        text: 0xcdd6f4,
        muted: 0x6c7086,
        border: 0x313244,
        accent: 0x89b4fa,
        accent_text: 0x1e1e2e,
        selection: 0x45475a,
        error: 0xf38ba8,
        warn: 0xfab387,
        tooltip_bg: 0x181825,
        tooltip_border: 0x45475a,
    },
    syntax: SyntaxColors {
        keyword: 0xcba6f7,
        comment: 0x6c7086,
        string: 0xa6e3a1,
        type_name: 0xf9e2af,
        atom: 0xfab387,
        number: 0xfab387,
        meta: 0x89dceb,
    },
};

/// The `solarized-light` palette, chrome and syntax together — no other theme uses it.
const SOLARIZED_LIGHT: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0xfdf6e3,
        panel: 0xeee8d5,
        panel2: 0xe4ddc9,
        text: 0x586e75,
        muted: 0x93a1a1,
        border: 0xded8c4,
        accent: 0x268bd2,
        accent_text: 0xffffff,
        selection: 0xdcd5bd,
        error: 0xdc322f,
        warn: 0xb58900,
        tooltip_bg: 0xfdf6e3,
        tooltip_border: 0xd3cbb7,
    },
    syntax: SyntaxColors {
        keyword: 0x859900,
        comment: 0x93a1a1,
        string: 0x2aa198,
        type_name: 0xb58900,
        atom: 0xcb4b16,
        number: 0xd33682,
        meta: 0x6c71c4,
    },
};

/// The `solarized-dark` palette, chrome and syntax together — no other theme uses it.
const SOLARIZED_DARK: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x002b36,
        panel: 0x073642,
        panel2: 0x0d4450,
        text: 0x93a1a1,
        muted: 0x657b83,
        border: 0x174956,
        accent: 0x268bd2,
        accent_text: 0xffffff,
        selection: 0x0e4a57,
        error: 0xdc322f,
        warn: 0xb58900,
        tooltip_bg: 0x073642,
        tooltip_border: 0x14505f,
    },
    syntax: SyntaxColors {
        keyword: 0x859900,
        comment: 0x586e75,
        string: 0x2aa198,
        type_name: 0xb58900,
        atom: 0xcb4b16,
        number: 0xd33682,
        meta: 0x6c71c4,
    },
};

/// The `github-light` palette, chrome and syntax together — no other theme uses it.
const GITHUB_LIGHT: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0xffffff,
        panel: 0xf6f8fa,
        panel2: 0xeaeef2,
        text: 0x1f2328,
        muted: 0x656d76,
        border: 0xd0d7de,
        accent: 0x0969da,
        accent_text: 0xffffff,
        selection: 0xddf4ff,
        error: 0xcf222e,
        warn: 0x9a6700,
        tooltip_bg: 0xffffff,
        tooltip_border: 0xd0d7de,
    },
    syntax: SyntaxColors {
        keyword: 0xcf222e,
        comment: 0x6e7781,
        string: 0x0a3069,
        type_name: 0x953800,
        atom: 0x0550ae,
        number: 0x0550ae,
        meta: 0x116329,
    },
};

/// The `monokai` palette, chrome and syntax together — no other theme uses it.
const MONOKAI: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x272822,
        panel: 0x1e1f1c,
        panel2: 0x32312b,
        text: 0xf8f8f2,
        muted: 0x75715e,
        border: 0x3e3d32,
        accent: 0xf92672,
        accent_text: 0x1a1a17,
        selection: 0x49483e,
        error: 0xf92672,
        warn: 0xfd971f,
        tooltip_bg: 0x1e1f1c,
        tooltip_border: 0x3e3d32,
    },
    syntax: SyntaxColors {
        keyword: 0xf92672,
        comment: 0x75715e,
        string: 0xe6db74,
        type_name: 0x66d9ef,
        atom: 0xae81ff,
        number: 0xae81ff,
        meta: 0xa6e22e,
    },
};

/// The `rose-pine` palette, chrome and syntax together — no other theme uses it.
const ROSE_PINE: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x191724,
        panel: 0x1f1d2e,
        panel2: 0x26233a,
        text: 0xe0def4,
        muted: 0x8e8aa8,
        border: 0x403d52,
        accent: 0xeb6f92,
        accent_text: 0x191724,
        selection: 0x403d52,
        error: 0xeb6f92,
        warn: 0xf6c177,
        tooltip_bg: 0x1f1d2e,
        tooltip_border: 0x403d52,
    },
    syntax: SyntaxColors {
        keyword: 0xc4a7e7,
        comment: 0x8e8aa8,
        string: 0xf6c177,
        type_name: 0x9ccfd8,
        atom: 0xebbcba,
        number: 0xeb6f92,
        meta: 0x31748f,
    },
};

/// The `synthwave-84` palette, chrome and syntax together — no other theme uses it.
const SYNTHWAVE_84: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x241b2f,
        panel: 0x1c1526,
        panel2: 0x2a2139,
        text: 0xf0eff1,
        muted: 0x9a96c4,
        border: 0x34294f,
        accent: 0xff7edb,
        accent_text: 0x241b2f,
        selection: 0x463465,
        error: 0xfe4450,
        warn: 0xfede5d,
        tooltip_bg: 0x1c1526,
        tooltip_border: 0x34294f,
    },
    syntax: SyntaxColors {
        keyword: 0xf92aad,
        comment: 0x9a96c4,
        string: 0xff8b39,
        type_name: 0x36f9f6,
        atom: 0xb893ce,
        number: 0xf97e72,
        meta: 0x72f1b8,
    },
};

/// The `cyberpunk` palette, chrome and syntax together — no other theme uses it.
const CYBERPUNK: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0x0d0221,
        panel: 0x08010f,
        panel2: 0x150734,
        text: 0xe8f9fd,
        muted: 0x9b8ac9,
        border: 0x2b1a4d,
        accent: 0xff003c,
        accent_text: 0x0d0221,
        selection: 0x3d1f6b,
        error: 0xff003c,
        warn: 0xfcee0a,
        tooltip_bg: 0x08010f,
        tooltip_border: 0x2b1a4d,
    },
    syntax: SyntaxColors {
        keyword: 0x00f0ff,
        comment: 0x9b8ac9,
        string: 0xfcee0a,
        type_name: 0xff003c,
        atom: 0xff6ac1,
        number: 0xff6ac1,
        meta: 0x00ff9f,
    },
};

/// The `gruvbox-light` palette, chrome and syntax together — no other theme uses it.
const GRUVBOX_LIGHT: Palette = Palette {
    tokens: ThemeTokens {
        bg: 0xfbf1c7,
        panel: 0xf2e5bc,
        panel2: 0xebdbb2,
        text: 0x3c3836,
        muted: 0x7c6f64,
        border: 0xd5c4a1,
        accent: 0xcc241d,
        accent_text: 0xfbf1c7,
        selection: 0xd5c4a1,
        error: 0x9d0006,
        warn: 0xd65d0e,
        tooltip_bg: 0xf2e5bc,
        tooltip_border: 0xd5c4a1,
    },
    syntax: SyntaxColors {
        keyword: 0x9d0006,
        comment: 0x928374,
        string: 0x79740e,
        type_name: 0xb57614,
        atom: 0x8f3f71,
        number: 0x8f3f71,
        meta: 0x427b58,
    },
};

/// Every theme, in gallery order. `default-dark` leads so a window with no
/// remembered choice still opens dark.
pub const THEMES: &[Theme] = &[
    Theme {
        id: "default-dark",
        name: "Dark",
        dark: true,
        system_accent: true,
        tokens: DEFAULT_DARK.tokens,
        syntax: DEFAULT_DARK.syntax,
    },
    Theme {
        id: "default-light",
        name: "Light",
        dark: false,
        system_accent: true,
        tokens: DEFAULT_LIGHT.tokens,
        syntax: DEFAULT_LIGHT.syntax,
    },
    Theme {
        id: "one-dark",
        name: "One Dark",
        dark: true,
        system_accent: false,
        tokens: ONE_DARK.tokens,
        syntax: ONE_DARK.syntax,
    },
    Theme {
        id: "dracula",
        name: "Dracula",
        dark: true,
        system_accent: false,
        tokens: DRACULA.tokens,
        syntax: DRACULA.syntax,
    },
    Theme {
        id: "nord",
        name: "Nord",
        dark: true,
        system_accent: false,
        tokens: NORD.tokens,
        syntax: NORD.syntax,
    },
    Theme {
        id: "gruvbox-dark",
        name: "Gruvbox Dark",
        dark: true,
        system_accent: false,
        tokens: GRUVBOX_DARK.tokens,
        syntax: GRUVBOX_DARK.syntax,
    },
    Theme {
        id: "tokyo-night",
        name: "Tokyo Night",
        dark: true,
        system_accent: false,
        tokens: TOKYO_NIGHT.tokens,
        syntax: TOKYO_NIGHT.syntax,
    },
    Theme {
        id: "catppuccin-mocha",
        name: "Catppuccin Mocha",
        dark: true,
        system_accent: false,
        tokens: CATPPUCCIN_MOCHA.tokens,
        syntax: CATPPUCCIN_MOCHA.syntax,
    },
    Theme {
        id: "solarized-light",
        name: "Solarized Light",
        dark: false,
        system_accent: false,
        tokens: SOLARIZED_LIGHT.tokens,
        syntax: SOLARIZED_LIGHT.syntax,
    },
    Theme {
        id: "solarized-dark",
        name: "Solarized Dark",
        dark: true,
        system_accent: false,
        tokens: SOLARIZED_DARK.tokens,
        syntax: SOLARIZED_DARK.syntax,
    },
    Theme {
        id: "github-light",
        name: "GitHub Light",
        dark: false,
        system_accent: false,
        tokens: GITHUB_LIGHT.tokens,
        syntax: GITHUB_LIGHT.syntax,
    },
    Theme {
        id: "monokai",
        name: "Monokai",
        dark: true,
        system_accent: false,
        tokens: MONOKAI.tokens,
        syntax: MONOKAI.syntax,
    },
    Theme {
        id: "rose-pine",
        name: "Rosé Pine",
        dark: true,
        system_accent: false,
        tokens: ROSE_PINE.tokens,
        syntax: ROSE_PINE.syntax,
    },
    Theme {
        id: "synthwave-84",
        name: "Synthwave '84",
        dark: true,
        system_accent: false,
        tokens: SYNTHWAVE_84.tokens,
        syntax: SYNTHWAVE_84.syntax,
    },
    Theme {
        id: "cyberpunk",
        name: "Cyberpunk",
        dark: true,
        system_accent: false,
        tokens: CYBERPUNK.tokens,
        syntax: CYBERPUNK.syntax,
    },
    Theme {
        id: "gruvbox-light",
        name: "Gruvbox Light",
        dark: false,
        system_accent: false,
        tokens: GRUVBOX_LIGHT.tokens,
        syntax: GRUVBOX_LIGHT.syntax,
    },
];

#[cfg(test)]
mod tests {
    use super::THEMES;

    /// The webview build's `themes.ts` lists 16 palettes. Both builds read the
    /// same table, so a drift here means a palette was dropped or duplicated —
    /// either way a user's saved id points somewhere it should not.
    #[test]
    fn every_theme_is_present() {
        assert_eq!(THEMES.len(), 16);
    }

    /// Ids are keys in a settings file: two themes sharing one would make the
    /// choice depend on iteration order.
    #[test]
    fn ids_are_unique() {
        for (index, theme) in THEMES.iter().enumerate() {
            for other in &THEMES[index + 1..] {
                assert_ne!(theme.id, other.id, "duplicate theme id");
            }
        }
    }

    /// An id is written to disk, typed into the palette (`theme:gruvbox-dark`)
    /// and matched by `by_id`, so it stays a lowercase slug: no spaces, no
    /// capitals, nothing that needs escaping in a command.
    #[test]
    fn ids_are_lowercase_slugs() {
        for theme in THEMES {
            assert!(!theme.id.is_empty(), "empty theme id");
            assert!(
                theme
                    .id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "theme id {:?} is not lowercase-with-hyphens",
                theme.id
            );
            assert!(
                !theme.id.starts_with('-') && !theme.id.ends_with('-'),
                "theme id {:?} has a dangling hyphen",
                theme.id
            );
        }
    }

    /// `theme.rs` looks these two up by name: they are the fallback and the
    /// palettes that borrow the desktop accent. Losing one would silently
    /// change what a fresh install opens with.
    #[test]
    fn default_themes_exist() {
        assert!(THEMES.iter().any(|theme| theme.id == "default-dark"));
        assert!(THEMES.iter().any(|theme| theme.id == "default-light"));
    }

    /// Only the two defaults follow the desktop accent; a named theme that did
    /// would stop looking like the theme it is named after.
    #[test]
    fn only_defaults_take_the_system_accent() {
        for theme in THEMES {
            let is_default = theme.id.starts_with("default-");
            assert_eq!(theme.system_accent, is_default, "{}", theme.id);
        }
    }

    /// Names are what the gallery and the palette list show, so an empty one
    /// would be a blank row the user cannot pick knowingly.
    #[test]
    fn names_are_not_empty() {
        for theme in THEMES {
            assert!(!theme.name.trim().is_empty(), "{} has no name", theme.id);
        }
    }
}
