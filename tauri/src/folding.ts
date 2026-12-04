/**
 * Folding for LaTeX.
 *
 * `stex` is a stream mode, so CodeMirror has no syntax tree to derive folds
 * from and its indentation-based default would fold on tabs this document never
 * uses. The two rules here match how a LaTeX source is actually written:
 *
 *   - environments: `\begin{name}` through the matching `\end{name}`, counting
 *     nested environments of the same name so a figure inside a figure folds
 *     correctly rather than at the first `\end{figure}`;
 *   - headings: a `\section` (or part/chapter/…) through the line before the
 *     next heading of the same or a higher level, so a section collapses to its
 *     title and a chapter swallows its sections, which is the shape people
 *     expect when they fold a long document.
 *
 * Every scan is bounded (`MAX_SCAN_LINES`): the fold service runs for each line
 * the gutter asks about, and an unbounded scan on a 3 MB document would run
 * hundreds of full walks while scrolling. A range longer than the bound is left
 * unfoldable rather than slow.
 */
import { type EditorState, type Extension } from "@codemirror/state";
import {
  codeFolding,
  foldGutter,
  foldKeymap,
  foldService,
} from "@codemirror/language";
import { keymap } from "@codemirror/view";

/** Lines scanned past the fold's first line before giving up. */
const MAX_SCAN_LINES = 5000;

/** Sectioning commands, outermost first: a lower index is a higher level. */
const LEVELS = [
  "part",
  "chapter",
  "section",
  "subsection",
  "subsubsection",
  "paragraph",
  "subparagraph",
];

const HEADING = new RegExp(`^\\s*\\\\(${LEVELS.join("|")})\\*?\\s*(\\[|\\{|$)`);

/** Escape a name for use inside a RegExp (environment names are user text). */
function literal(name: string): string {
  return name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** How many times `pattern` matches in `text`. */
function count(text: string, pattern: RegExp): number {
  const global = new RegExp(pattern.source, "g");
  let hits = 0;
  while (global.exec(text) !== null) hits += 1;
  return hits;
}

export function latexFoldService(
  state: EditorState,
  lineStart: number,
  _lineEnd: number,
): { from: number; to: number } | null {
  const doc = state.doc;
  const line = doc.lineAt(lineStart);
  const text = line.text;
  const stop = Math.min(doc.lines, line.number + MAX_SCAN_LINES);

  // --- environments -------------------------------------------------------
  const begin = /\\begin\s*\{([^}]*)\}/.exec(text);
  if (begin) {
    const name = begin[1].trim();
    if (name) {
      const open = new RegExp(`\\\\begin\\s*\\{${literal(name)}\\}`);
      const close = new RegExp(`\\\\end\\s*\\{${literal(name)}\\}`);
      let depth = 0;
      for (let number = line.number; number <= stop; number += 1) {
        const current = doc.line(number);
        depth += count(current.text, open);
        depth -= count(current.text, close);
        if (number > line.number && depth <= 0) {
          return { from: line.to, to: current.to };
        }
      }
      // Unclosed within the scan window: one-line environments and runaway
      // input both end up here, and neither is worth a fold marker.
      return null;
    }
  }

  // --- headings -----------------------------------------------------------
  const heading = HEADING.exec(text);
  if (heading) {
    const level = LEVELS.indexOf(heading[1]);
    for (let number = line.number + 1; number <= stop; number += 1) {
      const next = HEADING.exec(doc.line(number).text);
      if (!next) continue;
      if (LEVELS.indexOf(next[1]) > level) continue;
      const last = doc.line(number - 1);
      return last.number > line.number ? { from: line.to, to: last.to } : null;
    }
    if (stop === doc.lines) {
      return { from: line.to, to: doc.line(doc.lines).to };
    }
  }

  return null;
}

/**
 * Folding as one extension: the service above, a fold gutter beside the line
 * numbers, the `⋯` placeholder for a closed range, and CodeMirror's bindings
 * (`Ctrl-Shift-[` fold, `Ctrl-Shift-]` unfold, `Ctrl-Alt-[` fold all).
 */
export function latexFolding(): Extension {
  return [
    foldService.of(latexFoldService),
    // `openText`/`closedText` are plain glyphs: the gutter is 14px wide so a
    // caret-shaped chevron is the only thing that fits beside the line number.
    foldGutter({ openText: "▾", closedText: "▸" }),
    codeFolding({ placeholderText: "⋯" }),
    keymap.of(foldKeymap),
  ];
}
