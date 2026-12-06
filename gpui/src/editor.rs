//! The editor buffer: text, cursor, selection and undo.
//!
//! Deliberately GUI-free, like `crates/core`: every operation is a pure
//! function of the buffer, so it is unit-tested without a window and the view
//! only paints what it reads. That split is what makes the editor the part of
//! this rewrite that can be trusted while it is still young.

use std::path::{Path, PathBuf};

/// A caret position: a line index and a byte column inside that line.
///
/// Columns are bytes, not characters, because that is what `String` slicing
/// wants; every cursor movement goes through `prev_boundary`/`next_boundary`
/// so a multi-byte character is never split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Point {
    pub line: usize,
    pub col: usize,
}

impl Point {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// The state an undo step restores. Text is cloned: a document that fits in a
/// buffer also fits in a few hundred of these, and clone-undo cannot corrupt
/// the buffer the way a delta log with an off-by-one can.
#[derive(Clone)]
struct Snapshot {
    lines: Vec<String>,
    cursor: Point,
    anchor: Point,
}

pub struct Buffer {
    pub path: PathBuf,
    pub lines: Vec<String>,
    pub cursor: Point,
    /// The other end of the selection. Equal to `cursor` means no selection.
    pub anchor: Point,
    pub dirty: bool,
    /// Bumped on every change, so the view can tell whether its cached rows
    /// are still current without diffing the text.
    pub revision: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// True while consecutive insertions share one undo step, so typing a word
    /// undoes as a word rather than a keystroke.
    typing: bool,
}

impl Buffer {
    pub fn new(path: PathBuf, text: &str) -> Self {
        let mut lines: Vec<String> = text.split('\n').map(|line| line.to_string()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Self {
            path,
            lines,
            cursor: Point::default(),
            anchor: Point::default(),
            dirty: false,
            revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text =
            std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        Ok(Self::new(path.to_path_buf(), &text))
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, index: usize) -> &str {
        self.lines.get(index).map(String::as_str).unwrap_or("")
    }

    /// Write the buffer back, so a compile sees what the user sees.
    pub fn save(&mut self) -> Result<(), String> {
        std::fs::write(&self.path, self.text())
            .map_err(|e| format!("write {}: {e}", self.path.display()))?;
        self.dirty = false;
        Ok(())
    }

    /// The selection as an ordered pair, or `None` when the caret is alone.
    pub fn selection(&self) -> Option<(Point, Point)> {
        if self.anchor == self.cursor {
            None
        } else if self.anchor < self.cursor {
            Some((self.anchor, self.cursor))
        } else {
            Some((self.cursor, self.anchor))
        }
    }

    /// Characters before the caret on its line — the monospace advance count
    /// the view needs to place a caret without measuring text.
    pub fn caret_chars(&self) -> usize {
        self.line(self.cursor.line)[..self.cursor.col.min(self.line(self.cursor.line).len())]
            .chars()
            .count()
    }

    pub fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.delete_selection_interior(EditKind::Typing);
        self.record(EditKind::Typing);

        let line = self.cursor.line.min(self.lines.len() - 1);
        let col = self.cursor.col.min(self.lines[line].len());
        let head = self.lines[line][..col].to_string();
        let tail = self.lines[line][col..].to_string();

        let mut pieces: Vec<String> = text.split('\n').map(str::to_string).collect();
        if pieces.len() == 1 {
            let inserted = pieces.remove(0);
            let col = head.len() + inserted.len();
            self.lines[line] = format!("{head}{inserted}{tail}");
            self.cursor = Point::new(line, col);
        } else {
            let first = pieces.remove(0);
            let last = pieces.pop().unwrap_or_default();
            let mut new_lines = Vec::with_capacity(pieces.len() + 2);
            new_lines.push(format!("{head}{first}"));
            new_lines.extend(pieces);
            new_lines.push(format!("{last}{tail}"));
            let cursor_line = line + new_lines.len() - 1;
            let cursor_col = last.len();
            self.lines.splice(line..=line, new_lines);
            self.cursor = Point::new(cursor_line, cursor_col);
        }
        self.anchor = self.cursor;
        self.touch();
    }

    /// Delete behind the caret: a character, or the line break that joins it to
    /// the line above.
    pub fn backspace(&mut self) {
        if self.delete_selection_interior(EditKind::Other) {
            return;
        }
        let point = self.cursor;
        if point.col == 0 && point.line == 0 {
            return;
        }
        self.record(EditKind::Other);
        if point.col > 0 {
            let line = &self.lines[point.line];
            let previous = prev_boundary(line, point.col);
            self.lines[point.line].replace_range(previous..point.col, "");
            self.cursor = Point::new(point.line, previous);
        } else {
            let above_len = self.lines[point.line - 1].len();
            let tail = self.lines.remove(point.line);
            self.lines[point.line - 1].push_str(&tail);
            self.cursor = Point::new(point.line - 1, above_len);
        }
        self.anchor = self.cursor;
        self.touch();
    }

    /// Delete ahead of the caret: a character, or the break that pulls the next
    /// line up.
    pub fn delete_forward(&mut self) {
        if self.delete_selection_interior(EditKind::Other) {
            return;
        }
        let point = self.cursor;
        let line_len = self.line(point.line).len();
        if point.col >= line_len && point.line + 1 >= self.lines.len() {
            return;
        }
        self.record(EditKind::Other);
        if point.col < line_len {
            let line = &self.lines[point.line];
            let next = next_boundary(line, point.col);
            self.lines[point.line].replace_range(point.col..next, "");
        } else {
            let next_line = self.lines.remove(point.line + 1);
            self.lines[point.line].push_str(&next_line);
        }
        self.anchor = self.cursor;
        self.touch();
    }

    pub fn move_left(&mut self, extend: bool) {
        let point = self.cursor;
        let moved = if point.col > 0 {
            Point::new(point.line, prev_boundary(self.line(point.line), point.col))
        } else if point.line > 0 {
            Point::new(point.line - 1, self.line(point.line - 1).len())
        } else {
            point
        };
        self.move_to(moved, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        let point = self.cursor;
        let line_len = self.line(point.line).len();
        let moved = if point.col < line_len {
            Point::new(point.line, next_boundary(self.line(point.line), point.col))
        } else if point.line + 1 < self.lines.len() {
            Point::new(point.line + 1, 0)
        } else {
            point
        };
        self.move_to(moved, extend);
    }

    /// Vertical movement keeps the caret's character column where it can: a
    /// move down through a short line and back out returns to the same column,
    /// which is what every editor does and what byte columns cannot do alone.
    pub fn move_vertical(&mut self, delta: isize, extend: bool) {
        let target =
            (self.cursor.line as isize + delta).clamp(0, self.lines.len() as isize - 1) as usize;
        let wanted = self.caret_chars();
        let line = self.line(target);
        // Walk to the wanted *character* column, then keep the byte offset of
        // that character so a multi-byte line lands on a real boundary.
        let col = line
            .char_indices()
            .map(|(byte, _)| byte)
            .chain(std::iter::once(line.len()))
            .nth(wanted)
            .unwrap_or(line.len());
        self.move_to(Point::new(target, col), extend);
    }

    pub fn move_home(&mut self, extend: bool) {
        self.move_to(Point::new(self.cursor.line, 0), extend);
    }

    pub fn move_end(&mut self, extend: bool) {
        let line = self.cursor.line;
        self.move_to(Point::new(line, self.line(line).len()), extend);
    }

    pub fn move_to(&mut self, point: Point, extend: bool) {
        self.cursor = self.clamp(point);
        if !extend {
            self.anchor = self.cursor;
        }
        // Any caret move ends the typing run: the next insertion starts a new
        // undo step rather than growing the previous one.
        self.typing = false;
    }

    /// The selected text, if there is a selection.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.text_in_range(start, end))
    }

    /// The text between two points, which may span lines.
    fn text_in_range(&self, start: Point, end: Point) -> String {
        if start.line == end.line {
            return self.line(start.line)[start.col..end.col].to_string();
        }
        let mut out = String::new();
        out.push_str(&self.line(start.line)[start.col..]);
        for line in start.line + 1..end.line {
            out.push('\n');
            out.push_str(self.line(line));
        }
        out.push('\n');
        out.push_str(&self.line(end.line)[..end.col]);
        out
    }

    /// Select `from..to` (character columns) on a line, clamped to it.
    pub fn select_range(&mut self, line: usize, from: usize, to: usize) {
        let line = line.min(self.lines.len().saturating_sub(1));
        let (from, to) = {
            let text = self.line(line);
            let clamp = |column: usize| {
                text.char_indices()
                    .nth(column)
                    .map(|(offset, _)| offset)
                    .unwrap_or(text.len())
            };
            (clamp(from), clamp(to))
        };
        self.anchor = Point::new(line, from);
        self.cursor = Point::new(line, to);
        self.typing = false;
    }

    /// Select the whole document.
    pub fn select_all(&mut self) {
        self.anchor = Point::new(0, 0);
        let last = self.lines.len().saturating_sub(1);
        self.cursor = Point::new(last, self.line(last).len());
        self.typing = false;
    }

    /// Delete the selection, reporting whether there was one.
    pub fn delete_selection(&mut self) -> bool {
        self.delete_selection_interior(EditKind::Other)
    }

    /// Wrap the selection — or the word under the caret — in `open`..`close`.
    ///
    /// Returns the range of the wrapped text so a caller can leave the caret
    /// inside the braces, which is where an author wants to be after asking for
    /// \\textbf{}.
    pub fn wrap(&mut self, open: &str, close: &str) -> bool {
        let (start, end) = match self.selection() {
            Some(selection) => selection,
            None => {
                let line = self.cursor.line;
                let text = self.line(line).to_string();
                let caret = self.cursor.col;
                let start = text[..caret]
                    .char_indices()
                    .rev()
                    .find(|(_, character)| !character.is_alphanumeric())
                    .map(|(offset, character)| offset + character.len_utf8())
                    .unwrap_or(0);
                let end = text[caret..]
                    .char_indices()
                    .find(|(_, character)| !character.is_alphanumeric())
                    .map(|(offset, _)| caret + offset)
                    .unwrap_or(text.len());
                (Point::new(line, start), Point::new(line, end))
            }
        };
        // The range is authoritative, not `selected_text`: with no selection the
        // range was widened to the word under the caret, and asking for the
        // selection again would hand back an empty string.
        let body = self.text_in_range(start, end);
        let replacement = format!("{open}{body}{close}");
        self.replace_range(start, end, &replacement);
        // Put the caret between the delimiters, before the closing one.
        let inside = format!("{open}{body}").len();
        let line = start.line;
        let col = start.col + inside;
        self.cursor = Point::new(line, col);
        self.anchor = self.cursor;
        self.typing = false;
        true
    }

    /// Toggle `%` on every line the selection touches.
    ///
    /// Commenting is all-or-nothing: if any line is uncommented they all get a
    /// comment, which is what "comment this" means when half of it already is.
    pub fn toggle_comment(&mut self) -> bool {
        let (start, end) = match self.selection() {
            Some(selection) => selection,
            None => (self.cursor, self.cursor),
        };
        let first = start.line;
        let last = end.line.min(self.lines.len().saturating_sub(1));
        let all_commented =
            (first..=last).all(|line| self.line(line).trim_start().starts_with('%'));

        for line in first..=last {
            let text = self.line(line).to_string();
            let indent = text.len() - text.trim_start().len();
            if all_commented {
                // Remove the marker and the one space we add, nothing else.
                let rest = &text[indent..];
                let stripped = rest.trim_start_matches('%').trim_start_matches(' ');
                let new = format!("{}{}", &text[..indent], stripped);
                self.replace_range(Point::new(line, 0), Point::new(line, text.len()), &new);
            } else {
                let new = format!("{}% {}", &text[..indent], &text[indent..]);
                self.replace_range(Point::new(line, 0), Point::new(line, text.len()), &new);
            }
        }
        self.anchor = Point::new(first, 0);
        self.cursor = Point::new(last, self.line(last).len());
        self.typing = false;
        true
    }

    /// Wrap the selected lines in an environment, one `\item` per line.
    ///
    /// This is the "make this a list" gesture: the lines become items rather
    /// than being left as bare text inside an environment, which is the state
    /// LaTeX rejects.
    pub fn wrap_in_list(&mut self, environment: &str) -> bool {
        let (start, end) = match self.selection() {
            Some(selection) => selection,
            None => {
                // No selection: make an empty list to type into.
                self.insert(&format!(
                    "\\begin{{{environment}}}\n  \\item \n\\end{{{environment}}}\n"
                ));
                return true;
            }
        };
        let first = start.line;
        let last = end.line.min(self.lines.len().saturating_sub(1));
        let mut body = String::new();
        for line in first..=last {
            let text = self.line(line).trim();
            if text.is_empty() {
                continue;
            }
            // An existing \item is not doubled: re-listing a list should be
            // idempotent.
            if text.starts_with("\\item") {
                body.push_str(&format!("  {text}\n"));
            } else {
                body.push_str(&format!("  \\item {text}\n"));
            }
        }
        let block = format!("\\begin{{{environment}}}\n{body}\\end{{{environment}}}");
        let whole = self.lines[first..=last].join("\n");
        self.replace_range(Point::new(first, 0), Point::new(last, whole.len()), &block);
        self.typing = false;
        true
    }

    /// Insert text at the caret, replacing the selection.
    pub fn insert_block(&mut self, text: &str) {
        self.insert(text);
        self.typing = false;
    }

    /// Replace `from..to` on the caret's line with `text`, leaving the caret at
    /// the end of the insertion.
    ///
    /// Byte offsets, and the caller is expected to pass offsets of ASCII query
    /// text (a command name). The buffer stores lines as `String`, so this is
    /// exact for UTF-8 rather than pretending columns are characters.
    /// Replace the text between two points with `text`, joining or splitting
    /// lines as needed. One undo step for the whole replacement: a wrap that
    /// took three undos to reverse would be worse than the edit.
    pub fn replace_range(&mut self, start: Point, end: Point, text: &str) {
        let (start, end) = if (start.line, start.col) <= (end.line, end.col) {
            (start, end)
        } else {
            (end, start)
        };
        let start_line = start.line.min(self.lines.len() - 1);
        let end_line = end.line.min(self.lines.len() - 1);
        let start_col = start.col.min(self.lines[start_line].len());
        let end_col = end.col.min(self.lines[end_line].len());

        let head = self.lines[start_line][..start_col].to_string();
        let tail = self.lines[end_line][end_col..].to_string();

        self.record(EditKind::Other);
        let mut pieces: Vec<String> = text.split('\n').map(str::to_string).collect();
        let count = pieces.len();
        if count == 1 {
            let body = pieces.remove(0);
            let merged = format!("{head}{body}{tail}");
            self.lines.splice(start_line..=end_line, [merged]);
            self.cursor = Point::new(start_line, head.len() + body.len());
        } else {
            let first = pieces.remove(0);
            let last = pieces.pop().unwrap_or_default();
            let mut new_lines = Vec::with_capacity(count);
            new_lines.push(format!("{head}{first}"));
            new_lines.extend(pieces);
            new_lines.push(format!("{last}{tail}"));
            let cursor_line = start_line + count - 1;
            let cursor_col = last.len();
            self.lines.splice(start_line..=end_line, new_lines);
            self.cursor = Point::new(cursor_line, cursor_col);
        }
        self.anchor = self.cursor;
        self.touch();
    }

    pub fn replace_line_range(&mut self, from: usize, to: usize, text: &str) {
        let line = self.cursor.line;
        let line_text = self.lines[line].clone();
        let from = from.min(line_text.len());
        let to = to.min(line_text.len()).max(from);
        self.record(EditKind::Other);
        self.lines[line] = format!("{}{}{}", &line_text[..from], text, &line_text[to..]);
        let col = from + text.len();
        self.cursor = Point::new(line, col);
        self.anchor = self.cursor;
        self.touch();
    }

    pub fn undo(&mut self) {
        if let Some(snapshot) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(snapshot);
            self.typing = false;
        }
    }

    pub fn redo(&mut self) {
        if let Some(snapshot) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(snapshot);
            self.typing = false;
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.lines = snapshot.lines;
        self.cursor = self.clamp(snapshot.cursor);
        self.anchor = self.clamp(snapshot.anchor);
        self.revision += 1;
        self.dirty = true;
    }

    fn clamp(&self, point: Point) -> Point {
        let line = point.line.min(self.lines.len().saturating_sub(1));
        let col = point.col.min(self.line(line).len());
        Point::new(line, col)
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    /// Remember the state before an edit. A run of typing shares one snapshot,
    /// so `undo` takes back a word rather than one keystroke.
    fn record(&mut self, kind: EditKind) {
        if kind == EditKind::Typing && self.typing {
            return;
        }
        self.undo.push(self.snapshot());
        // The stack is bounded: a document being edited for an hour must not
        // grow without limit.
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing = kind == EditKind::Typing;
    }

    fn touch(&mut self) {
        self.revision += 1;
        self.dirty = true;
    }

    /// Remove the selected text, if any, as the first half of an edit.
    fn delete_selection_interior(&mut self, kind: EditKind) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        self.record(kind);
        let tail = self.lines[end.line][end.col..].to_string();
        self.lines[start.line].truncate(start.col);
        self.lines[start.line].push_str(&tail);
        self.lines.drain(start.line + 1..=end.line);
        self.cursor = start;
        self.anchor = start;
        self.touch();
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Typing,
    Other,
}

/// The start of the character before `col`, on a UTF-8 boundary.
fn prev_boundary(line: &str, col: usize) -> usize {
    let col = col.min(line.len());
    line[..col]
        .char_indices()
        .next_back()
        .map(|(byte, _)| byte)
        .unwrap_or(0)
}

/// The start of the character after `col`, on a UTF-8 boundary.
fn next_boundary(line: &str, col: usize) -> usize {
    let col = col.min(line.len());
    line[col..]
        .chars()
        .next()
        .map(|c| col + c.len_utf8())
        .unwrap_or(line.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        Buffer::new(PathBuf::from("test.tex"), text)
    }

    #[test]
    fn loads_lines_and_starts_at_the_top() {
        let buf = buffer("one\ntwo\nthree");
        assert_eq!(buf.line_count(), 3);
        assert_eq!(buf.cursor, Point::new(0, 0));
        assert_eq!(buf.text(), "one\ntwo\nthree");
        assert!(!buf.dirty);
    }

    #[test]
    fn typing_inserts_at_the_caret() {
        let mut buf = buffer("ac");
        buf.move_to(Point::new(0, 1), false);
        buf.insert("b");
        assert_eq!(buf.text(), "abc");
        assert_eq!(buf.cursor, Point::new(0, 2));
        assert!(buf.dirty);
    }

    #[test]
    fn a_newline_splits_the_line() {
        let mut buf = buffer("onetwo");
        buf.move_to(Point::new(0, 3), false);
        buf.insert("\n");
        assert_eq!(buf.lines, vec!["one".to_string(), "two".to_string()]);
        assert_eq!(buf.cursor, Point::new(1, 0));
    }

    #[test]
    fn a_pasted_paragraph_splits_into_lines() {
        let mut buf = buffer("");
        buf.insert("a\nb\nc");
        assert_eq!(
            buf.lines,
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
        assert_eq!(buf.cursor, Point::new(2, 1));
    }

    #[test]
    fn backspace_joins_lines_at_the_start() {
        let mut buf = buffer("one\ntwo");
        buf.move_to(Point::new(1, 0), false);
        buf.backspace();
        assert_eq!(buf.lines, vec!["onetwo".to_string()]);
        assert_eq!(buf.cursor, Point::new(0, 3));
    }

    #[test]
    fn delete_pulls_the_next_line_up() {
        let mut buf = buffer("one\ntwo");
        buf.move_to(Point::new(0, 3), false);
        buf.delete_forward();
        assert_eq!(buf.lines, vec!["onetwo".to_string()]);
    }

    #[test]
    fn movement_is_clamped_at_the_edges() {
        let mut buf = buffer("ab\ncdef");
        buf.move_left(false);
        assert_eq!(buf.cursor, Point::new(0, 0));
        buf.move_end(false);
        buf.move_vertical(1, false);
        assert_eq!(buf.cursor, Point::new(1, 2), "keeps the character column");
        buf.move_right(false);
        buf.move_right(false);
        buf.move_right(false);
        assert_eq!(buf.cursor, Point::new(1, 4));
    }

    #[test]
    fn a_selection_is_deleted_by_the_next_keystroke() {
        let mut buf = buffer("hello world");
        buf.move_to(Point::new(0, 6), false);
        buf.move_end(true);
        buf.insert("there");
        assert_eq!(buf.text(), "hello there");
    }

    #[test]
    fn undo_takes_back_a_typing_run_as_one_step() {
        let mut buf = buffer("");
        buf.insert("a");
        buf.insert("b");
        buf.insert("c");
        buf.undo();
        assert_eq!(buf.text(), "");
        buf.redo();
        assert_eq!(buf.text(), "abc");
    }

    #[test]
    fn a_caret_move_starts_a_new_undo_step() {
        let mut buf = buffer("");
        buf.insert("ab");
        buf.move_left(false);
        buf.insert("X");
        assert_eq!(buf.text(), "aXb");
        buf.undo();
        assert_eq!(buf.text(), "ab", "only the second insertion is undone");
    }

    #[test]
    fn multibyte_characters_are_never_split() {
        let mut buf = buffer("naïve");
        buf.move_end(false);
        buf.move_left(false);
        buf.backspace();
        assert_eq!(buf.text(), "naïe");
        assert!(buf.text().is_char_boundary(buf.cursor.col));
    }

    #[test]
    fn wrap_uses_the_selection_and_leaves_the_caret_inside() {
        let mut buf = buffer("hello world");
        buf.select_range(0, 0, 5);
        assert!(buf.wrap("\\textbf{", "}"));
        assert_eq!(buf.text(), "\\textbf{hello} world");
        // The caret sits before the closing brace, ready to type.
        assert_eq!(buf.line(0)[..buf.cursor.col].chars().last(), Some('o'));
        assert_eq!(&buf.line(0)[buf.cursor.col..], "} world");
    }

    #[test]
    fn wrap_without_a_selection_takes_the_word_under_the_caret() {
        let mut buf = buffer("a word here");
        buf.move_to(Point::new(0, 4), false);
        buf.wrap("\\emph{", "}");
        assert_eq!(buf.text(), "a \\emph{word} here");
    }

    #[test]
    fn wrap_is_one_undo_step() {
        let mut buf = buffer("hello");
        buf.select_all();
        buf.wrap("\\textbf{", "}");
        assert_eq!(buf.text(), "\\textbf{hello}");
        buf.undo();
        assert_eq!(buf.text(), "hello");
    }

    #[test]
    fn comment_toggles_every_selected_line_together() {
        let mut buf = buffer("one\ntwo\nthree");
        buf.select_range(0, 0, 0);
        buf.move_vertical(1, true);
        assert!(buf.toggle_comment());
        assert_eq!(buf.text(), "% one\n% two\nthree");
        // Toggling again removes what it added, not the indentation.
        buf.toggle_comment();
        assert_eq!(buf.text(), "one\ntwo\nthree");
    }

    #[test]
    fn comment_respects_indentation() {
        let mut buf = buffer("    indented");
        buf.move_to(Point::new(0, 6), false);
        buf.toggle_comment();
        assert_eq!(buf.text(), "    % indented");
        buf.toggle_comment();
        assert_eq!(buf.text(), "    indented");
    }

    #[test]
    fn list_makes_items_out_of_the_selected_lines() {
        let mut buf = buffer("first\nsecond");
        buf.select_range(0, 0, 0);
        buf.move_vertical(1, true);
        assert!(buf.wrap_in_list("itemize"));
        let text = buf.text();
        assert!(text.starts_with("\\begin{itemize}\n"));
        assert!(text.contains("  \\item first"));
        assert!(text.contains("  \\item second"));
        assert!(text.trim_end().ends_with("\\end{itemize}"));
    }

    #[test]
    fn listing_twice_does_not_double_the_items() {
        let mut buf = buffer("first\nsecond");
        buf.select_range(0, 0, 0);
        buf.move_vertical(1, true);
        buf.wrap_in_list("itemize");
        let once = buf.text();
        buf.select_all();
        buf.wrap_in_list("itemize");
        assert!(!buf.text().contains("\\item \\item"));
        assert!(buf.text().contains("\\item first"));
        assert!(once.contains("\\item first"));
    }

    #[test]
    fn replace_range_joins_lines_and_is_one_undo_step() {
        let mut buf = buffer("a\nb\nc");
        buf.replace_range(Point::new(0, 1), Point::new(2, 0), "X");
        assert_eq!(buf.text(), "aXc");
        buf.undo();
        assert_eq!(buf.text(), "a\nb\nc");
    }

    #[test]
    fn replace_range_handles_an_inverted_range() {
        let mut buf = buffer("abc");
        buf.replace_range(Point::new(0, 3), Point::new(0, 1), "Z");
        assert_eq!(buf.text(), "aZ");
    }
}
