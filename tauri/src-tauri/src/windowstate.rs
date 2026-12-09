//! Persist the main window's geometry across restarts.
//!
//! The window is created hidden so the webview can paint before it appears;
//! that means its first visible frame must already be the size and place the
//! user left it. Geometry is a few bytes of JSON in the app config directory,
//! written by hand instead of with a plugin so the app needs no extra
//! permission and no store to migrate.
//!
//! Both directions are defensive: a missing, truncated or nonsensical file
//! must never block startup, and saved coordinates must never put the window
//! where the user cannot reach it (a monitor that has since been unplugged).

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{LogicalPosition, LogicalSize, Manager};

/// Saved next to `dictionary.txt`, under the platform's config directory.
const FILE_NAME: &str = "window.json";
/// Label of the window declared in `tauri.conf.json`.
pub const WINDOW_LABEL: &str = "main";

// A 400x300 floor keeps a restored window usable (larger than a title bar and
// a line of text) while staying below the 720x480 minimum in tauri.conf.json so
// a state saved by an older build is still accepted. The 20000 ceiling is far
// beyond any real display but rejects corrupt or hostile values before they
// reach the window manager.
const MIN_WIDTH: u32 = 400;
const MIN_HEIGHT: u32 = 300;
const MAX_DIMENSION: u32 = 20_000;
// Virtual desktop coordinates stay well inside this on every platform we
// support, including multi-monitor layouts with negative origins.
const POSITION_LIMIT: i32 = 32_768;

/// Geometry of the main window, as saved to `window.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl WindowState {
    /// Whether this geometry could correspond to a window the user can see and
    /// operate. The integer fields cannot hold NaN or infinity — serde rejects a
    /// fractional or out-of-range number before this runs — so the range check
    /// is what keeps a bad file from moving the window outside every monitor.
    fn is_plausible(&self) -> bool {
        (MIN_WIDTH..=MAX_DIMENSION).contains(&self.width)
            && (MIN_HEIGHT..=MAX_DIMENSION).contains(&self.height)
            && (-POSITION_LIMIT..=POSITION_LIMIT).contains(&self.x)
            && (-POSITION_LIMIT..=POSITION_LIMIT).contains(&self.y)
    }
}

/// Read the saved geometry.
///
/// Any problem — absent file, bad JSON, values that fail `is_plausible` —
/// yields `None` rather than an error, because the caller's fallback (let the
/// window manager place the default-size window) is always safe.
pub fn load(path: &Path) -> Option<WindowState> {
    let text = std::fs::read_to_string(path).ok()?;
    let state: WindowState = serde_json::from_str(&text).ok()?;
    state.is_plausible().then_some(state)
}

/// Save geometry, creating the config directory when this is the first run.
///
/// The bytes go to a temporary file in the same directory and are only then
/// renamed over `window.json`: a crash or a full disk mid-write leaves the
/// previous geometry intact instead of a truncated file that would be discarded
/// on the next start.
pub fn save(path: &Path, state: &WindowState) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| format!("no parent directory for {}", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    let text =
        serde_json::to_string_pretty(state).map_err(|e| format!("encode window state: {e}"))?;

    // Unique per call so two overlapping saves in one process cannot write the
    // same temporary file. The name stays in `dir` because rename is only
    // atomic within a filesystem.
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".{FILE_NAME}.{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));

    if let Err(error) = write_temp(&tmp, &text) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write {}: {error}", tmp.display()));
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("replace {}: {error}", path.display()));
    }
    Ok(())
}

/// Write and flush the temporary file. `sync_all` matters: rename only swaps
/// the directory entry, so without the flush a power loss can leave the new
/// name pointing at an empty file.
fn write_temp(tmp: &Path, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// `<config dir>/window.json`, the only place the path API is consulted so the
/// rest of the module stays platform-neutral.
fn state_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join(FILE_NAME))
        .map_err(|error| format!("config directory: {error}"))
}

/// Saved geometry for the webview, or `None` when there is nothing usable.
#[tauri::command]
pub fn window_state_load(app: tauri::AppHandle) -> Option<WindowState> {
    let path = state_path(&app).ok()?;
    load(&path)
}

/// Resize and move the main window to its saved geometry, then reveal it.
///
/// `show()` happens even without saved geometry: the window starts hidden, so
/// a restore that skipped it would leave the app running invisibly. Sizing and
/// positioning happen while hidden to avoid a visible jump on first paint.
///
/// `Manager::get_window` would hand back a plain [`tauri::Window`] but is behind
/// Tauri's `unstable` feature; the webview window exposes the same geometry
/// methods, so it is used instead of enabling a feature just for a downcast.
#[tauri::command]
pub fn window_state_restore(app: tauri::AppHandle) -> Result<Option<WindowState>, String> {
    let window = app
        .get_webview_window(WINDOW_LABEL)
        .ok_or_else(|| format!("no window labelled {WINDOW_LABEL}"))?;
    let state = window_state_load(app.clone()).map(|state| clamp_to_monitors(&window, state));

    if let Some(state) = state.as_ref() {
        window
            .set_size(LogicalSize::new(state.width as f64, state.height as f64))
            .map_err(|error| format!("resize window: {error}"))?;
        window
            .set_position(LogicalPosition::new(state.x as f64, state.y as f64))
            .map_err(|error| format!("move window: {error}"))?;
        if state.maximized {
            window
                .maximize()
                .map_err(|error| format!("maximize window: {error}"))?;
        } else {
            // The window manager may restart the session with the window
            // maximised; clear that so the saved size is the one on screen.
            let _ = window.unmaximize();
        }
    }

    window
        .show()
        .map_err(|error| format!("show window: {error}"))?;
    Ok(state)
}

/// Keep a restored window on a monitor that exists now.
///
/// `is_plausible` only bounds the numbers; geometry saved on a second monitor
/// that has since been unplugged passes that check. With no decorations and a
/// hidden-until-painted window, restoring it there means an app that is running
/// with no visible window. Any part of the title strip landing on a monitor is
/// enough; otherwise the saved size is centred on the primary one.
fn clamp_to_monitors(window: &tauri::WebviewWindow, state: WindowState) -> WindowState {
    let Ok(monitors) = window.available_monitors() else {
        return state;
    };
    let Some(first) = monitors.first() else {
        return state;
    };
    let scale = window.scale_factor().unwrap_or(1.0).max(0.1);
    let rect = |monitor: &tauri::Monitor| {
        let position = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        (position.x, position.y, size.width, size.height)
    };

    const VISIBLE: f64 = 64.0;
    let on_screen = monitors.iter().any(|monitor| {
        let (mx, my, mw, mh) = rect(monitor);
        let left = state.x as f64;
        let top = state.y as f64;
        let right = left + state.width as f64;
        let bottom = top + state.height as f64;
        right > mx + VISIBLE
            && left < mx + mw - VISIBLE
            && bottom > my + VISIBLE
            && top < my + mh - VISIBLE
    });
    if on_screen {
        return state;
    }

    let primary = window.primary_monitor().ok().flatten();
    let target = primary.as_ref().unwrap_or(first);
    let (mx, my, mw, mh) = rect(target);
    let width = state.width.min((mw as u32).max(MIN_WIDTH));
    let height = state.height.min((mh as u32).max(MIN_HEIGHT));
    WindowState {
        x: (mx + (mw - width as f64) / 2.0).round() as i32,
        y: (my + (mh - height as f64) / 2.0).round() as i32,
        width,
        height,
        maximized: state.maximized,
    }
}

/// Persist the geometry the webview reports when the window settles.
#[tauri::command]
pub fn window_state_save(app: tauri::AppHandle, state: WindowState) -> Result<(), String> {
    let path = state_path(&app)?;
    save(&path, &state)
}

/// Capture the live window geometry and save it.
///
/// A maximised window reports the screen's size, which is not the geometry the
/// user chose; those numbers are kept from the previous save and only the flag
/// changes, or un-maximising later would open a screen-sized window.
///
/// Physical pixels are divided by the scale factor so the file stays in logical
/// units, matching the `LogicalSize`/`LogicalPosition` used on restore — that
/// survives a move between a HiDPI and a standard monitor.
#[tauri::command]
pub fn window_state_persist(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window(WINDOW_LABEL)
        .ok_or_else(|| format!("no window labelled {WINDOW_LABEL}"))?;
    let path = state_path(&app)?;
    let previous = load(&path);
    let maximized = window.is_maximized().unwrap_or(false);

    if maximized {
        if let Some(mut state) = previous {
            state.maximized = true;
            return save(&path, &state);
        }
        // No previous geometry: the size a maximised window reports is the
        // screen, not a size the user chose. Saving it would make the next
        // un-maximise open a screen-sized window, so save nothing this time.
        return Ok(());
    }

    let scale = window.scale_factor().unwrap_or(1.0).max(0.1);
    let size = window
        .inner_size()
        .map_err(|error| format!("read window size: {error}"))?;
    let position = window
        .outer_position()
        .map_err(|error| format!("read window position: {error}"))?;

    let state = WindowState {
        x: (position.x as f64 / scale).round() as i32,
        y: (position.y as f64 / scale).round() as i32,
        width: (size.width as f64 / scale).round() as u32,
        height: (size.height as f64 / scale).round() as u32,
        maximized,
    };
    save(&path, &state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "latexpad-windowstate-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample() -> WindowState {
        WindowState {
            x: -1200,
            y: 64,
            width: 1200,
            height: 800,
            maximized: true,
        }
    }

    #[test]
    fn save_then_load_round_trips_every_field() {
        let dir = scratch("roundtrip");
        let path = dir.join(FILE_NAME);

        save(&path, &sample()).unwrap();

        assert_eq!(load(&path), Some(sample()));
    }

    #[test]
    fn load_returns_none_when_the_file_is_missing() {
        let dir = scratch("missing");

        assert_eq!(load(&dir.join(FILE_NAME)), None);
    }

    #[test]
    fn load_returns_none_for_corrupt_json() {
        let dir = scratch("corrupt");
        let path = dir.join(FILE_NAME);

        std::fs::write(&path, "{\"x\": 1, \"y\": 2,").unwrap();
        assert_eq!(load(&path), None);

        // Valid JSON, but not the shape of a WindowState.
        std::fs::write(&path, "{\"x\": 1}").unwrap();
        assert_eq!(load(&path), None);
    }

    #[test]
    fn load_rejects_sizes_outside_the_supported_range() {
        let dir = scratch("sizes");
        let path = dir.join(FILE_NAME);
        let base = sample();

        for width in [MIN_WIDTH - 1, MAX_DIMENSION + 1] {
            let state = WindowState {
                width,
                ..base.clone()
            };
            std::fs::write(&path, serde_json::to_string(&state).unwrap()).unwrap();
            assert_eq!(load(&path), None, "width {width} should be rejected");
        }
        for height in [MIN_HEIGHT - 1, MAX_DIMENSION + 1] {
            let state = WindowState {
                height,
                ..base.clone()
            };
            std::fs::write(&path, serde_json::to_string(&state).unwrap()).unwrap();
            assert_eq!(load(&path), None, "height {height} should be rejected");
        }
    }

    #[test]
    fn load_rejects_positions_that_could_be_off_screen() {
        let dir = scratch("positions");
        let path = dir.join(FILE_NAME);
        let base = sample();

        for (x, y) in [
            (-POSITION_LIMIT - 1, 0),
            (POSITION_LIMIT + 1, 0),
            (0, -POSITION_LIMIT - 1),
            (0, POSITION_LIMIT + 1),
        ] {
            let state = WindowState {
                x,
                y,
                ..base.clone()
            };
            std::fs::write(&path, serde_json::to_string(&state).unwrap()).unwrap();
            assert_eq!(load(&path), None, "({x}, {y}) should be rejected");
        }
    }

    #[test]
    fn load_rejects_non_integer_coordinates() {
        let dir = scratch("fractional");
        let path = dir.join(FILE_NAME);

        // A fractional or infinite coordinate is not a pixel position; serde
        // refuses it before any geometry reaches the window manager.
        for x in ["1.5", "1e400"] {
            std::fs::write(
                &path,
                format!("{{\"x\": {x}, \"y\": 0, \"width\": 800, \"height\": 600, \"maximized\": false}}"),
            )
            .unwrap();
            assert_eq!(load(&path), None, "x {x} should be rejected");
        }
    }

    #[test]
    fn save_over_an_existing_file_leaves_one_readable_file() {
        let dir = scratch("overwrite");
        let path = dir.join(FILE_NAME);
        let second = WindowState {
            width: 900,
            height: 700,
            maximized: false,
            ..sample()
        };

        save(&path, &sample()).unwrap();
        save(&path, &second).unwrap();

        assert_eq!(load(&path), Some(second));
        // The atomic write must not leave its temporary behind.
        let files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, vec![FILE_NAME.to_string()]);
    }

    #[test]
    fn save_creates_a_missing_parent_directory() {
        let dir = scratch("nested");
        let path = dir.join("config").join(FILE_NAME);

        save(&path, &sample()).unwrap();

        assert_eq!(load(&path), Some(sample()));
    }
}
