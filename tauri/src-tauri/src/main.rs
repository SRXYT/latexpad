// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // WebKitGTK renders through a DMA-BUF surface whose size lags the window's
    // during a live resize: drag a corner quickly and the chrome is painted at
    // the old size, so the window buttons trail behind the edge (and the app's
    // rounded, transparent surface shows the stale frame). The renderer has a
    // fallback path that keeps up; it is a documented workaround for exactly
    // this, and it costs nothing visible on this hardware. A user who wants the
    // DMA-BUF path can set the variable themselves.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: set before any thread is spawned, at the top of `main`.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    latexpad_lib::run()
}
