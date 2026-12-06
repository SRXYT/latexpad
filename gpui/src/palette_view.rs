//! The palette card: the query line, the ranked rows, and the cursor row.
//!
//! A pure render over `palette.rs`. The ranking and the cursor position are
//! computed and tested there, so this file only paints what it is handed: it
//! owns no state and can be rebuilt on any frame. Keeping the view dumb is what
//! lets the behaviour that matters — which command comes first — be tested
//! without opening a window.

use gpui::prelude::*;
use gpui::{div, px, rgb, IntoElement};

use crate::palette::Command;
use crate::theme::ThemeTokens;

/// The card's outer width: wide enough for a long title beside a shortcut like
/// `Ctrl+Shift+E`, narrow enough to still read as a menu over the editor.
const CARD_W: f32 = 460.0;

/// The query line is taller than a row so the card opens on its field rather
/// than on a list that happens to start with text.
const QUERY_H: f32 = 34.0;

/// Past twelve rows a menu stops reading as a menu. The parent owns scrolling,
/// so the card draws the head of the ranking and drops the rest.
const VISIBLE_LIMIT: usize = 12;

/// Paints the palette card: the query as typed, up to twelve ranked rows, and
/// a muted row when nothing matches.
///
/// `ranked` holds indices into `commands`, best first; `active` is a position
/// in `ranked`, not in `commands`, and may sit past the rows that are drawn.
///
/// Deliberately draws no scroll container, no click targets and no key
/// handling: the parent owns the pointer, the keyboard and the document a
/// command acts on, none of which can be passed in as an argument here.
pub fn palette_panel(
    tokens: ThemeTokens,
    commands: &[Command],
    ranked: &[usize],
    active: usize,
    query: &str,
) -> impl gpui::IntoElement {
    let mut card = div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .bg(rgb(tokens.panel))
        .border_1()
        .border_color(rgb(tokens.border))
        .rounded_md()
        .shadow_lg()
        .child(query_row(tokens, query));

    let rows = visible(ranked);
    if rows.is_empty() {
        return card.child(muted_row(tokens, "No matches"));
    }
    for (position, index) in rows.iter().enumerate() {
        // `ranked` comes from `rank()`, so every index is in bounds; `get` only
        // keeps a stale list from panicking a frame.
        if let Some(command) = commands.get(*index) {
            card = card.child(command_row(tokens, command, is_active(position, active)));
        }
    }
    card
}

/// The query line: what has been typed, or the placeholder while it is empty.
fn query_row(tokens: ThemeTokens, query: &str) -> impl IntoElement {
    let (label, color) = if query.is_empty() {
        ("Type a command", tokens.muted)
    } else {
        (query, tokens.text)
    };
    div()
        .flex()
        .items_center()
        .h(px(QUERY_H))
        .px_3()
        .border_b_1()
        .border_color(rgb(tokens.border))
        .text_size(px(13.0))
        .text_color(rgb(color))
        .child(label.to_string())
}

/// One command row: the title on the left, its shortcut on the right.
fn command_row(tokens: ThemeTokens, command: &Command, selected: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(row_height()))
        .px_3()
        .gap_2()
        .when(selected, |row| row.bg(rgb(tokens.selection)))
        .child(
            div()
                .flex_1()
                .truncate()
                .text_size(px(12.5))
                .text_color(rgb(tokens.text))
                .child(command.title.to_string()),
        )
        // A command without a shortcut draws no key column at all, rather than
        // an empty text run that the flex gap would still space.
        .when(!command.keys.is_empty(), |row| {
            row.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.5))
                    .text_color(rgb(tokens.muted))
                    .child(command.keys.to_string()),
            )
        })
}

/// The muted row the card shows in place of a list when nothing matches.
fn muted_row(tokens: ThemeTokens, message: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .h(px(row_height()))
        .px_3()
        .text_size(px(12.0))
        .text_color(rgb(tokens.muted))
        .child(message.to_string())
}

/// Row height, matching the sidebar panels' 22 px rhythm.
fn row_height() -> f32 {
    22.0
}

/// The head of the ranking: at most [`VISIBLE_LIMIT`] rows, in order.
///
/// The tail is dropped rather than scrolled because the parent owns the scroll
/// container; a card that grew past the window would need one of its own.
fn visible(ranked: &[usize]) -> &[usize] {
    &ranked[..ranked.len().min(VISIBLE_LIMIT)]
}

/// Whether the row at `position` is the one under the cursor.
///
/// `position` is an offset into the drawn rows and `active` is an offset into
/// the full ranking. A query that narrows the list can leave `active` past what
/// is drawn; then no row is selected, which is not a panic.
fn is_active(position: usize, active: usize) -> bool {
    position == active
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_keeps_the_first_twelve_in_order() {
        let ranked: Vec<usize> = (0..20).collect();
        assert_eq!(visible(&ranked), &ranked[..VISIBLE_LIMIT]);
        assert_eq!(visible(&ranked).len(), VISIBLE_LIMIT);
    }

    #[test]
    fn visible_leaves_short_and_empty_lists_untouched() {
        assert_eq!(visible(&[7]), &[7]);
        assert_eq!(
            visible(&[5, 2, 9, 0]),
            &[5, 2, 9, 0],
            "order is the ranking's"
        );
        assert!(visible(&[]).is_empty());
    }

    #[test]
    fn visible_leaves_exactly_twelve_alone() {
        let ranked: Vec<usize> = (0..VISIBLE_LIMIT).collect();
        assert_eq!(visible(&ranked), &ranked[..]);
    }

    #[test]
    fn an_active_past_the_visible_rows_selects_nothing() {
        let rows = visible(&[3, 1, 4]);
        // The cursor can outrun a shrinking result list, so the one-past-the-end
        // position and far larger values both have to select nothing.
        let none_selected = |active: usize| {
            rows.iter()
                .enumerate()
                .all(|(pos, _)| !is_active(pos, active))
        };
        assert!(none_selected(rows.len()));
        assert!(none_selected(99));
        // In range, including the last drawn row, the cursor still lands.
        assert!(is_active(0, 0));
        assert!(is_active(rows.len() - 1, rows.len() - 1));
    }

    #[test]
    fn row_height_matches_the_panels() {
        assert_eq!(row_height(), 22.0);
    }
}
