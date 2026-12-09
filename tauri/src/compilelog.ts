/**
 * Read a Tectonic/latexmk log well enough to answer one question: how many
 * document errors did the last compile produce, and where?
 *
 * Both engines print the classic TeX banners (`! Undefined control sequence.`
 * followed a line or two later by `l.3 ...`), and Tectonic *also* prints a
 * summary line per error before dumping the engine transcript:
 *
 * ```
 * error: bad.tex:3: Undefined control sequence
 * error: something bad happened inside XeTeX; its output follows:
 * ...
 * ! Undefined control sequence.
 * l.3 Hello \undefinedmacro
 * ...
 * error: the XeTeX engine had an unrecoverable error
 * ```
 *
 * The wrapper lines are not document errors: counting them would report three
 * problems for one mistake, so only the `file:line: message` summaries and the
 * `!` banners are taken, and the two views of the same error are de-duplicated.
 */
export interface CompileIssue {
  /** `.tex` file the error is attributed to, when the engine says. */
  file: string | null;
  /** 1-based source line, when the engine says. */
  line: number | null;
  message: string;
}

export interface CompileSummary {
  errors: CompileIssue[];
  /** Warnings are problems too: the panel lists them next to the errors. */
  warnings: CompileIssue[];
}

/**
 * `error: main.tex:12: Undefined control sequence` (Tectonic's summary).
 *
 * The path is matched lazily up to the extension rather than as `[^\s:]+`:
 * projects live in folders with spaces (`my paper/main.tex`) and on Windows the
 * drive letter itself is a colon, and both used to make the whole diagnostic
 * disappear — the panel stayed empty while the log tab still linked the line.
 * An optional `:column` is consumed when the engine prints one.
 */
const SUMMARY = /^(?:error:\s*)?(.+?\.(?:tex|bib|sty|cls)):(\d+)(?::\d+)?:\s*(.+)$/;
/** `! Undefined control sequence.` (classic TeX banner, both engines). */
const BANNER = /^!\s+(.+)$/;
/** `l.3 Hello \undefinedmacro` — the source line for the banner above it. */
const CONTEXT = /^l\.(\d+)\b/;
/** `LaTeX Warning: …`, `Package babel Warning: …`. */
const WARNING = /^(?:LaTeX|Package|Class|pdfTeX)\b[^:]*Warning:\s*(.+)$/;
/** `… on input line 12.` / `… on line 12.` — where the warning points. */
const WARNING_LINE = /\b(?:on input line|on line) (\d+)/;

/** Upper bound: a runaway document should not build an unbounded message. */
const MAX_ERRORS = 50;

export function parseCompileLog(log: string): CompileSummary {
  const errors: CompileIssue[] = [];
  const warnings: CompileIssue[] = [];
  const seen = new Set<string>();
  const seenWarnings = new Set<string>();

  const add = (issue: CompileIssue): void => {
    if (errors.length >= MAX_ERRORS) return;
    // The same problem arrives twice (summary line and banner); the trailing
    // full stop and the case are the only things that differ.
    const key = `${issue.message.replace(/\.$/, "").toLowerCase()}#${issue.line ?? ""}`;
    if (seen.has(key)) return;
    seen.add(key);
    errors.push(issue);
  };

  const lines = log.split("\n");
  for (let index = 0; index < lines.length; index += 1) {
    const raw = lines[index];
    const line = raw.trim();
    if (!line) continue;

    const summary = SUMMARY.exec(line);
    if (summary) {
      add({ file: summary[1], line: Number(summary[2]), message: summary[3].trim() });
      continue;
    }

    const banner = BANNER.exec(line);
    if (banner) {
      const message = banner[1].trim();
      // `!  ==> Fatal error occurred, no output PDF file produced!` restates a
      // failure the banner above already recorded.
      if (message.startsWith("==>")) continue;
      let lineNumber: number | null = null;
      // The source echo follows the banner within a couple of lines.
      for (let next = index + 1; next < Math.min(lines.length, index + 6); next += 1) {
        const context = CONTEXT.exec(lines[next].trim());
        if (context) {
          lineNumber = Number(context[1]);
          break;
        }
      }
      add({ file: null, line: lineNumber, message });
      continue;
    }

    const warning = WARNING.exec(line);
    if (warning) {
      const message = warning[1].trim();
      const lineNumber = Number(WARNING_LINE.exec(message)?.[1] ?? 0) || null;
      const key = `${message.replace(/\.$/, "").toLowerCase()}#${lineNumber ?? ""}`;
      if (!seenWarnings.has(key) && warnings.length < MAX_ERRORS) {
        seenWarnings.add(key);
        warnings.push({ file: null, line: lineNumber, message });
      }
    }
  }

  return { errors, warnings };
}

/** One-line summary for the status bar. */
export function describeCompile(summary: CompileSummary, ok: boolean): string {
  if (!ok) {
    const count = summary.errors.length;
    // An engine that never produced a log (a missing build directory, a binary
    // that would not start) parses as "no errors"; "0 errors" then reads as if
    // the compile succeeded. The log pane has the real reason.
    if (count === 0) return "see log";
    return count === 1 ? "1 error" : `${count} errors`;
  }
  // Warnings are not errors, so the wording keeps both facts visible.
  const warnings = summary.warnings.length;
  if (!warnings) return "No errors";
  return `No errors · ${warnings} warning${warnings === 1 ? "" : "s"}`;
}
