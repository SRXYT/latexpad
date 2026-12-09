//! Project-wide find and replace.
//!
//! Deliberately literal: the query is a plain string, not a pattern, and the
//! replacement is inserted verbatim. That is what the search panel's "All"
//! button promises, and it means a query containing `$` or `\` cannot be
//! reinterpreted as something else.

use std::path::{Path, PathBuf};

use crate::fold::Folded;

use serde::Serialize;

/// Extensions the panel can search, so replace touches the same files.
const EXTENSIONS: [&str; 4] = ["tex", "bib", "sty", "cls"];

/// Files above this size are skipped, as in search.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The tree walk stops here, like the sidebar's own limit.
const MAX_DEPTH: usize = 6;

/// What a replace run did.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ReplaceOutcome {
    /// Files rewritten.
    pub files: u32,
    /// Matches replaced, across all files.
    pub replacements: u32,
    /// Files that could not be rewritten, with the reason.
    pub errors: Vec<String>,
}

/// Replace every occurrence of `query` with `replacement` in the project.
///
/// `match_case` decides whether the search is case-sensitive; the replacement
/// is inserted as typed either way, which is what people expect from a
/// replace-all that preserves the word they typed.
pub fn replace_in_project(
    root: &Path,
    query: &str,
    replacement: &str,
    match_case: bool,
) -> Result<ReplaceOutcome, String> {
    if !root.is_dir() {
        return Err(format!("Not a folder: {}", root.display()));
    }
    if query.is_empty() {
        return Ok(ReplaceOutcome::default());
    }

    let mut files = Vec::new();
    collect(root, 0, &mut files)?;
    files.sort();

    let mut outcome = ReplaceOutcome::default();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let (rewritten, count) = replace_in_text(&text, query, replacement, match_case);
        if count == 0 {
            continue;
        }
        match write_atomically(&path, &rewritten) {
            Ok(()) => {
                outcome.files += 1;
                outcome.replacements += count as u32;
            }
            Err(error) => outcome.errors.push(format!("{}: {error}", path.display())),
        }
    }
    Ok(outcome)
}

/// Replace in one string; returns the new text and how many matches it had.
///
/// Offsets always come from the original string (see [`Folded`]), so text whose
/// lowercase is a different length — `İ`, `ẞ` — is handled without slicing mid
/// character. A match that would start inside such an expansion (the `i` of
/// `İ`) is not replaced, because it is not a character the user typed.
pub fn replace_in_text(
    text: &str,
    query: &str,
    replacement: &str,
    match_case: bool,
) -> (String, usize) {
    if query.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut count = 0;

    if match_case {
        while let Some(offset) = text[cursor..].find(query) {
            let start = cursor + offset;
            out.push_str(&text[cursor..start]);
            out.push_str(replacement);
            cursor = start + query.len();
            count += 1;
        }
    } else {
        let folded = Folded::new(text);
        let needle = crate::fold::fold_for_match(query);
        while let Some((start, end)) = folded.find(&needle, cursor) {
            out.push_str(&text[cursor..start]);
            out.push_str(replacement);
            cursor = end;
            count += 1;
        }
    }

    out.push_str(&text[cursor..]);
    (out, count)
}

/// Collect searchable files depth-first, skipping hidden entries and symlinks.
///
/// Replace-all writes to everything this returns, so following a symlinked
/// directory here means rewriting files outside the project.
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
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
            collect(&path, depth + 1, out)?;
            continue;
        }
        let searchable = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
            .unwrap_or(false);
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if searchable && size <= MAX_BYTES {
            out.push(path);
        }
    }
    Ok(())
}

/// Write through a temporary file in the same directory, then rename over the
/// original: a crash mid-write leaves the document as it was.
fn write_atomically(path: &Path, contents: &str) -> Result<(), String> {
    let dir = path.parent().ok_or("invalid path")?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.tex".to_string());
    let tmp = dir.join(format!(".{name}.replace.tmp"));
    std::fs::write(&tmp, contents).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    // Atomic on Windows as well: `fs::rename` replaces the destination, so the
    // old remove first was unnecessary and lost the file if the rename failed.
    std::fs::rename(&tmp, path).map_err(|e| format!("rename: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-replace-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn replaces_every_occurrence_and_counts_them() {
        let (text, count) = replace_in_text("AI and AI and again", "AI", "model", true);
        assert_eq!(count, 2);
        assert_eq!(text, "model and model and again");
    }

    #[test]
    fn case_insensitive_unless_asked_otherwise() {
        let (loose, n) = replace_in_text("Dataset dataset", "dataset", "corpus", false);
        assert_eq!((loose.as_str(), n), ("corpus corpus", 2));
        let (strict, n) = replace_in_text("Dataset dataset", "dataset", "corpus", true);
        assert_eq!((strict.as_str(), n), ("Dataset corpus", 1));
    }

    #[test]
    fn never_slices_through_a_multibyte_lowercase() {
        // `İ` lowercases to two chars: slicing the original at the folded
        // offset used to panic with "byte index 1 is not a char boundary".
        let (text, count) = replace_in_text("İstanbul", "i", "X", false);
        assert_eq!(count, 0);
        assert_eq!(text, "İstanbul");

        // A real match on the same line still happens, at correct offsets.
        let (text, count) = replace_in_text("İstanbul and Istanbul", "istanbul", "city", false);
        assert_eq!(count, 1);
        assert_eq!(text, "İstanbul and city");
    }

    #[test]
    fn rewrites_only_matching_files() {
        let dir = scratch("project");
        std::fs::write(dir.join("main.tex"), "the col\nroute\n").unwrap();
        std::fs::write(dir.join("notes.bib"), "@book{col,\n}\n").unwrap();
        std::fs::write(dir.join("keep.txt"), "col\n").unwrap();

        let outcome = replace_in_project(&dir, "col", "colour", true).unwrap();
        assert_eq!((outcome.files, outcome.replacements), (2, 2), "{outcome:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("main.tex")).unwrap(),
            "the colour\nroute\n"
        );
        assert!(std::fs::read_to_string(dir.join("notes.bib"))
            .unwrap()
            .contains("colour"));
        // Not a document, so untouched.
        assert_eq!(
            std::fs::read_to_string(dir.join("keep.txt")).unwrap(),
            "col\n"
        );
        assert!(outcome.errors.is_empty());
    }
}
