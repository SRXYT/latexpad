//! Pure helpers for the sidebar panels.
//!
//! The rows themselves are built in the view, because a row has to carry a click
//! handler and a handler needs the view's context. What lives here is everything
//! that can be decided without one — grouping search hits by file, indenting an
//! outline by heading level, capping a list, and the UTF-16 arithmetic a search
//! preview needs — so it can be tested without a window.

/// One heading level steps in by this much. The webview used 9 px on a narrow
/// 240 px panel; 12 keeps seven levels distinguishable without wasting the
/// width a title needs.
const OUTLINE_INDENT: f32 = 12.0;

/// A single-letter query can match thousands of lines. The webview build drew
/// at most 200 rows, and a list that is rebuilt on every keystroke should not
/// build more than it can show.
const MAX_HITS: usize = 200;

/// How far a heading of `level` is indented: level 1 flush, one step per level.
pub fn outline_indent(level: u8) -> f32 {
    level.saturating_sub(1) as f32 * OUTLINE_INDENT
}

/// At most [`MAX_HITS`] rows, so the list cannot outgrow what a panel paints.
pub fn capped(hits: &[latexpad_core::SearchHit]) -> &[latexpad_core::SearchHit] {
    &hits[..hits.len().min(MAX_HITS)]
}

/// Group hits by file, keeping the order in which each file first appears.
///
/// The search already returns rows sorted by path, so a linear scan preserves
/// that order without building a map whose iteration order could reshuffle the
/// list between keystrokes.
pub fn grouped(hits: &[latexpad_core::SearchHit]) -> Vec<(&str, Vec<&latexpad_core::SearchHit>)> {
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
pub fn total_matches(hits: &[&latexpad_core::SearchHit]) -> u32 {
    hits.iter().map(|hit| hit.count).sum()
}

/// The last path component, for the file header. Both separators are accepted
/// because a project may have been written on another platform.
pub fn file_label(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Where the first match sits inside `hit.preview`, as UTF-16 offsets.
///
/// `column` is 1-based and counted from the start of the untrimmed line, while
/// `preview` has its indent removed, so the indent is subtracted first. Both
/// offsets are clamped to the preview: a stale hit must not panic a render.
pub fn highlight_ranges(hit: &latexpad_core::SearchHit) -> (usize, usize) {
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
pub fn split_preview(preview: &str, start: usize, end: usize) -> (&str, &str, &str) {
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

pub fn utf16_len(text: &str) -> usize {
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
