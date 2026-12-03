/**
 * Document tabs. One tab per open buffer; the dot marks unsaved changes.
 */
export interface TabDoc {
  path: string;
  name: string;
  dirty: boolean;
}

/**
 * Re-render the tab strip from the open documents. Tabs are rebuilt wholesale
 * because there are only ever a handful of them.
 */
export function renderTabs(
  host: HTMLElement,
  docs: TabDoc[],
  activePath: string | null,
  handlers: { select: (path: string) => void; close: (path: string) => void },
): void {
  host.replaceChildren(
    ...docs.map((doc) => {
      const tab = document.createElement("div");
      tab.className = "tab";
      if (doc.path === activePath) tab.classList.add("active");
      tab.title = doc.path;

      const name = document.createElement("span");
      name.className = "tab-name";
      name.textContent = doc.name;
      tab.append(name);

      if (doc.dirty) {
        const dot = document.createElement("span");
        dot.className = "tab-dot";
        dot.textContent = "•";
        tab.append(dot);
      }

      const close = document.createElement("button");
      close.type = "button";
      close.className = "tab-close";
      close.textContent = "×";
      close.title = "Close";
      close.addEventListener("click", (event) => {
        event.stopPropagation();
        handlers.close(doc.path);
      });
      tab.append(close);

      tab.addEventListener("click", () => handlers.select(doc.path));
      return tab;
    }),
  );
}
