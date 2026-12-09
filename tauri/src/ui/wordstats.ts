/**
 * Word and section statistics for the Word count dialog.
 *
 * Counting the buffer as-is would count `\usepackage{geometry}` as two words
 * and the body of a comment as prose, so the source is reduced to what a
 * reader sees before anything is counted. The reductions follow the lint
 * masker (`crates/core/src/latex_lint.rs`): the same comment rule, the same
 * notion of an escaped percent, the same non-prose arguments — but this file
 * discards the blanking trick, because it needs no offsets back into the
 * buffer, only the words.
 *
 * Nothing here imports the DOM or CodeMirror state, so the functions can be
 * exercised on plain strings.
 */

/** Nesting depth per sectioning command, matching the outline pane. */
const HEADING_LEVELS: Record<string, number> = {
  part: 1,
  chapter: 2,
  section: 3,
  subsection: 4,
  subsubsection: 5,
  paragraph: 6,
  subparagraph: 7,
};

/**
 * Commands whose brace argument names something rather than says something:
 * dropping it keeps `article`, `knuth1984` and `sec:intro` out of the count.
 */
const KEY_ARG_COMMANDS = new Set([
  "cite",
  "citep",
  "citet",
  "citeauthor",
  "citeyear",
  "nocite",
  "ref",
  "eqref",
  "pageref",
  "autoref",
  "cref",
  "Cref",
  "label",
  "begin",
  "end",
  "usepackage",
  "documentclass",
  "input",
  "include",
  "includeonly",
  "includegraphics",
  "bibliography",
  "bibliographystyle",
]);

/** Characters a control word is made of; `@` covers `\makeatletter` names. */
const COMMAND_CHAR = /[A-Za-z@]/;

/** Index of the `}` matching the `{` at `open`, or -1 when it never closes. */
function closeBrace(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    const ch = text[i];
    if (ch === "\\") {
      // `\{` and `\}` are literal signs, not group delimiters.
      i++;
      continue;
    }
    if (ch === "{") depth++;
    else if (ch === "}") {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

/** Index of the `]` matching the `[` at `open`, or -1. */
function closeBracket(text: string, open: number): number {
  let depth = 0;
  for (let i = open; i < text.length; i++) {
    const ch = text[i];
    if (ch === "\\") {
      i++;
      continue;
    }
    if (ch === "[") depth++;
    else if (ch === "]") {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

/**
 * Position after the `[...]` / `{...}` arguments that follow a command, so a
 * caller can drop them. Stops at the first thing that is not an argument.
 */
function skipArguments(text: string, from: number): number {
  let at = from;
  for (;;) {
    let i = at;
    while (i < text.length && /\s/.test(text[i])) i++;
    if (text[i] === "[") {
      const close = closeBracket(text, i);
      if (close < 0) return at;
      at = close + 1;
    } else if (text[i] === "{") {
      const close = closeBrace(text, i);
      if (close < 0) return at;
      at = close + 1;
    } else {
      return at;
    }
  }
}

/**
 * The prose of a LaTeX source: comments, command names, key arguments, math
 * delimiters and grouping braces gone, whitespace collapsed to single spaces.
 *
 * ```
 * stripLatex("\\section{Results}\nWe ran 3 tests.") === "Results We ran 3 tests."
 * stripLatex("50\\% off % a note")                  === "50% off"
 * stripLatex("$x^2$ and \\emph{bold} text")         === "x^2 and bold text"
 * ```
 */
export function stripLatex(text: string): string {
  const out: string[] = [];
  let i = 0;
  while (i < text.length) {
    const ch = text[i];

    // A percent that reaches here is unescaped: `\%` is consumed by the
    // backslash branch below, and `\\%` leaves its percent to this branch,
    // which is exactly what LaTeX does.
    if (ch === "%") {
      while (i < text.length && text[i] !== "\n") i++;
      continue;
    }

    if (ch === "\\" && i + 1 < text.length) {
      const next = text[i + 1];
      if (!COMMAND_CHAR.test(next)) {
        // Control symbol: `\\` is a line break and `\,` is spacing, so both
        // become a space; `\%`, `\&` and friends are the signs themselves.
        out.push("%$&_#{}".includes(next) ? next : " ");
        i += 2;
        continue;
      }
      let j = i + 1;
      while (j < text.length && COMMAND_CHAR.test(text[j])) j++;
      const name = text.slice(i + 1, j);
      if (text[j] === "*") j++;
      // A heading or caption argument is prose and stays; every other command
      // contributes its argument text and nothing else.
      if (KEY_ARG_COMMANDS.has(name)) j = skipArguments(text, j);
      out.push(" ");
      i = j;
      continue;
    }

    // Math delimiters go, the letters between them stay: `$x^2$` is a word.
    if (ch === "$") {
      out.push(" ");
      i++;
      continue;
    }
    // Braces group; they are not characters a reader sees.
    if (ch === "{" || ch === "}") {
      i++;
      continue;
    }
    // `~` is a non-breaking space, i.e. a word boundary.
    if (ch === "~") {
      out.push(" ");
      i++;
      continue;
    }
    out.push(ch);
    i++;
  }
  return out.join("").replace(/\s+/g, " ").trim();
}

/**
 * Words in plain text: runs of letters, digits and apostrophes, so `don't` is
 * one word and `3.14` is two. `statsFor` is the entry point that strips LaTeX
 * first; this function knows nothing about it.
 */
export function countWords(text: string): number {
  return text.match(/[\p{L}\p{N}][\p{L}\p{N}'’]*/gu)?.length ?? 0;
}

interface Heading {
  /** Offset of the backslash, the start of the command. */
  from: number;
  level: number;
  title: string;
}

/** Every sectioning command in `text` that is not inside a comment. */
function headings(text: string): Heading[] {
  const found: Heading[] = [];
  let i = 0;
  while (i < text.length) {
    const ch = text[i];

    if (ch === "%") {
      while (i < text.length && text[i] !== "\n") i++;
      continue;
    }
    if (ch !== "\\") {
      i++;
      continue;
    }
    if (i + 1 >= text.length) break;
    if (!COMMAND_CHAR.test(text[i + 1])) {
      // `\\section` is a line break followed by the word "section".
      i += 2;
      continue;
    }

    let j = i + 1;
    while (j < text.length && COMMAND_CHAR.test(text[j])) j++;
    const level = HEADING_LEVELS[text.slice(i + 1, j)];
    const start = i;
    // The star only makes the heading unnumbered; it is still a heading.
    if (text[j] === "*") j++;
    i = j;
    if (level === undefined) continue;

    // `\section[short]{long}`: the short form is for the table of contents,
    // the long one is what the page shows.
    let k = j;
    while (k < text.length && /\s/.test(text[k])) k++;
    if (text[k] === "[") {
      const close = closeBracket(text, k);
      if (close < 0) continue;
      k = close + 1;
      while (k < text.length && /\s/.test(text[k])) k++;
    }
    if (text[k] !== "{") continue;
    const close = closeBrace(text, k);
    // Unterminated on the page: the user is still typing, not a heading yet.
    if (close < 0) continue;

    const title = stripLatex(text.slice(k + 1, close));
    if (title.length === 0) continue;
    found.push({ from: start, level, title });
    i = close + 1;
  }
  return found;
}

/**
 * The section around `offset`: its heading and the run of text up to the next
 * heading of the same or higher level, or the end of the document.
 *
 * `offset` is a CodeMirror position (UTF-16 code units), which is also what a
 * JS string index is, so the returned range drops straight into a decoration.
 * `null` when nothing above `offset` is a heading, and the caller falls back to
 * the whole document.
 *
 * ```
 * const doc = "\\section{One}\nfirst\n\\section{Two}\nsecond";
 * sectionSpan(doc, 17) // { from: 0, to: 20, title: "One" }
 * ```
 */
export function sectionSpan(
  text: string,
  offset: number,
): { from: number; to: number; title: string } | null {
  const all = headings(text);
  let current: Heading | undefined;
  for (const heading of all) {
    if (heading.from > offset) break;
    current = heading;
  }
  if (!current) return null;

  const heading = current;
  const next = all.find((h) => h.from > heading.from && h.level <= heading.level);
  return { from: heading.from, to: next ? next.from : text.length, title: heading.title };
}

/**
 * The three numbers the dialog shows. Characters are the raw length so the
 * figure matches what the editor's status bar reports; words come from the
 * stripped prose.
 *
 * ```
 * statsFor("\\section{Results}\nWe ran 3 tests.\n")
 * // { words: 5, characters: 34, lines: 3 }
 * ```
 */
export function statsFor(text: string): { words: number; characters: number; lines: number } {
  return {
    words: countWords(stripLatex(text)),
    characters: text.length,
    lines: text.split("\n").length,
  };
}
