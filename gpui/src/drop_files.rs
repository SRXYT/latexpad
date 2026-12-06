//! Where a file dropped on the window belongs.
//!
//! The decision is by extension and nothing else, which is why it lives here
//! rather than in the drop handler: it is the part that can be wrong, and it is
//! the part a test can hold still.

use std::path::Path;

/// What to do with a dropped path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// An image or a compiled figure: `<root>/figures`.
    Figures,
    /// A source or bibliography file: the project root.
    Root,
    /// An Overleaf-style archive: unpacked over the project.
    Archive,
    /// Not something a LaTeX project wants.
    Ignore,
}

/// Extensions that are figures. `pdf` and `eps` are here rather than with the
/// sources: a dropped figure is a figure whether or not it is raster.
const FIGURES: &[&str] = &["png", "jpg", "jpeg", "pdf", "eps", "svg", "gif", "webp"];

/// Extensions that belong beside the manuscript.
const SOURCES: &[&str] = &["tex", "bib", "sty", "cls", "txt"];

/// Classify a dropped path by its extension, case-insensitively.
///
/// A directory is ignored: copying a tree needs its own rules (what about
/// `node_modules`? a `.git`?), and a silent recursive copy is not a favour.
pub fn target_for(path: &Path) -> Target {
    if path.is_dir() {
        return Target::Ignore;
    }
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let extension = extension.as_str();
    if FIGURES.contains(&extension) {
        Target::Figures
    } else if SOURCES.contains(&extension) {
        Target::Root
    } else if extension == "zip" {
        Target::Archive
    } else {
        Target::Ignore
    }
}

/// The sentence the status bar shows for a finished drop.
///
/// Empty parts are dropped rather than printed as zeros: "2 files added" is
/// information, "0 files unpacked" is noise.
pub fn summary(added: usize, unpacked: usize, skipped: usize) -> String {
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!(
            "{added} {} added",
            if added == 1 { "file" } else { "files" }
        ));
    }
    if unpacked > 0 {
        parts.push(format!("{unpacked} files unpacked"));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    if parts.is_empty() {
        "Nothing to add".to_string()
    } else {
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn target(name: &str) -> Target {
        target_for(&PathBuf::from(name))
    }

    #[test]
    fn figures_go_to_the_figures_folder() {
        for name in [
            "plot.png",
            "figure.JPG",
            "diagram.svg",
            "scan.jpeg",
            "ref.pdf",
        ] {
            assert_eq!(target(name), Target::Figures, "{name}");
        }
    }

    #[test]
    fn sources_go_beside_the_manuscript() {
        for name in [
            "chapter.tex",
            "refs.bib",
            "paper.sty",
            "thesis.CLS",
            "notes.txt",
        ] {
            assert_eq!(target(name), Target::Root, "{name}");
        }
    }

    #[test]
    fn archives_are_unpacked() {
        assert_eq!(target("project.zip"), Target::Archive);
        assert_eq!(target("Overleaf.ZIP"), Target::Archive);
    }

    #[test]
    fn everything_else_is_ignored() {
        for name in ["photo.mp4", "bin", "README", "data.csv", ".DS_Store"] {
            assert_eq!(target(name), Target::Ignore, "{name}");
        }
    }

    #[test]
    fn a_missing_extension_is_not_guessed() {
        assert_eq!(target("main"), Target::Ignore);
        assert_eq!(target(""), Target::Ignore);
    }

    #[test]
    fn summary_leaves_out_zeros() {
        assert_eq!(summary(2, 0, 0), "2 files added");
        assert_eq!(summary(1, 0, 0), "1 file added");
        assert_eq!(summary(0, 7, 0), "7 files unpacked");
        assert_eq!(
            summary(2, 7, 3),
            "2 files added, 7 files unpacked, 3 skipped"
        );
        assert_eq!(summary(0, 0, 0), "Nothing to add");
    }
}
