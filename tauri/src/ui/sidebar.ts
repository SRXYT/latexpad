/**
 * Collapsible project tree.
 *
 * The backend returns a flat, depth-annotated list; visibility is derived here
 * from which folders are expanded, so toggling a folder never re-reads the
 * disk and rows can animate in.
 */
import type { TreeEntry } from "../api";

export interface SidebarOptions {
  onOpen: (path: string) => void;
  onToggle: (path: string) => void;
}

/** Wire row clicks (open a file, fold a folder) on the already-rendered tree. */
export function mountSidebar(tree: HTMLElement, options: SidebarOptions) {
  return {
    render(rows: TreeEntry[], activePath: string | null, expanded: Set<string>): void {
      const visible: TreeEntry[] = [];
      // depth -> path of the folder that contains this depth
      const ancestors: string[] = [];

      for (const row of rows) {
        ancestors.length = row.depth;
        const hidden = ancestors.some((dir) => dir !== undefined && !expanded.has(dir));
        if (!hidden) visible.push(row);
        if (row.is_dir) ancestors[row.depth] = row.path;
      }

      tree.replaceChildren(
        ...visible.map((row) => {
          const el = document.createElement("button");
          el.type = "button";
          el.className = row.is_dir ? "tree-row dir" : "tree-row file";
          if (!row.is_dir && row.path === activePath) el.classList.add("active");
          el.style.paddingLeft = `${8 + row.depth * 14}px`;
          el.title = row.path;

          const marker = document.createElement("span");
          marker.className = "tree-marker";
          if (row.is_dir) marker.textContent = expanded.has(row.path) ? "▾" : "▸";
          el.append(marker);

          const name = document.createElement("span");
          name.className = "tree-name";
          name.textContent = row.name;
          el.append(name);

          if (!row.is_dir && !row.name.endsWith(".tex")) el.classList.add("other");

          el.addEventListener("click", () => {
            if (row.is_dir) options.onToggle(row.path);
            else options.onOpen(row.path);
          });
          return el;
        }),
      );
    },
  };
}
