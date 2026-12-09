/**
 * User preferences, persisted in localStorage.
 *
 * Everything here is a pure UI preference; the backend never needs to know.
 */
export interface Settings {
  layout: "split" | "editor" | "pdf";
  /** Palette id; every theme is an explicit choice the user made. */
  theme: string;
  showTabs: boolean;
  equationPreview: boolean;
  autoCompileOnSave: boolean;
  /** Tab completion list in the editor. */
  autoComplete: boolean;
  fontSize: number;
  sidebarOpen: boolean;
  /** Which side of the workspace the preview sits on. */
  pdfSide: "right" | "left";
  /** Which side the rail and sidebar panel sit on. */
  sidebarSide: "left" | "right";
  /** PDF zoom: a percentage, or one of the fit modes. */
  pdfZoom: number | "fit-width" | "fit-height";
  /** Invert the rendered PDF pages (dark-mode reading). */
  pdfInvert: boolean;
  /** Write the buffer shortly after typing stops (never triggers a compile). */
  autoSave: boolean;
  /** Reopen the last project and its tabs on launch. */
  reopenLast: boolean;
}

// Versioned key: a stale shape from an older build must not silently turn
// features off (it did: the sidebar came back collapsed). v7 added reopening
// the last project; v6 added the sidebar
// side; v5 the preview side; v4 autosave; v3 the PDF zoom and colour settings;
// v2 had a bad `pdfZoom: 129` written by a blur handler.
const KEY = "latexpad.settings.v7";

/** The storage key, exported so dev probes assert against the current one. */
export const SETTINGS_KEY = KEY;

/** Keys read from earlier versions so an older record is not thrown away. */
const LEGACY_KEYS = [
  "latexpad.settings.v6",
  "latexpad.settings.v5",
  "latexpad.settings.v4",
  "latexpad.settings.v3",
  "latexpad.settings.v2",
];

const DEFAULTS: Settings = {
  layout: "split",
  theme: "default-dark",
  showTabs: true,
  equationPreview: true,
  autoCompileOnSave: true,
  autoComplete: true,
  fontSize: 14,
  sidebarOpen: true,
  pdfSide: "right",
  sidebarSide: "left",
  pdfZoom: "fit-width",
  pdfInvert: false,
  autoSave: false,
  reopenLast: true,
};

/**
 * Preferences from `localStorage`, merged over the defaults so an older saved
 * object still yields a complete settings record.
 */
export function loadSettings(): Settings {
  try {
    const raw = localStorage.getItem(KEY) ?? legacySettings();
    if (!raw) return { ...DEFAULTS };
    return { ...DEFAULTS, ...(JSON.parse(raw) as Partial<Settings>) };
  } catch {
    return { ...DEFAULTS };
  }
}

/** The newest record written by an older build, if any. */
function legacySettings(): string | null {
  for (const key of LEGACY_KEYS) {
    const raw = localStorage.getItem(key);
    if (raw) return raw;
  }
  return null;
}

/**
 * Persist preferences. Failures (private mode, quota) are ignored: the app
 * keeps working with in-memory settings for the session.
 */
export function saveSettings(settings: Settings): void {
  // Private mode and a full quota both throw from `setItem`; a checkbox must
  // not produce an uncaught exception, so the app keeps the in-memory settings.
  try {
    localStorage.setItem(KEY, JSON.stringify(settings));
  } catch {
    // Nothing to do: the session still has the values.
  }
}
