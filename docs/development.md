# Development

Architecture, the test suite and the headless probes. User-facing behaviour
lives in [features.md](features.md); this file is for people changing the code.

## Layout

```
Cargo.toml              workspace (core only)
crates/core/            no UI: compile, lint, SyncTeX, project files
  compiler.rs           engine discovery (Tectonic → latexmk) + process invocation
  latex_lint.rs         LaTeX masking + Harper, offsets converted to UTF-16
  synctex.rs            SyncTeX reader: boxes, point records, forward/reverse search
  project.rs            find/read/save .tex files
tauri/                  the app (self-contained Cargo project)
  src/main.ts           app state, documents, compile, lint, menus, wiring, and the
                        headless debug harness (`runDebugHarness`)
  src/editor.ts         CodeMirror 6 setup, jump/highlight, diagnostics, selection paint
  src/completions.ts    completion data and sources: commands, environments, keys, symbols
  src/pdf.ts            pdf.js rendering, animated zoom, invert, point mapping
  src/filepreview.ts    read-only images/PDFs opened in the editor pane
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

The pieces with no GUI dependency live in the core crate, where they can be
tested without a window:

| Module | What it decides |
| --- | --- |
| `project_settings.rs` | Load/save `.latexpad/project.json`, reject paths that escape the project, detect the main document |
| `export.rs` | What a project zip contains, and that two exports are identical |
| `compiler.rs` | The command line per engine, as a pure function, so the flags are tested without TeX installed |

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
cargo test --workspace          # 88 tests: compiler, lint, project, synctex, export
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
| `enterkey:<file>` | Press Ctrl+Enter in the editor and report whether it compiled (and did not insert a newline) |
| `previewprobe:<file>` | Click the first image, PDF and unknown file in the tree; report that the row was clicked, what the read-only pane rendered, and that a `.tex` brings the editor back |
| `open:<name>` | Open a project file by name on startup (for screenshots of the image/PDF preview) |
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

`pnpm tauri build` produces release bundles. The installer carries Tectonic as
a Tauri sidecar: `scripts/fetch-tectonic.sh linux` (or `windows`,
`macos-universal`) downloads the pinned build into
`tauri/src-tauri/binaries/`, which is git-ignored. The script verifies the
upstream SHA-256; the release workflow runs the same steps per runner. Debug
builds work without it and fall back to `PATH`.

Inspection is disabled in three
layers, because this is a webview app:

1. `"devtools": false` on the window, and no `devtools` cargo feature.
2. `withGlobalTauri: false`, so `window.__TAURI__` is never exposed.
3. A production-only guard that cancels `contextmenu` and the inspector
   shortcuts (F12, Ctrl+Shift+I/J/C). Dev builds keep all of it.

That stops casual inspection, not a determined one — `gdb` and the ELF are still
there. Nothing secret belongs in the frontend; compile, lint and file IO all run
in Rust.
