// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Whether this WebKitGTK should have its DMA-BUF renderer disabled.
///
/// WebKitGTK renders through a DMA-BUF surface whose size lags the window's
/// during a live resize: drag a corner quickly and the chrome is painted at the
/// old size, so the window buttons trail behind the edge (and the app's
/// rounded, transparent surface shows the stale frame). The renderer has a
/// fallback path that keeps up, and disabling it used to be the fix.
///
/// From WebKitGTK 2.54 the same setting breaks the opposite way: WebKit then
/// repaints only the *damaged* region of a transparent window, so a window that
/// has just been shown is see-through — the desktop is visible through it and
/// only elements that happen to repaint (a hovered button, an animated icon)
/// ever appear. That is worse than a lagging title bar, so the workaround is
/// kept only where it still helps.
///
/// A value the user set themselves always wins, in either direction.
#[cfg(target_os = "linux")]
fn dma_buf_workaround_wanted() -> bool {
    // SAFETY: both are plain getters that return the constants WebKitGTK was
    // built with; the library is linked at startup and needs no initialisation.
    let (major, minor) = unsafe {
        (
            webkit2gtk_sys::webkit_get_major_version(),
            webkit2gtk_sys::webkit_get_minor_version(),
        )
    };
    (major, minor) < (2, 54)
}

fn main() {
    #[cfg(target_os = "linux")]
    if dma_buf_workaround_wanted() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: set before any thread is spawned, at the top of `main`.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    latexpad_lib::run()
}
