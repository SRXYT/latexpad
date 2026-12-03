//! The document outline: the sectioning headings of a LaTeX project.
//!
//! Scoped on purpose, like the search index. This feeds the outline pane that
//! the user scans instead of scrolling a long document, so it reads what a
//! human would read: the seven sectioning commands, their titles as written,
//! and nothing that is commented out or sits inside a verbatim block. Parsing
//! is line-based — a heading whose brace group never closes on its own line is
//! dropped rather than swallowing the rest of the file — which keeps the
//! result stable while the document is being typed.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// The seven sectioning commands and the level each reports. Matching takes
/// the whole run of letters after the backslash, so `section` never matches
/// the tail of `subsection`.
const SECTIONS: [(&str, u8); 7] = [
    ("subsubsection", 5),
    ("subparagraph", 7),
    ("subsection", 4),
    ("section", 3),
    ("chapter", 2),
    ("paragraph", 6),
    ("part", 1),
];

/// Only `.tex` files carry headings; a `.sty` or `.bib` has none.
const EXTENSION: &str = "tex";

/// The tree walk stops here, like the sidebar's own limit.
const MAX_DEPTH: usize = 6;

/// Files above this size are skipped: generated tables and the like are not
/// part of the outline.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// A verbatim block opens here; nothing up to its close is a heading.
const VERBATIM_BEGIN: &str = "\\begin{verbatim}";

/// ...and closes here.
const VERBATIM_END: &str = "\\end{verbatim}";

/// One sectioning heading of one file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutlineEntry {
    /// Absolute path of the file the heading is in. `outline_of` leaves this
    /// empty; `outline_of_project` fills it in.
    pub path: String,
    /// 1-based line number the command starts on.
    pub line: u32,
    /// Nesting depth: 1 part, 2 chapter, 3 section, 4 subsection,
    /// 5 subsubsection, 6 paragraph, 7 subparagraph.
    pub level: u8,
    /// Command name without the backslash and without any star, e.g.
    /// "section".
    pub command: String,
    /// Heading text, outer braces removed, whitespace collapsed, LaTeX
    /// otherwise intact so the pane can show markup the author wrote.
    pub title: String,
}

/// Every heading in `text`, in document order.
///
/// `path` is left empty: the caller knows which file it read.
pub fn outline_of(text: &str) -> Vec<OutlineEntry> {
    let mut entries = Vec::new();
    let mut verbatim = false;
    for (index, raw) in text.lines().enumerate() {
        let line = code_part(raw);
        let number = index as u32 + 1;

        if verbatim {
            if line.contains(VERBATIM_END) {
                verbatim = false;
            }
            continue;
        }

        // A block opening mid-line still ends the search there; if it does not
        // close on the same line the rest of the file up to \end{verbatim} is
        // body text, not headings.
        match line.find(VERBATIM_BEGIN) {
            Some(at) => {
                scan_line(&line[..at], number, &mut entries);
                if !line[at..].contains(VERBATIM_END) {
                    verbatim = true;
                }
            }
            None => scan_line(line, number, &mut entries),
        }
    }
    entries
}

/// The headings of every `.tex` file under `root`.
///
/// Files are read in path order so the outline does not reshuffle between
/// calls; unreadable files and directories are skipped, since one bad file
/// should not cost the user the whole outline.
pub fn outline_of_project(root: &Path) -> Result<Vec<OutlineEntry>, String> {
    if !root.is_dir() {
        return Err(format!("Not a folder: {}", root.display()));
    }

    let mut files = Vec::new();
    collect(root, 0, &mut files);
    files.sort();

    let mut entries = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // unreadable or not UTF-8: not a document
        };
        let shown = path.to_string_lossy().into_owned();
        for mut entry in outline_of(&text) {
            entry.path = shown.clone();
            entries.push(entry);
        }
    }
    Ok(entries)
}

/// Collect `.tex` files depth-first, skipping hidden entries and oversized
/// files — the same rule the sidebar uses.
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // a directory we cannot read is one we cannot outline
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect(&path, depth + 1, out);
            continue;
        }
        let is_tex = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(EXTENSION))
            .unwrap_or(false);
        if !is_tex {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if size > MAX_BYTES {
            continue;
        }
        out.push(path);
    }
}

/// Append every heading command on one line.
fn scan_line(line: &str, number: u32, out: &mut Vec<OutlineEntry>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        i += 1;
        let name_start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let name = &line[name_start..i];
        let Some(&(command, level)) = SECTIONS.iter().find(|(c, _)| *c == name) else {
            continue;
        };

        // A star marks an unnumbered heading; it changes nothing for us.
        let mut at = i;
        if bytes.get(at) == Some(&b'*') {
            at += 1;
        }
        let Some(title) = first_group(&line[at..]) else {
            continue; // unterminated on this line: not a heading after all
        };
        let title = collapse(&title);
        if title.is_empty() {
            continue;
        }
        out.push(OutlineEntry {
            path: String::new(),
            line: number,
            level,
            command: command.to_string(),
            title,
        });
    }
}

/// The contents of the first brace group in `text`, with the outer braces
/// removed and inner ones kept, so `A \emph{bold} idea` survives intact.
///
/// `None` when there is no group or it does not close on this line.
fn first_group(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let start = text.find('{')?;
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            // Skip the escaped character, so `\{` and `\}` do not count as
            // group delimiters.
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[start + 1..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// `line` up to its first unescaped `%`, so a commented-out heading is never
/// reported.
fn code_part(line: &str) -> &str {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] != b'%' {
            continue;
        }
        // An odd run of backslashes escapes the percent, making it a literal
        // sign: `50\%` keeps the rest of the line.
        let mut slashes = 0;
        while i > slashes && bytes[i - slashes - 1] == b'\\' {
            slashes += 1;
        }
        if slashes % 2 == 0 {
            return &line[..i];
        }
    }
    line
}

/// Collapse runs of whitespace — including the newlines and indentation a
/// source heading often wraps — into single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-outline-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reports_levels_lines_and_titles() {
        let text = "\\documentclass{article}\n\
                    \\part{Opening}\n\
                    \\chapter{Foundations}\n\
                    \\section{A \\emph{bold} idea}\n\
                    \\subsection*{Starred}\n\
                    \\subsubsection{Deep}\n\
                    \\paragraph{Small}\n\
                    \\subparagraph{Tiny}\n";
        let entries = outline_of(text);
        assert_eq!(entries.len(), 7, "one entry per command: {entries:?}");
        assert_eq!(
            entries.iter().map(|e| e.level).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5, 6, 7]
        );
        assert_eq!(
            entries.iter().map(|e| e.line).collect::<Vec<_>>(),
            vec![2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(entries[2].command, "section");
        // Nesting is kept, only the outer braces are removed.
        assert_eq!(entries[2].title, "A \\emph{bold} idea");
        // The star is dropped from the command, and from nowhere else.
        assert_eq!(entries[3].command, "subsection");
        assert_eq!(entries[3].title, "Starred");
        assert!(entries.iter().all(|e| e.path.is_empty()));
    }

    #[test]
    fn ignores_comments_verbatim_and_unterminated_groups() {
        let text = "\\section{Real}\n\
                    % \\section{Ghost}\n\
                    50\\% of \\section{Percent}\n\
                      \\section{  Spaced   out  } % \\section{Trailing}\n\
                    \\begin{verbatim}\n\
                    \\section{In verbatim}\n\
                    \\end{verbatim}\n\
                    \\section{Unterminated\n\
                    \\section{Next}\n";
        let entries = outline_of(text);
        let titles: Vec<&str> = entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Real", "Percent", "Spaced out", "Next"],
            "comment, verbatim and unterminated headings are skipped: {entries:?}"
        );
        assert_eq!(entries[2].line, 4);
        assert_eq!(entries[3].line, 9);
    }

    #[test]
    fn walks_subdirectories_in_path_order() {
        let dir = scratch("project");
        std::fs::create_dir_all(dir.join("sub/deep")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("main.tex"), "\\section{Main}\n").unwrap();
        std::fs::write(dir.join("sub/a.tex"), "\\subsection{Sub}\n").unwrap();
        std::fs::write(dir.join("sub/deep/b.tex"), "\\subsubsection{Deep}\n").unwrap();
        std::fs::write(dir.join(".hidden/c.tex"), "\\section{Hidden}\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "\\section{Text}\n").unwrap();

        let entries = outline_of_project(&dir).unwrap();
        let titles: Vec<&str> = entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Main", "Sub", "Deep"],
            "only .tex, hidden entries skipped, path order: {entries:?}"
        );
        assert_eq!(
            entries[0].path,
            dir.join("main.tex").to_string_lossy(),
            "each entry knows the file it came from"
        );
        assert_eq!(
            entries[2].path,
            dir.join("sub/deep/b.tex").to_string_lossy()
        );
        assert!(entries[2].path.ends_with("b.tex"));

        let missing = dir.join("nope");
        assert_eq!(
            outline_of_project(&missing).unwrap_err(),
            format!("Not a folder: {}", missing.display())
        );
    }
}
