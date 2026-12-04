/**
 * LaTeX table builder: a small spec -> compilable tabular, and the dialog that
 * edits that spec with a live preview.
 *
 * The dialog reuses `openModal` from ./dialogs, so it inherits the themed card,
 * the backdrop, Escape-to-dismiss and the fade. Only the Insert button answers,
 * so it calls `close(false)`; Cancel dismisses with `close(true)`.
 *
 * New CSS classes the parent needs to add to styles.css (none exist yet):
 *   .table-wizard  dialog root: display:flex; flex-direction:column; gap:10px
 *   .tw-grid       compact rows (numbers, placement, rules, caption/label):
 *                  display:grid; gap:8px;
 *                  grid-template-columns:repeat(auto-fit, minmax(120px, 1fr))
 *   .tw-align      alignment row: display:flex; flex-wrap:wrap; gap:6px;
 *                  align-items:center
 *   .tw-align .field-input  the "All left/centre/right" select:
 *                  flex:0 1 128px; font-size:12px; padding:4px 8px
 *   .tw-align .btn  per-column segments: min-width:24px
 *   .tw-preview    <pre>: margin:0; padding:8px 10px; max-height:180px;
 *                  overflow:auto; background:var(--card, var(--panel-2));
 *                  border:1px solid var(--border); border-radius:8px;
 *                  font-family:var(--font-mono, ui-monospace, monospace);
 *                  font-size:12px; line-height:1.45; white-space:pre;
 *
 * Existing classes reused as-is: .field, .field-label, .field-input,
 * .modal-actions, .btn, .btn.ghost, .btn.primary, .btn.tiny.
 */
import { openModal } from "./dialogs";

export interface TableSpec {
  rows: number;
  cols: number;
  /** One character per column: l, c or r. Short strings cycle, long ones trim. */
  align: string;
  rules: { top: boolean; header: boolean; bottom: boolean };
  caption: string;
  label: string;
  float: boolean;
}

const MIN_COUNT = 1;
const MAX_COUNT = 20;

/** Keep rows/cols inside the range the dialog offers; NaN becomes the minimum. */
const clampCount = (value: number): number =>
  Number.isFinite(value) ? Math.min(MAX_COUNT, Math.max(MIN_COUNT, Math.round(value))) : MIN_COUNT;

/**
 * Pad or trim `align` to exactly `cols` characters, cycling the given pattern
 * ("lcr" for four columns becomes "lcrl") and ignoring anything that is not
 * l/c/r. An empty string means left-aligned columns.
 */
function normalizeAlign(align: string, cols: number): string {
  const chars = [...align].filter((ch) => ch === "l" || ch === "c" || ch === "r");
  if (chars.length === 0) return "l".repeat(cols);

  let out = "";
  for (let index = 0; index < cols; index += 1) out += chars[index % chars.length];
  return out;
}

/** TeX specials, including the ones that would otherwise open math mode. */
const TEXT_ESCAPES: Record<string, string> = {
  "\\": "\\textbackslash{}",
  "&": "\\&",
  "%": "\\%",
  "$": "\\$",
  "#": "\\#",
  "_": "\\_",
  "{": "\\{",
  "}": "\\}",
  "~": "\\textasciitilde{}",
  "^": "\\textasciicircum{}",
};

/** Escape caption text in one pass, so the braces we add are not re-escaped. */
function escapeText(value: string): string {
  return value.replace(/[\\&%$#_{}~^]/g, (ch) => TEXT_ESCAPES[ch] ?? ch);
}

/** Labels are keys, not prose: drop characters that break `\label`/`\ref`. */
function sanitizeLabel(value: string): string {
  return value.replace(/[{}\\%#$~^&\s]/g, "");
}

const columnLetter = (index: number): string => String.fromCharCode(65 + index);

/**
 * Build the LaTeX for `spec`.
 *
 * With `float` the tabular is wrapped in a `table` float with `\centering` and
 * the caption/label (when given); without it the bare tabular is returned, so
 * caption and label are omitted as they would be invalid outside a float.
 *
 * Rules are booktabs-style when at least one of top/header/bottom is on. With
 * all three off the table falls back to a single plain `\hline` under the
 * header row, the same shape as the Insert > Table snippet. Placeholder cells
 * are letters in the header and an increasing counter in the body.
 */
export function tableLatex(spec: TableSpec): string {
  const cols = clampCount(spec.cols);
  const rows = clampCount(spec.rows);
  const align = normalizeAlign(spec.align, cols);
  const booktabs = spec.rules.top || spec.rules.header || spec.rules.bottom;

  const base = spec.float ? "  " : "";
  const inner = base + "  ";
  const lines: string[] = [];

  if (spec.float) lines.push("\\begin{table}[h]", "  \\centering");
  lines.push(`${base}\\begin{tabular}{${align}}`);

  if (spec.rules.top) lines.push(`${inner}\\toprule`);

  const header = Array.from({ length: cols }, (_, index) => columnLetter(index));
  lines.push(`${inner}${header.join(" & ")} \\\\`);

  if (spec.rules.header) lines.push(`${inner}\\midrule`);
  else if (!booktabs) lines.push(`${inner}\\hline`);

  let cell = 1;
  for (let row = 0; row < rows; row += 1) {
    const values: string[] = [];
    for (let col = 0; col < cols; col += 1) values.push(String(cell++));
    lines.push(`${inner}${values.join(" & ")} \\\\`);
  }

  if (spec.rules.bottom) lines.push(`${inner}\\bottomrule`);
  lines.push(`${base}\\end{tabular}`);

  if (spec.float) {
    const caption = escapeText(spec.caption.replace(/\s+/g, " ").trim());
    const label = sanitizeLabel(spec.label).trim();
    if (caption) lines.push(`  \\caption{${caption}}`);
    if (label) lines.push(`  \\label{${label}}`);
    lines.push("\\end{table}");
  }

  return lines.join("\n");
}

const ALIGN_CYCLE: Record<string, string> = { l: "c", c: "r", r: "l" };
const ALIGN_NAMES: Record<string, string> = { l: "left", c: "centre", r: "right" };

/** Enter belongs to the field being edited, never to the dialog's Insert. */
function blockEnter(input: HTMLElement): void {
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") event.preventDefault();
  });
}

/**
 * Open the table wizard. `onInsert` receives the LaTeX when the Insert button
 * is used; dismissing the dialog (Escape, backdrop, Cancel, Close) does not
 * call it.
 */
export function openTableWizard(
  onInsert: (latex: string) => void,
  initial: Partial<TableSpec> = {},
): void {
  let colCount = clampCount(initial.cols ?? 3);
  let rowCount = clampCount(initial.rows ?? 3);
  const alignChars = normalizeAlign(initial.align ?? "", colCount).split("");
  const ruleState = {
    top: initial.rules?.top ?? true,
    header: initial.rules?.header ?? true,
    bottom: initial.rules?.bottom ?? true,
  };

  openModal("Table", (body, close) => {
    const root = document.createElement("div");
    root.className = "table-wizard";

    /** Everything the preview and the Insert button need, read from the live UI. */
    function snapshot(): TableSpec {
      return {
        rows: rowCount,
        cols: colCount,
        align: alignChars.join(""),
        rules: { ...ruleState },
        caption: captionInput.value,
        label: labelInput.value,
        float: placement.value === "float",
      };
    }

    // --- numbers and placement: three controls on one line -----------------

    const grid = document.createElement("div");
    grid.className = "tw-grid";

    const rowsField = document.createElement("label");
    rowsField.className = "field";
    const rowsLabel = document.createElement("span");
    rowsLabel.className = "field-label";
    rowsLabel.textContent = "Rows";
    const rowsInput = document.createElement("input");
    rowsInput.className = "field-input";
    rowsInput.type = "number";
    rowsInput.min = String(MIN_COUNT);
    rowsInput.max = String(MAX_COUNT);
    rowsInput.step = "1";
    rowsInput.value = String(rowCount);
    rowsInput.addEventListener("input", () => {
      const value = rowsInput.valueAsNumber;
      if (!Number.isFinite(value)) return;
      rowCount = clampCount(value);
      render();
    });
    rowsInput.addEventListener("change", () => {
      rowsInput.value = String(rowCount);
    });
    blockEnter(rowsInput);
    rowsField.append(rowsLabel, rowsInput);

    const colsField = document.createElement("label");
    colsField.className = "field";
    const colsLabel = document.createElement("span");
    colsLabel.className = "field-label";
    colsLabel.textContent = "Columns";
    const colsInput = document.createElement("input");
    colsInput.className = "field-input";
    colsInput.type = "number";
    colsInput.min = String(MIN_COUNT);
    colsInput.max = String(MAX_COUNT);
    colsInput.step = "1";
    colsInput.value = String(colCount);
    colsInput.addEventListener("input", () => {
      const value = colsInput.valueAsNumber;
      if (!Number.isFinite(value)) return;
      resizeAlign(clampCount(value));
      rebuildAlign();
      render();
    });
    colsInput.addEventListener("change", () => {
      colsInput.value = String(colCount);
    });
    blockEnter(colsInput);
    colsField.append(colsLabel, colsInput);

    const placementField = document.createElement("label");
    placementField.className = "field";
    const placementLabel = document.createElement("span");
    placementLabel.className = "field-label";
    placementLabel.textContent = "Placement";
    const placement = document.createElement("select");
    placement.className = "field-input";
    for (const [value, text] of [
      ["float", "Float [h]"],
      ["bare", "Bare tabular"],
    ] as const) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = text;
      placement.append(option);
    }
    placement.value = initial.float === false ? "bare" : "float";
    placement.addEventListener("change", render);
    placementField.append(placementLabel, placement);

    grid.append(rowsField, colsField, placementField);

    // --- alignment: one cycling button per column --------------------------

    const alignRow = document.createElement("div");
    alignRow.className = "tw-align";
    const alignLabel = document.createElement("span");
    alignLabel.className = "field-label";
    alignLabel.textContent = "Alignment";
    const alignPreset = document.createElement("select");
    alignPreset.className = "field-input";
    alignPreset.title = "Set every column at once";
    alignPreset.setAttribute("aria-label", "Set every column's alignment");
    for (const [value, text] of [
      ["l", "All left"],
      ["c", "All centre"],
      ["r", "All right"],
      ["mixed", "Mixed"],
    ] as const) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = text;
      alignPreset.append(option);
    }
    const alignButtons = document.createElement("div");
    alignButtons.className = "tw-align";
    alignButtons.setAttribute("role", "group");
    alignButtons.setAttribute("aria-label", "Column alignment, click a column to cycle l / c / r");
    alignRow.append(alignLabel, alignPreset, alignButtons);

    /** Grow or shrink the per-column alignment string, cycling the old pattern. */
    const resizeAlign = (target: number): void => {
      if (alignChars.length === 0) alignChars.push("l");
      const source = [...alignChars];
      for (let index = alignChars.length; index < target; index += 1) {
        alignChars.push(source[index % source.length]);
      }
      alignChars.length = target;
      colCount = target;
    };

    /** The preset shows a value only while every column agrees, else "Mixed". */
    const uniformAlign = (): string => {
      const first = alignChars[0] ?? "l";
      return alignChars.every((char) => char === first) ? first : "mixed";
    };

    const describeAlign = (button: HTMLButtonElement, index: number, char: string): void => {
      const name = ALIGN_NAMES[char] ?? "left";
      button.textContent = char;
      button.title = `Column ${index + 1}: ${name} — click to cycle`;
      button.setAttribute(
        "aria-label",
        `Column ${index + 1} alignment: ${name}. Activate to cycle l, c, r.`,
      );
    };

    const rebuildAlign = (): void => {
      alignButtons.replaceChildren(
        ...alignChars.map((char, index) => {
          const button = document.createElement("button");
          button.type = "button";
          button.className = "btn tiny ghost";
          describeAlign(button, index, char);
          button.addEventListener("click", () => {
            const next = ALIGN_CYCLE[alignChars[index]] ?? "l";
            alignChars[index] = next;
            describeAlign(button, index, next);
            alignPreset.value = uniformAlign();
            render();
          });
          return button;
        }),
      );
      alignPreset.value = uniformAlign();
    };

    alignPreset.addEventListener("change", () => {
      const value = alignPreset.value;
      if (value === "l" || value === "c" || value === "r") {
        for (let index = 0; index < alignChars.length; index += 1) alignChars[index] = value;
      }
      rebuildAlign();
      render();
    });

    // --- rules: three checkboxes ------------------------------------------

    const rulesGrid = document.createElement("div");
    rulesGrid.className = "tw-grid";
    const ruleBox = (key: "top" | "header" | "bottom", text: string): HTMLLabelElement => {
      const wrap = document.createElement("label");
      const box = document.createElement("input");
      box.type = "checkbox";
      box.checked = ruleState[key];
      box.addEventListener("change", () => {
        ruleState[key] = box.checked;
        render();
      });
      wrap.append(box, document.createTextNode(` ${text}`));
      return wrap;
    };
    rulesGrid.append(
      ruleBox("top", "Top rule"),
      ruleBox("header", "Header rule"),
      ruleBox("bottom", "Bottom rule"),
    );

    // --- caption and label -------------------------------------------------

    const metaGrid = document.createElement("div");
    metaGrid.className = "tw-grid";

    const captionField = document.createElement("label");
    captionField.className = "field";
    const captionLabel = document.createElement("span");
    captionLabel.className = "field-label";
    captionLabel.textContent = "Caption";
    const captionInput = document.createElement("input");
    captionInput.className = "field-input";
    captionInput.type = "text";
    captionInput.placeholder = "Results";
    captionInput.value = initial.caption ?? "";
    captionInput.addEventListener("input", render);
    blockEnter(captionInput);
    captionField.append(captionLabel, captionInput);

    const labelField = document.createElement("label");
    labelField.className = "field";
    const labelCaption = document.createElement("span");
    labelCaption.className = "field-label";
    labelCaption.textContent = "Label";
    const labelInput = document.createElement("input");
    labelInput.className = "field-input";
    labelInput.type = "text";
    labelInput.placeholder = "tab:results";
    labelInput.value = initial.label ?? "";
    labelInput.addEventListener("input", render);
    blockEnter(labelInput);
    labelField.append(labelCaption, labelInput);

    metaGrid.append(captionField, labelField);

    // --- live preview ------------------------------------------------------

    const previewBlock = document.createElement("div");
    previewBlock.className = "field";
    const previewLabel = document.createElement("span");
    previewLabel.className = "field-label";
    previewLabel.textContent = "Preview";
    const preview = document.createElement("pre");
    preview.className = "tw-preview";
    previewBlock.append(previewLabel, preview);

    function render(): void {
      preview.textContent = tableLatex(snapshot());
    }

    // --- actions -----------------------------------------------------------

    const actions = document.createElement("div");
    actions.className = "modal-actions";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "btn ghost";
    cancel.textContent = "Cancel";
    const insert = document.createElement("button");
    insert.type = "button";
    insert.className = "btn primary";
    insert.textContent = "Insert";

    cancel.addEventListener("click", () => close(true));
    insert.addEventListener("click", () => {
      const latex = tableLatex(snapshot());
      close(false);
      onInsert(latex);
    });
    actions.append(cancel, insert);

    root.append(grid, alignRow, rulesGrid, metaGrid, previewBlock, actions);
    body.append(root);

    rebuildAlign();
    render();
    rowsInput.focus();
    rowsInput.select();
  });
}
