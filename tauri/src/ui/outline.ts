/**
 * The document outline: every heading in the project, in reading order.
 *
 * Headings from different files are separated by the same small file header the
 * search results use, so a thesis split across `\input` files still reads as
 * one list without repeating the file name on every row.
 */
import type { OutlineEntry } from "../api";

export interface OutlineOptions {
  root: string;
  onPick: (entry: OutlineEntry) => void;
}

function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** `\section` → "§", `\subsection` → "§§" … compact enough for a narrow rail. */
function markerFor(entry: OutlineEntry): string {
  if (entry.command === "paragraph" || entry.command === "subparagraph") return "¶";
  if (entry.command === "part" || entry.command === "chapter") return "•";
  return entry.level <= 3 ? "§" : "§§";
}

export function renderOutline(host: HTMLElement, entries: OutlineEntry[], options: OutlineOptions): void {
  host.replaceChildren();

  if (entries.length === 0) {
    const empty = document.createElement("p");
    empty.className = "search-empty";
    empty.textContent = "No sections found. Headings come from \\part, \\chapter, \\section and their subsections.";
    host.append(empty);
    return;
  }

  let currentFile: string | null = null;
  for (const entry of entries) {
    if (entry.path !== currentFile) {
      currentFile = entry.path;
      const head = document.createElement("div");
      head.className = "search-file";
      const name = document.createElement("span");
      name.className = "search-file-name";
      name.textContent = baseName(entry.path);
      const dir = document.createElement("span");
      dir.className = "search-file-dir";
      const parent = entry.path.slice(0, Math.max(0, entry.path.length - baseName(entry.path).length - 1));
      dir.textContent = parent && parent !== options.root ? parent.replace(options.root, "").replace(/^[\\/]/, "") : "";
      head.append(name, dir);
      host.append(head);
    }

    const row = document.createElement("button");
    row.type = "button";
    row.className = `outline-row lvl-${entry.level}`;
    row.dataset.path = entry.path;
    row.dataset.line = String(entry.line);
    // Depth is a padding, not a nested list: the panel is 240 px wide and the
    // rows stay a flat, uniformly clickable column.
    row.style.paddingLeft = `${10 + (entry.level - 1) * 9}px`;
    row.title = `${baseName(entry.path)}:${entry.line} — ${entry.command}`;

    const marker = document.createElement("span");
    marker.className = "outline-cmd";
    marker.textContent = markerFor(entry);
    const title = document.createElement("span");
    title.className = "outline-title";
    title.textContent = entry.title;
    row.append(marker, title);

    row.addEventListener("click", () => options.onPick(entry));
    host.append(row);
  }
}

/** Mark the heading the editor was last sent to. */
export function markActiveOutline(host: HTMLElement, path: string, line: number): void {
  for (const row of host.querySelectorAll<HTMLElement>(".outline-row")) {
    row.classList.toggle("active", row.dataset.path === path && Number(row.dataset.line) === line);
  }
}
