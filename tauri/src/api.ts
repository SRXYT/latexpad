/**
 * Thin typed wrappers around the Rust commands in `src-tauri/src/lib.rs`.
 *
 * Every path that crosses this boundary is produced by Rust (absolute, correct
 * separators), so nothing here needs to know whether it is running on Linux,
 * macOS or Windows.
 */
import { invoke } from "@tauri-apps/api/core";

/** A `.tex` file discovered in the opened folder. */
export interface DocEntry {
  path: string;
  name: string;
  dir: string;
  is_root: boolean;
}

/** One grammar/spelling diagnostic, offsets in UTF-16 units (CodeMirror). */
export interface Diagnostic {
  start: number;
  end: number;
  /** 1-based line of `start`, so the panel can jump there directly. */
  line: number;
  column_start: number;
  column_end: number;
  message: string;
  kind: string;
  suggestions: { title: string; replacement: string }[];
}

/** Compile result; `pdf` is base64-encoded. */
export interface CompileResponse {
  ok: boolean;
  log: string;
  engine: string;
  duration_ms: number;
  pdf: string | null;
  /** Where the engine wrote the PDF (inside the project's build folder). */
  pdf_path: string | null;
  has_synctex: boolean;
}

export interface ForwardHit {
  page: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ReverseHit {
  file: string;
  line: number;
  column: number | null;
}

export const readDocument = (path: string) =>
  invoke<string>("read_document", { path });

/** Any file as base64, for the image/PDF preview in the editor pane. */
export const readBinary = (path: string) => invoke<string>("read_binary", { path });

export const saveDocument = (path: string, contents: string) =>
  invoke<void>("save_document", { path, contents });

export const lintDocument = (text: string) =>
  invoke<Diagnostic[]>("lint_document", { text });

/** Per-project engine options; the engine string is one of `ENGINES`. */
export interface CompileOptions {
  engine: string;
  extraArgs: string[];
}

export const compileDocument = (path: string, options?: CompileOptions) =>
  invoke<CompileResponse>("compile_document", { path, options: options ?? null });

export const projectSettingsLoad = (root: string) =>
  invoke<{ main: string | null; engine: string; extra_args: string[] }>("project_settings_load", {
    root,
  });

export const projectSettingsSave = (
  root: string,
  settings: { main: string | null; engine: string; extra_args: string[] },
) => invoke<void>("project_settings_save", { root, settings });

/** The document Ctrl+Enter compiles: the saved main file, else the detected one. */
export const projectMain = (root: string) => invoke<string | null>("project_main", { root });

/** Keyed by binary name (`tectonic`, `latexmk`), not by engine id. */
export const engineAvailability = () =>
  invoke<Record<string, boolean>>("engine_availability");

export const exportProjectZip = (root: string, dest: string, mainStem: string | null) =>
  invoke<{ files: number; bytes: number }>("project_export_zip", { root, dest, mainStem });

export const syncForward = (path: string, line: number) =>
  invoke<ForwardHit | null>("sync_forward", { path, line });

export const syncReverse = (page: number, x: number, y: number) =>
  invoke<ReverseHit | null>("sync_reverse", { page, x, y });

/** Bytes of a file on disk (the probe's "did the copy land?" check). */
export const pathSize = (path: string) => invoke<number>("path_size", { path });

/** Unpack an Overleaf-style `.zip` into the project folder. */
export const importZip = (root: string, archive: string) =>
  invoke<{ files: number; skipped: number; bytes: number; paths: string[] }>("import_zip", {
    root,
    archive,
  });

/** Copy the built PDF to `dest` ("Save PDF as…"). */
export const savePdfCopy = (source: string, dest: string) =>
  invoke<number>("save_pdf_copy", { source, dest });

export const engineStatus = () => invoke<string>("engine_status");

/** Words the user has added to their personal dictionary (lower-case). */
export const personalWords = () => invoke<string[]>("personal_words");

/** Add a word; resolves with the updated dictionary. */
export const addPersonalWord = (word: string) =>
  invoke<string[]>("add_personal_word", { word });

/** Remove a word; resolves with the updated dictionary. */
export const removePersonalWord = (word: string) =>
  invoke<string[]>("remove_personal_word", { word });

/** A row in the project tree (folders and files, with depth for indentation). */
export interface TreeEntry {
  path: string;
  name: string;
  is_dir: boolean;
  depth: number;
}

/** One saved snapshot of a document. */
export interface HistoryEntry {
  id: string;
  stamp_ms: number;
  bytes: number;
}

export const projectTree = (dir: string) => invoke<TreeEntry[]>("project_tree", { dir });

/** One matching line from a project-wide search. */
export interface SearchHit {
  path: string;
  /** 1-based line. */
  line: number;
  /** 1-based column of the first match, in UTF-16 units (CodeMirror's). */
  column: number;
  /** Length of the first match, in UTF-16 units. */
  length: number;
  /** The line as it reads on screen, leading whitespace removed. */
  preview: string;
  /** How many leading whitespace characters were removed. */
  indent: number;
  /** Matches on this line. */
  count: number;
}

/** One citation found in the project's `.bib` files. */
export interface BibEntry {
  key: string;
  kind: string;
  author: string;
  year: string;
  title: string;
}

/** Every key defined by an `@entry` in the project's `.bib` files. */
export const projectBibEntries = (dir: string) => invoke<BibEntry[]>("project_bib_entries", { dir });

/** One heading of the project outline. */
export interface OutlineEntry {
  path: string;
  line: number;
  /** 1 `\part` … 7 `\subparagraph`. */
  level: number;
  command: string;
  title: string;
}

/** Every sectioning heading in the project, in path order. */
export const projectOutline = (dir: string) => invoke<OutlineEntry[]>("project_outline", { dir });

/** An image copied into the project. */
export interface ImportedAsset {
  /** Project-relative path with forward slashes, ready for `\includegraphics`. */
  relative: string;
  absolute: string;
}

/** Copy an image into `<root>/figures` and return its relative path. */
export const importFigure = (root: string, source: string) =>
  invoke<ImportedAsset>("import_figure", { root, source });

/** Write clipboard image bytes into `<root>/figures` (base64, as the webview has it). */
export const importImageBytes = (root: string, name: string, base64: string) =>
  invoke<ImportedAsset>("import_image_bytes", { root, name, base64 });

/** What a project-wide replace did. */
export interface ReplaceOutcome {
  files: number;
  replacements: number;
  errors: string[];
}

/** Replace every match in the project's documents, literally. */
export const replaceInProject = (dir: string, query: string, replacement: string, matchCase: boolean) =>
  invoke<ReplaceOutcome>("replace_all", { dir, query, replacement, matchCase });

/** Search the project's `.tex`, `.bib`, `.sty` and `.cls` files. */
export const searchProject = (dir: string, query: string, limit = 200) =>
  invoke<SearchHit[]>("search_project", { dir, query, limit });

export const createDocument = (path: string) => invoke<void>("create_document", { path });

export const createFolder = (path: string) => invoke<void>("create_folder", { path });

/** Duplicate a document next to itself; resolves with the new path. */
export const duplicateDocument = (path: string) =>
  invoke<string>("duplicate_document", { path });

/** Copy an external file into the project; resolves with the new path. */
export const importFile = (targetDir: string, source: string) =>
  invoke<string>("import_file", { targetDir, source });

/** Save and keep a timestamped snapshot (newest `keep` retained). */
export const saveDocumentVersioned = (path: string, contents: string, keep = 30) =>
  invoke<void>("save_document_versioned", { path, contents, keep });

export const listHistory = (path: string) => invoke<HistoryEntry[]>("list_history", { path });

export const readHistory = (path: string, id: string) =>
  invoke<string>("read_history", { path, id });

/** Restore a snapshot to disk; resolves with its text. */
export const restoreHistory = (path: string, id: string) =>
  invoke<string>("restore_history", { path, id });
