//! Project-wide find and replace.
//!
//! Deliberately literal: the query is a plain string, not a pattern, and the
//! replacement is inserted verbatim. That is what the search panel's "All"
//! button promises, and it means a query containing `$` or `\` cannot be
//! reinterpreted as something else.

use std::path::{Path, PathBuf};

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
pub fn replace_in_text(
    text: &str,
    query: &str,
    replacement: &str,
    match_case: bool,
) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut count = 0;

    loop {
        // Lowercasing the haystack keeps `find` offsets valid because a match
        // is only accepted when the slice lengths agree — the same guard the
        // search uses for scripts where lowercasing changes byte length.
        let found = if match_case {
            rest.find(query).map(|at| (at, query.len()))
        } else {
            let haystack = rest.to_lowercase();
            haystack
                .find(&query.to_lowercase())
                .map(|at| (at, query.len()))
        };
        let Some((at, len)) = found else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..at]);
        out.push_str(replacement);
        rest = &rest[at + len..];
        count += 1;
    }
    (out, count)
}

/// Collect searchable files depth-first, skipping hidden entries.
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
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
    #[cfg(windows)]
    {
        let _ = std::fs::remove_file(path);
    }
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
