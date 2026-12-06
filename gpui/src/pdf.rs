//! Turning the compiled PDF into pixels.
//!
//! The webview build rendered pages with pdf.js in a canvas. Here the same job
//! is done by `hayro`, a pure-Rust rasteriser — no C library to vendor, no
//! JavaScript bridge, and the page becomes a `RenderImage` that GPUI uploads as
//! a texture once, then draws as a quad.
//!
//! Rendering is CPU work (~10-40 ms for a page at 2x), so callers run it on the
//! background executor and hand the result back to the view.

use std::path::Path;
use std::sync::Arc;

use gpui::RenderImage;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

/// One rendered page, ready to paint.
pub struct RenderedPage {
    /// Zero-based index of the page that was rendered.
    pub index: usize,
    /// How many pages the document has.
    pub count: usize,
    /// Page size in PDF points, so the pane can keep the aspect ratio.
    pub size: (f32, f32),
    /// Wrapped in `Arc` because `RenderImage` owns its pixels and is not
    /// cloneable; the view holds one and hands the same upload to the painter
    /// on every frame.
    pub image: Arc<RenderImage>,
}

/// Render one page of `path` at `scale` device pixels per point.
///
/// `scale` is the zoom factor times the display scale factor: rendering at the
/// size it will be shown avoids blurring the text, which is the whole point of
/// a PDF preview.
pub fn render_page(path: &Path, page_index: usize, scale: f32) -> Result<RenderedPage, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let pdf = Pdf::new(bytes).map_err(|error| format!("parse {}: {error:?}", path.display()))?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return Err("the PDF has no pages".to_string());
    }
    let index = page_index.min(count - 1);
    let page = &pages[index];
    let (width_pt, height_pt) = page.render_dimensions();

    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            // An opaque background: a page is paper, and a transparent one would
            // let the pane's colour show through the glyph edges.
            bg_color: WHITE,
        },
    );

    let width = pixmap.width() as u32;
    let height = pixmap.height() as u32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for pixel in pixmap.data() {
        // Premultiplied, and the background is opaque, so the bytes are already
        // the straight RGBA a texture wants.
        rgba.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
    }
    let buffer =
        image::ImageBuffer::from_raw(width, height, rgba).ok_or("pixmap size does not match")?;

    Ok(RenderedPage {
        index,
        count,
        size: (width_pt, height_pt),
        image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
    })
}
