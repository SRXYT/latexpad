# UI parity with the webview build

The webview build can audit itself: `LATEXPAD_DEBUG=uiprobe:<file>` runs forty
checks against the real window and writes a JSON report. That report is the
contract this document measures the native frontend against.

Regenerate the contract (the debug binary loads `dist/`, so serve it first):

```sh
python3 -m http.server 1420 --directory tauri/dist &
LATEXPAD_DEBUG=uiprobe:/tmp/uiprobe.json \
  tauri/src-tauri/target/debug/latexpad /path/to/a/scratch/project
```

Status: **26 have · 2 partial · 3 missing · 3 not applicable**. The three `n/a`
entries are DOM facts (selection suppression while dragging, CSS transitions,
overscroll); GPUI paints directly, so they have no equivalent to match.

## Missing

| probe | what the webview has | native build |
| --- | --- | --- |
| `pdfFind` | find in the printed text layer, with match count and next/previous | no text layer: pages arrive as pixels |

## Partial

| probe | webview | native build |
| --- | --- | --- |
| `windowCorners` | 10 px radius, square when maximised | palette and dialogs rounded, window square |

## Have

`autosave` · `backwardsSelection` · `chrome` · `cleanup` · `comment` · `compile` ·
`contextMenu` · `dividerGrip` · `drop` · `exportZip` · `folding` · `goToLine` · `grammar` ·
`logJump` · `mainDocument` · `menuTracking` · `onePanel` · `print` · `projectSettings` · `railToggle` · `savePdf` ·
`session` · `sidebarSide` · `split` · `table` · `themeGallery` · `themes` · `windowState` · `words`

- `contextMenu`: tab menus (close, close others, copy path, reveal) and tree-row
  menus (open, compile this file, copy path, reveal in files), navigable with
  `↑`/`↓`, closed with Escape.
- `dividerGrip`: a grip on the divider, accent at rest and red while dragging;
  dragging resizes the preview and can flip it to the other side.
- `drop`: figures copy into `figures/`, sources beside the manuscript, archives
  unpack over the project through `core::archive` (entry names that climb out of
  the root are rejected), and a dropped `.tex` opens. Probe: `2 files added,
  1 skipped` for a mixed drop, `2 files unpacked` for an archive whose
  `sections/../evil.tex` entry was refused.
- `exportZip`: File ▸ Export project as .zip… asks for a name (seeded with the
  project's), then writes sources through `core::export`. A bare name lands
  *beside* the project: an archive inside the project would contain the previous
  archive on the second export. `unzip -t` clean, 2 files, 1 KiB for the demo.
- `folding`: markers, `… N lines`, fold-all and unfold-all.
- `onePanel`: the problems strip and the spelling pane are exclusive through
  `show_problems` / `open_lint_pane`, the two doors the chips use. Probe:
  `start=("Files", true) lint=("Lint", false) problems=("Files", true)`.
- `logJump`: a problem row carries its `file:line` and jumps there, resolving a
  relative path against the project root the way Tectonic reports it.
- `mainDocument`: detection, plus a project-sheet row that cycles the main
  document and writes it relative to the root. Probe: main.tex →
  `sections/discussion.tex` → back to main.tex.
- `menuTracking`: with a menu open, `←` and `→` walk the bar, one dropdown at a
  time, and Escape closes it.
- `session`: every remembered tab reopens, in order, with the saved document
  focused. The list is captured before `open_project`, because opening a project
  persists and persisting rewrites the list from a tab strip that is still empty.
- `split`: the second pane shows **another open document**, with its own scroll
  and no caret — two views of one buffer is a diff tool, not an editor. Verified
  with `main.tex` left and `discussion.tex` right.
- `table`: a wizard for columns, rows, caption and label with a live source
  preview, ported from the webview's `ui/tablewizard.ts` so both frontends build
  the same LaTeX (byte-for-byte 3x3 in the tests). Verified on screen: steppers,
  two fields, the hint line and a 13-line preview.
- `windowState`: size is saved whenever it changes and restored on launch
  (verified 1100x720 in, 1000x700 out). Position is not saved yet.
- `words`: a sheet with selection, section and whole document, where "section"
  runs from its heading to the next heading of the same or a higher level.

## Not applicable

`dragSelection`, `nativeFeel`, `recentStyle`.

## Two notes on the webview's own report

- `steps` fails inside the webview probe: `only 2 tabs` while asserting tab
  order. That is a real finding about the webview build, not about this one.
- `themeContrast` flags `solarized-light` and `solarized-dark`: their accent sits
  at 3.7:1 against the panel. Both frontends share the palettes, so both inherit
  it — it is a palette decision, not a layout one.
