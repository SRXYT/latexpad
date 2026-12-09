//! Project handling: finding `.tex` files in a folder and reading/writing them.
//!
//! Paths stay as `PathBuf` here and are only turned into strings for display,
//! so the same code works on Linux, macOS and Windows.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// One `.tex` file discovered in the opened folder.
#[derive(Debug, Clone, Serialize)]
pub struct DocEntry {
    pub path: PathBuf,
    /// File name including extension (shown in the picker).
    pub name: String,
    /// Folder relative to the project root, `/`-separated for display.
    pub dir: String,
    /// True when the file contains `\documentclass` (a compilable root).
    pub is_root: bool,
}

impl DocEntry {
    /// Label for the file picker, e.g. `chapters/intro.tex`.
    pub fn label(&self) -> String {
        if self.dir.is_empty() {
            self.name.clone()
        } else {
            format!("{}/{}", self.dir, self.name)
        }
    }
}

/// Recursively list `.tex` files (depth-limited, hidden folders skipped).
pub fn list_documents(root: &Path) -> Result<Vec<DocEntry>, String> {
    if !root.is_dir() {
        return Err(format!("Not a folder: {}", root.display()));
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out)?;
    // Roots first, then alphabetical: predictable picker order.
    out.sort_by(|a, b| b.is_root.cmp(&a.is_root).then_with(|| a.path.cmp(&b.path)));
    Ok(out)
}

/// Depth-first scan for `.tex` files, skipping hidden folders, build output and
/// symlinks, and skipping directories it cannot read.
fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<DocEntry>) -> Result<(), String> {
    if depth > 4 {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Skip hidden entries: VCS metadata, build dirs, editor temp files.
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk(root, &path, depth + 1, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("tex") {
            // Generated dumps can be enormous; reading one whole file just to
            // look for `\documentclass` is not worth it. Same cap the main
            // document detection uses.
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            let is_root = size <= 2 * 1024 * 1024
                && std::fs::read_to_string(&path)
                    .map(|s| s.contains("\\documentclass"))
                    .unwrap_or(false);
            let dir_rel = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            out.push(DocEntry {
                path,
                name,
                dir: dir_rel,
                is_root,
            });
        }
    }
    Ok(())
}

/// Read a document as UTF-8 (never lossy: a binary file is an error, not
/// mojibake in the editor).
pub fn read_document(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))
}

/// Save atomically: write a temp file next to the target, then rename.
///
/// The parent folder is created if it is missing, so saving into a folder that
/// was just created (or renamed back into place) does not fail with ENOENT.
pub fn save_document(path: &Path, contents: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("invalid path")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.tex".to_string());
    let tmp = dir.join(format!(".{file_name}.tmp"));

    std::fs::write(&tmp, contents).map_err(|e| format!("write {}: {e}", tmp.display()))?;

    // `std::fs::rename` replaces an existing file on Windows (MoveFileExW with
    // MOVEFILE_REPLACE_EXISTING) as well as on Unix. The old remove-then-rename
    // left a window in which the document did not exist at all, so a crash or a
    // file lock there lost it.
    std::fs::rename(&tmp, path).map_err(|e| format!("rename: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_tex_files_in_order() {
        let dir = std::env::temp_dir().join(format!("latexpad-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("chapters")).unwrap();
        std::fs::write(dir.join("a.tex"), "\\documentclass{article}").unwrap();
        std::fs::write(dir.join("chapters/b.tex"), "text").unwrap();
        std::fs::write(dir.join("notes.txt"), "ignored").unwrap();

        let docs = list_documents(&dir).unwrap();
        assert_eq!(docs.len(), 2);
        // The root document sorts first.
        assert!(docs[0].is_root);
        assert_eq!(docs[0].name, "a.tex");
        assert_eq!(docs[1].label(), "chapters/b.tex");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
