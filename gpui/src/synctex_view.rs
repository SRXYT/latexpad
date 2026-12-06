//! Mapping between the pixels of the rendered page and SyncTeX's coordinates.
//!
//! Two coordinate systems meet in this file:
//!
//! * the pane paints a bitmap of the page scaled to `shown` logical pixels, so
//!   a click arrives as a pixel offset from the bitmap's top-left corner;
//! * SyncTeX works in PDF points with the origin at the top-left of the page,
//!   y growing downwards — the same origin and direction, so the mapping is a
//!   plain per-axis scale.
//!
//! Pages are numbered differently on each side. `pdf::RenderedPage::index` —
//! and therefore the `page` argument of [`reverse_at`] — is zero-based, while a
//! `.synctex` file numbers its pages from 1. [`reverse_at`] is the only place
//! that converts, so callers pass a rendered index and never do arithmetic on
//! it. [`forward_box`] comes back with the 1-based number the file uses.
//!
//! Every conversion between the two spaces lives here, so the click path has
//! exactly one place to be wrong.

// The pane adopts these helpers in the SyncTeX lane; until then nothing calls
// them from non-test code. `main.rs` gives the other not-yet-wired leaves the
// same allow, but it cannot be edited from here.
#![allow(dead_code)]

use latexpad_core::{ForwardHit, ReverseHit, SyncTeX};

/// Convert a point in the shown page image to PDF points.
///
/// `px`/`py` are logical pixels from the bitmap's top-left; `shown_w`/`shown_h`
/// are the bitmap's size and `page_w`/`page_h` the page's size in PDF points.
/// A degenerate (zero or negative) shown size yields `(0, 0)`, so callers must
/// reject such sizes before trusting the result — [`reverse_at`] does.
pub fn image_to_points(
    px: f32,
    py: f32,
    shown_w: f32,
    shown_h: f32,
    page_w: f32,
    page_h: f32,
) -> (f64, f64) {
    let x = if shown_w > 0.0 {
        px as f64 * page_w as f64 / shown_w as f64
    } else {
        0.0
    };
    let y = if shown_h > 0.0 {
        py as f64 * page_h as f64 / shown_h as f64
    } else {
        0.0
    };
    (x, y)
}

/// Which source line a click at the given image pixels belongs to.
///
/// `page` is a *zero-based* rendered page index (`RenderedPage::index`), not a
/// SyncTeX page number; the `checked_add(1)` below is the one and only
/// conversion. `shown` is the bitmap's size in logical pixels and `page_pt` the
/// page's size in PDF points, both needed to scale the click.
///
/// Returns `None` when the click did not land on a page that has records:
/// outside the bitmap, on a degenerate size, or on an empty page.
pub fn reverse_at(
    index: &SyncTeX,
    page: u32,
    px: f32,
    py: f32,
    shown: (f32, f32),
    page_pt: (f32, f32),
) -> Option<ReverseHit> {
    let (shown_w, shown_h) = shown;
    let (page_w, page_h) = page_pt;

    // Reject rather than clamp: `SyncTeX::reverse` never gives up on a page
    // that has any record — its last pass picks the *nearest* box. Clamping a
    // click in the gutter onto the page edge, or passing one through, would
    // therefore return a confident line number for a place the user did not
    // click. `is_finite` also filters NaN and infinities, which a chain of
    // comparisons on partially ordered floats would let through.
    let on_page = px.is_finite()
        && py.is_finite()
        && shown_w.is_finite()
        && shown_h.is_finite()
        && page_w.is_finite()
        && page_h.is_finite()
        && shown_w > 0.0
        && shown_h > 0.0
        && page_w > 0.0
        && page_h > 0.0
        && px >= 0.0
        && px <= shown_w
        && py >= 0.0
        && py <= shown_h;
    if !on_page {
        return None;
    }

    let (x, y) = image_to_points(px, py, shown_w, shown_h, page_w, page_h);
    // SyncTeX counts pages from one; the pane's page index counts from zero.
    let synctex_page = page.checked_add(1)?;
    index.reverse(synctex_page, x, y)
}

/// Where a source line is drawn, for the marker the pane paints after a jump.
///
/// The hit is in PDF points from the page's top-left — the space [`reverse_at`]
/// consumes — but its `page` field is the *1-based* SyncTeX page number, so a
/// caller scrolling the preview subtracts one.
///
/// A hit on page 0 is dropped: the parser leaves a box outside any `{page`
/// marker on page 0, which names no page of the document, so there is nowhere
/// on screen to point at it.
pub fn forward_box(index: &SyncTeX, path: &std::path::Path, line: u32) -> Option<ForwardHit> {
    let hit = index.forward(path, line)?;
    if hit.page == 0 {
        return None;
    }
    Some(hit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use latexpad_core::synctex::{BoxRecord, PointRecord};

    /// A4-ish page in PDF points; the bitmap is drawn at whatever size the
    /// pane gives it, so tests vary `shown` against this fixed page.
    const PAGE: (f32, f32) = (600.0, 800.0);

    fn box_at(page: u32, line: u32, x: f64, y: f64, w: f64, h: f64, d: f64) -> BoxRecord {
        BoxRecord {
            tag: 1,
            page,
            line,
            column: None,
            x,
            y,
            width: w,
            height: h,
            depth: d,
        }
    }

    fn point_at(page: u32, line: u32, x: f64, y: f64) -> PointRecord {
        PointRecord {
            tag: 1,
            page,
            line,
            column: None,
            x,
            y,
        }
    }

    /// Page 1 (SyncTeX numbering) with the page vbox, one word box on line 12
    /// and two word nodes on lines 12 and 21. Mirrors what Tectonic emits: a
    /// handful of boxes, and the per-word points that actually decide most
    /// reverse hits.
    fn index() -> SyncTeX {
        SyncTeX {
            inputs: vec!["/tmp/a.tex".to_string()],
            boxes: vec![
                box_at(1, 1, 0.0, 800.0, 600.0, 800.0, 0.0),
                box_at(1, 12, 100.0, 200.0, 80.0, 10.0, 2.0),
            ],
            points: vec![point_at(1, 12, 110.0, 196.0), point_at(1, 21, 300.0, 400.0)],
        }
    }

    #[test]
    fn image_to_points_scales_per_axis() {
        // A bitmap drawn at exactly the page size is an identity map.
        assert_eq!(
            image_to_points(150.0, 200.0, 600.0, 800.0, 600.0, 800.0),
            (150.0, 200.0)
        );
        // Half-size bitmap: every pixel covers two points.
        assert_eq!(
            image_to_points(150.0, 200.0, 300.0, 400.0, 600.0, 800.0),
            (300.0, 400.0)
        );
        // Unknown shown size: defined answer, but no caller should use it.
        assert_eq!(
            image_to_points(150.0, 200.0, 0.0, 0.0, 600.0, 800.0),
            (0.0, 0.0)
        );
    }

    #[test]
    fn a_click_inside_a_word_box_resolves_to_its_line() {
        // Shown at page size, so pixels and points coincide: the middle of the
        // page's text box on line 12.
        let hit = reverse_at(&index(), 0, 120.0, 198.0, PAGE, PAGE);
        assert_eq!(
            hit.map(|h| (h.line, h.file)),
            Some((12, "/tmp/a.tex".to_string()))
        );
        // Away from the word, the nearest node (line 21) wins over the word.
        assert_eq!(
            reverse_at(&index(), 0, 400.0, 500.0, PAGE, PAGE).map(|h| h.line),
            Some(21)
        );
    }

    #[test]
    fn doubling_the_display_keeps_the_same_relative_click() {
        // The same spot on the page, expressed at two bitmap sizes, must land
        // on the same line: the scale is what changes, not the page.
        let small = reverse_at(&index(), 0, 300.0, 400.0, PAGE, PAGE).map(|h| h.line);
        let large = reverse_at(&index(), 0, 600.0, 800.0, (1200.0, 1600.0), PAGE).map(|h| h.line);
        assert_eq!(small, Some(21));
        assert_eq!(large, small);

        // ...and the same holds for a click inside the word box, off-centre.
        let small = reverse_at(&index(), 0, 120.0, 198.0, PAGE, PAGE).map(|h| h.line);
        let large = reverse_at(&index(), 0, 240.0, 396.0, (1200.0, 1600.0), PAGE).map(|h| h.line);
        assert_eq!(small, Some(12));
        assert_eq!(large, small);
    }

    #[test]
    fn page_index_is_converted_from_zero_based_to_synctex() {
        // Records live on SyncTeX page 1, i.e. rendered index 0. Index 1 is
        // SyncTeX page 2, which this document does not have.
        assert!(reverse_at(&index(), 0, 120.0, 198.0, PAGE, PAGE).is_some());
        assert!(reverse_at(&index(), 1, 120.0, 198.0, PAGE, PAGE).is_none());

        let mut second = index();
        second.boxes.iter_mut().for_each(|b| b.page = 2);
        second.points.iter_mut().for_each(|p| p.page = 2);
        assert_eq!(
            reverse_at(&second, 1, 120.0, 198.0, PAGE, PAGE).map(|h| h.line),
            Some(12)
        );
        assert!(reverse_at(&second, 0, 120.0, 198.0, PAGE, PAGE).is_none());
    }

    #[test]
    fn a_click_outside_the_bitmap_is_rejected() {
        // `SyncTeX::reverse` would answer all of these with the nearest box, at
        // whatever distance: a click in the margin or on the window frame must
        // not jump the editor somewhere.
        assert!(reverse_at(&index(), 0, -1.0, 198.0, PAGE, PAGE).is_none());
        assert!(reverse_at(&index(), 0, 120.0, -0.5, PAGE, PAGE).is_none());
        assert!(reverse_at(&index(), 0, 601.0, 198.0, PAGE, PAGE).is_none());
        assert!(reverse_at(&index(), 0, 120.0, 800.5, PAGE, PAGE).is_none());
        // NaN and a zero-sized bitmap are rejected too, not scaled into 0,0.
        assert!(reverse_at(&index(), 0, f32::NAN, 198.0, PAGE, PAGE).is_none());
        assert!(reverse_at(&index(), 0, 120.0, 198.0, (0.0, 0.0), PAGE).is_none());
        // The edge itself is still a valid click.
        assert!(reverse_at(&index(), 0, 600.0, 799.0, PAGE, PAGE).is_some());
    }

    #[test]
    fn forward_box_passes_the_line_through() {
        let hit = forward_box(&index(), std::path::Path::new("/tmp/a.tex"), 12).expect("line 12");
        assert_eq!(hit.page, 1);
        assert_eq!((hit.x, hit.y), (100.0, 200.0));
        assert_eq!((hit.width, hit.height), (80.0, 10.0));
        // No box on line 21, only a point record: forward search has nothing.
        assert!(forward_box(&index(), std::path::Path::new("/tmp/a.tex"), 21).is_none());
    }

    #[test]
    fn forward_box_rejects_page_zero() {
        let mut index = index();
        // A box that never saw a `{page` marker — corrupt or hand-edited file.
        index
            .boxes
            .push(box_at(0, 30, 10.0, 100.0, 50.0, 10.0, 0.0));
        // It is a real forward hit...
        assert_eq!(
            index
                .forward(std::path::Path::new("/tmp/a.tex"), 30)
                .map(|h| h.page),
            Some(0)
        );
        // ...but names no page on screen, so the pane gets nothing to paint.
        assert!(forward_box(&index, std::path::Path::new("/tmp/a.tex"), 30).is_none());
    }
}
