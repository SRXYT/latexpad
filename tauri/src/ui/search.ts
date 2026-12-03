/**
 * Project search results, grouped by file.
 *
 * Rows are one per matching line, with the match highlighted in place. Long
 * lines are windowed around the match rather than trimmed at the end, so a hit
 * far down a paragraph is still readable in a 240 px column.
 */
import type { SearchHit } from "../api";

export interface SearchResultsOptions {
  /** Folder the search ran in, used to shorten paths. */
  root: string;
  /** Text that was searched for, highlighted as-is if it is found in a line. */
  query: string;
  onPick: (hit: SearchHit) => void;
}

/** Characters of preview shown either side of a match. */
const ROOM_BEFORE = 22;
const ROOM_AFTER = 52;

function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

function relativeDir(path: string, root: string): string {
  const parent = path.slice(0, Math.max(0, path.length - baseName(path).length - 1));
  if (!parent || parent === root) return "";
  if (parent.startsWith(`${root}/`) || parent.startsWith(`${root}\\`)) {
    return parent.slice(root.length + 1);
  }
  return parent;
}

/** A slice of `line` around `offset`, with ellipses and the offset adjusted. */
function windowAround(line: string, offset: number, length: number): { text: string; at: number } {
  const from = Math.max(0, offset - ROOM_BEFORE);
  const to = Math.min(line.length, offset + length + ROOM_AFTER);
  const text = (from > 0 ? "…" : "") + line.slice(from, to) + (to < line.length ? "…" : "");
  return { text, at: offset - from + (from > 0 ? 1 : 0) };
}

/** The row body: text before the match, the match, then the rest. */
function previewNode(hit: SearchHit, query: string): HTMLElement {
  const host = document.createElement("span");
  host.className = "search-text";

  // `column` counts from the start of the untrimmed line, `preview` has the
  // indent removed; both count UTF-16 units, so the subtraction is exact for
  // the spaces and tabs that make up the indent.
  const offset = Math.max(0, hit.column - 1 - hit.indent);
  const length = Math.max(1, hit.length);
  const shown = windowAround(hit.preview, offset, length);
  const before = shown.text.slice(0, shown.at);
  const match = shown.text.slice(shown.at, shown.at + length);
  const after = shown.text.slice(shown.at + length);

  if (before) host.append(document.createTextNode(before));
  const mark = document.createElement("mark");
  mark.textContent = match || query;
  host.append(mark);
  if (after) host.append(document.createTextNode(after));
  return host;
}

export function renderSearchResults(
  host: HTMLElement,
  hits: SearchHit[],
  options: SearchResultsOptions,
): void {
  host.replaceChildren();
  if (hits.length === 0) return;

  const groups = new Map<string, SearchHit[]>();
  for (const hit of hits) {
    const existing = groups.get(hit.path);
    if (existing) existing.push(hit);
    else groups.set(hit.path, [hit]);
  }

  for (const [path, rows] of groups) {
    const group = document.createElement("div");
    group.className = "search-group";

    const head = document.createElement("div");
    head.className = "search-file";
    const name = document.createElement("span");
    name.className = "search-file-name";
    name.textContent = baseName(path);
    const dir = document.createElement("span");
    dir.className = "search-file-dir";
    dir.textContent = relativeDir(path, options.root);
    const count = document.createElement("span");
    count.className = "search-file-count";
    const total = rows.reduce((sum, row) => sum + row.count, 0);
    count.textContent = String(total);
    head.append(name, dir, count);
    group.append(head);

    for (const hit of rows) {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "search-row";
      row.dataset.path = hit.path;
      row.dataset.line = String(hit.line);
      row.title = `${path}:${hit.line}`;

      const number = document.createElement("span");
      number.className = "search-line";
      number.textContent = String(hit.line);
      row.append(number, previewNode(hit, options.query));

      row.addEventListener("click", () => options.onPick(hit));
      group.append(row);
    }
    host.append(group);
  }
}

/** Mark the picked row, so the list says where the editor went. */
export function markActiveResult(host: HTMLElement, path: string, line: number): void {
  for (const row of host.querySelectorAll<HTMLElement>(".search-row")) {
    row.classList.toggle("active", row.dataset.path === path && Number(row.dataset.line) === line);
  }
}
