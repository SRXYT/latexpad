//! LaTeX-aware grammar and spelling diagnostics.
//!
//! Harper (`harper-core`) is a plain-English linter: it has no idea that
//! `\cite{knuth1984}` is not a word. The strategy here is a *masking*
//! preprocessor that blanks out every span of LaTeX that is not prose while
//! **preserving character offsets one-for-one** (masked characters become
//! spaces, newlines stay newlines). Harper therefore reports spans that are
//! already valid indices into the original buffer.
//!
//! Two extra corrections are applied afterwards:
//!   1. Diagnostics that touch a masked region are dropped (masking creates
//!      runs of spaces that Harper would otherwise complain about).
//!   2. Harper spans are char (Unicode scalar) indices, while CodeMirror uses
//!      UTF-16 code units, so every span is converted before it leaves Rust.
//!
//! Everything here is pure `std` + `harper-core`, so it behaves identically on
//! Linux, macOS and Windows.

use harper_core::linting::{LintGroup, Linter};
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};
use serde::Serialize;
use std::sync::{Mutex, OnceLock};

/// A single replacement the UI can offer as a one-click fix.
#[derive(Serialize, Clone, Debug)]
pub struct QuickFix {
    /// Text shown in the suggestion popover.
    pub title: String,
    /// Replacement text for the diagnostic span (may be empty = delete).
    pub replacement: String,
}

/// One diagnostic, already converted to CodeMirror (UTF-16) offsets.
#[derive(Serialize, Clone, Debug)]
pub struct Diagnostic {
    pub start: usize,
    pub end: usize,
    /// 1-based line of `start`, so a plain-text UI can jump there directly.
    pub line: usize,
    /// 0-based character column of `start` within that line.
    pub column_start: usize,
    /// 0-based character column where the diagnostic ends (same line).
    pub column_end: usize,
    pub message: String,
    /// Harper's rule category, useful for styling (spelling vs. grammar).
    pub kind: String,
    pub suggestions: Vec<QuickFix>,
}

/// Table environments whose first arguments are column specifications, not
/// prose. `{l r r}` used to reach the checker as three one-letter words, each
/// flagged as "canonical spelling is all-caps".
const TABLE_ENVIRONMENTS: &[&str] = &[
    "tabular",
    "tabular*",
    "tabularx",
    "tabulary",
    "array",
    "longtable",
    "supertabular",
    "xtabular",
    "NiceTabular",
];

/// Commands whose `{...}` / `[...]` argument is a key, path or option rather
/// than prose, and therefore must never reach the grammar checker.
const MASKED_ARG_COMMANDS: &[&str] = &[
    "cite",
    "citep",
    "citet",
    "citeauthor",
    "citeyear",
    "nocite",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "cref",
    "Cref",
    "label",
    "url",
    "href",
    "input",
    "include",
    "includeonly",
    "includegraphics",
    "bibliography",
    "bibliographystyle",
    "usepackage",
    "documentclass",
    "newcommand",
    "renewcommand",
    "providecommand",
    "def",
    "let",
    "setlength",
    "addtolength",
    "setcounter",
    "addtocounter",
    "graphicspath",
    "hypersetup",
    "geometry",
    "linespread",
];

/// Environments whose body is not prose (math, code, comments).
/// True when the character at `index` is escaped — that is, preceded by an odd
/// run of backslashes. `\\%` (two) is a line break followed by a comment;
/// `\%` (one) is a literal percent.
fn escaped(chars: &[char], index: usize) -> bool {
    let mut backslashes = 0;
    let mut at = index;
    while at > 0 && chars[at - 1] == '\\' {
        backslashes += 1;
        at -= 1;
    }
    backslashes % 2 == 1
}

fn is_opaque_environment(name: &str) -> bool {
    matches!(
        name,
        "equation"
            | "equation*"
            | "align"
            | "align*"
            | "alignat"
            | "alignat*"
            | "gather"
            | "gather*"
            | "multline"
            | "multline*"
            | "eqnarray"
            | "eqnarray*"
            | "displaymath"
            | "math"
            | "split"
            | "cases"
            | "matrix"
            | "verbatim"
            | "verbatim*"
            | "lstlisting"
            | "minted"
            | "comment"
            | "tikzpicture"
            | "pgfpicture"
            | "thebibliography"
    )
}

/// Blank out LaTeX syntax while keeping the string length (in chars) intact.
///
/// Returns the masked copy plus a per-character flag vector: `masked[i] == true`
/// means character `i` was replaced, which lets us discard diagnostics that
/// land inside masked regions.
pub fn mask_latex(src: &str) -> (String, Vec<bool>) {
    let chars: Vec<char> = src.chars().collect();
    let n = chars.len();
    let mut out = chars.clone();
    let mut masked = vec![false; n];

    let blank = |out: &mut Vec<char>, masked: &mut Vec<bool>, a: usize, b: usize| {
        for i in a..b.min(n) {
            if out[i] != '\n' {
                out[i] = ' ';
                masked[i] = true;
            }
        }
    };

    let mut i = 0usize;
    while i < n {
        match chars[i] {
            // `%` comment: blank to end of line (unless escaped as `\%`).
            '%' if !escaped(&chars, i) => {
                let mut j = i;
                while j < n && chars[j] != '\n' {
                    j += 1;
                }
                blank(&mut out, &mut masked, i, j);
                i = j;
            }

            // Inline math `$...$`, display math `$$...$$`.
            '$' => {
                let display = i + 1 < n && chars[i + 1] == '$';
                let mut j = i + if display { 2 } else { 1 };
                let mut closed = false;
                while j < n {
                    if chars[j] == '\\' {
                        j += 2; // skip escaped character, e.g. `\$`
                        continue;
                    }
                    if chars[j] == '$' {
                        if display {
                            if j + 1 < n && chars[j + 1] == '$' {
                                j += 2;
                                closed = true;
                                break;
                            }
                        } else {
                            j += 1;
                            closed = true;
                            break;
                        }
                    }
                    j += 1;
                }
                // An unterminated `$` is what typing looks like: mask only the
                // line, never the rest of the file, or every diagnostic after
                // it silently disappears.
                if !closed {
                    j = i;
                    while j < n && chars[j] != '\n' {
                        j += 1;
                    }
                }
                blank(&mut out, &mut masked, i, j);
                i = j;
            }

            // Control sequences: `\command`, `\\`, `\%`…
            '\\' => {
                let start = i;
                i += 1;

                // Display/inline math delimiters: `\[ ... \]` and `\( ... \)`.
                // Their bodies are not prose, so mask the whole range.
                if i < n && (chars[i] == '[' || chars[i] == '(') {
                    let closing = if chars[i] == '[' { "\\]" } else { "\\)" };
                    let rest: String = chars[i + 1..].iter().collect();
                    let end_char = rest
                        .find(closing)
                        .map(|pos| i + 1 + rest[..pos].chars().count() + closing.chars().count())
                        .unwrap_or(n);
                    blank(&mut out, &mut masked, start, end_char);
                    i = end_char;
                    continue;
                }

                if i < n && !chars[i].is_alphabetic() {
                    // Control symbol such as `\\`, `\%`, `\,`.
                    i += 1;
                    blank(&mut out, &mut masked, start, i);
                    continue;
                }
                while i < n && chars[i].is_alphabetic() {
                    i += 1;
                }
                let name: String = chars[start + 1..i].iter().collect();
                blank(&mut out, &mut masked, start, i);

                // `\begin{env}` / `\end{env}`: blank the command name and the
                // environment name, and blank the whole body for opaque envs.
                if name == "begin" || name == "end" {
                    let mut k = i;
                    while k < n && chars[k].is_whitespace() {
                        k += 1;
                    }
                    if k < n && chars[k] == '{' {
                        let mut close = k;
                        while close < n && chars[close] != '}' {
                            close += 1;
                        }
                        let env: String = chars[k + 1..close.min(n)].iter().collect();
                        blank(&mut out, &mut masked, k, (close + 1).min(n));
                        i = (close + 1).min(n);

                        if name == "begin" && is_opaque_environment(env.trim()) {
                            // Find the matching `\end{env}` and blank everything
                            // up to and including it.
                            let needle = format!("\\end{{{}}}", env.trim());
                            let rest: String = chars[i..].iter().collect();
                            if let Some(pos) = rest.find(&needle) {
                                let end_char =
                                    i + rest[..pos].chars().count() + needle.chars().count();
                                blank(&mut out, &mut masked, i, end_char);
                                i = end_char;
                            } else {
                                // Unterminated: treat the remainder as opaque,
                                // which is what LaTeX itself does.
                                blank(&mut out, &mut masked, i, n);
                                i = n;
                            }
                        }
                        // A table's position and column spec are code, not prose:
                        // `\begin{tabular}{l r r}` was read as three words and every
                        // letter flagged as capitals. Blank the groups that follow the
                        // environment name (up to three: `[t]`, width, spec).
                        if name == "begin" && TABLE_ENVIRONMENTS.contains(&env.trim()) {
                            let mut k = i;
                            let mut groups = 0;
                            while groups < 3 {
                                while k < n && chars[k].is_whitespace() {
                                    k += 1;
                                }
                                if k >= n || (chars[k] != '{' && chars[k] != '[') {
                                    break;
                                }
                                let opener = chars[k];
                                let close = if opener == '{' { '}' } else { ']' };
                                let start = k;
                                let mut depth = 0i32;
                                while k < n {
                                    if chars[k] == opener {
                                        depth += 1;
                                    } else if chars[k] == close {
                                        depth -= 1;
                                        if depth == 0 {
                                            k += 1;
                                            break;
                                        }
                                    }
                                    k += 1;
                                }
                                blank(&mut out, &mut masked, start, k);
                                groups += 1;
                            }
                            i = k.max(i);
                        }
                    }
                    continue;
                }

                // Commands with non-prose arguments: blank the argument group.
                if MASKED_ARG_COMMANDS.contains(&name.as_str()) {
                    let mut k = i;
                    while k < n && chars[k] == ' ' {
                        k += 1;
                    }
                    while k < n && (chars[k] == '{' || chars[k] == '[') {
                        let opener = chars[k];
                        let close = if opener == '{' { '}' } else { ']' };
                        let mut depth = 0i32;
                        let arg_start = k;
                        while k < n {
                            if chars[k] == opener {
                                depth += 1;
                            } else if chars[k] == close {
                                depth -= 1;
                                if depth == 0 {
                                    k += 1;
                                    break;
                                }
                            }
                            k += 1;
                        }
                        blank(&mut out, &mut masked, arg_start, k);
                    }
                    i = k.max(i);
                }
            }

            // `--` and `---` are LaTeX's en and em dashes, not typos.
            '-' if i + 1 < n && chars[i + 1] == '-' => {
                let start = i;
                while i < n && chars[i] == '-' {
                    i += 1;
                }
                blank(&mut out, &mut masked, start, i);
            }

            _ => i += 1,
        }
    }

    (out.into_iter().collect(), masked)
}

/// Convert a char index into a UTF-16 code-unit index (CodeMirror's unit).
fn char_to_utf16(src: &str, char_idx: usize) -> usize {
    src.chars().take(char_idx).map(char::len_utf16).sum()
}

/// Process-wide linter instance. Building the curated dictionary is the
/// expensive part, so it is created once and reused behind a mutex.
fn linter() -> &'static Mutex<LintGroup> {
    static LINTER: OnceLock<Mutex<LintGroup>> = OnceLock::new();
    LINTER.get_or_init(|| {
        Mutex::new(LintGroup::new_curated(
            FstDictionary::curated(),
            Dialect::American,
        ))
    })
}

/// Lint LaTeX source and return diagnostics with CodeMirror offsets.
pub fn lint_latex(src: &str) -> Vec<Diagnostic> {
    lint_latex_with_words(src, &[])
}

/// Words the user has added to their personal dictionary are accepted as
/// spelled correctly. Lower-cased; compared against the flagged span so a word
/// keeps any capitalisation it has in the document.
fn is_personal_word(src: &str, start: usize, end: usize, personal: &[String]) -> bool {
    if personal.is_empty() {
        return false;
    }
    let raw: String = src
        .chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    // Spans can include surrounding punctuation (e.g. `Suam,`).
    let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-');
    let word = trimmed.to_lowercase();
    !word.is_empty() && personal.contains(&word)
}

/// Lint LaTeX source, treating `personal` (lower-case) as valid spellings.
pub fn lint_latex_with_words(src: &str, personal: &[String]) -> Vec<Diagnostic> {
    let (masked_text, masked) = mask_latex(src);

    // Fast path: nothing left to check (e.g. an empty file).
    if masked_text.trim().is_empty() {
        return Vec::new();
    }

    let document = Document::new_plain_english_curated(&masked_text);
    let lints = match linter().lock() {
        Ok(mut guard) => guard.lint(&document),
        // A panic elsewhere must not switch checking off for the rest of the
        // session; the guard is still usable, only its invariant is gone.
        Err(poisoned) => poisoned.into_inner().lint(&document),
    };

    let mut out: Vec<Diagnostic> = Vec::new();
    for lint in lints {
        let (s, e) = (lint.span.start, lint.span.end);

        // Drop anything that touches a masked region: those spans come from
        // our own blanking (long runs of spaces) rather than the user's prose.
        if (s..e).any(|idx| masked.get(idx).copied().unwrap_or(true)) {
            continue;
        }

        // Indentation and alignment spaces are LaTeX layout, not prose. Harper
        // reports them as "multiple spaces"; a span that is nothing but
        // whitespace is never a writing problem worth a squiggle.
        let original: Vec<char> = src.chars().skip(s).take(e.saturating_sub(s)).collect();
        if original.iter().all(|c| c.is_whitespace()) {
            continue;
        }

        let kind = format!("{:?}", lint.lint_kind);
        // A personal word is correct by definition; never report it as a typo.
        if kind.eq_ignore_ascii_case("spelling") && is_personal_word(src, s, e, personal) {
            continue;
        }

        // Harper reports the same typo through several rules; keep the first.
        if out
            .iter()
            .any(|d| d.start == char_to_utf16(src, s) && d.end == char_to_utf16(src, e))
        {
            continue;
        }

        let suggestions = lint
            .suggestions
            .iter()
            .filter_map(|sug| match sug {
                harper_core::linting::Suggestion::ReplaceWith(chars) => Some(QuickFix {
                    title: format!("Replace with “{}”", chars.iter().collect::<String>()),
                    replacement: chars.iter().collect(),
                }),
                harper_core::linting::Suggestion::Remove => Some(QuickFix {
                    title: "Remove".to_string(),
                    replacement: String::new(),
                }),
                _ => None,
            })
            .collect();

        let chars: Vec<char> = src.chars().collect();
        let line_start = chars[..s]
            .iter()
            .rposition(|c| *c == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let line_end = chars[s..]
            .iter()
            .position(|c| *c == '\n')
            .map(|i| s + i)
            .unwrap_or(chars.len());

        out.push(Diagnostic {
            start: char_to_utf16(src, s),
            end: char_to_utf16(src, e),
            line: chars[..s].iter().filter(|c| **c == '\n').count() + 1,
            column_start: s - line_start,
            column_end: e.min(line_end) - line_start,
            message: lint.message.to_string(),
            kind,
            suggestions,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masking_preserves_length() {
        let src = "Text $x^2$ and \\cite{key} here.\n% comment\n";
        let (masked, _) = mask_latex(src);
        assert_eq!(masked.chars().count(), src.chars().count());
    }

    /// A stray `$` is what typing looks like; masking must stop at the line
    /// instead of hiding every diagnostic for the rest of the file.
    #[test]
    fn an_unterminated_dollar_only_masks_its_line() {
        let (masked, _) = mask_latex("$x and teh typo\nmore prose with teh typo\n");
        assert!(
            masked.contains("more prose with teh typo"),
            "text after the stray $ vanished: {masked:?}"
        );
    }

    /// `\\%` is a line break then a comment; only an odd run escapes the `%`.
    #[test]
    fn a_comment_after_a_line_break_is_masked() {
        let (masked, _) = mask_latex("text \\\\% teh hidden\nkept\n");
        assert!(
            !masked.contains("teh hidden"),
            "comment survived: {masked:?}"
        );
        assert!(masked.contains("kept"));
    }

    /// An unclosed verbatim is opaque to the end, as LaTeX treats it.
    #[test]
    fn an_unclosed_verbatim_masks_the_rest() {
        let (masked, _) = mask_latex("\\begin{verbatim}\nteh code here\n");
        assert!(!masked.contains("teh code here"), "code leaked: {masked:?}");
    }

    #[test]
    fn finds_a_real_typo() {
        let src = "This is teh document.";
        let diags = lint_latex(src);
        assert!(
            diags
                .iter()
                .any(|d| d.message.to_lowercase().contains("teh")),
            "expected a diagnostic for `teh`, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        // Span must point at "teh" in the original buffer.
        let d = diags
            .iter()
            .find(|d| d.message.to_lowercase().contains("teh"))
            .unwrap();
        assert_eq!(&src[d.start..d.end], "teh");
    }

    #[test]
    fn personal_words_are_not_reported() {
        let src = "This is teh document about Suam.";
        // Without a personal dictionary, both misspellings are flagged.
        assert!(lint_latex(src).len() >= 2);

        let personal = vec!["suam".to_string()];
        let diags = lint_latex_with_words(src, &personal);
        assert!(
            !diags
                .iter()
                .any(|d| d.kind.eq_ignore_ascii_case("spelling") && &src[d.start..d.end] == "Suam"),
            "`Suam` should be accepted once it is in the personal dictionary"
        );
        // The real typo is still reported.
        assert!(diags
            .iter()
            .any(|d| d.message.to_lowercase().contains("teh")));
    }
}

#[cfg(test)]
mod table_tests {
    use super::lint_latex;

    /// Table rows are LaTeX syntax: indentation and `&`/`\\` must not be
    /// reported as writing problems.
    #[test]
    fn table_markup_is_not_linted() {
        let src = "\\begin{table}[h]\n  \\centering\n  \\begin{tabular}{ll}\n    A & B \\\\\n    \\hline\n    1 & 2 \\\\\n  \\end{tabular}\n  \\caption{Caption}\n\\end{table}\n";
        let diags = lint_latex(src);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    }

    /// The column specification is code: with spaces (`{l r r}`) each letter
    /// used to be read as a one-letter word and flagged as capitals.
    #[test]
    fn tabular_column_spec_is_not_prose() {
        let src = "\\begin{tabular}{l r r}\n  A & B \\\\\n  1 & 2 \\\\\n\\end{tabular}\n";
        let diags = lint_latex(src);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    }

    /// Plain prose still has to be checked.
    #[test]
    fn prose_is_still_linted() {
        let diags = lint_latex("We recieve teh message.\n");
        assert!(!diags.is_empty(), "prose diagnostics disappeared");
    }

    /// `--` and `---` are LaTeX's en and em dashes, so Harper's hyphen rules
    /// must not fire on them.
    #[test]
    fn latex_dashes_are_not_hyphen_typos() {
        let diags = lint_latex("Pages 10--20 and a break---right here.\n");
        assert!(diags.is_empty(), "dash markup was linted: {diags:?}");
    }
}

#[cfg(test)]
mod harper_coverage {
    use super::*;

    /// Does some diagnostic cover `needle`? Matching on the cited span rather
    /// than the message, so a rule rename cannot make the test pass by accident.
    fn flags(src: &str, needle: &str) -> bool {
        let lowered = needle.to_lowercase();
        lint_latex(src).iter().any(|diagnostic| {
            src.get(diagnostic.start..diagnostic.end)
                .is_some_and(|cited| cited.to_lowercase().contains(&lowered))
        })
    }

    fn misses(cases: &[(&str, &str)]) -> Vec<String> {
        cases
            .iter()
            .filter(|(text, needle)| !flags(text, needle))
            .map(|(text, needle)| format!("{needle:?} in {text:?}"))
            .collect()
    }

    /// The misspellings that show up in student prose, one per rule path.
    #[test]
    fn catches_common_misspellings() {
        let cases: &[(&str, &str)] = &[
            ("I went to teh shop.", "teh"),
            ("We recieve the data.", "recieve"),
            ("A seperate file.", "seperate"),
            ("This is definately true.", "definately"),
            ("An error occured.", "occured"),
            ("Wait untill tomorrow.", "untill"),
            ("The one wich works.", "wich"),
            ("Thier paper is here.", "thier"),
            ("Becuase of this.", "becuase"),
            ("A wierd result.", "wierd"),
            ("Can you accomodate this?", "accomodate"),
            ("It is neccessary.", "neccessary"),
            ("The enviroment changes.", "enviroment"),
            ("See you tommorow.", "tommorow"),
            ("My freind said so.", "freind"),
            ("We acheive the goal.", "acheive"),
            ("I beleive so.", "beleive"),
            ("Check the calender.", "calender"),
            ("My collegue agrees.", "collegue"),
            ("A concious choice.", "concious"),
            ("Do not embarass them.", "embarass"),
            ("The goverment decided.", "goverment"),
            ("An independant study.", "independant"),
            ("On this occassion.", "occassion"),
            ("A priviledge to work.", "priviledge"),
            ("I recomend this.", "recomend"),
            ("As refered above.", "refered"),
            ("A succesful run.", "succesful"),
            ("An unforseen problem.", "unforseen"),
            ("I do not know wether it works.", "wether"),
            ("Send it to this adress.", "adress"),
            ("We dont have it.", "dont"),
            ("It isnt clear.", "isnt"),
            ("It wouldnt help.", "wouldnt"),
            ("We shouldnt try.", "shouldnt"),
            ("It hasnt finished.", "hasnt"),
            ("They arent ready.", "arent"),
            ("Youre going to need this.", "youre"),
        ];
        let missed = misses(cases);
        assert!(
            missed.is_empty(),
            "Harper missed {}/{}: {missed:#?}",
            missed.len(),
            cases.len()
        );
    }

    /// Doubled words, which are the error people make most while editing.
    #[test]
    fn catches_repeated_words() {
        let cases: &[(&str, &str)] = &[
            ("The the results are clear.", "the the"),
            ("We want to to check.", "to to"),
            ("A lot of of data.", "of of"),
            ("Data and and results.", "and and"),
            ("We ran the the test.", "the the"),
        ];
        let missed = misses(cases);
        assert!(missed.is_empty(), "Harper missed: {missed:#?}");
    }

    /// Word choice and grammar, not just spelling.
    #[test]
    fn catches_word_choice_and_grammar() {
        let cases: &[(&str, &str)] = &[
            ("We should of checked.", "should of"),
            ("It could of worked.", "could of"),
            ("This is more better than before.", "more better"),
            ("A very unique case.", "unique"),
            ("Irregardless, we proceed.", "irregardless"),
            ("This will effect the outcome.", "effect"),
            ("Their going to the lab.", "their"),
            ("Its a good result overall.", "its"),
            ("Better then before.", "then"),
            ("She dont agree with that.", "dont"),
            ("This is one. this is two.", "this"),
            ("We have alot of data.", "alot"),
            ("He go to the lab.", "go"),
        ];
        let missed = misses(cases);
        assert!(missed.is_empty(), "Harper missed: {missed:#?}");
    }

    /// The article rule cites only the article, so check the fix it offers
    /// rather than the span: "a apple" must suggest "an".
    #[test]
    fn suggests_the_right_article() {
        let found = lint_latex("This is a apple.");
        let fixes: Vec<&str> = found
            .iter()
            .flat_map(|diagnostic| diagnostic.suggestions.iter())
            .map(|fix| fix.replacement.as_str())
            .collect();
        assert!(fixes.contains(&"an"), "suggestions were {fixes:?}");
    }

    /// Correct prose must come back clean — a linter that cries wolf is worse
    /// than none, and this is the test that would catch a masker regression.
    #[test]
    fn leaves_clean_prose_alone() {
        let text = "Dataset splits follow the procedure of Smith et al. The model \
                    improves accuracy by four points over the baseline, and the gain \
                    holds across both corpora. We therefore report the mean of five runs.";
        let found = lint_latex(text);
        assert!(found.is_empty(), "false positives: {found:#?}");
    }

    /// LaTeX is not English: commands, maths, labels and citations are masked
    /// before Harper sees anything, or every macro would be a misspelling.
    #[test]
    fn leaves_latex_alone() {
        let text = r#"\documentclass{article}
\usepackage{amsmath}
\begin{document}
\section{Results}\label{sec:results}
See Figure~\ref{fig:plot} and \cite{smith2024,ojas2025}.
\begin{equation}
  \mathcal{L}(\theta) = \sum_{i=1}^{n} \log p(x_i \mid \theta)
\end{equation}
\begin{itemize}
  \item The first result.
  \item The second result.
\end{itemize}
\url{https://example.org/paper?id=7}
\end{document}
"#;
        let found = lint_latex(text);
        assert!(found.is_empty(), "LaTeX flagged: {found:#?}");
    }

    /// A page of real mistakes: every planted error should be found, and the
    /// count should track the number planted (no collapse on a long input).
    #[test]
    fn finds_every_planted_error_in_a_long_document() {
        let broken = [
            "We recieve teh data from a seperate source.",
            "This is definately an error that occured yesterday.",
            "The the results are clear and and consistent.",
            "We should of checked the the calender first.",
            "My collegue said it is neccessary.",
        ];
        let mut text = String::new();
        for _ in 0..12 {
            for line in broken {
                text.push_str(line);
                text.push(' ');
            }
        }
        let found = lint_latex(&text);
        // 5 lines × 12 repeats × at least one error each.
        assert!(
            found.len() >= 60,
            "only {} diagnostics on {} bytes",
            found.len(),
            text.len()
        );
        // And every one points inside the text.
        assert!(found.iter().all(|d| d.end <= text.len() && d.start < d.end));
    }
}
