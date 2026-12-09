/**
 * CodeMirror 6 editor for `.tex` files.
 *
 * CodeMirror supplies the document model, gutters, line numbers, scrolling to a
 * line and search, so this file is mostly configuration plus the few
 * decorations this app needs (jump highlight, diagnostics, selection paint).
 */
import { Compartment, EditorState, StateEffect, StateField, Transaction } from "@codemirror/state";
import type { ViewUpdate } from "@codemirror/view";
import katex from "katex";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  dropCursor,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  hoverTooltip,
  activateHover,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentLess,
  indentMore,
  indentWithTab,
  redo,
  selectAll as selectAllCommand,
  undo,
} from "@codemirror/commands";
import {
  HighlightStyle,
  StreamLanguage,
  bracketMatching,
  foldAll as foldAllCommand,
  foldCode,
  foldedRanges,
  syntaxHighlighting,
  unfoldAll as unfoldAllCommand,
} from "@codemirror/language";
import { openSearchPanel, searchKeymap } from "@codemirror/search";
import {
  acceptCompletion,
  autocompletion,
  completionStatus,
  currentCompletions,
  selectedCompletion,
  startCompletion as openCompletions,
} from "@codemirror/autocomplete";
import { stex } from "@codemirror/legacy-modes/mode/stex";
import { setDiagnostics, type Action } from "@codemirror/lint";
import { tags as t } from "@lezer/highlight";

import type { Diagnostic } from "./api";
import { latexCompletionSource } from "./completions";
import { latexFolding } from "./folding";
import type { SyntaxColors } from "./themes";
import { FALLBACK_SYNTAX } from "./themes";

/** Callbacks the shell wires to its own state. */
export interface EditorHooks {
  onChange: () => void;
  onCursor: (line: number) => void;
  onCompile: () => void;
  onSave: () => void;
  /** Called from the tooltip's "Add to dictionary" action. */
  onAddWord: (word: string) => void;
}

/**
 * A selection as an ordered span.
 *
 * A range keeps the direction the user dragged in (`anchor` 42, `head` 0 for a
 * right-to-left sweep). `from`/`to` mirror that order in this version of
 * CodeMirror, so slicing or dispatching with them as-is produces reversed
 * ranges — `insert` over a backwards selection threw "Invalid change range".
 */
function ordered(range: { anchor: number; head: number }): { from: number; to: number } {
  return range.anchor <= range.head
    ? { from: range.anchor, to: range.head }
    : { from: range.head, to: range.anchor };
}

/** Effect that paints one line with the "jump target" background. */
const setLineHighlight = StateEffect.define<number | null>();

/**
 * Paints the current selection with a decoration instead of relying on the
 * browser's own selection rendering (and instead of CodeMirror's
 * `drawSelection`, whose layer never got a background under WebKitGTK here).
 */
const selectionDecorations = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;

    constructor(view: EditorView) {
      this.decorations = buildSelection(view);
    }

    update(update: ViewUpdate) {
      if (update.selectionSet || update.docChanged || update.viewportChanged) {
        this.decorations = buildSelection(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

/**
 * Paint the user's selection ourselves.
 *
 * CodeMirror's own selection layer renders nothing under WebKitGTK (and
 * suppresses the native selection while doing it), so each range becomes a
 * `cm-selectedText` mark with a background that matches the line box.
 */
function buildSelection(view: EditorView): DecorationSet {
  const ranges = view.state.selection.ranges.filter((range) => !range.empty);
  if (ranges.length === 0) return Decoration.none;
  return Decoration.set(
    ranges.map((range) => Decoration.mark({ class: "cm-selectedText" }).range(range.from, range.to)),
    true,
  );
}

const lineHighlightField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(decorations, tr) {
    // Keep existing decorations in sync with edits, then apply a new target.
    let next = decorations.map(tr.changes);
    for (const effect of tr.effects) {
      if (!effect.is(setLineHighlight)) continue;
      if (effect.value === null) {
        next = Decoration.none;
        continue;
      }
      const line = tr.state.doc.line(clamp(effect.value, 1, tr.state.doc.lines));
      next = Decoration.set([
        Decoration.line({ class: "HighlightedSourceLine" }).range(line.from),
      ]);
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

/**
 * LaTeX token colours for one theme.
 *
 * The chrome colours arrive as CSS variables, but CodeMirror's highlight style
 * is built in JS, so each theme hands over its own syntax palette. `stex` only
 * emits this handful of tags.
 */
function highlightFor(syntax: SyntaxColors): HighlightStyle {
  return HighlightStyle.define([
    { tag: t.keyword, color: syntax.keyword },
    { tag: t.comment, color: syntax.comment, fontStyle: "italic" },
    { tag: t.string, color: syntax.string },
    { tag: t.typeName, color: syntax.typeName },
    { tag: t.atom, color: syntax.atom },
    { tag: t.number, color: syntax.number },
    { tag: t.meta, color: syntax.meta },
  ]);
}

/** What the shell hands over when the palette changes. */
export interface EditorTheme {
  dark: boolean;
  syntax: SyntaxColors;
}

const lightTheme = EditorView.theme(
  {
    "&": { backgroundColor: "var(--bg)", color: "var(--text)" },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "var(--selection) !important",
    },
    ".cm-activeLine": { backgroundColor: "var(--panel-2)" },
    ".cm-activeLineGutter": { backgroundColor: "var(--panel-2)" },
    ".cm-gutters": {
      backgroundColor: "var(--panel)",
      color: "var(--muted)",
      borderRight: "1px solid var(--border)",
    },
  },
  { dark: false },
);

const darkTheme = EditorView.theme(
  {
    "&": { backgroundColor: "var(--bg)", color: "var(--text)" },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      backgroundColor: "var(--selection) !important",
    },
    ".cm-activeLine": { backgroundColor: "var(--panel-2)" },
    ".cm-activeLineGutter": { backgroundColor: "var(--panel-2)" },
    ".cm-gutters": {
      backgroundColor: "var(--panel)",
      color: "var(--muted)",
      borderRight: "1px solid var(--border)",
    },
  },
  { dark: true },
);

export interface Editor {
  view: EditorView;
  setText: (text: string) => void;
  getText: () => string;
  /** Fold every environment and heading; returns how many ranges are closed. */
  foldAll: () => number;
  unfoldAll: () => number;
  /** Fold the range starting on `line` (1-based); false when there is none. */
  foldAtLine: (line: number) => boolean;
  foldedCount: () => number;
  /** Move the caret to `line` (1-based), highlight it, and scroll to it. */
  jumpToLine: (line: number, anchor?: number) => void;
  /** Same, but `column` is 1-based within the line (SyncTeX reverse hits). */
  jumpToLineColumn: (line: number, column?: number) => void;
  /**
   * Select `length` characters starting at a 1-based column of `line`.
   * Used by project search, where the hit is a specific range rather than a
   * word to look up.
   */
  selectInLine: (line: number, column: number, length: number) => void;
  /**
   * Select `word` starting from `line` (1-based). `ratio` is where the word sat
   * across its printed line, used to choose between repeated words.
   *
   * When the line itself does not contain the word — a title or caption is
   * typeset on the line holding `\maketitle` or `\caption` — the nearest line
   * that does contain it wins. Resolves with the line actually used.
   */
  selectWordInLine: (
    line: number,
    word: string,
    ratio?: number,
    context?: string[],
    range?: { fromLine: number; toLine: number },
    /** Printed neighbours, split by side and nearest-first. */
    sides?: { before: string[]; after: string[] },
  ) => { line: number; selected: boolean };
  /**
   * Select the maths expression nearest `line`: `$…$`, `$$…$$`, `\(…\)`,
   * `\[…\]` or an `equation`/`align`/… environment. Resolves with the line the
   * selection starts on.
   */
  selectMathSpan: (line: number) => { line: number; selected: boolean };
  /**
   * The innermost float-ish environment (figure, table, tabular, algorithm, …)
   * containing `line`, if any. Used so a click on a picture or a table cell lands
   * on the whole float instead of a stray word.
   */
  enclosingFloat: (line: number) => {
    name: string;
    from: number;
    to: number;
    fromLine: number;
    toLine: number;
  } | null;
  /** Select a whole environment (by its start line). */
  selectEnvironment: (line: number) => { line: number; selected: boolean; name: string | null };
  /** Replace the squiggles shown in the editor and its gutter. */
  showDiagnostics: (diagnostics: Diagnostic[]) => void;
  /** Remove the yellow "jumped here" line, if any. */
  clearHighlight: () => void;
  /** Repaint for `theme`: chrome colours are CSS, syntax colours are rebuilt here. */
  setTheme: (theme: EditorTheme) => void;
  focus: () => void;
  // --- editing primitives used by the menus ---
  undo: () => void;
  redo: () => void;
  selectAll: () => void;
  openSearch: () => void;
  /** Text currently selected (empty string when there is no selection). */
  selectionText: () => string;
  /** Insert text at the caret, replacing the selection and selecting `select`. */
  insert: (text: string, select?: string) => void;
  /** Wrap the selection (or the caret) with `before` / `after`. */
  wrap: (before: string, after: string, placeholder: string) => void;
  /** Toggle a line prefix (used by list formatting). */
  prefixLines: (prefix: string) => void;
  /**
   * Comment or uncomment every line the selection touches (Ctrl+/).
   *
   * The direction is decided from all of them, not per line: a mixed selection
   * is commented as a block, then uncommented as a block, which is what the
   * keyboard shortcut promises. Blank lines are left alone.
   */
  toggleComments: () => void;
  indent: (direction: "in" | "out") => void;
  /** Enable/disable the Tab completion list. */
  setAutocomplete: (enabled: boolean) => void;
  /** Open the completion list at the caret (Ctrl+Space, and the dev probe). */
  startCompletions: () => void;
  /** Accept the highlighted completion, as Tab/Enter would. */
  acceptCompletion: () => boolean;
  /** What the list currently offers — used by the headless check. */
  completionSnapshot: () => {
    status: "active" | "pending" | "inactive";
    selected: string | null;
    options: string[];
    details: string[];
  };
  /** KaTeX source of the math expression under the caret, if any. */
  mathAtCursor: () => string | null;
  /** Enable/disable the KaTeX tooltip shown when hovering math. */
  setMathHover: (enabled: boolean) => void;
  /** Open the math tooltip at `pos` (used by the headless check). */
  showMathTooltipAt: (pos: number) => boolean;
  /** Open every hover popover available at `pos` (lint in particular). */
  showHoverAt: (pos: number) => void;
}

/** Environments whose content is drawn as a picture or a grid, not prose. */
const FLOAT_ENVIRONMENTS = new Set([
  "figure",
  "figure*",
  "subfigure",
  "wrapfigure",
  "table",
  "table*",
  "longtable",
  "tabular",
  "tabular*",
  "tabularx",
  "algorithm",
  "algorithmic",
  "lstlisting",
  "minted",
]);

/** Keep a document offset inside `[min, max]`; both bounds are inclusive. */
function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * Finds the LaTeX math span containing `pos` on its line.
 * Shared by the caret query and the hover tooltip so both agree on what counts
 * as math (`$…$`, `$$…$$`, `\(…\)`, `\[…\]`, and `equation` environments).
 */
function findMathAt(
  state: EditorState,
  pos: number,
): { latex: string; from: number; to: number } | null {
  const line = state.doc.lineAt(pos);
  const column = pos - line.from;
  const patterns: RegExp[] = [
    /\$\$([^$]+)\$\$/g,
    /\$([^$\n]+)\$/g,
    /\\\((.+?)\\\)/g,
    /\\\[(.+?)\\\]/g,
    /\\begin\{equation\}([\s\S]*?)\\end\{equation\}/g,
  ];
  for (const pattern of patterns) {
    for (const match of line.text.matchAll(pattern)) {
      const start = match.index ?? 0;
      const end = start + match[0].length;
      if (column >= start && column <= end) {
        return { latex: (match[1] ?? "").trim(), from: line.from + start, to: line.from + end };
      }
    }
  }
  return null;
}

/** The hover tooltip: a KaTeX rendering of whatever math the pointer is over. */
const mathTooltip = hoverTooltip(
  (view, pos) => {
    const found = findMathAt(view.state, pos);
    if (!found || !found.latex) return null;
    return {
      pos: found.from,
      end: found.to,
      above: true,
      create() {
        const dom = document.createElement("div");
        dom.className = "math-tooltip";
        try {
          dom.innerHTML = katex.renderToString(found.latex, {
            throwOnError: false,
            displayMode: false,
          });
        } catch {
          dom.textContent = found.latex;
        }
        return { dom };
      },
    };
  },
  { hoverTime: 220 },
);

/**
 * Build the editor instance: extensions, keymap, hooks into the app, and the
 * handle the rest of the UI drives.
 */
/**
 * Comment or uncomment every line the selection touches.
 *
 * The direction is decided from all of them, not per line: a mixed selection is
 * commented as a block, then uncommented as a block, which is what the
 * keyboard shortcut promises. Blank lines are left alone.
 */
function toggleComments(view: EditorView): void {
  const lines = new Set<number>();
  for (const range of view.state.selection.ranges) {
    const first = view.state.doc.lineAt(range.from).number;
    const last = view.state.doc.lineAt(range.to).number;
    for (let number = first; number <= last; number += 1) lines.add(number);
  }

  let uncomment = true;
  for (const number of lines) {
    const text = view.state.doc.line(number).text;
    if (!text.trim()) continue;
    if (!/^\s*%/.test(text)) uncomment = false;
  }

  const changes: { from: number; to: number; insert: string }[] = [];
  for (const number of [...lines].sort((a, b) => a - b)) {
    const line = view.state.doc.line(number);
    if (!line.text.trim()) continue;
    if (uncomment) {
      // Drop the marker and the single space we add, so `% text` and
      // `%text` both come back as the original line.
      const match = /^(\s*)% ?/.exec(line.text);
      if (!match) continue;
      changes.push({
        from: line.from + match[1].length,
        to: line.from + match[0].length,
        insert: "",
      });
    } else {
      const indent = /^\s*/.exec(line.text)?.[0].length ?? 0;
      changes.push({ from: line.from + indent, to: line.from + indent, insert: "% " });
    }
  }
  if (!changes.length) return;
  view.dispatch({ changes });
  view.focus();
}

export function createEditor(parent: HTMLElement, hooks: EditorHooks): Editor {
  const themeCompartment = new Compartment();
  const syntaxCompartment = new Compartment();
  const mathHoverCompartment = new Compartment();
  const completionCompartment = new Compartment();
  const mathHover = mathTooltip;

  /**
   * Tab completes, and falls through to indentation when the list is closed:
   * `acceptCompletion` returns false when there is nothing to accept, so the
   * `indentWithTab` binding further down still runs. Enter and Escape keep
   * CodeMirror's own behaviour from `completionKeymap`.
   */
  const completion = {
    keymap: keymap.of([{ key: "Tab", run: acceptCompletion }]),
    list: autocompletion({
      override: [latexCompletionSource],
      activateOnTyping: true,
      icons: false,
      closeOnBlur: true,
      // The source answers in well under a millisecond, so the stock 100 ms
      // typing debounce is pure waiting: the list is there before the next
      // keystroke lands.
      activateOnTypingDelay: 40,
      // Stock 75 ms refuses Tab right after the list appears, which reads as
      // "Tab is broken". A human's next keypress is 60 ms+, so 25 ms still
      // filters out key repeat and same-burst acceptance.
      interactionDelay: 25,
      // The list is 100+ entries on a bare `\a`; rendering more costs nothing
      // visible and keeps the scrollbar honest.
      maxRenderedOptions: 40,
      // Symbol rows get their own class so the glyph column can be styled
      // differently from a command's description (see `.cm-symbol-option`).
      optionClass: (completion) => (completion.type === "constant" ? "cm-symbol-option" : ""),
    }),
  };

  const updateListener = EditorView.updateListener.of((update) => {
    if (update.docChanged) hooks.onChange();
    if (update.docChanged || update.selectionSet) {
      const head = update.state.selection.main.head;
      hooks.onCursor(update.state.doc.lineAt(head).number);
    }
  });

  // Toolbar-level shortcuts. Returning true consumes the key, so Ctrl+Enter
  // never also inserts a newline.
  const appKeymap = keymap.of([
    {
      key: "Mod-Enter",
      preventDefault: true,
      run: () => {
        hooks.onCompile();
        return true;
      },
    },
    {
      key: "Mod-s",
      preventDefault: true,
      run: () => {
        hooks.onSave();
        return true;
      },
    },
    {
      // Comment is per-view, like every other editing primitive: the pane with
      // the caret is the one that changes.
      key: "Mod-/",
      preventDefault: true,
      run: () => {
        toggleComments(view);
        return true;
      },
    },
  ]);

  const state = EditorState.create({
    doc: "",
    extensions: [
      lineNumbers(),
      highlightActiveLineGutter(),
      latexFolding(),
      highlightSpecialChars(),
      history(),
      // Native browser selection on purpose: CodeMirror's own drawSelection
      // layer paints nothing under WebKitGTK here (the layer element exists but
      // never gets a background), and it suppresses the native selection, so
      // dragging over text appeared to do nothing.
      dropCursor(),
      highlightActiveLine(),
      bracketMatching(),
      EditorState.allowMultipleSelections.of(true),
      StreamLanguage.define(stex),
      syntaxCompartment.of(syntaxHighlighting(highlightFor(FALLBACK_SYNTAX))),
      lineHighlightField,
      selectionDecorations,
      // Before the keymap holding `indentWithTab`: keymaps are tried in
      // precedence order, so Tab must reach `acceptCompletion` first.
      completion.keymap,
      // The app's own bindings come first: `defaultKeymap` binds Mod-Enter to
      // insertBlankLine, and a later binding never gets a turn. Put `appKeymap`
      // after the stock map and Ctrl+Enter inserts a newline instead of
      // compiling, which is exactly what it did.
      appKeymap,
      keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
      completionCompartment.of(completion.list),
      themeCompartment.of(lightTheme),
      // Disabled until main.ts applies the user's "Equation preview" setting.
      mathHoverCompartment.of([]),
      updateListener,
      EditorView.lineWrapping,
    ],
  });

  const view = new EditorView({ state, parent });

  // Tracked explicitly: the field always returns a DecorationSet (possibly
  // empty), so dispatching on every mousedown would disturb the drag gesture.
  let highlightActive = false;

  /** Drop the yellow "jumped here" line; called on any real edit or click. */
  const clearHighlight = () => {
    if (!highlightActive) return;
    highlightActive = false;
    view.dispatch({ effects: setLineHighlight.of(null) });
  };

  // The highlight is a navigation aid, not a persistent mark: the moment the
  // user clicks into the text it should look normal again.
  view.dom.addEventListener("mousedown", clearHighlight);

  return {
    view,
    setText(text: string) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: text },
        // Start at the top of the new document. Leaving the selection to be
        // mapped through a whole-document replacement produced a backwards
        // range (anchor at the end, head at 0) whenever the previous document
        // was longer than the new one.
        selection: { anchor: 0 },
        effects: setLineHighlight.of(null),
        // Swapping documents is not an edit: with the change in history, one
        // Ctrl+Z after a tab switch restored the *previous* file's text into
        // this buffer. Each document keeps its own undo stack.
        annotations: Transaction.addToHistory.of(false),
      });
    },
    getText: () => view.state.doc.toString(),
    /**
     * Fold every range the service reports, and return how many are folded.
     * `foldedRanges` is a state field, so this is the count the editor itself
     * will render — not a number this file keeps in parallel.
     */
    foldAll() {
      foldAllCommand(view);
      return foldedRanges(view.state).size;
    },
    unfoldAll() {
      unfoldAllCommand(view);
      return foldedRanges(view.state).size;
    },
    /** Fold or unfold the range that starts on `line` (1-based). */
    foldAtLine(line: number) {
      const target = view.state.doc.line(clamp(line, 1, view.state.doc.lines));
      view.dispatch({ selection: { anchor: target.from } });
      const before = foldedRanges(view.state).size;
      foldCode(view);
      return foldedRanges(view.state).size > before;
    },
    foldedCount: () => foldedRanges(view.state).size,
    jumpToLine(line: number, anchor?: number) {
      const doc = view.state.doc;
      const target = doc.line(clamp(line, 1, doc.lines));
      const pos = anchor !== undefined && anchor >= target.from && anchor <= target.to
        ? anchor
        : target.from;
      highlightActive = true;
      view.dispatch({
        selection: { anchor: pos },
        effects: [
          setLineHighlight.of(target.number),
          EditorView.scrollIntoView(target.from, { y: "start", yMargin: 12 }),
        ],
      });
      view.focus();
    },
    selectInLine(line, column, length) {
      const doc = view.state.doc;
      const target = doc.line(clamp(line, 1, doc.lines));
      const from = target.from + Math.min(Math.max(0, column - 1), target.length);
      const to = Math.min(target.to, from + Math.max(1, length));
      highlightActive = true;
      view.dispatch({
        selection: { anchor: from, head: to },
        effects: [
          setLineHighlight.of(target.number),
          EditorView.scrollIntoView(from, { y: "center", yMargin: 60 }),
        ],
      });
      view.focus();
    },
    jumpToLineColumn(line, column) {
      const doc = view.state.doc;
      const target = doc.line(clamp(line, 1, doc.lines));
      const offset =
        column !== undefined && column > 0
          ? target.from + Math.min(column - 1, target.length)
          : target.from;
      this.jumpToLine(line, offset);
    },
    selectWordInLine(line, word, ratio, context, range, sides) {
      const doc = view.state.doc;
      const targetLine = clamp(line, 1, doc.lines);
      const needle = word.trim();
      // A single character is a perfectly good word ("I", "a", "6"): it used to
      // be refused here, which left the caret at the line but never at the word
      // that was clicked. Whole-word matching keeps it honest.
      if (!needle || !/[\p{L}\p{N}]/u.test(needle)) {
        this.jumpToLine(targetLine);
        return { line: targetLine, selected: false };
      }

      const isWordChar = (ch: string | undefined): boolean =>
        ch !== undefined && /[\p{L}\p{N}]/u.test(ch);

      /**
       * Whole-word occurrences in a line.
       *
       * Plain `indexOf` is not enough: searching for "is" found it inside
       * "visual" and sent the caret to the wrong place, so a match only counts
       * when neither neighbour is a letter or digit.
       */
      const occurrencesIn = (text: string): number[] => {
        const haystack = text.toLowerCase();
        const wanted = needle.toLowerCase();
        const found: number[] = [];
        for (let at = haystack.indexOf(wanted); at !== -1; at = haystack.indexOf(wanted, at + 1)) {
          if (isWordChar(haystack[at - 1]) || isWordChar(haystack[at + wanted.length])) continue;
          found.push(at);
          if (found.length > 50) break;
        }
        return found;
      };

      let chosenLine = targetLine;
      let starts = occurrencesIn(doc.line(targetLine).text);
      if (!starts.length) {
        // \maketitle and \caption typeset text written on another line, so take
        // the nearest line that actually mentions the word.
        let bestDistance = Number.POSITIVE_INFINITY;
        const first = range ? Math.max(1, range.fromLine) : 1;
        const last = range ? Math.min(doc.lines, range.toLine) : doc.lines;
        for (let n = first; n <= last; n += 1) {
          const text = doc.line(n).text;
          if (text.length < needle.length) continue;
          if (!occurrencesIn(text).length) continue;
          const distance = Math.abs(n - targetLine);
          if (distance < bestDistance) {
            bestDistance = distance;
            chosenLine = n;
          }
        }
        if (bestDistance === Number.POSITIVE_INFINITY) {
          this.jumpToLine(targetLine);
          return { line: targetLine, selected: false };
        }
        starts = occurrencesIn(doc.line(chosenLine).text);
      }

      const target = doc.line(chosenLine);
      const text = target.text;

      // Prefer the occurrence whose neighbours match the words printed around
      // it — the reliable tie-breaker for short, repeated words ("is", "the").
      //
      // The printed neighbours are compared *by side and by distance*, not as a
      // bag of words in a window: a paragraph is often one long source line, so
      // every neighbour of one `AI` sits within a few characters of the next
      // one, and a window would score them all alike.
      const norm = (w: string): string => w.trim().toLowerCase().replace(/[^\p{L}\p{N}''’\-.]/gu, "");
      const sidesBefore = (sides?.before ?? []).map(norm).filter(Boolean);
      const sidesAfter = (sides?.after ?? []).map(norm).filter(Boolean);
      const useSides = sidesBefore.length > 0 || sidesAfter.length > 0;

      // Token offsets, so "the word before this one" is a comparison of
      // neighbouring tokens rather than of substrings.
      const tokens: { text: string; start: number; end: number }[] = [];
      for (const entry of text.matchAll(/[\p{L}\p{N}][\p{L}\p{N}''’\-.]*/gu)) {
        const start = entry.index ?? 0;
        tokens.push({ text: norm(entry[0]), start, end: start + entry[0].length });
      }

      const contextWords = (context ?? [])
        .map((w) => w.trim().toLowerCase())
        .filter((w) => w.length >= 2 && /^[\p{L}\p{N}''’\-]+$/u.test(w));
      let chosen = starts[0];
      let bestScore = Number.NEGATIVE_INFINITY;
      let bestDelta = Number.POSITIVE_INFINITY;
      for (const at of starts) {
        let score = 0;
        if (useSides) {
          const previous = [...tokens].reverse().find((token) => token.end <= at);
          const following = tokens.find((token) => token.start >= at + needle.length);
          // An exact neighbour is worth more than a remembered one, and the
          // word right after the hit is as telling as the one right before.
          if (previous && sidesBefore[0] && previous.text === sidesBefore[0]) score += 6;
          if (following && sidesAfter[0] && following.text === sidesAfter[0]) score += 6;
          if (previous && sidesBefore[1] && previous.text === sidesBefore[1]) score += 2;
          if (following && sidesAfter[1] && following.text === sidesAfter[1]) score += 2;
        } else {
          const windowStart = Math.max(0, at - 80);
          const windowText = text.slice(windowStart, Math.min(text.length, at + needle.length + 80)).toLowerCase();
          for (const word of contextWords) {
            for (let hit = windowText.indexOf(word); hit !== -1; hit = windowText.indexOf(word, hit + 1)) {
              if (!isWordChar(windowText[hit - 1]) && !isWordChar(windowText[hit + word.length])) {
                score += 1;
                break;
              }
            }
          }
        }
        const delta = ratio === undefined ? 0 : Math.abs(at / Math.max(1, target.length) - ratio);
        if (score > bestScore || (score === bestScore && delta < bestDelta)) {
          bestScore = score;
          bestDelta = delta;
          chosen = at;
        }
      }

      const from = target.from + chosen;
      const to = from + needle.length;
      highlightActive = true;
      view.dispatch({
        selection: { anchor: from, head: to },
        effects: [
          setLineHighlight.of(target.number),
          EditorView.scrollIntoView(from, { y: "center", yMargin: 60 }),
        ],
      });
      view.focus();
      return { line: target.number, selected: true };
    },
    selectMathSpan(line) {
      const doc = view.state.doc;
      const text = doc.toString();

      // One pass over the document; maths delimiters do not nest, so a global
      // alternation is enough and stays readable.
      const pattern =
        /\$\$[\s\S]*?\$\$|\$[^$\n]*\$|\\\[[\s\S]*?\\\]|\\\([\s\S]*?\\\)|\\begin\{(?:equation|align|gather|multline|eqnarray|displaymath)\*?\}[\s\S]*?\\end\{(?:equation|align|gather|multline|eqnarray|displaymath)\*?\}/g;

      const spans: { from: number; to: number; startLine: number; endLine: number }[] = [];
      for (const match of text.matchAll(pattern)) {
        if (match.index === undefined) continue;
        const from = match.index;
        const to = from + match[0].length;
        spans.push({
          from,
          to,
          startLine: doc.lineAt(from).number,
          endLine: doc.lineAt(Math.min(to, doc.length)).number,
        });
        if (spans.length >= 500) break;
      }

      const target = clamp(line, 1, doc.lines);
      if (!spans.length) {
        this.jumpToLine(target);
        return { line: target, selected: false };
      }

      // Closest span wins: inside it (distance 0), otherwise the nearest one
      // above or below, which is what a formula typeset on its own line wants.
      let best = spans[0];
      let bestScore = Number.POSITIVE_INFINITY;
      for (const span of spans) {
        const distance =
          target < span.startLine
            ? span.startLine - target
            : target > span.endLine
              ? target - span.endLine
              : 0;
        const score = distance * 1000 + Math.abs(span.startLine - target);
        if (score < bestScore) {
          bestScore = score;
          best = span;
        }
      }

      highlightActive = true;
      view.dispatch({
        selection: { anchor: best.from, head: best.to },
        effects: [
          setLineHighlight.of(best.startLine),
          EditorView.scrollIntoView(best.from, { y: "center", yMargin: 60 }),
        ],
      });
      view.focus();
      return { line: best.startLine, selected: true };
    },
    enclosingFloat(line) {
      const doc = view.state.doc;
      const target = clamp(line, 1, doc.lines);
      // LaTeX environments do nest, so a stack keeps the innermost one.
      const stack: { name: string; from: number; fromLine: number }[] = [];
      let found: { name: string; from: number; to: number; fromLine: number; toLine: number } | null =
        null;

      for (let n = 1; n <= doc.lines; n += 1) {
        const text = doc.line(n).text;
        for (const match of text.matchAll(/\\(begin|end)\{([A-Za-z*]+)\}/g)) {
          const [, kind, name] = match;
          if (kind === "begin") {
            stack.push({ name, from: doc.line(n).from + (match.index ?? 0), fromLine: n });
            continue;
          }
          // Pop to the matching opener, tolerating unbalanced files.
          let index = stack.length - 1;
          while (index >= 0 && stack[index].name !== name) index -= 1;
          if (index < 0) continue;
          const open = stack[index];
          stack.length = index;
          if (target >= open.fromLine && target <= n && FLOAT_ENVIRONMENTS.has(open.name)) {
            const to = doc.line(n).from + (match.index ?? 0) + match[0].length;
            // Innermost wins: later matches start closer to the target.
            if (!found || open.fromLine >= found.fromLine) {
              found = { name: open.name, from: open.from, to, fromLine: open.fromLine, toLine: n };
            }
          }
        }
      }
      return found;
    },
    selectEnvironment(line) {
      const env = this.enclosingFloat(line);
      if (!env) {
        this.jumpToLine(line);
        return { line, selected: false, name: null };
      }
      highlightActive = true;
      view.dispatch({
        selection: { anchor: env.from, head: env.to },
        effects: [
          setLineHighlight.of(env.fromLine),
          EditorView.scrollIntoView(env.from, { y: "center", yMargin: 60 }),
        ],
      });
      view.focus();
      return { line: env.fromLine, selected: true, name: env.name };
    },
    showDiagnostics(diagnostics: Diagnostic[]) {
      const doc = view.state.doc;
      view.dispatch(
        setDiagnostics(
          view.state,
          diagnostics.map((d) => {
            const from = clamp(d.start, 0, doc.length);
            const to = clamp(d.end, from, doc.length);
            const isSpelling = d.kind.toLowerCase() === "spelling";

            const actions: Action[] = d.suggestions.map((s) => ({
              name: s.title,
              apply: (target: EditorView, replaceFrom: number, replaceTo: number) => {
                target.dispatch({
                  changes: { from: replaceFrom, to: replaceTo, insert: s.replacement },
                });
              },
            }));

            // Spelling hits can be silenced for good, straight from the popover.
            if (isSpelling) {
              actions.push({
                name: "Add to dictionary",
                // Distinct styling: see `.cm-diagnosticAction-dict`.
                markClass: "cm-diagnosticAction-dict",
                apply: (target: EditorView, wordFrom: number, wordTo: number) => {
                  hooks.onAddWord(target.state.sliceDoc(wordFrom, wordTo));
                },
              });
            }

            return {
              from,
              to,
              // Spelling gets the red "error" underline; grammar rules keep the
              // softer warning treatment.
              severity: isSpelling ? "error" : "warning",
              message: d.message,
              actions,
            };
          }),
        ),
      );
    },
    setTheme(theme) {
      view.dispatch({
        effects: [
          themeCompartment.reconfigure(theme.dark ? darkTheme : lightTheme),
          syntaxCompartment.reconfigure(syntaxHighlighting(highlightFor(theme.syntax))),
        ],
      });
    },
    clearHighlight,
    focus: () => view.focus(),

    undo: () => {
      undo(view);
      view.focus();
    },
    redo: () => {
      redo(view);
      view.focus();
    },
    selectAll: () => {
      selectAllCommand(view);
      view.focus();
    },
    openSearch: () => {
      openSearchPanel(view);
    },
    selectionText: () => {
      const { from, to } = ordered(view.state.selection.main);
      return view.state.sliceDoc(from, to);
    },
    insert: (text: string, select?: string) => {
      const { from, to } = ordered(view.state.selection.main);
      view.dispatch({
        changes: { from, to, insert: text },
        selection: { anchor: from + text.length },
      });
      if (select) {
        const index = text.indexOf(select);
        if (index >= 0) {
          view.dispatch({
            selection: { anchor: from + index, head: from + index + select.length },
          });
        }
      }
      view.focus();
    },
    wrap: (before: string, after: string, placeholder: string) => {
      const { from, to } = ordered(view.state.selection.main);
      const selected = view.state.sliceDoc(from, to);
      const inner = selected.length > 0 ? selected : placeholder;
      view.dispatch({
        changes: { from, to, insert: `${before}${inner}${after}` },
        selection: { anchor: from + before.length, head: from + before.length + inner.length },
      });
      view.focus();
    },
    toggleComments: () => toggleComments(view),
    prefixLines: (prefix: string) => {
      const { from, to } = ordered(view.state.selection.main);
      const startLine = view.state.doc.lineAt(from).number;
      const endLine = view.state.doc.lineAt(to).number;
      const changes: { from: number; to: number; insert: string }[] = [];
      let allPrefixed = true;

      for (let n = startLine; n <= endLine; n++) {
        const line = view.state.doc.line(n);
        if (line.text.startsWith(prefix)) {
          changes.push({ from: line.from, to: line.from + prefix.length, insert: "" });
        } else {
          allPrefixed = false;
          changes.push({ from: line.from, to: line.from, insert: prefix });
        }
      }

      // Mixed selection: make every line match the first line's new state.
      if (allPrefixed) {
        changes.length = 0;
        for (let n = startLine; n <= endLine; n++) {
          const line = view.state.doc.line(n);
          changes.push({ from: line.from, to: line.from + prefix.length, insert: "" });
        }
      }

      view.dispatch({ changes });
      view.focus();
    },
    indent: (direction) => {
      if (direction === "in") indentMore(view);
      else indentLess(view);
      view.focus();
    },
    setAutocomplete: (enabled) => {
      view.dispatch({
        effects: completionCompartment.reconfigure(enabled ? completion.list : []),
      });
    },
    startCompletions: () => {
      openCompletions(view);
    },
    acceptCompletion: () => acceptCompletion(view),
    completionSnapshot: () => {
      const options = currentCompletions(view.state);
      return {
        status: completionStatus(view.state) ?? "inactive",
        selected: selectedCompletion(view.state)?.label ?? null,
        options: options.map((option) => option.label),
        details: options.map((option) => option.detail ?? ""),
      };
    },
    mathAtCursor: () => {
      const pos = view.state.selection.main.head;
      return findMathAt(view.state, pos)?.latex ?? null;
    },
    setMathHover: (enabled) => {
      view.dispatch({
        effects: mathHoverCompartment.reconfigure(enabled ? mathHover : []),
      });
    },
    showMathTooltipAt: (pos) => {
      const found = findMathAt(view.state, pos);
      if (!found) return false;
      // CodeMirror's own entry point: same code path the mouse hover uses.
      activateHover(view, found.from + 1, 1, { tooltip: mathHover });
      return true;
    },
    showHoverAt: (pos) => {
      // No `tooltip` filter: activates the linter's hover provider too.
      activateHover(view, pos, 1);
    },
  };
}
