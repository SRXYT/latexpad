//! Full-text search across a project's text documents.
//!
//! Scoped on purpose: this feeds a search box that runs while the user types,
//! so it walks the same shallow tree the sidebar shows, reads only the
//! extensions the editor can open, and skips anything large. Matching is
//! case-insensitive and reports one row per matching line, which is what the
//! results list shows.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::fold::Folded;

/// Extensions worth reading: the files the editor can open.
const EXTENSIONS: [&str; 4] = ["tex", "bib", "sty", "cls"];

/// Files above this size are skipped — a search runs on every keystroke.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The tree walk stops here, like the sidebar's own limit.
const MAX_DEPTH: usize = 6;

/// One matching line of one file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchHit {
    /// Absolute path, as every other command returns it.
    pub path: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column of the first match, in UTF-16 units — the units
    /// CodeMirror counts in, so the editor can jump without converting.
    pub column: u32,
    /// Length of the first match, in UTF-16 units.
    pub length: u32,
    /// The line as it reads on screen, with its leading whitespace removed.
    pub preview: String,
    /// How much leading whitespace was removed, so a result can be indented
    /// like the source it came from.
    pub indent: u32,
    /// Matches on this line.
    pub count: u32,
}

/// Search `root` for `query`, newest-free and case-insensitive.
///
/// Returns at most `limit` rows, ordered by path and then by line, so repeated
/// keystrokes keep the list stable rather than reshuffling it.
pub fn search_project(root: &Path, query: &str, limit: usize) -> Result<Vec<SearchHit>, String> {
    if !root.is_dir() {
        return Err(format!("Not a folder: {}", root.display()));
    }
    let needle = crate::fold::fold_for_match(query.trim());
    if needle.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    collect(root, 0, &mut files)?;
    files.sort();

    let mut hits = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // unreadable or not UTF-8: not a document
        };
        let shown = path.to_string_lossy().into_owned();
        for (index, line) in text.lines().enumerate() {
            let hits_here = matches_in(line, &needle);
            if hits_here.is_empty() {
                continue;
            }
            let first = hits_here[0];
            let indent_chars = line.chars().take_while(|c| c.is_whitespace()).count();
            hits.push(SearchHit {
                path: shown.clone(),
                line: index as u32 + 1,
                column: first.0,
                length: first.1,
                preview: line.trim_start().to_string(),
                indent: indent_chars as u32,
                count: hits_here.len() as u32,
            });
            if hits.len() >= limit {
                return Ok(hits);
            }
        }
    }
    Ok(hits)
}

/// Collect searchable files depth-first, skipping hidden entries, build output
/// and symlinks — the same rule the sidebar uses.
///
/// `path.is_dir()` follows symlinks, which let a project containing
/// `refs -> ~/shared` search (and replace-all rewrite) files outside the folder.
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    // One unreadable folder must not fail the whole search.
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
        if !searchable {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if size > MAX_BYTES {
            continue;
        }
        out.push(path);
    }
    Ok(())
}

/// Every match of `needle` (already lower-case) in `line`, as
/// `(column, length)` in UTF-16 units, 1-based column.
///
/// Offsets come from the original line via [`Folded`], so a line containing a
/// character whose lowercase is a different length (`İ`, `ẞ`) is still
/// searched — and still found — instead of silently falling back to a
/// case-sensitive scan.
fn matches_in(line: &str, needle: &str) -> Vec<(u32, u32)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let folded = Folded::new(line);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((start, end)) = folded.find(needle, from) {
        found.push((utf16_len(&line[..start]) + 1, utf16_len(&line[start..end])));
        // `max` guards against a zero-width match looping forever.
        from = end.max(start + 1);
    }
    found
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-search-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_lines_and_reports_utf16_columns() {
        let dir = scratch("basic");
        std::fs::write(dir.join("main.tex"), "intro\n  The dataset is Synthetic.\n").unwrap();
        std::fs::write(dir.join("refs.bib"), "@book{synthetic2025,\n}\n").unwrap();

        let hits = search_project(&dir, "synthetic", 100).unwrap();
        assert_eq!(hits.len(), 2, "one row per matching line: {hits:?}");
        assert_eq!(hits[0].path, dir.join("main.tex").to_string_lossy());
        assert_eq!(hits[0].line, 2);
        // Two spaces of indent, then "The dataset is " before the match.
        assert_eq!(hits[0].column, 18);
        assert_eq!(hits[0].length, 9);
        assert_eq!(hits[0].preview, "The dataset is Synthetic.");
        assert_eq!(hits[0].indent, 2);
        assert_eq!(hits[1].path, dir.join("refs.bib").to_string_lossy());
        assert_eq!(hits[1].line, 1);
    }

    #[test]
    fn counts_repeats_on_one_line_and_skips_other_extensions() {
        let dir = scratch("counts");
        // "again" would match too: the search is substring-based, like a find box.
        std::fs::write(dir.join("a.tex"), "AI and AI here\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "AI\n").unwrap();
        std::fs::write(dir.join(".hidden.tex"), "AI\n").unwrap();

        let hits = search_project(&dir, "AI", 100).unwrap();
        assert_eq!(
            hits.len(),
            1,
            "only .tex counts, hidden files skipped: {hits:?}"
        );
        assert_eq!(hits[0].count, 2);
        assert_eq!(hits[0].column, 1);
    }

    #[test]
    fn finds_matches_on_lines_whose_lowercase_changes_length() {
        let dir = scratch("fold");
        std::fs::write(dir.join("a.tex"), "İstanbul is here\n").unwrap();
        // The word after the dotless capital is still found, case-insensitively.
        let hits = search_project(&dir, "HERE", 10).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].column, 13);
        // `column` counts UTF-16 units, so compare characters, not bytes: `İ`
        // is one column but two bytes.
        let tail: String = hits[0].preview.chars().skip(12).take(4).collect();
        assert_eq!(tail, "here");
    }

    #[test]
    fn honours_the_limit() {
        let dir = scratch("limit");
        let body = (0..10)
            .map(|n| format!("term {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("many.tex"), body).unwrap();
        assert_eq!(search_project(&dir, "term", 4).unwrap().len(), 4);
        assert!(search_project(&dir, "   ", 4).unwrap().is_empty());
    }
}
