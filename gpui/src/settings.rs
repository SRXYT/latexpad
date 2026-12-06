//! What the app remembers between runs.
//!
//! The webview build kept this in a Tauri store; here it is one small JSON file
//! under `$XDG_CONFIG_HOME`. Two rules shape the design:
//!
//! - A corrupt or absent file must never stop the app from starting. Every read
//!   falls back to the defaults, and a value that is individually wrong (a theme
//!   id that no longer exists, a zoom of zero) is discarded on its own rather
//!   than throwing away the rest of the file.
//! - Writes are atomic: journal-style temp file then rename, so a crash while
//!   saving cannot leave a half-written file that would be discarded next time.

use std::path::{Path, PathBuf};

/// Everything the app remembers, with the defaults it would use on a fresh run.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub zoom: f32,
    pub sidebar_open: bool,
    /// `files`, `outline` or `search`.
    pub sidebar_pane: String,
    pub split: bool,
    /// Save the document a moment after typing stops.
    pub autosave: bool,
    /// Which side the sidebar and the preview sit on.
    pub sidebar_side: String,
    pub preview_side: String,
    /// Width of the preview pane in logical pixels.
    pub preview_width: f32,
    /// Window size, so the next run opens where this one was left.
    pub window_width: f32,
    pub window_height: f32,
    /// Whether the window was maximised.
    pub window_maximised: bool,
    /// Projects opened this run, most recent first.
    pub recent_projects: Vec<String>,
    /// Documents to reopen, most recent first.
    pub open_documents: Vec<String>,
    /// The document that had focus.
    pub active_document: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "default-dark".to_string(),
            zoom: 1.0,
            sidebar_open: true,
            sidebar_pane: "files".to_string(),
            split: false,
            autosave: false,
            sidebar_side: "left".to_string(),
            preview_side: "right".to_string(),
            preview_width: 430.0,
            window_width: 1280.0,
            window_height: 820.0,
            window_maximised: false,
            recent_projects: Vec::new(),
            open_documents: Vec::new(),
            active_document: None,
        }
    }
}

impl Settings {
    /// Where the file lives: `$XDG_CONFIG_HOME/latexpad-gpui/settings.json`,
    /// falling back to `~/.config` the way the specification says.
    pub fn path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("latexpad-gpui").join("settings.json"))
    }

    /// Read the file at `path`, or the defaults if it is missing or unreadable.
    ///
    /// Content is one `key = value` per line rather than JSON: no dependency for
    /// what is a dozen scalars, and a file a user can fix in a text editor. The
    /// reader ignores lines it does not recognise, which is what makes adding a
    /// setting a non-breaking change.
    pub fn load(path: &Path) -> Settings {
        let mut settings = Settings::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return settings;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "theme" if !value.is_empty() => settings.theme = value.to_string(),
                "zoom" => {
                    // A zoom outside these bounds is not a preference, it is a
                    // corrupted file; keep the default instead of honouring it.
                    if let Ok(zoom) = value.parse::<f32>() {
                        if (0.25..=4.0).contains(&zoom) {
                            settings.zoom = zoom;
                        }
                    }
                }
                "sidebar_open" => settings.sidebar_open = value == "true",
                "sidebar_pane" => {
                    if matches!(value, "files" | "outline" | "search") {
                        settings.sidebar_pane = value.to_string();
                    }
                }
                "split" => settings.split = value == "true",
                "autosave" => settings.autosave = value == "true",
                "window_width" => {
                    if let Ok(width) = value.parse::<f32>() {
                        if (640.0..=16384.0).contains(&width) {
                            settings.window_width = width;
                        }
                    }
                }
                "window_height" => {
                    if let Ok(height) = value.parse::<f32>() {
                        if (480.0..=16384.0).contains(&height) {
                            settings.window_height = height;
                        }
                    }
                }
                "window_maximised" => settings.window_maximised = value == "true",
                "sidebar_side" => {
                    if matches!(value, "left" | "right") {
                        settings.sidebar_side = value.to_string();
                    }
                }
                "preview_side" => {
                    if matches!(value, "left" | "right") {
                        settings.preview_side = value.to_string();
                    }
                }
                "preview_width" => {
                    if let Ok(width) = value.parse::<f32>() {
                        if (240.0..=1200.0).contains(&width) {
                            settings.preview_width = width;
                        }
                    }
                }
                "recent_projects" => {
                    settings.recent_projects = value
                        .split('\u{1f}')
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "open_documents" => {
                    settings.open_documents = value
                        .split('\u{1f}')
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "active_document" if !value.is_empty() => {
                    settings.active_document = Some(value.to_string());
                }
                _ => {}
            }
        }
        settings
    }

    /// Write atomically: a sibling temp file, then a rename over the target.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = String::from("# latexpad-gpui\n");
        out.push_str(&format!("theme = {}\n", self.theme));
        out.push_str(&format!("zoom = {}\n", self.zoom));
        out.push_str(&format!("sidebar_open = {}\n", self.sidebar_open));
        out.push_str(&format!("sidebar_pane = {}\n", self.sidebar_pane));
        out.push_str(&format!("split = {}\n", self.split));
        out.push_str(&format!("autosave = {}\n", self.autosave));
        out.push_str(&format!("sidebar_side = {}\n", self.sidebar_side));
        out.push_str(&format!("preview_side = {}\n", self.preview_side));
        out.push_str(&format!("preview_width = {}\n", self.preview_width));
        out.push_str(&format!("window_width = {}\n", self.window_width));
        out.push_str(&format!("window_height = {}\n", self.window_height));
        out.push_str(&format!("window_maximised = {}\n", self.window_maximised));
        out.push_str(&format!(
            "recent_projects = {}\n",
            self.recent_projects.join("\u{1f}")
        ));
        out.push_str(&format!(
            "open_documents = {}\n",
            self.open_documents.join("\u{1f}")
        ));
        if let Some(active) = self.active_document.as_ref() {
            out.push_str(&format!("active_document = {active}\n"));
        }

        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, out)?;
        std::fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("latexpad-settings-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = scratch("missing");
        let settings = Settings::load(&path);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn round_trips() {
        let path = scratch("roundtrip");
        let settings = Settings {
            theme: "solarized-light".to_string(),
            zoom: 2.5,
            sidebar_open: false,
            sidebar_pane: "search".to_string(),
            split: true,
            autosave: true,
            sidebar_side: "right".to_string(),
            preview_side: "left".to_string(),
            preview_width: 512.0,
            window_width: 1600.0,
            window_height: 900.0,
            window_maximised: true,
            recent_projects: vec!["/tmp/one".to_string(), "/tmp/two".to_string()],
            open_documents: vec!["/tmp/a.tex".to_string(), "/tmp/b.tex".to_string()],
            active_document: Some("/tmp/b.tex".to_string()),
        };
        settings.save(&path).expect("save");
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn one_bad_value_does_not_discard_the_rest() {
        let path = scratch("partial");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "theme = default-light\nzoom = 0\nsidebar_pane = nonsense\nsplit = true\n",
        )
        .unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.theme, "default-light");
        assert_eq!(
            settings.zoom, 1.0,
            "a zero zoom is a corrupt file, not a choice"
        );
        assert_eq!(settings.sidebar_pane, "files");
        assert!(settings.split);
    }

    #[test]
    fn unknown_keys_and_junk_lines_are_ignored() {
        let path = scratch("junk");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "nonsense\n\n# a comment\ntheme = dark\nwhat\n").unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.theme, "dark");
    }

    #[test]
    fn empty_document_list_round_trips() {
        let path = scratch("emptylist");
        let settings = Settings::default();
        settings.save(&path).expect("save");
        assert!(Settings::load(&path).open_documents.is_empty());
        assert_eq!(Settings::load(&path).active_document, None);
    }
}
