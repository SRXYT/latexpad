//! The file tree: what the sidebar lists.
//!
//! The webview build walked the folder in JavaScript with the same rules; this
//! keeps them: folders first, hidden directories and build output skipped, and
//! a depth limit so pointing the app at `$HOME` cannot walk the disk.

use std::path::{Path, PathBuf};

/// Directories that are never part of a paper.
const SKIP: [&str; 5] = [".latexpad", ".git", "node_modules", "target", "__MACOSX"];

/// Extensions the editor can open; anything else is hidden unless it is a
/// common LaTeX asset the author wants to see.
const OPENABLE: [&str; 4] = ["tex", "bib", "sty", "cls"];

/// The tree walk stops here, matching `crates/core::search`.
const MAX_DEPTH: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub label: String,
    pub depth: usize,
    pub is_dir: bool,
}

impl Entry {
    /// Whether opening this entry means loading a document.
    pub fn is_document(&self) -> bool {
        !self.is_dir
            && self
                .path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| OPENABLE.contains(&extension))
                .unwrap_or(false)
    }
}

pub fn scan(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Entry>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, String, bool)> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                return None;
            }
            let is_dir = path.is_dir();
            if !is_dir {
                let extension = path.extension()?.to_str()?.to_string();
                if !OPENABLE.contains(&extension.as_str()) {
                    return None;
                }
            }
            Some((path, name, is_dir))
        })
        .collect();

    // Folders first, then files, each alphabetically: the order a person
    // expects when they scan a project.
    entries.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });

    for (path, name, is_dir) in entries {
        out.push(Entry {
            path: path.clone(),
            label: name,
            depth,
            is_dir,
        });
        if is_dir {
            walk(&path, depth + 1, out);
        }
    }
}

/// The document the app compiles: `main.tex` if the folder has one, otherwise
/// the first `.tex` in reading order — the same rule the webview build used.
pub fn main_document(entries: &[Entry]) -> Option<PathBuf> {
    let first_tex = entries
        .iter()
        .find(|entry| entry.is_document() && entry.path.extension().is_some_and(|e| e == "tex"));

    entries
        .iter()
        .find(|entry| {
            entry
                .path
                .file_name()
                .is_some_and(|name| name == "main.tex")
        })
        .map(|entry| entry.path.clone())
        .or_else(|| first_tex.map(|entry| entry.path.clone()))
}
