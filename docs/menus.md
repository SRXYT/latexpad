# Menus

Every menu item, and the few behaviours worth knowing about them.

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

## Resizing the window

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

## Find in the PDF

`Ctrl+F` with the preview focused — or View ▸ Find in PDF — opens a bar over the
page. Matching is over the printed text: pdf.js hands back one item per run, so
the page is rebuilt into lines (grouped by baseline, a space where the gap is a
word space) before searching, which is what lets `5.4 million` match across a
font change. Hits are drawn as boxes in PDF points, the current one in solid
accent, and `Enter`/`Shift+Enter` step with wraparound; `Esc` closes the bar
before it closes anything behind it. A 167-page book is read page by page, so
the count shows "…" while it works rather than a stale number.

## Saving and printing

**Save PDF as…** copies the file the engine wrote inside `.latexpad/` — no
base64 round-trip — and reports the size it wrote. **Print…** hands that same
file to the desktop's own viewer with `xdg-open`, which is the only printing
path that behaves the same on every desktop; the app says so in the status bar
rather than pretending to own the print dialog.

## Which side the preview sits on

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

## Reordering tabs

Drag a tab along the strip to move it: an accent edge marks where the drop will
land, the order lives in the open-document list (so it survives every repaint —
a save, a dirty dot, a new tab), and the click that ends a drag is swallowed so
reordering never also changes the active document. A plain click still selects.
The pointer gesture is used instead of HTML5 drag-and-drop because `draggable`
steals the tab's own click and gives no drop feedback in the webview; a press on
a tab also suppresses the webview's text selection, which used to paint a blue
highlight across the strip mid-drag.

## Two editors

View ▸ Split editor (`Ctrl+Shift+E`) opens a second pane holding **a different
document** — two views of one buffer would drift apart, since each pane has its
own undo history. The pane header lists every text file in the project, so the
second editor is also the reference reader. `Ctrl+S` saves whichever pane has
the focus, and the Format/Insert menus act on the focused pane (focus is
tracked on `focusin`, because opening a menu moves it to the menubar). Compiling
saves both dirty buffers first. Grammar checks follow the first pane's document.

## Autosave

View ▸ Autosave (or Settings) writes a buffer 1.2 s after typing stops and again
when the window loses focus. It never compiles: with compile-on-save also on,
every pause would run the engine, and the preview already compiles on edit.

## Recent projects

Opening a folder records it (newest first, eight entries, deduplicated) and File
▸ Open recent lists them with their full path and a per-row Remove. A path is
only remembered after the folder really loaded, so a deleted directory never
appears.

## Drag and drop

Dropping files on the window copies them into the project: images go to
`figures/`, `.tex`/`.bib`/`.sty`/`.cls` go to the root (a `.tex` is opened
afterwards), and a `.zip` is unpacked in place — Overleaf exports import this
way. The unpacker rejects absolute paths, `..` components and backslash
separators, caps the archive at 5 000 entries and 200 MiB, and skips symlink
entries, so a hostile archive cannot write outside the folder.

## Table wizard

Insert ▸ Table… asks for rows, columns, per-column alignment and the three
booktabs rules, shows the LaTeX live, and inserts it with the caption and label
inside a `table` float. It replaces the fixed 2×2 snippet, which is still what
you get with everything at its default.

## Jumps from the log

The raw log is no longer inert text: `error: main.tex:12: …` and the classic
`! …` / `l.12 …` pair are clickable and open that file at that line. A bare
`l.12` points into the document that was compiled, which is the only file it
can mean. Error banners are coloured; everything else stays selectable.

## Desktop feel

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

## Chrome is not selectable

Menus, the rail, the file tree, tabs, the status bar and the palette are
controls, not prose: `user-select: none` keeps a press-and-drag from painting a
text selection over them. The editor, the PDF text layer, the compile log and
dialog bodies stay selectable, because that is where text worth copying lives.