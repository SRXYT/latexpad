/**
 * Recent projects: the folders the app has opened, plus the picker that reopens
 * them.
 *
 * Persistence is the recipe from settings.ts — one versioned localStorage key,
 * and a value left by an older or half-written build is not an error: the list
 * starts empty and the bad value is replaced.
 *
 * The dialog adds these classes for styles.css (the modal shell supplies the
 * rest of the chrome):
 *   .recent-list    the column of entries
 *   .recent-row     one entry: a full-width button (name, path, Remove)
 *   .recent-name    folder name in the app font, never shrinks
 *   .recent-path    full path in var(--muted), ellipsised from the LEFT
 *                   (`direction: rtl; text-align: left` is the usual trick)
 *   .recent-remove  the small "Remove" button at the row's trailing edge
 *   .recent-empty   "No projects opened yet"
 */
import { openModal } from "./dialogs";

export interface RecentProject {
  path: string;
  name: string;
  openedAt: number;
}

// Versioned like settings.ts: a shape change must not resurrect old rows.
const KEY = "latexpad.recent.v1";

/** Eight is what the dialog shows without scrolling on a laptop. */
const MAX = 8;

/** Last path segment, whichever separator the desktop writes. */
function nameOf(path: string): string {
  // Folder paths frequently arrive with a trailing separator, and a Windows
  // build stores backslashes; both are noise before the final segment.
  const parts = path.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/** A stored row is only usable if every field survived; older builds wrote less. */
function isProject(value: unknown): value is RecentProject {
  if (typeof value !== "object" || value === null) return false;
  const entry = value as Partial<RecentProject>;
  return (
    typeof entry.path === "string" &&
    entry.path.length > 0 &&
    typeof entry.name === "string" &&
    entry.name.length > 0 &&
    typeof entry.openedAt === "number" &&
    Number.isFinite(entry.openedAt)
  );
}

/** Keep the first (therefore newest) row per path. */
function dedupe(projects: RecentProject[]): RecentProject[] {
  const seen = new Set<string>();
  return projects.filter((project) => {
    if (seen.has(project.path)) return false;
    seen.add(project.path);
    return true;
  });
}

function write(projects: RecentProject[]): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(projects));
  } catch {
    // Full quota or a locked-down webview: the list still works for this
    // session, it just does not survive a restart.
  }
}

function read(): RecentProject[] {
  let raw: string | null;
  try {
    raw = localStorage.getItem(KEY);
  } catch {
    return []; // storage unavailable: nothing remembered, nothing thrown
  }
  if (!raw) return [];

  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) throw new Error("recent projects is not a list");
    // Re-validate and re-sort the rows: the value can come from a build with a
    // different shape, and one bad or duplicated row must not poison the list.
    const projects = dedupe(
      parsed.filter(isProject).sort((a, b) => b.openedAt - a.openedAt),
    ).slice(0, MAX);
    // The stored value disagreed with what we can use (bad row, duplicate,
    // over the cap), so replace it rather than leaving the mismatch to surprise
    // the next read.
    if (projects.length !== parsed.length) write(projects);
    return projects;
  } catch {
    // Corrupt JSON is overwritten, not merely ignored: leaving it in place
    // would make every later read parse the same garbage.
    write([]);
    return [];
  }
}

/** The remembered projects, newest first. Empty when nothing survives validation. */
export function recentProjects(): RecentProject[] {
  return read();
}

/** Record a project as just opened: moved to the front, deduplicated, capped. */
export function rememberProject(path: string): void {
  const clean = path.trim();
  if (!clean) return;

  // Reopening a project moves it to the top instead of adding a second row, so
  // the list is an order of use and the cap drops the least recent.
  const rest = read().filter((project) => project.path !== clean);
  write(
    [{ path: clean, name: nameOf(clean), openedAt: Date.now() }, ...rest].slice(0, MAX),
  );
}

/** Drop one project from the list. Unknown paths are a no-op. */
export function forgetProject(path: string): void {
  write(read().filter((project) => project.path !== path));
}

/** Modal picker: a row per project, with removal that keeps the dialog open. */
export function openRecentDialog(onPick: (path: string) => void): void {
  openModal("Recent projects", (body, close) => {
    const list = document.createElement("div");
    list.className = "recent-list";
    body.append(list);

    /**
     * Rebuild the list in place. Hiding a row is not a reason to close the
     * dialog, so no second openModal call re-renders it for us; the entry index
     * carries focus across the rebuild so repeated removals stay keyboard-usable.
     */
    const paint = (focusIndex = 0): void => {
      const projects = recentProjects();
      list.replaceChildren();

      if (projects.length === 0) {
        const empty = document.createElement("p");
        empty.className = "recent-empty";
        empty.tabIndex = -1;
        empty.textContent = "No projects opened yet";
        list.append(empty);
        // The row that had focus is gone; land on the message instead of <body>.
        empty.focus();
        return;
      }

      const target = Math.min(focusIndex, projects.length - 1);
      projects.forEach((project, index) => {
        const row = document.createElement("button");
        row.type = "button";
        row.className = "recent-row";
        row.title = project.path;
        // Without this the accessible name is the concatenated row text, which
        // ends in "Remove" — the picker would read as a delete button.
        row.setAttribute("aria-label", `${project.name} — ${project.path}`);

        const name = document.createElement("span");
        name.className = "recent-name";
        name.textContent = project.name;

        const path = document.createElement("span");
        path.className = "recent-path";
        path.textContent = project.path;

        const remove = document.createElement("button");
        remove.type = "button";
        // The app's own ghost button: a bare <button> with only padding set
        // rendered as the webview's default grey chip, which read as a foreign
        // control inside the dialog.
        remove.className = "btn tiny ghost recent-remove";
        remove.textContent = "Remove";
        remove.setAttribute("aria-label", `Remove ${project.name} from recent projects`);
        // The row opens a project; a remove must not also open the one it just
        // forgot, so it swallows the click on its way up.
        remove.addEventListener("click", (event) => {
          event.stopPropagation();
          forgetProject(project.path);
          paint(index);
        });

        row.append(name, path, remove);
        row.addEventListener("click", () => {
          // Close first: the caller may open a document, and the fade should
          // already be running behind it.
          close(false);
          onPick(project.path);
        });

        list.append(row);
        if (index === target) row.focus();
      });
    };

    paint();
  });
}
