# latexpad

A local LaTeX editor: open a folder, write, compile in about a second, read the
PDF beside the source, and jump between page and line in both directions. No
account, no queue, no upload.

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

## What it does

- **The page beside the text.** Compiles with the Tectonic engine the installer
  ships with — or your own Tectonic / latexmk — and the PDF sits in the
  right-hand pane, rebuilding shortly after you stop typing.
- **Both directions.** `Ctrl+L` scrolls the PDF to the cursor line; double-click
  a word in the PDF and the editor selects that exact word.
- **Spelling and grammar that skip LaTeX.** Checked on the machine; commands,
  maths, comments and table markup never reach the checker.
- **Images and PDFs** open read-only in the editor pane.
- **Project tools:** search and replace, outline, citations from `.bib`, table
  builder, version history, and export/import for Overleaf and arXiv.
- **Sixteen themes**, remembered window geometry, session restore.
- Linux, macOS and Windows.

## Requirements

| | Needs |
| --- | --- |
| Build | Rust 1.88+, Node 20+ and `pnpm` |
| Runtime (Linux) | `webkit2gtk-4.1`, `librsvg2`, `libayatana-appindicator3` |
| LaTeX, installers | Nothing: Tectonic is bundled |
| LaTeX, development | **Tectonic** (recommended) or `latexmk` on `PATH`, or run `scripts/fetch-tectonic.sh` |

Engine lookup order: `LATEXPAD_TECTONIC` / `LATEXPAD_LATEXMK` env var → bundled
Tectonic → `PATH` → common install locations. The status bar shows what was
found.

## Run

```sh
cd tauri
pnpm install
pnpm tauri dev                       # hot-reloading dev build
pnpm tauri build --debug --no-bundle # debug binary, no installer
./src-tauri/target/debug/latexpad ~/papers/thesis
```

`pnpm tauri build` produces release bundles in `target/release/bundle/` (deb,
rpm, AppImage, pacman). Those bundles carry a Tectonic sidecar, so fetch it
first: `scripts/fetch-tectonic.sh linux` (or `windows` / `macos-universal`).
Without it the bundler reports the missing file; `tauri dev` and debug builds
fall back to the engine on `PATH`. See
[Shipping](docs/development.md#shipping) for what those builds disable.

The app takes an optional folder argument; without one it opens an empty
workspace with **Open folder** in the File menu.

## Documentation

| Document | Contents |
| --- | --- |
| [Features](docs/features.md) | The PDF pane, SyncTeX jumps, grammar, themes, main document, export, session |
| [Menus](docs/menus.md) | Every menu item and its behaviour |
| [Shortcuts](docs/shortcuts.md) | Keyboard reference |
| [Development](docs/development.md) | Layout, architecture, tests, probes, release builds |

A native GPUI shell lives in its own repository,
[**latexpad-gpui**](https://github.com/SRXYT/latexpad-gpui): same core, no
webview. The two are developed separately so neither can break the other.

## Status

latexpad is pre-1.0. The core is tested; the interface may still change.

- No WYSIWYM: maths, citations and headings are shown as source.
- No collaboration or live multi-cursor editing.
- Printing goes through the system PDF viewer.
- One main document per project; chapters compile through their parent.
- Grammar checking debounces 700 ms.

## Support

If latexpad saves you an afternoon, you can
[buy me a Ko-fi](https://ko-fi.com/srxyt) or
[sponsor me on GitHub](https://github.com/sponsors/SRXYT). Nothing in the app is
gated behind either.

## License

GPLv3 — see [LICENSE](LICENSE).

Copyright (C) 2026 SRXYT. This program is free software: you can redistribute it
and/or modify it under the terms of the GNU General Public License as published
by the Free Software Foundation, version 3.
