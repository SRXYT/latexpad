//! latexpad on GPUI — the app shell.
//!
//! What this is: the window, the three panes, the editor, and a compile path
//! that runs the same `crates/core` code the webview build runs. What it is
//! not yet: the PDF pane (lane 3), SyncTeX round-trips (lane 4), and the menus,
//! palette and dialogs (lane 5). Those are tracked in the rewrite plan; nothing
//! here is a placeholder that has to be thrown away — each surface below is
//! where its lane plugs in.

// Leaves that are being written in parallel: pure logic with their own tests,
// declared here so they are compiled and checked before the view adopts them.
mod assets;
#[allow(dead_code)]
mod compile_log;
#[allow(dead_code)]
mod completions;
mod drop_files;
mod editor;
#[allow(dead_code)]
mod fold;
mod highlight;
#[allow(dead_code)]
mod lint_view;
mod menus;
mod palette;
#[allow(dead_code)]
mod palette_view;
mod panels;
mod pdf;
mod project_settings;
mod settings;
mod synctex_view;
mod table_wizard;
mod theme;
mod themes_data;
mod tree;
#[allow(dead_code)]
mod wordstats;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    anchored, canvas, deferred, div, point, px, rgb, size, uniform_list, App, Application, Bounds,
    Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, ScrollHandle, ScrollStrategy, SharedString, UniformListScrollHandle, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions,
};

use editor::{Buffer, Point};
use highlight::Kind;
use latexpad_core::outline::OutlineEntry;
use theme::ThemeTokens;

/// Which section the sidebar is showing. The rail switches between them; the
/// panel beside it changes while the rail stays put, the same disclosure rule
/// the webview build used.
/// The symbol picker's catalogue: `(what it looks like, what it inserts)`.
///
/// Grouped as a maths author thinks — Greek, operators, relations, arrows,
/// delimiters — because a flat list of sixty commands is a list nobody scans.
const SYMBOLS: &[(&str, &str)] = &[
    ("α", "\\alpha"),
    ("β", "\\beta"),
    ("γ", "\\gamma"),
    ("δ", "\\delta"),
    ("ε", "\\epsilon"),
    ("ζ", "\\zeta"),
    ("η", "\\eta"),
    ("θ", "\\theta"),
    ("λ", "\\lambda"),
    ("μ", "\\mu"),
    ("ν", "\\nu"),
    ("ξ", "\\xi"),
    ("π", "\\pi"),
    ("ρ", "\\rho"),
    ("σ", "\\sigma"),
    ("τ", "\\tau"),
    ("φ", "\\phi"),
    ("χ", "\\chi"),
    ("ψ", "\\psi"),
    ("ω", "\\omega"),
    ("Γ", "\\Gamma"),
    ("Δ", "\\Delta"),
    ("Θ", "\\Theta"),
    ("Λ", "\\Lambda"),
    ("Ξ", "\\Xi"),
    ("Π", "\\Pi"),
    ("Σ", "\\Sigma"),
    ("Φ", "\\Phi"),
    ("Ψ", "\\Psi"),
    ("Ω", "\\Omega"),
    ("±", "\\pm"),
    ("×", "\\times"),
    ("÷", "\\div"),
    ("·", "\\cdot"),
    ("∑", "\\sum"),
    ("∏", "\\prod"),
    ("∫", "\\int"),
    ("∂", "\\partial"),
    ("∇", "\\nabla"),
    ("√", "\\sqrt{}"),
    ("∞", "\\infty"),
    ("≈", "\\approx"),
    ("≠", "\\neq"),
    ("≤", "\\leq"),
    ("≥", "\\geq"),
    ("∈", "\\in"),
    ("⊂", "\\subset"),
    ("∪", "\\cup"),
    ("∩", "\\cap"),
    ("∀", "\\forall"),
    ("∃", "\\exists"),
    ("¬", "\\neg"),
    ("→", "\\to"),
    ("←", "\\leftarrow"),
    ("⇒", "\\Rightarrow"),
    ("⇔", "\\Leftrightarrow"),
    ("↦", "\\mapsto"),
    ("⟨", "\\langle"),
    ("⟩", "\\rangle"),
    ("{", "\\{"),
    ("}", "\\}"),
];

/// What a context-menu row does when it is clicked.
#[derive(Debug, Clone)]
enum ContextAction {
    CloseTab(usize),
    CloseOtherTabs(usize),
    CopyPath(std::path::PathBuf),
    Reveal(std::path::PathBuf),
    OpenPath(std::path::PathBuf),
    CompilePath(std::path::PathBuf),
}

/// Which project setting a click steps.
#[derive(Debug, Clone)]
enum ProjectAction {
    Document,
    Engine,
    Args,
}

/// A context menu: where it was asked for, and what it offers.
#[derive(Debug, Clone)]
struct ContextMenu {
    x: f32,
    y: f32,
    items: Vec<(&'static str, ContextAction)>,
}

/// Which side of the body a pane sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn from_setting(value: &str, fallback: Side) -> Side {
        match value {
            "left" => Side::Left,
            "right" => Side::Right,
            _ => fallback,
        }
    }

    fn as_setting(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// What the prompt bar is asking for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptKind {
    GotoLine,
    Find,
    SaveAs,
    /// Where to write the project zip.
    ExportZip,
    /// Open a file, or a folder as a project — the same field, two commands.
    OpenPath,
    OpenProject,
}

/// The prompt bar's state: what it asks, what has been typed, and the matches
/// a find has produced so far.
#[derive(Debug, Clone)]
struct Prompt {
    kind: PromptKind,
    value: String,
    /// (line, start column, end column) in character columns.
    matches: Vec<(usize, usize, usize)>,
    active: usize,
}

impl Prompt {
    fn new(kind: PromptKind) -> Prompt {
        Prompt {
            kind,
            value: String::new(),
            matches: Vec::new(),
            active: 0,
        }
    }

    fn title(&self) -> &'static str {
        match self.kind {
            PromptKind::GotoLine => "Go to line",
            PromptKind::Find => "Find in document",
            PromptKind::SaveAs => "Save as",
            PromptKind::ExportZip => "Export project as",
            PromptKind::OpenPath => "Open file",
            PromptKind::OpenProject => "Open project",
        }
    }
}

/// The table wizard: a spec, which field is being edited, and nothing else.
/// The preview is `table_wizard::table_latex` run on every frame, so what is
/// shown is what will be inserted.
struct TableWizard {
    spec: table_wizard::TableSpec,
    /// 0 columns, 1 rows, 2 caption, 3 label.
    field: usize,
}

impl TableWizard {
    fn new() -> Self {
        TableWizard {
            spec: table_wizard::TableSpec::default(),
            field: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SidebarPane {
    Files,
    Outline,
    Search,
    Lint,
}

/// How many pages the preview rasterises up front.
///
/// Each page is a texture; rendering a long book eagerly is how an editor runs
/// out of memory on the first compile of a thesis.
const EAGER_PAGES: usize = 24;

/// Row height in the editor. Fixed, because the list is virtualised on it —
/// and 20 px at 13 px text is the pitch the webview build used.
const ROW_H: f32 = 20.0;
/// Width of the line-number gutter inside a source row. The row builder uses
/// this; nothing else needs to know it now that the text reports its own origin.
const GUTTER_W: f32 = 52.0;
/// Width of the preview pane. The page is laid out against it, so 100 % means
/// "the page fits the pane" rather than a nominal 96 dpi — which is what a
/// reader expects from a pane this narrow.
const PREVIEW_W: f32 = 430.0;
/// The narrowest the preview can be dragged: below this a page is a thumbnail.
const MIN_PREVIEW_W: f32 = 240.0;
/// Breathing room between the page and the pane's edges.
const PAGE_INSET: f32 = 16.0;
const MONO: &str = "Hack";
/// Width of one character of `MONO` at 13 px, in logical pixels. See
/// `completion_card` for why this is a constant rather than a measurement.
const MONO_ADVANCE: f32 = 8.4;

struct Latexpad {
    root: Option<PathBuf>,
    /// The document that compiles. `crates/core` takes the *document* path, not
    /// the folder: it derives the build directory from its parent, so passing
    /// the project directory fails with "Document has no file name".
    main_document: Option<PathBuf>,
    entries: Vec<tree::Entry>,
    buffer: Option<Buffer>,
    theme: &'static theme::Theme,
    tokens: ThemeTokens,
    focus: FocusHandle,
    /// Scroll handles are kept per list so a cursor move can reveal the caret
    /// without re-rendering the list from the top.
    source_scroll: UniformListScrollHandle,
    tree_scroll: UniformListScrollHandle,
    sidebar_open: bool,
    sidebar_pane: SidebarPane,
    /// Headings of the whole project, read when the project opens. Re-read when
    /// the folder changes; a save does not re-read it yet (lane 2 wires that to
    /// the compile that follows).
    outline: Vec<OutlineEntry>,
    /// The query typed into the search section, and the hits for the revision
    /// below. A newer keystroke bumps `search_revision`, so a slow search that
    /// finishes late cannot overwrite fresher results.
    search_query: String,
    search_hits: Vec<latexpad_core::SearchHit>,
    search_revision: u64,
    status: SharedString,
    engine: SharedString,
    compile_ms: u64,
    /// The rendered first page, once a compile has produced one.
    /// Every page of the compiled PDF, in order. The pane stacks them so
    /// scrolling is navigation, and each page keeps its own SyncTeX index.
    pages: Vec<pdf::RenderedPage>,
    /// How many pages the last render found, for the header.
    page_count: usize,
    /// The preview's page list: virtualised, so a 200-page document only paints
    /// the pages on screen, and `scroll_to_item` can reach any of them.
    page_list: gpui::ListState,
    /// Where the caret's line landed in the PDF, for a forward search.
    sync_marker: Option<(usize, (f32, f32, f32, f32))>,
    /// Bounds of each rendered page, written by their canvases during paint.
    page_bounds: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    lint_scroll: ScrollHandle,
    /// The row range the source list last painted: `(first row, rows on screen)`.
    /// The scrollbar is drawn from this rather than from a second model of the
    /// scroll position that could disagree with the list that owns it.
    scroll_view: std::rc::Rc<std::cell::Cell<(usize, usize)>>,
    /// Window x where the source text starts, reported by the gutter element
    /// itself. Derived from the layout rather than assumed: the sidebar's width
    /// is not a constant the editor knows, and guessing it put clicks three
    /// characters to the left of the pointer.
    text_origin: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    /// Width of one monospace character at the editor's font size, from the
    /// text system. 8.4 was a guess; the face advances 8.47.
    char_advance: std::rc::Rc<std::cell::Cell<f32>>,
    /// The editor viewport's top and height in window pixels, reported by a
    /// canvas that always paints behind the list.
    editor_box: std::rc::Rc<std::cell::Cell<Option<(f32, f32)>>>,
    /// Whether the scrollbar is being dragged.
    scroll_drag: Option<()>,
    /// Which document the second pane shows, when it is not the active one.
    split_document: Option<PathBuf>,
    /// This project's build settings: root document, engine, extra arguments.
    project: project_settings::ProjectSettings,
    /// The project-settings sheet, when it is open.
    project_sheet: bool,
    /// The context menu, when one is open.
    context_menu: Option<ContextMenu>,
    /// Which side the sidebar sits on, and which side the preview sits on.
    sidebar_side: Side,
    preview_side: Side,
    /// Width of the preview pane, dragged from the divider.
    preview_width: f32,
    /// While the divider is being dragged: the pointer x it started at and the
    /// width it started from, so the pane follows the pointer, not the delta of
    /// a frame.
    divider_drag: Option<(f32, f32)>,
    /// The window size last written to settings.
    saved_window: (f32, f32),
    /// The window's current mode, remembered for `persist`, which has no window.
    window_mode: Option<WindowBounds>,
    /// The word-count sheet, when it is open.
    words_open: bool,
    /// The symbol picker, when it is open.
    symbols_open: bool,
    /// Save a moment after typing stops, and the revision last saved.
    autosave: bool,
    autosave_revision: u64,
    /// The theme gallery, when it is open.
    theme_picker: bool,
    /// The prompt bar, when it is open.
    prompt: Option<Prompt>,
    /// Fold ranges for the current text, and which of them are collapsed.
    folds: Vec<fold::FoldRange>,
    folded: std::collections::BTreeSet<usize>,
    fold_revision: u64,
    /// Visual row -> real line, rebuilt when the folds or the text change.
    visible: Vec<usize>,
    /// The last lint pass and the revision it described.
    lint_diagnostics: Vec<latexpad_core::latex_lint::Diagnostic>,
    lint_rows: Vec<lint_view::Row>,
    lint_revision: u64,
    /// Word statistics and the buffer revision they describe. Counting walks
    /// the whole document, so it is done once per edit rather than per frame.
    stats: wordstats::Stats,
    stats_revision: u64,
    /// What the app will write back on the next change.
    settings: settings::Settings,
    /// Split the editor into two panes.
    split: bool,
    /// Which top-level menu is open, if any.
    open_menu: Option<usize>,
    /// Each menu title's bounds, written during paint so its dropdown can hang
    /// under it — the same reporting trick the completion popup uses.
    menu_bounds: Rc<RefCell<Vec<Option<Bounds<Pixels>>>>>,
    /// Documents opened this run, most recent first. Restored on the next one.
    open_documents: Vec<PathBuf>,
    /// The tab strip, in display order.
    tabs: Vec<PathBuf>,
    /// Buffers of documents that are not on screen. Parked rather than dropped,
    /// so switching tabs keeps unsaved edits and the undo history with the tab.
    parked: std::collections::HashMap<PathBuf, Buffer>,
    /// Where that page came from, so a zoom can re-rasterise it.
    pdf_path: Option<PathBuf>,
    /// The completion list, when a query is being typed. `completion_range` is
    /// the byte range on the caret's line that accepting replaces.
    completions_open: bool,
    completion_items: Vec<&'static completions::Item>,
    completion_active: usize,
    completion_range: (usize, usize),
    /// The source pane's bounds in window coordinates, written by a zero-size
    /// canvas each frame — the origin the completion popup anchors from.
    source_bounds: std::rc::Rc<std::cell::RefCell<Option<Bounds<Pixels>>>>,
    /// The command palette: open/closed, what is typed, which rows it currently
    /// offers, and which row Enter would run.
    palette_open: bool,
    palette_query: String,
    palette_ranked: Vec<usize>,
    palette_active: usize,
    /// The SyncTeX index the last compile produced: page point -> source line,
    /// and back. `None` until a compile with `--synctex` has run.
    synctex: Option<latexpad_core::SyncTeX>,
    /// What the last compile's log said, parsed once so the status bar and the
    /// strip below the editor read the same list.
    problems: compile_log::Summary,
    /// The table wizard, when it is open.
    table_wizard: Option<TableWizard>,
    /// Whether the inline problems strip is showing. The webview shows one
    /// diagnostic panel at a time: opening the spelling pane takes this away,
    /// and asking for problems closes the pane.
    problems_open: bool,
    /// Bumped per zoom step; a render whose generation is stale is dropped, so
    /// holding Ctrl+= does not queue ten rasterisations.
    preview_generation: u64,
    zoom: f32,
    /// First line the source pane last scrolled to. See `follow_cursor`.
    anchor_line: usize,
    /// Device pixels per logical pixel, so pages rasterise at display density.
    display_scale: f32,
}

impl Latexpad {
    fn new(cx: &mut Context<Self>) -> Self {
        // Settings are read before anything else, because `open_project` below
        // persists: restoring after it would write the defaults over the file it
        // was about to read, which is exactly what happened the first time.
        let saved = settings::Settings::path()
            .map(|path| settings::Settings::load(&path))
            .unwrap_or_default();
        let saved_theme = theme::THEMES
            .iter()
            .find(|candidate| candidate.id == saved.theme);
        let theme = match saved_theme {
            Some(saved) => theme::by_id(saved.id),
            None => theme::default_theme(),
        };
        let tokens = theme.tokens;
        // The session is captured now: `open_project` persists, and persisting
        // rewrites `open_documents` from the live tab list — which is empty at
        // this point. Reading it after that would restore a one-tab session.
        let session_paths: Vec<PathBuf> = saved
            .open_documents
            .iter()
            .rev()
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .collect();
        let session_active: Option<PathBuf> = saved
            .active_document
            .as_ref()
            .map(PathBuf::from)
            .filter(|path| path.is_file());
        let engine = latexpad_core::compiler::find_engine()
            .map(|engine| SharedString::from(engine.path.to_string_lossy().into_owned()))
            .unwrap_or_else(|_| SharedString::from("no engine found"));

        // Dev hook, like the webview build's `LATEXPAD_DEBUG`: start with a
        // given sidebar section so a probe can capture it without a pointer.
        let pane = match std::env::var("LATEXPAD_PANE").as_deref() {
            Ok("outline") => SidebarPane::Outline,
            Ok("search") => SidebarPane::Search,
            Ok("lint") => SidebarPane::Lint,
            _ => SidebarPane::Files,
        };

        // The dev hook wins over the saved pane: a capture has to be reproducible.
        let saved2_pane = if std::env::var_os("LATEXPAD_PANE").is_some() {
            pane
        } else {
            match saved.sidebar_pane.as_str() {
                "outline" => SidebarPane::Outline,
                "search" => SidebarPane::Search,
                _ => SidebarPane::Files,
            }
        };

        let mut app = Self {
            root: None,
            main_document: None,
            entries: Vec::new(),
            buffer: None,
            theme,
            tokens,
            focus: cx.focus_handle(),
            source_scroll: UniformListScrollHandle::new(),
            tree_scroll: UniformListScrollHandle::new(),
            sidebar_open: saved.sidebar_open,
            sidebar_pane: saved2_pane,
            outline: Vec::new(),
            search_query: String::new(),
            search_hits: Vec::new(),
            search_revision: 0,
            status: SharedString::from("No project open"),
            engine,
            compile_ms: 0,
            pages: Vec::new(),
            page_count: 0,
            page_list: gpui::ListState::new(0, gpui::ListAlignment::Top, px(400.0)),
            sync_marker: None,
            page_bounds: Rc::new(RefCell::new(Vec::new())),
            lint_scroll: ScrollHandle::new(),
            scroll_view: std::rc::Rc::new(std::cell::Cell::new((0, 0))),
            text_origin: std::rc::Rc::new(std::cell::Cell::new(None)),
            char_advance: std::rc::Rc::new(std::cell::Cell::new(MONO_ADVANCE)),
            editor_box: std::rc::Rc::new(std::cell::Cell::new(None)),
            scroll_drag: None,
            split_document: None,
            project: project_settings::ProjectSettings::default(),
            project_sheet: false,
            context_menu: None,
            sidebar_side: Side::from_setting(&saved.sidebar_side, Side::Left),
            preview_side: Side::from_setting(&saved.preview_side, Side::Right),
            preview_width: saved.preview_width.clamp(MIN_PREVIEW_W, 1200.0),
            divider_drag: None,
            saved_window: (saved.window_width, saved.window_height),
            window_mode: None,
            words_open: false,
            symbols_open: false,
            autosave: saved.autosave,
            autosave_revision: u64::MAX,
            theme_picker: false,
            prompt: None,
            folds: Vec::new(),
            folded: std::collections::BTreeSet::new(),
            fold_revision: u64::MAX,
            visible: Vec::new(),
            lint_diagnostics: Vec::new(),
            lint_rows: Vec::new(),
            lint_revision: u64::MAX,
            stats: wordstats::Stats::default(),
            stats_revision: u64::MAX,
            settings: saved.clone(),
            split: saved.split,
            open_menu: None,
            menu_bounds: Rc::new(RefCell::new(Vec::new())),
            open_documents: Vec::new(),
            tabs: Vec::new(),
            parked: std::collections::HashMap::new(),
            pdf_path: None,
            preview_generation: 0,
            synctex: None,
            problems: compile_log::Summary::default(),
            table_wizard: None,
            problems_open: true,
            source_bounds: std::rc::Rc::new(std::cell::RefCell::new(None)),
            palette_open: false,
            palette_query: String::new(),
            palette_ranked: Vec::new(),
            palette_active: 0,
            completions_open: false,
            completion_items: Vec::new(),
            completion_active: 0,
            completion_range: (0, 0),
            zoom: saved.zoom,
            anchor_line: 0,
            display_scale: 1.0,
        };

        // The folder argument, exactly like the webview build: a path, or the
        // current directory when the app is launched from a project.
        let root = std::env::args()
            .nth(1)
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok());
        // Absolute paths throughout: the core resolves the main document and
        // writes `.latexpad/` relative to the root, and a relative "." makes
        // that resolution depend on the shell's working directory.
        let mut session_paths = session_paths;
        let mut session_active = session_active;
        if let Some(root) = root {
            let root = std::fs::canonicalize(&root).unwrap_or(root);
            // A project named on the command line wins over the remembered
            // session: reopening yesterday's document from another project
            // instead of the one that was asked for is not a restore, it is a
            // misfire.
            session_paths.retain(|path| path.starts_with(&root));
            if session_active.as_ref().map(|path| !path.starts_with(&root)) == Some(true) {
                session_active = None;
            }
            app.open_project(root, cx);
        }
        // Dev hook: put the caret at a line:byte so its pixel position can be
        // measured against the text it is supposed to sit in.
        if let Ok(where_) = std::env::var("LATEXPAD_CARET") {
            let mut parts = where_.split(':');
            let line: usize = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let col: usize = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(buffer) = app.buffer.as_mut() {
                let text = buffer.line(line);
                let byte = text
                    .char_indices()
                    .nth(col)
                    .map(|(offset, _)| offset)
                    .unwrap_or(text.len());
                buffer.move_to(editor::Point::new(line, byte), false);
            }
            let origin = app
                .source_bounds
                .borrow()
                .map(|bounds| f32::from(bounds.origin.x));
            let cursor = app.buffer.as_ref().map(|b| (b.cursor.line, b.cursor.col));
            println!(
                "PROBE caret line={line} col={col} origin={origin:?} cursor={cursor:?} buffer={}",
                app.buffer.is_some()
            );
        }

        // Dev hook: cycle the project's main document and say what it chose.
        if std::env::var_os("LATEXPAD_MAIN_DOC").is_some() {
            let before = app.main_document.clone();
            app.cycle_project_setting(ProjectAction::Document, cx);
            let first = app.project.main_document.clone();
            let resolved = app.main_document.clone();
            app.cycle_project_setting(ProjectAction::Document, cx);
            println!(
                "PROBE main_doc before={:?} chosen={first:?} resolved={:?} next={:?}",
                before.map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())),
                resolved.map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())),
                app.project.main_document
            );
        }

        // Dev hook: open the table wizard, drive it with keys, insert.
        if let Ok(mode) = std::env::var("LATEXPAD_TABLE") {
            app.run_command("insert.table", cx);
            if mode == "ui" {
                if let Some(wizard) = app.table_wizard.as_mut() {
                    wizard.spec.caption = "Results and discussion".to_string();
                    wizard.spec.label = "tab:results".to_string();
                }
                cx.notify();
                return app;
            }
            let mut wizard = app.table_wizard.take().expect("open");
            wizard.field = 0;
            wizard.spec.cols = 4;
            wizard.spec.rows = 2;
            wizard.spec.caption = "Results & more".to_string();
            wizard.spec.label = "tab:results".to_string();
            app.table_wizard = Some(wizard);
            let preview = table_wizard::table_latex(&app.table_wizard.as_ref().expect("open").spec);
            app.insert_table(cx);
            let inserted = app
                .buffer
                .as_ref()
                .is_some_and(|buffer| buffer.text().contains("\\caption{Results \\& more}"));
            println!(
                "PROBE table inserted={inserted} wizard_closed={} preview_lines={}",
                app.table_wizard.is_none(),
                preview.lines().count()
            );
        }

        // Dev hook: run the zip export (through the prompt, as a user would)
        // and say where it landed.
        if let Ok(name) = std::env::var("LATEXPAD_EXPORT_ZIP") {
            app.export_project_zip(&name, cx);
            println!("PROBE export_zip status={:?}", app.status);
        }

        // Dev hook: the same code path a drop takes, from a path on disk.
        if let Ok(list) = std::env::var("LATEXPAD_DROP") {
            let paths: Vec<PathBuf> = list
                .split(':')
                .filter(|entry| !entry.is_empty())
                .map(PathBuf::from)
                .collect();
            let summary = app.handle_dropped_paths(&paths, cx);
            println!("PROBE drop summary={summary:?} status={:?}", app.status);
        }

        // Dev hook: drag the scrollbar to a fraction of the document.
        if let Ok(fraction) = std::env::var("LATEXPAD_SCROLL") {
            if let Ok(fraction) = fraction.parse::<f32>() {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(1200))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some((top, height)) = this.editor_box.get() {
                            this.scroll_to_pointer(top + height * fraction, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }

        // Dev hook: split the editor, choosing the other open document.
        if std::env::var_os("LATEXPAD_SPLIT").is_some() {
            println!(
                "PROBE split_hook tabs={:?} active={:?}",
                app.tabs
                    .iter()
                    .map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect::<Vec<_>>(),
                app.buffer.as_ref().map(|buffer| buffer
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned()))
            );
            app.run_command("editor.split", cx);
            println!("PROBE split_hook_after second={:?}", app.split_document);
        }

        // Dev hook: open the project sheet.
        if std::env::var_os("LATEXPAD_PROJECT").is_some() {
            app.project_sheet = true;
        }

        // Dev hook: open a context menu, so a capture can show it.
        if let Ok(which) = std::env::var("LATEXPAD_CONTEXT") {
            let path = app
                .buffer
                .as_ref()
                .map(|buffer| buffer.path.clone())
                .unwrap_or_default();
            let items = if which == "tree" {
                vec![
                    ("Open", ContextAction::OpenPath(path.clone())),
                    (
                        "Compile this file",
                        ContextAction::CompilePath(path.clone()),
                    ),
                    ("Copy Path", ContextAction::CopyPath(path.clone())),
                    ("Reveal in Files", ContextAction::Reveal(path)),
                ]
            } else {
                vec![
                    ("Close", ContextAction::CloseTab(0)),
                    ("Close Others", ContextAction::CloseOtherTabs(0)),
                    ("Copy Path", ContextAction::CopyPath(path.clone())),
                    ("Reveal in Files", ContextAction::Reveal(path)),
                ]
            };
            app.context_menu = Some(ContextMenu {
                x: 120.0,
                y: 96.0,
                items,
            });
        }

        // Dev hook: open the symbol picker.
        if std::env::var_os("LATEXPAD_SYMBOLS").is_some() {
            app.symbols_open = true;
        }

        // Dev hook: open the theme gallery.
        if std::env::var_os("LATEXPAD_THEMES").is_some() {
            app.theme_picker = true;
        }

        // Dev hook: open the prompt bar with a query, so a capture can show it.
        if let Ok(query) = std::env::var("LATEXPAD_FIND") {
            app.prompt = Some(Prompt::new(PromptKind::Find));
            if let Some(prompt) = app.prompt.as_mut() {
                prompt.value = query;
            }
            app.refresh_prompt_matches();
            // The scroll is applied after the first paint: a list that has not
            // been laid out yet has nothing to scroll to, and the request would
            // be dropped silently.
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.apply_prompt_match();
                    cx.notify();
                });
            })
            .detach();
        }

        // Dev hook: forward-search a line once the compile has landed.
        if let Ok(line) = std::env::var("LATEXPAD_LOCATE") {
            if let Ok(line) = line.parse::<usize>() {
                cx.spawn(async move |this, cx| {
                    // Compile first: a locate without an index says so, and a
                    // hook that only says so is a hook that proves nothing.
                    let _ = this.update(cx, |this, cx| this.compile(cx));
                    cx.background_executor()
                        .timer(Duration::from_millis(4000))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.jump_to_line(line);
                        this.locate_in_pdf(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
        }

        // Dev hook: collapse the largest region at startup.
        if std::env::var_os("LATEXPAD_FOLD").is_some() {
            app.refresh_folds();
            if let Some(range) = app
                .folds
                .iter()
                .max_by_key(|range| range.end_line - range.start_line)
                .cloned()
            {
                app.toggle_fold(range.start_line);
            }
        }

        // Dev hook: open one of the menus so a capture can show it.
        if let Ok(index) = std::env::var("LATEXPAD_MENU") {
            if let Ok(index) = index.parse::<usize>() {
                if index < menus::menus().len() {
                    app.open_menu = Some(index);
                }
            }
        }

        // Dev hook: open the palette at startup, optionally with a query, so a
        // capture can show it without a keyboard.
        if std::env::var_os("LATEXPAD_PALETTE").is_some() {
            app.open_palette(cx);
            eprintln!("hook: palette open={} ", app.palette_open);
            if let Ok(query) = std::env::var("LATEXPAD_PALETTE_QUERY") {
                app.palette_query = query;
                app.refresh_palette();
            }
        }

        // Dev hook: type into the document at startup, so a capture can show a
        // transient UI (the completion list) without a keyboard.
        // Reopen what was open last time, in the order it was left. The saved
        // list is most-recent-first, so it is replayed backwards and the active
        // document takes the focus at the end.
        for path in session_paths {
            if app.tabs.contains(&path) {
                continue;
            }
            app.open_document(path, cx);
        }
        if let Some(path) = session_active {
            app.activate_tab(&path, cx);
        }
        if std::env::var_os("LATEXPAD_PROBE").is_some() {
            println!(
                "PROBE session tabs={:?} active={:?}",
                app.tabs
                    .iter()
                    .map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .collect::<Vec<_>>(),
                app.buffer
                    .as_ref()
                    .map(|b| b.path.file_name().map(|n| n.to_string_lossy().into_owned()))
            );
        }
        // The tab list is the session now; write it back so an ordinary quit
        // leaves the same list behind.
        app.persist();

        if let Ok(text) = std::env::var("LATEXPAD_TYPE") {
            if let Some(buffer) = app.buffer.as_mut() {
                buffer.insert(&text);
            }
            app.refresh_completions();
        }

        // Dev hook: a selection to look at, since drag input needs a pointer.
        // `LATEXPAD_SELECT=line,from,to` — one-based line, character columns.
        if let Ok(spec) = std::env::var("LATEXPAD_SELECT") {
            let parts: Vec<usize> = spec
                .split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect();
            if let [line, from, to] = parts[..] {
                if let Some(buffer) = app.buffer.as_mut() {
                    buffer.select_range(line - 1, from, to);
                }
            }
        }

        // Dev hook: start with a query in the search section.
        if let Ok(query) = std::env::var("LATEXPAD_QUERY") {
            app.search_query = query;
            app.run_search(cx);
        }
        app
    }

    /// Copy or unpack files dropped on the window.
    ///
    /// The paths come from the compositor, not from the editor: a drop outside
    /// the window is the platform's business, and by the time it reaches here it
    /// is a list of paths. Figures go to `figures/`, sources beside the
    /// manuscript, archives are unpacked over the project, and the last source
    /// opened wins — a drop of one `.tex` should leave you editing it.
    fn handle_dropped_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) -> String {
        let Some(root) = self.root.clone() else {
            return "Open a folder first".to_string();
        };
        let mut added = 0;
        let mut unpacked = 0;
        let mut skipped = 0;
        let mut opened: Option<PathBuf> = None;
        let mut failure: Option<String> = None;

        for path in paths {
            match drop_files::target_for(path) {
                drop_files::Target::Figures => {
                    match latexpad_core::assets::import_file(&root, path) {
                        Ok(_) => added += 1,
                        Err(error) => {
                            skipped += 1;
                            failure = Some(error);
                        }
                    }
                }
                drop_files::Target::Root => match copy_into(&root, path) {
                    Ok(copied) => {
                        added += 1;
                        if copied
                            .extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("tex"))
                        {
                            opened = Some(copied);
                        }
                    }
                    Err(error) => {
                        skipped += 1;
                        failure = Some(error);
                    }
                },
                drop_files::Target::Archive => {
                    let extracted = std::fs::read(path)
                        .map_err(|error| format!("read {}: {error}", path.display()))
                        .and_then(|bytes| latexpad_core::archive::extract_zip(&bytes, &root));
                    match extracted {
                        Ok(report) => unpacked += report.files,
                        Err(error) => {
                            skipped += 1;
                            failure = Some(error);
                        }
                    }
                }
                drop_files::Target::Ignore => skipped += 1,
            }
        }

        self.entries = tree::scan(&root);
        if let Some(path) = opened {
            self.open_document(path, cx);
        }
        let summary = drop_files::summary(added, unpacked, skipped);
        self.status = failure.unwrap_or_else(|| summary.clone()).into();
        summary
    }

    fn open_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.entries = tree::scan(&root);
        self.project = project_settings::ProjectSettings::load(&root);
        // The outline is read from disk, not from the buffer, so it never
        // drifts from what is saved. It costs ~10 ms on a normal project and
        // ~300 ms on a 300-file book; that lands on the open path, once.
        self.outline = latexpad_core::outline::outline_of_project(&root).unwrap_or_default();
        let root = {
            let path = root.to_string_lossy().into_owned();
            self.settings.recent_projects.retain(|entry| entry != &path);
            self.settings.recent_projects.insert(0, path);
            self.settings.recent_projects.truncate(8);
            root
        };
        self.persist();
        self.root = Some(root);
        // A project may name its root document; detection is the fallback, not
        // the rule.
        let chosen = self
            .root
            .as_ref()
            .and_then(|root| self.project.main_document_path(root));
        let detected = tree::main_document(&self.entries);
        if let Some(path) = chosen.or(detected) {
            self.main_document = Some(path.clone());
            self.open_document(path, cx);
        } else {
            self.status = SharedString::from("No .tex file in this folder");
        }
    }

    fn open_document(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Already open: switch to it instead of reloading from disk, so a tab
        // that has unsaved edits is not thrown away by clicking its file.
        if self.park_current() && self.parked.contains_key(&path) {
            self.activate_tab(&path, cx);
            return;
        }
        match Buffer::load(&path) {
            Ok(buffer) => {
                let label = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.status =
                    SharedString::from(format!("{label} — {} lines", buffer.line_count()));
                self.park_current();
                self.buffer = Some(buffer);
                if !self.tabs.contains(&path) {
                    self.tabs.push(path.clone());
                }
                self.source_scroll.scroll_to_item(0, ScrollStrategy::Top);
                self.anchor_line = 0;
                // Most recent first, and no duplicates: this list is the session.
                self.open_documents.retain(|open| open != &path);
                self.open_documents.insert(0, path.clone());
                self.open_documents.truncate(12);
                self.persist();
                // The webview build built the preview once when a document was
                // opened; the same rule here means a project with a previous
                // compile shows its page immediately instead of a placeholder.
                self.load_existing_preview(&path, cx);
            }
            Err(error) => self.status = SharedString::from(error),
        }
        cx.notify();
    }

    /// Move the buffer on screen into the parked map, if there is one.
    ///
    /// Returns whether something was parked, which is how `open_document` knows
    /// it can look in the map for a tab that is already open.
    fn park_current(&mut self) -> bool {
        match self.buffer.take() {
            Some(buffer) => {
                self.parked.insert(buffer.path.clone(), buffer);
                true
            }
            None => false,
        }
    }

    /// Show the tab for `path`, loading it from the parked map or from disk.
    fn activate_tab(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let target = path.to_path_buf();
        if self.buffer.as_ref().map(|buffer| &buffer.path) == Some(&target) {
            return;
        }
        self.park_current();
        match self.parked.remove(&target) {
            Some(buffer) => {
                let label = target
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.status =
                    SharedString::from(format!("{label} — {} lines", buffer.line_count()));
                self.buffer = Some(buffer);
                self.source_scroll.scroll_to_item(0, ScrollStrategy::Top);
                self.anchor_line = 0;
                self.load_existing_preview(&target, cx);
            }
            None => self.open_document(target, cx),
        }
        cx.notify();
    }

    /// Close a tab. The buffer is dropped, so a dirty one is saved first.
    fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(path) = self.tabs.get(index).cloned() else {
            return;
        };
        let is_active = self.buffer.as_ref().map(|buffer| &buffer.path) == Some(&path);
        if is_active {
            if let Some(buffer) = self.buffer.as_mut() {
                if buffer.dirty {
                    // Losing an unsaved edit to a stray click on an × is not a
                    // trade worth making; save first and say so.
                    if let Err(error) = buffer.save() {
                        self.status = SharedString::from(format!("Not closed: {error}"));
                        cx.notify();
                        return;
                    }
                }
            }
            self.buffer = None;
        } else if let Some(buffer) = self.parked.get_mut(&path) {
            if buffer.dirty {
                if let Err(error) = buffer.save() {
                    self.status = SharedString::from(format!("Not closed: {error}"));
                    cx.notify();
                    return;
                }
            }
        }
        self.parked.remove(&path);
        self.tabs.remove(index);
        if is_active {
            // Neighbour first, so closing a tab leaves the author somewhere
            // near where they were rather than at the start of the strip.
            let next = index.min(self.tabs.len().saturating_sub(1));
            if let Some(path) = self.tabs.get(next).cloned() {
                self.activate_tab(&path, cx);
            } else {
                self.status = SharedString::from("No documents open");
            }
        }
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        match buffer.save() {
            Ok(()) => self.status = SharedString::from("Saved"),
            Err(error) => self.status = SharedString::from(error),
        }
        cx.notify();
    }

    /// Compile on the background executor, then report in the status bar.
    ///
    /// The core call is blocking and can take a second on a cold Tectonic run,
    /// so it runs off the UI thread and the result comes back through the view.
    fn compile(&mut self, cx: &mut Context<Self>) {
        let document = self
            .main_document
            .clone()
            .or_else(|| self.buffer.as_ref().map(|buffer| buffer.path.clone()));
        let Some(document) = document else {
            self.status = SharedString::from("No document to compile");
            cx.notify();
            return;
        };
        // A compile reads the file from disk: an unsaved buffer would compile
        // the previous text, which is exactly the stale-PDF bug class.
        if let Some(buffer) = self.buffer.as_mut() {
            if buffer.dirty {
                if let Err(error) = buffer.save() {
                    self.status = SharedString::from(error);
                    cx.notify();
                    return;
                }
            }
        }
        let engine_name = self.project.engine.clone();
        let extra_args = self.project.args.clone();
        self.status = SharedString::from("Compiling…");
        cx.notify();

        cx.spawn(async move |this, cx| {
            let options = latexpad_core::compiler::CompileOptions {
                engine: latexpad_core::compiler::EngineChoice::parse(&engine_name),
                extra_args: extra_args.clone(),
            };
            let output = cx
                .background_executor()
                .spawn(async move { latexpad_core::compiler::compile_with(&document, &options) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match output {
                    Ok(output) => {
                        this.compile_ms = output.duration_ms as u64;
                        this.engine = SharedString::from(output.engine.clone());
                        this.page_count =
                            output.pdf.as_deref().map(count_pages).unwrap_or(0) as usize;
                        if let Some(path) = output.pdf_path.clone() {
                            this.pdf_path = Some(path.clone());
                            this.render_preview(path, cx);
                        }
                        // One parse, two readers: the status chip and the strip.
                        this.problems = compile_log::parse(&output.log);
                        // A fresh set of problems is worth showing — unless the
                        // spelling pane is the panel the user asked for.
                        if !this.problems.problems.is_empty()
                            && this.sidebar_pane != SidebarPane::Lint
                        {
                            this.problems_open = true;
                        }
                        // The index is what turns the page into a way into the
                        // source; a compile without it leaves the old one, which
                        // still describes the document that is on screen.
                        if output.synctex.is_some() {
                            this.synctex = output.synctex.clone();
                        }
                        this.status = SharedString::from(if output.ok {
                            format!(
                                "Compiled {} in {} ms",
                                this.document_name(),
                                output.duration_ms
                            )
                        } else {
                            format!("Compile failed — {}", compile_log::describe(&this.problems))
                        });
                    }
                    Err(error) => this.status = SharedString::from(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Next palette in the table, wrapping. Themes are a choice the user makes,
    /// so the cycle is explicit rather than following the desktop.
    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let index = theme::THEMES
            .iter()
            .position(|candidate| candidate.id == self.theme.id)
            .unwrap_or(0);
        let next = theme::by_id(theme::THEMES[(index + 1) % theme::THEMES.len()].id);
        self.theme = next;
        // No desktop accent is passed: cycling picks the palette's own colour,
        // which is what makes a named theme look like itself.
        self.tokens = theme::apply_system_accent(next, None);
        self.status = SharedString::from(format!("Theme: {}", next.name));
        self.persist();
        cx.notify();
    }

    /// Run the project search off the UI thread. Results carry the revision
    /// they were started with, so a slow one cannot land on newer input.
    fn run_search(&mut self, cx: &mut Context<Self>) {
        self.search_revision += 1;
        let revision = self.search_revision;
        let query = self.search_query.clone();
        let Some(root) = self.root.clone() else {
            return;
        };

        if query.trim().is_empty() {
            self.search_hits.clear();
            return;
        }

        cx.spawn(async move |this, cx| {
            let hits = cx
                .background_executor()
                .spawn(async move { latexpad_core::search::search_project(&root, &query, 200) })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if this.search_revision == revision {
                    this.search_hits = hits;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// If the document has been compiled before, paint that PDF.
    ///
    /// The build directory is `.latexpad/` and the file is named after the
    /// document, so the check is a single stat — no PDF is parsed to find it.
    fn load_existing_preview(&mut self, document: &std::path::Path, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let Some(stem) = document.file_stem() else {
            return;
        };
        let pdf = root
            .join(latexpad_core::compiler::BUILD_DIR)
            .join(format!("{}.pdf", stem.to_string_lossy()));
        if pdf.is_file() {
            self.pdf_path = Some(pdf.clone());
            self.render_preview(pdf, cx);
        }
    }

    /// Recompute the completion list from what is behind the caret.
    ///
    /// The trigger is the query a LaTeX author is always inside when they want
    /// completions: the run of letters after the most recent backslash, or the
    /// name after `\begin{`. Anything else (a comment, a finished command, a
    /// line break `\\`) closes the list rather than showing stale rows.
    fn refresh_completions(&mut self) {
        self.completions_open = false;
        self.completion_items.clear();
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let line = buffer.line(buffer.cursor.line);
        let col = buffer.cursor.col.min(line.len());
        let before = &line[..col];

        let Some((start, query)) = completion_query(before) else {
            return;
        };
        let math = completions::in_math(before);
        let items = completions::matches(query, math, 8);
        if items.is_empty() {
            return;
        }
        self.completion_items = items;
        self.completion_active = 0;
        self.completion_range = (start, col);
        self.completions_open = true;
    }

    /// Put the highlighted item into the buffer.
    fn accept_completion(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self
            .completion_items
            .get(self.completion_active)
            .copied()
            .or_else(|| self.completion_items.first().copied())
        else {
            return;
        };
        let (from, to) = self.completion_range;
        if let Some(buffer) = self.buffer.as_mut() {
            buffer.replace_line_range(from, to, item.insert);
            // `\section{}` leaves the braces empty; the caret belongs inside.
            if item.insert.ends_with("{}") {
                buffer.move_left(false);
            }
        }
        self.completions_open = false;
        self.follow_cursor();
        cx.notify();
    }

    /// Re-rasterise after a zoom step, once the user stops pressing.
    ///
    /// Each call bumps a generation; the render that finally runs is the one
    /// whose generation still matches, so holding Ctrl+= rasterises once rather
    /// than once per keypress.
    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.pdf_path.clone() else {
            return;
        };
        self.preview_generation += 1;
        let generation = self.preview_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(140))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.preview_generation == generation {
                    this.render_preview(path, cx);
                }
            });
        })
        .detach();
    }

    /// Rasterise the pages of the preview.
    ///
    /// `scale` is the zoom times the display scale, so the bitmap is rendered
    /// at the size it is shown and the page text stays sharp. Rendering is CPU
    /// work and runs on the background executor.
    ///
    /// Only the first [`EAGER_PAGES`] are rendered. A bitmap is held per page,
    /// and a 200-page book at 2x would be gigabytes: bounding the work keeps the
    /// app usable on real documents until pages are rendered as they scroll into
    /// view. Until then, the strip says how many pages exist.
    fn render_preview(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // Rasterise at twice the pane width: sharp at 100 %, still sharp at
        // 200 %, and a page-sized texture instead of a screen-sized one.
        let scale = (2.0 * self.display_scale).clamp(0.5, 4.0);
        cx.spawn(async move |this, cx| {
            let rendered = cx
                .background_executor()
                .spawn(async move {
                    let mut pages = Vec::new();
                    let mut count = 0;
                    loop {
                        match pdf::render_page(&path, pages.len(), scale) {
                            Ok(page) => {
                                count = page.count;
                                pages.push(page);
                            }
                            Err(error) => return (pages, count, Some(error)),
                        }
                        if pages.len() >= count || pages.len() >= EAGER_PAGES {
                            return (pages, count, None);
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (pages, count, error) = rendered;
                match error {
                    None => {
                        this.page_count = count;
                        this.pages = pages;
                        this.page_list.reset(this.pages.len());
                    }
                    Some(error) => {
                        // Keep the previous page rather than blanking the pane:
                        // a page that already rendered is better than nothing.
                        if !pages.is_empty() {
                            this.page_count = count;
                            this.pages = pages;
                            this.page_list.reset(this.pages.len());
                        }
                        this.status = SharedString::from(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    #[allow(dead_code)] // kept for the tab title once tabs carry renames
    fn document_name(&self) -> String {
        self.buffer
            .as_ref()
            .and_then(|buffer| {
                buffer
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "document".to_string())
    }

    /// Keep the caret on screen without dragging the view around on every
    /// keystroke.
    ///
    /// `UniformListScrollHandle` does not report its viewport, so the app keeps
    /// its own idea of it: `anchor_line` is the last line scrolled into view,
    /// and the caret only forces a scroll once it leaves a screenful of it.
    /// Visible rows are an estimate (a real one arrives when the pane reports
    /// its height); erring towards scrolling too early is the harmless
    /// direction.
    fn follow_cursor(&mut self) {
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let line = buffer.cursor.line;
        const VISIBLE: usize = 28;
        let anchor = self.anchor_line;
        if line < anchor || line > anchor + VISIBLE {
            let target = line.saturating_sub(VISIBLE / 3);
            self.source_scroll
                .scroll_to_item(target, ScrollStrategy::Top);
            self.anchor_line = target;
        }
    }
}

impl Latexpad {
    /// A second, read-only view of another open document.
    ///
    /// The pane can show any open tab, not just the one being edited: two views
    /// of the same text is a feature of a diff tool, not of an editor. It carries
    /// no caret — there is one caret — and its own scroll position, so the
    /// preamble can stay in view while the body is edited.
    fn split_pane(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let tokens = self.tokens;
        let syntax = self.theme.syntax;
        let active_path = self.buffer.as_ref().map(|buffer| buffer.path.clone());

        // What the pane shows: the chosen tab, or the active one.
        let chosen = self
            .split_document
            .clone()
            .filter(|path| self.tabs.contains(path))
            .or_else(|| active_path.clone());
        let Some(chosen) = chosen else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(tokens.muted))
                .child("No document")
                .into_any_element();
        };

        let lines: Vec<(usize, String)> = if Some(&chosen) == active_path.as_ref() {
            let Some(buffer) = self.buffer.as_ref() else {
                return div().into_any_element();
            };
            self.visible
                .iter()
                .map(|line| (*line, buffer.line(*line).to_string()))
                .collect()
        } else {
            match self.parked.get(&chosen) {
                Some(buffer) => (0..buffer.line_count())
                    .map(|line| (line, buffer.line(line).to_string()))
                    .collect(),
                None => Vec::new(),
            }
        };

        let name = chosen
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document".to_string());
        let tabs = self.tabs.clone();
        let items = lines.clone();

        let list = uniform_list(
            "source-split",
            lines.len(),
            move |range: std::ops::Range<usize>, _window, _cx| {
                let mut rows = Vec::with_capacity(range.len());
                for ix in range {
                    let Some((number, text)) = items.get(ix) else {
                        continue;
                    };
                    let mut spans = div().flex().flex_row().flex_1().overflow_hidden();
                    for span in highlight::spans(text) {
                        let colour = match span.kind {
                            Kind::Text => tokens.text,
                            Kind::Command => syntax.keyword,
                            Kind::Comment => syntax.comment,
                            Kind::Math => syntax.atom,
                        };
                        if span.end > span.start {
                            spans = spans.child(source_text(&text[span.start..span.end], colour));
                        }
                    }
                    rows.push(
                        div()
                            .flex()
                            .flex_row()
                            .h(px(ROW_H))
                            .items_center()
                            .gap_3()
                            .pr_3()
                            .child(
                                div()
                                    .w(px(GUTTER_W))
                                    .pl_3()
                                    .text_right()
                                    .text_size(px(11.5))
                                    .text_color(rgb(tokens.muted))
                                    .child(format!("{}", number + 1)),
                            )
                            .child(spans),
                    );
                }
                rows
            },
        )
        .flex_1();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .overflow_hidden()
            // The pane head: which document this side shows, and a click to
            // cycle through the open ones — the webview's select, without a
            // native picker this frontend cannot draw.
            .child(
                div()
                    .id("split-head")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(26.0))
                    .px(px(10.0))
                    .bg(rgb(tokens.panel))
                    .border_b_1()
                    .border_color(rgb(tokens.border))
                    .text_size(px(11.5))
                    .text_color(rgb(tokens.muted))
                    .child(name)
                    .child(div().flex_1())
                    .child(format!("{} open", tabs.len()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.cycle_split_document(cx);
                        }),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    /// Step the second pane to the next open tab.
    fn cycle_split_document(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let current = self
            .split_document
            .clone()
            .or_else(|| self.buffer.as_ref().map(|buffer| buffer.path.clone()));
        let index = current
            .as_ref()
            .and_then(|path| self.tabs.iter().position(|tab| tab == path))
            .map(|index| (index + 1) % self.tabs.len())
            .unwrap_or(0);
        self.split_document = Some(self.tabs[index].clone());
        cx.notify();
    }
}

/// Height of the custom title bar, in the webview's measurement.
const TITLEBAR_H: f32 = 34.0;

/// One window control: minimise, maximise or close.
///
/// The window is undecorated, so these are the only way to reach those verbs.
fn window_button(
    id: &'static str,
    icon: &'static str,
    close: bool,
    tokens: crate::theme::ThemeTokens,
    cx: &mut Context<Latexpad>,
) -> impl IntoElement {
    div()
        .id(gpui::ElementId::Name(id.into()))
        .w(px(38.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(tokens.muted))
        .hover(move |button| {
            if close {
                // A close button that does not look like one is a trap.
                button.bg(rgb(tokens.error)).text_color(rgb(0xffffff))
            } else {
                button.bg(rgb(tokens.panel2))
            }
        })
        .child(
            gpui::svg()
                .path(icon)
                .size(px(12.0))
                .text_color(rgb(tokens.muted)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_this, _event, window, cx| match id {
                "min" => window.minimize_window(),
                "max" => window.zoom_window(),
                _ => cx.quit(),
            }),
        )
}

/// The Compile button, as the webview draws it: accent fill, 13 px, 6 px radius.
fn compile_button(
    tokens: crate::theme::ThemeTokens,
    cx: &mut Context<Latexpad>,
) -> impl IntoElement {
    div()
        .id("compile")
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(rgb(tokens.accent))
        .text_color(rgb(tokens.accent_text))
        .text_size(px(13.0))
        .child("Compile")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.run_command("compile", cx);
            }),
        )
}

/// A status-bar chip: a coloured dot, a label, and a click that opens the panel
/// the chip is about — the webview's compile and grammar chips.
fn status_chip(
    tokens: crate::theme::ThemeTokens,
    id: &'static str,
    dot: u32,
    label: &str,
    count: usize,
    cx: &mut Context<Latexpad>,
) -> impl IntoElement {
    let label = label.to_string();
    div()
        .id(gpui::ElementId::Name(id.into()))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(5.0))
        .text_size(px(12.0))
        .text_color(rgb(tokens.muted))
        .hover(|chip| chip.bg(rgb(tokens.panel2)))
        .child(div().size(px(7.0)).rounded_full().bg(rgb(dot)))
        .child(label)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                // The chip is the way into the panel that explains the count.
                if id == "compile-chip" {
                    this.show_problems();
                    this.status = SharedString::from(compile_log::describe(&this.problems));
                } else {
                    this.open_lint_pane();
                }
                let _ = count;
                this.persist();
                cx.notify();
            }),
        )
}

/// One end of the floating zoom control.
fn zoom_button(
    tokens: crate::theme::ThemeTokens,
    id: &'static str,
    glyph: &'static str,
    cx: &mut Context<Latexpad>,
) -> impl IntoElement {
    let command = if id == "zoom-in" {
        "zoom.in"
    } else {
        "zoom.out"
    };
    div()
        .id(gpui::ElementId::Name(id.into()))
        .w(px(22.0))
        .h(px(22.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .text_size(px(13.0))
        .text_color(rgb(tokens.muted))
        .hover(|button| button.bg(rgb(tokens.panel2)).text_color(rgb(tokens.text)))
        .child(glyph)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _event, _window, cx| {
                this.run_command(command, cx);
            }),
        )
}

/// Which character cell a click at `window_x` lands in, on a line of `len`
/// characters whose first glyph starts at `origin_x`.
///
/// Rounded, not truncated: a click in the right half of a glyph belongs to the
/// boundary after it, which is what makes a click feel like it landed where the
/// pointer is. Clamped to the line, so a click past the end puts the caret at
/// the end rather than on the next line.
fn column_at(window_x: f32, origin_x: f32, advance: f32, len: usize) -> usize {
    let cell = ((window_x - origin_x) / advance.max(1.0)).round();
    (cell.max(0.0) as usize).min(len)
}

/// Copy `source` into `dir`, never over an existing file.
fn copy_into(dir: &std::path::Path, source: &std::path::Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let name = source
        .file_name()
        .ok_or_else(|| format!("no file name: {}", source.display()))?
        .to_string_lossy()
        .into_owned();
    let stem = std::path::Path::new(&name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extension = std::path::Path::new(&name)
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    for n in 1..1000 {
        let candidate = dir.join(if n == 1 {
            name.clone()
        } else {
            format!("{stem}-{n}{extension}")
        });
        if !candidate.exists() {
            std::fs::copy(source, &candidate).map_err(|error| format!("copy: {error}"))?;
            return Ok(candidate);
        }
    }
    Err("too many files with that name".to_string())
}

impl Render for Latexpad {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.is_focused(window) {
            self.focus.focus(window);
        }

        // Counting is cached against the buffer's revision, so this is a compare
        // on most frames and a walk of the document only after an edit.
        self.remember_window(window);
        self.refresh_stats();
        self.schedule_lint(cx);
        self.schedule_autosave(cx);
        let tokens = self.tokens;
        let status = self.status.clone();
        let engine = self.engine.clone();
        let dirty = self.buffer.as_ref().map(|b| b.dirty).unwrap_or(false);

        // ---- the source pane ------------------------------------------------
        let completions_open = self.completions_open;
        let palette_overlay = self.palette_overlay(window);
        let prompt_overlay = self.prompt_overlay(window);
        let theme_overlay = self.theme_overlay(window, cx);
        let symbols_overlay = self.symbols_overlay(window, cx);
        let words_overlay = self.words_overlay(window, cx);
        let context_overlay = self.context_overlay(cx);
        let project_overlay = self.project_overlay(window, cx);

        // The advance of the editor's own face at its own size: a monospace
        // font is only monospace at the metrics the shaper reports.
        {
            let font = gpui::font(MONO);
            let font_id = window.text_system().resolve_font(&font);
            if let Ok(advance) = window.text_system().advance(font_id, px(14.0), '0') {
                self.char_advance.set(f32::from(advance.width));
            }
        }

        let source = {
            self.refresh_folds();
            let count = self.visible.len();
            let list = uniform_list(
                "source",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                    this.scroll_view.set((range.start, range.len()));
                    let mut rows = Vec::with_capacity(range.len());
                    let Some(buffer) = this.buffer.as_ref() else {
                        return rows;
                    };
                    let selection = buffer.selection();
                    let cursor_line = buffer.cursor.line;
                    let caret_col = buffer.cursor.col;
                    for ix in range {
                        // `ix` is a visual row; the map says which line it is.
                        let real = this.visible.get(ix).copied().unwrap_or(0);
                        let line = buffer.line(real);
                        let ix = real;
                        // The selection's byte range on this row, if it touches it.
                        let row_selection = selection.and_then(|(start, end)| {
                            if ix < start.line || ix > end.line {
                                return None;
                            }
                            let from = if ix == start.line { start.col } else { 0 };
                            let to = if ix == end.line { end.col } else { line.len() };
                            (to > from).then_some((from, to))
                        });

                        let row = div()
                            .flex()
                            .flex_row()
                            .h(px(ROW_H))
                            .items_center()
                            .gap_3()
                            .pr_3()
                            // The caret's row reads as the active line; a glyph
                            // -level caret box is the next pass, once text
                            // metrics are wired through `TextSystem::advance`.
                            .when(ix == cursor_line, |row| row.bg(rgb(tokens.panel2)))
                            .child(
                                div()
                                    .w(px(GUTTER_W))
                                    .pl_3()
                                    .relative()
                                    .text_right()
                                    .text_size(px(11.5))
                                    .text_color(rgb(tokens.muted))
                                    .child(format!("{}", ix + 1))
                                    .child({
                                        let origin = this.text_origin.clone();
                                        canvas(
                                            move |bounds, _window, _cx| {
                                                origin.set(Some(f32::from(bounds.origin.x)));
                                            },
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .w(px(1.0))
                                        .h(px(1.0))
                                    }),
                            )
                            .child({
                                // Fold marker: only rows that open a region get
                                // one, so the gutter stays quiet elsewhere.
                                let fold_here = this
                                    .folds
                                    .iter()
                                    .find(|range| range.start_line == ix)
                                    .map(|range| (range.start_line, range.end_line));
                                let collapsed = fold_here.is_some() && this.folded.contains(&ix);
                                div()
                                    .w(px(12.0))
                                    .text_size(px(10.0))
                                    .text_color(rgb(tokens.muted))
                                    .child(match fold_here {
                                        Some(_) if collapsed => "\u{25b8}",
                                        Some(_) => "\u{25be}",
                                        None => "",
                                    })
                                    .when_some(fold_here, |marker, (start, _)| {
                                        marker.on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, _window, cx| {
                                                this.toggle_fold(start);
                                                cx.notify();
                                            }),
                                        )
                                    })
                            })
                            .children({
                                // A folded row says how much it swallowed; a
                                // marker with no count leaves the author guessing.
                                this.folds
                                    .iter()
                                    .find(|range| {
                                        range.start_line == ix && this.folded.contains(&ix)
                                    })
                                    .map(|range| {
                                        div()
                                            .px_2()
                                            .rounded_md()
                                            .bg(rgb(tokens.panel2))
                                            .text_size(px(10.5))
                                            .text_color(rgb(tokens.accent))
                                            .child(format!(
                                                "\u{22ef} {} lines",
                                                range.end_line - range.start_line
                                            ))
                                    })
                            });

                        // One child per coloured span, back to back: monospace
                        // means the runs join without drifting.
                        //
                        // The caret is drawn the same way — a 1.5 px bar spliced
                        // into the run at the caret's byte offset. Splitting the
                        // span instead of measuring text keeps the caret exact
                        // for any font, and costs one extra element on one row.
                        let mut spans = div()
                            .flex()
                            .flex_row()
                            .flex_1()
                            .relative()
                            .overflow_hidden();
                        // The text element reports its own origin: the gutter is
                        // 52 plus a gap, but the row may also be padded and the
                        // sidebar is not a width this file knows. Measure, do not
                        // assume -- a click 25 px off is three characters off.
                        spans = spans.child({
                            let origin = this.text_origin.clone();
                            canvas(
                                move |bounds, _window, _cx| {
                                    origin.set(Some(f32::from(bounds.origin.x)));
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(1.0))
                            .h(px(1.0))
                        });
                        let mut caret_drawn = false;
                        let is_caret_line = ix == cursor_line;
                        for span in highlight::spans(line) {
                            let color = match span.kind {
                                Kind::Text => tokens.text,
                                Kind::Command => this.theme.syntax.keyword,
                                Kind::Comment => this.theme.syntax.comment,
                                Kind::Math => this.theme.syntax.atom,
                            };
                            let (from, to) = (span.start, span.end);

                            // Cut the span at the selection edges, so the tint
                            // covers exactly the selected characters rather than
                            // the whole row.
                            let mut pieces: Vec<(usize, usize, bool)> = Vec::new();
                            match row_selection {
                                Some((sel_from, sel_to)) if sel_to > from && sel_from < to => {
                                    let cut = sel_from.clamp(from, to);
                                    let cut_end = sel_to.clamp(from, to);
                                    if cut > from {
                                        pieces.push((from, cut, false));
                                    }
                                    pieces.push((cut, cut_end, true));
                                    if cut_end < to {
                                        pieces.push((cut_end, to, false));
                                    }
                                }
                                _ => pieces.push((from, to, false)),
                            }

                            for (a, b, selected) in pieces {
                                if b <= a {
                                    continue;
                                }
                                let tint = move |element: gpui::Div| {
                                    if selected {
                                        element.bg(rgb(tokens.selection))
                                    } else {
                                        element
                                    }
                                };
                                if is_caret_line && !caret_drawn && caret_col >= a && caret_col <= b
                                {
                                    if caret_col > a {
                                        spans = spans
                                            .child(tint(source_text(&line[a..caret_col], color)));
                                    }
                                    spans = spans.child(caret_bar(tokens));
                                    if caret_col < b {
                                        spans = spans
                                            .child(tint(source_text(&line[caret_col..b], color)));
                                    }
                                    caret_drawn = true;
                                } else {
                                    spans = spans.child(tint(source_text(&line[a..b], color)));
                                }
                            }
                        }
                        if is_caret_line && !caret_drawn {
                            // An empty line, or a caret past the last span.
                            spans = spans.child(caret_bar(tokens));
                        } else if line.is_empty() {
                            spans = spans.child(div().h(px(ROW_H)).child(" "));
                        }
                        let row = row.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                                // A click log for the times a click does not land
                                // where the pointer is: the numbers say which
                                // half of it (row, origin or advance) is wrong.
                                if std::env::var_os("LATEXPAD_CLICKLOG").is_some() {
                                    eprintln!(
                                        "CLICK row={ix} x={} y={} origin={:?} advance={}",
                                        f32::from(event.position.x),
                                        f32::from(event.position.y),
                                        this.text_origin.get(),
                                        this.char_advance.get()
                                    );
                                }
                                this.place_caret(ix, f32::from(event.position.x), cx);
                            }),
                        );
                        rows.push(row.child(spans));
                    }
                    rows
                }),
            )
            .track_scroll(self.source_scroll.clone())
            .flex_1();

            div()
                .flex()
                .flex_col()
                .flex_1()
                .overflow_hidden()
                // First child of the column, so its bounds are the column's
                // *top*. A zero-height canvas placed last reports the bottom of
                // the column, which is what put the completion popup a
                // screenful low.
                .child({
                    let sink = self.source_bounds.clone();
                    canvas(
                        move |bounds, _window, _cx| {
                            *sink.borrow_mut() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .h(px(0.0))
                })
                .child({
                    // The tab strip: a chip per open document, 32 px tall with
                    // the top corners rounded, the active one taking the editor's
                    // own background so it reads as attached to it.
                    let active_path = self.buffer.as_ref().map(|buffer| buffer.path.clone());
                    let mut strip = div()
                        .flex()
                        .flex_row()
                        .items_end()
                        .gap(px(2.0))
                        .h(px(32.0))
                        .bg(rgb(tokens.panel))
                        .border_b_1()
                        .border_color(rgb(tokens.border));

                    for (index, path) in self.tabs.iter().enumerate() {
                        let target = path.clone();
                        let active = active_path.as_deref() == Some(path.as_path());
                        let dirty = if active {
                            dirty
                        } else {
                            self.parked
                                .get(path)
                                .map(|buffer| buffer.dirty)
                                .unwrap_or(false)
                        };
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "document".to_string());
                        strip = strip.child(
                            div()
                                .h(px(32.0))
                                .w(px(150.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .px(px(10.0))
                                .rounded_t(px(8.0))
                                .border_1()
                                .border_b_0()
                                .border_color(rgb(tokens.border))
                                .bg(rgb(if active { tokens.bg } else { tokens.panel2 }))
                                .text_size(px(12.5))
                                .text_color(rgb(if active { tokens.text } else { tokens.muted }))
                                .child(div().flex_1().truncate().child(name))
                                .when(dirty, |tab| {
                                    tab.child(
                                        div().size(px(6.0)).rounded_full().bg(rgb(tokens.accent)),
                                    )
                                })
                                .child(
                                    div()
                                        .px(px(2.0))
                                        .rounded(px(4.0))
                                        .text_size(px(14.0))
                                        .text_color(rgb(tokens.muted))
                                        .hover(|close| {
                                            close
                                                .bg(rgb(tokens.panel2))
                                                .text_color(rgb(tokens.text))
                                        })
                                        .child("×")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _event, _window, cx| {
                                                cx.stop_propagation();
                                                this.close_tab(index, cx);
                                            }),
                                        ),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener({
                                        let target = target.clone();
                                        move |this, _event, _window, cx| {
                                            this.activate_tab(&target, cx);
                                        }
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener({
                                        let target = target.clone();
                                        move |this, event, _window, cx| {
                                            let path = target.clone();
                                            let items = vec![
                                                ("Close", ContextAction::CloseTab(index)),
                                                (
                                                    "Close Others",
                                                    ContextAction::CloseOtherTabs(index),
                                                ),
                                                (
                                                    "Copy Path",
                                                    ContextAction::CopyPath(path.clone()),
                                                ),
                                                ("Reveal in Files", ContextAction::Reveal(path)),
                                            ];
                                            this.open_context_menu(event, items, cx);
                                        }
                                    }),
                                ),
                        );
                    }
                    strip
                })
                .child(if self.split {
                    // The lists are direct flex children: wrapping them in a div
                    // with `h_full` makes their height circular and they resolve
                    // to zero, which paints an empty editor.
                    let second = self.split_pane(cx);
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .overflow_hidden()
                        .child(list)
                        .child(div().w(px(1.0)).bg(rgb(tokens.border)))
                        .child(second)
                        .into_any_element()
                } else {
                    // The list and its scrollbar share a relative box, so the
                    // bar can float over the right edge of the text.
                    let height = self.editor_box.clone();
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .overflow_hidden()
                        // Behind the list: reports the viewport height without
                        // taking a single click away from the text.
                        .child(
                            canvas(
                                move |bounds, _window, _cx| {
                                    height.set(Some((
                                        f32::from(bounds.origin.y),
                                        f32::from(bounds.size.height),
                                    )));
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                        .child(list)
                        .children(self.scrollbar(cx))
                        .into_any_element()
                })
                .when(
                    self.problems_open && !self.problems.problems.is_empty(),
                    |column| column.child(self.problems_strip(cx)),
                )
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(tokens.bg))
            .text_color(rgb(tokens.text))
            .text_size(px(13.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key(event, window, cx);
                cx.notify();
            }))
            // The divider is dragged from anywhere on the window, because the
            // pointer leaves a 3 px strip immediately.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                if this.scroll_drag.is_some() {
                    this.scroll_to_pointer(f32::from(event.position.y), cx);
                    cx.notify();
                    return;
                }
                let Some((start_x, start_w)) = this.divider_drag else {
                    return;
                };
                let dx = f32::from(event.position.x) - start_x;
                let delta = if this.preview_side == Side::Right {
                    -dx
                } else {
                    dx
                };
                this.preview_width = (start_w + delta).clamp(MIN_PREVIEW_W, 1200.0);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    let was_scrolling = this.scroll_drag.take().is_some();
                    if this.divider_drag.take().is_some() {
                        this.persist();
                    }
                    if was_scrolling {
                        cx.notify();
                    }
                }),
            )
            // Title bar: the title centred and the window controls at the right,
            // exactly as the webview build has it. The menus live in the bar
            // below, because that is where the webview puts them.
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h(px(TITLEBAR_H))
                    .items_center()
                    .justify_center()
                    .relative()
                    .bg(rgb(tokens.panel))
                    .border_b_1()
                    .border_color(rgb(tokens.border))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgb(tokens.muted))
                            .child("latexpad"),
                    )
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .h(px(TITLEBAR_H))
                            .flex()
                            .flex_row()
                            .child(window_button(
                                "min",
                                "icons/minimise.svg",
                                false,
                                tokens,
                                cx,
                            ))
                            .child(window_button(
                                "max",
                                "icons/maximise.svg",
                                false,
                                tokens,
                                cx,
                            ))
                            .child(window_button("close", "icons/close.svg", true, tokens, cx)),
                    ),
            )
            // Toolbar: menus on the left, Compile on the right, as in the
            // webview's `.topbar`.
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px(px(10.0))
                    .py(px(8.0))
                    .bg(rgb(tokens.panel))
                    .border_b_1()
                    .border_color(rgb(tokens.border))
                    .children(self.menu_titles(cx))
                    .child(div().flex_1())
                    .child(compile_button(tokens, cx)),
            )
            .children(self.menu_dropdown(cx))
            .child({
                // The body row, in the order the layout asks for: the sidebar
                // (with its rail) and the preview can each sit on either side.
                let mut row = div().flex().flex_row().flex_1().overflow_hidden();
                let sidebar_open = self.sidebar_open;

                if self.sidebar_side == Side::Left {
                    row = row.child(self.rail(cx));
                    if sidebar_open {
                        row = row.child(self.sidebar(cx));
                    }
                }
                if self.preview_side == Side::Left {
                    row = row.child(self.preview(window, cx)).child(self.divider(cx));
                }
                row = row.child(source);
                if self.preview_side == Side::Right {
                    row = row.child(self.divider(cx)).child(self.preview(window, cx));
                }
                if self.sidebar_side == Side::Right {
                    if sidebar_open {
                        row = row.child(self.sidebar(cx));
                    }
                    row = row.child(self.rail(cx));
                }
                row
            })
            // Status bar: the message on the left; the compile and grammar chips,
            // the engine and the cursor on the right — the webview's order.
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .bg(rgb(tokens.panel))
                    .border_t_1()
                    .border_color(rgb(tokens.border))
                    .text_size(px(12.0))
                    .text_color(rgb(tokens.text))
                    .child(div().truncate().child(status))
                    .child(div().flex_1())
                    .child(status_chip(
                        tokens,
                        "compile-chip",
                        if self.problems.problems.is_empty() {
                            tokens.muted
                        } else {
                            tokens.error
                        },
                        &compile_log::describe(&self.problems),
                        self.problems.problems.len(),
                        cx,
                    ))
                    .child(status_chip(
                        tokens,
                        "grammar-chip",
                        if self.lint_diagnostics.is_empty() {
                            tokens.muted
                        } else {
                            tokens.warn
                        },
                        &if self.lint_diagnostics.len() == 1 {
                            "1 suggestion".to_string()
                        } else {
                            format!("{} suggestions", self.lint_diagnostics.len())
                        },
                        self.lint_diagnostics.len(),
                        cx,
                    ))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(tokens.muted))
                            .child(engine),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(tokens.muted))
                            .child(format!("Ln {}", self.cursor_line() + 1)),
                    ),
            )
            // Overlays last: `deferred` paints them after their ancestors, so
            // where they sit in the tree does not matter — only that they are
            // in it.
            .when(completions_open, |root| {
                root.child(self.completion_popup(window))
            })
            .when(self.palette_open, |root| root.child(palette_overlay))
            .when(self.prompt.is_some(), |root| root.child(prompt_overlay))
            .when(self.theme_picker, |root| root.child(theme_overlay))
            .when(self.symbols_open, |root| root.child(symbols_overlay))
            .when(self.words_open, |root| root.child(words_overlay))
            .when_some(context_overlay, |root, menu| root.child(menu))
            .when(self.project_sheet, |root| root.child(project_overlay))
            .when(self.table_wizard.is_some(), |root| {
                root.child(self.table_overlay(window, cx))
            })
            // A drop anywhere in the window -- the compositor delivers it to
            // whatever is under the pointer, and the root covers all of it.
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.handle_dropped_paths(paths.paths(), cx);
                cx.notify();
            }))
    }
}

impl Latexpad {
    fn cursor_line(&self) -> usize {
        self.buffer.as_ref().map(|b| b.cursor.line).unwrap_or(0)
    }

    #[allow(dead_code)] // the status bar shows the line only; kept for the caret work
    fn cursor_col(&self) -> usize {
        self.buffer.as_ref().map(|b| b.caret_chars()).unwrap_or(0)
    }

    fn open_palette(&mut self, cx: &mut Context<Self>) {
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_active = 0;
        self.palette_ranked = palette::rank("", palette::commands());
        cx.notify();
    }

    fn refresh_palette(&mut self) {
        self.palette_ranked = palette::rank(&self.palette_query, palette::commands());
        self.palette_active = 0;
    }

    /// Forward search: put a box on the page where the caret's line was set.
    ///
    /// SyncTeX records a box's `y` as its baseline, so the rectangle starts a
    /// height above it. The page is scrolled into view with the list's own
    /// reveal, which is why the preview is a list and not a stack of divs.
    fn locate_in_pdf(&mut self, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let path = buffer.path.clone();
        let line = (buffer.cursor.line + 1) as u32;
        let Some(index) = self.synctex.as_ref() else {
            self.status = SharedString::from("No SyncTeX index yet — compile first");
            cx.notify();
            return;
        };
        let Some(hit) = synctex_view::forward_box(index, &path, line) else {
            self.status = SharedString::from(format!("Nothing on the page for line {line}"));
            cx.notify();
            return;
        };
        let page = (hit.page as usize).saturating_sub(1);
        let marker = (
            page,
            (
                hit.x as f32,
                (hit.y - hit.height) as f32,
                hit.width.max(8.0) as f32,
                hit.height.max(6.0) as f32,
            ),
        );
        self.sync_marker = Some(marker);
        self.page_list.scroll_to_reveal_item(page);
        self.status = SharedString::from(format!("Page {} · line {line}", hit.page));
        cx.notify();
    }

    /// Turn a click on the page into a caret in the source.
    ///
    /// `local` is the click in the page bitmap, `shown` the bitmap's size on
    /// screen and `page` its size in points. All the arithmetic lives in
    /// `synctex_view`, so this only has to decide what to do with the answer.
    fn jump_to_source(
        &mut self,
        page_index: usize,
        local: (f32, f32),
        shown: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        if self.synctex.is_none() {
            self.status = SharedString::from("No SyncTeX index yet — compile first");
            cx.notify();
            return;
        }
        let Some(page) = self.pages.get(page_index) else {
            return;
        };
        let page_number = page.index as u32;
        let page_pt = page.size;

        // Scoped so the borrow of `self.synctex` ends before anything mutates.
        let hit = {
            let Some(index) = self.synctex.as_ref() else {
                return;
            };
            synctex_view::reverse_at(index, page_number, local.0, local.1, shown, page_pt)
        };

        let Some(hit) = hit else {
            self.status = SharedString::from("Nothing in the source at that spot");
            cx.notify();
            return;
        };

        let target = std::path::PathBuf::from(&hit.file);
        let current = self.buffer.as_ref().map(|buffer| buffer.path.clone());
        if current.as_ref() != Some(&target) && target.is_file() {
            self.open_document(target, cx);
        }
        let line = (hit.line as usize).saturating_sub(1);
        if let Some(buffer) = self.buffer.as_mut() {
            let line = line.min(buffer.line_count().saturating_sub(1));
            let column = hit
                .column
                .map(|column| column.saturating_sub(1) as usize)
                .unwrap_or(0);
            buffer.move_to(editor::Point::new(line, column), false);
        }
        self.follow_cursor();
        self.refresh_completions();
        self.status = SharedString::from(format!("Jumped to line {}", hit.line));
        cx.notify();
    }

    /// Put the caret on a one-based line and scroll it into view.
    fn jump_to_line(&mut self, line: usize) {
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        let line = line
            .saturating_sub(1)
            .min(buffer.line_count().saturating_sub(1));
        buffer.move_to(editor::Point::new(line, 0), false);
        self.follow_cursor();
    }

    /// Insert a template at the caret, leaving the caret on the first `{}` so it
    /// is ready to type into — a skeleton whose only empty slot is already
    /// behind the caret is a skeleton the author has to hunt through.
    fn insert_template(&mut self, template: &str) {
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        buffer.insert_block(template);
        if let Some(slot) = template.find("{}") {
            let caret = buffer.cursor;
            let offset = template[..slot].len();
            // Templates are inserted in one go, so the caret is at the end of
            // what was inserted; walk back to the first slot.
            let total = template.len();
            let back = total - offset;
            let mut line = caret.line;
            let mut col = caret.col;
            for _ in 0..back {
                if col == 0 {
                    if line == 0 {
                        break;
                    }
                    line -= 1;
                    col = buffer.line(line).len();
                } else {
                    let text = buffer.line(line);
                    col = text[..col]
                        .char_indices()
                        .last()
                        .map(|(offset, _)| offset)
                        .unwrap_or(0);
                }
            }
            buffer.move_to(editor::Point::new(line, col), false);
        }
    }

    /// Create an empty document beside the current one and open it.
    ///
    /// A file, not a scratch buffer: every write path in this app takes a path,
    /// and an unsaved buffer would need a save dialog this frontend does not
    /// have yet. The name is picked so an existing file is never overwritten.
    fn new_document(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.status = SharedString::from("Open a project first");
            cx.notify();
            return;
        };
        let mut index = 1;
        let path = loop {
            let candidate = root.join(format!("untitled-{index}.tex"));
            if !candidate.exists() {
                break candidate;
            }
            index += 1;
        };
        let body = "\\documentclass{article}\n\n\\begin{document}\n\n\\end{document}\n";
        if let Err(error) = std::fs::write(&path, body) {
            self.status = SharedString::from(format!(
                "Could not create {name}: {error}",
                name = path.display()
            ));
            cx.notify();
            return;
        }
        self.open_document(path, cx);
        // The tree is a scan of disk, so a new file only appears in it after a
        // rescan; the file list is what tells the author it exists.
        if let Some(root) = self.root.clone() {
            self.entries = tree::scan(&root);
        }
        cx.notify();
    }

    /// Put the caret where the pointer asked for it.
    ///
    /// The pane reports its own origin, the row comes from the click's line,
    /// and the column from the monospace advance — the same constants the
    /// completion popup uses, so a click and a popup agree about where a
    /// character is.
    fn place_caret(&mut self, line: usize, window_x: f32, cx: &mut Context<Self>) {
        let text_origin_x = self
            .text_origin
            .get()
            .or_else(|| {
                self.source_bounds
                    .borrow()
                    .map(|bounds| f32::from(bounds.origin.x))
            })
            .unwrap_or(0.0);
        let advance = self.char_advance.get().max(1.0);
        let text_origin = text_origin_x;
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        let line = line.min(buffer.line_count().saturating_sub(1));
        // Clamp to a character boundary: `move_to` takes bytes, and a click
        // between characters must not land inside one.
        let text = buffer.line(line);
        let column = column_at(window_x, text_origin, advance, text.chars().count());
        let mut byte = 0;
        for (seen, (offset, _)) in text.char_indices().enumerate() {
            if seen == column {
                byte = offset;
                break;
            }
            byte = offset;
        }
        if column >= text.chars().count() {
            byte = text.len();
        }
        buffer.move_to(editor::Point::new(line, byte), false);
        self.follow_cursor();
        self.refresh_completions();
        cx.notify();
    }

    /// Save the buffer a moment after typing stops, if the author asked for it.
    ///
    /// Off by default: an editor that writes to disk without being told is a
    /// surprise, and in LaTeX a half-typed environment is a broken compile. When
    /// it is on, it fires once per burst of typing, not once per keystroke.
    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if !self.autosave {
            return;
        }
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        if !buffer.dirty || buffer.revision == self.autosave_revision {
            return;
        }
        let revision = buffer.revision;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                let still = this.buffer.as_ref().map(|buffer| buffer.revision) == Some(revision);
                if still {
                    let Some(buffer) = this.buffer.as_mut() else {
                        return;
                    };
                    if buffer.dirty {
                        match buffer.save() {
                            Ok(()) => {
                                this.autosave_revision = revision;
                                this.status = SharedString::from("Autosaved");
                            }
                            Err(error) => {
                                this.status =
                                    SharedString::from(format!("Autosave failed: {error}"))
                            }
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Lint the buffer when it has been still for a moment.
    ///
    /// Harper walks the whole document and takes tens of milliseconds on a long
    /// one, so it runs on the background executor, and only after the text stops
    /// changing: linting every keystroke would burn a core to underline a word
    /// the author is still typing.
    fn schedule_lint(&mut self, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        if buffer.revision == self.lint_revision {
            return;
        }
        let revision = buffer.revision;
        let file = buffer.path.to_string_lossy().into_owned();
        let text = buffer.text();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(700))
                .await;
            let diagnostics = cx
                .background_executor()
                .spawn(async move { latexpad_core::latex_lint::lint_latex(&text) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // A newer edit may have landed while the linter ran; its results
                // describe text that no longer exists, so they are dropped.
                if this.buffer.as_ref().map(|buffer| buffer.revision) == Some(revision) {
                    this.lint_rows = lint_view::rows(&diagnostics, &file, 200);
                    this.lint_diagnostics = diagnostics;
                    this.lint_revision = revision;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Write the buffer to a path the author names.
    ///
    /// A bare name lands beside the current document, which is what someone
    /// typing "chapter2.tex" means; anything with a separator is taken as given,
    /// relative to the project root.
    fn save_as(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let base = buffer
            .path
            .parent()
            .map(|parent| parent.to_path_buf())
            .or_else(|| self.root.clone());
        let Some(base) = base else {
            self.status = SharedString::from("Save as: no project open");
            cx.notify();
            return;
        };
        let mut path = base.join(name);
        if path.extension().is_none() {
            path.set_extension("tex");
        }
        let text = buffer.text();
        match std::fs::write(&path, text) {
            Ok(()) => {
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.open_document(path, cx);
                self.status = SharedString::from(format!("Saved as {label}"));
            }
            Err(error) => self.status = SharedString::from(format!("Save as failed: {error}")),
        }
        cx.notify();
    }

    /// Copy the compiled PDF somewhere the author can keep it.
    fn export_pdf(&mut self, cx: &mut Context<Self>) {
        let Some(pdf) = self.pdf_path.clone() else {
            self.status = SharedString::from("Nothing to export — compile first");
            cx.notify();
            return;
        };
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let mut target = buffer.path.clone();
        target.set_extension("pdf");
        match std::fs::copy(&pdf, &target) {
            Ok(bytes) => {
                self.status = SharedString::from(format!(
                    "Exported {} ({bytes} bytes)",
                    target
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ))
            }
            Err(error) => self.status = SharedString::from(format!("Export failed: {error}")),
        }
        cx.notify();
    }

    /// Export the project as a zip Overleaf or arXiv will accept.
    ///
    /// The writer lives in `core::export` and already drops dot-entries,
    /// LaTeX auxiliaries and this app's own PDF, so this only has to name a
    /// destination and say what happened.
    fn export_project_zip(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else {
            self.status = SharedString::from("Open a folder first");
            cx.notify();
            return;
        };
        // A bare name lands beside the project, not inside it: an archive that
        // contains the previous archive grows every time it is written.
        let mut dest = PathBuf::from(name);
        if !dest.is_absolute() {
            if dest.components().count() == 1 {
                let parent = root
                    .parent()
                    .map(|parent| parent.to_path_buf())
                    .unwrap_or_else(|| root.clone());
                dest = parent.join(dest);
            } else {
                dest = root.join(dest);
            }
        }
        if dest.extension().is_none() {
            dest.set_extension("zip");
        }
        let main_stem = self.main_document.as_ref().and_then(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        });
        match latexpad_core::export::export_zip(
            &root,
            &dest,
            &latexpad_core::export::ExportOptions { main_stem },
        ) {
            Ok(report) => {
                self.status = SharedString::from(format!(
                    "Exported {} files ({} KiB) to {}",
                    report.files,
                    report.bytes.div_ceil(1024),
                    dest.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ));
            }
            Err(error) => self.status = SharedString::from(format!("Export failed: {error}")),
        }
        cx.notify();
    }

    /// Send the compiled PDF to the default printer.
    fn print_pdf(&mut self, cx: &mut Context<Self>) {
        let Some(pdf) = self.pdf_path.clone() else {
            self.status = SharedString::from("Nothing to print — compile first");
            cx.notify();
            return;
        };
        // `lp` hands the file to CUPS without a dialog; that is the honest
        // behaviour for a command called Print, and it leaves a real job the
        // author can cancel with the usual tools.
        match std::process::Command::new("lp").arg(&pdf).output() {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
                self.status = SharedString::from(if text.is_empty() {
                    "Sent to the printer".to_string()
                } else {
                    text
                });
            }
            Ok(output) => {
                let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
                self.status = SharedString::from(format!("Print failed: {error}"));
            }
            Err(error) => self.status = SharedString::from(format!("Print failed: {error}")),
        }
        cx.notify();
    }

    /// Open the prompt bar.
    fn open_prompt(&mut self, kind: PromptKind, cx: &mut Context<Self>) {
        self.open_prompt_with(kind, String::new(), cx);
    }

    /// Open the prompt bar with a starting value, for commands that have an
    /// obvious default — an export named after the project, a save-as named
    /// after the document.
    fn open_prompt_with(&mut self, kind: PromptKind, value: String, cx: &mut Context<Self>) {
        let mut prompt = Prompt::new(kind);
        prompt.value = value;
        self.prompt = Some(prompt);
        self.completions_open = false;
        self.palette_open = false;
        cx.notify();
    }

    /// Recompute a find prompt's matches from the current buffer.
    ///
    /// Case-insensitive: an author looking for "Section" is not asking about
    /// capitalisation, and a case-sensitive default finds nothing often enough
    /// to feel broken.
    fn refresh_prompt_matches(&mut self) {
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        if prompt.kind != PromptKind::Find {
            return;
        }
        prompt.matches.clear();
        prompt.active = 0;
        if prompt.value.is_empty() {
            return;
        }
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        let needle = prompt.value.to_lowercase();
        for line in 0..buffer.line_count() {
            let text = buffer.line(line);
            let lower = text.to_lowercase();
            let mut offset = 0;
            while let Some(found) = lower[offset..].find(&needle) {
                let start = offset + found;
                let end = start + needle.len();
                // Byte offsets become character columns so the caret lands
                // where the reader sees the word, not where the bytes are.
                let start_col = text[..start].chars().count();
                let end_col = text[..end].chars().count();
                prompt.matches.push((line, start_col, end_col));
                offset = end.max(offset + 1);
                if offset >= lower.len() {
                    break;
                }
            }
        }
    }

    /// Select the prompt's current match and scroll to it.
    fn apply_prompt_match(&mut self) {
        let Some(prompt) = self.prompt.as_ref() else {
            return;
        };
        let Some(&(line, start, end)) = prompt.matches.get(prompt.active) else {
            return;
        };
        if let Some(buffer) = self.buffer.as_mut() {
            buffer.select_range(line, start, end);
        }
        self.follow_cursor();
    }

    /// Enter in the prompt bar.
    fn commit_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.clone() else {
            return;
        };
        match prompt.kind {
            PromptKind::GotoLine => {
                if let Ok(line) = prompt.value.trim().parse::<usize>() {
                    self.jump_to_line(line);
                }
                self.prompt = None;
            }
            PromptKind::OpenPath | PromptKind::OpenProject => {
                let trimmed = prompt.value.trim().to_string();
                self.prompt = None;
                if trimmed.is_empty() {
                    self.status = SharedString::from("Nothing to open");
                } else {
                    // A bare name is relative to the current document, a path
                    // with a separator is relative to the project, and an
                    // absolute path is itself — the order a user expects.
                    let mut path = std::path::PathBuf::from(&trimmed);
                    if !path.is_absolute() {
                        let base = self
                            .buffer
                            .as_ref()
                            .and_then(|buffer| {
                                buffer.path.parent().map(|parent| parent.to_path_buf())
                            })
                            .or_else(|| self.root.clone());
                        if let Some(base) = base {
                            let beside = base.join(&path);
                            if beside.exists() || prompt.kind == PromptKind::OpenPath {
                                path = beside;
                            } else if let Some(root) = self.root.clone() {
                                path = root.join(&path);
                            }
                        }
                    }
                    if prompt.kind == PromptKind::OpenProject {
                        if path.is_dir() {
                            self.open_project(path, cx);
                        } else {
                            self.status =
                                SharedString::from(format!("Not a folder: {}", path.display()));
                        }
                    } else if path.is_file() {
                        self.open_document(path, cx);
                    } else {
                        self.status =
                            SharedString::from(format!("No such file: {}", path.display()));
                    }
                }
                cx.notify();
            }
            PromptKind::SaveAs => {
                let trimmed = prompt.value.trim().to_string();
                self.prompt = None;
                if trimmed.is_empty() {
                    self.status = SharedString::from("Save as: no name given");
                } else {
                    self.save_as(&trimmed, cx);
                }
            }
            PromptKind::ExportZip => {
                let trimmed = prompt.value.trim().to_string();
                self.prompt = None;
                if trimmed.is_empty() {
                    self.status = SharedString::from("Export: no name given");
                } else {
                    self.export_project_zip(&trimmed, cx);
                }
            }
            PromptKind::Find => {
                if !prompt.matches.is_empty() {
                    // Enter steps to the next match, which is what a find bar
                    // does when the current one is already selected.
                    let next = (prompt.active + 1) % prompt.matches.len();
                    if let Some(prompt) = self.prompt.as_mut() {
                        prompt.active = next;
                    }
                    self.apply_prompt_match();
                }
            }
        }
        cx.notify();
    }

    /// Feed a key to the prompt bar. Returns true when it was consumed.
    fn prompt_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(prompt) = self.prompt.as_ref() else {
            return false;
        };
        let kind = prompt.kind;
        let key = event.keystroke.key.as_str();

        if key == "escape" {
            self.prompt = None;
            cx.notify();
            return true;
        }
        if key == "enter" {
            self.commit_prompt(cx);
            return true;
        }
        // Tab and the arrows step through matches without leaving the bar.
        if kind == PromptKind::Find && matches!(key, "tab" | "down") {
            if let Some(prompt) = self.prompt.as_mut() {
                if !prompt.matches.is_empty() {
                    prompt.active = (prompt.active + 1) % prompt.matches.len();
                }
            }
            self.apply_prompt_match();
            cx.notify();
            return true;
        }
        if key == "backspace" {
            if let Some(prompt) = self.prompt.as_mut() {
                prompt.value.pop();
            }
            self.refresh_prompt_matches();
            self.apply_prompt_match();
            cx.notify();
            return true;
        }
        if key == "space" {
            if let Some(prompt) = self.prompt.as_mut() {
                if matches!(
                    kind,
                    PromptKind::Find
                        | PromptKind::SaveAs
                        | PromptKind::OpenPath
                        | PromptKind::OpenProject
                ) {
                    prompt.value.push(' ');
                }
            }
            self.refresh_prompt_matches();
            cx.notify();
            return true;
        }
        if let Some(character) = event.keystroke.key_char.as_ref() {
            if !event.keystroke.modifiers.control && character.chars().all(|c| !c.is_control()) {
                if let Some(prompt) = self.prompt.as_mut() {
                    match kind {
                        PromptKind::GotoLine => {
                            if character.chars().all(|c| c.is_ascii_digit()) {
                                prompt.value.push_str(character);
                            }
                        }
                        PromptKind::Find
                        | PromptKind::SaveAs
                        | PromptKind::ExportZip
                        | PromptKind::OpenPath
                        | PromptKind::OpenProject => prompt.value.push_str(character),
                    }
                }
                self.refresh_prompt_matches();
                self.apply_prompt_match();
                cx.notify();
                return true;
            }
        }
        // Everything else is swallowed: a find bar that types into the document
        // behind it is a find bar that corrupts the document.
        true
    }

    /// Collapse or expand the region that starts on `line`.
    fn toggle_fold(&mut self, line: usize) {
        if !self.folded.remove(&line) {
            self.folded.insert(line);
        }
        // The map is derived, so it is rebuilt rather than patched.
        self.visible.clear();
        self.refresh_folds();
    }

    /// Recompute folds and the visual-row map when the text changed.
    ///
    /// The editor is a fixed-height list, so a collapsed region cannot be hidden
    /// by a layout trick — the list has to be told a smaller count and a mapping
    /// from what it draws to which line that is.
    fn refresh_folds(&mut self) {
        let Some(buffer) = self.buffer.as_ref() else {
            self.visible.clear();
            return;
        };
        if buffer.revision == self.fold_revision && !self.visible.is_empty() {
            return;
        }
        let lines: Vec<String> = (0..buffer.line_count())
            .map(|line| buffer.line(line).to_string())
            .collect();
        self.folds = fold::compute(&lines);
        // A fold whose start line no longer exists is dropped rather than
        // applied to whatever line now holds that index.
        let starts: std::collections::BTreeSet<usize> =
            self.folds.iter().map(|range| range.start_line).collect();
        self.folded.retain(|line| starts.contains(line));

        let mut visible = Vec::with_capacity(lines.len());
        let mut line = 0;
        while line < lines.len() {
            visible.push(line);
            match self
                .folds
                .iter()
                .find(|range| range.start_line == line && self.folded.contains(&line))
            {
                Some(range) => line = range.end_line + 1,
                None => line += 1,
            }
        }
        self.visible = visible;
        self.fold_revision = buffer.revision;
    }

    /// Recount the document if it changed since the last count.
    fn refresh_stats(&mut self) {
        let Some(buffer) = self.buffer.as_ref() else {
            return;
        };
        if buffer.revision == self.stats_revision {
            return;
        }
        self.stats = wordstats::document(&buffer.text());
        self.stats_revision = buffer.revision;
    }

    /// Copy the live state into `settings` and write it.
    ///
    /// One writer for all of it: a per-field save would produce four writes for
    /// one user gesture, and the last one would still have to be correct.
    /// Record the window's size for the next run, if it changed.
    fn remember_window(&mut self, window: &Window) {
        let bounds = window.window_bounds();
        self.window_mode = Some(bounds);
        let (width, height) = match bounds {
            WindowBounds::Windowed(bounds) => {
                (f32::from(bounds.size.width), f32::from(bounds.size.height))
            }
            WindowBounds::Maximized(bounds) => {
                (f32::from(bounds.size.width), f32::from(bounds.size.height))
            }
            WindowBounds::Fullscreen(bounds) => {
                (f32::from(bounds.size.width), f32::from(bounds.size.height))
            }
        };
        if (width - self.saved_window.0).abs() < 1.0 && (height - self.saved_window.1).abs() < 1.0 {
            return;
        }
        self.saved_window = (width, height);
        self.persist();
    }

    fn persist(&mut self) {
        self.settings.theme = self.theme.id.to_string();
        self.settings.zoom = self.zoom;
        self.settings.sidebar_open = self.sidebar_open;
        self.settings.sidebar_pane = match self.sidebar_pane {
            SidebarPane::Files => "files",
            SidebarPane::Outline => "outline",
            SidebarPane::Search => "search",
            SidebarPane::Lint => "lint",
        }
        .to_string();
        self.settings.split = self.split;
        self.settings.autosave = self.autosave;
        self.settings.sidebar_side = self.sidebar_side.as_setting().to_string();
        self.settings.preview_side = self.preview_side.as_setting().to_string();
        self.settings.preview_width = self.preview_width;
        self.settings.window_width = self.saved_window.0;
        self.settings.window_height = self.saved_window.1;
        self.settings.window_maximised = matches!(
            self.window_mode,
            Some(WindowBounds::Maximized(_)) | Some(WindowBounds::Fullscreen(_))
        );
        self.settings.open_documents = self
            .open_documents
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        self.settings.active_document = self
            .buffer
            .as_ref()
            .map(|buffer| buffer.path.to_string_lossy().into_owned());

        if let Some(path) = settings::Settings::path() {
            // A failed save is worth saying out loud once, in the status bar: it
            // means the next run will not remember this, and silence would hide
            // a read-only config directory.
            if let Err(error) = self.settings.save(&path) {
                self.status = SharedString::from(format!("Could not save settings: {error}"));
            }
        }
    }

    /// Run one command by id. The ids are the contract between `palette.rs` and
    /// this dispatch — a command that is listed but not handled here says so in
    /// the status bar rather than failing silently.
    fn run_command(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            "compile" => self.compile(cx),
            "save" => self.save(cx),
            "sidebar.toggle" => {
                self.sidebar_open = !self.sidebar_open;
                self.persist();
                cx.notify();
            }
            "fold.all" => {
                self.refresh_folds();
                self.folded = self.folds.iter().map(|range| range.start_line).collect();
                self.visible.clear();
                self.refresh_folds();
                cx.notify();
            }
            "fold.none" => {
                self.folded.clear();
                self.visible.clear();
                self.refresh_folds();
                cx.notify();
            }
            // The menu says "editor.split"; both ids mean the same toggle.
            "editor.split" | "split.toggle" => {
                self.split = !self.split;
                if self.split && self.split_document.is_none() {
                    // Open on a different document: two views of the same text
                    // is what a diff tool does, not what a split editor is for.
                    let active = self.buffer.as_ref().map(|buffer| buffer.path.clone());
                    self.split_document = self
                        .tabs
                        .iter()
                        .find(|tab| Some(*tab) != active.as_ref())
                        .cloned();
                }
                self.persist();
                cx.notify();
            }
            "search.project" => {
                self.sidebar_open = true;
                self.sidebar_pane = SidebarPane::Search;
                cx.notify();
            }
            "theme.next" => self.cycle_theme(cx),
            // Not in the palette: `run_command` is also how the probe returns
            // the app to the palette it started in. `theme:<id>` carries the id.
            other if other.starts_with("theme:") => {
                let id = other.trim_start_matches("theme:");
                if theme::THEMES.iter().any(|candidate| candidate.id == id) {
                    self.theme = theme::by_id(id);
                    self.tokens = theme::apply_system_accent(self.theme, None);
                    self.persist();
                    cx.notify();
                }
            }
            "zoom.in" => {
                self.zoom = (self.zoom * 1.1).min(4.0);
                self.persist();
                self.schedule_preview(cx);
                cx.notify();
            }
            "zoom.out" => {
                self.zoom = (self.zoom / 1.1).max(0.25);
                self.persist();
                self.schedule_preview(cx);
                cx.notify();
            }
            "zoom.fit_width" => {
                self.zoom = 1.0;
                self.persist();
                self.schedule_preview(cx);
                cx.notify();
            }
            "format.bold" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.wrap("\\textbf{", "}");
                }
                cx.notify();
            }
            "format.italic" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.wrap("\\textit{", "}");
                }
                cx.notify();
            }
            "edit.comment" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.toggle_comment();
                }
                cx.notify();
            }
            "list.bullet" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.wrap_in_list("itemize");
                }
                cx.notify();
            }
            "list.numbered" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.wrap_in_list("enumerate");
                }
                cx.notify();
            }
            "insert.figure" => {
                self.insert_template(
                    "\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{\n  \\caption{}\n  \\label{fig:}\n\\end{figure}\n",
                );
                cx.notify();
            }
            "insert.table" => {
                // The wizard rather than a fixed skeleton: rows, columns and
                // caption are the three things an author always edits anyway.
                self.table_wizard = Some(TableWizard::new());
                cx.notify();
            }
            "word.count" => {
                self.words_open = true;
                cx.notify();
            }
            "insert.symbol" => {
                self.symbols_open = true;
                cx.notify();
            }
            "insert.citation" => {
                self.insert_template("\\cite{}");
                cx.notify();
            }
            "doc.open" => self.open_prompt(PromptKind::OpenPath, cx),
            "project.open" => self.open_prompt(PromptKind::OpenProject, cx),
            "project.settings" => {
                self.project_sheet = true;
                cx.notify();
            }
            "view.sidebar_side" => {
                self.sidebar_side = self.sidebar_side.opposite();
                self.persist();
                cx.notify();
            }
            "view.preview_side" => {
                self.preview_side = self.preview_side.opposite();
                self.persist();
                cx.notify();
            }
            "autosave.toggle" => {
                self.autosave = !self.autosave;
                self.persist();
                self.status = SharedString::from(if self.autosave {
                    "Autosave on"
                } else {
                    "Autosave off"
                });
                cx.notify();
            }
            "theme.pick" | "settings.open" => {
                self.theme_picker = true;
                cx.notify();
            }
            "save.as" => {
                // Seed with the current name so the author edits rather than
                // retypes the path.
                let current = self
                    .buffer
                    .as_ref()
                    .and_then(|buffer| buffer.path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.open_prompt(PromptKind::SaveAs, cx);
                if let Some(prompt) = self.prompt.as_mut() {
                    prompt.value = current;
                }
                cx.notify();
            }
            "pdf.export" => self.export_pdf(cx),
            "project.export_zip" => {
                let seed = self
                    .root
                    .as_ref()
                    .and_then(|root| root.file_name())
                    .map(|name| format!("{}.zip", name.to_string_lossy()))
                    .unwrap_or_else(|| "project.zip".to_string());
                self.open_prompt_with(PromptKind::ExportZip, seed, cx);
            }
            "pdf.print" => self.print_pdf(cx),
            "synctex.locate" => self.locate_in_pdf(cx),
            "find.document" => self.open_prompt(PromptKind::Find, cx),
            "goto.line" => self.open_prompt(PromptKind::GotoLine, cx),
            "doc.new" => {
                self.new_document(cx);
            }
            "edit.undo" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.undo();
                }
                cx.notify();
            }
            "edit.redo" => {
                if let Some(buffer) = self.buffer.as_mut() {
                    buffer.redo();
                }
                cx.notify();
            }
            "doc.reload" => {
                if let Some(path) = self.buffer.as_ref().map(|buffer| buffer.path.clone()) {
                    self.open_document(path, cx);
                }
            }
            "win.quit" => cx.quit(),
            other => {
                self.status = SharedString::from(format!("Not wired yet: {other}"));
                cx.notify();
            }
        }
    }

    /// The problems the last compile reported: one row per problem, `file:line`
    /// on the left, the message next, the severity on the right. Errors first,
    /// because that is the order the parser returns and the order that matters.
    fn problems_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let mut strip = div()
            .flex()
            .flex_col()
            .bg(rgb(tokens.panel))
            .border_t_1()
            .border_color(rgb(tokens.border));
        for problem in &self.problems.problems {
            let (severity, color) = match problem.severity {
                compile_log::Severity::Error => ("error", tokens.error),
                compile_log::Severity::Warning => ("warning", tokens.warn),
            };
            let location = match (&problem.file, problem.line) {
                (Some(file), Some(line)) => format!("{file}:{line}"),
                (Some(file), None) => file.clone(),
                (None, Some(line)) => format!("line {line}"),
                (None, None) => String::new(),
            };
            // A problem names a place; a row that cannot take you there is a
            // list, not a tool.
            let target_file = problem.file.clone();
            let target_line = problem.line;
            strip = strip.child(
                div()
                    .flex()
                    .flex_row()
                    .h(px(22.0))
                    .px_3()
                    .gap_3()
                    .items_center()
                    .hover(|row| row.bg(rgb(tokens.panel2)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this: &mut Latexpad, _event, _window, cx| {
                            if let (Some(file), Some(line)) = (target_file.clone(), target_line) {
                                // The log's path may be relative to the project
                                // root, which is how Tectonic reports it.
                                let mut path = std::path::PathBuf::from(&file);
                                if !path.is_absolute() {
                                    if let Some(root) = this.root.clone() {
                                        let joined = root.join(&path);
                                        if joined.is_file() {
                                            path = joined;
                                        }
                                    }
                                }
                                if path.is_file()
                                    && this.buffer.as_ref().map(|b| &b.path) != Some(&path)
                                {
                                    this.open_document(path, cx);
                                }
                                this.jump_to_line(line as usize);
                            }
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(120.0))
                            .text_size(px(11.5))
                            .text_color(rgb(tokens.muted))
                            .child(location),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(12.0))
                            .child(problem.message.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(color))
                            .child(severity),
                    ),
            );
        }
        strip
    }

    /// The completion list, placed just under the caret.
    ///
    /// Window coordinates, like the palette: `anchored` defaults to `Local`,
    /// which measures from wherever this deferred element sits in the tree —
    /// the bottom of the root column — and that put the card near the status
    /// bar. The pane's own origin comes from a zero-size canvas in the pane,
    /// and the caret's column from the monospace advance.
    fn completion_popup(&self, window: &Window) -> impl IntoElement {
        let (origin_x, origin_y) = self
            .source_bounds
            .borrow()
            .map(|bounds| (f32::from(bounds.origin.x), f32::from(bounds.origin.y)))
            .unwrap_or((0.0, 0.0));
        let (column, line) = self
            .buffer
            .as_ref()
            .map(|buffer| (buffer.caret_chars(), buffer.cursor.line))
            .unwrap_or((0, 0));
        let row = line.saturating_sub(self.anchor_line) as f32;
        let x = origin_x + column as f32 * self.char_advance.get();
        // The point given to `anchored` is the card's *bottom* edge in practice
        // (its top lands at `y - height`), so the row below the caret is the
        // point, plus the card's own height to push the top edge there.
        // `anchored` puts the child's top-left at the point (measured, not
        // assumed), so the point is simply the row below the caret. 30 px is
        // the tab strip between the column's top and the first source row.
        let y = origin_y + 30.0 + (row + 1.0) * ROW_H;
        let _ = window;

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(x), px(y)))
                .snap_to_window_with_margin(px(8.0))
                .child(completion_card(
                    self.tokens,
                    &self.completion_items,
                    self.completion_active,
                )),
        )
    }

    /// The palette: a dimming backdrop covering the window, with the card
    /// centred near the top — the layout every command palette uses, and the
    /// backdrop is what makes it read as a layer above the app.
    /// The text of the section the caret is in.
    ///
    /// A section runs from its `\section` (or `\chapter`) to the next heading of
    /// the same or a higher level, which is what "this section" means in a word
    /// count. Falls back to the whole document when the caret is in the preamble.
    fn section_text(&self) -> Option<String> {
        let buffer = self.buffer.as_ref()?;
        let caret = buffer.cursor.line;
        let is_heading = |line: &str| {
            let trimmed = line.trim_start();
            trimmed.starts_with("\\section")
                || trimmed.starts_with("\\chapter")
                || trimmed.starts_with("\\part")
        };
        let start = (0..=caret)
            .rev()
            .find(|line| is_heading(buffer.line(*line)));
        let start = start?;
        let end = (caret + 1..buffer.line_count())
            .find(|line| is_heading(buffer.line(*line)))
            .map(|line| line - 1)
            .unwrap_or(buffer.line_count() - 1);
        let text: Vec<&str> = (start..=end.min(buffer.line_count() - 1))
            .map(|line| buffer.line(line))
            .collect();
        Some(text.join("\n"))
    }

    /// The project sheet: which document is the root, which engine runs, what
    /// arguments it gets.
    ///
    /// Rows cycle rather than open a text field: the engine list is fixed, the
    /// document list is the project's own `.tex` files, and the arguments are a
    /// short set of flags people actually pass. Nothing here needs typing.
    fn project_overlay(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();

        let current_document = self
            .project
            .main_document
            .clone()
            .or_else(|| {
                self.main_document.as_ref().and_then(|path| {
                    self.root.as_ref().and_then(|root| {
                        path.strip_prefix(root)
                            .ok()
                            .map(|rel| rel.to_string_lossy().into_owned())
                    })
                })
            })
            .unwrap_or_else(|| "detected".to_string());

        let engines = [
            "auto",
            "tectonic",
            "latexmk",
            "latexmk-xelatex",
            "latexmk-lualatex",
        ];
        let arg_presets: [(&str, Vec<String>); 4] = [
            ("none", Vec::new()),
            ("-shell-escape", vec!["-shell-escape".to_string()]),
            ("-synctex=1", vec!["-synctex=1".to_string()]),
            (
                "-shell-escape -synctex=1",
                vec!["-shell-escape".to_string(), "-synctex=1".to_string()],
            ),
        ];
        let current_args = self.project.args.join(" ");

        let row = |label: &str, value: String, action: ProjectAction| {
            div()
                .id(gpui::ElementId::Name(format!("project-{label}").into()))
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(16.0))
                .px(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(rgb(tokens.border))
                .hover(|row| row.bg(rgb(tokens.panel2)))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(tokens.muted))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(tokens.text))
                        .child(value),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        this.cycle_project_setting(action.clone(), cx);
                    }),
                )
        };

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::rgba(0x0b0b0dcc))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.project_sheet = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(460.0))
                                .flex()
                                .flex_col()
                                .rounded_lg()
                                .border_1()
                                .border_color(rgb(tokens.border))
                                .bg(rgb(tokens.panel))
                                .shadow_lg()
                                .child(
                                    div()
                                        .px(px(12.0))
                                        .py(px(10.0))
                                        .text_size(px(10.5))
                                        .text_color(rgb(tokens.muted))
                                        .child("PROJECT SETTINGS"),
                                )
                                .child(row(
                                    "Main document",
                                    current_document,
                                    ProjectAction::Document,
                                ))
                                .child(row(
                                    "Engine",
                                    self.project.engine.clone(),
                                    ProjectAction::Engine,
                                ))
                                .child(row(
                                    "Arguments",
                                    if current_args.is_empty() {
                                        "none".to_string()
                                    } else {
                                        current_args
                                    },
                                    ProjectAction::Args,
                                ))
                                .child(
                                    div()
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .text_size(px(11.0))
                                        .text_color(rgb(tokens.muted))
                                        .child(
                                            "Click a row to change it. Saved in .latexpad/project.",
                                        ),
                                )
                                .children({
                                    // Keep the engine list and the presets alive for
                                    // the click handlers above.
                                    let _ = (&engines, &arg_presets);
                                    None::<gpui::AnyElement>
                                }),
                        ),
                ),
        )
    }

    /// Step a project setting to its next value and save.
    fn cycle_project_setting(&mut self, action: ProjectAction, cx: &mut Context<Self>) {
        let engines = [
            "auto",
            "tectonic",
            "latexmk",
            "latexmk-xelatex",
            "latexmk-lualatex",
        ];
        let presets: [(&str, Vec<String>); 4] = [
            ("none", Vec::new()),
            ("-shell-escape", vec!["-shell-escape".to_string()]),
            ("-synctex=1", vec!["-synctex=1".to_string()]),
            (
                "-shell-escape -synctex=1",
                vec!["-shell-escape".to_string(), "-synctex=1".to_string()],
            ),
        ];
        match action {
            ProjectAction::Engine => {
                let index = engines
                    .iter()
                    .position(|engine| *engine == self.project.engine)
                    .unwrap_or(0);
                self.project.engine = engines[(index + 1) % engines.len()].to_string();
            }
            ProjectAction::Args => {
                let current = self.project.args.join(" ");
                let index = presets
                    .iter()
                    .position(|(_, args)| args.join(" ") == current)
                    .unwrap_or(0);
                self.project.args = presets[(index + 1) % presets.len()].1.clone();
            }
            ProjectAction::Document => {
                let documents: Vec<std::path::PathBuf> = self
                    .entries
                    .iter()
                    .filter(|entry| entry.is_document())
                    .map(|entry| entry.path.clone())
                    .collect();
                if documents.is_empty() {
                    return;
                }
                let root = self.root.clone();
                let current = self
                    .project
                    .main_document_path(&root.clone().unwrap_or_default())
                    .or_else(|| self.main_document.clone());
                let index = documents
                    .iter()
                    .position(|path| Some(path) == current.as_ref())
                    .map(|index| (index + 1) % documents.len())
                    .unwrap_or(0);
                let chosen = documents[index].clone();
                self.project.main_document = root.and_then(|root| {
                    chosen
                        .strip_prefix(&root)
                        .ok()
                        .map(|rel| rel.to_string_lossy().into_owned())
                });
                self.main_document = Some(chosen.clone());
            }
        }
        if let Some(root) = self.root.clone() {
            if let Err(error) = self.project.save(&root) {
                self.status =
                    SharedString::from(format!("Could not save project settings: {error}"));
            }
        }
        cx.notify();
    }

    /// The word-count sheet: selection, section, document.
    fn words_overlay(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();

        let selection = self
            .buffer
            .as_ref()
            .and_then(|buffer| buffer.selected_text())
            .map(|text| wordstats::selection(&text))
            .map(|stats| wordstats::summary(&stats))
            .unwrap_or_else(|| "Nothing selected".to_string());
        let section = self
            .section_text()
            .map(|text| wordstats::document(&text))
            .map(|stats| wordstats::summary(&stats))
            .unwrap_or_else(|| "No section here".to_string());
        let document = wordstats::summary(&self.stats);

        let row = |label: &str, value: String| {
            div()
                .flex()
                .flex_row()
                .justify_between()
                .gap(px(16.0))
                .px(px(12.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(rgb(tokens.border))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(tokens.muted))
                        .child(label.to_string()),
                )
                .child(div().text_size(px(12.5)).child(value))
        };

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::rgba(0x0b0b0dcc))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.words_open = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(420.0))
                                .flex()
                                .flex_col()
                                .rounded_lg()
                                .border_1()
                                .border_color(rgb(tokens.border))
                                .bg(rgb(tokens.panel))
                                .shadow_lg()
                                .child(
                                    div()
                                        .px(px(12.0))
                                        .py(px(10.0))
                                        .text_size(px(10.5))
                                        .text_color(rgb(tokens.muted))
                                        .child("WORD COUNT"),
                                )
                                .child(row("Selection", selection))
                                .child(row("Section", section))
                                .child(row("Whole document", document)),
                        ),
                ),
        )
    }

    /// The table wizard: counts, caption, label and a live preview of the
    /// LaTeX that Insert will drop in.
    ///
    /// Each piece is built into a local before the card is assembled: a
    /// `cx.listener` borrows the context, and two of them cannot be alive at
    /// once inside one expression.
    fn table_overlay(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();
        let wizard = self.table_wizard.as_ref().expect("open");
        let spec = wizard.spec.clone();
        let field = wizard.field;
        let preview = table_wizard::table_latex(&spec);

        let counts = self.table_counts(field, &spec, cx);
        let caption = self.table_field(2, "Caption", &spec.caption, field, cx);
        let label = self.table_field(3, "Label", &spec.label, field, cx);
        let hint = format!(
            "Booktabs: {} · Float: {} · Tab/↑↓ selects, Enter inserts, Esc closes",
            if spec.top_rule && spec.header_rule && spec.bottom_rule {
                "on"
            } else if spec.top_rule || spec.header_rule || spec.bottom_rule {
                "partial"
            } else {
                "off"
            },
            if spec.float { "on" } else { "off" }
        );

        let card = div()
            .w(px(460.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(10.0))
            .rounded_lg()
            .border_1()
            .border_color(rgb(tokens.border))
            .bg(rgb(tokens.panel))
            .shadow_lg()
            // Clicks inside the card are not dismissals.
            .on_mouse_down(MouseButton::Left, |_, _, _| {})
            .child(
                div()
                    .px(px(12.0))
                    .pb(px(6.0))
                    .text_size(px(10.5))
                    .text_color(rgb(tokens.muted))
                    .child("TABLE"),
            )
            .child(counts)
            .child(caption)
            .child(label)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .text_size(px(11.0))
                    .text_color(rgb(tokens.muted))
                    .child(hint),
            )
            .child(
                div()
                    .mx(px(12.0))
                    .my(px(4.0))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(tokens.panel2))
                    .border_1()
                    .border_color(rgb(tokens.border))
                    .font_family("monospace")
                    .text_size(px(11.5))
                    .text_color(rgb(tokens.text))
                    .child(preview),
            );

        let backdrop = div()
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0b0b0dcc))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    this.table_wizard = None;
                    cx.notify();
                }),
            )
            .child(card);

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(backdrop),
        )
    }

    /// Columns − / value / + and Rows − / value / +, one row.
    fn table_counts(
        &self,
        field: usize,
        spec: &table_wizard::TableSpec,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = self.tokens;
        let cols_step = |delta: i32, cx: &mut Context<Self>, tokens: crate::theme::ThemeTokens| {
            let name = if delta > 0 { "cols+" } else { "cols-" };
            div()
                .id(gpui::ElementId::Name(name.into()))
                .size(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(rgb(tokens.panel2))
                .text_size(px(12.0))
                .hover(|button| button.bg(rgb(tokens.border)))
                .child(if delta > 0 { "+" } else { "−" })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        this.adjust_table("cols", delta);
                        cx.notify();
                    }),
                )
        };
        let rows_step = |delta: i32, cx: &mut Context<Self>, tokens: crate::theme::ThemeTokens| {
            let name = if delta > 0 { "rows+" } else { "rows-" };
            div()
                .id(gpui::ElementId::Name(name.into()))
                .size(px(20.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(rgb(tokens.panel2))
                .text_size(px(12.0))
                .hover(|button| button.bg(rgb(tokens.border)))
                .child(if delta > 0 { "+" } else { "−" })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        this.adjust_table("rows", delta);
                        cx.notify();
                    }),
                )
        };

        let cols_minus = cols_step(-1, cx, tokens);
        let cols_plus = cols_step(1, cx, tokens);
        let rows_minus = rows_step(-1, cx, tokens);
        let rows_plus = rows_step(1, cx, tokens);

        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(3.0))
            .when(field == 0, |row| row.bg(rgb(tokens.panel2)))
            .child(
                div()
                    .w(px(84.0))
                    .text_size(px(12.0))
                    .text_color(rgb(tokens.muted))
                    .child("Columns"),
            )
            .child(cols_minus)
            .child(
                div()
                    .w(px(24.0))
                    .text_center()
                    .text_size(px(12.5))
                    .child(format!("{}", table_wizard::count(spec.cols))),
            )
            .child(cols_plus)
            .child(div().flex_1())
            .child(
                div()
                    .w(px(36.0))
                    .text_size(px(12.0))
                    .text_color(rgb(tokens.muted))
                    .child("Rows"),
            )
            .child(rows_minus)
            .child(
                div()
                    .w(px(24.0))
                    .text_center()
                    .text_size(px(12.5))
                    .child(format!("{}", table_wizard::count(spec.rows))),
            )
            .child(rows_plus);

        // Selecting the counts with a click is how a keyboard-less user edits
        // them; the buttons above are the edit.
        row = row.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                if let Some(wizard) = this.table_wizard.as_mut() {
                    wizard.field = 0;
                }
                cx.notify();
            }),
        );
        row
    }

    /// One editable text field of the wizard (caption or label).
    fn table_field(
        &self,
        index: usize,
        name: &'static str,
        value: &str,
        field: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = self.tokens;
        let selected = field == index;
        div()
            .id(gpui::ElementId::Name(format!("table-field-{index}").into()))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(12.0))
            .py(px(5.0))
            .when(selected, |row| row.bg(rgb(tokens.panel2)))
            .child(
                div()
                    .w(px(84.0))
                    .text_size(px(12.0))
                    .text_color(rgb(tokens.muted))
                    .child(name),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(if selected { tokens.accent } else { tokens.text }))
                    .child(if value.is_empty() {
                        "—".to_string()
                    } else {
                        value.to_string()
                    }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _event, _window, cx| {
                    if let Some(wizard) = this.table_wizard.as_mut() {
                        wizard.field = index;
                    }
                    cx.notify();
                }),
            )
    }

    /// Change a count from the wizard's own buttons or keys.
    fn adjust_table(&mut self, which: &str, delta: i32) {
        let Some(wizard) = self.table_wizard.as_mut() else {
            return;
        };
        match which {
            "cols" => wizard.spec.cols = (wizard.spec.cols + delta).clamp(1, 20),
            "rows" => wizard.spec.rows = (wizard.spec.rows + delta).clamp(1, 20),
            _ => {}
        }
    }

    /// Insert the wizard's table at the caret and close it.
    fn insert_table(&mut self, cx: &mut Context<Self>) {
        let Some(wizard) = self.table_wizard.take() else {
            return;
        };
        let latex = table_wizard::table_latex(&wizard.spec);
        if let Some(buffer) = self.buffer.as_mut() {
            buffer.insert_block(&latex);
        }
        self.status = SharedString::from("Table inserted");
        cx.notify();
    }

    /// Keys while the wizard is open. Returns true when the key was consumed.
    fn table_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(wizard) = self.table_wizard.as_ref() else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        let field = wizard.field;
        match key {
            "escape" => {
                self.table_wizard = None;
                cx.notify();
                true
            }
            "enter" => {
                self.insert_table(cx);
                true
            }
            "tab" | "down" => {
                if let Some(wizard) = self.table_wizard.as_mut() {
                    wizard.field = (wizard.field + 1) % 4;
                }
                cx.notify();
                true
            }
            "up" => {
                if let Some(wizard) = self.table_wizard.as_mut() {
                    wizard.field = (wizard.field + 3) % 4;
                }
                cx.notify();
                true
            }
            "left" => {
                self.adjust_table(if field == 1 { "rows" } else { "cols" }, -1);
                cx.notify();
                true
            }
            "right" => {
                self.adjust_table(if field == 1 { "rows" } else { "cols" }, 1);
                cx.notify();
                true
            }
            "backspace" => {
                if let Some(wizard) = self.table_wizard.as_mut() {
                    match field {
                        2 => {
                            wizard.spec.caption.pop();
                        }
                        3 => {
                            wizard.spec.label.pop();
                        }
                        _ => {}
                    }
                }
                cx.notify();
                true
            }
            _ => {
                if let Some(character) = event.keystroke.key_char.as_ref() {
                    if event.keystroke.modifiers.control {
                        return true;
                    }
                    if let Some(wizard) = self.table_wizard.as_mut() {
                        match field {
                            2 if character.chars().all(|c| !c.is_control()) => {
                                wizard.spec.caption.push_str(character);
                            }
                            3 if character.chars().all(|c| !c.is_control()) => {
                                wizard.spec.label.push_str(character);
                            }
                            0 if character.chars().all(|c| c.is_ascii_digit()) => {
                                let digit: i32 = character.parse().unwrap_or(0);
                                wizard.spec.cols = if digit == 0 { 10 } else { digit };
                            }
                            1 if character.chars().all(|c| c.is_ascii_digit()) => {
                                let digit: i32 = character.parse().unwrap_or(0);
                                wizard.spec.rows = if digit == 0 { 10 } else { digit };
                            }
                            _ => {}
                        }
                    }
                    cx.notify();
                    return true;
                }
                false
            }
        }
    }

    /// The symbol picker: one grid, one click, one insertion.
    fn symbols_overlay(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();

        let mut grid = div().flex().flex_row().flex_wrap().gap_1();
        for (glyph, command) in SYMBOLS {
            let insert = *command;
            grid = grid.child(
                div()
                    .id(gpui::ElementId::Name(format!("symbol-{command}").into()))
                    .size_8()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .bg(rgb(tokens.panel2))
                    .text_size(px(14.0))
                    .text_color(rgb(tokens.text))
                    .hover(|cell| cell.bg(rgb(tokens.accent)))
                    .child(*glyph)
                    // The command is the tooltip: a glyph with no name is a
                    // guess, and the whole point is writing source, not symbols.
                    .child(
                        div()
                            .text_size(px(9.0))
                            .text_color(rgb(tokens.muted))
                            .child(insert),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            if let Some(buffer) = this.buffer.as_mut() {
                                buffer.insert_block(insert);
                            }
                            this.symbols_open = false;
                            cx.notify();
                        }),
                    ),
            );
        }

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::rgba(0x0b0b0dcc))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.symbols_open = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(420.0))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(rgb(tokens.border))
                                .bg(rgb(tokens.panel))
                                .shadow_lg()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(rgb(tokens.muted))
                                        .child("SYMBOLS"),
                                )
                                .child(grid),
                        ),
                ),
        )
    }

    /// The theme gallery: every palette, with its colours, in one list.
    ///
    /// A theme picker that shows names alone asks the author to remember what
    /// "solarized-light" looks like; four chips per row answer that at a glance.
    fn theme_overlay(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();
        let active = self.theme.id;
        let mut rows = Vec::new();

        for candidate in theme::THEMES.iter() {
            let palette = candidate.tokens;
            let id = candidate.id;
            let selected = id == active;
            rows.push(
                div()
                    .id(gpui::ElementId::Name(format!("theme-{id}").into()))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_3()
                    .h(px(30.0))
                    .rounded_md()
                    .when(selected, |row| row.bg(rgb(tokens.panel2)))
                    .text_size(px(12.5))
                    .text_color(rgb(tokens.text))
                    .hover(|row| row.bg(rgb(tokens.panel2)))
                    .child(candidate.name)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_1()
                            .children(
                                [palette.bg, palette.panel, palette.text, palette.accent]
                                    .into_iter()
                                    .map(|colour| {
                                        div()
                                            .size_4()
                                            .rounded_sm()
                                            .bg(rgb(colour))
                                            .border_1()
                                            .border_color(rgb(tokens.border))
                                    }),
                            )
                            .when(selected, |chips| {
                                chips.child(
                                    div()
                                        .ml_2()
                                        .text_size(px(10.5))
                                        .text_color(rgb(tokens.accent))
                                        .child("\u{2713}"),
                                )
                            }),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.theme = theme::by_id(id);
                            this.tokens = theme::apply_system_accent(this.theme, None);
                            this.theme_picker = false;
                            this.persist();
                            cx.notify();
                        }),
                    ),
            );
        }

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::rgba(0x0b0b0dcc))
                        // Clicking the backdrop closes the gallery, which is
                        // what everyone tries first.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _event, _window, cx| {
                                this.theme_picker = false;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(360.0))
                                .max_h(px(560.0))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(rgb(tokens.border))
                                .bg(rgb(tokens.panel))
                                .shadow_lg()
                                .child(
                                    div()
                                        .px_1()
                                        .pb_2()
                                        .text_size(px(10.5))
                                        .text_color(rgb(tokens.muted))
                                        .child("THEMES"),
                                )
                                .child(
                                    div()
                                        .id("theme-list")
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .overflow_y_scroll()
                                        .children(rows),
                                ),
                        ),
                ),
        )
    }

    /// The prompt bar: one input for going to a line and for finding text.
    fn prompt_overlay(&self, window: &Window) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let prompt = self.prompt.clone().unwrap_or(Prompt::new(PromptKind::Find));
        let detail = match prompt.kind {
            PromptKind::GotoLine => "Enter a line number, then Enter".to_string(),
            PromptKind::SaveAs => "A name, or a path beside this project".to_string(),
            PromptKind::ExportZip => {
                "A name, or a path beside this project; .zip is added".to_string()
            }
            PromptKind::OpenPath => "A path, or a name beside this file".to_string(),
            PromptKind::OpenProject => "A folder to open as a project".to_string(),
            PromptKind::Find => {
                if prompt.value.is_empty() {
                    "Type to find".to_string()
                } else if prompt.matches.is_empty() {
                    "No matches".to_string()
                } else {
                    format!(
                        "{} of {} · Enter for the next",
                        prompt.active + 1,
                        prompt.matches.len()
                    )
                }
            }
        };

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .flex()
                        .justify_center()
                        .pt(px(40.0))
                        .child(
                            div()
                                .w(px(420.0))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(tokens.accent))
                                .bg(rgb(tokens.panel))
                                .shadow_lg()
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(rgb(tokens.muted))
                                                .child(prompt.title().to_uppercase()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(rgb(tokens.muted))
                                                .child(detail),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .text_size(px(13.0))
                                        .text_color(rgb(tokens.text))
                                        .child(if prompt.value.is_empty() {
                                            "\u{258f}".to_string()
                                        } else {
                                            format!("{}\u{258f}", prompt.value)
                                        }),
                                ),
                        ),
                ),
        )
    }

    fn palette_overlay(&self, window: &Window) -> impl IntoElement {
        let tokens = self.tokens;
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();

        deferred(
            anchored()
                .position_mode(gpui::AnchoredPositionMode::Window)
                .position(point(px(0.0), px(0.0)))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(px(90.0))
                        // 0xRRGGBBAA: dark enough to push the app back, light enough
                        // to keep the shape of what is behind it.
                        .bg(gpui::rgba(0x0b0b0dcc))
                        .child(palette_view::palette_panel(
                            tokens,
                            palette::commands(),
                            &self.palette_ranked,
                            self.palette_active,
                            &self.palette_query,
                        )),
                ),
        )
    }

    /// A rail button: the active section is filled with the accent, and
    /// clicking the section that is already showing closes the panel.
    /// Open a context menu at the pointer.
    fn open_context_menu(
        &mut self,
        event: &MouseDownEvent,
        items: Vec<(&'static str, ContextAction)>,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = Some(ContextMenu {
            x: f32::from(event.position.x),
            y: f32::from(event.position.y),
            items,
        });
        cx.notify();
    }

    /// Run a context menu's action and close it.
    fn run_context_action(&mut self, action: ContextAction, cx: &mut Context<Self>) {
        self.context_menu = None;
        match action {
            ContextAction::CloseTab(index) => self.close_tab(index, cx),
            ContextAction::CloseOtherTabs(index) => {
                // Backwards, so the indices of the tabs still to remove stay valid.
                for other in (0..self.tabs.len()).rev() {
                    if other != index {
                        self.close_tab(other, cx);
                    }
                }
            }
            ContextAction::CopyPath(path) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    path.to_string_lossy().into_owned(),
                ));
                self.status = SharedString::from("Path copied");
            }
            ContextAction::Reveal(path) => {
                // The file manager is the platform's business; `xdg-open` on the
                // parent is the one thing that works without knowing which.
                if let Some(parent) = path.parent() {
                    let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                    self.status = SharedString::from(format!("Opened {}", parent.display()));
                }
            }
            ContextAction::OpenPath(path) => self.open_document(path, cx),
            ContextAction::CompilePath(path) => {
                self.open_document(path, cx);
                self.compile(cx);
            }
        }
        cx.notify();
    }

    /// The open context menu, hung at the pointer.
    fn context_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let menu = self.context_menu.clone()?;
        let tokens = self.tokens;
        let mut card = div()
            .flex()
            .flex_col()
            .py(px(4.0))
            .min_w(px(200.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(tokens.border))
            .bg(rgb(tokens.panel))
            .shadow_lg();
        for (label, action) in menu.items {
            card = card.child(
                div()
                    .px(px(10.0))
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .text_size(px(12.5))
                    .text_color(rgb(tokens.text))
                    .hover(|row| row.bg(rgb(tokens.panel2)))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.run_context_action(action.clone(), cx);
                        }),
                    ),
            );
        }
        Some(
            deferred(
                anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .position(point(px(menu.x), px(menu.y)))
                    .snap_to_window_with_margin(px(6.0))
                    .child(card),
            )
            .into_any_element(),
        )
    }

    /// Show the problems strip and take the spelling pane away.
    fn show_problems(&mut self) {
        if self.problems.problems.is_empty() {
            return;
        }
        self.problems_open = true;
        if self.sidebar_pane == SidebarPane::Lint {
            self.sidebar_pane = SidebarPane::Files;
        }
    }

    /// Show the spelling pane and take the problems strip away. One panel at a
    /// time is the webview's rule and a good one: two lists of diagnostics on
    /// screen at once is a third thing to read.
    fn open_lint_pane(&mut self) {
        self.sidebar_open = true;
        self.sidebar_pane = SidebarPane::Lint;
        self.problems_open = false;
    }

    /// A minimal scrollbar for the source pane, which can also be dragged.
    ///
    /// The thumb is placed in *fractions* of the track — `relative()` heights —
    /// so the bar is correct on the first frame, before anything has measured a
    /// pixel. Only the pointer needs real numbers, and those come from the
    /// track's own bounds, reported while it paints.
    fn scrollbar(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let _tokens = self.tokens;
        let (top, shown) = self.scroll_view.get();
        let total = self.visible.len();
        let fraction_on_screen = shown as f32 / total.max(1) as f32;
        // A bar on a document that fits is a lie about its length.
        if total == 0 || shown == 0 || fraction_on_screen >= 0.999 {
            return None;
        }

        // Pixel geometry from the track's own measured box: percentages inside a
        // flex column resolved against the wrong basis, which put the thumb two
        // thirds down a document that was scrolled to the top.
        let (_track_top, track_h) = self.editor_box.get()?;
        if track_h <= 1.0 {
            return None;
        }
        let dragging = self.scroll_drag.is_some();
        let viewport_rows = ((track_h / ROW_H).floor() as usize).max(1);
        if total <= viewport_rows {
            return None;
        }
        let thumb_h = (viewport_rows as f32 / total as f32 * track_h).clamp(28.0, track_h);
        let first = top
            .saturating_sub(shown.saturating_sub(viewport_rows) / 2)
            .min(total - viewport_rows);
        let thumb_y =
            (first as f32 / (total - viewport_rows) as f32).clamp(0.0, 1.0) * (track_h - thumb_h);
        Some(
            div()
                .id("source-scrollbar")
                .absolute()
                .right(px(1.0))
                .top_0()
                .w(px(10.0))
                .h_full()
                .relative()
                .child(
                    div()
                        .absolute()
                        .top(px(thumb_y))
                        .left(px(2.0))
                        .w(px(6.0))
                        .h(px(thumb_h))
                        .rounded_full()
                        .bg(gpui::rgba(if dragging { 0xb4b4c0cc } else { 0x8a8a96aa })),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.scroll_drag = Some(());
                        this.scroll_to_pointer(f32::from(event.position.y), cx);
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
    }

    /// Scroll so `row` is the first visible line.
    fn scroll_to_row(&mut self, row: usize) {
        self.source_scroll.scroll_to_item(row, ScrollStrategy::Top);
    }

    /// Centre the document on the pointer's row, which is what clicking or
    /// dragging a track means.
    fn scroll_to_pointer(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some((top, height)) = self.editor_box.get() else {
            return;
        };

        if height <= 1.0 {
            return;
        }
        let total = self.visible.len();
        let (_, shown) = self.scroll_view.get();
        if total <= shown {
            return;
        }
        let fraction = ((y - top) / height).clamp(0.0, 1.0);
        // Centre the viewport on the pointer rather than putting the pointer at
        // the top: a thumb follows the hand, it does not lead it.
        let row = (fraction * total as f32 - shown as f32 / 2.0).max(0.0) as usize;
        let row = row.min(total.saturating_sub(shown));
        self.scroll_to_row(row);
        // The list applies the scroll at its next prepaint, so the range the
        // scrollbar draws from is only updated by the frame after that. One
        // extra frame keeps the thumb under the pointer instead of behind it.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let _ = this.update(cx, |_this, cx| cx.notify());
        })
        .detach();
    }

    /// The icon rail. It travels with the sidebar, so it is built once and
    /// placed on whichever side the layout asks for.
    fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let side = self.sidebar_side;
        div()
            .w(px(46.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(6.0))
            .items_center()
            .bg(rgb(tokens.panel))
            .when(side == Side::Left, |rail| {
                rail.border_r_1().border_color(rgb(tokens.border))
            })
            .when(side == Side::Right, |rail| {
                rail.border_l_1().border_color(rgb(tokens.border))
            })
            .child(self.rail_button(SidebarPane::Files, "icons/files.svg", "Files", cx))
            .child(self.rail_button(SidebarPane::Outline, "icons/outline.svg", "Outline", cx))
            .child(self.rail_button(SidebarPane::Search, "icons/search.svg", "Search", cx))
    }

    /// The divider between the editor and the preview: a 3 px grip that resizes
    /// the pane it borders, and reports the accent while it is being dragged.
    fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let dragging = self.divider_drag.is_some();
        div()
            .id("divider")
            .w(px(3.0))
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(if dragging {
                tokens.accent
            } else {
                tokens.border
            }))
            .hover(|divider| divider.bg(rgb(tokens.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    this.divider_drag = Some((f32::from(event.position.x), this.preview_width));
                    cx.notify();
                }),
            )
            .child(
                // The grip: a short accent bar, so the divider reads as something
                // to grab rather than a seam.
                div()
                    .h(px(44.0))
                    .w(px(3.0))
                    .rounded(px(2.0))
                    .bg(rgb(if dragging {
                        tokens.accent_text
                    } else {
                        tokens.accent
                    })),
            )
    }

    /// A sidebar header: the section's name, an optional status line, and the
    /// refresh button the files pane carries.
    fn sidebar_head(
        &self,
        title: &str,
        status: Option<&str>,
        refresh: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = self.tokens;
        let mut head = div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(rgb(tokens.border))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px(px(10.0))
                    .py(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.0))
                            .text_color(rgb(tokens.muted))
                            .child(title.to_uppercase()),
                    )
                    .when(refresh, |row| {
                        row.child(
                            div()
                                .id("sidebar-refresh")
                                .w(px(24.0))
                                .h(px(24.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.0))
                                .text_color(rgb(tokens.muted))
                                .hover(|button| button.bg(rgb(tokens.panel2)))
                                .child(
                                    gpui::svg()
                                        .path("icons/refresh.svg")
                                        .size(px(13.0))
                                        .text_color(rgb(tokens.muted)),
                                )
                                .on_click(cx.listener(|this, _event, _window, cx| {
                                    if let Some(root) = this.root.clone() {
                                        this.entries = tree::scan(&root);
                                        this.outline =
                                            latexpad_core::outline::outline_of_project(&root)
                                                .unwrap_or_default();
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            );
        if let Some(status) = status {
            head = head.child(
                div()
                    .px(px(10.0))
                    .pb(px(6.0))
                    .text_size(px(11.0))
                    .text_color(rgb(tokens.muted))
                    .child(status.to_string()),
            );
        }
        head
    }

    /// A rail button: an 18 px icon in a 34 px well, with the accent tick the
    /// webview draws down its left edge when the section is showing.
    fn rail_button(
        &self,
        pane: SidebarPane,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tokens = self.tokens;
        let active = self.sidebar_open && self.sidebar_pane == pane;
        div()
            .id(gpui::ElementId::Name(label.into()))
            .relative()
            .w(px(34.0))
            .h(px(34.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .when(active, |button| button.bg(rgb(tokens.panel2)))
            .text_color(rgb(if active { tokens.accent } else { tokens.muted }))
            .hover(|button| button.bg(rgb(tokens.panel2)))
            .when(active, |button| {
                button.child(
                    div()
                        .absolute()
                        .left(px(-6.0))
                        .top(px(7.0))
                        .h(px(20.0))
                        .w(px(2.0))
                        .rounded_full()
                        .bg(rgb(tokens.accent)),
                )
            })
            .child(
                gpui::svg()
                    .path(icon)
                    .size(px(18.0))
                    .text_color(rgb(if active { tokens.accent } else { tokens.muted })),
            )
            .on_click(cx.listener(move |this, _event, _window, cx| {
                if this.sidebar_open && this.sidebar_pane == pane {
                    this.sidebar_open = false;
                } else {
                    this.sidebar_open = true;
                    this.sidebar_pane = pane;
                }
                this.persist();
                cx.notify();
            }))
    }

    /// The menu titles in the title bar, each a button that opens its dropdown.
    fn menu_titles(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let tokens = self.tokens;
        let sink = self.menu_bounds.clone();
        sink.borrow_mut().resize(menus::menus().len(), None);
        menus::menus()
            .into_iter()
            .enumerate()
            .map(|(index, menu)| {
                let open = self.open_menu == Some(index);
                let slot_sink = sink.clone();
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .when(open, |title| title.bg(rgb(tokens.panel2)))
                    .text_size(px(12.5))
                    .text_color(rgb(if open { tokens.text } else { tokens.muted }))
                    .child(
                        canvas(
                            // This canvas sits at the title's top-left, so its
                            // bounds are the title's box.
                            move |bounds, _window, _cx| {
                                if let Some(slot) = slot_sink.borrow_mut().get_mut(index) {
                                    let _ = slot.insert(bounds);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .h(px(0.0)),
                    )
                    .child(menu.title)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.open_menu = if this.open_menu == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                            cx.notify();
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The open menu's dropdown, hung under its title.
    fn menu_dropdown(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let index = self.open_menu?;
        let menu = menus::menus().into_iter().nth(index)?;
        let bounds = self.menu_bounds.borrow().get(index).copied().flatten()?;
        let tokens = self.tokens;
        let x = f32::from(bounds.origin.x);
        let y = f32::from(bounds.origin.y) + f32::from(bounds.size.height) + 2.0;

        let mut card = div()
            .flex()
            .flex_col()
            .py_1()
            .min_w(px(220.0))
            .rounded_md()
            .border_1()
            .border_color(rgb(tokens.border))
            .bg(rgb(tokens.panel))
            .shadow_lg();

        let items = menu.items.clone();

        for item in items {
            if item.is_separator() {
                card = card.child(div().my_1().h(px(1.0)).bg(rgb(tokens.border)));
                continue;
            }
            let command = item.command;
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_6()
                    .px_3()
                    .h(px(24.0))
                    .text_size(px(12.5))
                    .text_color(rgb(tokens.text))
                    .hover(|row| row.bg(rgb(tokens.panel2)))
                    .child(item.label)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(tokens.muted))
                            .child(item.keys),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _event, _window, cx| {
                            this.open_menu = None;
                            this.run_command(command, cx);
                            cx.notify();
                        }),
                    ),
            );
        }

        if index == 0 {
            // Recent projects are data, not menu text: they get real handlers
            // rather than a command id that would have to encode a path.
            let recent: Vec<std::path::PathBuf> = self
                .settings
                .recent_projects
                .iter()
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_dir())
                .take(5)
                .collect();
            if !recent.is_empty() {
                card = card.child(div().my_1().h(px(1.0)).bg(rgb(tokens.border)));
            }
            for path in recent {
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                let target = path.clone();
                card = card.child(
                    div()
                        .px(px(10.0))
                        .h(px(24.0))
                        .flex()
                        .items_center()
                        .text_size(px(12.5))
                        .text_color(rgb(tokens.muted))
                        .hover(|row| row.bg(rgb(tokens.panel2)))
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _event, _window, cx| {
                                this.open_menu = None;
                                this.open_project(target.clone(), cx);
                                cx.notify();
                            }),
                        ),
                );
            }
        }

        Some(
            deferred(
                anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .position(point(px(x), px(y)))
                    .snap_to_window_with_margin(px(6.0))
                    .child(card),
            )
            .into_any_element(),
        )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;

        if self.sidebar_pane == SidebarPane::Lint {
            let (spelling, grammar) = lint_view::counts(&self.lint_diagnostics);
            let mut rows = Vec::new();
            for row in self.lint_rows.iter() {
                let line = row.line;
                let colour = if row.kind.contains("spell") {
                    tokens.error
                } else {
                    tokens.warn
                };
                let mut entry = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(tokens.border))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgb(colour))
                                    .child(row.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgb(tokens.text))
                                    .child(row.message.clone()),
                            ),
                    );
                if let Some(fix) = row.fixes.first() {
                    entry = entry.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(tokens.muted))
                            .child(format!("→ {fix}")),
                    );
                }
                rows.push(entry.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _event, _window, cx| {
                        this.jump_to_line(line);
                        cx.notify();
                    }),
                ));
            }

            return div()
                .w(px(240.0))
                .flex()
                .flex_col()
                .bg(rgb(tokens.panel))
                .border_r_1()
                .border_color(rgb(tokens.border))
                .child(self.sidebar_head(
                    "Lint",
                    Some(&format!("{spelling} spelling · {grammar} grammar")),
                    false,
                    cx,
                ))
                .child(
                    div()
                        .id("lint-list")
                        .flex_1()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.lint_scroll)
                        .when(rows.is_empty(), |list| {
                            list.child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .text_size(px(12.0))
                                    .text_color(rgb(tokens.muted))
                                    .child(if self.buffer.is_some() {
                                        "Nothing to report"
                                    } else {
                                        "Open a document"
                                    }),
                            )
                        })
                        .children(rows),
                );
        }

        if self.sidebar_pane == SidebarPane::Outline {
            let mut rows = Vec::new();
            for entry in self.outline.iter() {
                let path = entry.path.clone();
                let line = entry.line as usize;
                let label = entry.title.clone();
                let indent = 8.0 + panels::outline_indent(entry.level);
                rows.push(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .h(px(22.0))
                        .pl(px(indent))
                        .pr_2()
                        .text_size(px(12.0))
                        .text_color(rgb(tokens.text))
                        .hover(|row| row.bg(rgb(tokens.panel2)))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(rgb(tokens.muted))
                                .child(format!("L{}", entry.line)),
                        )
                        .child(div().overflow_hidden().child(label))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this: &mut Latexpad, _event, _window, cx| {
                                // The outline spans files, so a heading in
                                // another document opens it first.
                                let target = std::path::PathBuf::from(&path);
                                if this.buffer.as_ref().map(|b| &b.path) != Some(&target) {
                                    this.open_document(target, cx);
                                }
                                this.jump_to_line(line);
                                cx.notify();
                            }),
                        ),
                );
            }
            return div()
                .w(px(240.0))
                .flex()
                .flex_col()
                .bg(rgb(tokens.panel))
                .border_r_1()
                .border_color(rgb(tokens.border))
                .child(self.sidebar_head(
                    "Outline",
                    Some("Sections, chapters and subsections."),
                    false,
                    cx,
                ))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .when(rows.is_empty(), |list| {
                            list.child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .text_size(px(12.0))
                                    .text_color(rgb(tokens.muted))
                                    .child("No headings"),
                            )
                        })
                        .children(rows),
                );
        }

        if self.sidebar_pane == SidebarPane::Search {
            return div()
                .w(px(240.0))
                .flex()
                .flex_col()
                .bg(rgb(tokens.panel))
                .border_r_1()
                .border_color(rgb(tokens.border))
                .child(self.sidebar_head(
                    "Search",
                    Some("Every .tex, .bib, .sty and .cls file."),
                    false,
                    cx,
                ))
                .child(
                    // The query is drawn as a row rather than a text field: the
                    // app already owns the keyboard while the editor has focus,
                    // so a second input widget would need its own focus ring.
                    div()
                        .mx_2()
                        .mb_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(tokens.bg))
                        .border_1()
                        .border_color(rgb(tokens.border))
                        .text_size(px(12.0))
                        .child(if self.search_query.is_empty() {
                            div().text_color(rgb(tokens.muted)).child("Type to search")
                        } else {
                            div().child(format!("{}▏", self.search_query))
                        }),
                )
                .child({
                    let mut rows = Vec::new();
                    // Grouping, capping and the UTF-16 arithmetic all come from
                    // `panels`, which is where they are tested; this only wraps
                    // them in elements and attaches the jump.
                    for (path, hits) in panels::grouped(panels::capped(&self.search_hits)) {
                        let name = panels::file_label(path).to_string();
                        let total = panels::total_matches(&hits);
                        rows.push(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .px_3()
                                .pt_2()
                                .pb_1()
                                .text_size(px(10.5))
                                .text_color(rgb(tokens.muted))
                                .child(name)
                                .child(format!("{total}")),
                        );
                        for hit in hits {
                            let file = path.to_string();
                            let line = hit.line as usize;
                            let (before, matched, after) = {
                                let (start, end) = panels::highlight_ranges(hit);
                                panels::split_preview(&hit.preview, start, end)
                            };
                            rows.push(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap_2()
                                    .items_center()
                                    .px_3()
                                    .h(px(22.0))
                                    .text_size(px(11.5))
                                    .text_color(rgb(tokens.text))
                                    .hover(|row| row.bg(rgb(tokens.panel2)))
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(rgb(tokens.muted))
                                            .child(format!("{}", hit.line)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .overflow_hidden()
                                            .child(before.to_string())
                                            .child(
                                                div()
                                                    .text_color(rgb(tokens.accent))
                                                    .child(matched.to_string()),
                                            )
                                            .child(after.to_string()),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this: &mut Latexpad, _event, _window, cx| {
                                                let target = std::path::PathBuf::from(&file);
                                                if this.buffer.as_ref().map(|b| &b.path)
                                                    != Some(&target)
                                                {
                                                    this.open_document(target, cx);
                                                }
                                                this.jump_to_line(line);
                                                cx.notify();
                                            },
                                        ),
                                    ),
                            );
                        }
                    }
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .when(self.search_hits.is_empty(), |list| {
                            list.child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .text_size(px(11.5))
                                    .text_color(rgb(tokens.muted))
                                    .child(if self.search_query.is_empty() {
                                        "Type to search the project"
                                    } else {
                                        "No matches"
                                    }),
                            )
                        })
                        .children(rows)
                });
        }

        let entries = self.entries.clone();
        let title = self
            .root
            .as_ref()
            .and_then(|root| {
                root.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "no project".to_string());

        let list = uniform_list(
            "tree",
            entries.len(),
            cx.processor(move |_this, range: std::ops::Range<usize>, _window, cx| {
                let mut rows = Vec::with_capacity(range.len());
                for ix in range {
                    let entry = &entries[ix];
                    let color = if entry.is_dir {
                        tokens.text
                    } else {
                        tokens.muted
                    };
                    let target = entry.path.clone();
                    let openable = entry.is_document();
                    rows.push(
                        div()
                            .flex()
                            .flex_row()
                            .h(px(24.0))
                            .items_center()
                            .pl(px(10.0 + entry.depth as f32 * 12.0))
                            .text_size(px(12.5))
                            .text_color(rgb(color))
                            .when(openable, |row| {
                                // Only documents are clickable: a folder row
                                // that silently did nothing would read as a bug.
                                row.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener({
                                        let target = target.clone();
                                        move |this, _event, _window, cx| {
                                            if this.buffer.as_ref().map(|b| &b.path)
                                                != Some(&target)
                                            {
                                                this.open_document(target.clone(), cx);
                                            }
                                        }
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener({
                                        let target = target.clone();
                                        move |this, event, _window, cx| {
                                            let path = target.clone();
                                            let items = vec![
                                                ("Open", ContextAction::OpenPath(path.clone())),
                                                (
                                                    "Compile this file",
                                                    ContextAction::CompilePath(path.clone()),
                                                ),
                                                (
                                                    "Copy Path",
                                                    ContextAction::CopyPath(path.clone()),
                                                ),
                                                ("Reveal in Files", ContextAction::Reveal(path)),
                                            ];
                                            this.open_context_menu(event, items, cx);
                                        }
                                    }),
                                )
                            })
                            .child(entry.label.clone()),
                    );
                }
                rows
            }),
        )
        .track_scroll(self.tree_scroll.clone())
        .flex_1();

        div()
            .w(px(240.0))
            .flex()
            .flex_col()
            .bg(rgb(tokens.panel))
            .border_r_1()
            .border_color(rgb(tokens.border))
            .child(self.sidebar_head(&title, None, true, cx))
            .child(list)
    }

    /// The preview pane: every page of the compiled PDF, stacked.
    ///
    /// Scrolling is the page navigation. Each page carries its own click handler
    /// so a click maps to the page under the pointer rather than page 1, and
    /// each page reports its own bounds through a zero-height canvas — flex
    /// positioning means those bounds cannot be computed from constants.
    fn preview(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens;
        let pane_w = self.preview_width;
        let _ = window;
        let zoom = self.zoom;
        let count = self.page_count.max(self.pages.len()).max(1);
        let avail = (pane_w - PAGE_INSET * 2.0).max(120.0);
        let shown_w = avail * zoom;

        // Bounds of each page, refreshed every frame by the canvases below.
        let page_bounds = self.page_bounds.clone();
        page_bounds.borrow_mut().resize(self.pages.len(), None);

        // The pages the list will draw, cloned once per frame. `RenderImage` is
        // behind an `Arc`, so this copies pointers, not bitmaps.
        let pages: Vec<(std::sync::Arc<gpui::RenderImage>, f32, f32)> = self
            .pages
            .iter()
            .map(|page| {
                let (width_pt, height_pt) = page.size;
                (
                    page.image.clone(),
                    shown_w * (height_pt / width_pt),
                    width_pt,
                )
            })
            .collect();

        let body: gpui::AnyElement = if pages.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(tokens.muted))
                .child("Compile to see the page")
                .into_any_element()
        } else {
            let items = pages.clone();
            let entity = cx.entity().downgrade();
            let marker = self.sync_marker;
            let bounds_sink = self.page_bounds.clone();
            bounds_sink.borrow_mut().resize(items.len(), None);
            gpui::list(self.page_list.clone(), move |index, _window, _cx| {
                let Some((image, shown_h, width_pt)) = items.get(index).cloned() else {
                    return div().into_any_element();
                };
                let entity = entity.clone();
                let page_marker = marker
                    .filter(|(page, _)| *page == index)
                    .map(|(_, rect)| rect);
                let sink = bounds_sink.clone();
                let click_entity = entity.clone();

                div()
                    .id(("page", index))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .py_2()
                    .w_full()
                    .child(
                        div()
                            .relative()
                            .w(px(shown_w))
                            .h(px(shown_h))
                            .shadow_lg()
                            // Reports this page's box, which is what turns a
                            // window-space click into a page-space one.
                            .child(
                                canvas(
                                    move |bounds, _window, _cx| {
                                        if let Some(slot) = sink.borrow_mut().get_mut(index) {
                                            let _ = slot.insert(bounds);
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(px(shown_w))
                                .h(px(shown_h)),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                move |event: &MouseDownEvent, _window, cx| {
                                    let origin = click_entity
                                        .update(cx, |this, _cx| {
                                            this.page_bounds.borrow().get(index).copied().flatten()
                                        })
                                        .ok()
                                        .flatten()
                                        .map(|bounds| bounds.origin);
                                    let Some(origin) = origin else { return };
                                    let local = (
                                        f32::from(event.position.x) - f32::from(origin.x),
                                        f32::from(event.position.y) - f32::from(origin.y),
                                    );
                                    let _ = click_entity.update(cx, |this, cx| {
                                        this.jump_to_source(index, local, (shown_w, shown_h), cx);
                                    });
                                },
                            )
                            .child(gpui::img(image).w(px(shown_w)).h(px(shown_h)))
                            // The marker is a *later* sibling than the image:
                            // children paint in order, and a box painted before
                            // the page is a box behind the paper.
                            .when_some(page_marker, |page, rect| {
                                // The forward-search box, painted over the page:
                                // a quad costs nothing and needs no layout.
                                let (x, y, w, h) = rect;
                                page.child(
                                    canvas(
                                        move |bounds, _window, _cx| {
                                            // PDF points -> screen pixels.
                                            let scale = if width_pt > 0.0 {
                                                f32::from(bounds.size.width) / width_pt
                                            } else {
                                                1.0
                                            };
                                            (
                                                bounds.origin,
                                                x * scale,
                                                y * scale,
                                                w * scale,
                                                h * scale,
                                            )
                                        },
                                        move |_bounds, (origin, x, y, w, h), window, _cx| {
                                            let bounds = Bounds {
                                                origin: origin + point(px(x), px(y)),
                                                size: size(px(w.max(6.0)), px(h.max(6.0))),
                                            };
                                            window.paint_quad(gpui::quad(
                                                bounds,
                                                gpui::Corners::default(),
                                                gpui::rgba(0x89b4fa40),
                                                gpui::Edges::all(px(1.5)),
                                                rgb(tokens.accent),
                                                gpui::BorderStyle::default(),
                                            ));
                                        },
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .w(px(shown_w))
                                    .h(px(shown_h)),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .flex_1()
            .into_any_element()
        };

        div()
            .w(px(pane_w))
            .flex_none()
            .flex()
            .flex_col()
            .relative()
            // GPUI does not clip children by default: without this a zoomed page
            // paints straight over the editor instead of staying in its pane.
            .overflow_hidden()
            .bg(rgb(tokens.panel2))
            .border_l_1()
            .border_color(rgb(tokens.border))
            .child(body)
            // The zoom control floats over the page, top-right, as in the
            // webview: a strip above the page would push the paper down every
            // time the pane was used.
            .child(
                div()
                    .absolute()
                    .top(px(10.0))
                    .right(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .p(px(3.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(rgb(tokens.border))
                    .bg(rgb(tokens.panel))
                    .shadow_md()
                    .child(
                        div()
                            .px(px(6.0))
                            .text_size(px(11.0))
                            .text_color(rgb(tokens.muted))
                            .child(format!("{} of {}", self.pages.len().max(1), count)),
                    )
                    .child(zoom_button(tokens, "zoom-out", "\u{2212}", cx))
                    .child(
                        div()
                            .id("zoom-reset")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .text_size(px(12.0))
                            .text_color(rgb(tokens.text))
                            .hover(|button| button.bg(rgb(tokens.panel2)))
                            .child(format!("{:.0}%", self.zoom * 100.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _event, _window, cx| {
                                    this.run_command("zoom.fit_width", cx);
                                }),
                            ),
                    )
                    .child(zoom_button(tokens, "zoom-in", "+", cx)),
            )
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;

        // The prompt bar owns the keyboard while it is open: a find field that
        // types into the document behind it is a find field that corrupts it.
        if self.prompt_key(event, cx) {
            return;
        }
        // The wizard owns the keyboard while it is open, for the same reason.
        if self.table_wizard.is_some() && self.table_key(event, cx) {
            return;
        }

        if modifiers.control {
            match key {
                "f" => {
                    self.open_prompt(PromptKind::Find, cx);
                    return;
                }
                "g" => {
                    self.open_prompt(PromptKind::GotoLine, cx);
                    return;
                }
                "l" => {
                    self.locate_in_pdf(cx);
                    return;
                }
                "F" => {
                    self.sidebar_open = true;
                    self.sidebar_pane = SidebarPane::Search;
                    cx.notify();
                }
                "t" => self.cycle_theme(cx),
                "p" => self.open_palette(cx),
                "s" => self.save(cx),
                "enter" => self.compile(cx),
                "q" => cx.quit(),
                "b" if modifiers.shift => {
                    // Shift+B is bold; plain B is the sidebar, as in the
                    // webview build — the menu and the palette say so too.
                    self.run_command("format.bold", cx);
                }
                "i" if modifiers.shift => {
                    self.run_command("format.italic", cx);
                }
                "b" => {
                    self.sidebar_open = !self.sidebar_open;
                    cx.notify();
                }
                "=" | "plus" => {
                    self.zoom = (self.zoom * 1.1).min(4.0);
                    self.schedule_preview(cx);
                    cx.notify();
                }
                "-" => {
                    self.zoom = (self.zoom / 1.1).max(0.25);
                    self.schedule_preview(cx);
                    cx.notify();
                }
                "a" => {
                    if let Some(buffer) = self.buffer.as_mut() {
                        buffer.select_all();
                    }
                }
                "c" => {
                    if let Some(text) = self
                        .buffer
                        .as_ref()
                        .and_then(|buffer| buffer.selected_text())
                    {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                    }
                }
                "x" => {
                    if let Some(text) = self
                        .buffer
                        .as_ref()
                        .and_then(|buffer| buffer.selected_text())
                    {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                        if let Some(buffer) = self.buffer.as_mut() {
                            buffer.delete_selection();
                        }
                    }
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        if let Some(buffer) = self.buffer.as_mut() {
                            buffer.insert(&text);
                        }
                    }
                }
                "z" => {
                    if let Some(buffer) = self.buffer.as_mut() {
                        if modifiers.shift {
                            buffer.redo();
                        } else {
                            buffer.undo();
                        }
                    }
                }
                _ => {}
            }
            self.follow_cursor();
            return;
        }

        // While the search section is open the keyboard belongs to the query,
        // not the document: a stray letter must not edit the file behind it.
        if self.sidebar_open && self.sidebar_pane == SidebarPane::Search {
            match key {
                "backspace" => {
                    self.search_query.pop();
                }
                "escape" => self.sidebar_open = false,
                "enter" => {}
                _ => {
                    if let Some(text) = event.keystroke.key_char.as_deref() {
                        self.search_query.push_str(text);
                    }
                }
            }
            self.run_search(cx);
            return;
        }

        // The palette takes every key while it is up: a stray letter must not
        // edit the document behind it.
        if self.palette_open {
            match key {
                "escape" => self.palette_open = false,
                "enter" => {
                    let id = self
                        .palette_ranked
                        .get(self.palette_active)
                        .and_then(|index| palette::commands().get(*index))
                        .map(|command| command.id.to_string());
                    self.palette_open = false;
                    if let Some(id) = id {
                        self.run_command(&id, cx);
                    }
                }
                "down" => {
                    let count = self.palette_ranked.len().min(12);
                    if count > 0 {
                        self.palette_active = (self.palette_active + 1) % count;
                    }
                }
                "up" => {
                    self.palette_active = self.palette_active.saturating_sub(1);
                }
                "backspace" => {
                    self.palette_query.pop();
                    self.refresh_palette();
                }
                _ => {
                    if let Some(text) = event.keystroke.key_char.as_deref() {
                        if !modifiers.control {
                            self.palette_query.push_str(text);
                            self.refresh_palette();
                        }
                    }
                }
            }
            cx.notify();
            return;
        }

        // While the list is open it owns the navigation keys, and Tab accepts
        // instead of indenting — the same trade the webview build made when it
        // put the completion binding ahead of the indentation one.
        if self.completions_open {
            match key {
                "tab" | "enter" => {
                    self.accept_completion(cx);
                    return;
                }
                "down" => {
                    let count = self.completion_items.len();
                    if count > 0 {
                        self.completion_active = (self.completion_active + 1) % count;
                    }
                    cx.notify();
                    return;
                }
                "up" => {
                    self.completion_active = self.completion_active.saturating_sub(1);
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.completions_open = false;
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        let extend = modifiers.shift;
        let Some(buffer) = self.buffer.as_mut() else {
            return;
        };
        match key {
            "backspace" => buffer.backspace(),
            "delete" => buffer.delete_forward(),
            "left" => buffer.move_left(extend),
            "right" => buffer.move_right(extend),
            "up" => buffer.move_vertical(-1, extend),
            "down" => buffer.move_vertical(1, extend),
            "home" => buffer.move_home(extend),
            "end" => buffer.move_end(extend),
            "enter" => buffer.insert("\n"),
            "tab" => buffer.insert("  "),
            "escape" => {}
            _ => {
                // `key_char` is the character the layout produced, which is what
                // makes non-US keyboards type the right thing. IME composition
                // is still to come (lane 1), so a compose key types nothing.
                if let Some(text) = event.keystroke.key_char.as_deref() {
                    buffer.insert(text);
                }
            }
        }
        self.follow_cursor();
        self.refresh_completions();
    }
}

/// The query behind the caret, if the caret sits in a position where
/// completions make sense: the letters after the last backslash, or the
/// environment name after `\begin{`.
fn completion_query(before: &str) -> Option<(usize, &str)> {
    if let Some(index) = before.rfind("\\begin{") {
        let query = &before[index + "\\begin{".len()..];
        if !query.is_empty() && query.chars().all(|c| c.is_ascii_alphanumeric() || c == '*') {
            return Some((index + "\\begin{".len(), query));
        }
    }
    let index = before.rfind('\\')?;
    let query = &before[index + 1..];
    // `\\` is a line break and a bare backslash is silence: neither opens a list.
    if query.is_empty() || !query.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some((index + 1, query))
}

/// The completion card: the rows, drawn once and placed by `completion_popup`.
///
/// It is attached *inside* the caret's row, so `anchored`'s default `Local`
/// position mode measures from that row — which is exactly the origin the
/// popup wants. Anchoring in window coordinates measured from the deferred
/// element's own place in the tree (after the status bar) and put the card at
/// the bottom of the window instead.
///
/// The x offset uses a constant advance: gpui 0.2.2 keeps `TextSystem::font_id`
/// private, so a view cannot measure the font. 13 px Hack advances 7.8 px per
/// character (0.6 em), which is exact for the editor's own font.
fn completion_card(
    tokens: ThemeTokens,
    items: &[&'static completions::Item],
    active: usize,
) -> impl IntoElement {
    let mut card = div()
        .w(px(300.0))
        .flex()
        .flex_col()
        .py_1()
        .bg(rgb(tokens.panel))
        .border_1()
        .border_color(rgb(tokens.border))
        .rounded_md()
        .shadow_lg();
    for (index, item) in items.iter().enumerate() {
        let is_active = index == active;
        card = card.child(
            div()
                .flex()
                .flex_row()
                .h(px(22.0))
                .px_2()
                .gap_3()
                .items_center()
                .when(is_active, |row| row.bg(rgb(tokens.selection)))
                .child(
                    div()
                        .flex_1()
                        .font_family(MONO)
                        .text_size(px(12.5))
                        .child(item.label),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(tokens.muted))
                        .child(item.detail),
                ),
        );
    }

    card
}

/// One run of source text, in the editor's monospace font.
fn source_text(text: &str, color: u32) -> gpui::Div {
    div()
        .font_family(MONO)
        .text_size(px(14.0))
        .text_color(rgb(color))
        .child(text.to_string())
}

/// The caret: a bar the height of a row's text, drawn inside the run so its
/// position needs no text measurement (see the row builder in `render`).
fn caret_bar(tokens: ThemeTokens) -> impl IntoElement {
    // The full height of the row, in the text colour: a short accent stub reads
    // as a bullet, not as an I-beam, and a caret is a place between characters,
    // not an ornament in the palette's accent.
    div().w(px(1.5)).h(px(ROW_H)).bg(rgb(tokens.text))
}

/// Page count before the first render, read from the PDF bytes: `/Type /Page`
/// markers minus the `/Pages` tree node. It only labels the pane while the
/// renderer is still working; `pdf::render_page` reports the real count.
fn count_pages(pdf: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(pdf);
    let pages = text.matches("/Type /Page").count();
    let trees = text.matches("/Type /Pages").count();
    (pages.saturating_sub(trees) + text.matches("/Type/Page").count()) as u32
}

fn main() {
    Application::new()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            // Harper builds its dictionary on the first call, which takes seconds.
            // Doing it now, in the background, means the first real lint does not
            // pay that cost while the author is typing.
            cx.background_executor()
                .spawn(async {
                    let _ = latexpad_core::latex_lint::lint_latex("");
                })
                .detach();

            // The window opens where it was left: a remembered size is the one the
            // author already arranged their desktop around.
            let (start_w, start_h) = {
                let saved = settings::Settings::path()
                    .map(|path| settings::Settings::load(&path))
                    .unwrap_or_default();
                (saved.window_width, saved.window_height)
            };
            let bounds = Bounds::centered(None, size(px(start_w), px(start_h)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_decorations: Some(WindowDecorations::Client),
                    window_background: WindowBackgroundAppearance::Transparent,
                    window_min_size: Some(size(px(720.0), px(480.0))),
                    app_id: Some("latexpad".to_string()),
                    ..Default::default()
                },
                |_window, cx| cx.new(Latexpad::new),
            )
            .expect("open the main window");
            cx.activate(true);

            // A probe that drives the real view: it edits, undoes, saves and
            // compiles, then prints what happened. The GUI is on screen for the
            // duration, so it runs in a dev build only.
            if std::env::var_os("LATEXPAD_PROBE").is_some() {
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    let _ = cx.update(probe);
                })
                .detach();
            }
        });
}

/// `LATEXPAD_PROBE=1` — the same idea as the webview build's dev hooks: drive
/// the real view, print the result, so behaviour is checked by running it
/// rather than by looking at it.
///
/// Every step reads the buffer back and prints a boolean, and the probe undoes
/// its own edits until the document matches what it captured at the start — a
/// fixed number of undos is wrong the moment an edit coalesces differently,
/// and a probe that leaves text in a fixture is a probe that writes to the
/// user's file.
fn probe(cx: &mut App) {
    let Some(window) = cx.windows().into_iter().next() else {
        return;
    };
    let Some(view) = window.downcast::<Latexpad>() else {
        return;
    };

    let _ = view.update(cx, |this, _window, cx| {
        let Some(before) = this.buffer.as_ref().map(|buffer| buffer.text()) else {
            println!("PROBE: no document open");
            return;
        };
        let path = this
            .buffer
            .as_ref()
            .map(|buffer| buffer.path.display().to_string())
            .unwrap_or_default();
        let lines = this
            .buffer
            .as_ref()
            .map(|buffer| buffer.line_count())
            .unwrap_or(0);
        println!("PROBE document={path} lines={lines}");

        // Diagnostic panels are exclusive: opening one closes the other.
        this.problems = compile_log::Summary {
            problems: vec![compile_log::Problem {
                file: Some("main.tex".to_string()),
                line: Some(3),
                message: "Undefined control sequence".to_string(),
                severity: compile_log::Severity::Error,
            }],
            errors: 1,
            ..Default::default()
        };
        this.problems_open = true;
        this.sidebar_pane = SidebarPane::Files;
        let panel_start = (format!("{:?}", this.sidebar_pane), this.problems_open);
        this.open_lint_pane();
        let panel_lint = (format!("{:?}", this.sidebar_pane), this.problems_open);
        this.show_problems();
        let panel_problems = (format!("{:?}", this.sidebar_pane), this.problems_open);
        println!(
            "PROBE panels start={panel_start:?} lint={panel_lint:?} problems={panel_problems:?}"
        );
        this.problems = compile_log::Summary::default();
        this.sidebar_pane = SidebarPane::Files;

        // 1. an insertion at the top lands, and undo puts the text back
        if let Some(buffer) = this.buffer.as_mut() {
            buffer.move_to(Point::new(0, 0), false);
            buffer.insert("% probe\n");
        }
        let inserted = this
            .buffer
            .as_ref()
            .map(|buffer| buffer.text().starts_with("% probe\n"))
            .unwrap_or(false);
        println!("PROBE inserted_line0={inserted}");
        if let Some(buffer) = this.buffer.as_mut() {
            buffer.undo();
        }
        println!(
            "PROBE undo_restored={}",
            this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before.clone())
        );

        // 2. a command query opens the list, and accepting it inserts the snippet
        if let Some(buffer) = this.buffer.as_mut() {
            buffer.move_end(false);
            buffer.insert("\\sec");
        }
        this.refresh_completions();
        println!(
            "PROBE completions_open={} first={:?}",
            this.completions_open,
            this.completion_items.first().map(|item| item.label)
        );
        let accepted = this.completions_open;
        if accepted {
            this.accept_completion(cx);
        }
        println!(
            "PROBE completion_inserted={}",
            accepted
                && this
                    .buffer
                    .as_ref()
                    .map(|buffer| buffer.text().contains("\\section{"))
                    .unwrap_or(false)
        );
        // Undo until the text matches: each edit's coalescing is an
        // implementation detail, so the probe asks for the invariant, not for
        // one keystroke's worth of undo.
        for _ in 0..12 {
            if this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before.clone()) {
                break;
            }
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.undo();
            }
        }
        println!(
            "PROBE restored={}",
            this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before.clone())
        );

        // 3. a click places the caret: same maths the mouse handler uses, with
        // the x expressed the way a pointer reports it (window coordinates).
        let pane_x = this
            .source_bounds
            .borrow()
            .map(|bounds| f32::from(bounds.origin.x))
            .unwrap_or(0.0);
        // Aim at the middle of cell 5, using the *measured* text origin, the
        // way a pointer would: this is the click path, not the caret API.
        let origin = this.text_origin.get().unwrap_or(pane_x);
        let advance = this.char_advance.get();
        // A third of the way into cell 5: unambiguously that cell.
        this.place_caret(2, origin + 5.3 * advance, cx);
        if let Some(buffer) = this.buffer.as_ref() {
            println!(
                "PROBE click_caret line={} col={}",
                buffer.cursor.line + 1,
                buffer.caret_chars()
            );
        }

        // 4. clipboard: what is already there, then a round-trip
        let initial = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        println!(
            "PROBE clipboard_initial={:?}",
            &initial[..initial.len().min(24)]
        );
        if let Some(buffer) = this.buffer.as_mut() {
            buffer.select_all();
        }
        let selected = this
            .buffer
            .as_ref()
            .and_then(|buffer| buffer.selected_text())
            .unwrap_or_default();
        // The write itself is only exercised by a real key press: gpui's Wayland
        // clipboard needs the serial from a key event, so a probe cannot fake a
        // copy. What is provable here is the text a Ctrl+C would hand over.
        println!("PROBE clipboard selected={}", selected.len());
        if let Some(buffer) = this.buffer.as_mut() {
            buffer.move_to(editor::Point::new(0, 0), false);
        }

        // 4a-bis. fold-all and unfold-all
        this.run_command("fold.all", cx);
        let rows_all = this.visible.len();
        let folded_all = this.folded.len();
        this.run_command("fold.none", cx);
        let rows_none = this.visible.len();
        println!(
            "PROBE fold_all folded={folded_all} rows={rows_all} rows_after_unfold={rows_none}"
        );

        // 4b. folding: the document environment folds, and collapsing it hides rows
        this.refresh_folds();
        let fold_count = this.folds.len();
        let full_rows = this.visible.len();
        let biggest = this
            .folds
            .iter()
            .max_by_key(|range| range.end_line - range.start_line)
            .cloned();
        let mut collapsed_rows = full_rows;
        let mut collapsed_label = String::new();
        if let Some(range) = biggest {
            collapsed_label = range.label.clone();
            this.toggle_fold(range.start_line);
            collapsed_rows = this.visible.len();
            this.toggle_fold(range.start_line);
        }
        println!(
            "PROBE folds count={fold_count} rows_before={full_rows} rows_after={collapsed_rows} biggest={collapsed_label:?}"
        );

        // 4c. prompt bar: find selects its first match, goto moves the caret
        this.open_prompt(PromptKind::Find, cx);
        if let Some(prompt) = this.prompt.as_mut() {
            prompt.value = "section".to_string();
        }
        this.refresh_prompt_matches();
        this.apply_prompt_match();
        let (found_line, found_count, found_selected) = (
            this.prompt.as_ref().and_then(|prompt| prompt.matches.first().map(|m| m.0)),
            this.prompt.as_ref().map(|prompt| prompt.matches.len()).unwrap_or(0),
            this.buffer.as_ref().and_then(|buffer| buffer.selected_text()),
        );
        this.commit_prompt(cx);
        let stepped = this.prompt.as_ref().map(|prompt| prompt.active).unwrap_or(0);
        println!(
            "PROBE prompt find matches={found_count} first_line={:?} selected={:?} stepped_to={stepped}",
            found_line.map(|line| line + 1),
            found_selected
        );
        this.prompt = None;

        this.open_prompt(PromptKind::GotoLine, cx);
        if let Some(prompt) = this.prompt.as_mut() {
            prompt.value = "40".to_string();
        }
        this.commit_prompt(cx);
        println!(
            "PROBE prompt goto line={} prompt_open={}",
            this.buffer.as_ref().map(|buffer| buffer.cursor.line + 1).unwrap_or(0),
            this.prompt.is_some()
        );

        // 4c-bis. tabs: open a second document, edit it, switch away and back
        let main_path = this.buffer.as_ref().map(|buffer| buffer.path.clone());
        let section = main_path
            .as_ref()
            .and_then(|path| path.parent().map(|parent| parent.join("sections/discussion.tex")));
        let mut tab_report = String::from("no second document");
        if let Some(section) = section.filter(|path| path.is_file()) {
            this.open_document(section.clone(), cx);
            let opened = this.tabs.len();
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.insert("% probe edit\n");
            }
            if let Some(main) = main_path.clone() {
                this.activate_tab(&main, cx);
            }
            this.activate_tab(&section, cx);
            let kept = this
                .buffer
                .as_ref()
                .map(|buffer| buffer.text().contains("probe edit"))
                .unwrap_or(false);
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.undo();
            }
            let dirty = this.buffer.as_ref().map(|buffer| buffer.dirty).unwrap_or(false);
            if dirty {
                if let Some(buffer) = this.buffer.as_mut() {
                    let _ = buffer.save();
                }
            }
            let active_index = this.tabs.iter().position(|path| path == &section);
            if let Some(index) = active_index {
                this.close_tab(index, cx);
            }
            tab_report = format!(
                "tabs_after_open={opened} edit_kept={kept} tabs_after_close={}",
                this.tabs.len()
            );
            if let Some(main) = main_path.clone() {
                this.activate_tab(&main, cx);
            }
        }
        println!("PROBE tabs {tab_report}");
        println!(
            "PROBE split split={} second={:?} tabs={:?}",
            this.split,
            this.split_document,
            this.tabs
                .iter()
                .map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
        );

        // 4d. save as: a new file appears and opens, then the original is back
        let original = this.buffer.as_ref().map(|buffer| buffer.path.clone());
        this.open_prompt(PromptKind::SaveAs, cx);
        if let Some(prompt) = this.prompt.as_mut() {
            prompt.value = "probe-copy.tex".to_string();
        }
        this.commit_prompt(cx);
        let copy_created = this
            .buffer
            .as_ref()
            .map(|buffer| buffer.path.ends_with("probe-copy.tex"))
            .unwrap_or(false);
        if let Some(copy) = this.buffer.as_ref().map(|buffer| buffer.path.clone()) {
            let _ = std::fs::remove_file(copy);
        }
        if let Some(original) = original {
            this.open_document(original, cx);
        }
        println!("PROBE save_as copy_created={copy_created}");

        // 5. the editing commands, each undone back to the text it started with
        if this.buffer.is_some() {
            let before = this.buffer.as_ref().map(|buffer| buffer.text()).unwrap_or_default();

            // bold around a selected word
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.select_range(2, 0, 14);
            }
            this.run_command("format.bold", cx);
            let bolded = this
                .buffer
                .as_ref()
                .map(|buffer| buffer.line(2).contains("\\textbf{"))
                .unwrap_or(false);

            // a comment toggled on, then off again
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.select_range(2, 0, 0);
            }
            this.run_command("edit.comment", cx);
            let commented = this
                .buffer
                .as_ref()
                .map(|buffer| buffer.line(2).trim_start().starts_with('%'))
                .unwrap_or(false);
            this.run_command("edit.comment", cx);
            let uncommented = this
                .buffer
                .as_ref()
                .map(|buffer| !buffer.line(2).trim_start().starts_with('%'))
                .unwrap_or(false);

            // two lines to a bulleted list
            if let Some(buffer) = this.buffer.as_mut() {
                buffer.select_range(2, 0, 0);
                buffer.move_vertical(1, true);
            }
            this.run_command("list.bullet", cx);
            let listed = this
                .buffer
                .as_ref()
                .map(|buffer| {
                    (0..buffer.line_count()).any(|line| buffer.line(line).contains("\\begin{itemize}"))
                        && (0..buffer.line_count()).any(|line| buffer.line(line).contains("\\item "))
                })
                .unwrap_or(false);

            // a citation leaves the caret inside its braces
            for _ in 0..12 {
                if this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before.clone()) {
                    break;
                }
                if let Some(buffer) = this.buffer.as_mut() {
                    buffer.undo();
                }
            }
            this.run_command("insert.citation", cx);
            let cited = this
                .buffer
                .as_ref()
                .map(|buffer| {
                    buffer.line(buffer.cursor.line).contains("\\cite{}")
                        && buffer.caret_chars() < buffer.line(buffer.cursor.line).len()
                })
                .unwrap_or(false);

            for _ in 0..12 {
                if this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before.clone()) {
                    break;
                }
                if let Some(buffer) = this.buffer.as_mut() {
                    buffer.undo();
                }
            }
            let restored_edits = this.buffer.as_ref().map(|buffer| buffer.text()) == Some(before);
            println!(
                "PROBE edit_commands bold={bolded} comment={commented} uncomment={uncommented} list={listed} cite={cited} restored={restored_edits}"
            );
        }

        // 6. the palette ranks through the view's own state
        this.open_palette(cx);
        this.palette_query = "cmp".to_string();
        this.refresh_palette();
        println!(
            "PROBE palette_top={:?} rows={}",
            this.palette_ranked
                .first()
                .and_then(|index| palette::commands().get(*index))
                .map(|command| command.id),
            this.palette_ranked.len()
        );
        this.palette_open = false;
        let theme_before = this.theme.id;
        this.run_command("theme.next", cx);
        println!(
            "PROBE palette_dispatch theme_changed={} to={}",
            this.theme.id != theme_before,
            this.theme.id
        );
        let open_before = this.sidebar_open;
        this.run_command("sidebar.toggle", cx);
        println!(
            "PROBE palette_dispatch sidebar_toggled={}",
            this.sidebar_open != open_before
        );
        this.run_command("sidebar.toggle", cx);
        // Put the theme back: a probe that leaves the app in another palette
        // makes every capture taken afterwards describe the wrong app.
        this.run_command(&format!("theme:{theme_before}"), cx);
        println!("PROBE theme_restored={}", this.theme.id);

        this.compile(cx);
        println!("PROBE compile_started");
        cx.notify();
    });

    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(9000))
            .await;
        let _ = cx.update(|cx| {
            let _ = view.update(cx, |this, _window, _cx| {
                // Dragging: the same call the mouse handler makes, aimed at
                // three quarters down the track.
                let before = this.scroll_view.get().0;
                if let Some((top, height)) = this.editor_box.get() {
                    // The probe has an `App`, not a `Context`; the row maths is
                    // the same one the pointer handler uses.
                    let total = this.visible.len();
                    let (_, shown) = this.scroll_view.get();
                    let fraction = 0.75_f32;
                    let row = (fraction * total as f32 - shown as f32 / 2.0).max(0.0) as usize;
                    let row = row.min(total.saturating_sub(shown));
                    let _ = (top, height);
                    this.scroll_to_row(row);
                }
                println!(
                    "PROBE scroll_before={} requested box={:?}",
                    before,
                    this.editor_box.get()
                );
                // Click mapping: the middle of cell N must land on column N.
                if let Some(origin) = this.text_origin.get() {
                    let advance = this.char_advance.get();
                    let mut results = Vec::new();
                    let text_origin = origin;
                    let len = this
                        .buffer
                        .as_ref()
                        .map(|buffer| buffer.line(0).chars().count())
                        .unwrap_or(0);
                    for col in [0_usize, 3, 10, 20] {
                        let mid = text_origin + col as f32 * advance + advance / 2.0;
                        let left = text_origin + col as f32 * advance;
                        results.push((
                            col,
                            column_at(mid, text_origin, advance, len),
                            column_at(left, text_origin, advance, len),
                            column_at(left + advance - 0.1, text_origin, advance, len),
                        ));
                    }
                    println!(
                        "PROBE click_map origin={origin} advance={advance} results={results:?}"
                    );
                    // A click left of the text is column 0, not a negative cell.
                    println!(
                        "PROBE click_before_text={}",
                        column_at(text_origin - 40.0, text_origin, advance, len)
                    );
                }
                println!(
                    "PROBE scroll view={:?} box={:?} rows={}",
                    this.scroll_view.get(),
                    this.editor_box.get(),
                    this.visible.len()
                );
                println!(
                    "PROBE late pages_rendered={} page_count={}",
                    this.pages.len(),
                    this.page_count
                );
                println!(
                    "PROBE lint_late rows={} diagnostics={} counts={:?} first={:?}",
                    this.lint_rows.len(),
                    this.lint_diagnostics.len(),
                    lint_view::counts(&this.lint_diagnostics),
                    this.lint_rows
                        .first()
                        .map(|row| (row.line, row.message.clone()))
                );
            });
        });
    })
    .detach();

    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(2500))
            .await;
        let _ = cx.update(|cx| {
            let Some(window) = cx.windows().into_iter().next() else {
                return;
            };
            let Some(view) = window.downcast::<Latexpad>() else {
                return;
            };
            let _ = view.update(cx, |this, _window, cx| {
                println!(
                    "PROBE status={} pages={} engine={}",
                    this.status, this.page_count, this.engine
                );
                // SyncTeX: a click a quarter of the way down the page must land
                // on a real source line.
                if let Some(page) = this.pages.first() {
                    let (page_w, page_h) = page.size;
                    let shown_w = (PREVIEW_W - PAGE_INSET * 2.0) * this.zoom;
                    let shown_h = shown_w * (page_h / page_w);
                    let before = this.buffer.as_ref().map(|b| b.cursor.line);
                    this.jump_to_source(0, (shown_w * 0.5, shown_h * 0.25), (shown_w, shown_h), cx);
                    let after = this.buffer.as_ref().map(|b| b.cursor.line);
                    println!(
                        "PROBE synctex line={} moved={} status={}",
                        after.map(|line| line + 1).unwrap_or(0),
                        before != after,
                        this.status
                    );
                }
                println!(
                    "PROBE lint rows={} diagnostics={} counts={:?} first={:?}",
                    this.lint_rows.len(),
                    this.lint_diagnostics.len(),
                    lint_view::counts(&this.lint_diagnostics),
                    this.lint_rows
                        .first()
                        .map(|row| (row.line, row.message.clone()))
                );
                println!(
                    "PROBE pages_rendered={} first_size={:?}",
                    this.pages.len(),
                    this.pages.first().map(|page| page.size)
                );
                // Forward search: caret on a body line, then a box on the page.
                this.jump_to_line(18);
                this.locate_in_pdf(cx);
                println!(
                    "PROBE forward marker={:?} status={} pages={}",
                    this.sync_marker,
                    this.status,
                    this.pages.len()
                );
                // Export: the compiled PDF lands beside the source.
                this.export_pdf(cx);
                let exported = this
                    .buffer
                    .as_ref()
                    .map(|buffer| {
                        let mut path = buffer.path.clone();
                        path.set_extension("pdf");
                        path
                    })
                    .filter(|path| path.is_file());
                println!("PROBE export path={:?} status={}", exported, this.status);
                if let Some(path) = exported {
                    let _ = std::fs::remove_file(path);
                }
                println!("PROBE DONE");
            });
        });
    })
    .detach();
}
