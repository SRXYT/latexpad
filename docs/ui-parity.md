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

Status: **17 have · 6 partial · 6 missing · 3 not applicable**. The three `n/a`
entries are DOM facts (selection suppression while dragging, CSS transitions,
overscroll); GPUI paints directly, so they have no equivalent to match.

## Missing

| probe | what the webview has | native build |
| --- | --- | --- |
| `contextMenu` | tab menu (6 items), tree-row menu (Open, Compile this file, Copy path, Reveal in Files), arrow keys, Escape | none |
| `dividerGrip` (with `pdfSide`) | a 3 px grip, 44 px tall, accent idle, red while dragging; dragging resizes and can flip the preview to the other side | 1 px static line, fixed right |
| `drop` | drag a `.tex`, an image or a zip onto the window to import it | none |
| `exportZip` | whole project as a zip | export PDF only |
| `onePanel` | spelling panel and problems panel are mutually exclusive, one at a time, each toggled by its status chip | problems are an inline strip; lint is a sidebar pane |
| `pdfFind` | find in the printed text layer, with match count and next/previous | no text layer: pages arrive as pixels |
| `projectSettings` | per-project main document, engine and arguments, in a themed dialog | none |
| `sidebarSide` | sidebar on the left or the right | always left |

## Partial

| probe | webview | native build |
| --- | --- | --- |
| `folding` | 4 markers, fold-all and unfold-all, themed placeholder | markers and `… N lines`, but no fold-all |
| `grammar` | 5 rows with rule kinds, a "5 suggestions" chip, jump to line | same diagnostics in a sidebar pane, chip says "Grammar 5" |
| `mainDocument` | detection plus a per-project override | detection only |
| `split` | second pane with its own document selector | second pane shows the same document |
| `table` | table wizard (rows, columns, caption) | `\begin{tabular}` skeleton |
| `windowCorners` | 10 px radius, square when maximised | palette and dialogs rounded, window square |

## Have

`autosave` · `backwardsSelection` · `chrome` · `cleanup` · `comment` · `compile` ·
`goToLine` · `logJump` · `menuTracking` · `print` · `railToggle` · `savePdf` ·
`session` · `themeGallery` · `themes` · `windowState` · `words`

- `logJump`: a problem row carries its `file:line` and jumps there, resolving a
  relative path against the project root the way Tectonic reports it.
- `menuTracking`: with a menu open, `←` and `→` walk the bar, one dropdown at a
  time, and Escape closes it.
- `session`: every remembered tab reopens, in order, with the saved document
  focused. The list is captured before `open_project`, because opening a project
  persists and persisting rewrites the list from a tab strip that is still empty.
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
