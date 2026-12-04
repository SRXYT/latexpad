/**
 * Document tabs. One tab per open buffer; the dot marks unsaved changes.
 *
 * Tabs can be dragged to reorder them. The gesture is pointer-based rather than
 * HTML5 drag-and-drop: `draggable` fights the tab's own click-to-select (a
 * sloppy click starts a drag and swallows the click), and the webview gives no
 * drop feedback during an HTML5 drag. Here the strip shows an insertion edge
 * the moment a tab is dragged past its neighbour's midpoint, and the click that
 * ends a drag is dropped so a reorder never also changes the active document.
 */
export interface TabDoc {
  path: string;
  name: string;
  dirty: boolean;
}

/** How far a pointer must travel before a press becomes a drag, in pixels. */
const DRAG_THRESHOLD = 5;

/**
 * Re-render the tab strip from the open documents. Tabs are rebuilt wholesale
 * because there are only ever a handful of them.
 */
export function renderTabs(
  host: HTMLElement,
  docs: TabDoc[],
  activePath: string | null,
  handlers: {
    select: (path: string) => void;
    close: (path: string) => void;
    /** Move the tab for `path` next to `targetPath`, before or after it. */
    reorder: (path: string, targetPath: string, before: boolean) => void;
  },
): void {
  /** Set by a drag, so the click that follows it does not also select. */
  let draggedRecently = false;
  let drag: { path: string; startX: number; active: boolean; pointerId: number } | null = null;

  const clearEdges = (): void => {
    for (const tab of host.querySelectorAll<HTMLElement>(".tab")) {
      tab.classList.remove("drop-before", "drop-after");
    }
  };

  /** Where a drop at `clientX` would land, or null when the strip is empty. */
  const dropTarget = (clientX: number): { path: string; before: boolean } | null => {
    const tabs = [...host.querySelectorAll<HTMLElement>(".tab")];
    for (const tab of tabs) {
      const box = tab.getBoundingClientRect();
      if (clientX < box.left + box.width / 2) {
        return { path: tab.dataset.path ?? "", before: true };
      }
    }
    const last = tabs[tabs.length - 1];
    return last ? { path: last.dataset.path ?? "", before: false } : null;
  };

  const paint = (target: { path: string; before: boolean } | null): void => {
    clearEdges();
    if (!target) return;
    const tab = host.querySelector<HTMLElement>(
      `.tab[data-path="${CSS.escape(target.path)}"]`,
    );
    tab?.classList.add(target.before ? "drop-before" : "drop-after");
  };

  const stopDrag = (event: PointerEvent, commit: boolean): void => {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const moving = drag.active;
    const path = drag.path;
    drag = null;
    host.classList.remove("is-dragging");
    clearEdges();
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    if (!commit || !moving) return;
    const target = dropTarget(event.clientX);
    if (target && target.path !== path) handlers.reorder(path, target.path, target.before);
    // The browser still fires `click` for this gesture; swallow exactly one.
    draggedRecently = true;
    window.setTimeout(() => {
      draggedRecently = false;
    }, 0);
  };

  function onMove(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    if (!drag.active && Math.abs(event.clientX - drag.startX) < DRAG_THRESHOLD) return;
    if (!drag.active) {
      // A selection may already have begun before the threshold was crossed.
      window.getSelection()?.removeAllRanges();
    }
    drag.active = true;
    host.classList.add("is-dragging");
    paint(dropTarget(event.clientX));
  }

  function onUp(event: PointerEvent): void {
    stopDrag(event, true);
  }

  function onCancel(event: PointerEvent): void {
    stopDrag(event, false);
  }

  host.replaceChildren(
    ...docs.map((doc) => {
      const tab = document.createElement("div");
      tab.className = "tab";
      tab.dataset.path = doc.path;
      if (doc.path === activePath) tab.classList.add("active");
      tab.title = doc.path;
      // Native drag would pre-empt the pointer gesture above.
      tab.draggable = false;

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

      tab.addEventListener("pointerdown", (event) => {
        // Primary button only, and never when the press is on the close button:
        // dragging a tab must not start from the thing that closes it.
        if (event.button !== 0) return;
        if ((event.target as HTMLElement).closest(".tab-close")) return;
        // Suppress the compatibility mousedown: without this the webview starts
        // a text selection of the tab label as soon as the pointer moves, and
        // the drag paints a blue highlight over the strip.
        event.preventDefault();
        drag = { path: doc.path, startX: event.clientX, active: false, pointerId: event.pointerId };
        window.addEventListener("pointermove", onMove);
        window.addEventListener("pointerup", onUp);
        window.addEventListener("pointercancel", onCancel);
      });

      tab.addEventListener("click", () => {
        if (draggedRecently) return;
        handlers.select(doc.path);
      });
      return tab;
    }),
  );
}
