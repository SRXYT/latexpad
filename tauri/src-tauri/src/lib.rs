//! Tauri command surface for latexpad.
//!
//! This file is deliberately thin: every piece of behaviour lives in
//! `latexpad-core`, which has no GUI dependency, so the webview never owns
//! logic. Commands here only marshal values across the IPC boundary.
//!
//! Paths are always produced by Rust (absolute, correct separators), so the
//! webview never does path joining and behaves identically on Linux, macOS and
//! Windows.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
pub mod windowstate;

use latexpad_core::compiler;
use latexpad_core::latex_lint::{self, Diagnostic};
use latexpad_core::assets::{self, ImportedAsset};
use latexpad_core::bib::{self, BibEntry};
use latexpad_core::outline::{self, OutlineEntry};
use latexpad_core::export;
use latexpad_core::project::{self, DocEntry};
use latexpad_core::project_settings::{self, ProjectSettings};
use latexpad_core::replace::{self, ReplaceOutcome};
use latexpad_core::search::{self, SearchHit};
use latexpad_core::synctex::{ForwardHit, ReverseHit, SyncTeX};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use tauri::Manager;

/// An archive larger than this is refused before it is read into memory. The
/// extractor's own cap is on expanded bytes, which is checked only after the
/// whole compressed file already sits in RAM.
const MAX_ARCHIVE_BYTES: u64 = 200 * 1024 * 1024;

/// Result of a compile, serialised to the webview.
#[derive(Serialize)]
pub struct CompileResponse {
    pub ok: bool,
    pub log: String,
    pub engine: String,
    pub duration_ms: u64,
    /// Base64-encoded PDF. Small documents only (a few MB), which avoids
    /// registering a custom protocol just to hand the webview a byte array.
    pub pdf: Option<String>,
    /// Where the engine wrote the PDF inside the project, for "Save PDF as…"
    /// and printing — copying the file avoids a second base64 round-trip.
    pub pdf_path: Option<String>,
    pub has_synctex: bool,
}

/// State shared across commands: the SyncTeX index of the last compile and the
/// user's personal dictionary.
#[derive(Default)]
pub struct AppState {
    synctex: Mutex<Option<SyncTeX>>,
    /// Lower-cased words the user marked as correct.
    words: Mutex<Vec<String>>,
    /// Where `words` is persisted (`dictionary.txt` in the app config dir).
    words_path: Mutex<Option<PathBuf>>,
}

/// Read the personal dictionary: one word per line, lower-cased, de-duplicated.
fn load_words(path: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut words: Vec<String> = Vec::new();
    for line in text.lines() {
        let word = line.trim().to_lowercase();
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// Persist the dictionary. Failure is not fatal: the session keeps working, the
/// words just will not survive a restart.
fn save_words(path: &Path, words: &[String]) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut text = String::new();
    for word in words {
        text.push_str(word);
        text.push('\n');
    }
    let _ = std::fs::write(path, text);
}

/// Copy of the dictionary, so callers never hold the lock while doing work.
fn words_snapshot(state: &tauri::State<'_, AppState>) -> Vec<String> {
    state.words.lock().map(|w| w.clone()).unwrap_or_default()
}

/// Write the in-memory dictionary back to `dictionary.txt`.
fn persist(state: &tauri::State<'_, AppState>) {
    let words = words_snapshot(state);
    if let Ok(path) = state.words_path.lock() {
        if let Some(path) = path.as_ref() {
            save_words(path, &words);
        }
    }
}

/// Load the on-disk dictionary into shared state and remember where it lives.
fn init_dictionary(state: &AppState, path: PathBuf) {
    if let Ok(mut guard) = state.words.lock() {
        *guard = load_words(&path);
    }
    if let Ok(mut guard) = state.words_path.lock() {
        *guard = Some(path);
    }
}

/// The documents the project knows about (`.tex` files, in load order).
#[tauri::command]
async fn list_documents(dir: String) -> Result<Vec<DocEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || project::list_documents(&PathBuf::from(dir)))
        .await
        .map_err(|e| e.to_string())?
}

/// Largest file the preview pane will accept. Base64 travels over IPC, so this
/// is a memory bound, not a statement about what TeX can include.
const MAX_PREVIEW_BYTES: u64 = 64 * 1024 * 1024;

/// Read any file as base64 for the editor's image/PDF preview.
///
/// `read_document` is UTF-8 text and refuses binary input; this is the other
/// half of "open the file you clicked", with a size cap so a stray disk image
/// cannot be marshalled through the webview.
#[tauri::command(async)]
fn read_binary(path: String) -> Result<String, String> {
    let meta = std::fs::metadata(&path).map_err(|e| format!("{path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("Not a file: {path}"));
    }
    if meta.len() > MAX_PREVIEW_BYTES {
        return Err(format!(
            "File is too large to preview ({} MiB, limit {} MiB)",
            meta.len() / (1024 * 1024),
            MAX_PREVIEW_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    Ok(B64.encode(bytes))
}

/// Read one document as UTF-8 text.
#[tauri::command]
fn read_document(path: String) -> Result<String, String> {
    project::read_document(Path::new(&path))
}

/// Write one document, creating parent folders if they are missing.
#[tauri::command]
fn save_document(path: String, contents: String) -> Result<(), String> {
    project::save_document(Path::new(&path), &contents)
}

/// Grammar and spelling check. CPU-bound (Harper), so it runs on the blocking
/// pool instead of the async runtime.
#[tauri::command]
async fn lint_document(
    text: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<Diagnostic>, String> {
    let words = words_snapshot(&state);
    tauri::async_runtime::spawn_blocking(move || {
        latex_lint::lint_latex_with_words(&text, &words)
    })
    .await
    .map_err(|e| e.to_string())
}

/// The current personal dictionary (lower-case, sorted).
#[tauri::command]
fn personal_words(state: tauri::State<'_, AppState>) -> Vec<String> {
    let mut words = words_snapshot(&state);
    words.sort();
    words
}

/// Mark a word as correctly spelled. Returns the updated dictionary.
#[tauri::command]
fn add_personal_word(word: String, state: tauri::State<'_, AppState>) -> Vec<String> {
    let cleaned: String = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .to_lowercase();

    if !cleaned.is_empty() {
        if let Ok(mut words) = state.words.lock() {
            if !words.contains(&cleaned) {
                words.push(cleaned);
            }
        }
        persist(&state);
    }
    personal_words(state)
}

/// Forget a word, so it is reported as a typo again.
#[tauri::command]
fn remove_personal_word(word: String, state: tauri::State<'_, AppState>) -> Vec<String> {
    let cleaned = word.trim().to_lowercase();
    if let Ok(mut words) = state.words.lock() {
        words.retain(|w| w != &cleaned);
    }
    persist(&state);
    personal_words(state)
}

/// Compile the document, cache its SyncTeX index, and return the PDF as base64.
/// Engine options as the frontend sends them (`extraArgs` in JSON).
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompileRequest {
    engine: Option<String>,
    extra_args: Option<Vec<String>>,
}

#[tauri::command]
async fn compile_document(
    path: String,
    options: Option<CompileRequest>,
    state: tauri::State<'_, AppState>,
) -> Result<CompileResponse, String> {
    let root = PathBuf::from(path);
    let request = options.unwrap_or_default();
    let compile_options = compiler::CompileOptions {
        engine: compiler::EngineChoice::parse(request.engine.as_deref().unwrap_or("auto")),
        extra_args: request.extra_args.unwrap_or_default(),
    };
    let output = tauri::async_runtime::spawn_blocking(move || {
        compiler::compile_with(&root, &compile_options)
    })
    .await
    .map_err(|e| e.to_string())??;

    let has_synctex = output.synctex.is_some();
    if let Ok(mut guard) = state.synctex.lock() {
        *guard = output.synctex;
    }

    let pdf_path = output
        .pdf_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    Ok(CompileResponse {
        ok: output.ok,
        log: output.log,
        engine: output.engine,
        duration_ms: output.duration_ms as u64,
        pdf: output.pdf.map(|bytes| B64.encode(bytes)),
        pdf_path,
        has_synctex,
    })
}

/// Per-project settings: which document is the main one, which engine, what else
/// to pass. Stored in the project so it travels with the folder.
#[tauri::command]
fn project_settings_load(root: String) -> ProjectSettings {
    project_settings::load(Path::new(&root))
}

#[tauri::command]
fn project_settings_save(root: String, settings: ProjectSettings) -> Result<(), String> {
    project_settings::save(Path::new(&root), &settings)
}

/// The document Ctrl+Enter compiles: the saved main file if it still exists,
/// else the one that declares a document class.
#[tauri::command]
fn project_main(root: String) -> Option<String> {
    let root = Path::new(&root);
    project_settings::resolve_main(root, &project_settings::load(root))
        .map(|path| path.to_string_lossy().into_owned())
}

/// Export the project as a zip Overleaf or arXiv will accept.
#[tauri::command(async)]
fn project_export_zip(
    root: String,
    dest: String,
    main_stem: Option<String>,
) -> Result<export::ExportReport, String> {
    export::export_zip(
        Path::new(&root),
        Path::new(&dest),
        &export::ExportOptions { main_stem },
    )
}

/// Which engine *binaries* this machine can run, keyed by binary name.
///
/// Keyed by binary rather than by engine id because the three latexmk flavours
/// are one binary: the settings dialog maps `latexmk-xelatex` to `latexmk` and
/// disables the option when that binary is missing, instead of hiding it.
#[tauri::command]
fn engine_availability() -> std::collections::HashMap<String, bool> {
    use compiler::EngineChoice;
    [
        ("tectonic", EngineChoice::Tectonic),
        ("latexmk", EngineChoice::Latexmk),
    ]
    .into_iter()
    .map(|(name, choice)| {
        (
            name.to_string(),
            compiler::find_engine_for(choice).is_ok(),
        )
    })
    .collect()
}

/// Extract an Overleaf-style archive into the project root.
///
/// The archive is read here rather than in the webview: a 20 MB `.zip` does not
/// belong in a JSON bridge, and the extractor rejects paths that escape the
/// project (see `archive::extract_zip`).
#[tauri::command(async)]
fn import_zip(root: String, archive: String) -> Result<latexpad_core::archive::ZipReport, String> {
    // Read the size before the bytes: a multi-gigabyte file was previously
    // slurped into memory before any cap applied.
    let meta = std::fs::metadata(&archive).map_err(|e| format!("{archive}: {e}"))?;
    if meta.len() > MAX_ARCHIVE_BYTES {
        return Err(format!(
            "archive is {} MiB, limit is {} MiB",
            meta.len() / (1024 * 1024),
            MAX_ARCHIVE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(&archive).map_err(|e| format!("{archive}: {e}"))?;
    latexpad_core::archive::extract_zip(&bytes, Path::new(&root))
}

/// Size of a file on disk, for the headless checks ("did the copy land?").
#[tauri::command(async)]
fn path_size(path: String) -> Result<u64, String> {
    std::fs::metadata(&path)
        .map(|meta| meta.len())
        .map_err(|e| format!("stat {path}: {e}"))
}

/// Copy the compiled PDF to `dest` ("Save PDF as…").
///
/// The webview never needs the bytes: the engine already wrote them next to the
/// project, so this is one copy instead of base64 in and base64 out.
#[tauri::command]
async fn save_pdf_copy(source: String, dest: String) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let from = Path::new(&source);
        if !from.is_file() {
            return Err(format!("No compiled PDF at {source}"));
        }
        let to = Path::new(&dest);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        std::fs::copy(from, to).map_err(|e| format!("copy to {dest}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Source line -> page and rectangle (PDF points, origin top-left).
#[tauri::command]
fn sync_forward(path: String, line: u32, state: tauri::State<'_, AppState>) -> Option<ForwardHit> {
    let guard = state.synctex.lock().ok()?;
    guard.as_ref()?.forward(Path::new(&path), line)
}

/// PDF point (PDF points, origin top-left) -> source line.
#[tauri::command]
fn sync_reverse(page: u32, x: f64, y: f64, state: tauri::State<'_, AppState>) -> Option<ReverseHit> {
    let guard = state.synctex.lock().ok()?;
    guard.as_ref()?.reverse(page, x, y)
}

/// Human-readable engine status for the footer.
#[tauri::command]
fn engine_status() -> String {
    match compiler::find_engine() {
        Ok(engine) => format!(
            "{} — {}",
            match engine.kind {
                compiler::EngineKind::Tectonic => "tectonic",
                compiler::EngineKind::Latexmk => "latexmk",
            },
            engine.path.display()
        ),
        Err(error) => error,
    }
}

/// Folder passed on the command line, if any (`latexpad ~/papers/thesis`).
#[tauri::command]
fn initial_folder() -> Option<String> {
    let arg = std::env::args().skip(1).find(|a| Path::new(a).is_dir())?;
    // `latexpad papers` must behave exactly like `latexpad ~/papers`: the rest
    // of the app stores and compares absolute paths, and the compiler runs with
    // the project directory as its working directory.
    let absolute = std::path::absolute(&arg).unwrap_or_else(|_| PathBuf::from(&arg));
    Some(absolute.to_string_lossy().into_owned())
}

/// Dev aid: `LATEXPAD_DEBUG=compile,jump:28` lets a headless check exercise
/// compile and jump without synthesising clicks. Empty in normal use.
#[tauri::command]
fn debug_flags() -> String {
    // The probes drive the real UI — they open dialogs, replace text on disk and
    // write reports. They are a development tool: a release build ignores the
    // variable, so it cannot be switched on from the environment.
    if !cfg!(debug_assertions) {
        return String::new();
    }
    std::env::var("LATEXPAD_DEBUG").unwrap_or_default()
}

// ------------------------------------------------ project tree & file ops

/// One row in the sidebar: a folder or a file, with its depth for indentation.
#[derive(Serialize)]
pub struct TreeEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
}

/// Full-text search across the project's documents, one row per matching line.
///
/// `limit` caps the rows so a broad query cannot flood the panel while the user
/// is still typing.
#[tauri::command]
async fn search_project(dir: String, query: String, limit: Option<usize>) -> Result<Vec<SearchHit>, String> {
    // Not on the main thread: a broad query on a book took 700 ms, and the IPC
    // handler is where that time used to be spent.
    tauri::async_runtime::spawn_blocking(move || {
        search::search_project(Path::new(&dir), &query, limit.unwrap_or(200))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Citation keys defined by the project's `.bib` files.
#[tauri::command]
async fn project_bib_entries(dir: String) -> Result<Vec<BibEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || bib::project_bib_entries(Path::new(&dir)))
        .await
        .map_err(|e| e.to_string())?
}

/// Sectioning headings of every document in the folder, for the outline panel.
#[tauri::command]
async fn project_outline(dir: String) -> Result<Vec<OutlineEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || outline::outline_of_project(Path::new(&dir)))
        .await
        .map_err(|e| e.to_string())?
}

/// Copy an image into `<root>/figures` and return the path TeX should use.
#[tauri::command(async)]
fn import_figure(root: String, source: String) -> Result<ImportedAsset, String> {
    assets::import_file(Path::new(&root), Path::new(&source))
}

/// Write clipboard image bytes into `<root>/figures` (base64 from the webview).
#[tauri::command(async)]
fn import_image_bytes(root: String, name: String, base64: String) -> Result<ImportedAsset, String> {
    let bytes = B64
        .decode(base64.as_bytes())
        .map_err(|e| format!("bad image data: {e}"))?;
    assets::import_bytes(Path::new(&root), &name, &bytes)
}

/// Replace every match across the project's documents, literally.
#[tauri::command]
async fn replace_all(
    dir: String,
    query: String,
    replacement: String,
    match_case: bool,
) -> Result<ReplaceOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || {
        replace::replace_in_project(Path::new(&dir), &query, &replacement, match_case)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Flattened sidebar tree for a folder (folders first, hidden entries skipped).
#[tauri::command]
async fn project_tree(dir: String) -> Result<Vec<TreeEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(&dir);
        if !root.is_dir() {
            return Err(format!("Not a folder: {dir}"));
        }
        let mut out = Vec::new();
        walk_tree(&root, 0, &mut out)?;
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Depth-first walk behind `project_tree`; depth is capped so a deep tree cannot
/// stall the IPC call.
fn walk_tree(dir: &Path, depth: usize, out: &mut Vec<TreeEntry>) -> Result<(), String> {
    if depth > 6 {
        return Ok(());
    }
    // A stale mount or a folder this user cannot read must not blank the whole
    // tree; the readable part is still worth showing.
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    // Folders first, then files, each alphabetical — like a file manager.
    entries.sort_by_key(|e| {
        let p = e.path();
        (!p.is_dir(), e.file_name().to_string_lossy().to_lowercase())
    });

    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Hidden folders hold build output and VCS data; node_modules is huge.
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        // A symlink can point anywhere; listing it would put paths outside the
        // project in the sidebar, and creating a file through it writes there.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let is_dir = file_type.is_dir();
        out.push(TreeEntry {
            path: path.to_string_lossy().into_owned(),
            name,
            is_dir,
            depth,
        });
        if is_dir {
            walk_tree(&path, depth + 1, out)?;
        }
    }
    Ok(())
}

/// Reject a path that is not absolute or that walks out of its own folder.
///
/// The names behind these paths are typed by the user, and the webview builds
/// the path by appending them to the project root — so `..` has to be refused
/// here, where the filesystem is actually touched.
fn checked_target(path: &str) -> Result<PathBuf, String> {
    let target = PathBuf::from(path);
    if !target.is_absolute() {
        return Err(format!("Not an absolute path: {path}"));
    }
    if target
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(format!("Path escapes the project: {path}"));
    }
    Ok(target)
}

/// Create an empty `.tex` file, refusing to overwrite anything.
#[tauri::command]
fn create_document(path: String) -> Result<(), String> {
    let target = checked_target(&path)?;
    if target.extension().and_then(|e| e.to_str()) != Some("tex") {
        return Err(format!("Not a .tex file: {path}"));
    }
    if target.exists() {
        return Err(format!("Already exists: {path}"));
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    std::fs::write(&target, "").map_err(|e| format!("write {path}: {e}"))
}

/// Create an empty folder, refusing to overwrite anything.
#[tauri::command]
fn create_folder(path: String) -> Result<(), String> {
    let target = checked_target(&path)?;
    if target.exists() {
        return Err(format!("Already exists: {path}"));
    }
    std::fs::create_dir_all(&target).map_err(|e| format!("create {path}: {e}"))
}

/// Copy a document next to itself as `name-copy.tex` (never clobbering).
#[tauri::command(async)]
fn duplicate_document(path: String) -> Result<String, String> {
    let source = PathBuf::from(&path);
    let text = std::fs::read_to_string(&source).map_err(|e| format!("read {path}: {e}"))?;

    let dir = source.parent().ok_or("invalid path")?.to_path_buf();
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "copy".to_string());

    for n in 1..1000 {
        let suffix = if n == 1 { "-copy".to_string() } else { format!("-copy{n}") };
        let candidate = dir.join(format!("{stem}{suffix}.tex"));
        if !candidate.exists() {
            std::fs::write(&candidate, text).map_err(|e| format!("write: {e}"))?;
            return Ok(candidate.to_string_lossy().into_owned());
        }
    }
    Err("too many copies".into())
}

/// Copy an external file into the project, keeping its name (or adding a suffix).
#[tauri::command(async)]
fn import_file(target_dir: String, source: String) -> Result<String, String> {
    let dir = PathBuf::from(&target_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    let source_path = PathBuf::from(&source);
    let file_name = source_path
        .file_name()
        .ok_or("source has no file name")?
        .to_string_lossy()
        .into_owned();

    let stem = Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = Path::new(&file_name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    for n in 1..1000 {
        let candidate = dir.join(if n == 1 {
            file_name.clone()
        } else {
            format!("{stem}-{n}{ext}")
        });
        if !candidate.exists() {
            std::fs::copy(&source_path, &candidate).map_err(|e| format!("copy: {e}"))?;
            return Ok(candidate.to_string_lossy().into_owned());
        }
    }
    Err("too many files with that name".into())
}

// ------------------------------------------------------------ version history

/// One snapshot of a document, kept in `.latexpad/history/<file>/`.
#[derive(Serialize)]
pub struct HistoryEntry {
    pub id: String,
    pub stamp_ms: u64,
    pub bytes: u64,
}

/// Where snapshots for one document live: `<dir>/.latexpad/history/<name>/`.
fn history_dir(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(dir.join(".latexpad").join("history").join(name))
}

/// Save and keep a timestamped snapshot (bounded to `keep` newest).
#[tauri::command(async)]
fn save_document_versioned(path: String, contents: String, keep: usize) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let history = history_dir(&target).ok_or("invalid path")?;
    std::fs::create_dir_all(&history).map_err(|e| format!("create history: {e}"))?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    std::fs::write(history.join(format!("{stamp}.tex")), &contents)
        .map_err(|e| format!("snapshot: {e}"))?;

    // Prune old snapshots so the history folder cannot grow forever.
    let mut snaps: Vec<u64> = std::fs::read_dir(&history)
        .map_err(|e| format!("read history: {e}"))?
        .flatten()
        .filter_map(|e| {
            e.path()
                .file_stem()
                .and_then(|s| s.to_string_lossy().parse::<u64>().ok())
        })
        .collect();
    snaps.sort_unstable();
    while snaps.len() > keep.max(1) {
        let oldest = snaps.remove(0);
        let _ = std::fs::remove_file(history.join(format!("{oldest}.tex")));
    }

    project::save_document(&target, &contents)
}

/// Snapshots for a document, newest first.
#[tauri::command]
fn list_history(path: String) -> Result<Vec<HistoryEntry>, String> {
    let target = PathBuf::from(&path);
    let Some(history) = history_dir(&target) else {
        return Ok(Vec::new());
    };
    if !history.is_dir() {
        return Ok(Vec::new());
    }

    let mut out: Vec<HistoryEntry> = std::fs::read_dir(&history)
        .map_err(|e| format!("read history: {e}"))?
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            let id = p.file_stem()?.to_string_lossy().into_owned();
            let stamp_ms = id.parse::<u64>().ok()?;
            let bytes = entry.metadata().ok()?.len();
            Some(HistoryEntry { id, stamp_ms, bytes })
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.stamp_ms));
    Ok(out)
}

/// Text of one snapshot, without touching the document on disk.
#[tauri::command]
fn read_history(path: String, id: String) -> Result<String, String> {
    // Ids come from `list_history`, but they arrive as strings from the
    // webview: an id containing `../` would read any file on disk.
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("Not a snapshot id: {id}"));
    }
    let target = PathBuf::from(&path);
    let snapshot = history_dir(&target)
        .ok_or("invalid path")?
        .join(format!("{id}.tex"));
    std::fs::read_to_string(&snapshot).map_err(|e| format!("read snapshot: {e}"))
}

/// Put a snapshot back on disk (and hand the text to the editor).
#[tauri::command]
fn restore_history(path: String, id: String) -> Result<String, String> {
    let text = read_history(path.clone(), id)?;
    project::save_document(Path::new(&path), &text)?;
    Ok(text)
}

/// Palette/fonts reported by the desktop, so the app can match the system
/// instead of imposing its own look.
#[derive(Serialize)]
pub struct DesktopTheme {
    pub dark: bool,
    pub accent: String,
    /// UI font family (size stripped by the frontend).
    pub font: String,
    pub mono: String,
}

/// Read one gsettings key, with quotes stripped; `None` on any failure so
/// callers can fall back to the built-in defaults.
#[cfg(target_os = "linux")]
fn gsettings(schema: &str, key: &str) -> Option<String> {
    let output = std::process::Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Some(raw.trim_matches('\'').to_string())
}

/// Desktop fonts, accent colour and light/dark preference, with sensible
/// cross-platform defaults when the session cannot be queried (macOS, Windows).
#[tauri::command(async)]
fn desktop_theme() -> DesktopTheme {
    #[cfg(target_os = "linux")]
    {
        let scheme = gsettings("org.gnome.desktop.interface", "color-scheme").unwrap_or_default();
        let gtk_theme = gsettings("org.gnome.desktop.interface", "gtk-theme").unwrap_or_default();
        let accent_name =
            gsettings("org.gnome.desktop.interface", "accent-color").unwrap_or_else(|| "blue".into());
        let font = gsettings("org.gnome.desktop.interface", "font-name")
            .unwrap_or_else(|| "Adwaita Sans 11".into());
        let mono = gsettings("org.gnome.desktop.interface", "monospace-font-name")
            .unwrap_or_else(|| "Ubuntu Sans Mono 11".into());

        let dark = scheme.contains("dark") || gtk_theme.to_lowercase().contains("dark");
        // GNOME's accent names -> their standard colours.
        let accent = match accent_name.as_str() {
            "teal" => "#2190a4",
            "green" => "#3a944a",
            "yellow" => "#e5a50a",
            "orange" => "#ed5b00",
            "red" => "#e01b24",
            "pink" => "#ed4d9f",
            "purple" => "#9141ac",
            "slate" => "#6f8396",
            _ => "#3584e4",
        };

        DesktopTheme {
            dark,
            accent: accent.to_string(),
            font,
            mono,
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        DesktopTheme {
            dark: false,
            accent: "#3584e4".into(),
            font: "system-ui".into(),
            mono: "ui-monospace".into(),
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Entry point used by `main.rs`: build the window, register the command
/// surface, and start the event loop.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        // The window is created hidden so nothing is painted until the theme and
        // layout are in place. It is revealed from here, on page load, not from
        // JavaScript: WebKit suspends a hidden page, so a script that had to run
        // to reveal the window would never get the chance.
        .on_page_load(|webview, payload| {
            if !matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                return;
            }
            let app = webview.app_handle().clone();
            // Restoring also reveals: size and position are applied while the
            // window is still hidden, so there is no visible jump.
            if windowstate::window_state_restore(app).is_err() {
                let _ = webview.window().show();
            }
        })
        // Personal dictionary and the Harper warm-up both happen before the
        // first lint request arrives.
        .setup(|app| {
            if let Ok(dir) = app.path().app_config_dir() {
                init_dictionary(&app.state::<AppState>(), dir.join("dictionary.txt"));
            }

            // The installer carries Tectonic as a sidecar. Register it before
            // the first compile: the resolver returns the path whether or not
            // the file exists, and the core ignores a missing one (dev builds).
            if let Ok(path) = app.path().resolve_external_bin("latexpad-tectonic") {
                latexpad_core::compiler::set_bundled_tectonic(path);
            }

            std::thread::spawn(|| {
                let _ = latexpad_core::latex_lint::lint_latex("Warm the dictionary up.");
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_documents,
            read_document,
            read_binary,
            save_document,
            lint_document,
            compile_document,
            project_settings_load,
            project_settings_save,
            project_main,
            project_export_zip,
            engine_availability,
            sync_forward,
            sync_reverse,
            engine_status,
            initial_folder,
            debug_flags,
            personal_words,
            add_personal_word,
            remove_personal_word,
            project_tree,
            search_project,
            project_bib_entries,
            project_outline,
            import_figure,
            import_image_bytes,
            replace_all,
            create_document,
            create_folder,
            duplicate_document,
            import_file,
            save_document_versioned,
            list_history,
            read_history,
            restore_history,
            save_pdf_copy,
            path_size,
            import_zip,
            windowstate::window_state_load,
            windowstate::window_state_restore,
            windowstate::window_state_save,
            windowstate::window_state_persist,
            desktop_theme
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
