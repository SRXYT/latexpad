//! Rows for the grammar/spelling panel.
//!
//! The panel is a narrow list beside the editor: one row per diagnostic, each
//! row a label, a message and the fixes that could be applied. This module only
//! turns `latexpad-core` diagnostics into those rows — it does not render, and
//! it does not apply anything (`fixes` carries the *titles*; the caller owns the
//! replacement text, which is still in the diagnostic it handed over).
//!
//! Every row belongs to the file passed as `current_file`: `Diagnostic` has no
//! file field, because `latex_lint` lints one buffer at a time. The parameter is
//! accepted so the panel's click handler and this function agree on which
//! document a row jumps into, and so the signature survives the day linting
//! spans files; rows therefore carry no file prefix. A row's `line` means
//! nothing without `current_file`, which is why it must be passed rather than
//! assumed.

use latexpad_core::latex_lint::Diagnostic;

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// 1-based line in `current_file`, for jumping.
    pub line: usize,
    /// The message, shortened to fit a narrow panel (see [`MESSAGE_MAX_CHARS`]).
    pub message: String,
    /// Harper's rule category as `latex_lint` wrote it (`Spelling`, `Grammar`, …).
    pub kind: String,
    /// Titles of the offered fixes, in Harper's order. Never the replacements:
    /// the panel shows what *could* be done, and the caller applies it.
    pub fixes: Vec<String>,
    /// Short left-hand label, `"L12"`. Its own field so a narrow panel can
    /// ellipsise the label instead of reflowing the message around it.
    pub title: String,
}

/// Longest message the panel keeps, in chars (the ellipsis is part of it).
///
/// Harper can emit a sentence of explanation for a single word; at panel width
/// that is more text than the row can show, and wrapping it costs more layout
/// than the explanation buys. Measured in chars, not bytes, so the budget means
/// the same thing in every script.
pub const MESSAGE_MAX_CHARS: usize = 120;

/// True for the spelling family of Harper rule kinds.
///
/// `latex_lint` fills `kind` with `format!("{:?}", lint.lint_kind)`, so the
/// names are Harper's `LintKind` variants. Only spellcheck results are pulled
/// out: `Spelling` is the dictionary miss, and `Typo` is the same class of
/// mistake reached by a different rule ("can be seem"). Everything else —
/// including a kind a future Harper adds — is a grammar-side remark, which is
/// the safe default: it still gets counted and shown rather than dropped.
fn is_spelling(kind: &str) -> bool {
    let kind = kind.trim();
    kind.eq_ignore_ascii_case("spelling") || kind.eq_ignore_ascii_case("typo")
}

/// Shorten `message` to [`MESSAGE_MAX_CHARS`] chars, ending in `'…'`.
///
/// Iterates chars rather than slicing bytes: messages quote the offending text,
/// which may be CJK, accented or an em dash, and a byte slice at the budget
/// would panic in the middle of a code point.
fn truncate_message(message: &str) -> String {
    if message.chars().count() <= MESSAGE_MAX_CHARS {
        return message.to_owned();
    }

    // Keep one char of budget for the ellipsis so the row never exceeds the
    // width the panel measured against.
    let mut out: String = message.chars().take(MESSAGE_MAX_CHARS - 1).collect();
    // Harper sometimes ends the kept text on a space; a dangling space before
    // the ellipsis reads like a typo in the panel. `trim_end().len()` is a byte
    // length that is also a char boundary, so `truncate` cannot split a char.
    let keep = out.trim_end().len();
    out.truncate(keep);
    out.push('…');
    out
}

/// Build panel rows for `diagnostics`, at most `max_rows` of them, ordered by
/// line then column.
///
/// A 3,000-word chapter can produce hundreds of hits, so the cap is applied
/// before any string is built: rows past the cap cost nothing. Ordering is a
/// stable sort on the diagnostic's own `line`/`column_start`, which keeps
/// Harper's order for two hits at the same spot instead of shuffling between
/// runs (a reordering panel reads as flicker).
pub fn rows(diagnostics: &[Diagnostic], current_file: &str, max_rows: usize) -> Vec<Row> {
    // Unused by the rows themselves (see the module comment); named and kept so
    // the caller's model — "the file these lines point into" — stays explicit.
    let _ = current_file;

    if max_rows == 0 || diagnostics.is_empty() {
        return Vec::new();
    }

    // Sort indices, not diagnostics: the caller's slice stays borrowed and
    // untouched, and hits dropped by the cap never pay for a `String`.
    let mut order: Vec<usize> = (0..diagnostics.len()).collect();
    order.sort_by_key(|&index| (diagnostics[index].line, diagnostics[index].column_start));
    order.truncate(max_rows);

    order
        .into_iter()
        .map(|index| {
            let diagnostic = &diagnostics[index];
            Row {
                line: diagnostic.line,
                message: truncate_message(&diagnostic.message),
                // Verbatim: the panel colours by this string, and the caller may
                // filter on a category this module has never heard of.
                kind: diagnostic.kind.clone(),
                fixes: diagnostic
                    .suggestions
                    .iter()
                    .map(|fix| fix.title.clone())
                    .collect(),
                title: format!("L{}", diagnostic.line),
            }
        })
        .collect()
}

/// `(spelling, grammar)` totals over *all* diagnostics, ignoring any row cap —
/// the badges describe the document, not the visible slice of the list.
pub fn counts(diagnostics: &[Diagnostic]) -> (usize, usize) {
    let mut spelling = 0usize;
    let mut grammar = 0usize;
    for diagnostic in diagnostics {
        if is_spelling(&diagnostic.kind) {
            spelling += 1;
        } else {
            grammar += 1;
        }
    }
    (spelling, grammar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use latexpad_core::latex_lint::QuickFix;

    /// A diagnostic built by hand: the panel's job is layout, so the tests must
    /// not depend on Harper's dictionary or on which rule fires today.
    fn diag(line: usize, column_start: usize, message: &str, kind: &str) -> Diagnostic {
        Diagnostic {
            start: 0,
            end: 0,
            line,
            column_start,
            column_end: column_start + 1,
            message: message.to_string(),
            kind: kind.to_string(),
            suggestions: Vec::new(),
        }
    }

    fn with_fixes(mut diagnostic: Diagnostic, fixes: &[(&str, &str)]) -> Diagnostic {
        diagnostic.suggestions = fixes
            .iter()
            .map(|(title, replacement)| QuickFix {
                title: (*title).to_string(),
                replacement: (*replacement).to_string(),
            })
            .collect();
        diagnostic
    }

    #[test]
    fn rows_are_ordered_by_line_then_column() {
        let input = vec![
            diag(9, 4, "third line, later column", "Grammar"),
            diag(2, 30, "first line, late column", "Spelling"),
            diag(2, 3, "first line, early column", "Spelling"),
            diag(9, 0, "third line, first column", "Grammar"),
        ];

        let out = rows(&input, "chapter1.tex", 100);
        let order: Vec<&str> = out.iter().map(|row| row.message.as_str()).collect();
        assert_eq!(
            order,
            vec![
                "first line, early column",
                "first line, late column",
                "third line, first column",
                "third line, later column",
            ]
        );
    }

    #[test]
    fn two_hits_at_the_same_spot_keep_their_input_order() {
        // Same line and column (overlapping rules do exist): a stable sort must
        // not shuffle them, or the panel reorders itself between lints.
        let input = vec![
            diag(4, 7, "first rule", "Grammar"),
            diag(4, 7, "second rule", "Grammar"),
            diag(4, 7, "third rule", "Grammar"),
        ];

        let out = rows(&input, "main.tex", 10);
        let order: Vec<&str> = out.iter().map(|row| row.message.as_str()).collect();
        assert_eq!(order, vec!["first rule", "second rule", "third rule"]);
    }

    #[test]
    fn title_is_a_line_label() {
        let input = vec![
            diag(1, 0, "one", "Grammar"),
            diag(128, 0, "many", "Grammar"),
        ];
        let out = rows(&input, "main.tex", 10);
        assert_eq!(out[0].title, "L1");
        assert_eq!(out[1].title, "L128");
        // The label and the jump target must not disagree.
        assert_eq!(out[1].title, format!("L{}", out[1].line));
    }

    #[test]
    fn fixes_are_titles_not_replacements() {
        let input = vec![with_fixes(
            diag(3, 0, "Possible spelling mistake found.", "Spelling"),
            &[("Replace with “the”", "the"), ("Remove", "")],
        )];

        let out = rows(&input, "main.tex", 10);
        assert_eq!(
            out[0].fixes,
            vec!["Replace with “the”".to_string(), "Remove".to_string()]
        );
        assert!(
            !out[0].fixes.iter().any(|fix| fix == "the"),
            "the bare replacement leaked into the row: {:?}",
            out[0].fixes
        );
    }

    #[test]
    fn a_diagnostic_without_fixes_has_an_empty_fix_list() {
        let out = rows(&[diag(1, 0, "No suggestions here.", "Grammar")], "a.tex", 5);
        assert!(out[0].fixes.is_empty());
    }

    #[test]
    fn max_rows_keeps_the_first_rows_and_drops_the_rest() {
        // Lines arrive out of order on purpose: the cap must apply after
        // sorting, so the panel shows the top of the document, not the first
        // three hits Harper happened to emit.
        let input = vec![
            diag(30, 0, "late", "Grammar"),
            diag(2, 0, "early", "Grammar"),
            diag(10, 0, "middle", "Grammar"),
            diag(20, 0, "later", "Grammar"),
        ];

        let out = rows(&input, "long.tex", 2);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].line, 2);
        assert_eq!(out[1].line, 10);
    }

    #[test]
    fn a_cap_larger_than_the_input_returns_everything() {
        let input = vec![diag(1, 0, "a", "Grammar"), diag(2, 0, "b", "Spelling")];
        assert_eq!(rows(&input, "a.tex", 50).len(), 2);
    }

    #[test]
    fn zero_rows_yields_nothing() {
        let input = vec![diag(1, 0, "a", "Grammar")];
        assert!(rows(&input, "a.tex", 0).is_empty());
    }

    #[test]
    fn no_diagnostics_yields_no_rows_and_zero_counts() {
        assert!(rows(&[], "empty.tex", 100).is_empty());
        assert_eq!(counts(&[]), (0, 0));
    }

    #[test]
    fn a_message_at_the_budget_is_left_untouched() {
        let message: String = "a".repeat(MESSAGE_MAX_CHARS);
        let out = rows(&[diag(1, 0, &message, "Grammar")], "a.tex", 1);
        assert_eq!(out[0].message, message);
        assert!(!out[0].message.ends_with('…'));
    }

    #[test]
    fn a_short_message_is_copied_verbatim() {
        let out = rows(
            &[diag(1, 0, "Possible typo: “teh”.", "Spelling")],
            "a.tex",
            1,
        );
        assert_eq!(out[0].message, "Possible typo: “teh”.");
    }

    #[test]
    fn a_long_message_is_truncated_with_an_ellipsis_at_the_budget() {
        let message = "word ".repeat(200); // ~1000 chars, well past the budget
        let out = rows(&[diag(1, 0, &message, "Grammar")], "a.tex", 1);

        assert!(
            out[0].message.chars().count() <= MESSAGE_MAX_CHARS,
            "row is {} chars, budget is {}",
            out[0].message.chars().count(),
            MESSAGE_MAX_CHARS
        );
        assert!(out[0].message.ends_with('…'));
        // The kept text is still the start of the original, not a reshuffle.
        assert!(message.starts_with(out[0].message.trim_end_matches('…')));
    }

    #[test]
    fn truncation_never_splits_a_character() {
        // Every char here is multi-byte: an em dash, CJK and an emoji. A byte
        // slice at the budget would land inside a code point and panic, which is
        // exactly the failure this guards.
        let unit = "—文🙂 ";
        let message = unit.repeat(80);
        let out = rows(&[diag(2, 0, &message, "Grammar")], "a.tex", 1);

        let kept = out[0].message.trim_end_matches('…');
        assert!(
            out[0].message.chars().count() <= MESSAGE_MAX_CHARS,
            "budget exceeded"
        );
        assert!(!kept.is_empty());
        // Rebuilding char by char proves the kept text is whole characters.
        let rebuilt: String = kept.chars().collect();
        assert_eq!(rebuilt, kept);
        assert!(kept.chars().all(|c| unit.contains(c)));
    }

    #[test]
    fn trailing_space_is_not_kept_before_the_ellipsis() {
        let message = format!("{} tail", "a".repeat(MESSAGE_MAX_CHARS));
        let out = rows(&[diag(1, 0, &message, "Grammar")], "a.tex", 1);
        let kept = out[0].message.trim_end_matches('…');
        assert!(
            !kept.ends_with(' '),
            "dangling space before the ellipsis: {:?}",
            out[0].message
        );
    }

    #[test]
    fn counts_separate_spelling_from_grammar() {
        let input = vec![
            diag(1, 0, "typo", "Spelling"),
            diag(1, 5, "doubled word", "Repetition"),
            diag(2, 0, "another typo", "Spelling"),
            diag(3, 0, "agreement", "Agreement"),
            diag(4, 0, "typo again", "spelling"), // case must not matter
        ];
        assert_eq!(counts(&input), (3, 2));
    }

    #[test]
    fn unknown_kinds_count_as_grammar_without_panicking() {
        // A kind this module has never seen, plus an empty one: Harper may add
        // variants, and an unrecognised category must not lose the diagnostic.
        let input = vec![
            diag(1, 0, "mystery", "BrandNewRule"),
            diag(2, 0, "blank", ""),
            diag(3, 0, "spelled", "Spelling"),
        ];
        assert_eq!(counts(&input), (1, 2));
        // And the row still renders, kind passed through for styling.
        let out = rows(&input, "a.tex", 10);
        assert_eq!(out[0].kind, "BrandNewRule");
    }

    #[test]
    fn counts_cover_the_whole_document_not_just_the_capped_rows() {
        let input: Vec<Diagnostic> = (0..50).map(|i| diag(i + 1, 0, "hit", "Spelling")).collect();
        assert_eq!(rows(&input, "big.tex", 10).len(), 10);
        assert_eq!(counts(&input), (50, 0));
    }

    #[test]
    fn rows_do_not_leak_the_file_name_into_the_message() {
        // Rows belong to `current_file`, so the name is never prefixed: the
        // panel already knows which document it is showing.
        let out = rows(&[diag(1, 0, "teh", "Spelling")], "draft/chapter1.tex", 5);
        assert_eq!(out[0].message, "teh");
        assert!(!out[0].message.contains("draft"));
    }

    #[test]
    fn harper_reports_a_misspelling() {
        let diagnostics = latexpad_core::latex_lint::lint_latex("I recieve teh package.");
        eprintln!(
            "DIAG {:?}",
            diagnostics
                .iter()
                .map(|d| (d.line, d.message.clone()))
                .collect::<Vec<_>>()
        );
        assert!(!diagnostics.is_empty());
    }
}
