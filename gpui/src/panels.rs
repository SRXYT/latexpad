//! The sidebar panels: the project outline and the project search results.
//!
//! Both are pure renders. They take the data `latexpad-core` produced and
//! return a plain `div()` tree, so the parent can rebuild a panel on any frame
//! without diffing state of its own. Scrolling, clicks and keyboard navigation
//! deliberately live outside: the parent owns the scroll container and the
//! document it opens, and neither can be expressed as a function argument here.
//!
//! The layout follows the webview build's outline and search panes: outline
//! rows are indented by heading level, search rows keep a fixed line-number
//! gutter, and a match is painted inside its line instead of being listed as a
//! separate snippet.

use gpui::prelude::*;
use gpui::{div, px, rgb, Div, IntoElement};

use crate::theme::{SyntaxColors, ThemeTokens};

/// Row height for every row in both panels. Fixed, like the editor's rows, so
/// the lists keep a steady rhythm whatever the theme's font metrics are.
const ROW_H: f32 = 22.0;

/// One heading level steps in by this much. The webview used 9 px on a narrow
/// 240 px panel; 12 keeps seven levels distinguishable without wasting the
/// width a title needs.
const OUTLINE_INDENT: f32 = 12.0;

/// Left padding before a level-1 heading, so the deepest level still has room.
const OUTLINE_BASE_PAD: f32 = 8.0;

/// The line-number gutter is fixed so numbers line up down the panel.
const GUTTER_W: f32 = 40.0;

/// A single-letter query can match thousands of lines. The webview build drew
/// at most 200 rows, and a non-virtualised list should not paint more.
const MAX_HITS: usize = 200;

/// The mono face the editor uses, so a preview reads like source.
const MONO: &str = "Hack";

/// The project outline: one row per heading, in reading order.
///
/// Shows the heading `title` exactly as written, with the `command` name beside
/// it in the palette's dimmest ink so the title dominates. The row whose path
/// matches `active` carries the selection background; matching by path alone is
/// what the caller can know without tracking a heading index.
///
/// Does not scroll, handle clicks, or move a selection with the keyboard: the
/// parent supplies the scroll container, and opening a heading needs the
/// document state this function does not own.
pub fn outline_panel(
    tokens: ThemeTokens,
    syntax: SyntaxColors,
    entries: &[latexpad_core::OutlineEntry],
    active: Option<&str>,
) -> impl gpui::IntoElement {
    let mut root = div().flex().flex_col().w_full().py_1();
    if entries.is_empty() {
        return root.child(muted_row(tokens, "No headings"));
    }
    for entry in entries {
        root = root.child(outline_row(tokens, syntax, entry, active));
    }
    root
}

/// The project search results: one header per file, one row per matching line.
///
/// The header counts matches (`SearchHit::count`), not lines, because a line
/// can contain many. Each row shows its line number in a fixed gutter and the
/// preview with the first match painted in the accent colour. `query` is the
/// fallback for a hit whose preview is empty, so such a row still shows what
/// was searched for instead of a blank line.
///
/// Does not scroll or open a result: see [`outline_panel`].
pub fn search_panel(
    tokens: ThemeTokens,
    hits: &[latexpad_core::SearchHit],
    query: &str,
) -> impl gpui::IntoElement {
    let mut root = div().flex().flex_col().w_full().py_1();
    if hits.is_empty() {
        return root.child(muted_row(tokens, "No matches"));
    }
    for (path, rows) in grouped(capped(hits)) {
        root = root.child(file_header(tokens, path, &rows));
        for hit in rows {
            root = root.child(search_row(tokens, hit, query));
        }
    }
    root
}

/// One outline row: indent, command, title.
fn outline_row(
    tokens: ThemeTokens,
    syntax: SyntaxColors,
    entry: &latexpad_core::OutlineEntry,
    active: Option<&str>,
) -> impl IntoElement {
    let selected = active == Some(entry.path.as_str());
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(ROW_H))
        .pl(px(OUTLINE_BASE_PAD + outline_indent(entry.level)))
        .pr_2()
        .gap_2()
        .when(selected, |row| row.bg(rgb(tokens.selection)))
        .child(
            div()
                .flex_shrink_0()
                .font_family(MONO)
                .text_size(px(11.5))
                // `comment` is the dimmest tone a theme defines, which is what
                // "dim" has to mean when the palette is data.
                .text_color(rgb(syntax.comment))
                .child(entry.command.clone()),
        )
        .child(
            div()
                .flex_1()
                .truncate()
                .text_size(px(12.5))
                .text_color(rgb(tokens.text))
                .child(entry.title.clone()),
        )
}

/// A file header: file name on the left, total matches on the right.
fn file_header(
    tokens: ThemeTokens,
    path: &str,
    hits: &[&latexpad_core::SearchHit],
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(ROW_H))
        .px_3()
        .mt_1()
        .gap_2()
        .bg(rgb(tokens.panel2))
        .child(
            div()
                .flex_1()
                .truncate()
                .text_size(px(12.0))
                .text_color(rgb(tokens.text))
                .child(file_label(path).to_string()),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(11.0))
                .text_color(rgb(tokens.muted))
                .child(total_matches(hits).to_string()),
        )
}

/// One result row: line number, then the preview split around the match.
fn search_row(
    tokens: ThemeTokens,
    hit: &latexpad_core::SearchHit,
    query: &str,
) -> impl IntoElement {
    let (start, end) = highlight_ranges(hit);
    let (before, matched, after) = split_preview(&hit.preview, start, end);
    // A hit with no span and no preview would paint nothing; show the query
    // instead, as the webview build did.
    let matched = if matched.is_empty() && hit.preview.is_empty() {
        query
    } else {
        matched
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(ROW_H))
        .overflow_hidden()
        .child(
            div()
                .w(px(GUTTER_W))
                .flex_shrink_0()
                .pr_2()
                .text_right()
                .text_size(px(11.0))
                .text_color(rgb(tokens.muted))
                .child(hit.line.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .overflow_hidden()
                .child(mono_run(before, tokens.text))
                .child(mono_run(matched, tokens.accent_text).bg(rgb(tokens.accent)))
                .child(mono_run(after, tokens.text)),
        )
}

/// One run of preview text in the panel's mono face.
fn mono_run(text: &str, color: u32) -> Div {
    div()
        .font_family(MONO)
        .text_size(px(12.0))
        .whitespace_nowrap()
        .text_color(rgb(color))
        .child(text.to_string())
}

/// The muted row both panels show when they have nothing to list.
fn muted_row(tokens: ThemeTokens, message: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .h(px(ROW_H))
        .px_3()
        .text_size(px(12.0))
        .text_color(rgb(tokens.muted))
        .child(message.to_string())
}

/// How far a heading of `level` is indented: level 1 flush, one step per level.
fn outline_indent(level: u8) -> f32 {
    level.saturating_sub(1) as f32 * OUTLINE_INDENT
}

/// At most [`MAX_HITS`] rows, so the list cannot outgrow what a panel paints.
fn capped(hits: &[latexpad_core::SearchHit]) -> &[latexpad_core::SearchHit] {
    &hits[..hits.len().min(MAX_HITS)]
}

/// Group hits by file, keeping the order in which each file first appears.
///
/// The search already returns rows sorted by path, so a linear scan preserves
/// that order without building a map whose iteration order could reshuffle the
/// list between keystrokes.
fn grouped(hits: &[latexpad_core::SearchHit]) -> Vec<(&str, Vec<&latexpad_core::SearchHit>)> {
    let mut groups: Vec<(&str, Vec<&latexpad_core::SearchHit>)> = Vec::new();
    for hit in hits {
        match groups.iter_mut().find(|(path, _)| *path == hit.path) {
            Some((_, rows)) => rows.push(hit),
            None => groups.push((hit.path.as_str(), vec![hit])),
        }
    }
    groups
}

/// Matches in one file. `count` is per line, so the header needs the sum.
fn total_matches(hits: &[&latexpad_core::SearchHit]) -> u32 {
    hits.iter().map(|hit| hit.count).sum()
}

/// The last path component, for the file header. Both separators are accepted
/// because a project may have been written on another platform.
fn file_label(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Where the first match sits inside `hit.preview`, as UTF-16 offsets.
///
/// `column` is 1-based and counted from the start of the untrimmed line, while
/// `preview` has its indent removed, so the indent is subtracted first. Both
/// offsets are clamped to the preview: a stale hit must not panic a render.
fn highlight_ranges(hit: &latexpad_core::SearchHit) -> (usize, usize) {
    let preview_len = utf16_len(&hit.preview);
    let start = (hit.column.saturating_sub(1) as usize).saturating_sub(hit.indent as usize);
    let end = start.saturating_add(hit.length as usize);
    (start.min(preview_len), end.min(preview_len))
}

/// Split `preview` at two UTF-16 offsets into (before, match, after).
///
/// The offsets are converted back to byte boundaries because `&str` slices
/// need them. An offset that lands inside a surrogate pair — only a malformed
/// hit can produce one — is rounded up to the next character.
fn split_preview(preview: &str, start: usize, end: usize) -> (&str, &str, &str) {
    let before = byte_index(preview, start);
    let matched = byte_index(preview, end).max(before);
    (
        &preview[..before],
        &preview[before..matched],
        &preview[matched..],
    )
}

/// The byte offset of the character at UTF-16 offset `units`, or the end.
fn byte_index(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (byte, ch) in text.char_indices() {
        if seen >= units {
            return byte;
        }
        seen += ch.len_utf16();
    }
    text.len()
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use latexpad_core::SearchHit;

    /// A hit with the fields these tests care about; the rest are real values.
    fn hit(
        path: &str,
        line: u32,
        column: u32,
        length: u32,
        preview: &str,
        indent: u32,
        count: u32,
    ) -> SearchHit {
        SearchHit {
            path: path.to_string(),
            line,
            column,
            length,
            preview: preview.to_string(),
            indent,
            count,
        }
    }

    #[test]
    fn outline_indent_steps_one_level_at_a_time() {
        assert_eq!(outline_indent(1), 0.0);
        assert_eq!(outline_indent(2), 12.0);
        assert_eq!(outline_indent(7), 72.0);
        // A level of 0 should behave like level 1 rather than underflow.
        assert_eq!(outline_indent(0), 0.0);
    }

    #[test]
    fn groups_keep_first_sight_order_and_every_row() {
        let hits = vec![
            hit("b.tex", 3, 1, 2, "beta", 0, 4),
            hit("a.tex", 1, 1, 2, "alpha", 0, 1),
            hit("b.tex", 7, 5, 2, "again", 0, 1),
        ];
        let groups = grouped(&hits);

        assert_eq!(groups.len(), 2, "one group per file: {groups:?}");
        assert_eq!(groups[0].0, "b.tex", "first file seen leads");
        assert_eq!(groups[1].0, "a.tex");
        assert_eq!(groups[0].1.len(), 2);
        assert_eq!(
            groups[0].1.iter().map(|hit| hit.line).collect::<Vec<_>>(),
            vec![3, 7],
            "rows keep their input order inside a file"
        );
        assert_eq!(groups[1].1.len(), 1);
    }

    #[test]
    fn header_counts_matches_not_rows() {
        let hits = [
            hit("a.tex", 1, 1, 2, "one two", 0, 2),
            hit("a.tex", 2, 1, 2, "one", 0, 3),
        ];
        let rows: Vec<&SearchHit> = hits.iter().collect();
        assert_eq!(
            total_matches(&rows),
            5,
            "the header sums `count`, so two rows can report five matches"
        );
        assert_eq!(total_matches(&[]), 0);
    }

    #[test]
    fn header_label_is_the_file_name_on_either_platform() {
        assert_eq!(file_label("/papers/thesis/ch1/main.tex"), "main.tex");
        assert_eq!(file_label(r"C:\work\paper\refs.bib"), "refs.bib");
        assert_eq!(file_label("main.tex"), "main.tex");
        assert_eq!(file_label(""), "");
    }

    #[test]
    fn highlight_subtracts_the_removed_indent() {
        let hit = hit("a.tex", 2, 18, 9, "The dataset is Synthetic.", 2, 1);
        assert_eq!(highlight_ranges(&hit), (15, 24));
        assert_eq!(&hit.preview[15..24], "Synthetic");
    }

    #[test]
    fn highlight_clamps_to_the_preview() {
        // Indent deeper than the column would underflow; both ends clamp.
        let deep = hit("a.tex", 1, 2, 50, "abc", 10, 1);
        assert_eq!(highlight_ranges(&deep), (0, 3));

        // A column past the end of the preview paints nothing, not a panic.
        let past = hit("a.tex", 1, 40, 3, "short", 0, 1);
        assert_eq!(highlight_ranges(&past), (5, 5));
        assert_eq!(split_preview(&past.preview, 5, 5), ("short", "", ""));
    }

    #[test]
    fn split_preview_uses_utf16_offsets_for_wide_characters() {
        let hit = hit("a.tex", 1, 13, 4, "İstanbul is here", 0, 1);
        let (start, end) = highlight_ranges(&hit);
        assert_eq!((start, end), (12, 16));
        // `İ` is two bytes but one UTF-16 unit, so the byte slice must account
        // for the difference rather than assuming char == byte.
        assert_eq!(
            split_preview(&hit.preview, start, end),
            ("İstanbul is ", "here", "")
        );
    }

    #[test]
    fn split_preview_rounds_mid_surrogate_offsets_up() {
        // "a😀b": the emoji occupies UTF-16 units 1..3.
        assert_eq!(split_preview("a😀b", 1, 3), ("a", "😀", "b"));
        // An offset inside the pair cannot cut a character in half; both ends
        // round to the far side of it, so the whole emoji stays in the match.
        assert_eq!(split_preview("a😀b", 1, 2), ("a", "😀", "b"));
    }

    #[test]
    fn caps_the_rendered_rows_at_two_hundred() {
        let hits: Vec<SearchHit> = (0..250)
            .map(|n| hit("a.tex", n + 1, 1, 1, "x", 0, 1))
            .collect();
        assert_eq!(capped(&hits).len(), MAX_HITS);
        assert_eq!(capped(&hits[..3]).len(), 3);
        assert!(capped(&[]).is_empty());
    }
}
