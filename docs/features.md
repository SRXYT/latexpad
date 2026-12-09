# Features

What latexpad does, screen by screen. For installation and a one-paragraph
summary, see the [README](../README.md).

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
  a word jump. See [How it works](development.md#how-it-works) for the mapping rules.

## Other files in the editor

The tree lists every file in the folder, so clicking a figure or a PDF does the
expected thing instead of trying to edit it as text:

- **Images** (`.png`, `.jpg`, `.gif`, `.webp`, `.svg`, `.bmp`, `.avif`) open
  read-only in the editor pane, fitted to its width. They are tabs like any
  other document: close with the tab's ×, `Ctrl+W`, or the tab menu.
- **PDFs** render page by page with pdf.js in the same pane, at the pane's
  width, and re-render when the divider or window is resized. This is a reader,
  not the compiled preview: no SyncTeX, no zoom pill, no find bar — those
  belong to the document the engine wrote.
- **Other binary files** get a small card with the type, size and an **Open with
  the system app** button (`.blg`, `.bcf`, a stray archive, …).

Text files — `.tex`, `.bib`, `.sty`, `.cls`, `.txt`, `.md`, `.csv`, `.json`, and
the log/aux family — still open in CodeMirror; the switch is by extension, so a
`.log` is editable while a `.pdf` is not. Nothing about a preview is saved, and
`Ctrl+S` on one is a no-op rather than an empty file. Files over 64 MiB are
refused with their size in the status bar, since the bytes travel to the webview
as base64.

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
| Solarized Light · Solarized Dark | Ethan Schoonover's light/dark pair |
| GitHub Light · Gruvbox Light | Two light palettes, the second with the classic red accent |

There is no "follow the desktop" entry: a theme is a choice the user made, and
one that silently repaints itself is a theme the user cannot reason about. An
id that no longer exists — an old `system` choice, a palette that was dropped —
falls back to the first theme rather than leaving the window unpainted.

Contrast is measured, not assumed: `uiprobe` computes WCAG ratios from the
tokens for every theme and the five added above all clear AA for body text and
for text on the accent (Solarized's light and dark palettes sit at 3.7:1 on the
accent by design, which is why they are reported rather than "fixed").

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
