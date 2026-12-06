# latexpad

A local LaTeX editor: open a folder of `.tex` files, write in CodeMirror, compile
with Tectonic, read the PDF beside it, and move between source and page in both
directions. No account, no queue, no upload.

The UI is **Tauri 2 + CodeMirror 6** (`tauri/`); all behaviour lives in
**`crates/core`**, which has no GUI dependency, so compile, lint and SyncTeX code
is testable on its own and the frontend only deals with state and messages.

```
┌──────────────────────────────────────────────────────────────────────┐
│ ☰   File  Edit  Insert  View  Format               ─  □  ×    Compile │
├──────────────┬───────────────────────────────────────────────────────┤
│ LATEXPAD     │  main.tex ×   intro.tex ×                             │
│ ▾ sections   │   1 \documentclass{article}    ┌───────────────────┐  │
│     intro.tex│   2                            │  −  119%  +       │  │
│ ▸ figures    │   3 \section{Introduction}     │                   │  │
│   main.tex   │   4 This is a short paper …    │   PDF page        │  │
├──────────────┴───────────────────────────────────────────────────────┤
│ Compiled in 664 ms    ✎ 5    tectonic    Ln 17                       │
└──────────────────────────────────────────────────────────────────────┘
```

## Layout

```
Cargo.toml              workspace (core only)
crates/core/            no UI: compile, lint, SyncTeX, project files
  compiler.rs           engine discovery (Tectonic → latexmk) + process invocation
  latex_lint.rs         LaTeX masking + Harper, offsets converted to UTF-16
  synctex.rs            SyncTeX reader: boxes, point records, forward/reverse search
  project.rs            find/read/save .tex files
gpui/                   the native rewrite (package `latexpad-gpui`)
  src/main.rs           the view: layout, keys, menus, prompt bar, palette,
                        completions, compile, SyncTeX, and the probe
  src/editor.rs         buffer, caret, selection, undo, wraps and list edits
  src/highlight.rs      the LaTeX line scanner (commands, comments, maths)
  src/fold.rs           fold ranges: environments and section nesting
  src/wordstats.rs      words, characters, sentences, reading time
  src/lint_view.rs      Harper diagnostics as panel rows
  src/menus.rs          the menu bar, as data that names palette commands
  src/palette_view.rs   palette card geometry
  src/compile_log.rs    Tectonic's log, parsed once for the chip and the strip
  src/settings.rs       what the app remembers between runs
  src/synctex_view.rs   bitmap pixels <-> PDF points, forward and reverse
  src/pdf.rs            hayro rasterisation, one page at a time
  src/theme.rs          the palettes, applied to both chrome and syntax
  src/tree.rs           project tree scan
  src/panels.rs         the tested, context-free parts of the sidebar panels
  src/themes_data.rs    sixteen palettes, generated from the webview's themes.ts
tauri/                  the app (self-contained Cargo project)
  src/main.ts           app state, documents, compile, lint, menus, wiring, and the
                        headless debug harness (`runDebugHarness`)
  src/editor.ts         CodeMirror 6 setup, jump/highlight, diagnostics, selection paint
  src/completions.ts    completion data and sources: commands, environments, keys, symbols
  src/pdf.ts            pdf.js rendering, animated zoom, invert, point mapping
  src/settings.ts       UI preferences (localStorage, versioned key)
  src/api.ts            typed wrappers around the Tauri commands
  src/ui/menubar.ts     File / Edit / Insert / View / Format menus
  src/ui/sidebar.ts     project tree
  src/ui/outline.ts     document outline
  src/ui/palette.ts     command palette (matching, keyboard, overlay)
  src/ui/search.ts      project search results
  src/ui/tabs.ts        open-document tabs
  src/ui/dialogs.ts     modal host (prompt, confirm, settings, history, symbols)
  src/styles.css        theme tokens and every surface recipe (island, tooltips, chrome)
  src/themes.ts         the palettes: chrome tokens plus editor syntax colours
  index.html            static skeleton: chrome, panes, zoom menu, panels
  src-tauri/src/lib.rs  thin command surface over latexpad-core + file ops
```

## The native frontend

`gpui/` is a second frontend over the same `crates/core`: a native window instead
of a webview, on GPUI. It is **not a replacement yet** — `tauri/` is still the
shipped app — but it runs the same project model and covers most of the daily
loop.

```sh
cd gpui && cargo run --release -- ~/Projects/latexpad-demo
```

What it does today: the project tree, outline and project search (all three are
ways into the document — clicking a row opens the file and puts the caret on the
line), a syntax-highlighted editor with character-level selection, click-to-place
caret, undo/redo, clipboard, folding with a gutter marker and a `… N lines` count,
completion of commands and environments anchored under the caret, find-in-document
and go-to-line on one prompt bar, a floating command palette, four menus, sixteen
themes in a gallery with colour swatches, compile with the log parsed into a
problem strip, every page of the PDF in a virtualised stack, SyncTeX in both
directions (click the page for the source, `Ctrl+L` for the box on the page),
Harper spelling and grammar in a sidebar panel, word count and reading time, a
split editor for two views of one document, save/save-as/export/print, and a
settings file that remembers the theme, zoom, panel and session.

Tabs keep several documents open, each with its own undo history and unsaved
edits — a buffer that leaves the screen is parked, not reloaded. Autosave is a
toggle, off by default: it writes 1.5 s after typing stops. The symbol picker
offers sixty symbols with the command under each glyph.

Not there yet, in rough order of how much it is missed: compile-on-idle, the
table wizard, per-project settings, drag and drop, IME, and a glyph-level caret
(the caret is exactly placed, but it does not blink).

## Requirements

| | Needs |
| --- | --- |
| Build | Rust 1.88+, Node 20+ and `pnpm` |
| Runtime (Linux) | `webkit2gtk-4.1`, `librsvg2`, `libayatana-appindicator3` |
| LaTeX | **Tectonic** (recommended) or `latexmk` from TeX Live / MiKTeX |

Engine lookup order: `LATEXPAD_TECTONIC` / `LATEXPAD_LATEXMK` env var → `PATH` →
common install locations. The status bar shows what was found.

## Run

```sh
cd tauri
pnpm install
pnpm tauri dev                       # hot-reloading dev build (inspector available)
pnpm tauri build --debug --no-bundle # debug binary, no installer
./src-tauri/target/debug/latexpad ~/papers/thesis
```

`pnpm tauri build` produces the release bundles in `target/release/bundle/`
(deb, rpm, AppImage, pacman) — see *Shipping* for what those builds disable.

The app takes an optional folder argument; without one it opens an empty
workspace with **Open folder** in the File menu.

## Reading the PDF

A floating pill in the top-right corner of the PDF pane carries `−`, the current
percentage and `+`. It fades out after ~2 s idle and comes back on pointer
movement, scroll, wheel or focus anywhere in the pane, and it stays put while its
menu is open.

- Clicking the percentage opens the zoom menu: a typeable percentage, zoom in /
  out, **Fit to width** (`Ctrl 0`), **Fit to height** (`Ctrl 9`), presets from
  50 % to 400 %, and **Invert PDF colours** for dark-mode reading.
- `Ctrl` + `+` / `Ctrl` + `−` zoom in 10 % steps; `Ctrl` + wheel does the same,
  and trackpad pinch arrives as `Ctrl` + wheel. One gesture is one step.
- Zoom animates like a camera: the rendered pages are scaled with a short
  transform (~190 ms, ease-out) and re-rendered sharp once the gesture settles.
  The pivot is the pointer for wheel zooms and the pane centre otherwise, and
  the page point under it is nudged back to the same screen position, so the
  view does not drift. `prefers-reduced-motion` turns the animation off.
- The settled re-render is atomic: pages are built off-screen, then the swap,
  the transform reset and the scroll correction all happen in one task, so no
  frame shows the old bitmap snapping back or a half-drawn page. The scroll
  container reserves its scrollbar track (`scrollbar-gutter: stable`) so a
  scrollbar appearing mid-zoom cannot change what "fit width" resolves to.
- Zoom is clamped to 25–400 % and remembered across restarts, including the fit
  modes.
- A zoomed-in page scrolls with an equal gutter at both ends: the page stack is
  sized to its content (`width: fit-content`) so the trailing margin counts as
  scrollable width, instead of the last page ending flush against the pane.
- Fit modes are recomputed when the pane is resized, so the page stays fitted to
  the window.
- **Double-click a word** to jump to that exact word in the editor: the word is
  highlighted in the page for a moment — a rounded, softly tinted box sized from
  the text metrics so it covers ascenders and descenders — and selected in the
  source. A single click
  does nothing — one gesture, one behaviour, and no race between a line jump and
  a word jump. See *SyncTeX* below.

## Completion

Typing a backslash opens a list at the caret. `Tab` inserts the highlighted entry, `Enter` does
the same, `↑`/`↓` move, `Esc` closes, and `Ctrl+Space` opens it on demand.

| Typed | Offers |
| --- | --- |
| `\sec` | `\section`, `\subsection`, … — commands insert their braces and leave the caret inside |
| `$\al` | math symbols first: `\alpha` with its glyph `α` in the right-hand column |
| `\begin{eq` | environment names: `equation`, `align`, `gather`, `cases`, … |
| `\ref{` / `\cite{` | every `\label` and `\bibitem` key defined in the open document |

Ordering is context-aware: inside `$…$`, `$$…$$`, `\[…\]` or an `equation`/`align`-style
environment, symbols and math commands rank above the structural ones; in prose it is the other
way round. Commands that take arguments expand as snippets — `\frac` gives `\frac{}{}` with the
caret in the numerator, `\sqrt[` gives an optional index, and `\begin` inserts a matching `\end`
whose environment name stays linked while you type it.

`Tab` keeps its other job: with the list closed it still indents (`Shift+Tab` outdents), which is
why the completion binding sits ahead of the indentation one and simply declines when there is
nothing to accept. Comments (`% …`) never offer anything, and a bare `\` is deliberate silence —
`\\` is a line break and must not open a list. Turn the list off with View ▸ Tab autocomplete.

**Speed.** The option list is built once at load, so answering a keystroke is matching only:
measured at 0.02 ms on a normal document and 0.02 ms on a 492 kB one. Typing opens the list
after a 40 ms debounce (stock is 100 ms) and `Tab` is honoured 25 ms after the list appears
(stock 75 ms, which reads as "Tab did nothing"). The one query that touches the whole document —
completing a name inside `\ref{`/`\cite{` — costs about 0.3 ms for a document with a few hundred
labels, and is cached per document revision.

## Folding

The gutter carries a chevron for anything foldable, and closed ranges show a `⋯`
that reopens them. `stex` is a stream mode with no syntax tree, so the ranges
come from two rules that match how LaTeX is written:

- **Environments** fold from `\begin{name}` to the matching
  `\end{name}`, counting nested environments of the same name — a `figure`
  inside a `figure` folds to its own `\end`, not the inner one.
- **Headings** fold from a `\section` (or part/chapter/subsection… line) to the
  line before the next heading of the same or a higher level, so folding a
  chapter swallows its sections. A heading with nothing under it gets no
  chevron.

The placeholder and gutter chevron are styled from a CodeMirror theme extension
rather than the stylesheet: CodeMirror injects its base theme at runtime, after
the app CSS, and its own `.cm-foldPlaceholder { background-color: #eee }` has the
same specificity — so a rule in `styles.css` lost and a folded range showed as a
white box on the dark palette. The theme extension lands later in that same
stylesheet and wins, and its colours are CSS custom properties, so the
placeholder follows a theme change like everything else.

Every scan stops after 5 000 lines. The fold service is asked about each line
the gutter draws, so an unbounded walk on a multi-megabyte document would run
hundreds of full passes while scrolling; a range longer than that is simply not
offered.

## Themes

View ▸ Theme… (or File ▸ Settings) opens a gallery where every card paints its own palette;
clicking one applies it immediately and remembers it.

| Theme | |
| --- | --- |
| Light · Dark | The two originals, still borrowing the desktop accent |
| One Dark · Dracula · Nord · Gruvbox Dark · Tokyo Night · Catppuccin Mocha | The dark palettes people ask for by name |
| Monokai · Rosé Pine · Synthwave '84 · Cyberpunk | The vibrant set: hot pink, rose, neon and vermilion accents |
| Solarized Light · Solarized Dark | Schoonover's pair |
| GitHub Light · Gruvbox Light | Two light palettes, the second with the classic red accent |

There is no "follow the desktop" entry: a theme is a choice the user made, and
one that silently repaints itself is a theme the user cannot reason about. An
id that no longer exists — an old `system` choice, a palette that was dropped —
falls back to the first theme rather than leaving the window unpainted.

Contrast is measured, not assumed: `uiprobe` computes WCAG ratios from the
tokens for every theme and the five added above all clear AA for body text and
for text on the accent (Solarized's pair sit at 3.7:1 on the accent by design,
which is why they are reported rather than "fixed").

A theme is 13 chrome colours **plus** 7 syntax colours, and the same palette paints the editor:
choosing Dracula no longer leaves the light theme's magenta keywords behind (the old build did
exactly that, because the highlight style was hard-coded). Menus, tabs, the status bar, tooltips,
the completion list, the grammar panel and the PDF pane all read those tokens, so nothing keeps a
stale colour. `<html data-theme="light|dark">` stays in sync regardless, because that is what tells
WebKitGTK to draw native scrollbars and select popups in the right scheme.

## The main document

A LaTeX project has one document that compiles; chapters are fragments. `Ctrl+Enter`
compiles that document even when you are editing a chapter — the case where the
old build compiled whatever tab happened to be focused, which either failed or
produced a PDF of a fragment.

Which file is the main one is decided in this order:

1. `.latexpad/project.json` → `main`, if that file still exists;
2. otherwise the file containing `\documentclass`, preferring `main.tex`, then
   `paper.tex` / `thesis.tex` / `report.tex` / `document.tex` at the root, then
   the shallowest path, then alphabetical.

The status bar names the result ("Compiled main.tex in 525 ms") and the compile
button's tooltip names the document. A right-click on any tab or tree row offers
**Compile this file**, which compiles that one file once — the override is
per-action, never remembered, so a stuck setting cannot keep compiling the wrong
document.

## Per-project settings

**File ▸ Project settings…** holds the three things that belong to the project
rather than to this machine, in `.latexpad/project.json`:

| Setting | What it does |
| --- | --- |
| Main document | Which file `Ctrl+Enter` compiles; "Use detected" adopts the guess |
| Engine | Automatic (Tectonic, else latexmk) · Tectonic · latexmk (pdfLaTeX / XeLaTeX / LuaLaTeX) |
| Extra arguments | Passed through to the engine, e.g. `-shell-escape` |

The engine choice is honoured literally: if you pick XeLaTeX and latexmk is not
installed, the compile fails and says so, rather than quietly falling back to
something that produces a different PDF than the one your settings describe.
Options whose binary is missing are disabled in the dialog, with a warning in the
error colour.

The build directory is not configurable, deliberately: `.latexpad/` holds the
PDF, the log and the SyncTeX index, and the preview, the problem list and both
jump directions read from there. A second output location would only mean two
places to look for a file that the app already owns.

## Exporting a project

**File ▸ Export project as .zip…** writes a zip you can upload to Overleaf or
arXiv. It skips what a build leaves behind — `.latexpad`, `.git`, hidden
directories, `__MACOSX`, `.aux/.log/.out/.toc/.bbl/.blg/.fls/.fdb_latexmk/.synctex`
and the compiled `<main>.pdf` — while keeping other PDFs, which are figures.
Every entry's timestamp is pinned to the zip epoch, so two exports of the same
tree are byte-identical and a user can diff them.

## Reopening the last project

On launch with no folder argument, the app reopens the project you had open and
its tabs, with the same tab active. Only the paths are stored
(`latexpad.session.v1` in local storage), so the text on disk is always the
truth and a stale buffer can never win. **File ▸ Settings ▸ Reopen the last
project on launch** turns it off if you prefer an empty window.

Most of this is in the Rust core, where it can be tested without a window:

| Module | What it decides |
| --- | --- |
| `project_settings.rs` | Load/save `.latexpad/project.json`, reject paths that escape the project, detect the main document |
| `export.rs` | What a project zip contains, and that two exports are identical |
| `compiler.rs` | The command line per engine, as a pure function, so the flags are tested without TeX installed |

## Menus

The menu bar mirrors a familiar LaTeX editor, minus anything that needs a cloud
account or an AI service (and no Download — files are already local). It tracks
like a desktop menu bar: once one is open, moving the pointer along the bar
switches to that menu, and `←`/`→` do the same from the keyboard. Exactly one
dropdown exists at a time — the previous one is removed, not faded, so a fast
walk across the bar cannot leave a trail of open menus behind the pointer.

| Menu | Items |
| --- | --- |
| **File** | New file · New folder · Open folder · Open recent · Make a copy · Compile · Save PDF as · Print · Version history · Word count · Settings |
| **Edit** | Undo · Redo · Cut · Copy · Paste · Find · Go to line · Select all · Toggle comment |
| **Insert** | Math · Symbol picker · Figure · Table wizard · Citation · Abstract · Keywords · Title |
| **View** | Command palette… · Find in PDF · Split editor · Theme… · Split view · Editor only · PDF only · Sidebar on the left/right · PDF on the left/right · Show editor tabs · Equation preview on hover · Tab autocomplete · Autosave · Show file sidebar |
| **Format** | Bold · Italics · Bullet list · Numbered list · Increase/Decrease indentation · Normal · Section · Subsection · Subsubsection · Paragraph · Subparagraph |

File operations are real: New file/folder create on disk, Make a copy writes
`name-copy.tex`, and **Version history**
lists timestamped snapshots taken on every save (kept per document under
`.latexpad/history/`, newest 40) with one-click restore.

The sidebar is a fixed icon rail with three sections beside it. The rail never
moves or collapses — Files, Outline and Search sit in the same place whatever the
panel is showing — and the panel next to it changes: the folder tree (folders
first, hidden directories and `node_modules`/`target` skipped), the project
outline, or a project search. Collapsing the sidebar (`Ctrl+B`, or View ▸ Show
file sidebar) hides the panel and leaves the rail, so the way back is always
visible. There is no separate hamburger button: clicking the icon of the section
that is already showing closes the panel, and clicking it again (or any other
icon) opens it — the same disclosure rule as a tree folder, with the control
where the pointer already is.

The rail and its panel can sit on either side (View ▸ Sidebar on the left/right,
remembered across sessions). Reversing the row moves both together and leaves
the rail on the outside; the border moves to the new inner edge, and a collapsed
panel drops it. The preview side is independent, so all four corners work.

The outline lists every `\part`/`\chapter`/`\section`/`\subsection`/… in the
project in reading order, indented by level and grouped by file, and a click
opens that file at the heading. It is read from disk when the section is opened
and re-read whenever the tree is refreshed, so it never drifts from the files.

Search reads every `.tex`, `.bib`, `.sty` and `.cls` under the folder (same depth
limit as the tree, files over 2 MB skipped), runs case-insensitively about
160 ms after typing stops, and lists one row per matching line grouped by file,
with the match highlighted. A row opens that file and selects the match; the
count in the file header is the number of matches, not the number of lines.
Results are capped at 200 lines so a broad query cannot flood the panel, and
files over 2 MB are skipped — a 3 MB book would otherwise be re-read on every
keystroke.

Matching is case-insensitive without rewriting the text first: `ToLowercase` is
not length-preserving (`İ` becomes two characters), so a shared `Folded` type
keeps a map between the original and the folded copy and every reported offset
is an offset in the file on disk. Replace uses the same type, which is why
`İstanbul` can be searched and replaced without panicking.

The second field replaces: **All** rewrites every match in the project, literally
(no patterns, so `$` and `\` in the replacement stay as typed). Because the edit
happens on disk, every dirty buffer is saved first and the open documents are
re-read afterwards — an unsaved paragraph can never be silently overwritten.

**Citations** complete from the project's `.bib` files, with "Author, Year" as
the detail line, so `ojas_enterprise_2025` is recognisable while typing. Files
without a `.bib` still complete from their own `\bibitem`s.

**The command palette** (`Ctrl+P`, or View ▸ Command palette…) is one box for
everything: every menu action that can run right now, the files the editor can
open, the project's headings, every maths symbol and the settings the View menu
toggles — including each theme by name. It matches subsequences, so `cmp` finds
"Compile" and `al` finds `\alpha`, and it ranks word starts and adjacent letters
above scattered hits. The backdrop blurs and dims the app, the only surface that
does, so it reads as a layer above everything rather than a dialog in the middle
of it. ↑/↓ or `Tab`/`Shift+Tab` move (wrapping at both ends), Enter runs, Esc
(or `Ctrl+P` again) closes; the list leads with the File menu when the box is
empty, because that is where people start. While it is open the palette owns its
keys at document level — hovering a row cannot hand them back to the editor,
where a stray `Tab` would indent a line — and a press outside the card dismisses
it. Hovering never moves the selection: the pointer gets a quiet tint, the
keyboard cursor stays where the arrows left it, and only a click runs that row.

**Figures** go through Insert ▸ Figure… or a paste: the image is copied into
`figures/` with a sanitised, collision-free name and the skeleton is inserted
with that relative path, never an absolute one — a path outside the folder
compiles on one machine and nowhere else.

Tabs track every open document
with a dirty dot; the status bar keeps one cursor position, the grammar control,
the compile result and the engine path.

### Resizing the window

Two things made a fast corner drag look laggy, and both are window-level:

- **Paint lag.** WebKitGTK paints through a DMA-BUF surface whose size trails the
  window during a live resize, so the chrome is drawn at the previous size and
  the window buttons appear to run behind the edge. `main()` disables that
  renderer with `WEBKIT_DISABLE_DMABUF_RENDERER=1` — but only below WebKitGTK
  2.54, because from 2.54 on the same setting makes a transparent window repaint
  only its damaged region: a window that has just been shown stays see-through,
  with the desktop visible through it and only whatever repaints (a hovered
  button, an animated icon) ever appearing. That is worse than a lagging title
  bar, so the variable is not forced there, and either way a value the user set
  themselves wins (`=0` to force the DMA-BUF path, `=1` to force the fallback if
  a resize still trails on their machine).
- **The corner mask.** The rounded corner is a clip over a transparent surface,
  paid for on every frame of a drag. `body.resizing-window` (set on each resize,
  cleared 200 ms after the last) squares `#app` for the duration: invisible
  mid-drag, and the repaint becomes a plain rectangle.

The maximised-state check is debounced out of the per-event path as well; it was
an IPC round trip queued once per frame.

The PDF viewer is deliberately untouched by this: it keeps its own debounced
re-render, and a page wider than the pane at a fixed zoom (125%, say) is meant to
scroll rather than shrink.

### Find in the PDF

`Ctrl+F` with the preview focused — or View ▸ Find in PDF — opens a bar over the
page. Matching is over the printed text: pdf.js hands back one item per run, so
the page is rebuilt into lines (grouped by baseline, a space where the gap is a
word space) before searching, which is what lets `5.4 million` match across a
font change. Hits are drawn as boxes in PDF points, the current one in solid
accent, and `Enter`/`Shift+Enter` step with wraparound; `Esc` closes the bar
before it closes anything behind it. A 167-page book is read page by page, so
the count shows "…" while it works rather than a stale number.

### Saving and printing

**Save PDF as…** copies the file the engine wrote inside `.latexpad/` — no
base64 round-trip — and reports the size it wrote. **Print…** hands that same
file to the desktop's own viewer with `xdg-open`, which is the only printing
path that behaves the same on every desktop; the app says so in the status bar
rather than pretending to own the print dialog.

### Which side the preview sits on

View ▸ PDF on the left / PDF on the right moves the preview to either side of
the editors, remembered across sessions, independently of the sidebar's side. It is CSS `order` on the panes rather
than a reversed flex row: reversing the row would also swap the two editor
panes when the split is open, and turn their borders inside out. The divider is
draggable from whichever edge it lands on — it measures the preview's width from
the outside of the window, so dragging away from the preview always widens it. It
carries the same pill grip as the bottom panel handles, turned on its side (3×44
instead of 48×4) and turning accent while dragged: a 5 px seam is not obviously
draggable, and the grip is what says "handle" rather than "border". Grabbing
either handle puts the window in a resize gesture (`body.resizing`): selection is
off for every element and the cursor is pinned, because the divider is dragged
across the editor and without that the press started a text selection which the
drag then extended.

### Reordering tabs

Drag a tab along the strip to move it: an accent edge marks where the drop will
land, the order lives in the open-document list (so it survives every repaint —
a save, a dirty dot, a new tab), and the click that ends a drag is swallowed so
reordering never also changes the active document. A plain click still selects.
The pointer gesture is used instead of HTML5 drag-and-drop because `draggable`
steals the tab's own click and gives no drop feedback in the webview; a press on
a tab also suppresses the webview's text selection, which used to paint a blue
highlight across the strip mid-drag.

### Two editors

View ▸ Split editor (`Ctrl+Shift+E`) opens a second pane holding **a different
document** — two views of one buffer would drift apart, since each pane has its
own undo history. The pane header lists every text file in the project, so the
second editor is also the reference reader. `Ctrl+S` saves whichever pane has
the focus, and the Format/Insert menus act on the focused pane (focus is
tracked on `focusin`, because opening a menu moves it to the menubar). Compiling
saves both dirty buffers first. Grammar checks follow the first pane's document.

### Autosave

View ▸ Autosave (or Settings) writes a buffer 1.2 s after typing stops and again
when the window loses focus. It never compiles: with compile-on-save also on,
every pause would run the engine, and the preview already compiles on edit.

### Recent projects

Opening a folder records it (newest first, eight entries, deduplicated) and File
▸ Open recent lists them with their full path and a per-row Remove. A path is
only remembered after the folder really loaded, so a deleted directory never
appears.

### Drag and drop

Dropping files on the window copies them into the project: images go to
`figures/`, `.tex`/`.bib`/`.sty`/`.cls` go to the root (a `.tex` is opened
afterwards), and a `.zip` is unpacked in place — Overleaf exports import this
way. The unpacker rejects absolute paths, `..` components and backslash
separators, caps the archive at 5 000 entries and 200 MiB, and skips symlink
entries, so a hostile archive cannot write outside the folder.

### Table wizard

Insert ▸ Table… asks for rows, columns, per-column alignment and the three
booktabs rules, shows the LaTeX live, and inserts it with the caption and label
inside a `table` float. It replaces the fixed 2×2 snippet, which is still what
you get with everything at its default.

### Jumps from the log

The raw log is no longer inert text: `error: main.tex:12: …` and the classic
`! …` / `l.12 …` pair are clickable and open that file at that line. A bare
`l.12` points into the document that was compiled, which is the only file it
can mean. Error banners are coloured; everything else stays selectable.

### Desktop feel

Four things separate this from a web page in a window, and they are the reason
the app does not read as a browser:

- **Context menus** everywhere the pointer is: a tab (close, close others, close
  to the right, copy path, reveal, compile that file), a tree row (open,
  compile, copy, reveal), the editor (cut/copy/paste, select all, go to line,
  toggle comment) and the preview (find, zoom presets, invert, save, print).
  The webview's own menu never appears — the event is cancelled on every
  surface except text fields, where the platform editing menu is what people
  expect.
- **Instant surfaces.** Dialogs, menus and the palette appear in one frame (2 ms
  measured); only the dialog's *dismissal* fades, for 90 ms. A fade-in is the
  loudest "web app" tell in a dialog, and Adwaita does not have one. The file
  tree has no per-row entrance animation either: it re-renders on every
  expand/collapse, so a row fade replayed on rows that were already on screen and
  the whole panel shimmered each time a folder opened.
- **Overlay scrollbars.** A 10 px thumb on a transparent track, brightening on
  hover. WebKitGTK cannot auto-hide, so the bar is made thin and trackless to
  read as an overlay rather than a widget.
- **No overscroll.** `overscroll-behavior: none` on the document and `contain`
  inside every pane: on macOS a webview rubber-bands the whole page, which no
  native window does.
- **Corners that survive overlays.** The undecorated window paints its own
  rounded surface on `#app`, but `position: fixed` overlays — the command
  palette and dialogs — escape the `overflow: hidden` that clips everything
  else, so they carry the same radius from `--window-radius` (and drop it when
  maximised). Without that, opening the palette squared off the window.

Alongside those: one accent focus ring (2 px, offset) instead of the browser
halo, and chrome-wide `user-select: none` with an explicit allow-list (editor,
PDF text layer, log, dialog bodies).

The bottom strip holds one panel at a time — the problem list or the spelling and
grammar suggestions — because both dock to the same edge and two open at once
means one of them is covering the editor for nothing. Opening either closes the
other, whether from the status chips, a failed compile, or a close button.

The window is created hidden and revealed from Rust on page load — after the
theme and layout are applied, so there is no white flash — with its remembered
size, position and maximised state restored while it is still hidden. Geometry
is saved 400 ms after a move or resize and again on close, atomically, so a crash
mid-write cannot lose it.

### Chrome is not selectable

Menus, the rail, the file tree, tabs, the status bar and the palette are
controls, not prose: `user-select: none` keeps a press-and-drag from painting a
text selection over them. The editor, the PDF text layer, the compile log and
dialog bodies stay selectable, because that is where text worth copying lives.

### Word counts (native frontend)

File ▸ Word count reports the selection, the section the caret is in (from its
heading to the next heading of the same or higher level) and the whole document,
each as words, characters and lines. Commands are stripped for the count while
heading and caption text is kept, so `\section{Results}` contributes its word.

## Shortcuts (native frontend)

| Keys | Does |
| --- | --- |
| `Ctrl+Enter` | Compile |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / Save As |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo |
| `Ctrl+A` `Ctrl+C` `Ctrl+X` `Ctrl+V` | Select all, copy, cut, paste |
| `Ctrl+F` / `Ctrl+Shift+F` | Find in document / find in project |
| `Ctrl+G` | Go to line |
| `Ctrl+L` | Put the caret's line on the page (forward search) |
| `Ctrl+P` | Command palette |
| `Ctrl+Shift+B` / `Ctrl+Shift+I` | Bold / italic around the selection |
| `Ctrl+T` | Next theme; `Ctrl+Shift+P` then `theme` for the gallery |
| `Ctrl+B` | Toggle the sidebar |
| `Tab` / `Enter` / `Esc` | Accept, accept, dismiss a completion |

Clicking a page reverses that jump: the caret lands on the source line that
produced the text under the pointer.

## Shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl/Cmd+S` | Save (writes a history snapshot first) |
| `Ctrl/Cmd+Enter` | Compile (consumes the key, no stray newline) |
| `Ctrl/Cmd+O` | Open folder |
| `Ctrl/Cmd+P` | Command palette: commands, files, headings, symbols, settings |
| `Ctrl/Cmd+B` | Show/hide the sidebar panel (the rail stays) |
| `Ctrl/Cmd+Shift+F` | Search across the project's files |
| `Ctrl/Cmd+L` | Locate: scroll the PDF to the cursor line |
| `Ctrl/Cmd+F` | Search in the document — or in the PDF when the preview has focus |
| `Ctrl/Cmd+Shift+[` · `]` | Fold · unfold the range at the cursor |
| `Ctrl/Cmd+Alt+[` · `]` | Fold all · unfold all |
| `Ctrl/Cmd+G` | Go to line |
| `Ctrl/Cmd+/` | Comment or uncomment the selected lines |
| `Ctrl/Cmd+Shift+E` | Show/hide the second editor |
| `Tab` / `Shift+Tab` | Insert the highlighted completion / indent (outdent) when the list is closed |
| `Ctrl+Space` | Open the completion list at the caret |
| `↑` / `↓` then `Enter` or `Tab` | Pick a completion |
| `Ctrl` + `+` / `−` | Zoom the PDF in / out |
| `Ctrl+0` / `Ctrl+9` | Fit to width / fit to height |
| Double-click a word in the PDF | Select that exact word in the editor |
| Click a suggestion | Jump to that line, highlighted in yellow |
| `＋` on a spelling row | Add that word to your personal dictionary |
| “Add to dictionary” in the tooltip | Same, without leaving the editor |
| Click in the editor | Clear the yellow jump highlight |
| Dictionary (panel header) | Add or remove personal words |
| Drag the grip above the suggestions panel | Resize it (↑/↓ when the grip is focused; height is remembered) |
| `←` / `→` with a menu open | Walk the menu bar, one dropdown at a time |
| `Esc` | Close context menus, panels and dialogs |
| Click the grammar control in the status bar | Open the suggestions panel (spinner while checking, ✓ when clean, ✎ N when there are N) |
| Click the compile readout in the status bar | Open the problems panel (errors and warnings; click a row to jump to its line) |

## How it works

**Compile.** `compiler.rs` runs Tectonic (`-X compile --synctex --keep-logs`) or
`latexmk` directly — never through a shell — and reads the PDF plus
`.synctex.gz` from `.latexpad/`. A warm compile of the demo is ~0.6 s.

**Compile errors** land in a problems panel under the editor, built like the suggestions panel: one
row per problem, `line 3` on the left, the message, and the severity on the right in red
(`error`) or amber (`warning`); clicking a row jumps to that line. A failed compile opens the
panel; a compile that no longer has errors closes it again, warnings or none, because the list
has done its job once there is nothing to fix — a panel opened by hand to read the log is left
alone. The grip above it resizes and remembers — same handle as the suggestions panel. The status bar keeps the summary
next to the grammar control (`1 error`, `No errors`, `No errors · 2 warnings`) and the chip
toggles the panel.

`parseCompileLog` reads the engines' `file.tex:12: message` summary lines and the classic `! …`
banners, and de-duplicates the two views of the same problem — Tectonic prints the error, then
dumps a transcript containing it again, plus wrapper lines (`error: something bad happened
inside XeTeX`) that are not document errors. Warnings only exist in the `.log` transcript, which
`compiler.rs` appends (tail, 200 kB cap): stdout never carries them, and their line number comes
from `on input line 12`.

The preview is built **once when a document is opened**, then again after edits
stop (900 ms debounce) and on save — all behind **Compile automatically**. It is
deliberately *not* rebuilt when switching back to a tab: an unchanged preview is
already correct, and recompiling on every tab switch made flicking between files
feel sluggish. `Ctrl+Enter` always compiles on demand.

**Preview.** Pages are rendered with pdf.js into canvases, keeping each page's
size in PDF points, which is what turns a click into a SyncTeX query:
CSS pixels → PDF points → `synctex.reverse` → editor line. The pill, the zoom
menu and `Ctrl` + wheel all go through the same `setZoom` path, so the value,
the label and the stored setting never drift apart.

**SyncTeX.** `synctex.rs` parses the box records *and* the point records. That
matters: Tectonic emits only a handful of boxes per page but hundreds of point
records — one per word and kern — so reverse search prefers, in order:

1. a line-sized box containing the click (word hbox, then line hbox);
2. the nearest point record, preferring one on the same baseline, which is what
   actually makes clicks land on the right line;
3. the nearest box, so a click in the margin still goes somewhere sensible.

**Word-level jumps.** A double-click needs more than the line: pdf.js's text
layer gives the word itself and its printed neighbours, and the editor then has
to find *that* occurrence. Two rules make it reliable: matches must be whole
words (so `is` never matches inside `visual`), and when a word appears more than
once on the line, the occurrence whose neighbours match the printed ones wins.
Single-character words are selected like any other — `I` and `a` used to be
refused, which left the caret on the line but never on the word. If
the word is not on the SyncTeX line at all — a title or caption is typeset on
the `\maketitle`/`\caption` line — the nearest line containing it is used.

Those neighbours are compared *by side and by distance*, not as a bag of words
in a window: a paragraph is usually set as one long source line, so `out of 6 AI
tools` shares its surroundings with every other `AI` in the paragraph, and the
position ratio is measured on a printed line that has nothing to do with offsets
in that source line. The word immediately before and after the hit are what
actually differ — `6` before and nothing after, versus `generative` before and
`tool` after — so an exact neighbour on each side outweighs a remembered one,
and single characters count as neighbours for exactly that reason.

The marker's box is measured in two steps. First the word is measured in an
invisible DOM copy of the page's text: pdf.js builds one absolutely-positioned
span per text item, so a range over that span knows exactly which characters
are under the pointer — a text item is usually a whole line, and geometry from
its width alone cannot say where one word ends. The box is then taken from the
first and last *character* rects rather than from one range over the word,
because under WebKitGTK a range that starts mid-run reports its left edge a
space too early.

That copy is still only an approximation of the printing: pdf.js can web-font
the embedded fonts it understands, and for the Type1 Computer Modern subsets TeX
emits it falls back to a generic serif, whose advances differ from the PDF's by
up to ~4 pt across a line (the span's `scaleX` pins the line's ends, so the
error grows towards the middle). So the second step snaps the box to the ink:
the rendered canvas is read along the word's baseline band, runs of dark pixels
are grouped with a gap tolerance of about a fifth of an em, and the run that
overlaps the box most becomes the box. A guard refuses the swap when that run's
centre is more than half a word away, so a bad estimate can never make the
marker jump to the neighbouring word — which is the failure the old
width-splitting estimate showed as a box covering two words.

**Formulas.** Clicking anywhere in an equation selects the whole maths source
(`$…$`, `\[…\]`, or the `equation`/`align`/… environment), and the marker covers
the whole formula. Two things make that work:

- Font names are useless as a classifier — Tectonic writes synthetic names like
  `g_d1_f3` — so maths is recognised by *shape*: TeX sets each symbol of
  `E = mc^2` as its own item, so a formula is a run of short glyphs (≤ 3 chars)
  sharing one font, and it must contain at least one operator (`=`, `+`, `^`, …).
  A word is never short, so prose stops the run, and brackets do not count as
  operators or `[1]` would pass for maths.
- The run is grown across the line with a ~2.5 em gap tolerance, because TeX
  spaces operators far more loosely than letters. Its box takes the vertical
  extent of the glyphs it covers, capped to one line band: a superscript is
  enclosed, the lines above and below are not.

**Floats.** A click on a table cell, a caption or a picture resolves to the
innermost `figure` / `table` / `tabular` / `algorithm` / listing environment and
selects the whole thing. Pictures have no text layer at all, so the click
position itself is handed to SyncTeX; that is what makes a click on a bare image
work. Inside a float, a word is looked up within the float's own lines so a
short cell like `A` cannot match somewhere else in the document.

Boxes carry a depth as well as a height, so clicks on descenders (g, p, y) stay
inside their own line. When the record carries a column the caret is placed at
that column instead of the start of the line. Measured on the demo document, a
grid of clicks lands within ~6 pt vertically — about half a line.

**Grammar.** `latex_lint.rs` blanks LaTeX syntax character-for-character (so
offsets survive), runs Harper on the remaining prose, drops diagnostics that
touch masked regions, and converts character offsets to UTF-16 units for
CodeMirror.

Only prose is checked — LaTeX layout must never raise a squiggle. Three rules
keep Harper off the markup:

- Commands, their key arguments (`\cite`, `\label`, `\ref`, `\includegraphics`…),
  maths, comments and opaque environments (`verbatim`, `equation`, `align`…) are
  blanked, so they never reach the checker.
- A diagnostic whose span is *nothing but whitespace* is dropped. Table rows are
  indented four spaces and aligned with `&`, and Harper reads that indentation
  as "there are 4 spaces where there should be only one".
- `--` and `---` are blanked, because they are LaTeX's en and em dashes; Harper
  would otherwise ask to replace them with Unicode dashes. Spelling hits get a red wave underline and grammar rules an amber
one; both spell/grammar and math popovers are frosted glass (semi-transparent
fill over a blurred backdrop, hairline border, soft shadow), matching the find
island rather than the default grey CodeMirror tooltip. The check debounces
700 ms after the last keystroke.

**Personal dictionary.** Words the user adds are accepted as correct by the
linter (`lint_latex_with_words`), stored one per line in `dictionary.txt` under
the platform config directory (`~/.config/dev.suam.latexpad/dictionary.txt` on
Linux). Add a word with the `＋` on a spelling row, or from **Dictionary** in the
panel header; remove it with the `×` chip. Adding or removing re-runs the check
immediately.

**Threading.** Compilation and linting run on `spawn_blocking` threads; the UI
only receives finished results. Harper's dictionary is warmed on a background
thread at startup, so the first check is already fast.

**Editor.** CodeMirror 6 supplies the document, line numbers, search and undo.
Two details are deliberate:

- The selection is painted as a `cm-selectedText` text decoration instead of
  CodeMirror's `drawSelection()` layer, which painted nothing under WebKitGTK
  while also suppressing the native selection.
- `.cm-line` sets `line-height: 1.55` so the selection block and the line pitch
  agree; without it the highlight stopped short of the row.

The Find panel is an overlay rather than a strip: the editor does not shrink
when it opens, so the frosted island has real code behind it to blur.

**Window chrome.** The window is undecorated and transparent, with its own 34 px
title bar: drag to move, double-click to maximise, and Zed-style minimise /
maximise / close controls on the right. Eight invisible handles around the edge
resize the window, and the rounded corners drop while maximised.

Dragging waits for the pointer to move 3 px instead of starting on the press.
An interactive move hands the pointer to the window manager, and the second
press of a double-click then goes to *it* rather than the page — which is why a
`data-tauri-drag-region` title bar does nothing on double-click under GNOME.
The title bar therefore carries no drag-region attribute: the move, the 3 px
threshold and the double-click are all handled in one place, so the press the
maximise depends on is never taken away.

**Desktop theming.** A `desktop_theme` command reads GNOME's `font-name`,
`monospace-font-name`, `accent-color` and `color-scheme` from gsettings, so the
app always follows the session's fonts — themes change colour, not type. The
accent is only borrowed by the two default palettes; a named theme brings its
own, or it would stop looking like the theme it is named after.

**Settings** live under one versioned key (`latexpad.settings.v3`): layout,
theme, editor tabs, equation preview, auto-compile on save, tab completion,
font size, sidebar visibility, PDF zoom and PDF invert. Defaults are merged over
whatever was stored, so an older or truncated object still yields a complete
record.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace          # 10 tests: compiler, lint, project, synctex
cd tauri && pnpm exec tsc --noEmit
cd tauri && pnpm tauri build --debug --no-bundle
```

UI behaviour is checked with the dev hooks below rather than by driving the
pointer: each flag performs a real interaction (open a menu, jump to a line,
click in the PDF) and prints the result into the status bar.

## Dev hooks

Every probe drives the **real window on the real display**: for the length of
the run the app is on screen and takes the keyboard, so typing during a probe
lands in the probe's project (this happened — a sentence typed into a fixture
was saved into `main.tex`, which the checksum caught). Run them when nobody is
using the machine, or under `xvfb-run` if Xvfb is installed, and point them at a
scratch copy.

Every probe drives the running app, so it writes into the project it is given:
`uiprobe` edits and compiles, the drop step copies files in, and autosave is
proven by actually saving. Point them at a scratch copy — the fixtures under
`~/.hermes/cache/scratch` — never at a document you care about. `uiprobe` snapshots every open
document from disk before it starts and puts them all back at the end, reporting
what it had to fix in `cleanup`; the history snapshots it creates stay in
`.latexpad/`, and files it imports (the drop step) are left in place.

`LATEXPAD_DEBUG=flag,flag,…` makes the app exercise itself on startup. Every
flag is handled by `runDebugHarness()` in `src/main.ts`; unset in normal use.
Flags are matched as whole comma-separated items (`zoomprobe` does not trigger
`probe`), and probe output is written to the title bar as well as the status
bar, because a click overwrites the status bar.

| Flag | Does |
| --- | --- |
| `compile` | Compile and render on startup |
| `dark` / `light` | Force a theme |
| `theme:<id>` | Apply a palette by id (`theme:dracula`), for screenshots |
| `modal:themes` | Open the theme gallery |
| `themeprobe:<file>` | Apply all 12 choices, read the painted colours, click through the gallery; write the report to `<file>` |
| `compileprobe:<file>` | Compile a broken, a clean and a warning-only document; report the parsed problems, the panel rows, the row-jump, that a clean compile closes the panel the failure opened, that warnings do not reopen it, and the status readout |
| `jump:N` | Put the caret on line `N` |
| `menu:N` | Open the `N`-th top-level menu |
| `modal:settings\|symbols\|history\|words` | Open that dialog |
| `format:bold` | Exercise the wrap path behind Format ▸ Bold |
| `grammar` | Open the suggestions panel |
| `lintdemo` | Hover the first diagnostic and report whether the tooltip rendered |
| `mathdemo` | Open the KaTeX hover through CodeMirror's own hover path |
| `searchdemo` / `searchinfo` | Open Find / report its geometry and backdrop |
| `seldemo` | Select a word and report the painted highlight |
| `hittest` / `dragtest` | Round-trip `coordsAtPos` ↔ `posAtCoords`, then drag-select a word |
| `shifttest` | Check the editor height does not change when the caret moves |
| `split:R` | Set the editor pane to `R` of the width (0.15–0.85) |
| `twotabs` | Open the first three `.tex` files |
| `pdfzoom:P\|fit-width\|fit-height` | Set the zoom |
| `pdfinvert` | Invert the PDF colours |
| `pdfzoommenu` | Open the zoom menu (and reveal the pill) |
| `zoomfade` | Report pill geometry and whether it faded after the idle delay |
| `pdfinfo` | Report zoom mode, page count, canvas and pane widths |
| `hscroll` | Scroll to both ends and report the gutter on each side (must match) |
| `wheelzoom` | Send one `Ctrl` + wheel event and report the zoom change |
| `pdfclick:P:X:Y` | Click at a fraction of page `P` and report the line plus the SyncTeX round-trip error |
| `pdfprobe:P` | Grid of clicks on page `P`: distinct lines, median/max vertical error |
| `zoomprobe` | Zoom 100 %→150 % about a fixed point and report pivot drift and that the animation ran and settled |
| `wordprobe:P:X:Y` | Double-click at a fraction of page `P`, report the word found and what got selected in the editor |
| `wordscan:<word>` | Sweep the page for one word and report where the text layer finds it, with its printed neighbours |
| `wordfind:<word>:<file>` | Double-click every printed occurrence of a word through the app's handler and write, for each, its printed neighbours and the source it actually selected (bracketed) — the check for repeated words in one paragraph |
| `wordcase` | Matching checks for short words: `is` on its own line vs. `is` inside `visual` |
| `wordflash:P:X:Y` | Hold the word marker on screen (re-flashed) so a screenshot can judge it |
| `wordink:P:X:Y:<file>` | Double-click at a fraction of page `P`, then report the word, its box, the ink extent measured off the canvas, the difference between them (pt), which path answered, and whether the double-click actually selected that word in the editor |
| `mathprobe:P:X:Y` | Double-click a formula (`X` may be `*` to hunt along the row) and report the run, the selected source and the marker box |
| `mathscan` | Sweep the page for formula runs |
| `docscan` | Sweep a column and report, per row, what a double-click resolves to (word/maths/none and the enclosing float) |
| `textprobe` | Dump the geometry of the first text item (for calibrating word picks) |
| `switchprobe` | Open two documents, switch between them and report how many recompiles that caused |
| `tabprobe:<file>` | Open the completion list for a command, a math symbol, an environment and a reference; accept with a real Tab keydown; write the report to `<file>` |
| `perfprobe:<file>` | Time the completion source, the open path and Tab acceptance on a small and a 492 kB document; write the numbers to `<file>` |
| `completiondemo` | Leave the completion list open on a formula, for a screenshot |
| `stressprobe:<file>` | On a hostile project (322 files, a 3 MB document, a 5 000-entry `.bib`, a book that compiles to ~150 pages): time the tree, outline, search, palette build and query, opening the big file, a citation completion inside it, switching documents, the compile and `wordAt` on the rendered pages. Measured on this machine: tree 32 ms, outline 319 ms, search 727 ms (200 lines in 60 files), palette 78 ms for 1 057 entries, 3.1 M-character file open 352 ms, citation completion 96 ms for 5 000 keys, tab switch 52 ms, compile 4.0 s for a 167-page PDF |
| `paletteprobe:<file>` | Send the real `Ctrl+P`, record the blur and veil, then quiz a command, a symbol, a theme and a file; check `Tab`/`Shift+Tab` walk and wrap, that a `Tab` pressed inside the editor moves the palette instead of indenting, and that a press outside dismisses it |
| `uiprobe:<file>` | One run over find-in-PDF, save-PDF, the print guard, go-to-line through `Ctrl+G`, the comment toggle, recent projects, drag-and-drop import (a `.tex`, an image and a `.zip` with a `../escape.txt` entry), the table wizard, a log-line jump, the three word counts, the second editor, the preview and sidebar sides (both orders each), the rail toggle (clicking the active section closes the panel, clicking again reopens it, the hamburger is gone), a divider drag from the flipped side, dragging a tab to the end of the strip, the four context menus (tab, tree, keyboard navigation, cancelled native menu), menu-bar tracking (one dropdown while walking the bar, `→` to the next, none after Escape), folding (a chevron per environment and heading, the body leaving the DOM when closed, fold-all and unfold-all), the window's corners under the palette and a dialog (same radius as `#app`, square when maximised), the bottom strip keeping one panel at a time, the theme gallery (every palette painted, no "System"), instant surfaces and overscroll/scrollbar measurements, window geometry persistence, the main document (a chapter active, `main.tex` compiled, a saved `main` override honoured), a project zip export, the project settings dialog (themed card, engine list, saved values), the session round trip, a backwards selection, and that chrome is not selectable while the editor and log are |
| `modalprobe:<file>` | Close a dialog and open another in the same task (the File/View menu pattern), then dismiss by Escape: proves the first dialog's fade cannot blank the second and that a dismissed promise settles |
| `bootprobe:<file>` | Launch with **no folder argument** and report what the app opened 1.6 s later: the relaunch test for the session restore. Expected `{"root":"<project>","tabs":[…]}` |
| `parityprobe:<file>` | Open the outline, follow a heading, insert a figure (image from `parityimg:<path>`), replace through the panel, flip to the log tab and complete `\cite{` from `.bib` — one report per feature |
| `searchprobe:<query>:<file>` | Click the Search section, type the query as a real input event, then record the status, the grouped rows, the marked matches, the file and line a row opens, and the rail/panel state before and after |
| `probe` / `dump` | Report window, tab-strip and sidebar geometry |
| `wincheck` | Maximise, read the state, restore |
| `wintoggle:<file>` | Replay a title-bar double-click and then a drag through the real handlers, recording the window state after each (double-click maximises, drag must not) |

## Shipping

`pnpm tauri build` produces release bundles. Inspection is disabled in three
layers, because this is a webview app:

1. `"devtools": false` on the window, and no `devtools` cargo feature.
2. `withGlobalTauri: false`, so `window.__TAURI__` is never exposed.
3. A production-only guard that cancels `contextmenu` and the inspector
   shortcuts (F12, Ctrl+Shift+I/J/C). Dev builds keep all of it.

That stops casual inspection, not a determined one — `gdb` and the ELF are still
there. Nothing secret belongs in the frontend; compile, lint and file IO all run
in Rust.

## Limitations

- No WYSIWYM: math, citations and headings are shown as source.
- The grammar check debounces 700 ms.
- No collaboration and no live multi-cursor editing.
- Printing goes through the system PDF viewer; there is no in-app print dialog.
- Reverse search is only as good as the engine's SyncTeX output: documents that
  put a whole paragraph on one source line can only ever report that line.
