//! LaTeX syntax highlighting, for the rows the editor paints.
//!
//! The webview build got this from CodeMirror's Lezer `stex` grammar. A rewrite
//! cannot carry that over, and a full grammar is not what makes a row readable:
//! what a LaTeX author actually scans for is commands, comments, and whether
//! they are inside maths. So this is a line scanner over those three things,
//! cheap enough to run per visible row on every frame (a page is ~40 rows).
//!
//! Spans are byte ranges into the line, because that is how the buffer stores
//! columns; the view converts them to runs of text.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// `\command`, including the argument braces when they close on the line.
    Command,
    /// `% …` to end of line, including the percent.
    Comment,
    /// Everything between maths delimiters, delimiters included.
    Math,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

/// Split one line into coloured spans. Always covers the whole line: the spans
/// tile it end to end, so the view can paint them back to back without gaps.
pub fn spans(line: &str) -> Vec<Span> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    let mut math_start: Option<usize> = None;

    // A run of plain text between two interesting bytes, so the common case
    // (prose) produces one span instead of one per character.
    let mut text_start = 0;

    let flush_text = |spans: &mut Vec<Span>, from: usize, to: usize| {
        if to > from {
            spans.push(Span {
                start: from,
                end: to,
                kind: Kind::Text,
            });
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'%' => {
                // `\%` is a literal percent sign, not a comment.
                let escaped = i > 0 && bytes[i - 1] == b'\\' && !(i > 1 && bytes[i - 2] == b'\\');
                if escaped {
                    i += 1;
                    continue;
                }
                flush_text(&mut spans, text_start, i);
                spans.push(Span {
                    start: i,
                    end: bytes.len(),
                    kind: Kind::Comment,
                });
                return spans;
            }
            b'$' => {
                match math_start {
                    Some(start) => {
                        // Closing delimiter: the span runs to just past it, and
                        // nothing needs flushing — the text before the opening
                        // delimiter was flushed when the maths began.
                        spans.push(Span {
                            start,
                            end: i + 1,
                            kind: Kind::Math,
                        });
                        math_start = None;
                        i += 1;
                        text_start = i;
                    }
                    None => {
                        flush_text(&mut spans, text_start, i);
                        math_start = Some(i);
                        i += 1;
                    }
                }
            }
            b'\\' => {
                // Inside maths the commands are part of the formula, not
                // structure: `$\\bar{x}$` must stay one maths span rather than
                // splitting into "maths, command, maths".
                if math_start.is_some() {
                    i += 1;
                    continue;
                }
                // A command name is a run of ASCII letters after the backslash.
                let mut end = i + 1;
                while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
                    end += 1;
                }
                // Keep a following brace group with the command when it closes
                // on this line: `\section{Intro}` reads as one unit.
                if end < bytes.len() && bytes[end] == b'{' {
                    if let Some(close) = matching_brace(bytes, end) {
                        end = close + 1;
                    }
                }
                if end == i + 1 {
                    // A lone backslash (`\\` line break): plain text.
                    i += 1;
                    continue;
                }
                flush_text(&mut spans, text_start, i);
                spans.push(Span {
                    start: i,
                    end,
                    kind: Kind::Command,
                });
                i = end;
                text_start = i;
            }
            _ => i += 1,
        }
    }

    match math_start {
        // An unterminated `$` colours to the end of the line, which is what the
        // author sees while typing it.
        Some(start) => {
            flush_text(&mut spans, text_start, start);
            spans.push(Span {
                start,
                end: bytes.len(),
                kind: Kind::Math,
            });
        }
        None => flush_text(&mut spans, text_start, bytes.len()),
    }
    spans
}

fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str) -> Vec<Kind> {
        spans(line).into_iter().map(|s| s.kind).collect()
    }

    #[test]
    fn prose_is_one_span() {
        assert_eq!(kinds("This is a sentence."), vec![Kind::Text]);
    }

    #[test]
    fn command_keeps_its_argument() {
        let spans = spans(r"\section{Intro}");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].kind, Kind::Command);
        assert_eq!(
            &r"\section{Intro}"[spans[0].start..spans[0].end],
            r"\section{Intro}"
        );
    }

    #[test]
    fn comment_swallows_the_rest() {
        let spans = spans("text % note \\section{No}");
        assert_eq!(spans.last().unwrap().kind, Kind::Comment);
        assert_eq!(
            &"text % note \\section{No}"[spans.last().unwrap().start..],
            "% note \\section{No}"
        );
    }

    #[test]
    fn escaped_percent_is_not_a_comment() {
        assert_eq!(kinds(r"50\% of it"), vec![Kind::Text]);
    }

    #[test]
    fn math_is_marked_and_closes() {
        assert_eq!(
            kinds(r"mean $\bar{x}$ here"),
            vec![Kind::Text, Kind::Math, Kind::Text]
        );
    }

    #[test]
    fn unterminated_math_colours_to_eol() {
        let spans = spans("mean $x + y");
        assert_eq!(spans.last().unwrap().kind, Kind::Math);
        assert_eq!(spans.last().unwrap().end, "mean $x + y".len());
    }

    #[test]
    fn line_break_is_not_a_command() {
        assert_eq!(kinds(r"one \\ two"), vec![Kind::Text]);
    }

    #[test]
    fn spans_tile_the_line() {
        let line = r"text % \section{A} $x$ tail";
        let mut at = 0;
        for span in spans(line) {
            assert_eq!(span.start, at, "gap or overlap before {span:?}");
            at = span.end;
        }
        assert_eq!(at, line.len(), "spans do not reach the end of the line");
    }
}
