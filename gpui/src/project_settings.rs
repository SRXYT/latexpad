//! Per-project build settings, kept beside the build output.
//!
//! The webview build stores these in `project.json` under `.latexpad/`; the same
//! place and the same `key = value` shape as the app's own settings, so there is
//! one file format to learn. What is stored is what the compile needs and nothing
//! else: which document is the root, which engine to run, and any extra arguments
//! the author wants passed through.
//!
//! Every value is optional. A project with no settings file compiles exactly as
//! it did before, which is what makes this safe to add to an existing project.

use std::path::{Path, PathBuf};

use latexpad_core::compiler::BUILD_DIR;

/// One project's build settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectSettings {
    /// The document to compile, relative to the project root.
    pub main_document: Option<String>,
    /// Engine name as `latexpad_core::compiler::EngineChoice` writes it.
    pub engine: String,
    /// Passed through verbatim, e.g. `-shell-escape`.
    pub args: Vec<String>,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        ProjectSettings {
            main_document: None,
            engine: "auto".to_string(),
            args: Vec::new(),
        }
    }
}

impl ProjectSettings {
    /// `<root>/.latexpad/project`.
    pub fn path(root: &Path) -> PathBuf {
        root.join(BUILD_DIR).join("project")
    }

    /// Read the settings for `root`, or the defaults when there is no file.
    pub fn load(root: &Path) -> ProjectSettings {
        let mut settings = ProjectSettings::default();
        let Ok(text) = std::fs::read_to_string(Self::path(root)) else {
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
                "main_document" if !value.is_empty() => {
                    settings.main_document = Some(value.to_string())
                }
                "engine" if !value.is_empty() => settings.engine = value.to_string(),
                "args" => {
                    settings.args = value.split_whitespace().map(str::to_string).collect();
                }
                _ => {}
            }
        }
        settings
    }

    /// Write the settings, creating `.latexpad/` if the project has never been
    /// compiled.
    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let path = Self::path(root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = String::from("# latexpad project settings\n");
        if let Some(document) = self.main_document.as_ref() {
            out.push_str(&format!("main_document = {document}\n"));
        }
        out.push_str(&format!("engine = {}\n", self.engine));
        out.push_str(&format!("args = {}\n", self.args.join(" ")));
        std::fs::write(&path, out)
    }

    /// The document this project should compile, if an override names one that
    /// still exists.
    ///
    /// A stored path is a hint, not a promise: a renamed chapter must not make
    /// the project uncompilable, so a missing file falls back to detection.
    pub fn main_document_path(&self, root: &Path) -> Option<PathBuf> {
        let document = self.main_document.as_ref()?;
        let path = root.join(document);
        path.is_file().then_some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("latexpad-project-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_project_without_settings_compiles_on_defaults() {
        let root = scratch("defaults");
        let settings = ProjectSettings::load(&root);
        assert_eq!(settings, ProjectSettings::default());
        assert_eq!(settings.engine, "auto");
        assert!(settings.args.is_empty());
        assert_eq!(settings.main_document_path(&root), None);
    }

    #[test]
    fn round_trips_through_the_build_directory() {
        let root = scratch("roundtrip");
        let settings = ProjectSettings {
            main_document: Some("paper/main.tex".to_string()),
            engine: "latexmk".to_string(),
            args: vec!["-shell-escape".to_string(), "-synctex=1".to_string()],
        };
        settings.save(&root).expect("save");
        assert_eq!(ProjectSettings::load(&root), settings);
        assert!(ProjectSettings::path(&root).starts_with(root.join(".latexpad")));
    }

    #[test]
    fn a_missing_document_falls_back_rather_than_failing() {
        let root = scratch("missing-doc");
        let settings = ProjectSettings {
            main_document: Some("gone.tex".to_string()),
            ..ProjectSettings::default()
        };
        assert_eq!(settings.main_document_path(&root), None);
        std::fs::write(root.join("gone.tex"), "x").unwrap();
        assert_eq!(
            settings.main_document_path(&root),
            Some(root.join("gone.tex"))
        );
    }

    #[test]
    fn junk_lines_and_unknown_keys_are_ignored() {
        let root = scratch("junk");
        std::fs::create_dir_all(root.join(".latexpad")).unwrap();
        std::fs::write(
            ProjectSettings::path(&root),
            "nonsense\n# a comment\nengine = tectonic\nwat = 1\n",
        )
        .unwrap();
        let settings = ProjectSettings::load(&root);
        assert_eq!(settings.engine, "tectonic");
        assert!(settings.args.is_empty());
    }

    #[test]
    fn args_split_on_whitespace_and_survive_a_round_trip() {
        let root = scratch("args");
        let settings = ProjectSettings {
            args: vec!["-interaction=nonstopmode".to_string()],
            ..ProjectSettings::default()
        };
        settings.save(&root).expect("save");
        assert_eq!(ProjectSettings::load(&root).args, settings.args);
    }
}
