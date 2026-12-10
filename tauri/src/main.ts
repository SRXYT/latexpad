/**
 * Application shell.
 *
 * Owns the document model (open buffers, active file), wires the menu bar, the
 * project tree, the tabs, the editor and the PDF pane to the Rust backend.
 *
 * Every filesystem operation goes through `api.ts` → Tauri commands; nothing
 * here builds paths for the OS.
 */
import { open, save } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
// KaTeX styles are needed app-wide: the hover tooltip renders inside the editor.
import "katex/dist/katex.min.css";

import {
  type CompileResponse,
  type Diagnostic,
  type HistoryEntry,
  type TreeEntry,
  addPersonalWord,
  compileDocument,
  createDocument,
  createFolder,
  duplicateDocument,
  engineAvailability,
  engineStatus,
  exportProjectZip,
  lintDocument,
  listHistory,
  personalWords,
  projectMain,
  projectSettingsLoad,
  projectSettingsSave,
  importFigure,
  importFile,
  importImageBytes,
  importZip,
  pathSize,
  projectBibEntries,
  savePdfCopy,
  projectOutline,
  projectTree,
  readDocument,
  readBinary,
  replaceInProject,
  searchProject,
  removePersonalWord,
  restoreHistory,
  saveDocument,
  saveDocumentVersioned,
  syncForward,
  syncReverse,
  type OutlineEntry,
  type SearchHit,
} from "./api";
import { createEditor, type Editor, type EditorTheme } from "./editor";
import {
  previewKind,
  renderImage,
  renderOther,
  renderPdf,
  type PreviewKind,
} from "./filepreview";
import {
  MATH_SYMBOLS,
  bibEntriesSnapshot,
  latexCompletionSource,
  setBibEntries,
} from "./completions";
import { THEMES, paintTokens, resolveTokens, themeById, type Theme } from "./themes";
import { EditorView } from "@codemirror/view";
import { CompletionContext } from "@codemirror/autocomplete";
import { PdfPane } from "./pdf";
import type { WordHit } from "./pdf";
import { closeModal, confirmAction, openModal, promptText } from "./ui/dialogs";
import {
  closeContextMenu,
  contextMenuOpen,
  showContextMenu,
  type MenuEntry,
} from "./ui/contextmenu";
import { openProjectSettingsDialog } from "./ui/projectsettings";
import { openRecentDialog, recentProjects, rememberProject } from "./ui/recent";
import { openTableWizard } from "./ui/tablewizard";
import { countWords, sectionSpan, statsFor } from "./ui/wordstats";
import { mountMenubar, type Menu } from "./ui/menubar";
import { markActiveOutline, renderOutline } from "./ui/outline";
import { mountPalette, type PaletteItem } from "./ui/palette";
import { markActiveResult, renderSearchResults } from "./ui/search";
import { mountSidebar } from "./ui/sidebar";
import { renderTabs } from "./ui/tabs";
import { loadSettings, saveSettings, SETTINGS_KEY } from "./settings";
import { describeCompile, parseCompileLog, type CompileIssue, type CompileSummary } from "./compilelog";

const el = <T extends HTMLElement>(id: string): T => {
  const node = document.getElementById(id);
  if (!node) throw new Error(`missing element #${id}`);
  return node as T;
};

const ui = {
  menubar: el<HTMLElement>("menubar"),
  compileBtn: el<HTMLButtonElement>("compile-btn"),
  rail: el<HTMLElement>("rail"),
  railButtons: [...document.querySelectorAll<HTMLButtonElement>(".rail-btn")],
  filesPanel: el<HTMLElement>("files-panel"),
  searchPanel: el<HTMLElement>("search-panel"),
  searchInput: el<HTMLInputElement>("search-input"),
  searchStatus: el<HTMLElement>("search-status"),
  searchResults: el<HTMLElement>("search-results"),
  replaceInput: el<HTMLInputElement>("replace-input"),
  replaceAll: el<HTMLButtonElement>("replace-all"),
  outlinePanel: el<HTMLElement>("outline-panel"),
  outlineList: el<HTMLElement>("outline-list"),
  outlineStatus: el<HTMLElement>("outline-status"),
  palette: el<HTMLElement>("palette"),
  paletteInput: el<HTMLInputElement>("palette-input"),
  paletteList: el<HTMLElement>("palette-list"),
  paletteHint: el<HTMLElement>("palette-hint"),
  tabProblems: el<HTMLButtonElement>("tab-problems"),
  tabLog: el<HTMLButtonElement>("tab-log"),
  compileLog: el<HTMLElement>("compile-log"),
  sidebar: el<HTMLElement>("sidebar"),
  sidebarTitle: el<HTMLElement>("sidebar-title"),
  sidebarRefresh: el<HTMLButtonElement>("sidebar-refresh"),
  tree: el<HTMLDivElement>("tree"),
  treeEmpty: el<HTMLParagraphElement>("tree-empty"),
  body: document.querySelector<HTMLElement>(".body") as HTMLElement,
  workspace: el<HTMLElement>("workspace"),
  tabs: el<HTMLDivElement>("tabs"),
  emptyState: el<HTMLDivElement>("empty-state"),
  editorHost: el<HTMLDivElement>("editor"),
  filePreview: el<HTMLDivElement>("file-preview"),
  pdfContainer: el<HTMLDivElement>("pdf-container"),
  grammarPanel: el<HTMLElement>("grammar-panel"),
  grammarResize: el<HTMLElement>("grammar-resize"),
  grammarTitle: el<HTMLElement>("grammar-title"),
  grammarList: el<HTMLUListElement>("grammar-list"),
  grammarClose: el<HTMLButtonElement>("grammar-close"),
  grammarStatus: el<HTMLButtonElement>("grammar-status"),
  grammarIcon: el<HTMLElement>("grammar-icon"),
  grammarLabel: el<HTMLElement>("grammar-label"),
  compileStatus: el<HTMLButtonElement>("compile-status"),
  compileIcon: el<HTMLElement>("compile-icon"),
  compileLabel: el<HTMLElement>("compile-label"),
  problemsPanel: el<HTMLElement>("problems-panel"),
  problemsResize: el<HTMLElement>("problems-resize"),
  problemsTitle: el<HTMLElement>("problems-title"),
  problemsCount: el<HTMLElement>("problems-count"),
  problemsList: el<HTMLUListElement>("problems-list"),
  problemsClose: el<HTMLButtonElement>("problems-close"),
  dictToggle: el<HTMLButtonElement>("dict-toggle"),
  dictView: el<HTMLDivElement>("dict-view"),
  dictInput: el<HTMLInputElement>("dict-input"),
  dictAddBtn: el<HTMLButtonElement>("dict-add-btn"),
  dictList: el<HTMLUListElement>("dict-list"),
  dictEmpty: el<HTMLParagraphElement>("dict-empty"),
  status: el<HTMLElement>("status"),
  engineStatus: el<HTMLElement>("engine-status"),
  cursorStatus: el<HTMLElement>("cursor-status"),
  divider: el<HTMLElement>("divider"),
  titlebar: el<HTMLElement>("titlebar"),
  titlebarTitle: el<HTMLElement>("titlebar-title"),
  winMin: el<HTMLButtonElement>("win-min"),
  winMax: el<HTMLButtonElement>("win-max"),
  winClose: el<HTMLButtonElement>("win-close"),
  tabsWrap: el<HTMLDivElement>("tabs-wrap"),
  pdfZoomBtn: el<HTMLButtonElement>("pdf-zoom-btn"),
  pdfToolbar: el<HTMLElement>("pdf-toolbar"),
  pdfZoomMenu: el<HTMLElement>("pdf-zoom-menu"),
  pdfZoomIn: el<HTMLButtonElement>("pdf-zoom-in"),
  pdfZoomOut: el<HTMLButtonElement>("pdf-zoom-out"),
  pdfZoomInput: el<HTMLInputElement>("pdf-zoom-input"),
  pdfInvert: el<HTMLInputElement>("pdf-invert"),
  pdfPane: el<HTMLElement>("pdf-pane"),
  pdfFind: el<HTMLElement>("pdf-find"),
  pdfFindInput: el<HTMLInputElement>("pdf-find-input"),
  pdfFindCount: el<HTMLElement>("pdf-find-count"),
  pdfFindPrev: el<HTMLButtonElement>("pdf-find-prev"),
  pdfFindNext: el<HTMLButtonElement>("pdf-find-next"),
  pdfFindClose: el<HTMLButtonElement>("pdf-find-close"),
  editor2Pane: el<HTMLElement>("editor-2-pane"),
  editor2Host: el<HTMLDivElement>("editor-2"),
  editor2Select: el<HTMLSelectElement>("editor-2-select"),
  editor2Close: el<HTMLButtonElement>("editor-2-close"),
  dropOverlay: el<HTMLElement>("drop-overlay"),
};

/** Edge/corner names accepted by Tauri's `startResizeDragging`. */
type ResizeDir =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

interface Doc {
  path: string;
  name: string;
  text: string;
  dirty: boolean;
  /** Whether the preview has been built once for this document. */
  previewBuilt: boolean;
  /** Text is editable; images and PDFs are shown read-only in the same pane. */
  kind: PreviewKind;
}

const state = {
  root: null as string | null,
  tree: [] as TreeEntry[],
  expanded: new Set<string>(),
  docs: [] as Doc[],
  activePath: null as string | null,
  words: [] as string[],
  diagnostics: [] as Diagnostic[],
  settings: loadSettings(),
  /** Which sidebar panel the rail has selected. */
  sidebarPanel: "files" as "files" | "search" | "outline",
  /** Headings of the open project, for the outline panel. */
  outline: [] as OutlineEntry[],
};

let editor: Editor;

// ------------------------------------------------------------ second editor

/** Created on first split: most sessions only ever need one editor. */
let second: Editor | null = null;
/** The document shown in the second pane, independent of the active tab. */
let secondPath: string | null = null;
/**
 * Which pane the menus act on. Tracked on focusin rather than read from
 * document.activeElement, because opening a menu moves focus to the menubar.
 */
let lastPane: "first" | "second" = "first";

const activeEditor = (): Editor => (lastPane === "second" && second ? second : editor);
const docFor = (path: string | null): Doc | undefined =>
  path ? state.docs.find((doc) => doc.path === path) : undefined;

function ensureSecond(): Editor {
  if (second) return second;
  second = createEditor(ui.editor2Host, {
    onChange: () => {
      if (applyingText) return;
      const doc = docFor(secondPath);
      if (doc) {
        doc.text = second!.getText();
        if (!doc.dirty) {
          doc.dirty = true;
          renderTabsUI();
        }
      }
      second!.clearHighlight();
      scheduleAutoCompile();
      scheduleSecondAutosave();
    },
    onCursor: (line) => {
      if (lastPane === "second") ui.cursorStatus.textContent = `Ln ${line}`;
    },
    onCompile: () => void compile(),
    onSave: () => {
      if (secondPath) void savePath(secondPath);
    },
    onAddWord: (word) => void addWord(word),
  });
  second.setTheme(editorTheme());
  second.setMathHover(state.settings.equationPreview);
  second.setAutocomplete(state.settings.autoComplete);
  ui.editor2Host.style.setProperty("--editor-font-size", `${state.settings.fontSize}px`);
  return second;
}

/** The view currently holding `path`; the second pane wins when both do. */
function viewForPath(path: string): Editor | null {
  if (path === secondPath && second) return second;
  if (path === state.activePath && path !== secondPath) return editor;
  return null;
}

/** Save one document, whichever pane holds it. */
async function savePath(path: string, options: { autoCompile?: boolean } = {}): Promise<boolean> {
  const doc = docFor(path);
  // A preview has no buffer to write; Ctrl+S on an image must not create an
  // empty text file under the image's name.
  if (!doc || doc.kind !== "text") return false;
  const view = viewForPath(path);
  const text = view ? view.getText() : doc.text;
  try {
    // Snapshot first so "Version history" has the previous state on disk.
    await saveDocumentVersioned(doc.path, text, 40);
    // Anything typed while the save was in flight belongs to the file too.
    const current = view ? view.getText() : text;
    doc.text = current;
    doc.dirty = current !== text;
    renderTabsUI();
    setStatus(doc.dirty ? `Saved ${doc.name} (newer edits are unsaved)` : `Saved ${doc.name}`);
    if (
      options.autoCompile !== false &&
      state.settings.autoCompileOnSave &&
      isRootDocument(current)
    ) {
      void compile();
    }
    return true;
  } catch (error) {
    setStatus(String(error));
    return false;
  }
}

/** Files the second pane can hold: every text file in the project. */
function populateSecondSelect(): void {
  ui.editor2Select.replaceChildren();
  const candidates = state.tree.filter((row) => {
    if (row.is_dir || !/\.(tex|bib|sty|cls|txt)$/i.test(row.name)) return false;
    // The split exists to show a *different* document. Offering the active one
    // let both panes hold the same path, and a save then wrote the first pane's
    // text over whatever had been typed in the second.
    return row.path !== state.activePath;
  });
  for (const row of candidates) {
    const option = document.createElement("option");
    option.value = row.path;
    const doc = docFor(row.path);
    option.textContent = `${row.name}${doc?.dirty ? " •" : ""}`;
    ui.editor2Select.append(option);
  }
  if (secondPath) ui.editor2Select.value = secondPath;
}

async function openInSecond(path: string): Promise<void> {
  if (path === state.activePath) {
    setStatus("That document is already in the main pane");
    return;
  }
  const view = ensureSecond();
  let doc = docFor(path);
  if (!doc) {
    try {
      const text = await readDocument(path);
      // A second open may have added it while this read was in flight.
      doc = docFor(path) ?? { path, name: baseName(path), text, dirty: false, previewBuilt: false, kind: "text" };
      if (!docFor(path)) state.docs.push(doc);
      renderTabsUI();
    } catch (error) {
      setStatus(String(error));
      return;
    }
  }

  ui.editor2Pane.hidden = false;
  applyingText = true;
  view.setText(doc.text);
  applyingText = false;
  secondPath = path;
  populateSecondSelect();
  view.setTheme(editorTheme());
  // The pane was hidden while the view was created: it has no measured size
  // until this frame, so ask for a layout at the size it now has.
  requestAnimationFrame(() => view.view.requestMeasure());
}

async function toggleSplit(force?: boolean): Promise<void> {
  const show = force ?? ui.editor2Pane.hidden;
  if (!show) {
    if (secondPath && docFor(secondPath)?.dirty) await savePath(secondPath, { autoCompile: false });
    ui.editor2Pane.hidden = true;
    lastPane = "first";
    editor.focus();
    return;
  }

  // A second pane showing the same buffer would drift from the first: they
  // are separate documents with separate histories, so the split always holds
  // a different file.
  const other =
    state.docs.find((doc) => doc.path !== state.activePath) ??
    state.tree.find(
      (row) => !row.is_dir && /\.tex$/i.test(row.name) && row.path !== state.activePath,
    );
  const target = secondPath && secondPath !== state.activePath ? secondPath : other?.path;
  if (!target) {
    setStatus("Open a second document to use the split view");
    return;
  }

  await openInSecond(target);
  lastPane = "second";
  ensureSecond().focus();
}
let pdf: PdfPane;
let menubar: ReturnType<typeof mountMenubar>;
let sidebar: ReturnType<typeof mountSidebar>;
let palette: ReturnType<typeof mountPalette>;
let lintTimer = 0;
let lintSeq = 0;
/** True while the editor is being filled programmatically, so loading a file
 *  does not look like the user typing (which would mark it dirty). */
let applyingText = false;

/** True once boot() has finished. The global error hooks exist to surface
 *  *startup* failures; after boot they must not repaint the status bar. */
let booted = false;
/** Set while the window is closing, so IPC rejected by the dying webview is
 *  not reported as a startup error on the last frame. */
let appClosing = false;

// ---------------------------------------------------------------- helpers

const activeDoc = (): Doc | undefined => state.docs.find((d) => d.path === state.activePath);

/** Last path segment, used for tab titles and status messages. */
const baseName = (path: string): string => path.split(/[\\/]/).pop() ?? path;

/** A file that can be compiled on its own (it declares a document class). */
const isRootDocument = (text: string): boolean => text.includes("\\documentclass");

/** Quiet period before autosave writes a buffer. */
const AUTOSAVE_MS = 1200;
let autosaveTimer = 0;
let secondAutosaveTimer = 0;

/**
 * Write the buffer shortly after typing stops.
 *
 * Autosave never compiles: with compile-on-save also on, every pause would run
 * the engine, and the preview already has its own compile-on-edit debounce.
 */
function scheduleAutosave(): void {
  if (!state.settings.autoSave) return;
  window.clearTimeout(autosaveTimer);
  autosaveTimer = window.setTimeout(() => {
    if (state.activePath && activeDoc()?.dirty) void savePath(state.activePath, { autoCompile: false });
  }, AUTOSAVE_MS);
}

function scheduleSecondAutosave(): void {
  if (!state.settings.autoSave || !secondPath) return;
  window.clearTimeout(secondAutosaveTimer);
  secondAutosaveTimer = window.setTimeout(() => {
    if (secondPath && docFor(secondPath)?.dirty) {
      void savePath(secondPath, { autoCompile: false });
    }
  }, AUTOSAVE_MS);
}

/**
 * Bring the window back and start remembering its geometry.
 *
 * The window is created hidden, so nothing is painted until the app has applied
 * its theme and layout: a visible window at that point shows a white (or
 * transparent-but-empty) frame for a beat, which no native app does.
 */
async function restoreWindowState(): Promise<void> {
  const appWindow = getCurrentWindow();
  // The window is revealed by Rust on page load — a hidden page's scripts are
  // suspended, so the show cannot wait on this function. The geometry was
  // applied there too; all that is left is to keep it up to date.
  let timer = 0;
  const persist = (): void => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => void invoke("window_state_persist").catch(() => {}), 400);
  };
  await appWindow.onResized(persist);
  await appWindow.onMoved(persist);
  let allowClose = false;
  await appWindow.onCloseRequested(async (event) => {
    // From here on the webview may be destroyed mid-await; late rejections
    // must not be mistaken for a boot failure.
    appClosing = true;
    // Closing the window is the same data-loss risk as closing a tab, and the
    // one place the user is most likely to hit it. Ask once, then close.
    if (!allowClose) {
      const dirty = state.docs.filter((doc) => doc.dirty);
      if (dirty.length) {
        event.preventDefault();
        const names = dirty.map((doc) => doc.name).join(", ");
        const discard = await confirmAction(
          "Unsaved changes",
          `Discard unsaved changes in ${names} and quit?`,
          "Discard and quit",
        );
        if (!discard) {
          appClosing = false;
          return;
        }
        allowClose = true;
        await invoke("window_state_persist").catch(() => {});
        await appWindow.close();
        return;
      }
    }
    window.clearTimeout(timer);
    await invoke("window_state_persist").catch(() => {});
  });
}

/** Where the last successful compile wrote its PDF, for "Save PDF as…". */
let lastPdfPath: string | null = null;
/** The document that was compiled, so a bare `l.12` in the log has a target. */
let lastCompilePath: string | null = null;

/** Close several documents with a single confirmation for their unsaved work. */
async function closeMany(paths: string[]): Promise<void> {
  const dirty = paths
    .map((path) => docFor(path))
    .filter((doc): doc is Doc => Boolean(doc && doc.dirty));
  if (dirty.length) {
    const ok = await confirmAction(
      "Close documents",
      `Discard unsaved changes in ${dirty.length} ${dirty.length === 1 ? "document" : "documents"}?`,
      "Discard",
    );
    if (!ok) return;
    // Cleared so `closeDocument` does not ask again, once per document.
    for (const doc of dirty) doc.dirty = false;
  }
  for (const path of [...paths]) await closeDocument(path);
}

/** Open the file's folder in the tree and scroll its row into view. */
function revealInTree(path: string): void {
  const ancestors: string[] = [];
  for (let index = 0; index < path.length; index += 1) {
    if (path[index] === "/" || path[index] === "\\") ancestors.push(path.slice(0, index));
  }
  for (const ancestor of ancestors) state.expanded.add(ancestor);
  showSidebarPanel("files");
  renderTree();
  const row = [...ui.tree.querySelectorAll<HTMLElement>(".tree-row")].find(
    (candidate) => candidate.title === path,
  );
  row?.scrollIntoView({ block: "nearest" });
}

function copyPath(path: string): void {
  void navigator.clipboard.writeText(path).then(
    () => setStatus("Path copied"),
    () => setStatus("Could not copy the path"),
  );
}

/** The tab strip's menu: closing in bulk, copying, compiling that file. */
function tabMenu(path: string): MenuEntry[] {
  const index = state.docs.findIndex((doc) => doc.path === path);
  const after = state.docs.slice(index + 1).map((doc) => doc.path);
  const others = state.docs.filter((doc) => doc.path !== path).map((doc) => doc.path);
  return [
    { label: "Close", hint: "Ctrl+W", run: () => void closeDocument(path) },
    { label: "Close others", disabled: others.length === 0, run: () => void closeMany(others) },
    { label: "Close to the right", disabled: after.length === 0, run: () => void closeMany(after) },
    { separator: true },
    { label: "Copy path", run: () => copyPath(path) },
    { label: "Reveal in Files", run: () => revealInTree(path) },
    { separator: true },
    {
      label: mainPath === path ? "Compile (this is the main document)" : "Compile this file",
      disabled: !path.endsWith(".tex"),
      run: () => {
        compileOverride = path;
        void openDocument(path).then(() => compile());
      },
    },
  ];
}

/** A file row in the tree: open, compile, copy, reveal. */
function treeMenu(path: string): MenuEntry[] {
  const isTex = /\.tex$/i.test(path);
  return [
    { label: "Open", run: () => void openDocument(path) },
    {
      label: mainPath === path ? "Compile (main document)" : "Compile this file",
      disabled: !isTex,
      run: () => {
        compileOverride = path;
        void openDocument(path).then(() => compile());
      },
    },
    { separator: true },
    { label: "Copy path", run: () => copyPath(path) },
    { label: "Reveal in Files", run: () => revealInTree(path) },
  ];
}

/** The editor's menu: the clipboard actions people expect, then navigation. */
function editorMenu(): MenuEntry[] {
  const view = activeEditor();
  const hasSelection = view.view.state.selection.ranges.some((range) => !range.empty);
  return [
    {
      label: "Cut",
      hint: "Ctrl+X",
      disabled: !hasSelection,
      run: () => {
        void navigator.clipboard.writeText(view.selectionText());
        view.insert("");
      },
    },
    {
      label: "Copy",
      hint: "Ctrl+C",
      disabled: !hasSelection,
      run: () => void navigator.clipboard.writeText(view.selectionText()),
    },
    {
      label: "Paste",
      hint: "Ctrl+V",
      run: () => {
        void navigator.clipboard.readText().then((text) => {
          if (text) view.insert(text);
        });
      },
    },
    { label: "Select all", hint: "Ctrl+A", run: () => view.selectAll() },
    { separator: true },
    { label: "Go to line…", hint: "Ctrl+G", run: () => void goToLineDialog() },
    { label: "Toggle comment", hint: "Ctrl+/", run: () => view.toggleComments() },
  ];
}

/** The preview's menu: find, zoom presets, output actions. */
function pdfMenu(): MenuEntry[] {
  return [
    { label: "Find in PDF…", hint: "Ctrl+F", run: openPdfFind },
    { separator: true },
    { label: "Zoom to 100%", run: () => pdf.setZoom(100) },
    { label: "Fit width", run: () => pdf.setZoom("fit-width") },
    { label: "Fit height", run: () => pdf.setZoom("fit-height") },
    {
      label: "Invert pages",
      checked: state.settings.pdfInvert,
      run: () => {
        state.settings.pdfInvert = !state.settings.pdfInvert;
        pdf.setInvert(state.settings.pdfInvert);
        ui.pdfInvert.checked = state.settings.pdfInvert;
        applySettings();
      },
    },
    { separator: true },
    { label: "Save PDF as…", disabled: !lastPdfPath, run: () => void savePdfAs() },
    { label: "Print…", disabled: !lastPdfPath, run: () => void printPdf() },
  ];
}

/**
 * One right-click handler for the whole window.
 *
 * The webview's own menu (Reload, Back, "Inspect Element") is the loudest
 * browser tell left, so every surface either has its own menu or none. Fields
 * keep their native editing menu — cutting and pasting inside a text input is
 * the one place where the platform menu is what people expect.
 */
document.addEventListener(
  "contextmenu",
  (event) => {
    const target = event.target as HTMLElement | null;
    if (!target) return;

    const tab = target.closest<HTMLElement>(".tab");
    const row = target.closest<HTMLElement>(".tree-row");
    const inEditor = target.closest(".cm-editor");
    const inPdf = target.closest("#pdf-pane");

    if (tab?.dataset.path) {
      event.preventDefault();
      showContextMenu({ x: event.clientX, y: event.clientY, items: tabMenu(tab.dataset.path), ariaLabel: "Tab" });
      return;
    }
    if (row?.title) {
      event.preventDefault();
      showContextMenu({ x: event.clientX, y: event.clientY, items: treeMenu(row.title), ariaLabel: "File" });
      return;
    }
    if (inEditor) {
      event.preventDefault();
      showContextMenu({ x: event.clientX, y: event.clientY, items: editorMenu(), ariaLabel: "Editor" });
      return;
    }
    if (inPdf) {
      event.preventDefault();
      showContextMenu({ x: event.clientX, y: event.clientY, items: pdfMenu(), ariaLabel: "Preview" });
      return;
    }
    // A text field keeps the platform menu; anything else gets none at all.
    if (target.closest("input, textarea")) return;
    event.preventDefault();
  },
  true,
);

/**
 * The bottom strip holds one panel at a time.
 *
 * Both panels dock to the same edge, so two open at once means one of them is
 * covering the editor for no reason; opening either closes the other, and the
 * chips in the status bar keep working as toggles.
 */
function setGrammarPanelVisible(visible: boolean): void {
  ui.grammarPanel.hidden = !visible;
  if (visible) ui.problemsPanel.hidden = true;
}

function setProblemsPanelVisible(visible: boolean): void {
  ui.problemsPanel.hidden = !visible;
  if (visible) ui.grammarPanel.hidden = true;
}

/** Timer behind the compile-on-edit debounce. */
let autoCompileTimer = 0;

/**
 * Rebuild the preview shortly after typing stops.
 *
 * Debounced rather than per keystroke, and skipped when nothing compilable is
 * open, so typing in a `.bib` or a fragment never runs the engine.
 */
function scheduleAutoCompile(): void {
  if (!state.settings.autoCompileOnSave) return;
  window.clearTimeout(autoCompileTimer);
  autoCompileTimer = window.setTimeout(() => {
    // Any dirty root document counts, not just the one on screen: typing in
    // main.tex and switching to a chapter inside the 900 ms window used to make
    // the callback look at the fragment and skip the rebuild entirely.
    const rooted =
      state.docs.find((doc) => doc.dirty && isRootDocument(doc.text)) ??
      state.docs.find((doc) => doc.path === state.activePath && isRootDocument(doc.text));
    if (!rooted) return;
    void compile();
  }, 900);
}

/** Left-hand status bar message: what just happened, or why nothing did. */
function setStatus(message: string): void {
  ui.status.textContent = message;
}

/** Re-render the sidebar from `state.tree` and `state.expanded`. */
function renderTree(): void {
  sidebar.render(state.tree, state.activePath, state.expanded);
  if (!ui.editor2Pane.hidden) populateSecondSelect();
  ui.treeEmpty.hidden = state.tree.length > 0;
  ui.sidebarTitle.textContent =
    state.sidebarPanel === "search"
      ? "Search"
      : state.sidebarPanel === "outline"
        ? "Outline"
        : state.root
          ? baseName(state.root)
          : "Files";
}

/** Re-render the open-document tabs and the fade on the tab strip. */
/**
 * Move an open document's tab next to another.
 *
 * The order lives in `state.docs`, which is what the strip renders from, so a
 * reorder survives every repaint (a dirty dot, a save, a new tab) without a
 * separate ordering array to keep in step.
 */
function moveTab(path: string, targetPath: string, before: boolean): void {
  const from = state.docs.findIndex((doc) => doc.path === path);
  if (from < 0 || path === targetPath) return;
  const [doc] = state.docs.splice(from, 1);
  const at = state.docs.findIndex((candidate) => candidate.path === targetPath);
  if (at < 0) {
    state.docs.splice(from, 0, doc);
    return;
  }
  state.docs.splice(before ? at : at + 1, 0, doc);
  renderTabsUI();
  // The tab order is part of the session; without this a reorder was forgotten
  // on quit and the old order came back on launch.
  scheduleSessionSave();
}

function renderTabsUI(): void {
  renderTabs(
    ui.tabs,
    state.docs.map((d) => ({ path: d.path, name: d.name, dirty: d.dirty })),
    state.activePath,
    {
      select: (path) => void openDocument(path),
      close: (path) => void closeDocument(path),
      reorder: (path, targetPath, before) => moveTab(path, targetPath, before),
    },
  );
  ui.tabs.hidden = !state.settings.showTabs || state.docs.length === 0;
  // Keep the active tab reachable without a scrollbar to drag.
  ui.tabs
    .querySelector<HTMLElement>(".tab.active")
    ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  updateTabsFade();
}

/**
 * The strip hides its scrollbar, so a faint fade on the right edge is the only
 * cue that more tabs exist. It is purely decorative (`pointer-events: none`)
 * and disappears once the strip is scrolled to its end.
 */
function updateTabsFade(): void {
  const overflowing = ui.tabs.scrollWidth > ui.tabs.clientWidth + 1;
  const atEnd = ui.tabs.scrollLeft + ui.tabs.clientWidth >= ui.tabs.scrollWidth - 1;
  ui.tabsWrap.dataset.fade = overflowing && !atEnd ? "right" : "";
}

/** Push `state.settings` into the DOM (tabs, panes, grammar panel). */
function applySettings(): void {
  ui.workspace.dataset.layout = state.settings.layout;
  ui.sidebar.classList.toggle("collapsed", !state.settings.sidebarOpen);
  syncRailState();
  // CSS `order` (not row-reverse) moves the preview: reversing the row would
  // also swap the two editor panes when the split is open.
  ui.workspace.dataset.pdfSide = state.settings.pdfSide;
  // The rail and panel are the first two children of `.body`; reversing that
  // row moves both to the right in one step, keeping the rail on the outside.
  ui.body.dataset.sidebarSide = state.settings.sidebarSide;
  ui.sidebar.classList.toggle("collapsed", !state.settings.sidebarOpen);
  ui.editorHost.style.setProperty("--editor-font-size", `${state.settings.fontSize}px`);
  ui.editor2Host.style.setProperty("--editor-font-size", `${state.settings.fontSize}px`);
  renderTabsUI();
  // Equation preview is no longer a strip at the bottom of the window: it is a
  // KaTeX tooltip shown while hovering math in the editor.
  editor.setMathHover(state.settings.equationPreview);
  editor.setAutocomplete(state.settings.autoComplete);
  // The split pane is a second view with its own theme/hover/completion state;
  // without this a settings change left it on the old palette and font size.
  if (second) {
    second.setTheme(editorTheme());
    second.setMathHover(state.settings.equationPreview);
    second.setAutocomplete(state.settings.autoComplete);
  }
  saveSettings(state.settings);
}

// ---------------------------------------------------------------- documents

/* ------------------------------------------------------- project settings */

/**
 * Per-project settings, cached for the compile path.
 *
 * They live in `.latexpad/project.json` rather than in localStorage: which
 * document is the main one is a property of the project, so it travels with the
 * folder (and with a copy of it), not with this machine's browser storage.
 */
interface ProjectConfig {
  main: string;
  engine: string;
  extraArgs: string;
}

const DEFAULT_PROJECT_CONFIG: ProjectConfig = { main: "", engine: "auto", extraArgs: "" };
let projectConfig: ProjectConfig = { ...DEFAULT_PROJECT_CONFIG };
/** Absolute path of the document Ctrl+Enter compiles, or null when unknown. */
let mainPath: string | null = null;
/** One-shot override: File ▸ Compile this file compiles the active document. */
let compileOverride: string | null = null;
/** Bumped per compile so a superseded run cannot install its PDF. */
let compileToken = 0;

/** Load `.latexpad/project.json` and resolve the main document for `root`. */
async function loadProjectConfig(root: string): Promise<void> {
  projectConfig = { ...DEFAULT_PROJECT_CONFIG };
  mainPath = null;
  try {
    const stored = await projectSettingsLoad(root);
    projectConfig = {
      main: stored.main ?? "",
      engine: stored.engine,
      extraArgs: stored.extra_args.join(" "),
    };
  } catch {
    // A missing or unreadable file means "no settings yet": the defaults compile.
  }
  mainPath = await projectMain(root).catch(() => null);
}

/** Which document a compile should run. */
function compileTarget(): string | null {
  if (compileOverride) {
    const path = compileOverride;
    compileOverride = null;
    return path;
  }
  // The main document wins: a chapter is not a document, and compiling one
  // produces either a fragment or the same project anyway.
  return mainPath ?? state.activePath;
}

/** `main.tex` for messages, without the directory. */
function describeMain(): string {
  return mainPath ? baseName(mainPath) : "the active file";
}

/** Path relative to the project root, with forward slashes, for the dialog. */
function relativeToRoot(path: string): string {
  const root = state.root ?? "";
  const prefix = root.endsWith("/") ? root : `${root}/`;
  return path.startsWith(prefix) ? path.slice(prefix.length) : path;
}

/* -------------------------------------------------------------- session */

const SESSION_KEY = "latexpad.session.v1";

interface Session {
  root: string;
  active: string | null;
  tabs: string[];
}

/**
 * Remember the open project and its tabs.
 *
 * Restoring a session is what separates an application from a page: the
 * documents you were reading are still there in the morning. Only paths are
 * stored — the text on disk is the truth, and a stale buffer must never win.
 */
function saveSession(): void {
  if (!state.root) return;
  const session: Session = {
    root: state.root,
    active: state.activePath,
    tabs: state.docs.map((doc) => doc.path),
  };
  try {
    localStorage.setItem(SESSION_KEY, JSON.stringify(session));
  } catch {
    // Storage full or disabled: a session is a convenience, not data.
  }
}

let sessionTimer = 0;
function scheduleSessionSave(): void {
  clearTimeout(sessionTimer);
  sessionTimer = window.setTimeout(saveSession, 400);
}

function readSession(): Session | null {
  try {
    const raw = localStorage.getItem(SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<Session>;
    if (typeof parsed.root !== "string" || parsed.root === "") return null;
    return {
      root: parsed.root,
      active: typeof parsed.active === "string" ? parsed.active : null,
      tabs: Array.isArray(parsed.tabs)
        ? parsed.tabs.filter((tab): tab is string => typeof tab === "string")
        : [],
    };
  } catch {
    return null;
  }
}

/**
 * Reopen the remembered project, then its tabs.
 *
 * `loadProject` has already opened one document by the time this runs, so the
 * saved tabs are opened on top of it and the saved one is activated last: the
 * caret lands where the user left it, not on the main file.
 */
async function restoreSession(session: Session): Promise<void> {
  await loadProject(session.root);
  if (state.root !== session.root) return;
  for (const path of session.tabs) await openDocument(path);
  if (session.active) activate(session.active);
  if (state.docs.length > 0) {
    setStatus(`Reopened ${baseName(state.root)} — ${state.docs.length} tab${state.docs.length === 1 ? "" : "s"}`);
  }
}

/* --------------------------------------------------------------- export */

/** Export the project as a zip that Overleaf or arXiv will accept. */
async function exportProject(): Promise<void> {
  const root = state.root;
  if (!root) {
    setStatus("Open a project first");
    return;
  }
  const dest = await save({
    title: "Export project as…",
    defaultPath: `${baseName(root)}.zip`,
    filters: [{ name: "Zip archive", extensions: ["zip"] }],
  });
  if (typeof dest !== "string") return;
  try {
    const stem = mainPath ? baseName(mainPath).replace(/\.tex$/i, "") : null;
    const report = await exportProjectZip(root, dest, stem);
    const size = report.bytes >= 1_048_576
      ? `${(report.bytes / 1_048_576).toFixed(1)} MB`
      : `${Math.max(1, Math.round(report.bytes / 1024))} kB`;
    setStatus(`Exported ${report.files} files (${size}) to ${baseName(dest)}`);
  } catch (error) {
    setStatus(String(error));
  }
}

/** Save the dialog's values and re-resolve the main document. */
async function saveProjectConfig(next: ProjectConfig): Promise<void> {
  const root = state.root;
  if (!root) return;
  try {
    const extraArgs = next.extraArgs.split(/\s+/).filter(Boolean);
    await projectSettingsSave(root, {
      main: next.main ? next.main : null,
      engine: next.engine,
      extra_args: extraArgs,
    });
    projectConfig = { ...next, extraArgs: extraArgs.join(" ") };
    mainPath = await projectMain(root).catch(() => null);
    setStatus(
      mainPath
        ? `Project settings saved — Ctrl+Enter compiles ${baseName(mainPath)}`
        : "Project settings saved — no main document detected yet",
    );
  } catch (error) {
    setStatus(String(error));
  }
}

/** View ▸ Project settings… */
async function openProjectSettings(): Promise<void> {
  const root = state.root;
  if (!root) {
    setStatus("Open a project first");
    return;
  }
  const texFiles = state.tree
    .filter((row) => !row.is_dir && /\.tex$/i.test(row.name))
    .map((row) => relativeToRoot(row.path))
    .sort((a, b) => a.localeCompare(b));
  const available = await engineAvailability().catch(() => ({}));
  openProjectSettingsDialog({
    current: {
      main: projectConfig.main || (mainPath ? relativeToRoot(mainPath) : ""),
      engine: projectConfig.engine,
      extraArgs: projectConfig.extraArgs,
    },
    texFiles,
    detected: mainPath ? relativeToRoot(mainPath) : "",
    available,
    onSave: (next) => void saveProjectConfig(next),
  });
}

async function openFolderFlow(): Promise<void> {
  const picked = await open({ directory: true, multiple: false, title: "Open a LaTeX folder" });
  if (typeof picked === "string") await loadProject(picked);
}

/** Open a folder: load its tree, pick a root document and show it. */
async function loadProject(root: string): Promise<void> {
  if (root === state.root) return;
  // Read the new folder before discarding the old one: a path that has since
  // been deleted must not cost the user the buffers they had open.
  let tree: TreeEntry[];
  try {
    tree = await projectTree(root);
  } catch (error) {
    setStatus(String(error));
    return;
  }
  const dirty = state.docs.filter((doc) => doc.dirty);
  if (dirty.length) {
    const names = dirty.map((doc) => doc.name).join(", ");
    const discard = await confirmAction(
      "Switch project",
      `Discard unsaved changes in ${names}?`,
      "Discard and switch",
    );
    if (!discard) return;
  }
  try {
    // Invalidate an engine run that belongs to the folder being closed: without
    // this its PDF and error list land in the project that replaces it, and the
    // new project's first compile is dropped because the slot is still taken.
    compileToken += 1;
    compiling = false;
    compileQueued = false;
    ui.compileBtn.disabled = false;
    window.clearTimeout(autoCompileTimer);
    window.clearTimeout(autosaveTimer);
    window.clearTimeout(secondAutosaveTimer);

    state.root = root;
    state.docs = [];
    state.activePath = null;
    state.expanded.clear();
    // A different folder has never been compiled: drop the previous result and
    // the previous PDF, rather than showing a document the user no longer has
    // open — clicking its words would also jump into the new project.
    lastCompile = null;
    lastCompileLog = "";
    lastPdfPath = null;
    lastCompilePath = null;
    compileOverride = null;
    state.diagnostics = [];
    // The split belongs to the old folder: its path is no longer in state.docs,
    // so its editor would keep accepting keystrokes that update nothing.
    secondPath = null;
    lastPane = "first";
    if (second) {
      applyingText = true;
      second.setText("");
      applyingText = false;
    }
    ui.editor2Pane.hidden = true;
    previewSeq += 1;
    ui.filePreview.hidden = true;
    ui.filePreview.replaceChildren();
    pdf.clear();
    renderProblems();
    ui.problemsPanel.hidden = true;
    setCompileIndicator("idle");

    state.tree = tree;
    // Before picking a document: the project decides which one is the root.
    await loadProjectConfig(root);
    // Remembered only once the folder really opened: the picker must not offer
    // a path that has since been deleted.
    rememberProject(root);
    for (const row of state.tree) {
      if (row.is_dir && row.depth === 0) state.expanded.add(row.path);
    }
    renderTree();
    // A new folder brings new headings and new citation keys.
    state.outline = [];
    void refreshBibKeys();
    if (state.sidebarPanel === "outline") void refreshOutline();
    renderTabsUI();

    const texFiles = state.tree.filter((r) => !r.is_dir && r.name.endsWith(".tex"));
    if (texFiles.length === 0) {
      ui.emptyState.hidden = false;
      ui.editorHost.hidden = true;
      setStatus("No .tex files in that folder");
      return;
    }

    // The project's main document, then a file that declares a document class,
    // then anything: opening a fragment in a project that has a real root is
    // the wrong first impression.
    const fromSettings = mainPath ? texFiles.find((row) => row.path === mainPath) : undefined;
    const preferred =
      fromSettings ??
      texFiles.find((r) => r.name === "main.tex") ??
      (await firstRootDocument(texFiles)) ??
      texFiles[0];
    await openDocument(preferred.path);
    ui.compileBtn.title = `Compile ${describeMain()} (Ctrl+Enter)`;
    saveSession();
  } catch (error) {
    setStatus(String(error));
  }
}

/** Prefer `main.tex`, then any other file that declares a document class. */
async function firstRootDocument(files: TreeEntry[]): Promise<TreeEntry | null> {
  // Every file, not a sample: in a project without a `main.tex` the root can be
  // the twentieth chapter alphabetically, and opening a fragment cannot compile.
  for (const file of files) {
    try {
      if (isRootDocument(await readDocument(file.path))) return file;
    } catch {
      // Unreadable file: ignore and keep looking.
    }
  }
  return null;
}

/** Loads in flight, keyed by path: two clicks must not create two tabs. */
const pendingOpens = new Map<string, Promise<void>>();

/** Load a file into a new or existing tab and focus it. */
async function openDocument(path: string): Promise<void> {
  const existing = state.docs.find((d) => d.path === path);
  if (existing) {
    activate(path);
    return;
  }
  // Images and PDFs are opened read-only in the same pane. They never go
  // through the text loader, which would either fail or produce mojibake.
  const kind = previewKind(path);
  if (kind !== "text") {
    if (!state.root || !path.startsWith(`${state.root}/`)) return;
    state.docs.push({
      path,
      name: baseName(path),
      text: "",
      dirty: false,
      previewBuilt: true,
      kind,
    });
    activate(path);
    return;
  }
  // The existence check and the push sit on either side of an await, so a
  // double-click on a tree row used to push two Docs for one file and leave a
  // stale tab behind. Share the first load instead.
  let load = pendingOpens.get(path);
  if (!load) {
    load = (async () => {
      const text = await readDocument(path);
      // The folder may have changed while the file was being read.
      if (!state.root || !path.startsWith(`${state.root}/`)) return;
      if (state.docs.some((doc) => doc.path === path)) return;
      state.docs.push({
        path,
        name: baseName(path),
        text,
        dirty: false,
        previewBuilt: false,
        kind: "text",
      });
    })();
    pendingOpens.set(path, load);
    void load.finally(() => pendingOpens.delete(path));
  }
  try {
    await load;
    activate(path);
  } catch (error) {
    setStatus(String(error));
  }
}

/** Latest preview request: a slower image/PDF render must not overwrite it. */
let previewSeq = 0;

/** Fill the read-only pane for an image, a PDF, or a file with no preview. */
async function showFilePreview(doc: Doc): Promise<void> {
  const seq = ++previewSeq;
  const current = (): boolean => seq === previewSeq && state.activePath === doc.path;
  const note = (text: string): HTMLElement => {
    const element = document.createElement("p");
    element.className = "preview-note";
    element.textContent = text;
    return element;
  };

  ui.filePreview.replaceChildren(note(doc.kind === "pdf" ? "Rendering…" : "Loading…"));
  try {
    if (doc.kind === "other") {
      const size = await pathSize(doc.path).catch(() => null);
      if (!current()) return;
      const open = renderOther(ui.filePreview, doc.name, size);
      open.addEventListener("click", () => {
        void openPath(doc.path).catch((error) => setStatus(String(error)));
      });
      return;
    }
    const base64 = await readBinary(doc.path);
    if (!current()) return;
    if (doc.kind === "image") renderImage(ui.filePreview, doc.path, base64);
    else await renderPdf(ui.filePreview, base64, current);
  } catch (error) {
    if (current()) ui.filePreview.replaceChildren(note(String(error)));
  }
}

/** Make an already-open document the active tab (no disk access). */
function activate(path: string): void {
  scheduleSessionSave();
  const doc = state.docs.find((d) => d.path === path);
  if (!doc) return;

  // Two views of one buffer would drift apart, so a document that lives in the
  // second pane is focused there instead of being loaded again.
  if (path === secondPath && second && !ui.editor2Pane.hidden) {
    lastPane = "second";
    second.focus();
    return;
  }

  state.activePath = path;
  ui.emptyState.hidden = true;

  // A file with no text to edit gets a read-only surface in the same pane; the
  // editor is hidden rather than given content it cannot save.
  if (doc.kind !== "text") {
    ui.editorHost.hidden = true;
    ui.filePreview.hidden = false;
    editor.showDiagnostics([]);
    state.diagnostics = [];
    renderGrammarPanel();
    setGrammarIndicator("off");
    ui.cursorStatus.textContent = "—";
    renderTabsUI();
    renderTree();
    setStatus(`Opened ${doc.name}`);
    void showFilePreview(doc);
    return;
  }

  previewSeq += 1; // an in-flight image/PDF render must not repaint over this
  ui.filePreview.hidden = true;
  ui.filePreview.replaceChildren();
  ui.editorHost.hidden = false;

  applyingText = true;
  editor.setText(doc.text);
  applyingText = false;
  editor.setTheme(editorTheme());
  editor.showDiagnostics([]);
  state.diagnostics = [];
  renderGrammarPanel();
  renderTabsUI();
  renderTree();
  setStatus(`Opened ${doc.name}`);
  scheduleLint();

  // The preview is never blank, but compiling on every tab switch was wasteful:
  // build once when the document is opened, then only when it changes.
  if (!doc.previewBuilt && isRootDocument(doc.text)) {
    doc.previewBuilt = true;
    void compile();
  }
}

/** Close a tab, asking first when it has unsaved changes. */
async function closeDocument(path: string): Promise<void> {
  const index = state.docs.findIndex((d) => d.path === path);
  if (index === -1) return;
  const doc = state.docs[index];

  const discard =
    !doc.dirty ||
    (await confirmAction("Close document", `Discard unsaved changes in ${doc.name}?`, "Discard"));
  if (!discard) return;

  // A closed document cannot stay in the second pane: docFor() would return
  // undefined there and every keystroke would be dropped on the floor.
  if (path === secondPath) {
    secondPath = null;
    lastPane = "first";
    if (second) {
      applyingText = true;
      second.setText("");
      applyingText = false;
    }
    ui.editor2Pane.hidden = true;
  }

  state.docs.splice(index, 1);
  scheduleSessionSave();
  if (state.activePath === path) {
    const next = state.docs[Math.max(0, index - 1)];
    if (next) activate(next.path);
    else {
      state.activePath = null;
      previewSeq += 1;
      ui.filePreview.hidden = true;
      ui.filePreview.replaceChildren();
      editor.setText("");
      ui.emptyState.hidden = false;
      ui.editorHost.hidden = true;
      renderTabsUI();
      renderTree();
    }
  } else {
    renderTabsUI();
  }
}

/**
 * Save the active document (with a history snapshot). Resolves false when
 * there was nothing to save.
 */
async function saveActive(options: { autoCompile?: boolean } = {}): Promise<boolean> {
  const doc = activeDoc();
  if (!doc) return false;
  return savePath(doc.path, options);
}

// ---------------------------------------------------------------- compile

/**
 * The compile control's two glyphs: a page with a tick, and a page with a bang.
 * Drawn rather than borrowed from a text character, so it cannot be mistaken
 * for the grammar tick beside it at 12 px.
 */
const COMPILE_ICON = {
  clean:
    '<svg viewBox="0 0 16 16"><path d="M4 1.7h4.9L12 4.9v9.4H4z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M8.9 1.7v3.2H12" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M6.1 10l1.6 1.6 3-3.3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
  error:
    '<svg viewBox="0 0 16 16"><path d="M4 1.7h4.9L12 4.9v9.4H4z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><path d="M8.9 1.7v3.2H12" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M8 7.2v3.2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><circle cx="8" cy="12.4" r="0.85" fill="currentColor"/></svg>',
};

/**
 * Paint the compile status readout in the status bar.
 *
 * `idle` is a fresh document ("No errors" would be a claim), `compiling` spins,
 * `clean` is the tick with the warning count if any, and `error` is the red
 * page-with-bang and the number of errors.
 */
function setCompileIndicator(
  kind: "idle" | "compiling" | "clean" | "error",
  label?: string,
  issues: CompileIssue[] = [],
): void {
  ui.compileIcon.classList.toggle("spinning", kind === "compiling");
  ui.compileStatus.classList.toggle("is-error", kind === "error");
  ui.compileIcon.innerHTML =
    kind === "clean" ? COMPILE_ICON.clean : kind === "error" ? COMPILE_ICON.error : "";
  ui.compileLabel.textContent =
    label ?? (kind === "idle" ? "Not compiled" : kind === "compiling" ? "Compiling…" : "No errors");

  // No panel to open any more: the tooltip is where the details live, so it
  // lists the first few errors the way the log used to.
  ui.compileStatus.title = issues.length
    ? issues
        .slice(0, 5)
        .map((issue) => (issue.line ? `Line ${issue.line}: ${issue.message}` : issue.message))
        .join("\n")
    : kind === "idle"
      ? "Nothing compiled yet — Ctrl+Enter compiles"
      : kind === "compiling"
        ? "Compiling…"
      : kind === "clean"
        ? "The last compile reported no errors"
        : "Compile failed";
}

/** Last compile's parsed problems: the panel and the tooltip both read this. */
let lastCompile: CompileSummary | null = null;

/** The engine's raw log from the last compile, for the Log tab. */
let lastCompileLog = "";

/** Which tab the problems panel shows. */
let panelTab: "problems" | "log" = "problems";

/** Show the parsed problems or the engine log. */
function showPanelTab(tab: "problems" | "log"): void {
  panelTab = tab;
  ui.problemsList.hidden = tab !== "problems";
  ui.compileLog.hidden = tab !== "log";
  const problems = tab === "problems";
  ui.tabProblems.classList.toggle("is-active", problems);
  ui.tabLog.classList.toggle("is-active", !problems);
  ui.tabProblems.setAttribute("aria-selected", String(problems));
  ui.tabLog.setAttribute("aria-selected", String(!problems));
  if (!problems) renderCompileLog(lastCompileLog.trim());
}

/**
 * Write the raw engine log, linking the lines that name a place.
 *
 * TeX reports `file.tex:12: message` for errors and `file.tex:12:3:` for
 * warnings, so a log line is a jump target exactly when it starts that way.
 * The rest of the log stays selectable text.
 */
function renderCompileLog(log: string): void {
  ui.compileLog.replaceChildren();
  if (!log) {
    ui.compileLog.textContent = "Nothing compiled yet — Ctrl+Enter compiles.";
    return;
  }
  const fragment = document.createDocumentFragment();
  for (const line of log.split("\n")) {
    // Two shapes name a place: Tectonic's summary `error: main.tex:12: …` and
    // the classic banner `! …` followed by `l.12 <source>`. A bare `l.12` points
    // into the document that was compiled, which is the only file it can mean.
    const summary = /^(?:error:\s*)?(.*?\.(?:tex|bib|sty|cls)):(\d+)(?::(\d+))?:/.exec(line);
    const local = /^l\.(\d+)\b/.exec(line.trim());
    let file: string | null = null;
    let target: number | null = null;
    let column: number | undefined;
    if (summary) {
      file = summary[1];
      target = Number(summary[2]);
      column = summary[3] ? Number(summary[3]) : undefined;
    } else if (local && lastCompilePath) {
      file = lastCompilePath;
      target = Number(local[1]);
    }

    if (file === null || target === null) {
      const plain = document.createElement("span");
      if (line.startsWith("!")) plain.className = "log-error";
      plain.textContent = line;
      fragment.append(plain, "\n");
      continue;
    }

    const span = document.createElement("span");
    span.className = "log-jump";
    span.textContent = line;
    span.title = `Open ${file} at line ${target}`;
    span.dataset.file = file;
    span.dataset.line = String(target);
    if (column) span.dataset.column = String(column);
    fragment.append(span, "\n");
  }
  ui.compileLog.append(fragment);
}

/** Follow a `file:line` from the log into the editor. */
async function openLogLine(file: string, line: number, column?: number): Promise<void> {
  const root = state.root;
  if (!root) return;
  // Engine paths may use backslashes (Windows) and may be absolute or
  // project-relative; the document layer always wants forward slashes.
  const normalised = file.replace(/\\/g, "/");
  const absolute = normalised.startsWith("/") || /^[A-Za-z]:\//.test(normalised);
  const path = absolute ? normalised : `${root}/${normalised}`;
  await openDocument(path);
  if (state.activePath !== path) return;
  if (column) editor.jumpToLineColumn(line, column);
  else editor.jumpToLine(line);
  editor.focus();
}

/**
 * Fill the problems panel.
 *
 * Same rows as the suggestions panel (line, message, kind) so the two read as
 * one family, with the severity on the right and a click that jumps to the
 * line. Rows without a line are still listed — "There were undefined
 * references" is a real warning with nothing to jump to.
 */
function renderProblems(): void {
  const errors = lastCompile?.errors ?? [];
  const warnings = lastCompile?.warnings ?? [];
  const parts: string[] = [];
  if (errors.length) parts.push(`${errors.length} error${errors.length === 1 ? "" : "s"}`);
  if (warnings.length) parts.push(`${warnings.length} warning${warnings.length === 1 ? "" : "s"}`);
  // The count lives on the tab, where it is the reason to look; the header
  // summary stays as the accessible description of the same thing.
  const total = errors.length + warnings.length;
  ui.problemsCount.textContent = total ? String(total) : "";
  ui.problemsCount.classList.toggle("is-error", errors.length > 0);
  ui.problemsCount.title = parts.length ? parts.join(", ") : "No problems";
  ui.problemsTitle.textContent = parts.length ? `Problems — ${parts.join(", ")}` : "Problems — none";

  const rows = [
    ...errors.map((issue) => ({ issue, severity: "error" as const })),
    ...warnings.map((issue) => ({ issue, severity: "warning" as const })),
  ];

  ui.problemsList.replaceChildren(
    ...rows.map(({ issue, severity }) => {
      const item = document.createElement("li");
      item.className = "grammar-item problem-item";
      item.dataset.severity = severity;
      item.title = issue.line ? "Show this line in the editor" : issue.message;

      const line = document.createElement("span");
      line.className = "grammar-line";
      line.textContent = issue.line ? `line ${issue.line}` : "—";

      const message = document.createElement("span");
      message.className = "grammar-msg";
      message.textContent = issue.message;

      const kind = document.createElement("span");
      kind.className = `grammar-kind problem-kind ${severity}`;
      kind.textContent = severity;

      item.append(line, message, kind);
      // The engine names the file each problem belongs to. Jumping to the line
      // in whatever tab happens to be active put the caret in the wrong chapter
      // whenever the main document was compiled from a fragment — the exact
      // case Ctrl+Enter is for.
      if (issue.line) {
        item.addEventListener("click", () => {
          if (issue.file) void openLogLine(issue.file, issue.line!);
          else editor.jumpToLine(issue.line!);
        });
      }
      return item;
    }),
  );
}

/** Update the readout from a finished compile (also used by the dev probe). */
function showCompileResult(result: CompileResponse): void {
  const summary = parseCompileLog(result.log);
  // Whether there was anything to fix before this compile: that is what makes
  // closing the panel a response to fixing rather than a surprise.
  const hadErrors = (lastCompile?.errors.length ?? 0) > 0;
  lastCompile = summary;
  lastCompileLog = result.log;
  renderProblems();
  // Keep the open tab honest: if the log is showing, replace it.
  if (panelTab === "log") showPanelTab("log");

  // A failure is worth interrupting for; warnings are not. Every path that
  // shows a result gets this, including auto-compile on save.
  if (!result.ok || summary.errors.length > 0) {
    setProblemsPanelVisible(true);
  } else if (hadErrors) {
    // Nothing left to fix: the list has done its job and gets out of the way,
    // warnings or no warnings. A panel opened by hand for the log stays open.
    setProblemsPanelVisible(false);
  }
  if (result.ok) {
    const label = describeCompile(summary, true);
    setCompileIndicator("clean", label);
    ui.compileStatus.title = `Last compile: ${label.toLowerCase()}`;
    return;
  }
  // A failure with no parseable error is still a failure: say so rather than
  // showing a tick with "0 errors".
  setCompileIndicator("error", describeCompile(summary, false), summary.errors);
  if (!summary.errors.length) ui.compileLabel.textContent = "Compile failed";
}

/** One engine run at a time: the button is only one of five ways in. */
let compiling = false;
/**
 * A request that arrived while the engine was busy. Dropping it used to leave
 * the preview showing the previous text — Ctrl+Enter during an auto-compile did
 * nothing at all — so one run is remembered and started when the slot frees.
 */
let compileQueued = false;

async function compile(): Promise<void> {
  if (compiling) {
    compileQueued = true;
    return;
  }
  const target = compileTarget();
  if (!target) {
    setStatus("Open a document first");
    return;
  }
  // Claim the slot before the first await: two calls in the same task (a save
  // and a shortcut) both passed the check when it sat after the save loop.
  compiling = true;
  const token = ++compileToken;
  ui.compileBtn.disabled = true;
  try {
    // Save every buffer the engine will read, not just the one on screen: the
    // main document is often a file the user is not looking at, and compiling a
    // stale one silently ships yesterday's text.
    for (const doc of [...state.docs]) {
      if (!doc.dirty) continue;
      const saved = await savePath(doc.path, { autoCompile: false });
      if (!saved) return;
    }
    lastCompilePath = target;

    setStatus(`Compiling ${baseName(target)}…`);
    setCompileIndicator("compiling");
    const result: CompileResponse = await compileDocument(target, {
      engine: projectConfig.engine,
      extraArgs: projectConfig.extraArgs.split(/\s+/).filter(Boolean),
    });
    // A newer compile started, or the project was closed while this one ran:
    // its PDF is not the document on screen any more.
    if (token !== compileToken) return;
    lastPdfPath = result.pdf_path;
    if (result.pdf) await pdf.load(result.pdf);
    showCompileResult(result);
    // The document is a new PDF: keep an open find bar pointed at it.
    if (!ui.pdfFind.hidden && ui.pdfFindInput.value.trim()) void runPdfFind();
    setStatus(
      result.ok
        ? `Compiled ${baseName(target)} in ${result.duration_ms} ms`
        : `Compile failed — ${describeCompile(parseCompileLog(result.log), false)}`,
    );
  } catch (error) {
    if (token === compileToken) {
      setStatus(String(error));
      setCompileIndicator("error", "Compile failed");
    }
  } finally {
    // A run whose project was closed must not clear the next project's slot.
    if (token === compileToken) {
      compiling = false;
      ui.compileBtn.disabled = false;
    }
    if (compileQueued) {
      compileQueued = false;
      void compile();
    }
  }
}

/** Forward SyncTeX: scroll the PDF to the line the caret is on. */
async function locate(): Promise<void> {
  const view = activeEditor();
  const path = view === second ? secondPath : state.activePath;
  const doc = docFor(path);
  if (!doc) return;
  const line = view.view.state.doc.lineAt(view.view.state.selection.main.head).number;
  const hit = await syncForward(doc.path, line);
  if (!hit) {
    setStatus("No PDF position for this line — compile first");
    return;
  }
  pdf.scrollTo(hit.page, hit.x, hit.y, hit.width, hit.height);
  setStatus(`Line ${line} → page ${hit.page}`);
}

// ---------------------------------------------------------------- linting

function setGrammarIndicator(kind: "checking" | "clean" | "count" | "off", count = 0): void {
  ui.grammarIcon.classList.toggle("spinning", kind === "checking");
  ui.grammarIcon.textContent =
    kind === "checking" ? "" : kind === "clean" ? "✓" : kind === "count" ? "✎" : "";

  if (kind === "checking") ui.grammarLabel.textContent = "Checking…";
  else if (kind === "count") ui.grammarLabel.textContent = `${count} suggestion${count === 1 ? "" : "s"}`;
  else ui.grammarLabel.textContent = "Grammar";
}

/** Debounce the grammar check so typing does not queue a run per keystroke. */
function scheduleLint(): void {
  if (!state.activePath) return;
  // Images and PDFs have no prose to check; leave the indicator off instead of
  // spinning forever.
  if (activeDoc()?.kind !== "text") {
    setGrammarIndicator("off");
    return;
  }
  clearTimeout(lintTimer);
  setGrammarIndicator("checking");
  lintTimer = window.setTimeout(() => void runLint(), 700);
}

/**
 * Run the grammar/spelling check for the active document and update the
 * indicator, panel and squiggles.
 */
async function runLint(): Promise<void> {
  if (!state.activePath || activeDoc()?.kind !== "text") return;
  const seq = ++lintSeq;
  const path = state.activePath;
  const text = editor.getText();
  setGrammarIndicator("checking");

  try {
    const diagnostics = await lintDocument(text);
    // A newer run, a different document, or an edit during the check all mean
    // these offsets point at text that is no longer on screen.
    if (seq !== lintSeq) return;
    if (state.activePath !== path || editor.getText() !== text) return;
    state.diagnostics = diagnostics;
    editor.showDiagnostics(diagnostics);
    renderGrammarPanel();
  } catch (error) {
    setGrammarIndicator("off");
    setStatus(String(error));
  }
}

/** Fill the suggestions panel from `state.diagnostics`. */
function renderGrammarPanel(): void {
  const count = state.diagnostics.length;
  setGrammarIndicator(count > 0 ? "count" : "clean", count);
  ui.grammarTitle.textContent =
    count === 0 ? "Spelling & Grammar" : `Spelling & Grammar — ${count} suggestion(s)`;

  ui.grammarList.replaceChildren(
    ...state.diagnostics.map((diagnostic) => {
      const item = document.createElement("li");
      item.className = "grammar-item";
      item.title = "Show this line in the editor";

      const line = document.createElement("span");
      line.className = "grammar-line";
      line.textContent = `line ${diagnostic.line}`;

      const message = document.createElement("span");
      message.className = "grammar-msg";
      message.textContent = diagnostic.message;

      const kind = document.createElement("span");
      kind.className = "grammar-kind";
      kind.textContent = diagnostic.kind;

      item.append(line, message, kind);

      // One-click "this is a word I use" for spelling hits.
      if (diagnostic.kind.toLowerCase() === "spelling") {
        const add = document.createElement("button");
        add.className = "grammar-add";
        add.title = "Add this word to your personal dictionary";
        add.textContent = "＋";
        add.addEventListener("click", (event) => {
          event.stopPropagation();
          void addWord(editor.view.state.sliceDoc(diagnostic.start, diagnostic.end));
        });
        item.append(add);
      }

      item.addEventListener("click", () => {
        editor.jumpToLine(diagnostic.line, diagnostic.start);
      });
      return item;
    }),
  );
}

// ---------------------------------------------------- personal dictionary

async function loadWords(): Promise<void> {
  try {
    state.words = await personalWords();
  } catch {
    state.words = [];
  }
  renderDictionary();
}

/** Draw the personal-dictionary chips in the panel header. */
function renderDictionary(): void {
  ui.dictEmpty.hidden = state.words.length > 0;
  ui.dictToggle.textContent =
    state.words.length > 0 ? `Dictionary (${state.words.length})` : "Dictionary";

  ui.dictList.replaceChildren(
    ...state.words.map((word) => {
      const item = document.createElement("li");
      item.className = "dict-item";

      const label = document.createElement("span");
      label.className = "dict-word";
      label.textContent = word;

      const remove = document.createElement("button");
      remove.className = "dict-remove";
      remove.title = `Remove “${word}” from the dictionary`;
      remove.textContent = "×";
      remove.addEventListener("click", () => void removeWord(word));

      item.append(label, remove);
      return item;
    }),
  );
}

/** Add a word to the personal dictionary and re-check the document. */
async function addWord(word: string): Promise<void> {
  const cleaned = word.trim();
  if (!cleaned) return;
  try {
    state.words = await addPersonalWord(cleaned);
  } catch (error) {
    setStatus(String(error));
    return;
  }
  renderDictionary();
  setStatus(`Added “${cleaned.toLowerCase()}” to the dictionary`);
  scheduleLint();
}

/** Remove a word from the personal dictionary and re-check the document. */
async function removeWord(word: string): Promise<void> {
  try {
    state.words = await removePersonalWord(word);
  } catch (error) {
    setStatus(String(error));
    return;
  }
  renderDictionary();
  scheduleLint();
}

/** Swap the suggestions list for the dictionary editor (and back). */
function showDictionary(show: boolean): void {
  ui.dictView.hidden = !show;
  ui.grammarList.hidden = show;
  ui.dictToggle.classList.toggle("active", show);
  if (show) ui.dictInput.focus();
}

// ---------------------------------------------------------------- file menu

async function newFile(): Promise<void> {
  if (!state.root) return void openFolderFlow();
  const name = await promptText("New file", "File name", "chapter.tex", "chapter.tex");
  if (!name) return;

  const fileName = name.endsWith(".tex") ? name : `${name}.tex`;
  const path = `${state.root}/${fileName}`;
  try {
    await createDocument(path);
    await refreshTree();
    await openDocument(path);
  } catch (error) {
    setStatus(String(error));
  }
}

/** File ▸ New folder: create a folder inside the project. */
async function newFolder(): Promise<void> {
  if (!state.root) return void openFolderFlow();
  const name = await promptText("New folder", "Folder name", "figures", "figures");
  if (!name) return;
  try {
    await createFolder(`${state.root}/${name}`);
    await refreshTree();
    setStatus(`Created ${name}/`);
  } catch (error) {
    setStatus(String(error));
  }
}

/** File ▸ Make a copy: write `name-copy.tex` next to the active document. */
async function duplicateActive(): Promise<void> {
  const doc = activeDoc();
  if (!doc) return;
  if (doc.dirty) await saveActive();
  try {
    const copy = await duplicateDocument(doc.path);
    await refreshTree();
    await openDocument(copy);
    setStatus(`Created ${baseName(copy)}`);
  } catch (error) {
    setStatus(String(error));
  }
}

/**
 * File ▸ Version history: list snapshots of the active document with
 * one-click restore.
 */
async function showHistory(): Promise<void> {
  const doc = activeDoc();
  if (!doc) return;

  let entries: HistoryEntry[] = [];
  try {
    entries = await listHistory(doc.path);
  } catch (error) {
    setStatus(String(error));
    return;
  }

  openModal(`Version history — ${doc.name}`, (body, close) => {
    if (entries.length === 0) {
      const empty = document.createElement("p");
      empty.className = "modal-text";
      empty.textContent = "No snapshots yet. Save the document to create one.";
      body.append(empty);
      return;
    }

    const list = document.createElement("div");
    list.className = "history-list";
    for (const entry of entries) {
      const row = document.createElement("div");
      row.className = "history-row";

      const when = document.createElement("span");
      when.className = "history-time";
      when.textContent = new Date(entry.stamp_ms).toLocaleString();

      const size = document.createElement("span");
      size.className = "history-size";
      size.textContent = `${Math.max(1, Math.round(entry.bytes / 1024))} KB`;

      const restore = document.createElement("button");
      restore.type = "button";
      restore.className = "btn tiny";
      restore.textContent = "Restore";
      restore.addEventListener("click", async () => {
        try {
          const text = await restoreHistory(doc.path, entry.id);
          editor.setText(text);
          doc.text = text;
          doc.dirty = false;
          renderTabsUI();
          close();
          setStatus("Restored snapshot");
          scheduleLint();
        } catch (error) {
          setStatus(String(error));
        }
      });

      row.append(when, size, restore);
      list.append(row);
    }
    body.append(list);
  });
}

/** Extensions a drop can add: images copy into figures/, sources into the root. */
const DROP_IMAGE = /\.(png|jpe?g|pdf|eps|svg|gif|webp)$/i;
const DROP_TEXT = /\.(tex|bib|sty|cls|txt)$/i;

/**
 * Copy or unpack dropped files into the project.
 *
 * Paths arrive from the OS drag-and-drop channel, not from the DOM, so this
 * takes them directly: the webview never sees a `File` for an outside drop.
 * Returns the sentence shown in the status bar, which is also what the probe
 * asserts on.
 */
async function handleDroppedPaths(paths: string[]): Promise<string> {
  const root = state.root;
  if (!root) return "Open a folder first";
  let added = 0;
  let unpacked = 0;
  let skipped = 0;
  let opened: string | null = null;

  for (const path of paths) {
    try {
      if (DROP_IMAGE.test(path)) {
        await importFile(`${root}/figures`, path);
        added += 1;
      } else if (DROP_TEXT.test(path)) {
        const created = await importFile(root, path);
        added += 1;
        if (/\.tex$/i.test(created)) opened = created;
      } else if (/\.zip$/i.test(path)) {
        const report = await importZip(root, path);
        unpacked += report.files;
      } else {
        skipped += 1;
      }
    } catch (error) {
      skipped += 1;
      setStatus(String(error));
    }
  }

  await refreshTree();
  if (opened) await openDocument(opened);
  const parts: string[] = [];
  if (added) parts.push(`${added} ${added === 1 ? "file" : "files"} added`);
  if (unpacked) parts.push(`${unpacked} files unpacked`);
  if (skipped) parts.push(`${skipped} skipped`);
  const summary = parts.length ? parts.join(", ") : "Nothing to add";
  setStatus(summary);
  return summary;
}

/**
 * File ▸ Word count: the document, the section the caret is in, and the
 * selection when there is one — the three numbers people actually ask for.
 */
function showWordCount(): void {
  const view = activeEditor().view;
  const text = view.state.doc.toString();
  const selection = view.state.selection.main;
  const selected = selection.empty ? "" : text.slice(selection.from, selection.to);
  const section = sectionSpan(text, selection.from);

  const rows: { label: string; value: string }[] = [];
  const describe = (source: string): string => {
    const stats = statsFor(source);
    return `${stats.words.toLocaleString()} ${stats.words === 1 ? "word" : "words"} · ${stats.characters.toLocaleString()} chars · ${stats.lines.toLocaleString()} lines`;
  };

  if (selected.trim()) rows.push({ label: "Selection", value: describe(selected) });
  if (section) {
    rows.push({
      label: `Section — ${section.title}`,
      value: describe(text.slice(section.from, section.to)),
    });
  }
  rows.push({ label: "Whole document", value: describe(text) });

  openModal("Word count", (body) => {
    const table = document.createElement("div");
    table.className = "stats";
    for (const { label, value } of rows) {
      const row = document.createElement("div");
      row.className = "stat";
      const name = document.createElement("span");
      name.className = "stat-label";
      name.textContent = label;
      const num = document.createElement("span");
      num.className = "stat-value word-stat";
      num.textContent = value;
      row.append(name, num);
      table.append(row);
    }
    body.append(table);
  });
  // `countWords` is what the numbers above are built on; keep it honest.
  void countWords;
}

/** File ▸ Settings: a modal of toggles bound to `state.settings`. */
function showSettings(): void {
  openModal("Settings", (body) => {
    const makeToggle = (
      label: string,
      key:
        | "showTabs"
        | "equationPreview"
        | "autoCompileOnSave"
        | "autoComplete"
        | "autoSave"
        | "reopenLast",
    ) => {
      const row = document.createElement("label");
      row.className = "setting-row";
      const text = document.createElement("span");
      text.textContent = label;
      const input = document.createElement("input");
      input.type = "checkbox";
      input.checked = state.settings[key];
      input.addEventListener("change", () => {
        state.settings[key] = input.checked;
        applySettings();
      });
      row.append(text, input);
      return row;
    };

    body.append(
      makeToggle("Show editor tabs", "showTabs"),
      makeToggle("Equation preview on hover", "equationPreview"),
      makeToggle("Tab autocomplete", "autoComplete"),
      // Saving and edits both rebuild, so the label says what it does.
      makeToggle("Compile automatically", "autoCompileOnSave"),
      makeToggle("Reopen the last project on launch", "reopenLast"),
      makeToggle("Save automatically", "autoSave"),
    );

    const sizeRow = document.createElement("label");
    sizeRow.className = "setting-row";
    const sizeText = document.createElement("span");
    sizeText.textContent = "Editor font size";
    const size = document.createElement("input");
    size.type = "range";
    size.min = "11";
    size.max = "20";
    size.value = String(state.settings.fontSize);
    size.addEventListener("input", () => {
      state.settings.fontSize = Number(size.value);
      applySettings();
    });
    sizeRow.append(sizeText, size);
    body.append(sizeRow);

    // Theme: a select here, a swatch gallery in View ▸ Theme…
    const themeRow = document.createElement("label");
    themeRow.className = "setting-row";
    const themeText = document.createElement("span");
    themeText.textContent = "Theme";
    const themeSelect = document.createElement("select");
    // Same treatment as the document picker in the top bar: no native arrow,
    // a theme-drawn chevron, and options that follow the palette.
    themeSelect.className = "file-select theme-select";
    for (const theme of THEMES) {
      const option = document.createElement("option");
      option.value = theme.id;
      option.textContent = theme.name;
      themeSelect.append(option);
    }
    themeSelect.value = state.settings.theme;
    themeSelect.addEventListener("change", () => chooseTheme(themeSelect.value));
    themeRow.append(themeText, themeSelect);
    body.append(themeRow);
  });
}

// -------------------------------------------------------------- insert menu

function insertMath(): void {
  // Always wrap: with no selection this inserts `$x$` and selects the `x`.
  activeEditor().wrap("$", "$", "x");
}

/** Insert text at the caret and (optionally) select a placeholder inside it. */
/**
 * Add a figure: pick an image, copy it into `figures/`, insert the skeleton
 * with the relative path TeX can actually resolve.
 *
 * The copying matters — `\includegraphics{/home/me/Desktop/plot.png}` compiles
 * on this machine and nowhere else, and breaks the moment the folder moves.
 */
async function insertFigure(): Promise<void> {
  const root = state.root;
  if (!root) {
    setStatus("Open a folder first");
    return;
  }
  const picked = await open({
    multiple: false,
    title: "Choose an image",
    filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "pdf", "eps", "svg", "gif", "webp"] }],
  });
  if (typeof picked !== "string") return;
  await insertFigureFrom(picked);
}

/** The part of `insertFigure` that runs once a file is chosen (the probe uses it too). */
async function insertFigureFrom(source: string): Promise<void> {
  const root = state.root;
  if (!root) return;
  try {
    const asset = await importFigure(root, source);
    insertSnippet(
      `\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\textwidth]{${asset.relative}}\n  \\caption{Caption}\n  \\label{fig:label}\n\\end{figure}`,
      "Caption",
    );
    setStatus(`Figure added as ${asset.relative}`);
    void refreshTree();
  } catch (error) {
    setStatus(String(error));
  }
}

function insertSnippet(text: string, select?: string): void {
  activeEditor().insert(text, select);
}

/** Wrap the selected lines in a list environment. */
function makeList(environment: "itemize" | "enumerate"): void {
  const view = activeEditor();
  const selected = view.selectionText() || "item";
  const body = selected
    .split("\n")
    .map((line) => `  \\item ${line.trim()}`)
    .join("\n");
  view.insert(`\\begin{${environment}}\n${body}\n\\end{${environment}}`);
}

/**
 * Format ▸ Section/Subsection/…: prefix the line with `command`, or strip
 * any existing sectioning command when `command` is null ("Normal").
 */
function applyParagraphStyle(command: string | null): void {
  const view = activeEditor();
  if (!command) {
    // "Normal": keep the prose, drop a section wrapper around the selection.
    const text = view.selectionText();
    if (text) view.insert(text.replace(/^\\(sub)*section\{|\}$/g, ""));
    return;
  }
  view.wrap(`\\${command}{`, "}", "Title");
}

const SYMBOLS = MATH_SYMBOLS;

/** Insert ▸ Symbol picker: a grid of common LaTeX symbols. */
function showSymbols(): void {
  openModal("Insert symbol", (body, close) => {
    const grid = document.createElement("div");
    grid.className = "symbol-grid";
    for (const symbol of SYMBOLS) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "symbol";
      button.title = symbol.latex;
      button.textContent = symbol.glyph;
      button.addEventListener("click", () => {
        activeEditor().insert(`$${symbol.latex}$`);
        close();
      });
      grid.append(button);
    }
    body.append(grid);
  });
}

// ---------------------------------------------------------------- menu model

function buildMenus(): Menu[] {
  return [
    {
      label: "File",
      items: () => [
        { label: "New file…", run: () => void newFile() },
        { label: "New folder…", run: () => void newFolder() },
        { label: "Open folder…", hint: "Ctrl+O", run: () => void openFolderFlow() },
        {
          label: "Open recent…",
          run: () => openRecentDialog((path) => void loadProject(path)),
        },
        { label: "Make a copy", run: () => void duplicateActive() },
        { label: "Compile", hint: "Ctrl+Enter", run: () => void compile() },
        { separator: true },
        { label: "Save PDF as…", run: () => void savePdfAs() },
        { label: "Print…", run: () => void printPdf() },
        { separator: true },
        { label: "Project settings…", run: () => void openProjectSettings() },
        { label: "Export project as .zip…", run: () => void exportProject() },
        { label: "Show version history…", run: () => void showHistory() },
        { label: "Word count…", run: showWordCount },
        { label: "Settings…", run: showSettings },
      ],
    },
    {
      label: "Edit",
      items: () => [
        { label: "Undo", hint: "Ctrl+Z", run: () => activeEditor().undo() },
        { label: "Redo", hint: "Ctrl+Y", run: () => activeEditor().redo() },
        { separator: true },
        {
          label: "Cut",
          hint: "Ctrl+X",
          run: () => {
            const text = activeEditor().selectionText();
            if (!text) return;
            void navigator.clipboard.writeText(text);
            activeEditor().insert("");
          },
        },
        {
          label: "Copy",
          hint: "Ctrl+C",
          run: () => {
            const text = activeEditor().selectionText();
            if (text) void navigator.clipboard.writeText(text);
          },
        },
        {
          label: "Paste",
          hint: "Ctrl+V",
          run: () => {
            void navigator.clipboard.readText().then((text) => {
              if (text) activeEditor().insert(text);
            });
          },
        },
        { separator: true },
        { label: "Find…", hint: "Ctrl+F", run: () => activeEditor().openSearch() },
        { label: "Go to line…", hint: "Ctrl+G", run: () => void goToLineDialog() },
        { label: "Select all", hint: "Ctrl+A", run: () => activeEditor().selectAll() },
        { label: "Toggle comment", hint: "Ctrl+/", run: () => activeEditor().toggleComments() },
      ],
    },
    {
      label: "Insert",
      items: () => [
        { label: "Math", hint: "$…$", run: insertMath },
        { label: "Symbol…", run: showSymbols },
        {
          label: "Figure…",
          run: () => void insertFigure(),
        },
        {
          label: "Table…",
          run: () =>
            openTableWizard((latex) => {
              activeEditor().insert(latex);
            }),
        },
        { label: "Citation", run: () => insertSnippet("\\cite{key}", "key") },
        {
          label: "Abstract",
          run: () =>
            insertSnippet(
              "\\begin{abstract}\n  Summary of the paper.\n\\end{abstract}",
              "Summary of the paper.",
            ),
        },
        { label: "Keywords", run: () => insertSnippet("\\textbf{Keywords:} keyword one, keyword two") },
        { label: "Title", run: () => activeEditor().wrap("\\title{", "}", "Title") },
      ],
    },
    {
      label: "View",
      items: () => [
        { label: "Command palette…", hint: "Ctrl+P", run: () => void showPalette() },
        { separator: true },
        { label: "Find in PDF…", hint: "Ctrl+F", run: openPdfFind },
        { label: "Fold all", hint: "Ctrl+Alt+[", run: () => activeEditor().foldAll() },
        { label: "Unfold all", hint: "Ctrl+Alt+]", run: () => activeEditor().unfoldAll() },
        {
          label: "Split editor",
          hint: "Ctrl+Shift+E",
          checked: () => !ui.editor2Pane.hidden,
          run: () => void toggleSplit(),
        },
        { separator: true },
        { label: "Theme…", run: showThemes },
        { separator: true },
        {
          label: "Split view",
          checked: () => state.settings.layout === "split",
          run: () => {
            state.settings.layout = "split";
            applySettings();
          },
        },
        {
          label: "Editor only",
          checked: () => state.settings.layout === "editor",
          run: () => {
            state.settings.layout = "editor";
            applySettings();
          },
        },
        {
          label: "PDF only",
          checked: () => state.settings.layout === "pdf",
          run: () => {
            state.settings.layout = "pdf";
            applySettings();
          },
        },
        { separator: true },
        {
          label: "Sidebar on the left",
          checked: () => state.settings.sidebarSide === "left",
          run: () => {
            state.settings.sidebarSide = "left";
            applySettings();
          },
        },
        {
          label: "Sidebar on the right",
          checked: () => state.settings.sidebarSide === "right",
          run: () => {
            state.settings.sidebarSide = "right";
            applySettings();
          },
        },
        {
          label: "PDF on the right",
          checked: () => state.settings.pdfSide === "right",
          run: () => {
            state.settings.pdfSide = "right";
            applySettings();
          },
        },
        {
          label: "PDF on the left",
          checked: () => state.settings.pdfSide === "left",
          run: () => {
            state.settings.pdfSide = "left";
            applySettings();
          },
        },
        {
          label: "Show editor tabs",
          checked: () => state.settings.showTabs,
          run: () => {
            state.settings.showTabs = !state.settings.showTabs;
            applySettings();
          },
        },
        {
          label: "Equation preview on hover",
          checked: () => state.settings.equationPreview,
          run: () => {
            state.settings.equationPreview = !state.settings.equationPreview;
            applySettings();
          },
        },
        {
          label: "Tab autocomplete",
          checked: () => state.settings.autoComplete,
          run: () => {
            state.settings.autoComplete = !state.settings.autoComplete;
            applySettings();
          },
        },
        {
          label: "Autosave",
          checked: () => state.settings.autoSave,
          run: () => {
            state.settings.autoSave = !state.settings.autoSave;
            applySettings();
            setStatus(`Autosave ${state.settings.autoSave ? "on" : "off"}`);
          },
        },
        { separator: true },
        {
          label: "Show file sidebar",
          hint: "Ctrl+B",
          checked: () => state.settings.sidebarOpen,
          run: toggleSidebar,
        },
      ],
    },
    {
      label: "Format",
      items: () => [
        { label: "Bold", run: () => activeEditor().wrap("\\textbf{", "}", "text") },
        { label: "Italics", run: () => activeEditor().wrap("\\textit{", "}", "text") },
        { separator: true },
        { label: "Bullet list", run: () => makeList("itemize") },
        { label: "Numbered list", run: () => makeList("enumerate") },
        { separator: true },
        { label: "Increase indentation", run: () => activeEditor().indent("in") },
        { label: "Decrease indentation", run: () => activeEditor().indent("out") },
        { separator: true },
        { label: "Normal", run: () => applyParagraphStyle(null) },
        { label: "Section", run: () => applyParagraphStyle("section") },
        { label: "Subsection", run: () => applyParagraphStyle("subsection") },
        { label: "Subsubsection", run: () => applyParagraphStyle("subsubsection") },
        { label: "Paragraph", run: () => applyParagraphStyle("paragraph") },
        { label: "Subparagraph", run: () => applyParagraphStyle("subparagraph") },
      ],
    },
  ];
}

// ---------------------------------------------------------------- wiring

// ---------------------------------------------------------------- theming

/** Accent reported by the desktop session, if the shell could read it. */
let desktopAccent: string | null = null;
/** The theme currently painted, so the top bar and the editor can follow it. */
let activeTheme: Theme = themeById("default-light");

/**
 * Resolve a settings id to a theme. An id that no longer exists — an old
 * `"system"` choice, or a palette that was renamed — falls back to the default
 * rather than leaving the window unpainted.
 */
function resolveTheme(id: string): Theme {
  return themeById(id) ?? themeById("default-dark");
}

/** Paint the palette onto `<html>`; `<html data-theme>` drives native widgets. */
function applyTheme(id: string): void {
  const theme = resolveTheme(id);
  const root = document.documentElement;
  // Inline custom properties beat the stylesheet blocks, so one pass replaces
  // the previous theme completely — no need to clear anything first.
  paintTokens(root.style, resolveTokens(theme, desktopAccent));
  root.dataset.theme = theme.dark ? "dark" : "light";
  root.dataset.themeId = theme.id;
  activeTheme = theme;
}

/** What the editor needs in order to paint its syntax colours. */
function editorTheme(): EditorTheme {
  return { dark: activeTheme.dark, syntax: activeTheme.syntax };
}

/** Apply a theme, hand it to the editor and remember it. */
function chooseTheme(id: string): void {
  state.settings.theme = id;
  applyTheme(id);
  editor?.setTheme(editorTheme());
  second?.setTheme(editorTheme());
  saveSettings(state.settings);
}

/** Paint the saved theme before the editor exists. */
function restoreTheme(): void {
  // Migrate the old standalone key, which only ever held "light" or "dark".
  // `themeById` falls back to the first palette, so it can never be used to
  // test whether an id exists — that test was always false and the migration
  // never ran.
  const legacy = localStorage.getItem("latexpad.theme");
  const known = THEMES.some((theme) => theme.id === state.settings.theme);
  if ((legacy === "light" || legacy === "dark") && !known) {
    state.settings.theme = `default-${legacy}`;
    localStorage.setItem("latexpad.theme", state.settings.theme);
  }
  applyTheme(state.settings.theme);
}

/** Theme ▸ picker: every palette, applied as you click, with a live preview. */
function showThemes(): void {
  openModal("Theme", (body, close) => {
    const grid = document.createElement("div");
    grid.className = "theme-grid";

    const cards: HTMLButtonElement[] = [];
    for (const theme of THEMES) {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "theme-card";
      card.dataset.themeId = theme.id;
      card.title = theme.dark ? `${theme.name} (dark)` : `${theme.name} (light)`;

      // Preview drawn from the theme's own tokens, not the active palette.
      const preview = document.createElement("span");
      preview.className = "theme-preview";
      preview.style.setProperty("--card-bg", theme.tokens.bg);
      preview.style.setProperty("--card-panel", theme.tokens.panel);
      preview.style.setProperty("--card-text", theme.tokens.text);
      preview.style.setProperty("--card-accent", theme.tokens.accent);
      const accentBar = document.createElement("span");
      accentBar.className = "theme-accent";
      const line = document.createElement("span");
      line.className = "theme-line";
      const line2 = document.createElement("span");
      line2.className = "theme-line short";
      preview.append(accentBar, line, line2);

      const name = document.createElement("span");
      name.className = "theme-name";
      name.textContent = theme.name;

      card.append(preview, name);
      card.addEventListener("click", () => {
        chooseTheme(theme.id);
        for (const item of cards) item.classList.toggle("active", item.dataset.themeId === theme.id);
      });
      cards.push(card);
      grid.append(card);
    }

    for (const item of cards) {
      item.classList.toggle("active", item.dataset.themeId === activeTheme.id);
    }

    const note = document.createElement("p");
    note.className = "modal-text";
    note.textContent = "The editor's syntax colours change with the theme. Esc closes this.";
    body.append(grid, note);

    // Esc closes through the shared modal host; the button is a second way out.
    void close;
  });
}

interface DesktopTheme {
  dark: boolean;
  accent: string;
  font: string;
  mono: string;
}

/**
 * Shipping guard. A release build has no WebKit developer extras, but the
 * webview still shows its stock context menu (reload, back, "Inspect Element"
 * when extras are on) and F12/Ctrl+Shift+I can reach the inspector wherever it
 * exists. Dev builds keep all of it — our debug flags depend on it.
 */
function lockDownWebview(): void {
  if (import.meta.env.DEV) return;
  document.addEventListener("contextmenu", (event) => event.preventDefault());
  window.addEventListener("keydown", (event) => {
    const isInspectorShortcut =
      event.key === "F12" ||
      (event.ctrlKey &&
        event.shiftKey &&
        ["i", "I", "j", "J", "c", "C"].includes(event.key));
    if (isInspectorShortcut) {
      event.preventDefault();
      event.stopPropagation();
    }
  });
}

/**
 * Adopt the desktop's fonts, and note its accent colour and light/dark
 * preference. Fonts always come from the session — themes are about colour —
 * while the accent is only used by the two default themes.
 */
async function applyDesktopTheme(): Promise<void> {
  const theme = await invoke<DesktopTheme>("desktop_theme").catch(() => null);
  if (!theme) return;

  // gsettings reports "Adwaita Sans 11" — CSS wants the family and its own size.
  const family = (value: string): string => value.replace(/\s+\d+(?:\.\d+)?$/, "").trim();
  const style = document.documentElement.style;
  style.setProperty("--font-ui", `"${family(theme.font)}", system-ui, sans-serif`);
  style.setProperty("--font-mono", `"${family(theme.mono)}", ui-monospace, monospace`);
  desktopAccent = theme.accent;
}

/** Show or hide the file sidebar (and remember it in settings). */
function toggleSidebar(): void {
  state.settings.sidebarOpen = !state.settings.sidebarOpen;
  applySettings();
}

/** Paint the rail's active tick: only while a panel is actually showing. */
function syncRailState(): void {
  for (const button of ui.railButtons) {
    const active = state.settings.sidebarOpen && button.dataset.panel === state.sidebarPanel;
    button.classList.toggle("is-active", active);
    button.setAttribute("aria-pressed", String(active));
  }
}

/**
 * Choose what the sidebar shows. The rail stays put either way — that is the
 * point of it — and clicking a section also brings the panel back after it was
 * collapsed.
 */
function showSidebarPanel(panel: "files" | "search" | "outline"): void {
  state.sidebarPanel = panel;
  ui.filesPanel.hidden = panel !== "files";
  ui.searchPanel.hidden = panel !== "search";
  ui.outlinePanel.hidden = panel !== "outline";
  syncRailState();
  ui.sidebarTitle.textContent =
    panel === "search"
      ? "Search"
      : panel === "outline"
        ? "Outline"
        : state.root
          ? baseName(state.root)
          : "Files";
  if (!state.settings.sidebarOpen) {
    state.settings.sidebarOpen = true;
    applySettings();
  }
  if (panel === "search") {
    ui.searchInput.focus();
    ui.searchInput.select();
    void runSearch();
  }
  if (panel === "outline") void refreshOutline();
}

/** Read the project's headings for the outline panel. */
async function refreshOutline(): Promise<void> {
  const root = state.root;
  if (!root) {
    state.outline = [];
    ui.outlineList.replaceChildren();
    ui.outlineStatus.textContent = "Open a folder to see its outline.";
    return;
  }
  try {
    state.outline = await projectOutline(root);
  } catch (error) {
    ui.outlineStatus.textContent = String(error);
    return;
  }
  renderOutline(ui.outlineList, state.outline, {
    root,
    onPick: (entry) => void openOutlineEntry(entry),
  });
  const count = state.outline.length;
  ui.outlineStatus.textContent = count
    ? `${count} ${count === 1 ? "heading" : "headings"}`
    : "No sections yet.";
}

/** Send the editor to a heading. */
async function openOutlineEntry(entry: OutlineEntry): Promise<void> {
  await openDocument(entry.path);
  const view = viewForPath(entry.path) ?? editor;
  view.jumpToLine(entry.line);
  markActiveOutline(ui.outlineList, entry.path, entry.line);
  setStatus(`${baseName(entry.path)} · line ${entry.line}`);
}

/**
 * Everything the palette can reach: menu actions, files the editor can open,
 * headings, maths symbols and the settings the View menu toggles.
 *
 * Built fresh each time it opens — the menus are lazy (they read current state),
 * and a file may have appeared since the last time.
 */
async function buildPaletteItems(): Promise<PaletteItem[]> {
  const items: PaletteItem[] = [];

  for (const menu of buildMenus()) {
    for (const entry of menu.items()) {
      if (entry.separator || !entry.label || !entry.run) continue;
      if (entry.disabled?.()) continue;
      const action = entry.run;
      items.push({
        kind: "command",
        title: entry.label,
        meta: menu.label,
        hint: entry.hint,
        run: action,
      });
    }
  }

  for (const row of state.tree) {
    if (row.is_dir || !/\.(tex|bib|sty|cls)$/i.test(row.name)) continue;
    const folder = row.path.slice(0, Math.max(0, row.path.length - row.name.length - 1));
    const relative = state.root ? folder.replace(state.root, "").replace(/^[\\/]/, "") : "";
    items.push({
      kind: "file",
      title: row.name,
      meta: relative || "project root",
      run: () => void openDocument(row.path),
    });
  }

  if (state.root) {
    if (!state.outline.length) {
      state.outline = await projectOutline(state.root).catch(() => state.outline);
    }
    for (const entry of state.outline) {
      items.push({
        kind: "section",
        title: entry.title,
        meta: `${baseName(entry.path)}:${entry.line}`,
        run: () => void openOutlineEntry(entry),
      });
    }
  }

  // Symbols insert at the caret; the LaTeX name is the title because that is
  // what people type, with the glyph beside it as the description.
  for (const symbol of MATH_SYMBOLS) {
    items.push({
      kind: "symbol",
      title: symbol.latex,
      meta: symbol.glyph,
      run: () => insertSnippet(symbol.latex),
    });
  }

  for (const theme of THEMES) {
    items.push({
      kind: "setting",
      title: `Theme: ${theme.name}`,
      meta: theme.id === state.settings.theme ? "current" : "",
      run: () => chooseTheme(theme.id),
    });
  }

  const toggles: { label: string; on: () => boolean; flip: () => void }[] = [
    {
      label: "Autocomplete",
      on: () => state.settings.autoComplete,
      flip: () => {
        state.settings.autoComplete = !state.settings.autoComplete;
      },
    },
    {
      label: "Equation preview on hover",
      on: () => state.settings.equationPreview,
      flip: () => {
        state.settings.equationPreview = !state.settings.equationPreview;
      },
    },
    {
      label: "Compile on save",
      on: () => state.settings.autoCompileOnSave,
      flip: () => {
        state.settings.autoCompileOnSave = !state.settings.autoCompileOnSave;
      },
    },
    {
      label: "Editor tabs",
      on: () => state.settings.showTabs,
      flip: () => {
        state.settings.showTabs = !state.settings.showTabs;
      },
    },
    {
      label: "Invert PDF",
      on: () => state.settings.pdfInvert,
      flip: () => {
        state.settings.pdfInvert = !state.settings.pdfInvert;
        pdf.setInvert(state.settings.pdfInvert);
        ui.pdfInvert.checked = state.settings.pdfInvert;
      },
    },
    {
      label: "File sidebar",
      on: () => state.settings.sidebarOpen,
      flip: () => {
        state.settings.sidebarOpen = !state.settings.sidebarOpen;
      },
    },
  ];
  for (const toggle of toggles) {
    items.push({
      kind: "setting",
      title: `${toggle.label}: ${toggle.on() ? "on" : "off"}`,
      meta: "toggle",
      run: () => {
        toggle.flip();
        applySettings();
        saveSettings(state.settings);
      },
    });
  }

  return items;
}

/** Open the palette with a freshly built list. */
async function showPalette(): Promise<void> {
  palette.open(await buildPaletteItems());
}

/** Refresh the citation keys the completion list offers. */
async function refreshBibKeys(): Promise<void> {
  if (!state.root) {
    setBibEntries([]);
    return;
  }
  try {
    setBibEntries(await projectBibEntries(state.root));
  } catch {
    setBibEntries([]);
  }
}

/** Timer and sequence behind the search box: one run per quiet keystroke. */
let searchTimer = 0;
let searchSeq = 0;

function scheduleSearch(): void {
  window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => void runSearch(), 160);
}

/** Run the query in the box and paint the grouped results. */
async function runSearch(): Promise<void> {
  const query = ui.searchInput.value;
  const root = state.root;
  const seq = ++searchSeq;

  if (!root) {
    ui.searchResults.replaceChildren();
    ui.searchStatus.textContent = "Open a folder to search it.";
    return;
  }
  if (!query.trim()) {
    ui.searchResults.replaceChildren();
    ui.searchStatus.textContent = "Every .tex, .bib, .sty and .cls file.";
    return;
  }

  let hits: SearchHit[] = [];
  try {
    hits = await searchProject(root, query, 200);
  } catch (error) {
    if (seq === searchSeq) ui.searchStatus.textContent = String(error);
    return;
  }
  // A later keystroke owns the panel now; this answer is stale.
  if (seq !== searchSeq) return;

  renderSearchResults(ui.searchResults, hits, {
    root,
    query,
    onPick: (hit) => void openSearchHit(hit),
  });
  const files = new Set(hits.map((hit) => hit.path)).size;
  ui.searchStatus.textContent =
    hits.length === 0
      ? `No matches for \u201c${query.trim()}\u201d`
      : `${hits.length} ${hits.length === 1 ? "line" : "lines"} in ${files} ${files === 1 ? "file" : "files"}`;
}

/**
 * Save every dirty buffer, so a disk-wide replace cannot lose an edit.
 *
 * Returns false when any buffer could not be written — the caller must then
 * abort, because replacing on disk would overwrite the unsaved edit.
 */
async function flushDirtyDocuments(): Promise<boolean> {
  for (const doc of state.docs) {
    if (!doc.dirty) continue;
    const view = viewForPath(doc.path);
    const text = view ? view.getText() : doc.text;
    try {
      await saveDocument(doc.path, text);
      doc.dirty = false;
    } catch (error) {
      setStatus(String(error));
      return false;
    }
  }
  renderTabsUI();
  return true;
}

/** Re-read the open documents after something else changed them on disk. */
async function reloadOpenDocuments(): Promise<void> {
  for (const doc of state.docs) {
    // A buffer that is dirty now was edited while the rewrite ran; the file on
    // disk is not the user's text any more, and replacing it would throw those
    // keystrokes away. Leave it, mark it, and let the user save.
    if (doc.dirty) continue;
    const fresh = await readDocument(doc.path).catch(() => null);
    if (fresh === null || fresh === doc.text) continue;
    doc.text = fresh;
    doc.dirty = false;
    if (doc.path === state.activePath) {
      applyingText = true;
      editor.setText(fresh);
      applyingText = false;
    } else if (doc.path === secondPath && second) {
      applyingText = true;
      second.setText(fresh);
      applyingText = false;
    }
  }
  renderTabsUI();
}

/**
 * Replace every match in the project.
 *
 * The edit happens on disk, so unsaved buffers are flushed first and reopened
 * from the new file afterwards — otherwise the editor would be holding text
 * that no longer matches the file the compile reads.
 */
async function replaceAllMatches(): Promise<void> {
  const root = state.root;
  const query = ui.searchInput.value;
  if (!root || !query.trim()) {
    setStatus("Type something to find first");
    return;
  }
  // Deleting text is worth a confirmation, and `window.confirm` is not
  // reliable inside a webview — the app's own modal is.
  if (
    !ui.replaceInput.value &&
    !(await confirmAction(
      "Replace with nothing?",
      `Every “${query.trim()}” in the project will be deleted.`,
      "Delete them",
    ))
  ) {
    return;
  }

  if (!(await flushDirtyDocuments())) {
    setStatus("Could not save every open document — nothing was replaced");
    return;
  }
  try {
    const outcome = await replaceInProject(root, query, ui.replaceInput.value, false);
    await reloadOpenDocuments();
    await refreshTree();
    void runSearch();
    const files = `${outcome.files} ${outcome.files === 1 ? "file" : "files"}`;
    setStatus(
      outcome.replacements
        ? `Replaced ${outcome.replacements} ${outcome.replacements === 1 ? "match" : "matches"} in ${files}`
        : "Nothing to replace",
    );
    if (outcome.errors.length) setStatus(`${outcome.errors.length} of those files could not be written`);
  } catch (error) {
    setStatus(String(error));
  }
}

/** Open the file a result came from and put the caret on the match. */
async function openSearchHit(hit: SearchHit): Promise<void> {
  await openDocument(hit.path);
  // The hit may live in the split pane; `activate` focuses that pane without
  // touching the first editor, so the jump has to go to the same view.
  const view = viewForPath(hit.path) ?? editor;
  view.selectInLine(hit.line, hit.column, hit.length);
  markActiveResult(ui.searchResults, hit.path, hit.line);
  setStatus(`${baseName(hit.path)} · line ${hit.line}`);
}

/** Re-read the project tree from disk. */
async function refreshTree(): Promise<void> {
  if (!state.root) return;
  try {
    state.tree = await projectTree(state.root);
    renderTree();
  } catch (error) {
    setStatus(String(error));
  }
  // Files may have changed under the results; re-run whatever is typed.
  if (state.sidebarPanel === "search" && ui.searchInput.value.trim()) void runSearch();
  if (state.sidebarPanel === "outline") void refreshOutline();
  void refreshBibKeys();
}

/**
 * The tab strip hides its scrollbar (GTK overlay scrollbars float on top of the
 * tabs and steal their clicks), so a vertical wheel over the strip scrolls it
 * sideways instead. Trackpad and shift+wheel horizontal deltas pass through.
 */
function wireTabScroll(): void {
  ui.tabs.addEventListener(
    "wheel",
    (event) => {
      if (event.deltaX !== 0) return;
      if (ui.tabs.scrollWidth <= ui.tabs.clientWidth) return;
      ui.tabs.scrollLeft += event.deltaY;
      event.preventDefault();
      updateTabsFade();
    },
    { passive: false },
  );
  ui.tabs.addEventListener("scroll", updateTabsFade, { passive: true });
  window.addEventListener("resize", updateTabsFade);
}

/**
 * Custom title bar (the window is undecorated): window controls, drag-to-move
 * via `data-tauri-drag-region` in the markup, double-click to maximise, and
 * eight invisible resize edges that hand resizing back to the window manager.
 */
function wireTitlebar(): void {
  const appWindow = getCurrentWindow();

  ui.winMin.addEventListener("click", () => void appWindow.minimize());
  ui.winMax.addEventListener("click", () => void appWindow.toggleMaximize());
  ui.winClose.addEventListener("click", () => {
    // A rejected close used to be silent (and looked like a dead button); say
    // what happened instead of leaving the window up with no explanation.
    void appWindow.close().catch((error) => setStatus(`Close failed: ${error}`));
  });
  /**
   * Title bar: drag to move, double-click to maximise.
   *
   * Both gestures start with the same press, so the drag must not begin until
   * the pointer actually moves. Starting an interactive move on the press
   * hands the pointer to the window manager, and the second press of a
   * double-click is then delivered to it instead of the page — which is why
   * double-clicking a `data-tauri-drag-region` title bar does nothing on
   * GNOME. Waiting for 3 px of movement keeps the whole double-click ours.
   */
  ui.titlebar.addEventListener("mousedown", (event) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest(".window-controls")) return;

    if (event.detail === 2) {
      event.preventDefault();
      void appWindow.toggleMaximize();
      return;
    }

    const fromX = event.clientX;
    const fromY = event.clientY;
    const stop = (): void => {
      window.removeEventListener("mousemove", onMove, true);
      window.removeEventListener("mouseup", stop, true);
    };
    const onMove = (move: MouseEvent): void => {
      if (Math.abs(move.clientX - fromX) < 3 && Math.abs(move.clientY - fromY) < 3) return;
      stop();
      void appWindow.startDragging();
    };
    window.addEventListener("mousemove", onMove, true);
    window.addEventListener("mouseup", stop, true);
  });

  const syncMaximised = (maximised: boolean): void => {
    document.body.classList.toggle("maximized", maximised);
    ui.winMax.title = maximised ? "Restore" : "Maximise";
    ui.winMax.setAttribute("aria-label", ui.winMax.title);
    ui.winMax.dataset.restore = maximised ? "true" : "false";
  };
  void appWindow.isMaximized().then(syncMaximised);
  // One IPC round-trip per resize event would queue a promise for every frame
  // of a window drag; the maximised state only matters once the drag settles.
  let maximiseTimer = 0;
  void appWindow.onResized(() => {
    // Corners stay rounded while the window is resized. Squaring them during
    // the drag was a paint-cost workaround, but it made every resize flash a
    // square window; the cost is not worth a shape that changes under the
    // pointer.
    clearTimeout(maximiseTimer);
    maximiseTimer = window.setTimeout(() => void appWindow.isMaximized().then(syncMaximised), 150);
  });

  for (const handle of document.querySelectorAll<HTMLElement>(".resize-handle")) {
    handle.addEventListener("pointerdown", (event) => {
      event.preventDefault();
      void appWindow.startResizeDragging(event.currentTarget instanceof HTMLElement
        ? (event.currentTarget.dataset.resize as ResizeDir)
        : "East");
    });
  }
}

/**
 * Shows the floating zoom pill and fades it out after a short idle period. It
 * stays put while the pointer is over it or the zoom menu is open, so the fade
 * never takes the control away mid-interaction.
 */
const PDF_TOOLBAR_IDLE_MS = 2200;
let pdfToolbarTimer = 0;
/** Tracked explicitly rather than via :hover, which cannot be driven in tests. */
let pointerOnPdfToolbar = false;

/** Reveal the floating zoom pill and re-arm its idle fade. */
function showPdfToolbar(): void {
  ui.pdfToolbar.classList.add("is-visible");
  window.clearTimeout(pdfToolbarTimer);
  pdfToolbarTimer = window.setTimeout(() => {
    const busy = ui.pdfZoomMenu.hidden === false || pointerOnPdfToolbar;
    if (busy) {
      showPdfToolbar(); // re-arm while the user is still interacting
      return;
    }
    ui.pdfToolbar.classList.remove("is-visible");
  }, PDF_TOOLBAR_IDLE_MS);
}

/**
 * PDF zoom control: step buttons, a dropdown with explicit percentages and the
 * two fit modes, plus the colour-inversion toggle. Zoom and inversion are pure
 * UI preferences, so they live in settings and survive restarts.
 */
function jumpToPdfWord(page: number, hit: WordHit | null, point: { x: number; y: number }): void {
  void (async () => {
    const doc = activeDoc();
    if (hit) pdf.flash(page, hit.rect);

    // Where to ask SyncTeX about: the word/formula box, or the raw click for a
    // picture, which has nothing in the text layer.
    const reverse = await syncReverse(
      page,
      hit ? hit.rect.x + hit.rect.width / 2 : point.x,
      hit ? hit.rect.y + hit.rect.height / 2 : point.y,
    ).catch(() => null);
    if (!doc || !reverse) {
      setStatus(`No source line for this position`);
      return;
    }

    // Figures, tables and listings: the click is inside a float, so the useful
    // destination is the whole environment rather than one stray word.
    const floatEnv = editor.enclosingFloat(reverse.line);

    if (hit?.kind === "math") {
      const result = editor.selectMathSpan(reverse.line);
      setStatus(
        result.selected
          ? `Page ${page} → line ${result.line} · formula`
          : `Page ${page} → line ${result.line}`,
      );
      return;
    }

    if (hit) {
      const result = editor.selectWordInLine(
        reverse.line,
        hit.word,
        hit.ratio,
        hit.context,
        floatEnv ? { fromLine: floatEnv.fromLine, toLine: floatEnv.toLine } : undefined,
        { before: hit.before ?? [], after: hit.after ?? [] },
      );
      if (result.selected) {
        setStatus(`Page ${page} → line ${result.line} · "${hit.word}"`);
        return;
      }
    }

    if (floatEnv) {
      const result = editor.selectEnvironment(floatEnv.fromLine);
      // Mark the float's first typeset box so the page shows what was chosen.
      const box = await syncForward(doc.path, floatEnv.fromLine).catch(() => null);
      if (box) pdf.flash(box.page, box, "line");
      setStatus(`Page ${page} → line ${result.line} · ${result.name ?? "float"}`);
      return;
    }

    editor.jumpToLine(reverse.line);
    setStatus(`Page ${page} → line ${reverse.line}`);
  })();
}

function wirePdfZoom(): void {
  const setZoom = (
    mode: number | "fit-width" | "fit-height",
    anchor?: { clientX: number; clientY: number },
  ): void => {
    pdf.setZoom(mode, anchor);
    state.settings.pdfZoom = mode;
    saveSettings(state.settings);
    ui.pdfZoomInput.value = String(pdf.zoomPercent);
    showPdfToolbar();
  };
  const step = (delta: number, anchor?: { clientX: number; clientY: number }): void =>
    setZoom(pdf.zoomPercent + delta, anchor);

  ui.pdfZoomIn.addEventListener("click", () => step(10));
  ui.pdfZoomOut.addEventListener("click", () => step(-10));

  ui.pdfToolbar.addEventListener("pointerenter", () => {
    pointerOnPdfToolbar = true;
    showPdfToolbar();
  });
  ui.pdfToolbar.addEventListener("pointerleave", () => {
    pointerOnPdfToolbar = false;
    showPdfToolbar();
  });

  // The pill appears whenever the pointer (or focus) is in the PDF view.
  const pane = ui.pdfContainer.parentElement ?? ui.pdfContainer;
  for (const target of [pane, ui.pdfToolbar]) {
    target.addEventListener("pointermove", showPdfToolbar, { passive: true });
    target.addEventListener("pointerdown", showPdfToolbar, { passive: true });
    target.addEventListener("wheel", showPdfToolbar, { passive: true });
    target.addEventListener("focusin", showPdfToolbar);
  }

  // Ctrl + wheel zooms (trackpad pinch arrives the same way). Deltas are
  // accumulated over a short window so one gesture becomes one step instead of
  // a re-render per wheel event.
  let wheelAccum = 0;
  let wheelTimer = 0;
  pane.addEventListener(
    "wheel",
    (event) => {
      if (!(event.ctrlKey || event.metaKey)) return;
      event.preventDefault();
      wheelAccum += event.deltaY;
      window.clearTimeout(wheelTimer);
      const anchor = { clientX: event.clientX, clientY: event.clientY };
      wheelTimer = window.setTimeout(() => {
        const steps = Math.max(1, Math.min(4, Math.round(Math.abs(wheelAccum) / 50)));
        const delta = wheelAccum < 0 ? 10 * steps : -10 * steps;
        wheelAccum = 0;
        step(delta, anchor);
      }, 90);
    },
    { passive: false },
  );


  const openMenu = (open: boolean): void => {
    ui.pdfZoomMenu.hidden = !open;
    if (open) {
      showPdfToolbar();
      ui.pdfZoomInput.value = String(pdf.zoomPercent);
      ui.pdfZoomInput.select();
    }
  };
  ui.pdfZoomBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    // `hidden` is boolean | "until-found" in the DOM types, so compare to false.
    openMenu(ui.pdfZoomMenu.hidden !== false);
  });

  ui.pdfZoomMenu.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const preset = target.closest<HTMLElement>("[data-preset]");
    if (preset?.dataset.preset) {
      setZoom(Number(preset.dataset.preset));
      openMenu(false);
      return;
    }
    const action = target.closest<HTMLElement>("[data-zoom]")?.dataset.zoom;
    if (action === "in") step(10);
    else if (action === "out") step(-10);
    else if (action === "fit-width" || action === "fit-height") setZoom(action);
    if (action) openMenu(false);
  });

  const commitInput = (): void => {
    const value = Number(ui.pdfZoomInput.value.replace(/[^\d.]/g, ""));
    if (Number.isFinite(value) && value >= 25) {
      setZoom(value);
      openMenu(false);
    } else {
      openMenu(false);
    }
  };
  ui.pdfZoomInput.addEventListener("keydown", (event) => {
    // Keep typing here from reaching the editor's keymap.
    event.stopPropagation();
    if (event.key === "Enter") {
      event.preventDefault();
      commitInput();
    } else if (event.key === "Escape") {
      event.preventDefault();
      openMenu(false);
    }
  });
  // No blur handler on purpose: it fires whenever the window loses focus, which
  // silently turned "fit to width" into a fixed percentage.

  ui.pdfInvert.addEventListener("change", () => {
    pdf.setInvert(ui.pdfInvert.checked);
    state.settings.pdfInvert = ui.pdfInvert.checked;
    saveSettings(state.settings);
  });

  // Click anywhere else to dismiss the menu.
  window.addEventListener("click", (event) => {
    if (ui.pdfZoomMenu.hidden) return;
    const target = event.target;
    if (target instanceof Node && ui.pdfZoomMenu.contains(target)) return;
    if (target instanceof Node && ui.pdfZoomBtn.contains(target)) return;
    openMenu(false);
  });

  // Shortcuts match the labels in the menu.
  window.addEventListener("keydown", (event) => {
    if (!(event.ctrlKey || event.metaKey)) return;
    if (event.key === "=" || event.key === "+") {
      event.preventDefault();
      step(10);
    } else if (event.key === "-" || event.key === "_") {
      event.preventDefault();
      step(-10);
    } else if (event.key === "0") {
      event.preventDefault();
      setZoom("fit-width");
    } else if (event.key === "9") {
      event.preventDefault();
      setZoom("fit-height");
    }
  });
}

/** Enable dragging the divider between the editor and the PDF. */
/**
 * Show a probe result where nothing else writes: the status bar is fair game
 * for the user (a click overwrites it), the centred title is not.
 */
function reportProbe(text: string): void {
  ui.status.textContent = text;
  ui.titlebarTitle.textContent = text;
}

/**
 * Double-click in the PDF: resolve the word under the pointer and put the caret
 * on that exact word in the editor.
 *
 * Two lookups run: pdf.js's text layer gives the word and where it sits on its
 * printed line, and SyncTeX gives the source line for that position. The editor
 * then picks the same occurrence within the line (see `selectWordInLine`).
 */
/**
 * Freeze selection for the duration of a handle drag.
 *
 * `preventDefault` on pointerdown stops the browser starting a selection, but
 * a drag that leaves the handle can still extend one, so while `body.resizing`
 * is set CSS turns selection off for the whole window and pins the cursor. The
 * divider between the editor and the preview is dragged *across the editor*,
 * which is exactly where a stray selection is most visible.
 */
function beginResize(cursor: "col-resize" | "row-resize"): void {
  document.body.classList.add("resizing");
  document.body.classList.toggle("resizing-col", cursor === "col-resize");
  document.body.classList.toggle("resizing-row", cursor === "row-resize");
}

function endResize(): void {
  document.body.classList.remove("resizing", "resizing-col", "resizing-row");
}

function wireSplitter(): void {
  let dragging = false;
  ui.divider.addEventListener("pointerdown", (event) => {
    dragging = true;
    // Without this the platform starts a text selection on the press and the
    // drag over the editor extends it — the whole pane turns blue mid-drag.
    event.preventDefault();
    beginResize("col-resize");
    // The grip turns accent while dragging, the same signal the panel handles
    // give, so the pointer has confirmation that it grabbed something.
    ui.divider.classList.add("dragging");
    try {
      ui.divider.setPointerCapture(event.pointerId);
    } catch {
      // A synthetic pointer (the probe) has nothing to capture.
    }
  });
  ui.divider.addEventListener("pointermove", (event) => {
    if (!dragging) return;
    const bounds = ui.workspace.getBoundingClientRect();
    // The divider's distance from the preview's outer edge is the preview's
    // width, whichever side it is on.
    const fromEdge =
      state.settings.pdfSide === "left" ? event.clientX - bounds.left : bounds.right - event.clientX;
    const ratio = Math.min(0.85, Math.max(0.15, fromEdge / bounds.width));
    const pdf = ui.workspace.querySelector<HTMLElement>(".pdf-pane");
    const editors = ui.workspace.querySelectorAll<HTMLElement>(".editor-pane");
    if (!pdf) return;
    pdf.style.flex = `0 0 ${ratio * 100}%`;
    for (const editor of editors) editor.style.flex = "1 1 0";
  });
  ui.divider.addEventListener("pointerup", (event) => {
    dragging = false;
    endResize();
    ui.divider.classList.remove("dragging");
    try {
      ui.divider.releasePointerCapture(event.pointerId);
    } catch {
      // Nothing captured.
    }
  });
}

const GRAMMAR_MIN_HEIGHT = 80;
const GRAMMAR_HEIGHT_KEY = "latexpad.grammarHeight";
const PROBLEMS_MIN_HEIGHT = 80;
const PROBLEMS_HEIGHT_KEY = "latexpad.problemsHeight";

/** Clamp a number into `[min, max]`. */
function clampNumber(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/** Resize a bottom panel, respecting its minimum and remembering the height. */
function setPanelHeight(panel: HTMLElement, key: string, min: number, pixels: number): void {
  const max = Math.round(window.innerHeight * 0.85);
  const height = Math.round(clampNumber(pixels, min, max));
  panel.style.height = `${height}px`;
  localStorage.setItem(key, String(height));
}

/** Re-apply a remembered panel height, if there is one that still fits. */
function restorePanelHeight(panel: HTMLElement, key: string, min: number): void {
  const saved = Number(localStorage.getItem(key));
  if (Number.isFinite(saved) && saved >= min) panel.style.height = `${saved}px`;
}

/**
 * Drag (or arrow-key) a panel's grip. Shared by the suggestions panel and the
 * compiler log so both behave identically — the log used to be a fixed-height
 * strip, and a long Tectonic transcript needed a scroller to read.
 */
function wirePanelResize(panel: HTMLElement, handle: HTMLElement, key: string, min: number): void {
  let dragging = false;
  let startY = 0;
  let startHeight = 0;

  handle.addEventListener("pointerdown", (event) => {
    dragging = true;
    startY = event.clientY;
    const rect = panel.getBoundingClientRect();
    startHeight = rect.height;
    panel.style.height = `${Math.round(rect.height)}px`;
    handle.classList.add("dragging");
    beginResize("row-resize");
    try {
      handle.setPointerCapture(event.pointerId);
    } catch {
      // Synthetic events have no capturable pointer.
    }
    event.preventDefault();
  });

  handle.addEventListener("pointermove", (event) => {
    if (!dragging) return;
    setPanelHeight(panel, key, min, startHeight + (startY - event.clientY));
  });

  const stop = (event: PointerEvent) => {
    if (!dragging) return;
    dragging = false;
    endResize();
    handle.classList.remove("dragging");
    try {
      handle.releasePointerCapture(event.pointerId);
    } catch {
      // Nothing captured.
    }
  };
  handle.addEventListener("pointerup", stop);
  handle.addEventListener("pointercancel", stop);

  handle.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    const current = panel.getBoundingClientRect().height;
    setPanelHeight(panel, key, min, current + (event.key === "ArrowUp" ? 16 : -16));
    event.preventDefault();
  });
}

/** Wire both bottom panels' grips. */
function wirePanelResizes(): void {
  wirePanelResize(ui.grammarPanel, ui.grammarResize, GRAMMAR_HEIGHT_KEY, GRAMMAR_MIN_HEIGHT);
  wirePanelResize(ui.problemsPanel, ui.problemsResize, PROBLEMS_HEIGHT_KEY, PROBLEMS_MIN_HEIGHT);
}

/**
 * Start the app: theme, editor, PDF pane, chrome, wiring, then the first
 * document. Every step is idempotent so a reload cannot duplicate state.
 */
// ------------------------------------------------------- find in the PDF

let pdfFindTotal = 0;
let pdfFindIndex = 0;
let pdfFindTimer = 0;

const pdfHasFocus = (): boolean =>
  ui.pdfContainer.contains(document.activeElement) ||
  ui.pdfPane.contains(document.activeElement) ||
  ui.workspace.dataset.layout === "pdf";

function setPdfFindCount(): void {
  ui.pdfFindCount.textContent = pdfFindTotal ? `${pdfFindIndex + 1}/${pdfFindTotal}` : "0/0";
  ui.pdfFindCount.classList.toggle("is-empty", pdfFindTotal === 0);
}

async function runPdfFind(): Promise<void> {
  const query = ui.pdfFindInput.value;
  if (!query.trim()) {
    pdf.clearFind();
    pdfFindTotal = 0;
    setPdfFindCount();
    return;
  }
  // Searching a 167-page book reads every page's text: say so rather than
  // leaving the previous count on screen as if it still applied.
  ui.pdfFindCount.textContent = "…";
  ui.pdfFindCount.classList.remove("is-empty");
  const { matches } = await pdf.findText(query);
  pdfFindTotal = matches;
  if (!matches) {
    pdfFindIndex = 0;
    setPdfFindCount();
    return;
  }
  pdfFindIndex = pdf.showFind(0).index;
  setPdfFindCount();
}

function stepPdfFind(delta: number): void {
  if (!pdfFindTotal) return;
  pdfFindIndex = pdf.showFind(pdfFindIndex + delta).index;
  setPdfFindCount();
}

function openPdfFind(): void {
  ui.pdfFind.hidden = false;
  ui.pdfFindInput.focus();
  ui.pdfFindInput.select();
}

function closePdfFind(): void {
  ui.pdfFind.hidden = true;
  pdf.clearFind();
  pdfFindTotal = 0;
  pdfFindIndex = 0;
  setPdfFindCount();
  ui.pdfFindCount.textContent = "0/0";
}

ui.pdfFindInput.addEventListener("input", () => {
  window.clearTimeout(pdfFindTimer);
  pdfFindTimer = window.setTimeout(() => void runPdfFind(), 160);
});
ui.pdfFindInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    stepPdfFind(event.shiftKey ? -1 : 1);
  } else if (event.key === "Escape") {
    event.preventDefault();
    closePdfFind();
    if (!ui.editorHost.hidden) editor.focus();
  }
});
ui.pdfFindNext.addEventListener("click", () => stepPdfFind(1));
ui.pdfFindPrev.addEventListener("click", () => stepPdfFind(-1));
ui.pdfFindClose.addEventListener("click", () => closePdfFind());

// Clicking the preview has to put the keyboard there, or Ctrl+F would still
// open the editor's own search.
ui.pdfPane.addEventListener("pointerdown", () => {
  if (!ui.pdfContainer.contains(document.activeElement)) ui.pdfContainer.focus({ preventScroll: true });
});

// ------------------------------------------------------- save / print PDF

async function savePdfAs(): Promise<void> {
  if (!lastPdfPath) {
    setStatus("Compile first — there is no PDF to save yet");
    return;
  }
  const doc = activeDoc();
  const suggested = `${(doc?.name ?? "document").replace(/\.tex$/i, "")}.pdf`;
  const target = await save({
    title: "Save PDF as",
    defaultPath: `${state.root ?? ""}/${suggested}`,
    filters: [{ name: "PDF", extensions: ["pdf"] }],
  });
  if (typeof target !== "string") return;
  try {
    const bytes = await savePdfCopy(lastPdfPath, target);
    setStatus(`Saved ${target.split("/").pop()} (${Math.round(bytes / 1024)} KB)`);
  } catch (error) {
    setStatus(String(error));
  }
}

async function printPdf(): Promise<void> {
  if (!lastPdfPath) {
    setStatus("Compile first — there is no PDF to print yet");
    return;
  }
  try {
    // The OS viewer owns printing; handing it the built file is the only
    // path that works the same on every desktop.
    await openPath(lastPdfPath);
    setStatus("Opened the PDF in your viewer — print from there");
  } catch (error) {
    setStatus(String(error));
  }
}

// ------------------------------------------------------------ go to line

async function goToLineDialog(): Promise<void> {
  const view = activeEditor();
  const lines = view.view.state.doc.lines;
  const current = view.view.state.doc.lineAt(view.view.state.selection.main.head).number;
  const value = await promptText("Go to line", `Line (1–${lines})`, String(current), "42", "Go");
  if (!value) return;
  const target = Number.parseInt(value, 10);
  if (!Number.isFinite(target) || target < 1) {
    setStatus("Not a line number");
    return;
  }
  view.jumpToLine(Math.min(target, lines));
  view.focus();
}

// ------------------------------------------------------- second pane wiring

ui.editor2Close.addEventListener("click", () => void toggleSplit(false));
ui.editor2Select.addEventListener("change", () => void openInSecond(ui.editor2Select.value));

document.addEventListener("focusin", (event) => {
  const target = event.target as Node | null;
  if (!target) return;
  if (ui.editor2Host.contains(target)) {
    lastPane = "second";
    if (second) {
      const line = second.view.state.doc.lineAt(second.view.state.selection.main.head).number;
      ui.cursorStatus.textContent = `Ln ${line}`;
    }
  } else if (ui.editorHost.contains(target)) {
    lastPane = "first";
  }
});

// A tab that is already in the second pane focuses it rather than loading it
// twice; `activate` handles that, this keeps the header choice in step.
ui.compileLog.addEventListener("click", (event) => {
  const target = (event.target as HTMLElement).closest<HTMLElement>(".log-jump");
  if (!target?.dataset.file) return;
  const line = Number(target.dataset.line ?? 1);
  const column = target.dataset.column ? Number(target.dataset.column) : undefined;
  void openLogLine(target.dataset.file, line, column);
});

// Autosave also fires when the window loses focus, which is when a user is
// most likely to assume their work is on disk.
window.addEventListener("blur", () => {
  if (!state.settings.autoSave) return;
  if (state.activePath && activeDoc()?.dirty) void savePath(state.activePath, { autoCompile: false });
  if (secondPath && docFor(secondPath)?.dirty) void savePath(secondPath, { autoCompile: false });
});

// The webview can also be torn down without the close-request path (window
// manager, OS shutdown). Anything rejected after this point is teardown, not a
// startup failure.
window.addEventListener("pagehide", () => {
  appClosing = true;
});


async function boot(): Promise<void> {
  // A boot failure used to be invisible in release builds (no inspector, and the
  // menu bar simply never appeared). Surface it in the status bar, and in dev
  // also as a box, since that is where the detail is wanted.
  const reportBootError = (message: string): void => {
    console.error("latexpad boot error:", message);
    // A rejected invoke after boot, or while the webview is being torn down
    // on close, is not a startup failure — and painting "Startup error" on
    // the closing frame was exactly what users saw.
    if (booted || appClosing) return;
    const status = document.getElementById("status");
    if (status) status.textContent = "Startup error — see console";
    if (import.meta.env.DEV) {
      const box = document.createElement("pre");
      box.style.cssText =
        "position:fixed;left:8px;bottom:8px;z-index:9999;max-width:70ch;white-space:pre-wrap;" +
        "background:#3a1d1d;color:#ffb4b4;padding:8px;font:12px monospace;border-radius:4px";
      box.textContent = `boot error: ${message}`;
      document.body.append(box);
    }
  };
  window.addEventListener("error", (event) => reportBootError(event.message));
  window.addEventListener("unhandledrejection", (event) => reportBootError(String(event.reason)));
  lockDownWebview();
  // Desktop fonts/accent must land before the first paint of the editor.
  await applyDesktopTheme();
  restoreTheme();

  editor = createEditor(ui.editorHost, {
    onChange: () => {
      if (applyingText) return;
      const doc = activeDoc();
      if (doc) {
        doc.text = editor.getText();
        if (!doc.dirty) {
          doc.dirty = true;
          renderTabsUI();
        }
      }
      editor.clearHighlight();
      scheduleLint();
      scheduleAutoCompile();
      scheduleAutosave();
    },
    onCursor: (line) => {
      ui.cursorStatus.textContent = `Ln ${line}`;
    },
    onCompile: () => void compile(),
    onSave: () => void saveActive(),
    onAddWord: (word) => void addWord(word),
  });

  // The editor is created after restoreTheme(), so it takes the resolved theme here.
  editor.setTheme(editorTheme());



  pdf = new PdfPane(
    ui.pdfContainer,
    (percent) => {
      ui.pdfZoomBtn.textContent = `${percent}%`;
      // Keep the field in step unless the user is typing in it.
      if (document.activeElement !== ui.pdfZoomInput) {
        ui.pdfZoomInput.value = String(percent);
      }
    },
    (page, hit, point) => jumpToPdfWord(page, hit, point),
  );

  // Restore the reader's zoom and colour settings before the first compile.
  ui.pdfInvert.checked = state.settings.pdfInvert;
  pdf.setInvert(state.settings.pdfInvert);
  pdf.setZoom(state.settings.pdfZoom);
  wirePdfZoom();

  sidebar = mountSidebar(ui.tree, {
    onOpen: (path) => {
      // Every row goes through openDocument: it picks the text loader or the
      // read-only preview from the extension. An extension filter here made
      // images and PDFs unreachable from the tree.
      void openDocument(path);
    },
    onToggle: (path) => {
      if (state.expanded.has(path)) state.expanded.delete(path);
      else state.expanded.add(path);
      renderTree();
    },
  });

  menubar = mountMenubar(ui.menubar, buildMenus());
  palette = mountPalette({
    backdrop: ui.palette,
    input: ui.paletteInput,
    list: ui.paletteList,
    hint: ui.paletteHint,
  });

  for (const button of ui.railButtons) {
    button.addEventListener("click", () => {
      const panel = button.dataset.panel;
      const target = panel === "search" ? "search" : panel === "outline" ? "outline" : "files";
      // The icon that is already showing its panel closes it, the way a
      // disclosure control works; any other icon switches to its panel.
      if (target === state.sidebarPanel && state.settings.sidebarOpen) {
        toggleSidebar();
        return;
      }
      showSidebarPanel(target);
    });
  }
  ui.searchInput.addEventListener("input", scheduleSearch);
  ui.replaceAll.addEventListener("click", () => void replaceAllMatches());
  ui.replaceInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      void replaceAllMatches();
    }
  });
  ui.tabProblems.addEventListener("click", () => showPanelTab("problems"));
  ui.tabLog.addEventListener("click", () => showPanelTab("log"));

  /**
   * Paste an image straight into the project: it lands in `figures/` and the
   * figure skeleton is inserted, so a screenshot never enters as a path to
   * somewhere outside the folder.
   */
  ui.editorHost.addEventListener("paste", (event) => {
    const root = state.root;
    const items = event.clipboardData?.items;
    if (!root || !items) return;
    const file = [...items]
      .filter((item) => item.kind === "file" && item.type.startsWith("image/"))
      .map((item) => item.getAsFile())
      .find((candidate): candidate is File => candidate !== null);
    if (!file) return;
    event.preventDefault();
    void (async () => {
      try {
        const bytes = new Uint8Array(await file.arrayBuffer());
        let binary = "";
        // Chunked: a whole screenshot as one String.fromCharCode(...spread)
        // hits the argument limit.
        for (let at = 0; at < bytes.length; at += 0x8000) {
          binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
        }
        const extension = file.type === "image/jpeg" ? "jpg" : file.type.split("/")[1] || "png";
        const asset = await importImageBytes(root, `pasted-${Date.now()}.${extension}`, btoa(binary));
        insertSnippet(
          `\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\textwidth]{${asset.relative}}\n  \\caption{Caption}\n  \\label{fig:label}\n\\end{figure}`,
          "Caption",
        );
        setStatus(`Pasted image as ${asset.relative}`);
        void refreshTree();
      } catch (error) {
        setStatus(String(error));
      }
    })();
  });
  ui.searchInput.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      ui.searchInput.value = "";
      void runSearch();
      editor.focus();
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      ui.searchResults.querySelector<HTMLElement>(".search-row")?.click();
      return;
    }
    if (event.key === "ArrowDown") {
      const first = ui.searchResults.querySelector<HTMLElement>(".search-row");
      if (first) {
        event.preventDefault();
        first.focus();
      }
    }
  });
  // Arrow keys move through results once focus is there; Escape comes back.
  ui.searchResults.addEventListener("keydown", (event) => {
    const row = (event.target as HTMLElement).closest<HTMLElement>(".search-row");
    if (!row) return;
    // Walk the flat list rather than the DOM siblings: rows of one file are
    // wrapped in a group, so Down used to stop at the last hit of a file.
    const rows = Array.from(ui.searchResults.querySelectorAll<HTMLElement>(".search-row"));
    const index = rows.indexOf(row);
    if (event.key === "ArrowDown") {
      const next = rows[index + 1];
      if (next) {
        event.preventDefault();
        next.focus();
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const previous = rows[index - 1];
      if (previous) previous.focus();
      else ui.searchInput.focus();
    } else if (event.key === "Escape") {
      event.preventDefault();
      ui.searchInput.focus();
    }
  });
  ui.sidebarRefresh.addEventListener("click", () => void refreshTree());
  ui.compileBtn.addEventListener("click", () => void compile());
  ui.grammarStatus.addEventListener("click", () => {
    const show = Boolean(ui.grammarPanel.hidden);
    setGrammarPanelVisible(show);
    if (show && state.diagnostics.length === 0 && state.activePath) scheduleLint();
  });
  ui.grammarClose.addEventListener("click", () => setGrammarPanelVisible(false));
  // The readout is the way into the problems list, like the grammar chip.
  ui.compileStatus.addEventListener("click", () =>
    setProblemsPanelVisible(Boolean(ui.problemsPanel.hidden)),
  );
  ui.problemsClose.addEventListener("click", () => setProblemsPanelVisible(false));
  ui.dictToggle.addEventListener("click", () => showDictionary(ui.dictView.hidden === true));
  const submitWord = () => {
    const word = ui.dictInput.value;
    ui.dictInput.value = "";
    void addWord(word);
  };
  ui.dictAddBtn.addEventListener("click", submitWord);
  ui.dictInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitWord();
    }
  });

  document.addEventListener("keydown", (event) => {
    // A surface that handled the key already (the editor's keymap, the PDF find
    // bar, a modal field) consumed it: without this Ctrl+S saved twice and Esc
    // closed the find bar and then also the panels behind it.
    if (event.defaultPrevented) return;
    // An IME is composing: Escape belongs to the candidate window, not to us.
    if (event.isComposing) return;
    const mod = event.ctrlKey || event.metaKey;

    if (event.key === "Escape") {
      // Innermost surface first: a context menu, then the find bar, then the
      // panels behind them.
      if (contextMenuOpen()) {
        closeContextMenu();
        return;
      }
      if (!ui.pdfFind.hidden) {
        closePdfFind();
        return;
      }
      ui.grammarPanel.hidden = true;
      ui.problemsPanel.hidden = true;
      editor.clearHighlight();
      menubar.close();
      closeModal();
    }
    if (mod && event.key.toLowerCase() === "s") {
      event.preventDefault();
      void saveActive();
    }
    // The tab menu has advertised Ctrl+W since it was written; nothing bound it.
    if (mod && !event.shiftKey && event.key.toLowerCase() === "w") {
      event.preventDefault();
      if (state.activePath) void closeDocument(state.activePath);
    }
    if (mod && event.key.toLowerCase() === "o") {
      event.preventDefault();
      void openFolderFlow();
    }
    if (mod && event.key.toLowerCase() === "b" && !event.shiftKey) {
      event.preventDefault();
      toggleSidebar();
    }
    if (mod && event.key.toLowerCase() === "p") {
      event.preventDefault();
      // The same shortcut closes it, as in every editor that has one.
      if (palette.isOpen()) palette.close();
      else void showPalette();
      return;
    }
    if (mod && event.shiftKey && event.key.toLowerCase() === "f") {
      event.preventDefault();
      showSidebarPanel("search");
    }
    if (mod && event.key.toLowerCase() === "l") {
      event.preventDefault();
      void locate();
    }
    if (mod && !event.shiftKey && event.key.toLowerCase() === "g") {
      event.preventDefault();
      void goToLineDialog();
    }
    if (mod && event.shiftKey && event.key.toLowerCase() === "e") {
      event.preventDefault();
      void toggleSplit();
    }
    if (mod && !event.shiftKey && event.key.toLowerCase() === "f" && pdfHasFocus()) {
      // Only when the preview owns the keyboard: in the editor, Ctrl+F is
      // CodeMirror's own search, and stealing it would be a regression.
      event.preventDefault();
      openPdfFind();
    }
  });

  // The OS drag channel, not DOM drag events: Tauri intercepts those for the
  // window, so a drop only arrives here.
  void getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (payload.type === "enter" || payload.type === "over") {
      ui.dropOverlay.hidden = !state.root;
    } else if (payload.type === "leave") {
      ui.dropOverlay.hidden = true;
    } else if (payload.type === "drop") {
      ui.dropOverlay.hidden = true;
      void handleDroppedPaths(payload.paths);
    }
  });

  wireSplitter();
  wireTabScroll();
  wireTitlebar();
  wirePanelResizes();

  restorePanelHeight(ui.grammarPanel, GRAMMAR_HEIGHT_KEY, GRAMMAR_MIN_HEIGHT);
  restorePanelHeight(ui.problemsPanel, PROBLEMS_HEIGHT_KEY, PROBLEMS_MIN_HEIGHT);
  setCompileIndicator("idle");

  await loadWords();
  applySettings();

  ui.engineStatus.textContent = await engineStatus().catch(() => "no engine found");

  const folder = await invokeInitialFolder();
  if (folder) {
    await loadProject(folder);
  } else {
    // No folder on the command line: the remembered project is what the user
    // was working on, and reopening it is the difference between an app and a
    // page. The setting exists so that "start empty" stays possible.
    const session = state.settings.reopenLast ? readSession() : null;
    if (session) await restoreSession(session);
    else setStatus("Ready — open a folder");
  }

  // Two frames after the first paint: the content is there, the theme is
  // applied, and only now is the window shown and its saved geometry restored.
  await new Promise<void>((resolve) =>
    requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
  );
  await restoreWindowState();

  // Boot is done: from here on, unhandled rejections are runtime noise (the
  // console still records them), not startup failures.
  booted = true;
  await runDebugHarness();
}


/**
 * Wait until pdf.js has a page rendered, so probes measure real geometry
 * instead of racing the first compile. Gives up after ~18 s.
 */
async function waitForPdfPage(pageNumber: number): Promise<boolean> {
  for (let attempt = 0; attempt < 60; attempt += 1) {
    if (pdf.pagePoints(pageNumber)) return true;
    await new Promise((resolve) => window.setTimeout(resolve, 300));
  }
  return false;
}

async function invokeInitialFolder(): Promise<string | null> {
  try {
    return await invoke<string | null>("initial_folder");
  } catch {
    return null;
  }
}

void boot();

/**
 * Headless check for Tab completion (`tabprobe:<file>`).
 *
 * `startCompletions` is the command Ctrl+Space runs, and acceptance goes
 * through a real `keydown` on the content element, so the Tab binding itself is
 * what gets exercised rather than a direct call to `acceptCompletion`. The
 * report is written to a file: the status bar cannot be read back without a
 * screenshot, and a screenshot cannot report dozens of option labels.
 *
 * Typing is *not* covered here — the list opens on `input.type` transactions,
 * which a synthetic event cannot produce in a webview. That part stays manual.
 */
async function runTabProbe(outputPath: string): Promise<void> {
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  /** Open the list at the end of `text` and report what it offers. */
  const openAt = async (text: string) => {
    editor.setText(text);
    editor.view.dispatch({ selection: { anchor: text.length } });
    editor.startCompletions();
    await wait(220);
    return editor.completionSnapshot();
  };

  /** Keep the report readable: the full list is 100+ labels. */
  const trim = (snapshot: ReturnType<Editor["completionSnapshot"]>) => ({
    status: snapshot.status,
    selected: snapshot.selected,
    count: snapshot.options.length,
    options: snapshot.options.slice(0, 12),
    details: snapshot.details.slice(0, 12),
  });

  /** Measure the rendered list — it only exists while the list is open. */
  const measureList = () => {
    const box = document.querySelector<HTMLElement>(".cm-tooltip-autocomplete");
    if (!box) return null;
    const rect = box.getBoundingClientRect();
    const style = getComputedStyle(box);
    const detail = box.querySelector<HTMLElement>(".cm-completionDetail");
    const row = box.querySelector<HTMLElement>("li");
    const rowStyle = row ? getComputedStyle(row) : null;
    return {
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      radius: style.borderRadius,
      background: style.backgroundColor,
      backdropFilter: style.getPropertyValue("backdrop-filter"),
      rows: box.querySelectorAll("li").length,
      rowFont: rowStyle?.fontFamily ?? null,
      rowHeight: row ? Math.round(row.getBoundingClientRect().height) : null,
      rowPadding: rowStyle?.padding ?? null,
      rowRadius: rowStyle?.borderRadius ?? null,
      selectedBackground: box.querySelector<HTMLElement>("li[aria-selected]")
        ? getComputedStyle(box.querySelector<HTMLElement>("li[aria-selected]")!).backgroundColor
        : null,
      detailColor: detail ? getComputedStyle(detail).color : null,
      detailSize: detail ? getComputedStyle(detail).fontSize : null,
    };
  };

  /** Press Tab for real: the binding runs only if the keydown reaches it. */
  const pressTab = async () => {
    const before = editor.getText();
    const event = new KeyboardEvent("keydown", {
      key: "Tab",
      code: "Tab",
      bubbles: true,
      cancelable: true,
    });
    // dispatchEvent returns false when a handler called preventDefault().
    const handled = editor.view.contentDOM.dispatchEvent(event) === false;
    await wait(160);
    let text = editor.getText();
    let commandPath = false;
    if (text === before && editor.acceptCompletion()) {
      // Fallback so the report still shows what the item inserts; `handled`
      // says which path actually ran.
      commandPath = true;
      await wait(140);
      text = editor.getText();
    }
    return { handled, commandPath, text };
  };

  const original = editor.getText();
  const originalDoc = activeDoc();
  const originalDirty = originalDoc?.dirty ?? false;

  applyingText = true;
  const report: Record<string, unknown> = {};
  try {
    // A command prefix in prose, then the same prefix inside maths.
    const command = await openAt("\\al");
    report.command = { list: measureList(), ...trim(command), tab: await pressTab() };

    const math = await openAt("The value $\\al");
    report.math = { ...trim(math), tab: await pressTab() };

    // Environment names inside `\begin{`.
    const environment = await openAt("\\begin{eq");
    report.environment = { ...trim(environment), tab: await pressTab() };

    // Keys defined in the same document.
    const reference = await openAt("\\label{sec:intro}\n\\ref{");
    report.reference = { ...trim(reference), tab: await pressTab() };

    // A commented-out line offers nothing.
    const comment = await openAt("% \\al");
    report.comment = trim(comment);

    // Tab with no list open must still indent.
    editor.setText("abc");
    editor.view.dispatch({ selection: { anchor: 3 } });
    report.indent = await pressTab();
  } finally {
    editor.setText(original);
    if (originalDoc) {
      originalDoc.text = original;
      originalDoc.dirty = originalDirty;
    }
    renderTabsUI();
    applyingText = false;
  }

  ui.engineStatus.textContent =
    `tabprobe ${JSON.stringify((report.command as { selected?: string }).selected)}` +
    `/${JSON.stringify((report.math as { selected?: string }).selected)}`;
  try {
    await saveDocument(outputPath, JSON.stringify(report, null, 2));
    setStatus(`tabprobe → ${outputPath}`);
  } catch (error) {
    setStatus(`tabprobe write failed: ${String(error)}`);
  }
}

/**
 * Headless timing for completion (`perfprobe:<file>`).
 *
 * Three separate questions, because they have different answers:
 *   1. how long *our* source takes to produce a result (measured directly, so
 *      the number is not diluted by CodeMirror's scheduling),
 *   2. how long the list takes to appear end to end from a keystroke-less
 *      `startCompletions` — the debounce is part of this number, on purpose,
 *      because it is part of what the user waits for,
 *   3. how long accepting costs.
 *
 * Each is measured on a small buffer and on a thesis-sized one, since the two
 * scans that could hurt (`insideMath`, `documentKeys`) are document-wide.
 */
async function runPerfProbe(outputPath: string): Promise<void> {
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  /**
   * Average per call inside one timing window. `performance.now()` is
   * quantised in this webview, so a single call measures as exactly 0.
   */
  const average = (call: () => void, iterations: number) => {
    const start = performance.now();
    for (let index = 0; index < iterations; index += 1) call();
    return Number(((performance.now() - start) / iterations).toFixed(4));
  };

  /** What the clock can resolve here, so the report carries its own caveat. */
  const timerStep = () => {
    let min = Number.POSITIVE_INFINITY;
    let previous = performance.now();
    for (let index = 0; index < 20000; index += 1) {
      const now = performance.now();
      const delta = now - previous;
      if (delta > 0 && delta < min) min = delta;
      previous = now;
    }
    return Number.isFinite(min) ? Number(min.toFixed(3)) : null;
  };

  /** Put `text` in the buffer with the caret at `pos`, without touching state. */
  const place = (text: string, pos: number) => {
    applyingText = true;
    editor.setText(text);
    editor.view.dispatch({ selection: { anchor: pos } });
    applyingText = false;
  };

  /** Cost of the source itself: one cold call, then the average of 100. */
  const measureSource = (text: string, pos: number) => {
    place(text, pos);
    const view = editor.view;
    const call = () => latexCompletionSource(new CompletionContext(view.state, pos, false));
    const result = call();
    return { average: average(call, 100), options: result ? result.options.length : 0 };
  };

  /**
   * Cost of a keystroke inside `\ref{` on a big document: insert a letter, ask
   * for completions, delete the letter. Measured with and without the source so
   * the difference is the scan, not the edit — this is where the half-document
   * cache either works or does not.
   */
  const measureTyping = (text: string) => {
    place(text, text.length);
    const view = editor.view;
    const keystroke = (ask: "source" | "copy" | null) => {
      const at = view.state.selection.main.head;
      view.dispatch({ changes: { from: at, insert: "s" }, selection: { anchor: at + 1 } });
      if (ask === "source") {
        latexCompletionSource(new CompletionContext(view.state, view.state.selection.main.head, false));
      } else if (ask === "copy") {
        // Just materialise the document: separates the copy from the scan.
        view.state.doc.toString();
      }
      view.dispatch({ changes: { from: at, to: at + 1 }, selection: { anchor: at } });
    };
    const withSource = average(() => keystroke("source"), 60);
    const bare = average(() => keystroke(null), 60);
    const withCopy = average(() => keystroke("copy"), 60);
    return {
      keystroke: withSource,
      bareEdit: bare,
      toString: Number((withCopy - bare).toFixed(4)),
      source: Number((withSource - bare).toFixed(4)),
    };
  };

  /** End to end: how long until rows are offered, and whether Tab then takes. */
  const measureOpen = async (text: string, pos: number) => {
    place(text, pos);
    const started = performance.now();
    editor.startCompletions();
    for (let attempt = 0; attempt < 200; attempt += 1) {
      if (editor.completionSnapshot().status === "active") break;
      await wait(1);
    }
    const open = Number((performance.now() - started).toFixed(1));
    const offered = editor.completionSnapshot().options.length;
    // The interaction guard is part of what Tab waits for, so wait past it.
    await wait(30);
    const accepted = editor.acceptCompletion();
    return { open, offered, accepted, tail: editor.getText().slice(-18) };
  };

  const original = editor.getText();
  const originalDoc = activeDoc();
  const originalDirty = originalDoc?.dirty ?? false;

  // Thesis-sized: ~12 000 lines, ~1.1 MB, with labels for the reference scan.
  const block =
    "Consider the function $f(x) = x^2$ on the interval, with a reference to " +
    "\\ref{sec:intro} and a fresh \\label{sec:generated}.\n";
  const big = block.repeat(4000);
  const smallMath = "The value $\\al";
  const smallRef = "\\label{sec:intro}\n\\ref{";
  const bigMath = `${big}Then $\\al`;
  const bigRef = `${big}\\ref{`;

  applyingText = true;
  const report: Record<string, unknown> = {
    document: { lines: big.split("\n").length, bytes: big.length },
    timerStepMs: timerStep(),
  };
  try {
    report.source = {
      command: measureSource("\\al", 3),
      math: measureSource(smallMath, smallMath.length),
      environment: measureSource("\\begin{eq", 9),
      reference: measureSource(smallRef, smallRef.length),
      bigCommand: measureSource(bigMath, bigMath.length),
      bigReference: measureSource(bigRef, bigRef.length),
    };
    report.typingInReference = measureTyping(bigRef);
    report.endToEnd = {
      smallMath: await measureOpen(smallMath, smallMath.length),
      bigMath: await measureOpen(bigMath, bigMath.length),
      bigReference: await measureOpen(bigRef, bigRef.length),
    };
  } catch (error) {
    // A probe that dies silently is worse than one that reports the failure.
    report.error = `${String(error)}`;
  } finally {
    editor.setText(original);
    if (originalDoc) {
      originalDoc.text = original;
      originalDoc.dirty = originalDirty;
    }
    renderTabsUI();
    applyingText = false;
  }

  const reference = report.typingInReference as { source: number } | undefined;
  ui.engineStatus.textContent = `perfprobe ref-keystroke ${reference?.source ?? "?"}ms`;
  try {
    await saveDocument(outputPath, JSON.stringify(report, null, 2));
    setStatus(`perfprobe → ${outputPath}`);
  } catch (error) {
    setStatus(`perfprobe write failed: ${String(error)}`);
  }
}

/**
 * Headless check for theming (`themeprobe:<file>`).
 *
 * Every palette is applied in turn and the result is read back from computed
 * styles — the point is to prove the paint actually changed (chrome *and*
 * editor tokens), not that a settings value was written.
 */
async function runThemeProbe(outputPath: string): Promise<void> {
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const originalId = state.settings.theme;
  const originalText = editor.getText();

  /** Distinct colours of the editor's token spans for a sample document. */
  const syntaxOf = () => {
    const seen = new Map<string, string>();
    for (const span of editor.view.contentDOM.querySelectorAll<HTMLElement>(".cm-line span")) {
      const text = span.textContent?.trim() ?? "";
      const colour = getComputedStyle(span).color;
      if (text && !seen.has(text)) seen.set(text, colour);
    }
    return Object.fromEntries([...seen].slice(0, 6));
  };

  const readBack = () => {
    const app = document.getElementById("app");
    const status = document.querySelector<HTMLElement>(".statusbar");
    const button = document.querySelector<HTMLElement>(".btn.primary");
    const root = document.documentElement;
    return {
      id: root.dataset.themeId ?? null,
      scheme: root.dataset.theme ?? null,
      appBackground: app ? getComputedStyle(app).backgroundColor : null,
      panel: status ? getComputedStyle(status).backgroundColor : null,
      text: getComputedStyle(editor.view.contentDOM).color,
      accent: getComputedStyle(root).getPropertyValue("--accent").trim(),
      buttonFill: button ? getComputedStyle(button).backgroundColor : null,
      buttonBorder: button ? getComputedStyle(button).borderColor : null,
      buttonText: button ? getComputedStyle(button).color : null,
      editorBackground: getComputedStyle(editor.view.dom).backgroundColor,
      syntax: syntaxOf(),
    };
  };

  const report: Record<string, unknown> = { themeCount: THEMES.length, themes: {} as Record<string, unknown> };
  applyingText = true;
  editor.setText(
    "\\documentclass{article} % a comment, in colour\n\\section{Intro}\nSome prose $\\alpha + \\beta$ end",
  );
  applyingText = false;
  try {
    for (const id of THEMES.map((theme) => theme.id)) {
      chooseTheme(id);
      await wait(40);
      (report.themes as Record<string, unknown>)[id] = {
        ...readBack(),
        settingsId: state.settings.theme,
        persisted: (localStorage.getItem(SETTINGS_KEY) ?? "").includes(`"theme":"${id}"`),
      };
    }
  } catch (error) {
    report.error = String(error);
  } finally {
    chooseTheme(originalId);
    applyingText = true;
    editor.setText(originalText);
    applyingText = false;
    const doc = activeDoc();
    if (doc) doc.text = originalText;
    renderTabsUI();
  }

  // The picker itself: does it render every palette, mark the active one, and
  // does clicking a card really switch the theme?
  showThemes();
  await wait(150);
  const cards = [...document.querySelectorAll<HTMLElement>(".theme-card")];
  const first = cards[0]?.getBoundingClientRect();
  const grid = document.querySelector<HTMLElement>(".theme-grid")?.getBoundingClientRect();
  const before = document.documentElement.dataset.themeId;
  cards[2]?.click();
  await wait(60);
  report.picker = {
    cards: cards.length,
    expected: THEMES.length + 1,
    activeBefore: cards.find((card) => card.classList.contains("active"))?.dataset.themeId ?? null,
    gridWidth: grid ? Math.round(grid.width) : null,
    gridHeight: grid ? Math.round(grid.height) : null,
    cardWidth: first ? Math.round(first.width) : null,
    cardHeight: first ? Math.round(first.height) : null,
    clicked: cards[2]?.dataset.themeId ?? null,
    themeAfterClick: document.documentElement.dataset.themeId,
    changed: before !== document.documentElement.dataset.themeId,
    settingsAfterClick: state.settings.theme,
    topbarHasThemeButton: document.getElementById("theme-btn") !== null,
    topbarHasCompileButton: document.getElementById("compile-btn") !== null,
  };
  chooseTheme(originalId);
  closeModal();

  // The settings dialog is the other way in: it must offer the same list and
  // apply on change, not only on Save.
  showSettings();
  await wait(120);
  const select = document.querySelector<HTMLSelectElement>("select.theme-select");
  const dialog: Record<string, unknown> = {
    hasSelect: Boolean(select),
    options: select?.options.length ?? 0,
    valueAtOpen: select?.value ?? null,
  };
  if (select) {
    select.value = "nord";
    select.dispatchEvent(new Event("change"));
    await wait(60);
    dialog.valueAfterChange = document.documentElement.dataset.themeId;
    dialog.applied = document.documentElement.dataset.themeId === "nord";
  }
  report.settingsDialog = dialog;
  chooseTheme(originalId);
  closeModal();

  ui.engineStatus.textContent = `themeprobe ${THEMES.length} palettes`;
  try {
    await saveDocument(outputPath, JSON.stringify(report, null, 2));
    setStatus(`themeprobe → ${outputPath}`);
  } catch (error) {
    setStatus(`themeprobe write failed: ${String(error)}`);
  }
}

/**
 * Headless check for the compile control (`compileprobe:<file>`).
 *
 * Compiles a deliberately broken document and a good one through the real
 * engine, then reports what the parser made of each log and what the status-bar
 * control shows. This is the only way to be sure the error count matches what
 * Tectonic actually prints — a hand-written sample log proves nothing.
 */
/**
 * Stress timings on a deliberately hostile project: hundreds of files, a 3 MB
 * document, a 5 000-entry bibliography and a book that compiles to ~150 pages.
 *
 * Every number is a real operation through the same call the UI makes, so a
 * regression in any of them shows up here rather than in a user's hands.
 */
/**
 * One headless run over the features added for editing parity with Overleaf:
 * find in the PDF, save/print, go to line, comment toggle, recent projects,
 * drag-and-drop import, the table wizard, log-to-source jumps, selection and
 * section word counts, the second editor, and autosave.
 *
 * Every step drives the same function the UI calls — a hand-written report
 * would prove nothing.
 */
async function runUiProbe(outputPath: string): Promise<void> {
  const report: Record<string, unknown> = { error: null };
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  // Compile-on-edit runs in the background; an explicit compile is dropped while
  // one is in flight, so the probe waits for the engine like a user would.
  const compileIdle = async (): Promise<void> => {
    for (let attempt = 0; attempt < 120 && compiling; attempt += 1) await wait(100);
  };
  const steps: Record<string, string> = {};
  report.steps = steps;
  /** WebKitGTK exposes the prefixed property only, so read both. */
  const userSelectOf = (node: Element | null): string => {
    if (!node) return "missing";
    const style = getComputedStyle(node);
    return style.userSelect || style.getPropertyValue("-webkit-user-select") || "inherit";
  };
  const trail: { step: string; anchor: number; head: number }[] = [];
  report.selectionTrail = trail;

  /**
   * What every open document held before the probe touched it.
   *
   * The steps prove save, autosave, replace and editing by writing real files,
   * so the probe must put them back: a harness that eats a document is worse
   * than the bug it was testing. Read from disk, which is the truth the steps
   * are asserting against.
   */
  const originals: { path: string; text: string }[] = [];
  for (const doc of state.docs) {
    try {
      originals.push({ path: doc.path, text: await readDocument(doc.path) });
    } catch {
      originals.push({ path: doc.path, text: doc.text });
    }
  }
  const guard = async (name: string, run: () => Promise<void> | void): Promise<void> => {
    try {
      await run();
      const main = editor.view.state.selection.main;
      trail.push({ step: name, anchor: main.anchor, head: main.head });
    } catch (error) {
      steps[name] = error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error);
    }
  };

  try {
    const root = state.root;
    if (!root) throw new Error("open a project first");

    // ---- 1. compile, so the PDF and the log exist for the rest of the run
    await guard("compile", async () => {
      await compileIdle();
      await compile();
      await waitForPdfPage(1);
      report.compile = { ok: lastCompile?.errors.length === 0, pdfPath: lastPdfPath };
    });

    // ---- 2. find in the PDF
    await guard("pdfFind", async () => {
      // Through the real path: focus the preview, press Ctrl+F.
      ui.pdfContainer.focus();
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "f", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(80);
      const openedByShortcut = !ui.pdfFind.hidden;
      if (!openedByShortcut) openPdfFind();
      ui.pdfFindInput.value = "dataset";
      await runPdfFind();
      const boxes = document.querySelectorAll(".pdf-find-box").length;
      const current = document.querySelectorAll(".pdf-find-box.is-current").length;
      const first = pdf.showFind(0);
      const next = pdf.showFind(1);
      report.pdfFind = {
        openedByShortcut,
        visible: !ui.pdfFind.hidden,
        count: ui.pdfFindCount.textContent,
        boxes,
        current,
        first,
        next,
        stepped: next.index !== first.index,
      };
      closePdfFind();
    });

    // ---- 3. save the PDF somewhere else
    await guard("savePdf", async () => {
      const target = `${root}/probe-copy.pdf`;
      const bytes = await savePdfCopy(lastPdfPath ?? "", target);
      const size = await pathSize(target);
      report.savePdf = { bytes, size, matches: bytes === size };
    });

    // Printing opens the OS viewer, which cannot run headless. The probe checks
    // the guard (no PDF → a message, not a crash) and what printing depends on.
    await guard("print", async () => {
      const compiled = lastPdfPath;
      lastPdfPath = null;
      await printPdf();
      const guardMessage = ui.status.textContent ?? "";
      lastPdfPath = compiled;
      report.print = { ready: Boolean(compiled), guardMessage, launched: false };
    });

    // ---- 4. go to line, through the shortcut and the dialog
    await guard("goToLine", async () => {
      editor.jumpToLine(1);
      const lines = editor.view.state.doc.lines;
      const target = Math.min(6, lines);
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "g", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(80);
      const input = document.querySelector<HTMLInputElement>(".modal .field-input");
      if (!input) throw new Error("no dialog opened for Ctrl+G");
      input.value = String(target);
      input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      await wait(240);
      const modalHost = document.querySelector<HTMLElement>(".modal");
      report.goToLine = {
        target,
        caret: editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number,
        closed: modalHost ? modalHost.hidden : true,
      };
      closeModal();
    });

    // ---- 5. toggle comment over a three-line selection
    await guard("comment", async () => {
      const doc = editor.view.state.doc;
      const from = doc.line(1).from;
      const to = doc.line(3).to;
      const original = [1, 2, 3].map((n) => doc.line(n).text);
      editor.view.dispatch({ selection: { anchor: from, head: to } });
      editor.view.focus();
      editor.view.contentDOM.dispatchEvent(
        new KeyboardEvent("keydown", { key: "/", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(60);
      const commented = [1, 2, 3].map((n) => editor.view.state.doc.line(n).text);
      editor.view.dispatch({
        selection: { anchor: editor.view.state.doc.line(1).from, head: editor.view.state.doc.line(3).to },
      });
      editor.view.contentDOM.dispatchEvent(
        new KeyboardEvent("keydown", { key: "/", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(60);
      const restored = [1, 2, 3].map((n) => editor.view.state.doc.line(n).text);
      report.comment = {
        commented: commented.map((line) => line.trimStart().startsWith("%")),
        // Off must give the original text back byte for byte. Testing for a `%`
        // prefix here reported the *uncommented* (correct) state as a failure.
        restored: restored.map((line, i) => line === original[i]),
      };
    });

    // ---- 6. recent projects
    await guard("recent", async () => {
      rememberProject(root);
      const list = recentProjects();
      openRecentDialog(() => {});
      await wait(80);
      const rows = document.querySelectorAll(".recent-row").length;
      closeModal();
      report.recent = { remembered: list[0]?.path === root, entries: list.length, rows };
    });

    // ---- 7. drag-and-drop import (the handler, not the OS gesture)
    await guard("drop", async () => {
      // Sources live outside the project, so the import really copies them.
      const incoming = `${root}/../incoming`;
      const summary = await handleDroppedPaths([
        `${incoming}/dropped.tex`,
        `${incoming}/plot.png`,
        `${incoming}/bundle.zip`,
      ]);
      const tree = await projectTree(root);
      report.drop = {
        summary,
        hasTex: tree.some((row) => row.name === "dropped.tex"),
        hasFigure: tree.some((row) => row.name === "plot.png" || row.path.includes("figures")),
        hasZipEntry: tree.some((row) => row.name === "unzipped.tex"),
      };
    });

    // ---- 8. table wizard
    await guard("table", async () => {
      const before = editor.view.state.doc.toString();
      openTableWizard((latex) => editor.insert(latex));
      await wait(80);
      const numbers = document.querySelectorAll<HTMLInputElement>(".table-wizard .field-input");
      const setNumber = (input: HTMLInputElement, value: string) => {
        input.value = value;
        input.dispatchEvent(new Event("input", { bubbles: true }));
      };
      if (numbers.length >= 2) {
        setNumber(numbers[0], "3");
        setNumber(numbers[1], "4");
      }
      await wait(60);
      const preview = document.querySelector<HTMLElement>(".tw-preview")?.textContent ?? "";
      const insert = [...document.querySelectorAll<HTMLButtonElement>(".modal-actions .btn")].find(
        (button) => button.textContent?.trim() === "Insert",
      );
      insert?.click();
      await wait(80);
      const text = editor.view.state.doc.toString();
      report.table = {
        previewHasTabular: preview.includes("\\begin{tabular}"),
        inserted: text !== before,
        hasTabular: text.includes("\\begin{tabular}"),
        cols: (text.match(/&/g) ?? []).length > 0,
      };
    });

    // ---- 9. log line -> source
    await guard("logJump", async () => {
      showPanelTab("log");
      await wait(100);
      let jumps = [...ui.compileLog.querySelectorAll<HTMLElement>(".log-jump")];
      let injected = false;
      if (!jumps.length) {
        // A clean compile has nothing to jump to, so break the document on
        // purpose, compile, and put it back afterwards.
        const doc = activeDoc();
        if (!doc) return;
        const healthy = editor.getText();
        // After \end{document} LaTeX ignores everything, so the break has to go
        // inside the body or the compile stays clean.
        editor.setText(
          healthy.includes("\\end{document}")
            ? healthy.replace("\\end{document}", "\\undefinedprobecommand\n\\end{document}")
            : `${healthy}\n\\undefinedprobecommand`,
        );
        await compileIdle();
        await compile();
        showPanelTab("log");
        await wait(150);
        jumps = [...ui.compileLog.querySelectorAll<HTMLElement>(".log-jump")];
        if (!jumps.length) {
          report.logJump = { clickable: 0, note: "no parseable file:line in the log" };
          editor.setText(healthy);
          await savePath(doc.path, { autoCompile: false });
          return;
        }
        injected = true;
        const firstBroken = jumps[0];
        const brokenFile = firstBroken.dataset.file ?? "";
        const brokenLine = Number(firstBroken.dataset.line ?? 1);
        firstBroken.click();
        await wait(300);
        const result = {
          clickable: jumps.length,
          file: brokenFile,
          targetLine: brokenLine,
          doc: state.activePath?.split("/").pop() ?? null,
          caret: editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number,
          injected,
        };
        editor.setText(healthy);
        await savePath(doc.path, { autoCompile: false });
        await compileIdle();
        await compile();
        report.logJump = result;
        return;
      }
      const first = jumps[0];
      const file = first.dataset.file ?? "";
      const line = Number(first.dataset.line ?? 1);
      first.click();
      await wait(300);
      report.logJump = {
        clickable: jumps.length,
        file,
        targetLine: line,
        doc: state.activePath?.split("/").pop() ?? null,
        caret: editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number,
      };
    });

    // ---- 10. word counts: selection, section, whole document
    await guard("words", async () => {
      if (state.root) await openDocument(`${state.root}/main.tex`);
      const doc = editor.view.state.doc;
      // The paragraph under a heading, so the dialog has a section to report.
      const heading = [...Array(doc.lines)].findIndex((_, index) =>
        /^\\section\{/.test(doc.line(index + 1).text),
      );
      const start = heading >= 0 ? Math.min(heading + 2, doc.lines) : 1;
      const from = doc.line(start).from;
      const to = doc.line(Math.min(start + 1, doc.lines)).to;
      editor.view.dispatch({ selection: { anchor: from, head: to } });
      showWordCount();
      await wait(80);
      const rows = [...document.querySelectorAll(".word-stat")].map((row) => row.textContent ?? "");
      const labels = [...document.querySelectorAll(".modal .stat-label")].map((row) => row.textContent ?? "");
      closeModal();
      report.words = { rows: rows.length, labels, values: rows.slice(0, 3) };
    });

    // ---- 11. second editor
    await guard("split", async () => {
      await toggleSplit(true);
      await wait(200);
      const paneVisible = !ui.editor2Pane.hidden;
      const secondLines = second?.view.state.doc.lines ?? 0;
      const options = ui.editor2Select.options.length;
      const focused = lastPane;
      await toggleSplit(false);
      await wait(100);
      report.split = {
        paneVisible,
        secondPath: secondPath?.split("/").pop() ?? null,
        secondLines,
        options,
        focused,
        closedAgain: ui.editor2Pane.hidden,
      };
    });

    // ---- 12. preview side, and dragging the divider from that side
    await guard("pdfSide", async () => {
      state.settings.pdfSide = "left";
      applySettings();
      await wait(150);
      const pdfBox = ui.pdfPane.getBoundingClientRect();
      const editorBox = ui.editorHost.getBoundingClientRect();
      const leftOrder = pdfBox.left < editorBox.left;

      const before = pdfBox.width;
      const y = ui.divider.getBoundingClientRect().top + 24;
      ui.divider.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, pointerId: 31, button: 0, clientX: pdfBox.right - 2, clientY: y }),
      );
      ui.divider.dispatchEvent(
        new PointerEvent("pointermove", { bubbles: true, pointerId: 31, clientX: pdfBox.right - 140, clientY: y }),
      );
      ui.divider.dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, pointerId: 31, clientX: pdfBox.right - 140, clientY: y }),
      );
      await wait(150);
      const afterDrag = ui.pdfPane.getBoundingClientRect().width;

      state.settings.pdfSide = "right";
      applySettings();
      await wait(120);
      const rightOrder = ui.pdfPane.getBoundingClientRect().left > ui.editorHost.getBoundingClientRect().left;
      report.pdfSide = { leftOrder, rightOrder, before, afterDrag, shrank: afterDrag < before - 40 };
    });

    // ---- 13. drag a tab to the end of the strip
    await guard("tabOrder", async () => {
      if (!state.root) throw new Error("open a project first");
      for (const name of ["main.tex", "body.tex", "refs.bib"]) {
        await openDocument(`${state.root}/${name}`);
      }
      await wait(120);
      const order = (): string[] => state.docs.map((doc) => doc.name);
      const before = order();
      const tabs = [...ui.tabs.querySelectorAll<HTMLElement>(".tab")];
      if (tabs.length < 3) throw new Error(`only ${tabs.length} tabs`);

      const first = tabs[0];
      const last = tabs[tabs.length - 1];
      const a = first.getBoundingClientRect();
      const b = last.getBoundingClientRect();
      const y = a.top + a.height / 2;
      const activeBefore = state.activePath;

      first.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, pointerId: 41, button: 0, clientX: a.left + 6, clientY: y }),
      );
      window.dispatchEvent(
        new PointerEvent("pointermove", { bubbles: true, pointerId: 41, clientX: b.right - 3, clientY: y }),
      );
      const indicator = ui.tabs.querySelectorAll(".drop-before, .drop-after").length;
      // Dragging a tab must not paint a text selection over its label.
      const selectionRanges = window.getSelection()?.rangeCount ?? 0;
      const userSelect = userSelectOf(first);
      window.dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, pointerId: 41, clientX: b.right - 3, clientY: y }),
      );
      await wait(120);
      const after = order();
      const activeAfterDrag = state.activePath;

      // A plain click still selects: the drag guard must not eat it.
      const second = [...ui.tabs.querySelectorAll<HTMLElement>(".tab")][1];
      second?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
      await wait(80);

      report.tabOrder = {
        before,
        after,
        indicator,
        movedToEnd: after[after.length - 1] === before[0],
        keptAll: after.length === before.length,
        activeUnchanged: activeAfterDrag === activeBefore,
        clickStillSelects: (state.activePath ?? "").endsWith(second?.dataset.path?.split("/").pop() ?? "\u0000"),
        selectedPath: state.activePath,
        selectionRanges,
        userSelect,
      };
    });

    // ---- 11b. a backwards selection is not a crash
    await guard("backwardsSelection", async () => {
      const doc = editor.view.state.doc;
      const from = doc.line(1).from;
      const to = doc.line(2).to;
      // anchor at the end, head at the start: what dragging right-to-left gives.
      editor.view.dispatch({ selection: { anchor: to, head: from } });
      const selected = editor.selectionText();
      const before = editor.getText();
      editor.insert("X");
      const after = editor.getText();
      report.backwardsSelection = {
        selected: selected.slice(0, 24),
        replaced: after.length === before.length - (to - from) + 1,
        insertedAtStart: after.slice(0, 8).startsWith("X"),
      };
      // This step replaces the whole document with "X"; undo it here rather
      // than leaning on the end-of-probe restore.
      editor.setText(before);
    });

    // ---- 11a. the rail is the sidebar toggle
    await guard("railToggle", async () => {
      const files = ui.railButtons.find((button) => button.dataset.panel === "files");
      const outline = ui.railButtons.find((button) => button.dataset.panel === "outline");
      showSidebarPanel("files");
      await wait(80);
      const open = !ui.sidebar.classList.contains("collapsed");

      files?.click();
      await wait(100);
      const closedBySecondClick = ui.sidebar.classList.contains("collapsed");
      const nothingActive = ui.railButtons.every(
        (button) => button.getAttribute("aria-pressed") === "false",
      );

      files?.click();
      await wait(100);
      const reopened = !ui.sidebar.classList.contains("collapsed");

      outline?.click();
      await wait(100);
      const switched = !ui.outlinePanel.hidden && ui.filesPanel.hidden;

      outline?.click();
      await wait(100);
      const closedOnActive = ui.sidebar.classList.contains("collapsed");

      showSidebarPanel("files");
      await wait(60);
      report.railToggle = {
        hamburgerGone: document.getElementById("sidebar-toggle") === null,
        open,
        closedBySecondClick,
        nothingActive,
        reopened,
        switched,
        closedOnActive,
        backToFiles: ui.filesPanel.hidden === false && !ui.sidebar.classList.contains("collapsed"),
      };
    });

    // ---- 11a2. the sidebar can sit on either side
    await guard("sidebarSide", async () => {
      const railBox = () => ui.rail.getBoundingClientRect();
      const sideBox = () => ui.sidebar.getBoundingClientRect();
      const workBox = () => ui.workspace.getBoundingClientRect();

      state.settings.sidebarSide = "right";
      applySettings();
      await wait(250);
      state.settings.sidebarOpen = true;
      applySettings();
      await wait(150);
      const right =
        railBox().left > workBox().right - 1 &&
        sideBox().left > workBox().right - 1 &&
        railBox().left > sideBox().left;
      const rightBorder = getComputedStyle(ui.rail).borderLeftWidth;

      state.settings.sidebarSide = "left";
      applySettings();
      await wait(250);
      const left =
        railBox().right <= sideBox().left + 1 && sideBox().right <= workBox().left + 1;
      const leftBorder = getComputedStyle(ui.rail).borderRightWidth;

      report.sidebarSide = { right, left, rightBorder, leftBorder };
    });

    // ---- 11b2. the recent dialog's Remove chip uses the app's own button
    await guard("recentStyle", async () => {
      if (state.root) rememberProject(state.root);
      openRecentDialog(() => {});
      await wait(150);
      const read = (node: Element | null) => {
        if (!node) return null;
        const style = getComputedStyle(node);
        return {
          background: style.backgroundColor,
          borderColor: style.borderTopColor,
          borderWidth: style.borderTopWidth,
          radius: style.borderTopLeftRadius,
          color: style.color,
          fontSize: style.fontSize,
          opacity: style.opacity,
        };
      };
      const remove = read(document.querySelector(".recent-remove"));
      // The dialog's own close button is the reference ghost chip.
      const reference = read(document.querySelector(".modal-head .btn"));
      closeModal();
      await wait(120);
      report.recentStyle = {
        remove,
        reference,
        sameShape:
          remove !== null &&
          reference !== null &&
          remove.background === reference.background &&
          remove.borderWidth === reference.borderWidth &&
          remove.radius === reference.radius,
        visible: remove?.opacity === "1",
      };
    });

    // ---- 11c. chrome is not selectable
    await guard("chrome", async () => {
      const none = (selector: string): string => userSelectOf(document.querySelector(selector));
      menubar.open(0);
      await wait(120);
      const dropdown = none(".menu-dropdown .menu-item .menu-label");
      menubar.close();
      await wait(80);

      report.chrome = {
        menubar: none(".menubar"),
        menuLabel: none(".menubar .menu-button, .menubar button"),
        dropdown,
        rail: none(".rail-btn"),
        tab: none(".tab"),
        status: none(".statusbar"),
        // The places a user copies from must stay selectable.
        editor: userSelectOf(editor.view.contentDOM),
        log: none(".compile-log"),
      };
    });

    // ---- 11c0. the window keeps its rounded corners under the overlays
    await guard("windowCorners", async () => {
      const shell = document.getElementById("app");
      if (!shell) throw new Error("no app shell");
      const radiusOf = (node: Element | null): string =>
        node ? getComputedStyle(node).borderTopLeftRadius : "missing";

      const appRadius = radiusOf(shell);

      // The palette is `position: fixed`, so it escapes the `overflow: hidden`
      // that rounds everything else: it has to round itself or it squares off
      // the window.
      await showPalette();
      await wait(160);
      const paletteVisible = !ui.palette.hidden;
      const paletteRadius = radiusOf(ui.palette);
      palette.close();
      await wait(120);

      showSettings();
      await wait(160);
      const modalNode = document.querySelector<HTMLElement>(".modal");
      const modalRadius = radiusOf(modalNode);
      closeModal();
      await wait(160);

      // A maximised window has square corners, and the overlays must follow.
      document.body.classList.add("maximized");
      await wait(60);
      const maxApp = radiusOf(shell);
      showPalette();
      await wait(120);
      const maxPalette = radiusOf(ui.palette);
      palette.close();
      document.body.classList.remove("maximized");
      await wait(60);

      report.windowCorners = {
        appRadius,
        paletteVisible,
        paletteRadius,
        modalRadius,
        paletteMatches: paletteRadius === appRadius,
        modalMatches: modalRadius === appRadius,
        maximizedApp: maxApp,
        maximizedPalette: maxPalette,
        maximizedSquare: maxApp === "0px" && maxPalette === "0px",
        restored: radiusOf(shell) === appRadius,
      };
    });

    // ---- 11c2. the bottom strip holds one panel at a time
    await guard("onePanel", async () => {
      const snap = () => ({
        grammar: !ui.grammarPanel.hidden,
        problems: !ui.problemsPanel.hidden,
      });
      const settle = () => wait(70);

      setGrammarPanelVisible(true);
      await settle();
      const grammar = snap();

      setProblemsPanelVisible(true);
      await settle();
      const problems = snap();

      // The status chips are toggles into the same rule.
      ui.grammarStatus.click();
      await settle();
      const chipGrammar = snap();
      ui.compileStatus.click();
      await settle();
      const chipProblems = snap();

      // Closing one leaves the other closed — nothing reopens behind it.
      ui.problemsClose.click();
      await settle();
      const afterClose = snap();

      report.onePanel = {
        grammar,
        problems,
        chipGrammar,
        chipProblems,
        afterClose,
        neverBoth: [grammar, problems, chipGrammar, chipProblems].every(
          (state) => !(state.grammar && state.problems),
        ),
        alwaysOne: [grammar, problems, chipGrammar, chipProblems].every(
          (state) => state.grammar || state.problems,
        ),
      };
    });

    // ---- 11c3. Harper really flags what is typed into the editor
    await guard("grammarList", async () => {
      const doc = activeDoc();
      if (!doc) throw new Error("no active document");
      const original = editor.getText();
      // One mistake per rule path the linter covers: spelling, repetition,
      // word choice, and a second spelling further down.
      editor.setText(
        "We recieve teh data. The the results are clear. We should of checked. A seperate file is here.",
      );
      await wait(1800);

      const rows = [...ui.grammarList.querySelectorAll<HTMLElement>(".grammar-item")];
      const kinds = [...ui.grammarList.querySelectorAll<HTMLElement>(".grammar-kind")].map(
        (node) => node.textContent ?? "",
      );
      const messages = rows.map((row) => row.querySelector(".grammar-msg")?.textContent ?? "");

      setGrammarPanelVisible(true);
      await wait(80);
      rows[rows.length - 1]?.click();
      await wait(140);
      const jumpedTo = editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number;

      report.grammar = {
        rows: rows.length,
        kinds,
        messages: messages.slice(0, 4),
        indicator: ui.grammarLabel.textContent,
        jumpedTo,
        panelOpen: !ui.grammarPanel.hidden,
      };

      editor.setText(original);
      await savePath(doc.path, { autoCompile: false });
      await wait(900);
      setGrammarPanelVisible(false);
    });

    // ---- 11c4. the project decides which document compiles
    await guard("mainDocument", async () => {
      const root = state.root;
      if (!root) throw new Error("no project open");
      const detected = mainPath ? (mainPath.split("/").pop() ?? "") : "";

      // body.tex is a fragment — no \documentclass — so compiling it alone
      // cannot produce a PDF. The project's main document has to win.
      await openDocument(`${root}/body.tex`);
      const activeBefore = activeDoc()?.path.split("/").pop() ?? "";
      const targetName = compileTarget()?.split("/").pop() ?? "";

      await compileIdle();
      await compile();
      await compileIdle();
      const compiledName = lastCompilePath ? (lastCompilePath.split("/").pop() ?? "") : "";
      const pdfReady = Boolean(lastPdfPath);

      // A saved main document is consulted, and asking for the fragment really
      // moves the target: the selection is the thing under test here, not
      // whether a fragment compiles.
      await projectSettingsSave(root, { main: "body.tex", engine: "auto", extra_args: [] });
      await loadProjectConfig(root);
      const overridden = compileTarget()?.split("/").pop() ?? "";
      await projectSettingsSave(root, { main: null, engine: "auto", extra_args: [] });
      await loadProjectConfig(root);
      const afterReset = compileTarget()?.split("/").pop() ?? "";

      report.mainDocument = {
        detected,
        activeBefore,
        targetName,
        compiledName,
        pdfReady,
        overridden,
        afterReset,
      };
    });

    // ---- 11c5. export the project as a zip Overleaf would accept
    await guard("exportZip", async () => {
      const root = state.root;
      if (!root) throw new Error("no project open");
      const dest = `${root}/../export-probe.zip`;
      const stem = mainPath ? (mainPath.split("/").pop() ?? "").replace(/\.tex$/i, "") : null;
      const result = await exportProjectZip(root, dest, stem);
      const size = await pathSize(dest);
      // `bytes` is the uncompressed total; the zip on disk carries a header per
      // entry, so on a project of tiny text files it can be *larger*. Report
      // both rather than assert a relationship that does not hold.
      report.exportZip = {
        files: result.files,
        uncompressed: result.bytes,
        zipOnDisk: size,
        written: size > 0,
        dest: dest.split("/").pop(),
      };
    });

    // ---- 11c6. the project settings dialog, themed and saved
    await guard("projectSettings", async () => {
      const root = state.root;
      if (!root) throw new Error("no project open");

      // The dialog draws with the same tokens as the rest of the shell: compare
      // its background against a swatch painted with var(--panel).
      const swatch = document.createElement("div");
      swatch.style.cssText = "position:absolute;left:-9999px;top:0;width:10px;height:10px";
      swatch.style.background = "var(--panel)";
      document.body.append(swatch);
      const panelColor = getComputedStyle(swatch).backgroundColor;
      swatch.remove();

      await openProjectSettings();
      await wait(260);
      const modal = document.querySelector<HTMLElement>(".modal");
      const card = document.querySelector<HTMLElement>(".modal-card");
      if (!modal || !card) throw new Error("the settings dialog did not open");

      const selects = [...modal.querySelectorAll<HTMLSelectElement>("select.field-input")];
      const args = modal.querySelector<HTMLInputElement>("input.field-input");
      const engineOptions = selects[1] ? [...selects[1].options].map((o) => o.value) : [];
      const disabled = selects[1]
        ? [...selects[1].options].filter((o) => o.disabled).map((o) => o.value)
        : [];
      const opensWithCurrent = selects[1]?.value ?? "";

      // Save a real change through the dialog's own button.
      const pick = engineOptions.find((value) => value !== "auto" && !disabled.includes(value));
      if (args) args.value = "-shell-escape";
      if (selects[1] && pick) selects[1].value = pick;
      modal.querySelector<HTMLButtonElement>(".btn.primary")?.click();
      await wait(320);

      const stored = await projectSettingsLoad(root);
      const closed = !document.querySelector(".modal:not([hidden])");

      report.projectSettings = {
        mainOptions: selects[0]?.options.length ?? 0,
        engineOptions,
        disabled,
        opensWithCurrent,
        argsField: Boolean(args),
        cardBackground: getComputedStyle(card).backgroundColor,
        panelToken: panelColor,
        themed: getComputedStyle(card).backgroundColor === panelColor,
        textTokenReads: getComputedStyle(card).color !== getComputedStyle(document.body).backgroundColor,
        storedEngine: stored.engine,
        storedArgs: stored.extra_args,
        saved: stored.engine === (pick ?? "auto") && stored.extra_args.includes("-shell-escape"),
        closedAfterSave: closed,
      };

      // Leave the project as it was found: automatic engine, no extra flags.
      await projectSettingsSave(root, { main: null, engine: "auto", extra_args: [] });
      await loadProjectConfig(root);
    });

    // ---- 11c7. the session reopens the project it left
    await guard("session", async () => {
      const root = state.root;
      if (!root) throw new Error("no project open");
      const tabsBefore = state.docs.map((doc) => doc.path);
      const activeBefore = state.activePath;
      saveSession();
      const stored = readSession();
      const roundTrips =
        stored !== null &&
        stored.root === root &&
        stored.active === activeBefore &&
        stored.tabs.length === tabsBefore.length;

      if (stored) await restoreSession(stored);
      await wait(120);
      const tabsAfter = state.docs.map((doc) => doc.path);

      report.session = {
        roundTrips,
        tabs: tabsBefore.length,
        stored: stored?.tabs.length ?? 0,
        afterRestore: tabsAfter.length,
        sameTabs: tabsBefore.every((path) => tabsAfter.includes(path)),
        activeAfter: state.activePath ? (state.activePath.split("/").pop() ?? "") : null,
        activeMatches: state.activePath === activeBefore,
      };
    });

    // ---- 11c8. folding hides what it says it hides
    await guard("folding", async () => {
      const doc = activeDoc();
      if (!doc) throw new Error("no active document");
      const original = editor.getText();
      editor.setText(
        [
          "\\section{One}",
          "First paragraph of the section.",
          "\\begin{itemize}",
          "\\item alpha",
          "\\item beta",
          "\\end{itemize}",
          "\\section{Two}",
          "Second paragraph, long enough to be worth hiding.",
          "",
        ].join("\n"),
      );
      editor.unfoldAll();
      await wait(140);

      const markers = ui.editorHost.querySelectorAll(".cm-foldGutter .cm-gutterElement").length;
      const visible = (): string => ui.editorHost.textContent ?? "";

      // The environment folds from its own line, and its body leaves the DOM.
      const foldedEnv = editor.foldAtLine(3);
      await wait(140);
      const envHidden = !visible().includes("alpha");
      const placeholderNode = ui.editorHost.querySelector<HTMLElement>(".cm-foldPlaceholder");
      const placeholder = Boolean(placeholderNode);

      // The placeholder must wear the theme, not CodeMirror's light `#eee`.
      const token = document.createElement("div");
      token.style.cssText = "position:absolute;left:-9999px;top:0;width:8px;height:8px";
      token.style.background = "var(--panel-2)";
      document.body.append(token);
      const panelToken = getComputedStyle(token).backgroundColor;
      token.remove();
      const placeholderBackground = placeholderNode
        ? getComputedStyle(placeholderNode).backgroundColor
        : "missing";
      const placeholderColour = placeholderNode ? getComputedStyle(placeholderNode).color : "missing";
      const countAfterFold = editor.foldedCount();

      // Fold all closes both sections as well.
      const all = editor.foldAll();
      await wait(140);
      const sectionsHidden = !visible().includes("First paragraph") && !visible().includes("Second paragraph");

      // Unfolding brings every line back.
      const afterUnfold = editor.unfoldAll();
      await wait(140);
      const restored = visible().includes("First paragraph") && visible().includes("alpha");

      report.folding = {
        markers,
        foldedEnv,
        countAfterFold,
        envHidden,
        placeholder,
        placeholderBackground,
        placeholderThemed: placeholderBackground === panelToken,
        placeholderColour,
        all,
        sectionsHidden,
        afterUnfold,
        restored,
        gutterStyled: (() => {
          const gutter = ui.editorHost.querySelector<HTMLElement>(".cm-foldGutter");
          return gutter ? getComputedStyle(gutter).width : "missing";
        })(),
      };

      editor.setText(original);
      editor.unfoldAll();
      await savePath(doc.path, { autoCompile: false });
    });

    // ---- 11c9. the editor/preview divider carries a grip like the panels
    await guard("dividerGrip", async () => {
      const divider = ui.divider;
      const pill = getComputedStyle(divider, "::before");
      const idle = pill.backgroundColor;

      divider.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, cancelable: true, pointerId: 7 }),
      );
      await wait(80);
      const grabbing = divider.classList.contains("dragging");
      const grabbed = getComputedStyle(divider, "::before").backgroundColor;

      divider.dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, cancelable: true, pointerId: 7 }),
      );
      await wait(80);
      const released = !divider.classList.contains("dragging");

      // The pill is the panel grip rotated: 3x44, not 48x4.
      report.dividerGrip = {
        width: pill.width,
        height: pill.height,
        radius: pill.borderTopLeftRadius,
        idle,
        grabbing,
        grabbed,
        turnsAccent: grabbed !== idle,
        released,
      };
    });

    // ---- 11c10. dragging the divider must not select the document
    await guard("dragSelection", async () => {
      const divider = ui.divider;
      const box = divider.getBoundingClientRect();
      const pane = ui.workspace.querySelector<HTMLElement>(".pdf-pane");
      const flexBefore = pane?.style.flex ?? "";
      const before = editor.selectionText().length;
      const domBefore = window.getSelection()?.toString().length ?? 0;

      divider.dispatchEvent(
        new PointerEvent("pointerdown", {
          bubbles: true,
          cancelable: true,
          pointerId: 21,
          clientX: box.left + 1,
          clientY: box.top + 20,
        }),
      );
      await wait(60);
      const resizing = document.body.classList.contains("resizing");
      // The editor keeps `text` normally; during a resize gesture it must not.
      const editorUserSelect = userSelectOf(editor.view.contentDOM);

      // Drag across the editor, the way the pointer really moves.
      for (const dx of [40, 90, 130]) {
        divider.dispatchEvent(
          new PointerEvent("pointermove", {
            bubbles: true,
            pointerId: 21,
            clientX: box.left - dx,
            clientY: box.top + 20,
          }),
        );
        await wait(40);
      }
      const duringDom = window.getSelection()?.toString().length ?? 0;
      const duringEditor = editor.selectionText().length;

      divider.dispatchEvent(
        new PointerEvent("pointerup", { bubbles: true, pointerId: 21, clientX: box.left - 130 }),
      );
      await wait(80);
      const released = !document.body.classList.contains("resizing");

      // Put the pane back where it was: this step is about the gesture, not the
      // split ratio.
      if (pane) pane.style.flex = flexBefore;

      report.dragSelection = {
        before,
        domBefore,
        resizing,
        editorUserSelect,
        duringDom,
        duringEditor,
        noNewSelection: duringDom <= domBefore && duringEditor === before,
        released,
      };
    });

    // ---- 11d. context menus
    await guard("contextMenu", async () => {
      const tab = ui.tabs.querySelector<HTMLElement>(".tab");
      const row = ui.tree.querySelector<HTMLElement>(".tree-row");
      if (!tab || !row) throw new Error("no tab or tree row to right-click");

      const rect = tab.getBoundingClientRect();
      tab.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: rect.left + 12,
          clientY: rect.top + 10,
        }),
      );
      await wait(60);
      const menu = document.querySelector<HTMLElement>(".ctx-menu");
      const items = menu ? menu.querySelectorAll(".ctx-item").length : 0;
      const focused = document.activeElement?.className ?? "";
      const firstActive = menu?.querySelector(".ctx-item.is-active")?.textContent ?? null;

      // Arrow keys move the highlight.
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }),
      );
      await wait(40);
      const afterArrow = menu?.querySelector(".ctx-item.is-active")?.textContent ?? null;

      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
      await wait(60);
      const closedByEscape = !contextMenuOpen();

      // A tree row opens its own menu, and running an item closes it.
      const rowRect = row.getBoundingClientRect();
      row.dispatchEvent(
        new MouseEvent("contextmenu", {
          bubbles: true,
          cancelable: true,
          clientX: rowRect.left + 12,
          clientY: rowRect.top + 8,
        }),
      );
      await wait(60);
      const treeItems = [...document.querySelectorAll<HTMLElement>(".ctx-menu .ctx-item")].map(
        (item) => item.textContent?.trim() ?? "",
      );
      const copyItem = [...document.querySelectorAll<HTMLElement>(".ctx-menu .ctx-item")].find(
        (item) => item.textContent?.includes("Copy path"),
      );
      copyItem?.click();
      await wait(60);
      const ranAndClosed = !contextMenuOpen();

      // The webview's own menu never appears: the event is cancelled.
      const plain = ui.tabs;
      const plainEvent = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
      plain.dispatchEvent(plainEvent);
      await wait(30);
      const suppressed = plainEvent.defaultPrevented;
      closeContextMenu();

      report.contextMenu = {
        items,
        focusIsRow: focused.includes("ctx-item"),
        firstActive,
        movedByArrow: afterArrow !== firstActive,
        closedByEscape,
        treeItems,
        ranAndClosed,
        suppressed,
      };
    });

    // ---- 11d2. one menu at a time while the pointer walks the bar
    await guard("menuTracking", async () => {
      const buttons = [...ui.menubar.querySelectorAll<HTMLElement>(".menu-btn")];
      if (buttons.length < 4) throw new Error(`only ${buttons.length} menus`);
      const state = () => ({
        panels: document.querySelectorAll(".menu-dropdown").length,
        active: buttons.findIndex((button) => button.classList.contains("active")),
        firstItem:
          document.querySelector(".menu-dropdown .menu-label")?.textContent ?? null,
        opacity: dialogOpacity(),
      });
      function dialogOpacity(): string {
        const panel = document.querySelector<HTMLElement>(".menu-dropdown");
        return panel ? getComputedStyle(panel).opacity : "none";
      }

      menubar.open(0);
      await wait(40);
      const file = state();

      // Walking the bar with the pointer: one panel, never a trail of them.
      buttons[1].dispatchEvent(new MouseEvent("mouseenter", { bubbles: false }));
      await wait(40);
      const edit = state();
      buttons[3].dispatchEvent(new MouseEvent("mouseenter", { bubbles: false }));
      await wait(40);
      const view = state();
      buttons[2].dispatchEvent(new MouseEvent("mouseenter", { bubbles: false }));
      await wait(40);
      const insert = state();

      document.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
      await wait(40);
      const afterArrow = state();

      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await wait(40);
      const closed = state();

      report.menuTracking = {
        file,
        edit,
        view,
        insert,
        afterArrow,
        closed,
        singlePanelThroughout: [file, edit, view, insert, afterArrow].every((snap) => snap.panels === 1),
      };
    });

    // ---- 11e. surfaces open instantly, and there is no page overscroll
    await guard("nativeFeel", async () => {
      const modal = document.querySelector<HTMLElement>(".modal");
      const paletteBackdrop = ui.palette;
      menubar.open(0);
      await wait(60);
      const dropdown = document.querySelector<HTMLElement>(".menu-dropdown");
      const dropdownTransition = dropdown ? getComputedStyle(dropdown).transitionDuration : "missing";
      menubar.close();
      await wait(40);

      // A menu appears in the same frame: measure it rather than trusting CSS.
      const started = performance.now();
      showContextMenu({ x: 40, y: 40, items: [{ label: "Probe" }] });
      const menuNode = document.querySelector<HTMLElement>(".ctx-menu");
      const visibleAt = performance.now() - started;
      const menuVisible = menuNode ? getComputedStyle(menuNode).opacity === "1" : false;
      closeContextMenu();

      // The scrollbar rule exists and is thin: an overflowing box tells us the
      // width the engine actually reserves.
      const box = document.createElement("div");
      box.style.cssText = "position:absolute;left:-9999px;top:0;width:120px;height:80px;overflow:auto";
      const inner = document.createElement("div");
      inner.style.height = "400px";
      box.append(inner);
      document.body.append(box);
      const scrollbar = box.offsetWidth - box.clientWidth;
      box.remove();

      const sheetHasScrollbarRule = [...document.styleSheets].some((sheet) => {
        try {
          return [...sheet.cssRules].some((rule) => rule.cssText.includes("::-webkit-scrollbar"));
        } catch {
          return false;
        }
      });

      report.nativeFeel = {
        modalTransition: modal ? getComputedStyle(modal).transitionDuration : null,
        paletteTransition: getComputedStyle(paletteBackdrop).transitionDuration,
        dropdownTransition,
        sidebarTransition: getComputedStyle(ui.sidebar).transitionDuration,
        // Expanding a folder re-renders the whole tree; a per-row entrance
        // animation made every existing row replay it.
        treeRowAnimation: ui.tree.querySelector(".tree-row")
          ? getComputedStyle(ui.tree.querySelector(".tree-row") as Element).animationName
          : "missing",
        menuVisibleAt: Math.round(visibleAt),
        menuVisible,
        overscroll: getComputedStyle(document.documentElement).overscrollBehavior,
        paneOverscroll: getComputedStyle(
          ui.editorHost.querySelector(".cm-scroller") ?? editor.view.contentDOM,
        ).overscrollBehavior,
        scrollbarWidth: scrollbar,
        sheetHasScrollbarRule,
      };
    });

    // ---- 11e2. the theme gallery: every palette, no "System"
    await guard("themeGallery", async () => {
      showThemes();
      await wait(140);
      const cards = [...document.querySelectorAll<HTMLElement>(".theme-card")];
      const ids = cards.map((card) => card.dataset.themeId ?? "");
      const previewsPainted = cards.every((card) => {
        const preview = card.querySelector<HTMLElement>(".theme-preview");
        if (!preview) return false;
        const style = getComputedStyle(preview);
        return style.backgroundColor !== "rgba(0, 0, 0, 0)" && style.backgroundImage === "none";
      });
      const selectOptions = [...document.querySelectorAll<HTMLOptionElement>(".theme-select option")].map(
        (option) => option.value,
      );
      // Contrast, computed from the tokens themselves: a palette that looks
      // good in the gallery but leaves muted text unreadable is a bug.
      const luminance = (hex: string): number => {
        const value = hex.replace("#", "");
        const channels = [0, 2, 4]
          .map((index) => parseInt(value.slice(index, index + 2), 16) / 255)
          .map((channel) => (channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4));
        return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
      };
      const contrast = (a: string, b: string): number => {
        const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
        return (high + 0.05) / (low + 0.05);
      };
      const ratios = THEMES.map((theme) => ({
        id: theme.id,
        text: Math.round(contrast(theme.tokens.text, theme.tokens.bg) * 10) / 10,
        accent: Math.round(contrast(theme.tokens.accentText, theme.tokens.accent) * 10) / 10,
        muted: Math.round(contrast(theme.tokens.muted, theme.tokens.bg) * 10) / 10,
      }));
      report.themes = ratios;
      const added = ["monokai", "rose-pine", "synthwave-84", "cyberpunk", "gruvbox-light"];
      report.themeContrast = {
        // Everything below WCAG AA for body text, for information: the Solarized
        // palettes are designed to sit around 5:1 and are left as they are.
        underText: ratios.filter((row) => row.text < 4.5).map((row) => row.id),
        underAccent: ratios.filter((row) => row.accent < 4.5).map((row) => row.id),
        // The five themes added with the vibrant set must clear AA themselves.
        addedUnderText: ratios.filter((row) => added.includes(row.id) && row.text < 4.5).map((row) => row.id),
        addedUnderAccent: ratios.filter((row) => added.includes(row.id) && row.accent < 4.5).map((row) => row.id),
      };
      report.themeGallery = {
        cards: cards.length,
        ids,
        hasSystem: ids.includes("system") || selectOptions.includes("system"),
        previewsPainted,
        // An old "system" choice must still paint something rather than nothing.
        legacyFallsBack: resolveTheme("system").id,
        unknownFallsBack: resolveTheme("no-such-theme").id,
      };
      closeModal();
      await wait(160);
    });

    // ---- 11f. window geometry is remembered
    await guard("windowState", async () => {
      await invoke("window_state_persist");
      const saved = await invoke<{ width: number; height: number; maximized: boolean } | null>(
        "window_state_load",
      );
      report.windowState = {
        saved: saved !== null,
        width: saved?.width ?? 0,
        height: saved?.height ?? 0,
        closeToWindow:
          saved !== null &&
          Math.abs(saved.width - window.innerWidth) <= 2 &&
          Math.abs(saved.height - window.innerHeight) <= 2,
      };
    });

    // ---- 12. autosave
    await guard("autosave", async () => {
      state.settings.autoSave = true;
      const doc = activeDoc();
      if (!doc) throw new Error("no active document");
      const marker = `% autosave ${Date.now()}`;
      const healthy = editor.getText();
      // Put the caret at the end: the step is about saving, not about where the
      // cursor happened to be after a reorder.
      editor.view.dispatch({ selection: { anchor: editor.view.state.doc.length } });
      editor.insert(`\n${marker}`);
      await wait(AUTOSAVE_MS + 700);
      const onDisk = await readDocument(doc.path);
      const wrote = onDisk.includes(marker);
      const dirty = doc.dirty;

      // Prove the autosave wrote, then take the marker back out: a probe that
      // leaves its own text in the document is a bug in the probe.
      editor.setText(healthy);
      await savePath(doc.path, { autoCompile: false });
      const afterRestore = await readDocument(doc.path);
      state.settings.autoSave = false;
      report.autosave = {
        wrote,
        dirty,
        restored: !afterRestore.includes(marker) && afterRestore === healthy,
        savedAt: doc.path.split("/").pop(),
      };
    });
  } catch (error) {
    report.error = String(error);
  }

  // Put every document back the way it was found, on disk and in the editors.
  const restored: string[] = [];
  const failed: string[] = [];
  for (const item of originals) {
    try {
      const now = await readDocument(item.path);
      if (now === item.text) continue;
      await saveDocument(item.path, item.text);
      const doc = state.docs.find((candidate) => candidate.path === item.path);
      if (doc) {
        doc.text = item.text;
        doc.dirty = false;
        if (doc.path === activeDoc()?.path) editor.setText(item.text);
      }
      restored.push(item.path.split("/").pop() ?? item.path);
    } catch (error) {
      failed.push(`${item.path}: ${String(error)}`);
    }
  }
  report.cleanup = { restored, failed };

  try {
    await saveDocument(outputPath, JSON.stringify(report, null, 2));
  } catch {
    // A report that cannot be written is not a UI failure.
  }
  reportProbe("uiprobe done");
}

async function runStressProbe(outputPath: string): Promise<void> {
  const timings: Record<string, number> = {};
  const errors: Record<string, string> = {};
  const report: Record<string, unknown> = { timings, errors };
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  const mark = async <T>(label: string, run: () => Promise<T> | T): Promise<T | null> => {
    const started = performance.now();
    try {
      return await run();
    } catch (error) {
      errors[label] = String(error);
      return null;
    } finally {
      timings[label] = Math.round(performance.now() - started);
    }
  };

  try {
    await wait(2000);

    const texFiles = state.tree.filter((row) => !row.is_dir && row.name.endsWith(".tex"));
    report.counts = {
      texFiles: texFiles.length,
      dirs: state.tree.filter((row) => row.is_dir).length,
      bibs: state.tree.filter((row) => !row.is_dir && row.name.endsWith(".bib")).length,
    };

    await mark("tree", () => refreshTree());
    await mark("outline", () => refreshOutline());

    // Open the panel first, as a user does: the results belong to it, and a
    // hidden panel was leaving this measurement reading an empty list.
    ui.railButtons.find((button) => button.dataset.panel === "search")?.click();
    await new Promise((resolve) => setTimeout(resolve, 150));
    ui.searchInput.value = "corpus";
    ui.searchInput.dispatchEvent(new Event("input", { bubbles: true }));
    await mark("search", async () => {
      await runSearch();
      // The sentence ("N lines in M files") is written after the hits arrive.
      for (let i = 0; i < 60; i += 1) {
        if (/\bline/.test(ui.searchStatus.textContent ?? "")) break;
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
    });
    report.search = {
      status: ui.searchStatus.textContent,
      rows: ui.searchResults.querySelectorAll(".search-row").length,
    };

    await mark("paletteBuild", async () => {
      const built = await buildPaletteItems();
      report.paletteItems = built.length;
      palette.open(built);
    });
    await mark("paletteQuery", () => palette.setQuery("chapter"));
    report.paletteRows = palette.snapshot().rows.length;
    palette.close();

    // The 3 MB document: opening, then a completion query inside it.
    const big = texFiles.find((row) => row.name === "big.tex") ?? null;
    if (big) {
      await mark("openBig", () => openDocument(big.path));
      report.bigChars = editor.view.state.doc.length;
      editor.view.dispatch({ selection: { anchor: editor.view.state.doc.length } });
      await mark("insertAtEnd", () => {
        editor.insert("\n\\cite{");
      });
      // Citations come from the project's .bib, parsed after the folder loaded;
      // typing before that finishes measures an empty list.
      for (let i = 0; i < 40 && bibEntriesSnapshot().length === 0; i += 1) {
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      report.bibEntries = bibEntriesSnapshot().length;
      await mark("citeCompletion", async () => {
        editor.startCompletions();
        // The source is async: poll until it has produced a list, so the count
        // measures the completions rather than the scheduler.
        for (let i = 0; i < 40; i += 1) {
          const snapshot = editor.completionSnapshot();
          if (snapshot.options.length || snapshot.status === "inactive") break;
          await new Promise((resolve) => setTimeout(resolve, 50));
        }
      });
      report.citeOptions = editor.completionSnapshot().options.length;
      editor.undo();
    }

    // Switching: six documents, five rounds, averaged per activation.
    const picks = texFiles.slice(0, 6);
    for (const row of picks) await openDocument(row.path);
    const switchStart = performance.now();
    for (let round = 0; round < 5; round += 1) {
      for (const row of picks) activate(row.path);
    }
    timings.switch = Math.round(((performance.now() - switchStart) / (picks.length * 5)) * 10) / 10;
    report.openDocs = state.docs.length;

    // The book: compile time, then hit-testing on the rendered pages.
    const mainRow = texFiles.find((row) => row.name === "main.tex") ?? picks[0];
    if (mainRow) {
      await openDocument(mainRow.path);
      const result = await mark("compile", () => compileDocument(mainRow.path));
      if (result) {
        report.compile = { ok: result.ok, engine: result.engine, ms: result.duration_ms, logBytes: result.log.length };
        if (result.pdf) {
          const pages = await waitForPdfPage(1).then(() => pdf.pageCount).catch(() => 0);
          report.pdfPages = pages;
          const rect = pdf.pageClientRect(1);
          if (rect) {
            const started = performance.now();
            for (let i = 0; i < 20; i += 1) {
              await pdf.wordAt(rect.left + rect.width * (0.25 + (i % 5) * 0.1), rect.top + rect.height * 0.3);
            }
            timings.wordAt = Math.round(((performance.now() - started) / 20) * 10) / 10;
          }
        }
      }
    }

    await mark("save", async () => {
      const doc = activeDoc();
      if (doc) await saveDocument(doc.path, editor.view.state.doc.toString());
    });
  } catch (error) {
    report.error = String(error);
  }

  await saveDocument(outputPath, JSON.stringify(report, null, 2));
  ui.engineStatus.textContent =
    `stress ok=${Object.keys(errors).length === 0} tree=${timings.tree}ms search=${timings.search}ms`;
}

async function runCompileProbe(outputPath: string): Promise<void> {
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
  const brokenPath = `${outputPath}.tex`;
  const report: Record<string, unknown> = {};

  const inspect = () => ({
    label: ui.compileLabel.textContent,
    isError: ui.compileStatus.classList.contains("is-error"),
    spinning: ui.compileIcon.classList.contains("spinning"),
    hasIcon: ui.compileIcon.querySelector("svg") !== null,
    title: ui.compileStatus.title,
  });

  try {
    // Let the compile that opening a project kicks off finish first: its result
    // would otherwise land in the middle of these assertions.
    await wait(2500);
    await saveDocument(
      brokenPath,
      "\\documentclass{article}\n\\begin{document}\nHello \\undefinedmacro world\n\\end{document}\n",
    );
    const failed = await compileDocument(brokenPath);
    showCompileResult(failed);
    await wait(40);
    const parsed = parseCompileLog(failed.log);
    report.broken = {
      ok: failed.ok,
      logBytes: failed.log.length,
      errorCount: parsed.errors.length,
      firstError: parsed.errors[0] ?? null,
      warnings: parsed.warnings,
      ...inspect(),
    };

    // The readout must be a plain status, not a button: the log pane is gone.
    report.ui = {
      compileButton: document.getElementById("compile-btn") !== null,
      logPanel: document.getElementById("log-panel") !== null,
      chipTag: ui.compileStatus.tagName,
    };

    // Which binary the footer would name — proves the bundled sidecar wins
    // over anything on PATH, or records the fallback when it is absent.
    report.engineStatus = await invoke<string>("engine_status").catch(() => null);

    // The panel must list what Tectonic said, one row per problem.
    const rows = () =>
      [...ui.problemsList.querySelectorAll<HTMLElement>(".problem-item")].map((row) => ({
        line: row.querySelector(".grammar-line")?.textContent ?? null,
        message: row.querySelector(".grammar-msg")?.textContent ?? null,
        kind: row.querySelector(".grammar-kind")?.textContent ?? null,
        severity: row.dataset.severity ?? null,
      }));
    report.panel = {
      openedByFailure: ui.problemsPanel.hidden === false,
      panelTitle: ui.problemsTitle.textContent,
      rows: rows(),
    };

    // A row click must put the caret on the line it reports.
    ui.problemsList.querySelector<HTMLElement>(".problem-item")?.click();
    await wait(40);
    report.jump = {
      caretLine: editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number,
      expected: parsed.errors[0]?.line ?? null,
    };

    // Chip toggles the panel; Close closes it; the grip resizes and remembers.
    const hiddenBefore = ui.problemsPanel.hidden;
    ui.compileStatus.click();
    await wait(20);
    const hiddenAfterChip = ui.problemsPanel.hidden;
    ui.problemsPanel.hidden = false;
    ui.problemsClose.click();
    await wait(20);
    const hiddenAfterClose = ui.problemsPanel.hidden;
    // Reopen for the resize check.
    ui.problemsPanel.hidden = false;

    const grip = (type: string, clientY: number) =>
      ui.problemsResize.dispatchEvent(
        new PointerEvent(type, { clientY, bubbles: true, cancelable: true, pointerId: 1 }),
      );
    const heightBefore = ui.problemsPanel.getBoundingClientRect().height;
    grip("pointerdown", 700);
    grip("pointermove", 650);
    grip("pointerup", 650);
    await wait(40);
    const heightAfter = ui.problemsPanel.getBoundingClientRect().height;
    report.toggle = {
      hiddenBefore,
      hiddenAfterChip,
      hiddenAfterClose,
      heightBefore: Math.round(heightBefore),
      heightAfter: Math.round(heightAfter),
      storedHeight: Number(localStorage.getItem("latexpad.problemsHeight")),
    };

    // Clean document: rows empty, and a clean result must not pop the panel.
    ui.problemsPanel.hidden = true;
    const goodPath = `${outputPath}.good.tex`;
    await saveDocument(
      goodPath,
      "\\documentclass{article}\n\\begin{document}\nPerfectly fine text.\n\\end{document}\n",
    );
    const fine = await compileDocument(goodPath);
    showCompileResult(fine);
    await wait(40);
    report.good = {
      ok: fine.ok,
      errorCount: parseCompileLog(fine.log).errors.length,
      rows: rows(),
      // The panel was open from the broken compile; a clean one must close it.
      panelClosedAfterFix: ui.problemsPanel.hidden,
      ...inspect(),
    };

    // Warning-only document: listed as warnings, panel not forced open.
    const warnPath = `${outputPath}.warn.tex`;
    await saveDocument(
      warnPath,
      "\\documentclass{article}\n\\begin{document}\nSee \\ref{sec:missing} for details.\n\\end{document}\n",
    );
    const warned = await compileDocument(warnPath);
    showCompileResult(warned);
    await wait(40);
    const warnedSummary = parseCompileLog(warned.log);
    report.warning = {
      ok: warned.ok,
      errorCount: warnedSummary.errors.length,
      warnings: warnedSummary.warnings.length,
      panelTitle: ui.problemsTitle.textContent,
      // Warnings alone must not reopen a panel that closed when errors went away.
      panelHiddenAfterWarnings: ui.problemsPanel.hidden,
      rows: rows(),
      ...inspect(),
    };
  } catch (error) {
    report.error = String(error);
  }

  setCompileIndicator("idle");
  ui.engineStatus.textContent = `compileprobe ${JSON.stringify((report.broken as { errorCount?: number })?.errorCount)}`;
  try {
    await saveDocument(outputPath, JSON.stringify(report, null, 2));
    setStatus(`compileprobe → ${outputPath}`);
  } catch (error) {
    setStatus(`compileprobe write failed: ${String(error)}`);
  }
}

/**
 * The headless debug harness.
 *
 * Every `LATEXPAD_DEBUG=flag,...` behaviour lives here instead of inside
 * `boot()`, so startup reads as a plain sequence of steps. Flags drive the UI
 * the way a user would (open a menu, jump to a line, click in the PDF) and then
 * print the result into the status bar, which is what lets visual checks run
 * without synthesising mouse input on the desktop.
 *
 * The flags are read once, here, and are unset in normal use.
 */
async function runDebugHarness(): Promise<void> {
  // Split on commas and match exactly: substring tests made `zoomprobe` also
  // trigger `probe`, and `compile` matched anything containing it.
  const flags = (await invoke<string>("debug_flags").catch(() => ""))
    .split(",")
    .map((f) => f.trim())
    .filter(Boolean);
  const has = (flag: string): boolean => flags.includes(flag);
  const flagValue = (name: string): string | null => {
    const hit = flags.find((f) => f.startsWith(`${name}:`));
    return hit ? hit.slice(name.length + 1) : null;
  };
  const bootValue = flagValue("bootprobe");
  if (bootValue !== null) {
    // Prove the session restore by relaunching the app with no folder
    // argument and reading back what it opened. Waiting past the first paint
    // is the point: the restore happens during boot, not on demand.
    window.setTimeout(() => {
      const report = {
        root: state.root ? (state.root.split("/").pop() ?? state.root) : null,
        tabs: state.docs.map((doc) => doc.path.split("/").pop() ?? ""),
        active: state.activePath ? (state.activePath.split("/").pop() ?? "") : null,
        status: ui.status.textContent,
      };
      void saveDocument(bootValue, JSON.stringify(report, null, 2)).finally(() => reportProbe("bootprobe done"));
    }, 1600);
  }
  if (has("compile")) void compile();
  // `enterkey:<file>`: Ctrl+Enter through the real key path. The stock
  // CodeMirror keymap binds Mod-Enter to insertBlankLine, so a regression here
  // shows up as a new line and no compile rather than a silently dead shortcut.
  const enterValue = flagValue("enterkey");
  if (enterValue !== null) {
    void (async () => {
      await new Promise((resolve) => setTimeout(resolve, 2200));
      const before = editor.view.state.doc.lines;
      editor.view.focus();
      editor.view.contentDOM.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      await new Promise((resolve) => setTimeout(resolve, 500));
      const after = editor.view.state.doc.lines;
      const report = {
        linesBefore: before,
        linesAfter: after,
        insertedNewline: after > before,
        label: ui.compileLabel.textContent,
        status: ui.status.textContent,
      };
      await saveDocument(enterValue, JSON.stringify(report, null, 2)).catch(() => {});
    })();
  }
  // `open:<name>`: open a project file by name and leave it on screen, for
  // screenshots of the preview surfaces (and handy for manual checks).
  const openValue = flagValue("open");
  if (openValue !== null) {
    window.setTimeout(() => {
      const row = state.tree.find((entry) => !entry.is_dir && entry.name === openValue);
      if (row) void openDocument(row.path);
    }, 1500);
  }
  // `previewprobe:<file>`: click the project's first image, PDF and unknown
  // file in the tree and report what the read-only pane rendered. Clicking the
  // row (not calling openDocument directly) is the point: the tree handler is
  // what decides whether a non-text file can be opened at all.
  const previewProbe = flagValue("previewprobe");
  if (previewProbe !== null) {
    void (async () => {
      const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
      const report: Record<string, unknown> = { error: null };
      // Returns true when a real tree row was clicked, false when the row was
      // hidden (collapsed folder) and the file had to be opened directly.
      const openViaTree = async (path: string): Promise<boolean> => {
        const row = [...ui.tree.querySelectorAll<HTMLElement>(".tree-row.file")].find(
          (el) => el.title === path,
        );
        if (row) {
          row.click();
          return true;
        }
        await openDocument(path);
        return false;
      };
      try {
        await pause(1800);
        const image = state.tree.find((row) => !row.is_dir && /\.(png|jpe?g|gif|webp|svg)$/i.test(row.name));
        if (image) {
          const clicked = await openViaTree(image.path);
          await pause(1200);
          const element = ui.filePreview.querySelector<HTMLImageElement>("img");
          report.image = {
            name: image.name,
            clicked,
            shown: Boolean(element),
            natural: element ? [element.naturalWidth, element.naturalHeight] : null,
            editorHidden: ui.editorHost.hidden,
          };
        }
        const pdf = state.tree.find((row) => !row.is_dir && /\.pdf$/i.test(row.name));
        if (pdf) {
          const clicked = await openViaTree(pdf.path);
          await pause(2500);
          report.pdf = {
            name: pdf.name,
            clicked,
            canvases: ui.filePreview.querySelectorAll("canvas").length,
            editorHidden: ui.editorHost.hidden,
          };
        }
        const other = state.tree.find((row) => !row.is_dir && /\.(blg|bcf)$/i.test(row.name));
        if (other) {
          const clicked = await openViaTree(other.path);
          await pause(700);
          report.other = {
            name: other.name,
            clicked,
            card: Boolean(ui.filePreview.querySelector(".preview-card")),
          };
        }
        // Back to text: the editor must reappear and the pane must go away.
        const text = state.tree.find((row) => !row.is_dir && /\.tex$/i.test(row.name));
        if (text) {
          const clicked = await openViaTree(text.path);
          await pause(600);
          report.backToText = {
            clicked,
            previewHidden: ui.filePreview.hidden,
            editorVisible: !ui.editorHost.hidden,
          };
        }
      } catch (error) {
        report.error = String(error);
      }
      await saveDocument(previewProbe, JSON.stringify(report, null, 2)).catch(() => {});
    })();
  }
  if (has("grammar")) setGrammarPanelVisible(true);
  // Theme checks: `light` / `dark` pick the default pair, `theme:<id>` any one.
  if (has("light")) chooseTheme("default-light");
  if (has("dark")) chooseTheme("default-dark");
  const themeValue = flagValue("theme");
  if (themeValue !== null) chooseTheme(themeValue);
  // Headless split check: `split:0.2` narrows the editor pane without dragging.
  const splitValue = flagValue("split");
  if (splitValue !== null) {
    const ratio = Math.min(0.85, Math.max(0.15, Number(splitValue) || 0.5));
    const left = ui.workspace.querySelector<HTMLElement>(".editor-pane");
    if (left) left.style.flex = `0 0 ${ratio * 100}%`;
  }
  // Headless check that the window-control permission set actually works:
  // maximise, read the state, then restore.
  // Title bar gestures: `wintoggle:<file>` replays a double-click and a drag
  // through the same handlers a pointer would hit, and reads the window state
  // back after each.
  const toggleValue = flagValue("wintoggle");
  if (toggleValue !== null) {
    const appWindow = getCurrentWindow();
    const target = ui.titlebar;
    const box = target.getBoundingClientRect();
    const at = { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 };
    const fire = (kind: string, detail: number, extra: MouseEventInit = {}): void => {
      target.dispatchEvent(
        new MouseEvent(kind, {
          ...at,
          bubbles: true,
          cancelable: true,
          detail,
          button: 0,
          buttons: 1,
          ...extra,
        }),
      );
    };
    const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 450));
    const report: Record<string, unknown> = {};

    report.startedMaximized = await appWindow.isMaximized();
    if (report.startedMaximized) {
      await appWindow.toggleMaximize();
      await settle();
    }

    // A double-click: press, release, click, press, release, click, dblclick.
    fire("mousedown", 1);
    fire("mouseup", 1);
    fire("click", 1);
    fire("mousedown", 2);
    fire("mouseup", 2);
    fire("click", 2);
    fire("dblclick", 2);
    await settle();
    report.doubleClick = await appWindow.isMaximized();
    if (report.doubleClick) {
      await appWindow.toggleMaximize();
      await settle();
    }

    // A drag: press, move well past the threshold, release. Must not maximise.
    fire("mousedown", 1);
    window.dispatchEvent(
      new MouseEvent("mousemove", { ...at, clientX: at.clientX + 40, bubbles: true }),
    );
    fire("mouseup", 1);
    await settle();
    report.afterDrag = await appWindow.isMaximized();

    // And the button, which shares the same call.
    ui.winMax.click();
    await settle();
    report.afterButton = await appWindow.isMaximized();
    if (report.afterButton) {
      await appWindow.toggleMaximize();
      await settle();
    }
    report.restored = await appWindow.isMaximized();

    await saveDocument(toggleValue, JSON.stringify(report, null, 2));
    ui.engineStatus.textContent = `wintoggle dbl=${report.doubleClick} drag=${report.afterDrag}`;
  }

  if (has("wincheck")) {
    const appWindow = getCurrentWindow();
    await appWindow.toggleMaximize();
    const maximised = await appWindow.isMaximized();
    await appWindow.toggleMaximize();
    ui.engineStatus.textContent = `wincheck maximized=${maximised}`;
  }
  const jumpValue = flagValue("jump");
  if (jumpValue !== null) {
    await new Promise((resolve) => setTimeout(resolve, 1200));
    editor.jumpToLine(Number(jumpValue));
  }

  // Headless checks: open a menu or a dialog without synthetic clicks.
  const menuValue = flagValue("menu");
  if (menuValue !== null) {
    await new Promise((resolve) => setTimeout(resolve, 600));
    menubar.open(Number(menuValue));
  }
  if (has("modal:settings")) {
    showSettings();
    window.setTimeout(() => {
      const m = document.getElementById("modal");
      ui.engineStatus.textContent = `modal hidden=${m?.hidden} open=${m?.classList.contains("open")}`;
    }, 500);
  }
  if (has("modal:symbols")) showSymbols();
  if (has("modal:themes")) showThemes();
  if (has("modal:history")) void showHistory();
  if (has("modal:words")) showWordCount();
  if (has("format:bold")) {
    // Exercises the same wrap() path the Format menu uses.
    editor.wrap("\\textbf{", "}", "text");
    ui.engineStatus.textContent = `wrap -> selected "${editor.selectionText()}"`;
  }
  if (has("searchdemo")) editor.openSearch();
  if (has("completiondemo")) {
    // Leaves the list open on a formula so a screenshot can judge its styling.
    await new Promise((resolve) => setTimeout(resolve, 900));
    applyingText = true;
    editor.setText("Some prose, then a formula: $\\al");
    editor.view.dispatch({ selection: { anchor: editor.view.state.doc.length } });
    applyingText = false;
    editor.startCompletions();
    editor.focus();
    ui.engineStatus.textContent = `completiondemo ${JSON.stringify(editor.completionSnapshot().selected)}`;
  }
  // Headless PDF checks: `pdfzoom:150` / `pdfzoom:fit-height` / `pdfinvert`.
  const pdfZoomValue = flagValue("pdfzoom");
  if (pdfZoomValue !== null) {
    const value = pdfZoomValue;
    pdf.setZoom(
      value === "fit-width" || value === "fit-height" ? value : Number(value) || 100,
    );
  }
  if (has("pdfinvert")) {
    ui.pdfInvert.checked = true;
    pdf.setInvert(true);
    state.settings.pdfInvert = true;
  }
  if (has("wheelzoom")) {
    // Ctrl+wheel zoom, driven headlessly: one synthetic pinch-like event.
    window.setTimeout(() => {
      const before = pdf.zoomPercent;
      const pane = ui.pdfContainer.parentElement ?? ui.pdfContainer;
      pane.dispatchEvent(
        new WheelEvent("wheel", { deltaY: -120, ctrlKey: true, bubbles: true, cancelable: true }),
      );
      window.setTimeout(() => {
        ui.engineStatus.textContent = `wheelzoom before=${before} after=${pdf.zoomPercent}`;
      }, 600);
    }, 2000);
  }
  const pdfProbeValue = flagValue("pdfprobe");
  if (pdfProbeValue !== null) {
    // Accuracy audit: for a grid of points on the page, reverse to a line and
    // forward back, reporting the distance in PDF points. A constant offset
    // means a coordinate convention bug; random spread means bad box matching.
    const pageNumber = Number(pdfProbeValue) || 1;
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(pageNumber))) {
          reportProbe("pdfprobe: no page");
          return;
        }
        const base = pdf.pagePoints(pageNumber);
        const doc = activeDoc();
        if (!base || !doc) return;
        const dys: number[] = [];
        const dxs: number[] = [];
        const lines = new Set<number>();
        let misses = 0;
        let worst = "";
        for (const fy of [0.2, 0.35, 0.5, 0.65, 0.8]) {
          for (const fx of [0.3, 0.5, 0.7]) {
            const x = base.width * fx;
            const y = base.height * fy;
            const hit = await syncReverse(pageNumber, x, y);
            if (!hit) {
              misses += 1;
              continue;
            }
            const fwd = await syncForward(doc.path, hit.line).catch(() => null);
            if (!fwd) {
              misses += 1;
              continue;
            }
            // dy is the accuracy that matters: one line ≈ 12pt apart.
            const dy = Math.abs(fwd.y - y);
            const dx = Math.abs(fwd.x - x);
            dys.push(dy);
            dxs.push(dx);
            lines.add(hit.line);
            if (dy > 14) worst += ` (${fx},${fy})L${hit.line}dy=${dy.toFixed(0)}`;
          }
        }
        const median = (v: number[]) => {
          const s = [...v].sort((a, b) => a - b);
          return s.length ? s[Math.floor(s.length / 2)] : -1;
        };
        reportProbe(
          `pdfprobe n=${dys.length} miss=${misses} lines=${lines.size} ` +
            `medDy=${median(dys).toFixed(1)} maxDy=${Math.max(...dys).toFixed(1)} ` +
            `medDx=${median(dxs).toFixed(0)}${worst}`,
        );
      })();
    }, 1500);
  }
  const pdfClickValue = flagValue("pdfclick");
  if (pdfClickValue !== null) {
    // Round-trip check for PDF→source jumps: click at a fraction of the page,
    // ask SyncTeX for the line, then ask where that line lands and report the
    // distance in PDF points. Written into the visible status bar.
    const [pageArg, xArg, yArg] = pdfClickValue.split(":");
    // SyncTeX and the DOM disagree on page numbering: records are 1-based,
    // .pdf-page elements are not.
    const pageNumber = Number(pageArg) || 1;
    const domIndex = pageNumber - 1;
    window.setTimeout(() => {
      void (async () => {
        let report = "";
        try {
          if (!(await waitForPdfPage(pageNumber))) {
            report =
              `pdfclick: not ready points=${Boolean(pdf.pagePoints(pageNumber))} ` +
              `canvas=${Boolean(document.querySelector(".pdf-page canvas"))} ` +
              `pages=${document.querySelectorAll(".pdf-page").length}`;
          } else {
            const base = pdf.pagePoints(pageNumber);
            const canvas = document.querySelectorAll<HTMLElement>(".pdf-page")[domIndex]
              ?.querySelector("canvas");
            if (!base || !canvas) throw new Error("no canvas or page size");
            const rect = canvas.getBoundingClientRect();
            const x = base.width * Number(xArg);
            const y = base.height * Number(yArg);
            canvas.dispatchEvent(
              new MouseEvent("click", {
                clientX: rect.left + rect.width * Number(xArg),
                clientY: rect.top + rect.height * Number(yArg),
                bubbles: true,
              }),
            );
            const hit = await syncReverse(pageNumber, x, y);
            let roundTrip = "fwd=none";
            if (hit) {
              const doc = activeDoc();
              const fwd = doc ? await syncForward(doc.path, hit.line).catch(() => null) : null;
              if (fwd) {
                roundTrip =
                  `fwd=${fwd.x.toFixed(1)},${fwd.y.toFixed(1)} ` +
                  `dx=${Math.abs(fwd.x - x).toFixed(1)} dy=${Math.abs(fwd.y - y).toFixed(1)}`;
              }
            }
            report =
              `pdfclick ${x.toFixed(1)},${y.toFixed(1)} → L${hit?.line ?? "?"}:${hit?.column ?? "-"} ` +
              roundTrip;
          }
        } catch (error) {
          report = `pdfclick ERR ${error instanceof Error ? error.message : String(error)}`;
        }
        // Late enough to land after the click handler's own status update.
        window.setTimeout(() => setStatus(report), 1500);
      })();
    }, 1500);
  }
  if (has("switchprobe")) {
    // Compile policy: switching back to an already-built document must not
    // rebuild the PDF; only the first open does.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("switchprobe: no page");
          return;
        }
        const files = state.tree.filter((r) => !r.is_dir && r.name.endsWith(".tex")).slice(0, 2);
        for (const file of files) await openDocument(file.path);
        await new Promise((resolve) => window.setTimeout(resolve, 1600));
        const first = state.docs[0]?.path;
        const second = state.docs[1]?.path;
        if (!first || !second) {
          reportProbe("switchprobe: need two documents");
          return;
        }
        setStatus("switchprobe: baseline");
        activate(second);
        await new Promise((resolve) => window.setTimeout(resolve, 900));
        const away = ui.status.textContent ?? "";
        activate(first);
        await new Promise((resolve) => window.setTimeout(resolve, 900));
        const back = ui.status.textContent ?? "";
        const compiles = [away, back].filter((text) => text.includes("Compiled")).length;
        reportProbe(`switchprobe compiles=${compiles} away="${away}" back="${back}"`);
      })();
    }, 1200);
  }
  if (has("zoomprobe")) {
    // Camera-zoom check: the page point under a fixed client coordinate must not
    // drift while the zoom animates and then re-renders.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("zoomprobe: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        const stack = document.querySelector<HTMLElement>(".pdf-pages");
        if (!canvas || !stack) {
          reportProbe("zoomprobe: no canvas");
          return;
        }
        // Start from a known zoom: the saved setting may already be the target,
        // in which case setZoom() is a no-op and would measure nothing.
        pdf.setZoom(100);
        await new Promise((resolve) => window.setTimeout(resolve, 800));

        const canvasNow = document.querySelector<HTMLCanvasElement>(".pdf-page canvas") ?? canvas;
        const rect = canvasNow.getBoundingClientRect();
        const anchorPoint = {
          clientX: rect.left + rect.width * 0.45,
          clientY: rect.top + rect.height * 0.4,
        };
        const before = pdf.pointAt(anchorPoint.clientX, anchorPoint.clientY);
        const scrollBefore = ui.pdfContainer.scrollTop;
        pdf.setZoom(150, anchorPoint);
        await new Promise((resolve) => window.setTimeout(resolve, 80));
        const midTransform = getComputedStyle(stack).transform;
        await new Promise((resolve) => window.setTimeout(resolve, 900));
        const after = pdf.pointAt(anchorPoint.clientX, anchorPoint.clientY);
        const dx = before && after ? after.x - before.x : Number.NaN;
        const dy = before && after ? after.y - before.y : Number.NaN;
        reportProbe(
          `zoomprobe ${pdf.zoomPercent}% dx=${dx.toFixed(1)} dy=${dy.toFixed(1)} ` +
            `scroll=${scrollBefore.toFixed(0)}→${ui.pdfContainer.scrollTop.toFixed(0)} ` +
            `anim=${midTransform !== "none"} settled=${getComputedStyle(stack).transform === "none"}`,
        );
      })();
    }, 1200);
  }
  if (has("settleprobe")) {
    // Samples the visible page width every frame across a zoom and its settle.
    // A glitch shows up as a jump between consecutive frames (or a width that
    // overshoots and comes back); a clean swap is monotonic and steady at the end.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("settleprobe: no page");
          return;
        }
        pdf.setZoom(100);
        await new Promise((resolve) => window.setTimeout(resolve, 800));
        const page = document.querySelector<HTMLElement>(".pdf-page");
        const canvas = page?.querySelector("canvas");
        if (!page || !canvas) {
          reportProbe("settleprobe: no page element");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const anchorPoint = {
          clientX: rect.left + rect.width * 0.45,
          clientY: rect.top + rect.height * 0.4,
        };
        const widths: number[] = [];
        // Re-query every frame: the settle swaps in fresh page elements, so a
        // captured reference would measure a detached node (width 0).
        const currentPage = (): HTMLElement | null =>
          document.querySelector<HTMLElement>(".pdf-page");
        const sample = (): void => {
          widths.push(currentPage()?.getBoundingClientRect().width ?? 0);
        };
        const started = performance.now();
        const loop = (): void => {
          sample();
          if (performance.now() - started < 600) window.requestAnimationFrame(loop);
        };
        pdf.setZoom(150, anchorPoint);
        window.requestAnimationFrame(loop);
        await new Promise((resolve) => window.setTimeout(resolve, 900));
        const final = currentPage()?.getBoundingClientRect().width ?? 0;
        // A snap-back shows up as width going *down* mid-zoom, or as a step much
        // larger than the eased ones; a clean swap is monotonic and then flat.
        let maxDown = 0;
        const steps: number[] = [];
        for (let i = 1; i < widths.length; i += 1) {
          const delta = widths[i] - widths[i - 1];
          steps.push(Math.abs(delta));
          if (delta < maxDown) maxDown = delta;
        }
        const sorted = [...steps].sort((a, b) => a - b);
        const medianStep = sorted[Math.floor(sorted.length / 2)] ?? 0;
        const tail = widths.slice(-20);
        const tailSpread = tail.length ? Math.max(...tail) - Math.min(...tail) : -1;
        const overshoot = Math.max(...widths) - final;
        // A blank frame at the swap would mean the panes were attached before
        // their canvases were painted; count ink in the top-left region.
        const swapped = currentPage()?.querySelector("canvas");
        let ink = -1;
        if (swapped instanceof HTMLCanvasElement) {
          const ctx = swapped.getContext("2d");
          // Sample the whole page on a coarse grid: the top-left corner of a
          // title page is legitimately blank, so a corner probe proves nothing.
          const image = ctx?.getImageData(0, 0, swapped.width, swapped.height);
          if (image) {
            let dark = 0;
            let seen = 0;
            const stepPx = 4 * 4; // 4 logical px between samples
            for (let y = 0; y < swapped.height; y += stepPx) {
              for (let x = 0; x < swapped.width; x += stepPx) {
                const i = (y * swapped.width + x) * 4;
                seen += 1;
                if (
                  image.data[i] < 235 ||
                  image.data[i + 1] < 235 ||
                  image.data[i + 2] < 235
                ) {
                  dark += 1;
                }
              }
            }
            ink = seen ? dark / seen : -1;
          }
        }
        reportProbe(
          `settleprobe frames=${widths.length} medianStep=${medianStep.toFixed(0)}px ` +
            `maxDown=${maxDown.toFixed(0)}px overshoot=${overshoot.toFixed(0)}px ` +
            `tailSpread=${tailSpread.toFixed(1)}px final=${final.toFixed(0)}px ` +
            `ink=${ink.toFixed(3)}`,
        );
      })();
    }, 1200);
  }
  if (has("textprobe")) {
    // Geometry of the PDF text layer, for calibrating word picking.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("textprobe: no page");
          return;
        }
        const info = await pdf.debugText(1).catch(() => null);
        reportProbe(info ?? "textprobe: none");
      })();
    }, 1200);
  }
  if (has("wordcase")) {
    // Matching checks for short words: "is" must never match inside "visual".
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("wordcase: no page");
          return;
        }
        const lineOf = (n: number): string => editor.view.state.doc.line(n).text;
        const run = (
          line: number,
          word: string,
          ratio?: number,
          context?: string[],
        ): string => {
          const result = editor.selectWordInLine(line, word, ratio, context);
          const main = editor.view.state.selection.main;
          const at = editor.view.state.doc.lineAt(main.from);
          const around = at.text.slice(Math.max(0, main.from - at.from - 8), main.to - at.from + 8);
          return `${word}@${line}→L${result.line}:${result.selected ? "hit" : "miss"}[${around.trim()}]`;
        };
        const parts = [
          // The real one: "Overleaf is the obvious comparison …"
          run(42, "is", 0.06, ["Overleaf", "the"]),
          // No standalone "is" on this line (only inside "visual").
          run(37, "is"),
          `L37="${lineOf(37).trim().slice(0, 24)}"`,
        ];
        reportProbe(`wordcase ${parts.join(" ; ")}`);
      })();
    }, 1200);
  }
  if (has("docscan")) {
    // Sweeps a column of the page and reports, per row, what a double-click
    // would resolve to: word/math/none, plus the float environment (if any).
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("docscan: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("docscan: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const rows: string[] = [];
        for (let fy = 0.16; fy <= 0.94; fy += 0.04) {
          const clientX = rect.left + rect.width * 0.5;
          const clientY = rect.top + rect.height * fy;
          const point = pdf.pointAt(clientX, clientY);
          if (!point) continue;
          const found = await pdf.wordAt(clientX, clientY).catch(() => null);
          const target = found
            ? { x: found.hit.rect.x + found.hit.rect.width / 2, y: found.hit.rect.y + found.hit.rect.height / 2 }
            : point;
          const reverse = await syncReverse(point.page, target.x, target.y).catch(() => null);
          const env = reverse ? editor.enclosingFloat(reverse.line) : null;
          rows.push(
            `${fy.toFixed(2)}:${found?.hit.kind ?? "none"}:${env?.name ?? "-"}:L${reverse?.line ?? "?"}`,
          );
        }
        reportProbe(`docscan ${rows.join(" ")}`);
      })();
    }, 1500);
  }
  if (has("mathscan")) {
    // Finds where formulas sit on the page, so a probe can be aimed at one.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("mathscan: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("mathscan: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const hits: string[] = [];
        for (let fy = 0.15; fy <= 0.95 && hits.length < 4; fy += 0.02) {
          for (let fx = 0.2; fx <= 0.82; fx += 0.04) {
            const found = await pdf
              .wordAt(rect.left + rect.width * fx, rect.top + rect.height * fy)
              .catch(() => null);
            if (!found || found.hit.kind !== "math") continue;
            hits.push(`y=${fy.toFixed(2)}x=${fx}:"${found.hit.word.slice(0, 18)}"`);
            break;
          }
        }
        reportProbe(`mathscan hits=${hits.length} ${hits.join(" ; ")}`);
      })();
    }, 1200);
  }
  const mathValue = flagValue("mathprobe");
  if (mathValue !== null) {
    // Double-click on a formula: the PDF side must report kind=math with a run,
    // and the editor must select the maths source, not one glyph.
    const [pageArg, xArg, yArg] = mathValue.split(":");
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(Number(pageArg) || 1))) {
          reportProbe("mathprobe: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("mathprobe: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const clientY = rect.top + rect.height * Number(yArg);
        let clientX = rect.left + rect.width * Number(xArg);
        let direct = await pdf.wordAt(clientX, clientY).catch(() => null);
        // `x=*` hunts along the row for a formula, so a probe need not guess
        // exactly where the equation starts.
        if (xArg === "*") {
          for (let fx = 0.25; fx <= 0.78; fx += 0.03) {
            const candidateX = rect.left + rect.width * fx;
            const candidate = await pdf.wordAt(candidateX, clientY).catch(() => null);
            if (candidate?.hit.kind === "math") {
              clientX = candidateX;
              direct = candidate;
              break;
            }
          }
        }
        canvas.dispatchEvent(
          new MouseEvent("dblclick", { clientX, clientY, bubbles: true }),
        );
        await new Promise((resolve) => window.setTimeout(resolve, 1200));
        const selected = editor.selectionText().replace(/\s+/g, " ").trim().slice(0, 70);
        const gutter = document.querySelector(".cm-activeLineGutter")?.textContent?.trim() ?? "?";
        // Bring the marker into view before measuring: the page can be taller
        // than the pane at high zoom.
        document.querySelector<HTMLElement>(".pdf-hit")?.scrollIntoView({ block: "center" });
        await new Promise((resolve) => window.setTimeout(resolve, 250));
        const mark = document.querySelector<HTMLElement>(".pdf-hit");
        const markRect = mark && !mark.hidden ? mark.getBoundingClientRect() : null;
        reportProbe(
          `mathprobe kind=${direct?.hit.kind ?? "-"} run="${direct?.hit.word ?? "-"}" ` +
            `line=${gutter} sel="${selected}" ` +
            (markRect
              ? `mark=${Math.round(markRect.left)},${Math.round(markRect.top)} ` +
                `${Math.round(markRect.width)}x${Math.round(markRect.height)}`
              : "mark=none"),
        );
      })();
    }, 1200);
  }
  const flashValue = flagValue("wordflash");
  if (flashValue !== null) {
    // Holds the word marker on screen (re-flashed) so a screenshot can judge it.
    const [pageArg, xArg, yArg] = flashValue.split(":");
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(Number(pageArg) || 1))) {
          reportProbe("wordflash: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("wordflash: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const found = await pdf
          .wordAt(rect.left + rect.width * Number(xArg), rect.top + rect.height * Number(yArg))
          .catch(() => null);
        if (!found) {
          reportProbe("wordflash: no word");
          return;
        }
        const paint = (): void => {
          pdf.flash(found.page, found.hit.rect);
          window.setTimeout(paint, 500);
        };
        paint();
        reportProbe(`wordflash "${found.hit.word}"`);
      })();
    }, 1200);
  }
  const scanValue = flagValue("wordscan");
  if (scanValue !== null) {
    // Sweeps the page for one word and reports where the text layer finds it,
    // with the printed neighbours, so a double-click probe can be aimed at it.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("wordscan: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("wordscan: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const wanted = scanValue.toLowerCase();
        const hits: string[] = [];
        for (let fy = 0.15; fy <= 0.95 && hits.length < 4; fy += 0.02) {
          for (const fx of [0.35, 0.55, 0.75]) {
            const found = await pdf
              .wordAt(rect.left + rect.width * fx, rect.top + rect.height * fy)
              .catch(() => null);
            if (!found || found.hit.word.toLowerCase() !== wanted) continue;
            hits.push(`y=${fy.toFixed(2)} x=${fx} ctx=${found.hit.context.join("|")}`);
            break;
          }
        }
        reportProbe(`wordscan "${scanValue}" hits=${hits.length} ${hits.join(" ; ")}`);
      })();
    }, 1200);
  }
  const wordValue = flagValue("wordprobe");
  if (wordValue !== null) {
    // Double-click check: the word under the pointer must end up selected in the
    // editor, with the status naming the line.
    const [pageArg, xArg, yArg] = wordValue.split(":");
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(Number(pageArg) || 1))) {
          reportProbe("wordprobe: no page");
          return;
        }
        const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
        if (!canvas) {
          reportProbe("wordprobe: no canvas");
          return;
        }
        const rect = canvas.getBoundingClientRect();
        const clientX = rect.left + rect.width * Number(xArg);
        const clientY = rect.top + rect.height * Number(yArg);
        // Direct lookup first: separates "text layer not found" from "the event
        // never reached the page".
        const direct = await pdf.wordAt(clientX, clientY).catch(() => null);
        canvas.dispatchEvent(
          new MouseEvent("dblclick", { clientX, clientY, bubbles: true }),
        );
        await new Promise((resolve) => window.setTimeout(resolve, 1200));
        const selected = editor.selectionText().replace(/\s+/g, " ").trim();
        const gutter = document.querySelector(".cm-activeLineGutter")?.textContent?.trim() ?? "?";
        reportProbe(
          `wordprobe direct="${direct?.hit.word ?? "-"}" sel="${selected}" ` +
            `line=${gutter} status="${ui.status.textContent ?? ""}"`,
        );
      })();
    }, 1200);
  }
  if (has("hscroll")) {
    // Both ends of the horizontal scroll must leave the same gutter, otherwise
    // the page looks flush-left when zoomed in and padded when scrolled right.
    window.setTimeout(() => {
      void (async () => {
        if (!(await waitForPdfPage(1))) {
          reportProbe("hscroll: no page");
          return;
        }
        const pane = ui.pdfContainer;
        const page = pane.querySelector<HTMLElement>(".pdf-page");
        if (!page) {
          reportProbe("hscroll: no page element");
          return;
        }
        pane.scrollLeft = 0;
        await new Promise((resolve) => window.requestAnimationFrame(resolve));
        const leftGap = page.getBoundingClientRect().left - pane.getBoundingClientRect().left;
        pane.scrollLeft = pane.scrollWidth;
        await new Promise((resolve) => window.requestAnimationFrame(resolve));
        const rightGap = pane.getBoundingClientRect().right - page.getBoundingClientRect().right;
        reportProbe(
          `hscroll left=${leftGap.toFixed(0)} right=${rightGap.toFixed(0)} ` +
            `sw=${pane.scrollWidth} cw=${pane.clientWidth} max=${pane.scrollLeft.toFixed(0)}`,
        );
      })();
    }, 1200);
  }
  if (has("pdfzoommenu")) {
    ui.pdfZoomMenu.hidden = false;
    ui.pdfZoomInput.value = String(pdf.zoomPercent);
    showPdfToolbar(); // the pill fades, so the flag has to reveal it too
  }
  if (has("zoomfade")) {
    // Verifies the idle fade without a mouse: shown now, gone after ~3 s.
    showPdfToolbar();
    window.setTimeout(() => {
      const rect = ui.pdfToolbar.getBoundingClientRect();
      const paneEl = ui.pdfContainer.parentElement as HTMLElement | null;
      const paneRect = paneEl?.getBoundingClientRect();
      const contRect = ui.pdfContainer.getBoundingClientRect();
      ui.engineStatus.textContent =
        `zoomfade vis=${ui.pdfToolbar.classList.contains("is-visible")} ` +
        `tb=${Math.round(rect.left)},${Math.round(rect.top)} ` +
        `pane=${Math.round(paneRect?.left ?? -1)}/${Math.round(paneRect?.width ?? -1)} ` +
        `cont=${Math.round(contRect.left)}/${Math.round(contRect.width)} ` +
        `ws=${Math.round(ui.workspace.getBoundingClientRect().width)} ` +
        `pos=${paneEl ? getComputedStyle(paneEl).position : "?"}`;
    }, 3000);
  }
  if (has("pdfinfo")) {
    // Deferred so it reports the state after the first render, not before it.
    window.setTimeout(() => {
      const canvas = document.querySelector<HTMLCanvasElement>(".pdf-page canvas");
      ui.engineStatus.textContent =
        `pdfinfo zoom=${pdf.zoomMode} pct=${pdf.zoomPercent} ` +
        `menuHidden=${ui.pdfZoomMenu.hidden} settings=${state.settings.pdfZoom} ` +
        `pages=${pdf.pageCount} canvasW=${Math.round(canvas?.getBoundingClientRect().width ?? -1)} ` +
        `paneW=${ui.pdfContainer.clientWidth}`;
    }, 2500);
  }
  if (has("lintdemo")) {
    // Non-blocking on purpose: awaiting here would stall boot, the document
    // would never open and the linter would never produce anything to hover.
    let waited = 0;
    const timer = window.setInterval(() => {
      waited += 400;
      const first = state.diagnostics[0];
      if (first) {
        window.clearInterval(timer);
        editor.showHoverAt(first.start + 1);
        window.setTimeout(() => {
          const panel = document.querySelector(".cm-tooltip-lint");
          ui.engineStatus.textContent = `lintdemo tip=${panel ? "shown" : "none"}`;
        }, 400);
      } else if (waited > 8000) {
        window.clearInterval(timer);
        ui.engineStatus.textContent = "lintdemo no-diagnostics";
      }
    }, 400);
  }
  if (has("searchinfo")) {
    editor.openSearch();
    await new Promise((resolve) => setTimeout(resolve, 350));
    const panel = document.querySelector<HTMLElement>(".cm-panel.cm-search");
    const input = panel?.querySelector<HTMLElement>('input[name="search"]');
    const button = panel?.querySelector<HTMLElement>('.cm-button[name="next"]');
    const label = panel?.querySelector<HTMLElement>("label");
    const h = (el?: HTMLElement | null): number => Math.round(el?.getBoundingClientRect().height ?? -1);
    ui.engineStatus.textContent =
      `searchinfo w=${Math.round(panel?.getBoundingClientRect().width ?? -1)} ` +
      `input=${h(input)} button=${h(button)} label=${h(label)} labels=${
        panel?.querySelectorAll("label").length ?? 0
      } blur=${panel ? getComputedStyle(panel).backdropFilter || "none" : "?"}`;
  }
  if (has("mathdemo")) {
    // Opens the KaTeX tooltip through CodeMirror's own activateHover path, so
    // the check exercises the same code the pointer hover uses.
    const line = editor.view.state.doc.line(17);
    const index = line.text.indexOf("$");
    const opened = index >= 0 ? editor.showMathTooltipAt(line.from + index + 1) : false;
    await new Promise((resolve) => setTimeout(resolve, 400));
    const tip = document.querySelector(".math-tooltip");
    ui.engineStatus.textContent = `mathdemo opened=${opened} tooltip=${
      tip ? "shown" : "none"
    } katex=${tip ? tip.querySelectorAll(".katex").length : 0}`;
  }
  if (has("twotabs")) {
    const files = state.tree.filter((r) => !r.is_dir && r.name.endsWith(".tex")).slice(0, 3);
    for (const file of files) await openDocument(file.path);
    ui.engineStatus.textContent = state.docs
      .map((d) => `${d.name}:${d.dirty ? "DIRTY" : "clean"}`)
      .join(" · ");
  }
  // Last-word probe: everything that other flags overwrite in the status bar.
  if (has("probe")) {
    const appWindow = getCurrentWindow();
    await appWindow.toggleMaximize();
    const maximised = await appWindow.isMaximized();
    await appWindow.toggleMaximize();
    await new Promise((resolve) => setTimeout(resolve, 400));
    const appEl = document.getElementById("app");
    ui.engineStatus.textContent =
      `probe max=${maximised} fade=${ui.tabsWrap.dataset.fade || "none"} ` +
      `tabs=${ui.tabs.scrollWidth}/${ui.tabs.clientWidth} ` +
      `radius=${appEl ? getComputedStyle(appEl).borderRadius : "?"}`;
  }
  if (has("seldemo")) {
    // Selects a word programmatically and scrolls to it: isolates rendering
    // (is the highlight visible?) from the mouse gesture itself.
    await new Promise((resolve) => setTimeout(resolve, 1500));
    const view = editor.view;
    const text = view.state.doc.toString();
    const start = text.indexOf("Introduction");
    if (start >= 0) {
      const from = start;
      const to = start + "Introduction".length;
      view.dispatch({
        selection: { anchor: from, head: to },
        effects: EditorView.scrollIntoView(from, { y: "center" }),
      });
      view.focus();
      const span = document.querySelector<HTMLElement>(".cm-selectedText");
      const rect = span?.getBoundingClientRect();
      const colour = span ? getComputedStyle(span).backgroundColor : "none";
      const lineEl = span?.closest(".cm-line") as HTMLElement | null;
      const lineHeight = lineEl ? getComputedStyle(lineEl).lineHeight : "?";
      ui.engineStatus.textContent = `seldemo bg=${colour} sel=${Math.round(
        rect?.height ?? -1,
      )}px lh=${lineHeight}`;
    }
  }
  if (has("hittest")) {
    // Round-trips a coordinate through CodeMirror's hit-testing, which is what
    // mouse selection uses: coordsAtPos(pos) → posAtCoords(...) must be pos.
    await new Promise((resolve) => setTimeout(resolve, 1500));
    const view = editor.view;
    const doc = view.state.doc;
    const text = doc.toString();
    const start = text.indexOf("Introduction");
    if (start >= 0) {
      const coords = view.coordsAtPos(start + 2);
      if (coords) {
        const probe = {
          x: coords.left + 2,
          y: coords.top + Math.max(2, (coords.bottom - coords.top) / 2),
        };
        const got = view.posAtCoords(probe);
        const dom = view.dom.getBoundingClientRect();
        const content = view.contentDOM.getBoundingClientRect();
        ui.engineStatus.textContent = `hittest want=${start + 2} got=${got} domx=${Math.round(
          dom.left,
        )} contentx=${Math.round(content.left)} probe=${Math.round(probe.x)},${Math.round(
          probe.y,
        )}`;
      }
    }
  }
  if (has("shifttest")) {
    // Moving the caret must not change the editor height: an earlier build
    // toggled the equation strip, which shifted text under an active drag.
    await new Promise((resolve) => setTimeout(resolve, 1500));
    const before = ui.editorHost.getBoundingClientRect().height;
    const line = editor.view.state.doc.line(17);
    const index = line.text.indexOf("$");
    editor.view.dispatch({
      selection: { anchor: line.from + (index >= 0 ? index + 1 : 1) },
    });
    await new Promise((resolve) => setTimeout(resolve, 200));
    const after = ui.editorHost.getBoundingClientRect().height;
    ui.engineStatus.textContent = `shifttest before=${Math.round(before)} after=${Math.round(
      after,
    )} delta=${Math.round(after - before)}`;
  }
  if (has("dragtest")) {
    // Simulates a mouse drag across a word and reports what got selected, so
    // hit-testing can be checked without touching the real pointer.
    await new Promise((resolve) => setTimeout(resolve, 1500));
    const view = editor.view;
    const text = view.state.doc.toString();
    const start = text.indexOf("Introduction");
    if (start >= 0) {
      const a = view.coordsAtPos(start + 1);
      const b = view.coordsAtPos(start + 9);
      if (a && b) {
        const content = view.contentDOM;
        const base = {
          bubbles: true,
          cancelable: true,
          view: window,
          button: 0,
          buttons: 1,
          clientY: a.top + 4,
          clientX: a.left,
        };
        content.dispatchEvent(new MouseEvent("mousedown", base));
        content.dispatchEvent(new MouseEvent("mousemove", { ...base, clientX: b.left }));
        content.dispatchEvent(
          new MouseEvent("mouseup", { ...base, clientX: b.left, buttons: 0 }),
        );
        await new Promise((resolve) => setTimeout(resolve, 120));
        ui.engineStatus.textContent = `dragtest sel="${editor.selectionText()}"`;
      }
    }
  }
  if (has("dump")) {
    const sidebarEl = document.querySelector<HTMLElement>("#sidebar");
    ui.engineStatus.textContent = `sb=${sidebarEl?.offsetWidth ?? -1} collapsed=${sidebarEl?.classList.contains("collapsed")} open=${state.settings.sidebarOpen} rows=${state.tree.length}`;
  }
  // Every occurrence of a word in the text layer, and where a double-click on
  // each one actually lands in the source: `wordfind:<word>:<file>`.
  const findValue = flagValue("wordfind");
  if (findValue !== null) {
    const parts = findValue.split(":");
    const wanted = (parts[0] ?? "").toLowerCase();
    const outPath = parts.slice(1).join(":");
    await waitForPdfPage(1);
    if (outPath) {
      const pageRect = pdf.pageClientRect(1);
      if (pageRect) {
        // The layer is built on demand by the first lookup, so make one.
        await pdf
          .wordAt(pageRect.left + pageRect.width * 0.5, pageRect.top + pageRect.height * 0.5)
          .catch(() => null);
      }

      const charBox = (node: Text, index: number): DOMRect | null => {
        const range = document.createRange();
        range.setStart(node, index);
        range.setEnd(node, Math.min(index + 1, node.data.length));
        return range.getClientRects()[0] ?? null;
      };

      type Found = { node: Text; start: number; length: number; before: string[]; after: string[] };
      const found: Found[] = [];
      for (const span of document.querySelectorAll<HTMLElement>(".pdf-text-layer span")) {
        const node = [...span.childNodes].find(
          (child): child is Text => child.nodeType === Node.TEXT_NODE && (child.textContent ?? "").trim() !== "",
        );
        if (!node) continue;
        const tokens = [...node.data.matchAll(/[\p{L}\p{N}][\p{L}\p{N}''’\-.]*/gu)];
        tokens.forEach((entry, position) => {
          if (entry[0].toLowerCase() !== wanted) return;
          const neighbour = (offset: number) => tokens[position + offset]?.[0] ?? null;
          found.push({
            node,
            start: entry.index ?? 0,
            length: entry[0].length,
            before: [neighbour(-1), neighbour(-2)].filter((word): word is string => Boolean(word)),
            after: [neighbour(1), neighbour(2)].filter((word): word is string => Boolean(word)),
          });
        });
      }

      // Click each one through the app's own handler and read back the source.
      const doc = editor.view.state.doc;
      const pane = ui.pdfContainer;
      const results: unknown[] = [];
      for (const occurrence of found) {
        const point = (): { x: number; y: number } | null => {
          const first = charBox(occurrence.node, occurrence.start);
          const last = charBox(occurrence.node, occurrence.start + occurrence.length - 1);
          if (!first || !last) return null;
          return { x: (first.left + last.right) / 2, y: first.top + first.height / 2 };
        };
        const initial = point();
        if (!initial) continue;
        const paneRect = pane.getBoundingClientRect();
        pane.scrollLeft += initial.x - (paneRect.left + paneRect.width / 2);
        pane.scrollTop += initial.y - (paneRect.top + paneRect.height / 2);
        await new Promise((resolve) => setTimeout(resolve, 180));
        const at = point();
        if (!at) continue;
        const target = document.elementFromPoint(at.x, at.y);
        const picked = await pdf.wordAt(at.x, at.y).catch(() => null);
        target?.dispatchEvent(
          new MouseEvent("dblclick", { clientX: at.x, clientY: at.y, bubbles: true, cancelable: true, detail: 2 }),
        );
        await new Promise((resolve) => setTimeout(resolve, 450));
        const selection = editor.view.state.selection.main;
        results.push({
          before: occurrence.before,
          after: occurrence.after,
          hit: picked?.hit
            ? { word: picked.hit.word, before: picked.hit.before, after: picked.hit.after, ratio: Number(picked.hit.ratio.toFixed(3)) }
            : null,
          at: { x: Math.round(at.x), y: Math.round(at.y) },
          selected: doc.sliceString(selection.from, selection.to),
          // Bracketed, so the exact word that got selected is unambiguous.
          source: (
            doc.sliceString(Math.max(0, selection.from - 34), selection.from) +
            "[[" +
            doc.sliceString(selection.from, selection.to) +
            "]]" +
            doc.sliceString(selection.to, Math.min(doc.length, selection.to + 22))
          ).replace(/\s+/g, " "),
        });
      }

      await saveDocument(outPath, JSON.stringify({ word: wanted, results }, null, 2));
      ui.engineStatus.textContent = `wordfind ${wanted}: ${results.length}`;
    }
  }

  // Command palette: `paletteprobe:<file>`.
  const paletteValue = flagValue("paletteprobe");
  if (paletteValue !== null) {
    const report: Record<string, unknown> = { error: null };
    const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const rowsOf = () =>
      [...ui.paletteList.querySelectorAll<HTMLElement>(".palette-row")].map((row) => ({
        kind: row.dataset.kind ?? "",
        title: row.querySelector(".palette-title")?.textContent ?? "",
        meta: row.querySelector(".palette-meta")?.textContent ?? "",
      }));
    try {
      await waitForPdfPage(1);

      // Through the real shortcut, the way a user opens it.
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "p", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(400);
      const style = getComputedStyle(ui.palette);
      report.hotkey = {
        open: palette.isOpen(),
        visible: !ui.palette.hidden,
        blur: style.backdropFilter || style.getPropertyValue("-webkit-backdrop-filter"),
        veil: style.backgroundColor,
        rows: rowsOf().length,
        first: rowsOf().slice(0, 4),
      };

      // Ctrl+P is the toggle: the same key must close it, not move the cursor.
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "p", ctrlKey: true, bubbles: true, cancelable: true }),
      );
      await wait(250);
      report.toggle = { closedByShortcut: !palette.isOpen(), hidden: ui.palette.hidden };
      void showPalette();
      await wait(300);

      // Menus: the entry that also opens it.
      const viewMenu = buildMenus().find((menu) => menu.label === "View");
      report.menu = {
        present: Boolean(viewMenu?.items().some((item) => item.label === "Command palette…")),
      };

      // Commands, symbols and settings all answer to a query.
      palette.setQuery("comp");
      await wait(120);
      report.commands = rowsOf().slice(0, 4);

      palette.setQuery("alpha");
      await wait(120);
      report.symbols = rowsOf().slice(0, 3);

      palette.setQuery("theme dracula");
      await wait(120);
      report.settings = rowsOf().slice(0, 3);

      // A file row, clicked the way a pointer would.
      palette.setQuery("body");
      await wait(120);
      const fileRow = [...ui.paletteList.querySelectorAll<HTMLElement>(".palette-row")].find(
        (row) => row.querySelector(".palette-title")?.textContent === "body.tex",
      );
      report.files = {
        rows: rowsOf().slice(0, 3),
        clicked: Boolean(fileRow),
      };
      fileRow?.click();
      await wait(500);
      report.opened = {
        doc: state.activePath?.split("/").pop() ?? null,
        paletteClosed: !palette.isOpen(),
      };

      // Tab and Shift+Tab walk the list, and wrap at both ends.
      void showPalette();
      await wait(300);
      const press = (key: string, shiftKey = false): void => {
        ui.paletteInput.dispatchEvent(
          new KeyboardEvent("keydown", { key, shiftKey, bubbles: true, cancelable: true }),
        );
      };
      const startIndex = palette.snapshot().selected;
      press("Tab");
      await wait(60);
      const afterTab = palette.snapshot().selected;
      press("Tab", true);
      await wait(60);
      const afterShiftTab = palette.snapshot().selected;
      // Shift+Tab at the top wraps to the last row, Tab at the bottom to the first.
      press("Tab", true);
      await wait(60);
      const wrappedUp = palette.snapshot().selected;
      // One more Tab from the last row must land back on the first.
      const rowsAfterWrap = palette.snapshot().rows.length;
      press("Tab");
      await wait(60);
      const wrappedDown = palette.snapshot().selected;
      // Shift+Tab in the two shapes a GTK/WebKit keydown can arrive in: with
      // `shiftKey`, and as the `ISO_Left_Tab` key GDK maps it to.
      press("Tab");
      await wait(50);
      press("Tab");
      await wait(50);
      const beforeShift = palette.snapshot().selected;
      press("ISO_Left_Tab");
      await wait(50);
      const viaIso = palette.snapshot().selected;
      press("ISO_Left_Tab", true);
      await wait(50);
      const viaIsoShift = palette.snapshot().selected;
      report.shiftTab = { beforeShift, viaIso, viaIsoShift };

      report.tab = {
        rows: rowsAfterWrap,
        start: startIndex,
        afterTab,
        afterShiftTab,
        wrappedUp,
        wrappedDown,
      };

      // Hover must not move the keyboard cursor, and a focused row must not
      // swallow Tab either — both were reported as bugs, from both directions.
      const rowEls = [...ui.paletteList.querySelectorAll<HTMLElement>(".palette-row")];
      const hoveredIndex = Math.min(4, rowEls.length - 1);
      const beforeHover = palette.snapshot().selected;
      rowEls[hoveredIndex]?.dispatchEvent(new MouseEvent("mouseenter", { bubbles: false }));
      rowEls[hoveredIndex]?.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
      await wait(90);
      const afterHover = palette.snapshot().selected;
      rowEls[hoveredIndex]?.focus();
      const focusOnRow = document.activeElement === rowEls[hoveredIndex];
      rowEls[hoveredIndex]?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }),
      );
      await wait(90);
      const rowCount = palette.snapshot().rows.length;
      report.hover = {
        hoveredIndex,
        beforeHover,
        afterHover,
        selectionHeld: beforeHover === afterHover,
        focusOnRow,
        selectedAfterTab: palette.snapshot().selected,
        tabMovedOne: palette.snapshot().selected === (afterHover + 1) % rowCount,
        focusBackInInput: document.activeElement === ui.paletteInput,
      };

      // The same Tab, but starting inside the editor: it must move the palette
      // selection and leave the document alone.
      const beforeText = editor.view.state.doc.toString();
      editor.view.dispatch({ selection: { anchor: 0 } });
      const caretLineBefore = editor.view.state.doc.lineAt(editor.view.state.selection.main.head).number;
      editor.view.contentDOM.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }),
      );
      await wait(100);
      report.tabFromEditor = {
        selected: palette.snapshot().selected,
        indentInserted: editor.view.state.doc.toString() !== beforeText,
        caretLine: caretLineBefore,
        docLines: editor.view.state.doc.lines,
      };

      // A press outside the card dismisses, like every other overlay.
      ui.editorHost.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
      await wait(150);
      report.clickOutside = { open: palette.isOpen(), hidden: ui.palette.hidden };

      // And Escape, from a fresh open.
      void showPalette();
      await wait(300);
      ui.paletteInput.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
      await wait(150);
      report.escape = { open: palette.isOpen(), hidden: ui.palette.hidden };
    } catch (error) {
      report.error = String(error);
    }

    if (paletteValue) await saveDocument(paletteValue, JSON.stringify(report, null, 2));
    ui.engineStatus.textContent = "paletteprobe done";
  }

  // Editing-parity checks: `parityprobe:<file>` (image path from `parityimg`).
  const parityValue = flagValue("parityprobe");
  if (parityValue !== null) {
    const report: Record<string, unknown> = { error: null };
    const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    try {
      await waitForPdfPage(1);
      const settle = 350;

      // 1. The rail now has three sections.
      report.rail = {
        buttons: ui.railButtons.length,
        panels: ui.railButtons.map((button) => button.dataset.panel),
      };

      // 2. Outline: open it, read the rows, follow one.
      ui.railButtons.find((button) => button.dataset.panel === "outline")?.click();
      await wait(settle);
      const outlineRows = [...ui.outlineList.querySelectorAll<HTMLElement>(".outline-row")];
      report.outline = {
        status: ui.outlineStatus.textContent,
        rows: outlineRows.slice(0, 8).map((row) => ({
          level: Number(row.className.replace(/.*lvl-(\d+).*/, "$1")),
          title: row.querySelector(".outline-title")?.textContent ?? "",
          line: Number(row.dataset.line ?? 0),
          file: row.dataset.path?.split("/").pop() ?? null,
        })),
      };
      const target = outlineRows.find((row) => row.querySelector(".outline-title")?.textContent === "Results");
      if (target) {
        target.click();
        await wait(settle);
        const selection = editor.view.state.selection.main;
        report.outlineJump = {
          requestedLine: Number(target.dataset.line ?? 0),
          doc: state.activePath?.split("/").pop() ?? null,
          line: editor.view.state.doc.lineAt(selection.head).number,
          activeRows: ui.outlineList.querySelectorAll(".outline-row.active").length,
        };
      }

      // 3. Figure: the same path the menu takes, minus the file dialog.
      const imagePath = flagValue("parityimg");
      if (imagePath) {
        await insertFigureFrom(imagePath);
        await wait(settle);
        report.figure = {
          status: ui.status.textContent,
          inserted: editor.view.state.doc.toString().match(/figures\/[A-Za-z0-9._-]+/)?.[0] ?? null,
        };
      }

      // 4. Replace all: through the panel's own controls.
      ui.searchInput.value = "corpus";
      ui.searchInput.dispatchEvent(new Event("input", { bubbles: true }));
      await wait(600);
      const before = (await readDocument(`${state.root}/body.tex`)).match(/corpus/gi)?.length ?? 0;
      ui.replaceInput.value = "dataset";
      ui.replaceAll.click();
      await wait(900);
      const bodyText = await readDocument(`${state.root}/body.tex`);
      report.replace = {
        status: ui.status.textContent,
        before,
        after: bodyText.match(/corpus/gi)?.length ?? 0,
        replaced: bodyText.match(/dataset/gi)?.length ?? 0,
        searchRows: ui.searchResults.querySelectorAll(".search-row").length,
      };

      // 5. The log tab, with the real engine log from this boot's compile.
      ui.tabLog.click();
      await wait(200);
      report.log = {
        visible: !ui.compileLog.hidden,
        listHidden: ui.problemsList.hidden,
        active: ui.tabLog.getAttribute("aria-selected"),
        bytes: ui.compileLog.textContent?.length ?? 0,
        head: (ui.compileLog.textContent ?? "").slice(0, 120),
      };
      ui.tabProblems.click();
      await wait(150);
      report.tabs = {
        backToProblems: ui.tabProblems.classList.contains("is-active"),
        count: ui.problemsCount.textContent,
        countIsError: ui.problemsCount.classList.contains("is-error"),
        summary: ui.problemsTitle.textContent,
      };

      // 6. Citation completion from refs.bib — last, because it rewrites the
      // buffer, and the buffer is restored from disk afterwards.
      const active = activeDoc();
      if (active) {
        const original = editor.view.state.doc.toString();
        editor.setText("\\cite{}");
        editor.view.dispatch({ selection: { anchor: 6 } });
        editor.startCompletions();
        await wait(500);
        const snapshot = editor.completionSnapshot();
        report.cite = {
          status: snapshot.status,
          options: snapshot.options.slice(0, 6),
          details: snapshot.details.slice(0, 6),
        };
        editor.setText(original);
        editor.view.dispatch({ selection: { anchor: 0 } });
      }
    } catch (error) {
      report.error = String(error);
    }

    if (parityValue) await saveDocument(parityValue, JSON.stringify(report, null, 2));
    ui.engineStatus.textContent = "parityprobe done";
  }

  // Sidebar rail + project search: `searchprobe:<query>:<file>`.
  const searchValue = flagValue("searchprobe");
  if (searchValue !== null) {
    const parts = searchValue.split(":");
    const query = parts[0] ?? "";
    const outPath = parts.slice(1).join(":");
    const report: Record<string, unknown> = { query, error: null };
    try {
      await waitForPdfPage(1);

      const railButton = (panel: string) =>
        ui.railButtons.find((button) => button.dataset.panel === panel) ?? null;
      const panelState = () => ({
        filesHidden: ui.filesPanel.hidden,
        searchHidden: ui.searchPanel.hidden,
        title: ui.sidebarTitle.textContent,
        active: ui.railButtons.find((button) => button.classList.contains("is-active"))?.dataset.panel ?? null,
      });

      report.rail = {
        buttons: ui.railButtons.length,
        panels: ui.railButtons.map((button) => button.dataset.panel),
        width: Math.round(ui.rail.getBoundingClientRect().width),
        panelWidth: Math.round(ui.sidebar.getBoundingClientRect().width),
      };
      report.initial = panelState();

      // Through the real button, so the click handler is part of what is tested.
      railButton("search")?.click();
      await new Promise((resolve) => setTimeout(resolve, 120));
      report.afterRailClick = {
        ...panelState(),
        focused: document.activeElement === ui.searchInput,
        // The panel is the rail's companion: opening a section must widen it
        // even when it had been collapsed.
        panelWidth: Math.round(ui.sidebar.getBoundingClientRect().width),
        emptyHidden: ui.treeEmpty.hidden,
      };

      // A real input event, as typing would send.
      ui.searchInput.value = query;
      ui.searchInput.dispatchEvent(new Event("input", { bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 600));

      const rows = [...ui.searchResults.querySelectorAll<HTMLElement>(".search-row")];
      report.search = {
        status: ui.searchStatus.textContent,
        groups: ui.searchResults.querySelectorAll(".search-group").length,
        rows: rows.slice(0, 6).map((row) => ({
          file: row.dataset.path?.split("/").pop() ?? null,
          line: Number(row.dataset.line ?? 0),
          text: row.querySelector(".search-text")?.textContent ?? "",
        })),
        marked: ui.searchResults.querySelectorAll(".search-text mark").length,
      };

      const first = rows[0];
      if (first) {
        first.click();
        await new Promise((resolve) => setTimeout(resolve, 600));
        const selection = editor.view.state.selection.main;
        const line = editor.view.state.doc.lineAt(selection.head);
        report.jump = {
          requestedLine: Number(first.dataset.line ?? 0),
          doc: state.activePath?.split("/").pop() ?? null,
          line: line.number,
          column: selection.head - line.from + 1,
          selected: editor.view.state.doc.sliceString(selection.from, selection.to),
          activeRow: ui.searchResults.querySelectorAll(".search-row.active").length,
          status: ui.status.textContent,
        };
      }

      // And back to the tree, to prove the rail switches both ways.
      railButton("files")?.click();
      await new Promise((resolve) => setTimeout(resolve, 120));
      report.afterBack = panelState();
    } catch (error) {
      report.error = String(error);
    }

    if (outPath) await saveDocument(outPath, JSON.stringify(report, null, 2));
    ui.engineStatus.textContent = `searchprobe ${query}`;
  }

  // Word box against the canvas ink: `wordink:<page>:<fx>:<fy>:<file>`.
  const inkValue = flagValue("wordink");
  if (inkValue !== null) {
    const parts = inkValue.split(":");
    const outPath = parts.slice(3).join(":");
    const page = Number(parts[0]) || 1;
    const fx = Number(parts[1]) || 0.5;
    const fy = Number(parts[2]) || 0.5;
    await waitForPdfPage(page);
    // Bring the page fully into view first: a point past the window edge is
    // never clicked, which would read as "the app did nothing".
    document.querySelector(".pdf-pages > *")?.scrollIntoView({ block: "start", inline: "center" });
    await new Promise((resolve) => setTimeout(resolve, 250));
    const pageRect = pdf.pageClientRect(page);
    if (pageRect && outPath) {
      const clientX = pageRect.left + fx * pageRect.width;
      const clientY = pageRect.top + fy * pageRect.height;
      const found = await pdf.wordAt(clientX, clientY);
      const ink = found ? pdf.inkRun(found.page, found.hit.rect) : null;
      const report = {
        page,
        fractions: [fx, fy],
        hit: found?.hit ?? null,
        ink,
        // Signs say which way the box is off: positive left = box starts later
        // than the ink, positive right = box ends past the ink.
        delta:
          ink && found && ink.left !== null && ink.right !== null
            ? {
                left: Number((found.hit.rect.x - ink.left).toFixed(2)),
                right: Number((found.hit.rect.x + found.hit.rect.width - ink.right).toFixed(2)),
              }
            : null,
        textLayerSpans: document.querySelectorAll(".pdf-text-layer span").length,
        snap: pdf.lastSnap,
        source: pdf.lastWordSource,
        layerMiss: pdf.lastLayerMiss,
        textLayerError: pdf.textLayerError,
        click: { x: clientX, y: clientY },
        pageRect: { left: pageRect.left, top: pageRect.top, width: pageRect.width, height: pageRect.height },
        layer: pdf.textLayerDebug(),
        spanFont: (() => {
          const span = document.querySelector<HTMLElement>(".pdf-text-layer span");
          return span ? getComputedStyle(span).fontFamily : null;
        })(),
      };
      // Then the real thing: a double-click through the app's own handler,
      // so the probe covers SyncTeX too, not just the geometry.
      const view = editor.view;
      const selectionBefore = view.state.selection.main;
      const points = pdf.pagePoints(page);
      const wordPoint = (live: DOMRect) =>
        found && points
          ? {
              x: live.left + (found.hit.rect.x + found.hit.rect.width / 2) * (live.width / points.width),
              y: live.top + (found.hit.rect.y + found.hit.rect.height / 2) * (live.height / points.height),
            }
          : { x: clientX, y: clientY };

      // Scroll the pane itself so the word sits in the middle of the visible
      // part: the page is wider than the pane, and a point outside it is not a
      // click at all.
      const pane = ui.pdfContainer;
      const paneRect = pane.getBoundingClientRect();
      const before = wordPoint(pageRect);
      pane.scrollLeft += before.x - (paneRect.left + paneRect.width / 2);
      pane.scrollTop += before.y - (paneRect.top + paneRect.height / 2);
      await new Promise((resolve) => setTimeout(resolve, 200));
      const live = pdf.pageClientRect(page) ?? pageRect;
      const at = wordPoint(live);
      const target = document.elementFromPoint(at.x, at.y);
      Object.assign(report, { clickTarget: target ? `${target.tagName}.${target.className}` : null, at });
      target?.dispatchEvent(
        new MouseEvent("dblclick", { clientX: at.x, clientY: at.y, bubbles: true, cancelable: true, detail: 2 }),
      );
      await new Promise((resolve) => setTimeout(resolve, 700));
      const selection = view.state.selection.main;
      const docText = view.state.doc;
      Object.assign(report, {
        selected: docText.sliceString(selection.from, selection.to),
        selectedContext: docText.sliceString(Math.max(0, selection.from - 30), Math.min(docText.length, selection.to + 20)),
        moved: selection.from !== selectionBefore.from || selection.to !== selectionBefore.to,
        status: ui.status?.textContent ?? null,
        flashVisible: document.querySelectorAll(".pdf-hit:not([hidden])").length,
      });

      await saveDocument(outPath, JSON.stringify(report, null, 2));
      ui.engineStatus.textContent =
        `wordink "${found?.hit.word ?? "none"}" Δ=${report.delta?.left ?? "?"}/${report.delta?.right ?? "?"}`;
    }
  }

  // Last: the completion probe rewrites the buffer and the status bar.
  const tabProbePath = flagValue("tabprobe");
  if (tabProbePath !== null) await runTabProbe(tabProbePath);
  const perfProbePath = flagValue("perfprobe");
  if (perfProbePath !== null) await runPerfProbe(perfProbePath);
  const themeProbePath = flagValue("themeprobe");
  if (themeProbePath !== null) await runThemeProbe(themeProbePath);
  const uiProbePath = flagValue("uiprobe");
  if (uiProbePath !== null) await runUiProbe(uiProbePath);
  const stressPath = flagValue("stressprobe");
  if (stressPath !== null) await runStressProbe(stressPath);
  // Modal lifecycle: a closing dialog must not blank the one opened after it.
  const modalProbePath = flagValue("modalprobe");
  if (modalProbePath !== null) {
    const report: Record<string, unknown> = { error: null };
    const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    try {
      const host = document.querySelector<HTMLElement>(".modal");
      // 1. Open a prompt, dismiss it, and immediately open settings — the
      //    pattern the File and View menus use.
      const pending = promptText("Probe one", "Value", "x", "x");
      await wait(60);
      closeModal();
      showSettings();
      await wait(300); // past the 140 ms fade-out window
      report.settingsVisible = host ? !host.hidden && host.classList.contains("open") : null;
      report.settingsBody = (host?.querySelector(".modal-title")?.textContent ?? "") !== "";
      report.title = host?.querySelector(".modal-title")?.textContent ?? null;

      // 2. Dismissing by Escape must settle the promise, not leave it pending.
      closeModal();
      await wait(200);
      report.promptSettled = await Promise.race([
        pending.then(() => true),
        wait(200).then(() => false),
      ]);
      report.closedAfterEscape = host ? host.hidden : null;
    } catch (error) {
      report.error = String(error);
    }
    try {
      await saveDocument(modalProbePath, JSON.stringify(report, null, 2));
    } catch {
      // A report that cannot be written is not a UI failure.
    }
    reportProbe("modalprobe done");
  }

  const compileProbePath = flagValue("compileprobe");
  if (compileProbePath !== null) await runCompileProbe(compileProbePath);
}
