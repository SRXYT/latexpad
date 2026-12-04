//! BibTeX key and metadata extraction for citation completion.
//!
//! Scoped on purpose: this feeds `\cite{...}` completion, which runs while the
//! user types, so it walks the same shallow tree the sidebar shows, reads only
//! `.bib` files, and skips anything large. Parsing is deliberately forgiving —
//! a half-typed entry in the middle of a project must never break completion,
//! so malformed input is ignored rather than reported. Only the four fields a
//! completion row shows are kept; the rest of each entry is discarded.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Files above this size are skipped — completion runs on every keystroke.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The tree walk stops here, like the sidebar's own limit.
const MAX_DEPTH: usize = 6;

/// One citation key with the metadata a completion row shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BibEntry {
    /// Citation key, e.g. `ojas_enterprise_2025`.
    pub key: String,
    /// Entry type lowercased, e.g. `"article"`.
    pub kind: String,
    /// First author surname if an `author = {...}` field exists, else `""`.
    pub author: String,
    /// `year = {...}`, or the year inside `date = {2024-05}`, else `""`.
    pub year: String,
    /// Title field with its braces stripped, else `""`.
    pub title: String,
}

/// What a scan at one `@` found.
enum Scan {
    /// A usable entry, plus the index to resume scanning from.
    Entry(BibEntry, usize),
    /// An entry we deliberately drop (@comment, @preamble, @string, empty key),
    /// plus the index to resume scanning from.
    Ignored(usize),
    /// Not an entry at all; the caller advances one character.
    Malformed,
}

/// Every well-formed entry in `text`, in the order they appear.
///
/// Anything that does not parse is skipped silently, so a truncated or
/// typo-ridden `.bib` still yields whatever completion can use.
pub fn entries_in(text: &str) -> Vec<BibEntry> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] != '@' {
            at += 1;
            continue;
        }
        match scan_entry(&chars, at) {
            Scan::Entry(entry, next) => {
                out.push(entry);
                at = next;
            }
            Scan::Ignored(next) => at = next,
            Scan::Malformed => at += 1,
        }
    }
    out
}

/// Every `.bib` entry under `root`, sorted by key and de-duplicated.
///
/// Hidden entries and files over `MAX_BYTES` are skipped, as are unreadable
/// files. When two files define the same key the first one encountered wins,
/// which after sorting means the shallowest, alphabetically first path.
pub fn project_bib_entries(root: &Path) -> Result<Vec<BibEntry>, String> {
    if !root.is_dir() {
        return Err(format!("Not a folder: {}", root.display()));
    }
    let mut files = Vec::new();
    collect(root, 0, &mut files);
    files.sort();

    let mut entries = Vec::new();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // unreadable or not UTF-8: not a bibliography
        };
        entries.extend(entries_in(&text));
    }

    // BibTeX keys are case-insensitive, so sort and de-duplicate on the same
    // folded key — a case-sensitive set left `Zeta` and `zeta` both in the list.
    entries.sort_by_key(|entry| entry.key.to_lowercase());
    let mut seen = std::collections::HashSet::new();
    entries.retain(|entry| seen.insert(entry.key.to_lowercase()));
    Ok(entries)
}

/// Collect `.bib` files depth-first, skipping hidden entries and huge files.
fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return; // unreadable directory: nothing to offer completion
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            collect(&path, depth + 1, out);
            continue;
        }
        let is_bib = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("bib"))
            .unwrap_or(false);
        if !is_bib {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if size > MAX_BYTES {
            continue;
        }
        out.push(path);
    }
}

/// Scan one entry starting at the `@` at `start`.
fn scan_entry(chars: &[char], start: usize) -> Scan {
    let mut i = start + 1;
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '-') {
        i += 1;
    }
    if i == name_start {
        return Scan::Malformed;
    }
    let kind: String = chars[name_start..i]
        .iter()
        .collect::<String>()
        .to_lowercase();

    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    let open = match chars.get(i) {
        Some('{') => '{',
        Some('(') => '(',
        _ => return Scan::Malformed,
    };
    let body_start = i + 1;
    let Some(body_end) = matching_close(chars, body_start, open) else {
        return Scan::Malformed;
    };
    let next = body_end + 1;

    // These carry no citation key, so they would only pollute completion.
    if kind == "comment" || kind == "preamble" || kind == "string" {
        return Scan::Ignored(next);
    }

    let body = &chars[body_start..body_end];
    let key_end = body.iter().position(|&c| c == ',').unwrap_or(body.len());
    let key: String = body[..key_end]
        .iter()
        .collect::<String>()
        .trim()
        .to_string();
    // No key, or a key that swallowed a brace: not something `\cite` can use.
    if key.is_empty() || key.contains(['{', '}', '"']) {
        return Scan::Ignored(next);
    }

    let fields = if key_end < body.len() {
        parse_fields(&body[key_end + 1..])
    } else {
        Vec::new()
    };

    Scan::Entry(
        BibEntry {
            key,
            kind,
            author: field(&fields, "author")
                .map(first_author)
                .unwrap_or_default(),
            year: year_of(&fields),
            title: field(&fields, "title").map(clean).unwrap_or_default(),
        },
        next,
    )
}

/// Index of the delimiter closing the value opened just before `from`.
///
/// Honours nested braces, quoted strings and backslash escapes, so a value may
/// span lines and contain unbalanced-looking text like `{The {AI} study}`.
fn matching_close(chars: &[char], from: usize, open: char) -> Option<usize> {
    let close = if open == '{' { '}' } else { ')' };
    let mut depth = 1usize;
    let mut braces = 0usize;
    let mut i = from;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                i += 2;
                continue;
            }
            '"' => {
                // Only treat it as a quoted string when it actually closes;
                // otherwise a stray quote would swallow the rest of the file.
                if let Some(end) = closing_quote(chars, i + 1) {
                    i = end + 1;
                    continue;
                }
            }
            '{' => braces += 1,
            '}' if braces > 0 => braces -= 1,
            c if c == close && braces == 0 => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            c if c == open && braces == 0 => depth += 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// Index of the quote closing a string whose content starts at `from`.
fn closing_quote(chars: &[char], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = from;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '"' if depth == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Parse `name = value` pairs, comma-separated, up to the end of the entry.
fn parse_fields(body: &[char]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        while i < body.len() && (body[i].is_whitespace() || body[i] == ',') {
            i += 1;
        }
        if i >= body.len() {
            break;
        }
        let name_start = i;
        while i < body.len() && (body[i].is_alphanumeric() || body[i] == '_' || body[i] == '-') {
            i += 1;
        }
        if i == name_start {
            skip_field(body, &mut i);
            continue;
        }
        let name = body[name_start..i]
            .iter()
            .collect::<String>()
            .to_lowercase();
        while i < body.len() && body[i].is_whitespace() {
            i += 1;
        }
        if body.get(i) != Some(&'=') {
            skip_field(body, &mut i);
            continue;
        }
        i += 1;
        while i < body.len() && body[i].is_whitespace() {
            i += 1;
        }
        out.push((name, read_value(body, &mut i)));
    }
    out
}

/// Read one value at `i`, leaving `i` just past it.
fn read_value(body: &[char], i: &mut usize) -> String {
    match body.get(*i) {
        Some('{') => {
            let start = *i + 1;
            let mut depth = 1usize;
            *i += 1;
            while *i < body.len() {
                match body[*i] {
                    '\\' => {
                        *i += 2;
                        continue;
                    }
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                *i += 1;
            }
            let end = (*i).min(body.len());
            let value = body[start..end].iter().collect();
            if *i < body.len() {
                *i += 1; // past the closing brace
            }
            value
        }
        Some('"') => {
            let start = *i + 1;
            let mut depth = 0usize;
            *i += 1;
            while *i < body.len() {
                match body[*i] {
                    '\\' => {
                        *i += 2;
                        continue;
                    }
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    '"' if depth == 0 => break,
                    _ => {}
                }
                *i += 1;
            }
            let end = (*i).min(body.len());
            let value = body[start..end].iter().collect();
            if *i < body.len() {
                *i += 1; // past the closing quote
            }
            value
        }
        _ => {
            // A bare value (a number, or a @string macro name) ends at a comma.
            let start = *i;
            while *i < body.len() && body[*i] != ',' {
                *i += 1;
            }
            body[start..*i]
                .iter()
                .collect::<String>()
                .trim()
                .to_string()
        }
    }
}

/// Move `i` past the next top-level comma.
fn skip_field(body: &[char], i: &mut usize) {
    while *i < body.len() && body[*i] != ',' {
        match body[*i] {
            '{' => {
                let mut depth = 1usize;
                *i += 1;
                while *i < body.len() && depth > 0 {
                    match body[*i] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    *i += 1;
                }
                continue;
            }
            _ => *i += 1,
        }
    }
    if *i < body.len() {
        *i += 1;
    }
}

/// The first value stored under `name`, if the field is present.
fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Collapse a value to one display line and drop BibTeX's grouping braces.
///
/// LaTeX escapes are left untouched: `{\'E}cole` becomes `\'Ecole`, which the
/// UI can render as written.
fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|c| *c != '{' && *c != '}')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Surname of the first author in an `author` value.
///
/// `Last, First and Other, Name` yields `Last`; a form without commas, like
/// `John Smith and Jane Doe`, yields the last word of the first name.
fn first_author(value: &str) -> String {
    let cleaned = clean(value);
    let mut first = Vec::new();
    for word in cleaned.split_whitespace() {
        if word.eq_ignore_ascii_case("and") {
            break;
        }
        first.push(word);
    }
    let first = first.join(" ");
    match first.find(',') {
        Some(comma) => first[..comma].trim().to_string(),
        None => first.rsplit(' ').next().unwrap_or("").to_string(),
    }
}

/// `year`, falling back to the year inside `date = {2024-05}`.
fn year_of(fields: &[(String, String)]) -> String {
    if let Some(year) = field(fields, "year") {
        let year = clean(year);
        if !year.is_empty() {
            return year;
        }
    }
    field(fields, "date")
        .and_then(|date| first_four_digits(&clean(date)))
        .unwrap_or_default()
}

/// The first run of exactly four digits in `text`, if any.
fn first_four_digits(text: &str) -> Option<String> {
    let mut run = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            run.push(c);
            if run.len() > 4 {
                run.clear();
            }
        } else {
            if run.len() == 4 {
                return Some(run);
            }
            run.clear();
        }
    }
    if run.len() == 4 {
        Some(run)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("latexpad-bib-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_entries_with_nested_braces_and_last_first_authors() {
        let text = r#"
@article{ojas_enterprise_2025,
  author = {Ojas, Priya and Rao, Meera},
  title  = {The {AI} Study},
  year   = {2025},
  journal = {Journal of Things}
}

@book{knuth1984,
  author = "Knuth, Donald",
  title  = "The {\TeX}book",
  date   = {1984-01}
}
"#;
        let entries = entries_in(text);
        assert_eq!(entries.len(), 2, "two entries: {entries:?}");
        assert_eq!(entries[0].key, "ojas_enterprise_2025");
        assert_eq!(entries[0].kind, "article");
        assert_eq!(entries[0].author, "Ojas");
        assert_eq!(entries[0].year, "2025");
        assert_eq!(entries[0].title, "The AI Study");
        assert_eq!(entries[1].key, "knuth1984");
        assert_eq!(entries[1].kind, "book");
        assert_eq!(entries[1].author, "Knuth");
        assert_eq!(entries[1].year, "1984", "year comes from date");
        assert_eq!(entries[1].title, "The \\TeXbook");
    }

    #[test]
    fn ignores_special_entries_and_survives_malformed_input() {
        let text = r#"
@string{jnl = "Journal"}
@preamble{"\newcommand{\foo}{bar}"}
@comment{this is ignored}
@article{good_one, title = {Real}, year = {2020}}
@article{, title = {No Key}}
@article{broken, title = {Unclosed}
@article{also_bad title = {no equals}}
"#;
        let entries = entries_in(text);
        assert_eq!(entries.len(), 1, "only good_one survives: {entries:?}");
        assert_eq!(entries[0].key, "good_one");
        assert_eq!(entries[0].title, "Real");
    }

    #[test]
    fn project_walk_sorts_dedupes_and_skips_hidden_folders() {
        let dir = scratch("project");
        // `a_refs.bib` sorts before `zsub/more.bib`, so its Zeta must win.
        std::fs::create_dir_all(dir.join("zsub")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(
            dir.join("a_refs.bib"),
            "@article{Zeta, title = {First Zeta}}\n@article{alpha, title = {Alpha}}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("zsub").join("more.bib"),
            "@article{Zeta, title = {Second Zeta}}\n@book{beta, title = {Beta}}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".hidden").join("secret.bib"),
            "@article{hidden_key, title = {Hidden}}\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), "@article{txt, title = {No}}\n").unwrap();

        let entries = project_bib_entries(&dir).unwrap();
        let keys: Vec<&str> = entries.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(
            keys,
            vec!["alpha", "beta", "Zeta"],
            "sorted, deduped: {keys:?}"
        );
        assert_eq!(entries[2].title, "First Zeta", "first file wins");
        assert!(project_bib_entries(&dir.join("missing")).is_err());
    }
}
