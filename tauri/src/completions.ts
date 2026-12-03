/**
 * Tab completion for `.tex` files: commands, environments, cross-reference keys
 * and math symbols.
 *
 * The whole file is data plus two `CompletionSource`s, so what the dropdown
 * offers and what it inserts can be exercised without a window. The editor only
 * decides *whether* completion runs (View ▸ Tab autocomplete).
 *
 * Ordering is deliberately context-aware: inside math the symbol commands are
 * boosted above structural commands, and outside math it is the other way
 * round. The test is a heuristic (see `insideMath`) and only ever changes rank,
 * never what is offered — a mis-detection costs a nicer order, nothing more.
 */
import {
  type Completion,
  type CompletionContext,
  type CompletionResult,
  snippetCompletion,
} from "@codemirror/autocomplete";
import type { EditorState } from "@codemirror/state";
import type { BibEntry } from "./api";

/** One entry of Insert ▸ Symbol: the glyph shown and the command it stands for. */
export interface MathSymbol {
  glyph: string;
  latex: string;
}

/**
 * Symbols offered by the picker and by the completion list.
 *
 * `latex` is what gets inserted: Tectonic is XeTeX-based, but Unicode maths
 * still needs `unicode-math` and a font that covers the glyphs, so a command is
 * the portable choice. The glyph is only ever displayed.
 */
export const MATH_SYMBOLS: MathSymbol[] = [
  // Greek, lower case
  { glyph: "α", latex: "\\alpha" },
  { glyph: "β", latex: "\\beta" },
  { glyph: "γ", latex: "\\gamma" },
  { glyph: "δ", latex: "\\delta" },
  { glyph: "ε", latex: "\\varepsilon" },
  { glyph: "ζ", latex: "\\zeta" },
  { glyph: "η", latex: "\\eta" },
  { glyph: "θ", latex: "\\theta" },
  { glyph: "ϑ", latex: "\\vartheta" },
  { glyph: "ι", latex: "\\iota" },
  { glyph: "κ", latex: "\\kappa" },
  { glyph: "λ", latex: "\\lambda" },
  { glyph: "μ", latex: "\\mu" },
  { glyph: "ν", latex: "\\nu" },
  { glyph: "ξ", latex: "\\xi" },
  { glyph: "π", latex: "\\pi" },
  { glyph: "ρ", latex: "\\rho" },
  { glyph: "σ", latex: "\\sigma" },
  { glyph: "τ", latex: "\\tau" },
  { glyph: "υ", latex: "\\upsilon" },
  { glyph: "φ", latex: "\\varphi" },
  { glyph: "χ", latex: "\\chi" },
  { glyph: "ψ", latex: "\\psi" },
  { glyph: "ω", latex: "\\omega" },
  // Greek, upper case
  { glyph: "Γ", latex: "\\Gamma" },
  { glyph: "Δ", latex: "\\Delta" },
  { glyph: "Θ", latex: "\\Theta" },
  { glyph: "Λ", latex: "\\Lambda" },
  { glyph: "Ξ", latex: "\\Xi" },
  { glyph: "Π", latex: "\\Pi" },
  { glyph: "Σ", latex: "\\Sigma" },
  { glyph: "Υ", latex: "\\Upsilon" },
  { glyph: "Φ", latex: "\\Phi" },
  { glyph: "Ψ", latex: "\\Psi" },
  { glyph: "Ω", latex: "\\Omega" },
  // Relations
  { glyph: "≤", latex: "\\leq" },
  { glyph: "≥", latex: "\\geq" },
  { glyph: "≠", latex: "\\neq" },
  { glyph: "≈", latex: "\\approx" },
  { glyph: "≡", latex: "\\equiv" },
  { glyph: "∼", latex: "\\sim" },
  { glyph: "≃", latex: "\\simeq" },
  { glyph: "≅", latex: "\\cong" },
  { glyph: "∝", latex: "\\propto" },
  { glyph: "≪", latex: "\\ll" },
  { glyph: "≫", latex: "\\gg" },
  { glyph: "⊂", latex: "\\subset" },
  { glyph: "⊃", latex: "\\supset" },
  { glyph: "⊆", latex: "\\subseteq" },
  { glyph: "⊇", latex: "\\supseteq" },
  { glyph: "∈", latex: "\\in" },
  { glyph: "∉", latex: "\\notin" },
  { glyph: "∋", latex: "\\ni" },
  { glyph: "⊥", latex: "\\perp" },
  { glyph: "∥", latex: "\\parallel" },
  { glyph: "∣", latex: "\\mid" },
  // Operators
  { glyph: "±", latex: "\\pm" },
  { glyph: "∓", latex: "\\mp" },
  { glyph: "×", latex: "\\times" },
  { glyph: "÷", latex: "\\div" },
  { glyph: "·", latex: "\\cdot" },
  { glyph: "∗", latex: "\\ast" },
  { glyph: "⋆", latex: "\\star" },
  { glyph: "∘", latex: "\\circ" },
  { glyph: "∙", latex: "\\bullet" },
  { glyph: "⊕", latex: "\\oplus" },
  { glyph: "⊗", latex: "\\otimes" },
  // Arrows
  { glyph: "→", latex: "\\rightarrow" },
  { glyph: "←", latex: "\\leftarrow" },
  { glyph: "↔", latex: "\\leftrightarrow" },
  { glyph: "⇒", latex: "\\Rightarrow" },
  { glyph: "⇐", latex: "\\Leftarrow" },
  { glyph: "⇔", latex: "\\Leftrightarrow" },
  { glyph: "↦", latex: "\\mapsto" },
  { glyph: "⟶", latex: "\\longrightarrow" },
  { glyph: "↑", latex: "\\uparrow" },
  { glyph: "↓", latex: "\\downarrow" },
  // Logic, sets, calculus
  { glyph: "∀", latex: "\\forall" },
  { glyph: "∃", latex: "\\exists" },
  { glyph: "∄", latex: "\\nexists" },
  { glyph: "¬", latex: "\\neg" },
  { glyph: "∧", latex: "\\land" },
  { glyph: "∨", latex: "\\lor" },
  { glyph: "∴", latex: "\\therefore" },
  { glyph: "∵", latex: "\\because" },
  { glyph: "∅", latex: "\\emptyset" },
  { glyph: "ℝ", latex: "\\mathbb{R}" },
  { glyph: "ℕ", latex: "\\mathbb{N}" },
  { glyph: "ℤ", latex: "\\mathbb{Z}" },
  { glyph: "∑", latex: "\\sum" },
  { glyph: "∏", latex: "\\prod" },
  { glyph: "∫", latex: "\\int" },
  { glyph: "∬", latex: "\\iint" },
  { glyph: "∮", latex: "\\oint" },
  { glyph: "lim", latex: "\\lim" },
  { glyph: "∞", latex: "\\infty" },
  { glyph: "∂", latex: "\\partial" },
  { glyph: "∇", latex: "\\nabla" },
  // Miscellany
  { glyph: "ℏ", latex: "\\hbar" },
  { glyph: "ℓ", latex: "\\ell" },
  { glyph: "ℜ", latex: "\\Re" },
  { glyph: "ℑ", latex: "\\Im" },
  { glyph: "ℵ", latex: "\\aleph" },
  { glyph: "…", latex: "\\dots" },
  { glyph: "⋯", latex: "\\cdots" },
  { glyph: "⋮", latex: "\\vdots" },
  { glyph: "⋱", latex: "\\ddots" },
  { glyph: "′", latex: "\\prime" },
  { glyph: "°", latex: "\\degree" },
  { glyph: "∠", latex: "\\angle" },
  { glyph: "△", latex: "\\triangle" },
  { glyph: "□", latex: "\\square" },
  { glyph: "†", latex: "\\dagger" },
];

/** A command completion: label plus the snippet it expands to. */
interface CommandEntry {
  label: string;
  detail: string;
  /** Snippet template — `${}` is a caret stop, `${name}` links repeats. */
  snippet: string;
  /** Only worth offering inside math (fraction, limits, …). */
  mathOnly?: boolean;
}

/** Commands, roughly in the order a document uses them. */
const COMMANDS: CommandEntry[] = [
  // Document structure
  { label: "\\documentclass", detail: "Class", snippet: "\\documentclass{${}}" },
  { label: "\\usepackage", detail: "Package", snippet: "\\usepackage{${}}" },
  { label: "\\begin", detail: "Environment", snippet: "\\begin{${env}}\n\t${}\n\\end{${env}}" },
  { label: "\\end", detail: "End environment", snippet: "\\end{${}}" },
  { label: "\\section", detail: "Section heading", snippet: "\\section{${}}" },
  { label: "\\subsection", detail: "Subsection heading", snippet: "\\subsection{${}}" },
  { label: "\\subsubsection", detail: "Subsubsection heading", snippet: "\\subsubsection{${}}" },
  { label: "\\paragraph", detail: "Paragraph heading", snippet: "\\paragraph{${}}" },
  { label: "\\chapter", detail: "Chapter", snippet: "\\chapter{${}}" },
  { label: "\\maketitle", detail: "Print the title block", snippet: "\\maketitle" },
  { label: "\\tableofcontents", detail: "Contents list", snippet: "\\tableofcontents" },
  { label: "\\appendix", detail: "Appendix", snippet: "\\appendix" },
  // Text
  { label: "\\textbf", detail: "Bold", snippet: "\\textbf{${}}" },
  { label: "\\textit", detail: "Italic", snippet: "\\textit{${}}" },
  { label: "\\emph", detail: "Emphasis", snippet: "\\emph{${}}" },
  { label: "\\underline", detail: "Underline", snippet: "\\underline{${}}" },
  { label: "\\texttt", detail: "Typewriter", snippet: "\\texttt{${}}" },
  { label: "\\footnote", detail: "Footnote", snippet: "\\footnote{${}}" },
  { label: "\\item", detail: "List item", snippet: "\\item ${}" },
  { label: "\\caption", detail: "Float caption", snippet: "\\caption{${}}" },
  { label: "\\centering", detail: "Centre the float", snippet: "\\centering" },
  { label: "\\label", detail: "Anchor for a reference", snippet: "\\label{${}}" },
  { label: "\\newpage", detail: "Page break", snippet: "\\newpage" },
  { label: "\\clearpage", detail: "Page break, floats flushed", snippet: "\\clearpage" },
  { label: "\\linebreak", detail: "Line break", snippet: "\\linebreak" },
  // References
  { label: "\\ref", detail: "Reference a label", snippet: "\\ref{${}}" },
  { label: "\\eqref", detail: "Reference an equation", snippet: "\\eqref{${}}" },
  { label: "\\pageref", detail: "Page of a label", snippet: "\\pageref{${}}" },
  { label: "\\cite", detail: "Citation", snippet: "\\cite{${}}" },
  { label: "\\nocite", detail: "Cite without printing", snippet: "\\nocite{${}}" },
  { label: "\\bibliography", detail: "Bibliography file", snippet: "\\bibliography{${}}" },
  { label: "\\bibliographystyle", detail: "Bibliography style", snippet: "\\bibliographystyle{${}}" },
  // Figures and tables
  {
    label: "\\includegraphics",
    detail: "Image: width, then file",
    snippet: "\\includegraphics[width=${}]{${}}",
  },
  { label: "\\hline", detail: "Rule in a table", snippet: "\\hline" },
  // Math
  { label: "\\frac", detail: "Fraction", snippet: "\\frac{${}}{${}}", mathOnly: true },
  { label: "\\sqrt", detail: "Square root", snippet: "\\sqrt{${}}", mathOnly: true },
  { label: "\\sqrt[", detail: "Nth root", snippet: "\\sqrt[${}]{${}}", mathOnly: true },
  { label: "\\text", detail: "Upright text in maths", snippet: "\\text{${}}", mathOnly: true },
  { label: "\\mathrm", detail: "Roman in maths", snippet: "\\mathrm{${}}", mathOnly: true },
  { label: "\\mathbf", detail: "Bold in maths", snippet: "\\mathbf{${}}", mathOnly: true },
  { label: "\\mathcal", detail: "Calligraphic", snippet: "\\mathcal{${}}", mathOnly: true },
  { label: "\\operatorname", detail: "Named operator", snippet: "\\operatorname{${}}", mathOnly: true },
  { label: "\\overline", detail: "Overline", snippet: "\\overline{${}}", mathOnly: true },
  { label: "\\hat", detail: "Hat accent", snippet: "\\hat{${}}", mathOnly: true },
  { label: "\\bar", detail: "Bar accent", snippet: "\\bar{${}}", mathOnly: true },
  { label: "\\vec", detail: "Vector arrow", snippet: "\\vec{${}}", mathOnly: true },
  { label: "\\left", detail: "Auto-sized opening delimiter", snippet: "\\left(${}\\right)", mathOnly: true },
  { label: "\\right", detail: "Auto-sized closing delimiter", snippet: "\\right)", mathOnly: true },
];

/** Environments offered inside `\begin{` / `\end{`. */
const ENVIRONMENTS: { name: string; detail: string }[] = [
  { name: "document", detail: "Document body" },
  { name: "abstract", detail: "Abstract" },
  { name: "itemize", detail: "Bulleted list" },
  { name: "enumerate", detail: "Numbered list" },
  { name: "description", detail: "Definition list" },
  { name: "figure", detail: "Figure float" },
  { name: "table", detail: "Table float" },
  { name: "tabular", detail: "Table body" },
  { name: "center", detail: "Centred block" },
  { name: "quote", detail: "Block quote" },
  { name: "verbatim", detail: "Verbatim text" },
  { name: "minipage", detail: "Sub-page block" },
  { name: "equation", detail: "Numbered equation" },
  { name: "align", detail: "Aligned equations" },
  { name: "gather", detail: "Gathered equations" },
  { name: "multline", detail: "Multi-line equation" },
  { name: "split", detail: "Split equation" },
  { name: "cases", detail: "Case distinction" },
  { name: "matrix", detail: "Matrix, no delimiters" },
  { name: "pmatrix", detail: "Matrix, parentheses" },
  { name: "bmatrix", detail: "Matrix, brackets" },
  { name: "vmatrix", detail: "Matrix, bars" },
  { name: "thebibliography", detail: "Reference list" },
  { name: "tikzpicture", detail: "TikZ drawing" },
  { name: "algorithm", detail: "Algorithm float" },
  { name: "lstlisting", detail: "Code listing" },
  { name: "minted", detail: "Highlighted code" },
];

/** Extra rank given to symbols inside math and to structure outside it. */
const CONTEXT_BOOST = 60;

/**
 * A nudge that only breaks ties. Matching scores are equal for `\alpha` and
 * `\aleph` after `\al`, and CodeMirror then falls back to alphabetical order —
 * which hands the first row, and the preselected one that Tab accepts, to the
 * long tail. One point puts the everyday entries back on top.
 */
const COMMON_BOOST = 2;

/** Symbols people reach for first. */
const COMMON_SYMBOLS = new Set([
  "\\alpha", "\\beta", "\\gamma", "\\delta", "\\varepsilon", "\\theta", "\\lambda",
  "\\mu", "\\pi", "\\sigma", "\\varphi", "\\omega", "\\Delta", "\\Sigma", "\\Omega",
  "\\leq", "\\geq", "\\neq", "\\approx", "\\pm", "\\times", "\\cdot", "\\rightarrow",
  "\\Rightarrow", "\\infty", "\\partial", "\\nabla", "\\sum", "\\prod", "\\int", "\\in",
]);

/** Commands a document uses on every page. */
const COMMON_COMMANDS = new Set([
  "\\section", "\\subsection", "\\begin", "\\end", "\\item", "\\textbf", "\\emph",
  "\\cite", "\\ref", "\\label", "\\frac", "\\sqrt", "\\includegraphics", "\\caption",
  "\\footnote", "\\text",
]);

/**
 * Both rankings, built once: the list itself never changes with context, only
 * the order, so there is no reason to allocate per keystroke.
 */
function buildOptions(math: boolean): Completion[] {
  const options: Completion[] = [];
  for (const command of COMMANDS) {
    // Maths-only commands are noise in prose. Structural commands stay
    // available inside maths — a `\text{}` run sometimes wants `\caption` — but
    // rank below the operators.
    if (command.mathOnly && !math) continue;
    options.push(snippetCompletion(command.snippet, {
      label: command.label,
      detail: command.detail,
      type: "keyword",
      boost:
        (math === Boolean(command.mathOnly) ? CONTEXT_BOOST : 0) +
        (COMMON_COMMANDS.has(command.label) ? COMMON_BOOST : 0),
    }));
  }
  for (const symbol of MATH_SYMBOLS) {
    options.push({
      label: symbol.latex,
      detail: symbol.glyph,
      type: "constant",
      boost: (math ? CONTEXT_BOOST : 0) + (COMMON_SYMBOLS.has(symbol.latex) ? COMMON_BOOST : 0),
    });
  }
  return options;
}

const textOptions = buildOptions(false);
const mathOptions = buildOptions(true);

/**
 * Is `pos` inside maths? Inline maths is detected by counting unescaped `$` on
 * the line; display maths by walking back through the last 20 kB for an
 * unmatched `\begin{equation}`-style environment. Both are cheap and only ever
 * affect ranking.
 */
export function insideMath(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  const before = line.text.slice(0, pos - line.from);
  let dollars = 0;
  for (let index = 0; index < before.length; index += 1) {
    const character = before[index];
    if (character === "\\") {
      // `\$` is a literal dollar, not a delimiter.
      index += 1;
      continue;
    }
    if (character === "$") dollars += 1;
  }
  if (dollars % 2 === 1) return true;

  const window = state.doc.sliceString(Math.max(0, pos - 20000), pos);
  const stack: string[] = [];
  for (const match of window.matchAll(/\\(begin|end)\{([A-Za-z*]+)\}/g)) {
    const [, kind, name] = match;
    if (kind === "begin") {
      stack.push(name);
      continue;
    }
    const index = stack.lastIndexOf(name);
    if (index >= 0) stack.length = index;
  }
  return stack.some((name) =>
    /^(equation|align|alignat|flalign|gather|multline|eqnarray|displaymath|math)$/.test(
      name.replace(/\*$/, ""),
    ),
  );
}

/** True when `pos` sits after an unescaped `%` on its line. */
function insideComment(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  const before = line.text.slice(0, pos - line.from);
  for (let index = 0; index < before.length; index += 1) {
    const character = before[index];
    if (character === "\\") {
      index += 1;
      continue;
    }
    if (character === "%") return true;
  }
  return false;
}

/**
 * Citation keys from the project's `.bib` files.
 *
 * Filled by the app whenever the tree is re-read, because this source runs on
 * every keystroke and must not touch the disk. The detail line — "Author, Year"
 * — is what makes the list usable when keys are opaque
 * (`ojas_enterprise_2025`), which is most of the time.
 */
let bibEntries: BibEntry[] = [];

export function setBibEntries(entries: BibEntry[]): void {
  bibEntries = entries;
}

/** The keys currently offered, for the headless check. */
export function bibEntriesSnapshot(): BibEntry[] {
  return bibEntries;
}

/**
 * Labels and bibitems defined in the document, for `\ref{` and `\cite{`.
 *
 * Cached per `Text`, so a re-query without an edit (Ctrl+Space, a caret move)
 * is free; an edit rescans. The cost is proportional to how many labels the
 * file holds, not to its size: measured at ~3 ms per keystroke for a synthetic
 * 492 kB file containing 4 000 labels, and a few hundred microseconds for a
 * document with a thesis's few hundred. Materialising the document turned out
 * to be free (0 ms measured), so the scan is native `indexOf` walks — no regex
 * backtracking, and no state to keep in sync with edits.
 */
const keyCache = new WeakMap<object, string[]>();

/** `\label{x}` and `\bibitem{x}` are the two ways a name gets defined. */
const KEY_MARKERS = ["\\label{", "\\bibitem{"];

function documentKeys(state: EditorState): string[] {
  const cached = keyCache.get(state.doc);
  if (cached) return cached;

  const text = state.doc.toString();
  const found: { at: number; key: string }[] = [];
  const seen = new Set<string>();
  for (const marker of KEY_MARKERS) {
    for (let at = text.indexOf(marker); at !== -1 && found.length < 300; at = text.indexOf(marker, at + marker.length)) {
      const start = at + marker.length;
      const end = text.indexOf("}", start);
      // Skip runaway matches (`\label{` with no closing brace nearby).
      if (end < 0 || end - start > 200) continue;
      const key = text.slice(start, end).trim();
      if (!key || key.includes("{") || seen.has(key)) continue;
      seen.add(key);
      found.push({ at, key });
    }
  }
  found.sort((left, right) => left.at - right.at);
  const keys = found.map((entry) => entry.key);
  keyCache.set(state.doc, keys);
  return keys;
}

/**
 * The completion source. Order of the tests matters: `\begin{` and `\ref{` also
 * look like a command followed by a brace, and the braces are the more specific
 * context.
 */
/**
 * `\cite{` options: bibliography keys with their author and year, falling back
 * to the document's own `\bibitem`s when the project has no `.bib` file.
 */
function citationOptions(state: EditorState): Completion[] {
  if (bibEntries.length) {
    return bibEntries.map((entry) => ({
      label: entry.key,
      detail: [entry.author, entry.year].filter(Boolean).join(", ") || entry.kind,
      type: "constant",
    }));
  }
  // Whole-document scan, memoised per `Text`; see `documentKeys`.
  return documentKeys(state).map((key) => ({ label: key, detail: "defined here", type: "variable" }));
}

/** `\ref{` options: labels defined in this document. */
function referenceOptions(state: EditorState): Completion[] {
  return documentKeys(state).map((key) => ({
    label: key,
    detail: "defined here",
    type: "variable",
  }));
}

export function latexCompletionSource(context: CompletionContext): CompletionResult | null {
  const { state, pos } = context;
  if (insideComment(state, pos)) return null;

  const environment = context.matchBefore(/\\(?:begin|end)\{[A-Za-z*]*/);
  if (environment) {
    const brace = environment.text.indexOf("{");
    return {
      from: environment.from + brace + 1,
      options: ENVIRONMENTS.map((entry) => ({
        label: entry.name,
        detail: entry.detail,
        type: "class",
      })),
      // Only re-query when something other than the typed name changes.
      validFor: /^[A-Za-z*]*$/,
    };
  }

  const reference = context.matchBefore(/\\(?:ref|eqref|pageref|autoref|cref|cite|nocite)\{[^{}]*/);
  if (reference) {
    const brace = reference.text.indexOf("{");
    const citing = /^\\(?:cite|nocite)/.test(reference.text);
    const options = citing ? citationOptions(state) : referenceOptions(state);
    if (!options.length) return null;
    return { from: reference.from + brace + 1, options, validFor: /^[^{}]*$/ };
  }

  // A bare `\` deliberately offers nothing: `\\` is a line break, and popping a
  // list open there would swallow the next Enter.
  const command = context.matchBefore(/\\[A-Za-z]+/);
  if (!command) return null;
  const math = insideMath(state, pos);
  return {
    from: command.from,
    options: math ? mathOptions : textOptions,
    validFor: /^\\[A-Za-z]*$/,
  };
}
