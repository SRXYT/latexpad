//! Folding ranges for the source pane.
//!
//! The gutter asks for ranges after every edit, so this is a line scanner, not
//! a parser: an author folding a paper wants environments and sections
//! collapsed, and keeping a full syntax tree in step with a keystroke costs
//! more than it buys.
//!
//! Two independent structures produce ranges. Environments nest by name, from
//! their `\begin{…}` line to the matching `\end{…}` line. Sections nest by
//! level, from the heading to the line before the next heading of the same or
//! a higher level. They are scanned in one pass because a heading may sit
//! inside an environment and an environment may straddle two sections; only
//! the emitted ranges are combined.
//!
//! Everything is byte-indexed over ASCII delimiters (`\`, `{`, `}`, `[`, `]`),
//! which can never occur inside a UTF-8 continuation byte, so slices always
//! land on character boundaries.

/// A foldable region. Line numbers are zero-based indexes into the slice passed
/// to [`compute`]; `end_line` is the region's last line, so a two-line region
/// has `end_line == start_line + 1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldRange {
    pub start_line: usize,
    pub end_line: usize,
    pub label: String,
}

/// A one-line region hides nothing, so it gets no marker.
const MIN_LINES: usize = 2;

/// The gutter has room for a glance, not a sentence.
const LABEL_CHARS: usize = 40;

/// Everything that can change which regions are open, found on one line.
enum Token {
    Begin(String),
    End(String),
    Heading { level: u8, label: String },
}

#[derive(Clone, Debug)]
struct Env {
    name: String,
    start: usize,
}

#[derive(Clone, Debug)]
struct Section {
    level: u8,
    start: usize,
    label: String,
}

/// Folding ranges for the whole document, ordered by start line, outermost
/// first when two regions begin on the same line.
pub fn compute(lines: &[String]) -> Vec<FoldRange> {
    let Some(last_line) = lines.len().checked_sub(1) else {
        return Vec::new();
    };

    let mut ranges = Vec::new();
    let mut environments: Vec<Env> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        for token in scan(line) {
            match token {
                Token::Begin(name) => environments.push(Env { name, start: index }),
                Token::End(name) => {
                    close_environment(&mut environments, &name, index, &mut ranges);
                }
                Token::Heading { level, label } => {
                    // A new heading ends every open section it outranks. The
                    // region stops on the line before the heading itself, so
                    // the heading stays visible above its folded body.
                    let end = index.saturating_sub(1);
                    while sections.last().is_some_and(|open| open.level >= level) {
                        if let Some(open) = sections.pop() {
                            push_range(&mut ranges, open.start, end, &open.label);
                        }
                    }
                    sections.push(Section {
                        level,
                        start: index,
                        label,
                    });
                }
            }
        }
    }

    // A section with no rival later in the file runs to the end of the
    // document, which is what an author expects of the last chapter.
    while let Some(open) = sections.pop() {
        push_range(&mut ranges, open.start, last_line, &open.label);
    }

    // Read order, and for equal starts the wider region first, so a view can
    // nest ranges without knowing how deep they are.
    ranges.sort_by(|a, b| {
        a.start_line
            .cmp(&b.start_line)
            .then(b.end_line.cmp(&a.end_line))
    });
    ranges
}

fn push_range(out: &mut Vec<FoldRange>, start: usize, end: usize, label: &str) {
    if end.saturating_sub(start) + 1 >= MIN_LINES {
        out.push(FoldRange {
            start_line: start,
            end_line: end,
            label: shorten(label),
        });
    }
}

/// Close the region named `name`, recovering from an `\end` that does not
/// match the innermost open environment.
///
/// Converting a mismatched `\end` into a fold that spans it would hide the very
/// line that proves the document is malformed, so instead the nearest matching
/// open is closed, anything opened inside it is dropped, and a wholly unknown
/// name closes the innermost region. Dropped regions never emit: there is no
/// end line that belongs to them.
fn close_environment(open: &mut Vec<Env>, name: &str, line: usize, out: &mut Vec<FoldRange>) {
    match open.iter().rposition(|env| env.name == name) {
        Some(at) => {
            open.truncate(at + 1);
            if let Some(env) = open.pop() {
                push_range(out, env.start, line, &env.name);
            }
        }
        None => {
            if let Some(env) = open.pop() {
                push_range(out, env.start, line, &env.name);
            }
        }
    }
}

/// Fold labels are single-line gutter text, so truncate by characters rather
/// than bytes: a multibyte title must not be cut mid-character.
fn shorten(text: &str) -> String {
    match text.char_indices().nth(LABEL_CHARS) {
        Some((cut, _)) => text[..cut].to_string(),
        None => text.to_string(),
    }
}

/// The commands that fold, extracted from one line with comments removed.
fn scan(line: &str) -> Vec<Token> {
    let code = match comment_start(line) {
        Some(at) => &line[..at],
        None => line,
    };
    let bytes = code.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let name_start = i + 1;
        let mut end = name_start;
        while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
            end += 1;
        }
        // A control symbol (`\\`, `\%`, `\{`) has no name and folds nothing.
        if end == name_start {
            i += 1;
            continue;
        }
        let name = &code[name_start..end];

        match name {
            "begin" | "end" => {
                let Some((inner, next)) = group(code, skip_space(code, end)) else {
                    i = end;
                    continue;
                };
                let environment = inner.trim();
                if !environment.is_empty() {
                    tokens.push(if name == "begin" {
                        Token::Begin(environment.to_string())
                    } else {
                        Token::End(environment.to_string())
                    });
                }
                i = next;
            }
            _ => {
                if let Some(level) = section_level(name) {
                    if let Some((title, next)) = heading_title(code, end) {
                        let label = if title.is_empty() {
                            name.to_string()
                        } else {
                            title
                        };
                        tokens.push(Token::Heading { level, label });
                        i = next;
                        continue;
                    }
                }
                i = end;
            }
        }
    }

    tokens
}

fn section_level(name: &str) -> Option<u8> {
    match name {
        "section" => Some(1),
        "subsection" => Some(2),
        "subsubsection" => Some(3),
        _ => None,
    }
}

/// Byte offset of the first unescaped `%`, if the line has a comment.
///
/// The percent is escaped only by an odd run of backslashes, so `\%` is text
/// but `\\%` is a line break followed by a comment.
fn comment_start(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut backslashes = 0usize;
    for (at, &byte) in bytes.iter().enumerate() {
        match byte {
            b'\\' => backslashes += 1,
            b'%' => {
                if backslashes.is_multiple_of(2) {
                    return Some(at);
                }
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
    }
    None
}

fn skip_space(code: &str, mut at: usize) -> usize {
    let bytes = code.as_bytes();
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// The contents of the brace group opening at `at`, and the index just past
/// its closing brace.
fn group(code: &str, at: usize) -> Option<(&str, usize)> {
    let bytes = code.as_bytes();
    if bytes.get(at) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    for (offset, &byte) in bytes[at..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    let open = at + 1;
                    let close = at + offset;
                    return Some((&code[open..close], close + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// Index just past the `]` that closes the optional argument opening at `at`.
/// Braces are tracked so `[{a]b}]`, a title containing a bracket, stays whole.
fn skip_bracket(code: &str, at: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut braces = 0usize;
    for (offset, &byte) in bytes[at..].iter().enumerate() {
        match byte {
            b'{' => braces += 1,
            b'}' => braces = braces.saturating_sub(1),
            b']' if braces == 0 => return Some(at + offset + 1),
            _ => {}
        }
    }
    None
}

/// The title of a heading whose command name ends at `after`.
///
/// Handles `\section*` and `\section[short]{Title}`: the starred form is still
/// a heading, and the optional argument is a running head rather than what the
/// reader sees.
fn heading_title(code: &str, after: usize) -> Option<(String, usize)> {
    let bytes = code.as_bytes();
    let mut at = skip_space(code, after);
    if bytes.get(at) == Some(&b'*') {
        at = skip_space(code, at + 1);
    }
    if bytes.get(at) == Some(&b'[') {
        at = skip_space(code, skip_bracket(code, at)?);
    }
    let (title, next) = group(code, at)?;
    Some((title.trim().to_string(), next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folds(source: &str) -> Vec<FoldRange> {
        let lines: Vec<String> = source.lines().map(str::to_string).collect();
        compute(&lines)
    }

    fn fold(start: usize, end: usize, label: &str) -> FoldRange {
        FoldRange {
            start_line: start,
            end_line: end,
            label: label.to_string(),
        }
    }

    #[test]
    fn environment_folds_to_its_end() {
        let ranges = folds("\\begin{itemize}\n\\item a\n\\item b\n\\end{itemize}");
        assert_eq!(ranges, vec![fold(0, 3, "itemize")]);
    }

    #[test]
    fn nested_environments_fold_independently() {
        let ranges = folds(
            "\\begin{document}\n\
             \\begin{itemize}\n\
             \\item a\n\
             \\end{itemize}\n\
             text\n\
             \\end{document}",
        );
        assert_eq!(ranges, vec![fold(0, 5, "document"), fold(1, 3, "itemize")]);
    }

    #[test]
    fn mismatched_end_closes_the_innermost_region() {
        // `\end{itemize}` closing an `enumerate`: the fold must stop there
        // rather than run to a later `\end{enumerate}` that does not exist.
        let ranges = folds("\\begin{enumerate}\na\n\\end{itemize}\nb");
        assert_eq!(ranges, vec![fold(0, 2, "enumerate")]);
    }

    #[test]
    fn mismatched_end_drops_unclosed_opens_above_it() {
        let ranges = folds("\\begin{document}\n\\begin{itemize}\na\n\\end{document}");
        // itemize never closed; folding it would span the document's end, so
        // it is dropped and only the document remains.
        assert_eq!(ranges, vec![fold(0, 3, "document")]);
    }

    #[test]
    fn comments_are_ignored() {
        let ranges = folds(
            "% \\begin{itemize}\n\
             text % mentions \\begin{document} and \\end{itemize}\n\
             \\begin{enumerate}\n\
             \\item a\n\
             \\item b\n\
             \\end{enumerate}",
        );
        assert_eq!(ranges, vec![fold(2, 5, "enumerate")]);
    }

    #[test]
    fn commented_end_does_not_close() {
        let ranges = folds("\\begin{itemize}\na % \\end{itemize}\nb\n\\end{itemize}");
        assert_eq!(ranges, vec![fold(0, 3, "itemize")]);
    }

    #[test]
    fn escaped_percent_is_not_a_comment() {
        let ranges = folds("50\\% \\begin{itemize}\na\nb\n\\end{itemize}");
        assert_eq!(ranges, vec![fold(0, 3, "itemize")]);
    }

    #[test]
    fn section_nesting_ends_before_next_peer() {
        let ranges = folds(
            "\\section{Intro}\n\
             text\n\
             \\subsection{Details}\n\
             more\n\
             \\section{Method}\n\
             text",
        );
        assert_eq!(
            ranges,
            vec![
                fold(0, 3, "Intro"),
                fold(2, 3, "Details"),
                fold(4, 5, "Method"),
            ]
        );
    }

    #[test]
    fn last_section_runs_to_document_end() {
        let ranges = folds("\\section{Intro}\na\nb");
        assert_eq!(ranges, vec![fold(0, 2, "Intro")]);
    }

    #[test]
    fn one_line_region_is_dropped() {
        // An environment whose ends share a line, and a heading immediately
        // followed by another, each leave a region of one line.
        assert!(folds("\\begin{itemize}\\end{itemize}\na").is_empty());
        assert!(folds("\\section{A}\n\\section{B}").is_empty());
    }

    #[test]
    fn two_line_region_is_kept() {
        let ranges = folds("\\begin{itemize}\n\\end{itemize}");
        assert_eq!(ranges, vec![fold(0, 1, "itemize")]);
    }

    #[test]
    fn unclosed_environment_is_not_emitted() {
        // While the author is still typing there is no `\end` line to fold to.
        assert!(folds("\\begin{itemize}\na\nb").is_empty());
        // A stray `\end` with nothing open is equally harmless.
        assert!(folds("a\n\\end{itemize}").is_empty());
    }

    #[test]
    fn heading_star_and_optional_title() {
        let ranges = folds("\\section*[Short]{Long title}\ntext");
        assert_eq!(ranges, vec![fold(0, 1, "Long title")]);
    }

    #[test]
    fn label_is_truncated_on_char_boundary() {
        let title = "é".repeat(60);
        let source = format!("\\section{{{title}}}\ntext");
        let ranges = folds(&source);
        assert_eq!(ranges.len(), 1);
        assert_eq!(ranges[0].label.chars().count(), LABEL_CHARS);
        assert!(ranges[0].label.chars().all(|c| c == 'é'));
    }
}
