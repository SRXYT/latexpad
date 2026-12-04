/**
 * Themes: the whole palette, not just a light/dark switch.
 *
 * Every theme paints the app *and* the editor's syntax colours, because a
 * theme that only changes the chrome around a hard-coded palette looks like a
 * skin, not a theme — the old build used the light syntax colours on the dark
 * background, which is exactly that defect.
 *
 * Colours are plain hex strings applied as CSS custom properties on
 * `<html>`, so nothing else in the app has to know a theme exists.
 */

/** Chrome colours, one per CSS variable in `styles.css`. */
export interface ThemeTokens {
  bg: string;
  panel: string;
  panel2: string;
  text: string;
  muted: string;
  border: string;
  accent: string;
  accentText: string;
  selection: string;
  error: string;
  warn: string;
  tooltipBg: string;
  tooltipBorder: string;
}

/** Token → CSS custom property. Explicit, so a rename cannot silently miss. */
const CSS_VAR: Record<keyof ThemeTokens, string> = {
  bg: "--bg",
  panel: "--panel",
  panel2: "--panel-2",
  text: "--text",
  muted: "--muted",
  border: "--border",
  accent: "--accent",
  accentText: "--accent-text",
  selection: "--selection",
  error: "--error",
  warn: "--warn",
  tooltipBg: "--tooltip-bg",
  tooltipBorder: "--tooltip-border",
};

/** Editor colours (CodeMirror highlight tags for the `stex` mode). */
export interface SyntaxColors {
  keyword: string;
  comment: string;
  string: string;
  typeName: string;
  atom: string;
  number: string;
  meta: string;
}

export interface Theme {
  id: string;
  name: string;
  /** Whether the OS/webview should draw native widgets (scrollbars, selects) dark. */
  dark: boolean;
  /**
   * Take the accent from the desktop session instead of the token below, so the
   * default themes keep matching the rest of the user's desktop.
   */
  systemAccent?: boolean;
  tokens: ThemeTokens;
  syntax: SyntaxColors;
}

export const THEMES: Theme[] = [
  {
    id: "default-light",
    name: "Light",
    dark: false,
    systemAccent: true,
    tokens: {
      bg: "#ffffff",
      panel: "#f7f7f8",
      panel2: "#efeff1",
      text: "#1d1d1f",
      muted: "#6b6b73",
      border: "#d9d9de",
      accent: "#2f6fed",
      accentText: "#ffffff",
      selection: "#ffe58a",
      error: "#b3261e",
      warn: "#b45309",
      tooltipBg: "#ffffff",
      tooltipBorder: "#b9b9c4",
    },
    syntax: {
      keyword: "#a626a4",
      comment: "#8a8a94",
      string: "#1f7a4d",
      typeName: "#2f6fed",
      atom: "#b45309",
      number: "#b45309",
      meta: "#8a5a00",
    },
  },
  {
    id: "default-dark",
    name: "Dark",
    dark: true,
    systemAccent: true,
    tokens: {
      bg: "#1b1b1e",
      panel: "#232327",
      panel2: "#2b2b31",
      text: "#e7e7ea",
      muted: "#9a9aa3",
      border: "#3a3a42",
      accent: "#6f9bff",
      accentText: "#10131a",
      selection: "#6b5a1f",
      error: "#ff8a80",
      warn: "#f0b35e",
      tooltipBg: "#383844",
      tooltipBorder: "#616173",
    },
    syntax: {
      keyword: "#c792ea",
      comment: "#7f848e",
      string: "#8bd49c",
      typeName: "#82aaff",
      atom: "#ffcb6b",
      number: "#f78c6c",
      meta: "#e2b93d",
    },
  },
  {
    id: "one-dark",
    name: "One Dark",
    dark: true,
    tokens: {
      bg: "#282c34",
      panel: "#21252b",
      panel2: "#2c313a",
      text: "#abb2bf",
      muted: "#7f848e",
      border: "#3e4451",
      accent: "#61afef",
      accentText: "#1b1f27",
      selection: "#3e4451",
      error: "#e06c75",
      warn: "#d19a66",
      tooltipBg: "#21252b",
      tooltipBorder: "#4b5263",
    },
    syntax: {
      keyword: "#c678dd",
      comment: "#5c6370",
      string: "#98c379",
      typeName: "#e5c07b",
      atom: "#d19a66",
      number: "#d19a66",
      meta: "#56b6c2",
    },
  },
  {
    id: "dracula",
    name: "Dracula",
    dark: true,
    tokens: {
      bg: "#282a36",
      panel: "#21222c",
      panel2: "#44475a",
      text: "#f8f8f2",
      muted: "#6272a4",
      border: "#44475a",
      accent: "#bd93f9",
      accentText: "#21222c",
      selection: "#44475a",
      error: "#ff5555",
      warn: "#ffb86c",
      tooltipBg: "#21222c",
      tooltipBorder: "#6272a4",
    },
    syntax: {
      keyword: "#ff79c6",
      comment: "#6272a4",
      string: "#f1fa8c",
      typeName: "#8be9fd",
      atom: "#bd93f9",
      number: "#bd93f9",
      meta: "#50fa7b",
    },
  },
  {
    id: "nord",
    name: "Nord",
    dark: true,
    tokens: {
      bg: "#2e3440",
      panel: "#272c36",
      panel2: "#3b4252",
      text: "#e5e9f0",
      muted: "#7b88a1",
      border: "#434c5e",
      accent: "#88c0d0",
      accentText: "#2e3440",
      selection: "#434c5e",
      error: "#bf616a",
      warn: "#ebcb8b",
      tooltipBg: "#3b4252",
      tooltipBorder: "#4c566a",
    },
    syntax: {
      keyword: "#81a1c1",
      comment: "#616e88",
      string: "#a3be8c",
      typeName: "#8fbcbb",
      atom: "#b48ead",
      number: "#b48ead",
      meta: "#5e81ac",
    },
  },
  {
    id: "gruvbox-dark",
    name: "Gruvbox Dark",
    dark: true,
    tokens: {
      bg: "#282828",
      panel: "#1d2021",
      panel2: "#32302f",
      text: "#ebdbb2",
      muted: "#928374",
      border: "#3c3836",
      accent: "#fabd2f",
      accentText: "#282828",
      selection: "#504945",
      error: "#fb4934",
      warn: "#fe8019",
      tooltipBg: "#1d2021",
      tooltipBorder: "#3c3836",
    },
    syntax: {
      keyword: "#fb4934",
      comment: "#928374",
      string: "#b8bb26",
      typeName: "#fabd2f",
      atom: "#d3869b",
      number: "#d3869b",
      meta: "#8ec07c",
    },
  },
  {
    id: "tokyo-night",
    name: "Tokyo Night",
    dark: true,
    tokens: {
      bg: "#1a1b26",
      panel: "#16161e",
      panel2: "#292e42",
      text: "#c0caf5",
      muted: "#565f89",
      border: "#2f334d",
      accent: "#7aa2f7",
      accentText: "#16161e",
      selection: "#33467c",
      error: "#f7768e",
      warn: "#e0af68",
      tooltipBg: "#16161e",
      tooltipBorder: "#414868",
    },
    syntax: {
      keyword: "#bb9af7",
      comment: "#565f89",
      string: "#9ece6a",
      typeName: "#2ac3de",
      atom: "#ff9e64",
      number: "#ff9e64",
      meta: "#7dcfff",
    },
  },
  {
    id: "catppuccin-mocha",
    name: "Catppuccin Mocha",
    dark: true,
    tokens: {
      bg: "#1e1e2e",
      panel: "#181825",
      panel2: "#313244",
      text: "#cdd6f4",
      muted: "#6c7086",
      border: "#313244",
      accent: "#89b4fa",
      accentText: "#1e1e2e",
      selection: "#45475a",
      error: "#f38ba8",
      warn: "#fab387",
      tooltipBg: "#181825",
      tooltipBorder: "#45475a",
    },
    syntax: {
      keyword: "#cba6f7",
      comment: "#6c7086",
      string: "#a6e3a1",
      typeName: "#f9e2af",
      atom: "#fab387",
      number: "#fab387",
      meta: "#89dceb",
    },
  },
  {
    id: "solarized-light",
    name: "Solarized Light",
    dark: false,
    tokens: {
      bg: "#fdf6e3",
      panel: "#eee8d5",
      panel2: "#e4ddc9",
      text: "#586e75",
      muted: "#93a1a1",
      border: "#ded8c4",
      accent: "#268bd2",
      accentText: "#ffffff",
      selection: "#dcd5bd",
      error: "#dc322f",
      warn: "#b58900",
      tooltipBg: "#fdf6e3",
      tooltipBorder: "#d3cbb7",
    },
    syntax: {
      keyword: "#859900",
      comment: "#93a1a1",
      string: "#2aa198",
      typeName: "#b58900",
      atom: "#cb4b16",
      number: "#d33682",
      meta: "#6c71c4",
    },
  },
  {
    id: "solarized-dark",
    name: "Solarized Dark",
    dark: true,
    tokens: {
      bg: "#002b36",
      panel: "#073642",
      panel2: "#0d4450",
      text: "#93a1a1",
      muted: "#657b83",
      border: "#174956",
      accent: "#268bd2",
      accentText: "#ffffff",
      selection: "#0e4a57",
      error: "#dc322f",
      warn: "#b58900",
      tooltipBg: "#073642",
      tooltipBorder: "#14505f",
    },
    syntax: {
      keyword: "#859900",
      comment: "#586e75",
      string: "#2aa198",
      typeName: "#b58900",
      atom: "#cb4b16",
      number: "#d33682",
      meta: "#6c71c4",
    },
  },
  {
    id: "github-light",
    name: "GitHub Light",
    dark: false,
    tokens: {
      bg: "#ffffff",
      panel: "#f6f8fa",
      panel2: "#eaeef2",
      text: "#1f2328",
      muted: "#656d76",
      border: "#d0d7de",
      accent: "#0969da",
      accentText: "#ffffff",
      selection: "#ddf4ff",
      error: "#cf222e",
      warn: "#9a6700",
      tooltipBg: "#ffffff",
      tooltipBorder: "#d0d7de",
    },
    syntax: {
      keyword: "#cf222e",
      comment: "#6e7781",
      string: "#0a3069",
      typeName: "#953800",
      atom: "#0550ae",
      number: "#0550ae",
      meta: "#116329",
    },
  },
  {
    id: "monokai",
    name: "Monokai",
    dark: true,
    tokens: {
      bg: "#272822",
      panel: "#1e1f1c",
      panel2: "#32312b",
      text: "#f8f8f2",
      muted: "#75715e",
      border: "#3e3d32",
      accent: "#f92672",
      accentText: "#1a1a17",
      selection: "#49483e",
      error: "#f92672",
      warn: "#fd971f",
      tooltipBg: "#1e1f1c",
      tooltipBorder: "#3e3d32",
    },
    syntax: {
      keyword: "#f92672",
      comment: "#75715e",
      string: "#e6db74",
      typeName: "#66d9ef",
      atom: "#ae81ff",
      number: "#ae81ff",
      meta: "#a6e22e",
    },
  },
  {
    id: "rose-pine",
    name: "Rosé Pine",
    dark: true,
    tokens: {
      bg: "#191724",
      panel: "#1f1d2e",
      panel2: "#26233a",
      text: "#e0def4",
      muted: "#8e8aa8",
      border: "#403d52",
      accent: "#eb6f92",
      accentText: "#191724",
      selection: "#403d52",
      error: "#eb6f92",
      warn: "#f6c177",
      tooltipBg: "#1f1d2e",
      tooltipBorder: "#403d52",
    },
    syntax: {
      keyword: "#c4a7e7",
      comment: "#8e8aa8",
      string: "#f6c177",
      typeName: "#9ccfd8",
      atom: "#ebbcba",
      number: "#eb6f92",
      meta: "#31748f",
    },
  },
  {
    id: "synthwave-84",
    name: "Synthwave '84",
    dark: true,
    tokens: {
      bg: "#241b2f",
      panel: "#1c1526",
      panel2: "#2a2139",
      text: "#f0eff1",
      muted: "#9a96c4",
      border: "#34294f",
      accent: "#ff7edb",
      accentText: "#241b2f",
      selection: "#463465",
      error: "#fe4450",
      warn: "#fede5d",
      tooltipBg: "#1c1526",
      tooltipBorder: "#34294f",
    },
    syntax: {
      keyword: "#f92aad",
      comment: "#9a96c4",
      string: "#ff8b39",
      typeName: "#36f9f6",
      atom: "#b893ce",
      number: "#f97e72",
      meta: "#72f1b8",
    },
  },
  {
    id: "cyberpunk",
    name: "Cyberpunk",
    dark: true,
    tokens: {
      bg: "#0d0221",
      panel: "#08010f",
      panel2: "#150734",
      text: "#e8f9fd",
      muted: "#9b8ac9",
      border: "#2b1a4d",
      accent: "#ff003c",
      accentText: "#0d0221",
      selection: "#3d1f6b",
      error: "#ff003c",
      warn: "#fcee0a",
      tooltipBg: "#08010f",
      tooltipBorder: "#2b1a4d",
    },
    syntax: {
      keyword: "#00f0ff",
      comment: "#9b8ac9",
      string: "#fcee0a",
      typeName: "#ff003c",
      atom: "#ff6ac1",
      number: "#ff6ac1",
      meta: "#00ff9f",
    },
  },
  {
    id: "gruvbox-light",
    name: "Gruvbox Light",
    dark: false,
    tokens: {
      bg: "#fbf1c7",
      panel: "#f2e5bc",
      panel2: "#ebdbb2",
      text: "#3c3836",
      muted: "#7c6f64",
      border: "#d5c4a1",
      accent: "#cc241d",
      accentText: "#fbf1c7",
      selection: "#d5c4a1",
      error: "#9d0006",
      warn: "#d65d0e",
      tooltipBg: "#f2e5bc",
      tooltipBorder: "#d5c4a1",
    },
    syntax: {
      keyword: "#9d0006",
      comment: "#928374",
      string: "#79740e",
      typeName: "#b57614",
      atom: "#8f3f71",
      number: "#8f3f71",
      meta: "#427b58",
    },
  },
];

/** Lookup with a safe fallback: an unknown id (a removed theme) must not blank the app. */
/**
 * A theme by id. An id that no longer exists — a palette that was removed, or a
 * settings file from an older build — gets the first theme rather than nothing:
 * an unpainted window is worse than an unexpected one.
 */
export function themeById(id: string): Theme {
  return THEMES.find((theme) => theme.id === id) ?? THEMES[0];
}

/** Syntax colours used for the first paint, before the shell applies its theme. */
export const FALLBACK_SYNTAX: SyntaxColors = THEMES[0].syntax;

/**
 * The tokens to paint with. The two default themes can borrow the desktop's
 * accent colour; every other theme brings its own, or it would stop looking
 * like the theme it is named after.
 */
export function resolveTokens(theme: Theme, desktopAccent: string | null): ThemeTokens {
  if (!theme.systemAccent || !desktopAccent) return theme.tokens;
  return {
    ...theme.tokens,
    accent: desktopAccent,
    accentText: textOn(desktopAccent),
  };
}

/** Black or white, whichever reads on `hex` — GNOME's accents range widely. */
export function textOn(hex: string): string {
  const value = hex.replace("#", "");
  if (value.length < 6) return "#ffffff";
  const [red, green, blue] = [0, 2, 4].map((index) => parseInt(value.slice(index, index + 2), 16));
  const luminance = (0.299 * red + 0.587 * green + 0.114 * blue) / 255;
  return luminance > 0.6 ? "#10131a" : "#ffffff";
}

/** Token list as `[customProperty, value]` pairs, ready for `setProperty`. */
export function cssVariables(tokens: ThemeTokens): [string, string][] {
  return (Object.keys(tokens) as (keyof ThemeTokens)[]).map((key) => [CSS_VAR[key], tokens[key]]);
}

/** Paint `tokens` onto an element's inline style (inline beats the stylesheet). */
export function paintTokens(style: CSSStyleDeclaration, tokens: ThemeTokens): void {
  for (const [name, value] of cssVariables(tokens)) style.setProperty(name, value);
}
