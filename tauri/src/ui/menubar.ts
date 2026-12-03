/**
 * Menu bar: File / Edit / Insert / View / Format.
 *
 * Items are produced lazily each time a menu opens, so `checked` and
 * `disabled` always reflect current state without a re-render loop.
 */
export interface MenuItem {
  label?: string;
  hint?: string;
  run?: () => void;
  checked?: () => boolean;
  disabled?: () => boolean;
  separator?: boolean;
}

export interface Menu {
  label: string;
  items: () => MenuItem[];
}

export interface Menubar {
  close: () => void;
  /** Open a menu by index (used by the headless debug hooks). */
  open: (index: number) => void;
}

/**
 * Render the top-level buttons once and return the open/close handle that
 * keyboard shortcuts and the debug harness use.
 */
export function mountMenubar(root: HTMLElement, menus: Menu[]): Menubar {
  let openIndex = -1;
  let dropdown: HTMLElement | null = null;
  let activeButton: HTMLElement | null = null;

  const close = () => {
    if (dropdown) {
      dropdown.classList.remove("open");
      const node = dropdown;
      // Let the fade-out finish before removing the node.
      window.setTimeout(() => node.remove(), 120);
    }
    dropdown = null;
    activeButton?.classList.remove("active");
    activeButton = null;
    openIndex = -1;
  };

  const open = (index: number, button: HTMLElement) => {
    close();
    const menu = menus[index];
    const panel = document.createElement("div");
    panel.className = "menu-dropdown";

    for (const item of menu.items()) {
      if (item.separator) {
        const line = document.createElement("div");
        line.className = "menu-sep";
        panel.append(line);
        continue;
      }
      if (!item.label) continue;

      const row = document.createElement("button");
      row.type = "button";
      row.className = "menu-item";
      row.disabled = item.disabled?.() ?? false;

      const check = document.createElement("span");
      check.className = "menu-check";
      check.textContent = item.checked?.() ? "✓" : "";
      row.append(check);

      const label = document.createElement("span");
      label.className = "menu-label";
      label.textContent = item.label;
      row.append(label);

      if (item.hint) {
        const hint = document.createElement("span");
        hint.className = "menu-hint";
        hint.textContent = item.hint;
        row.append(hint);
      }

      row.addEventListener("click", () => {
        if (row.disabled) return;
        close();
        item.run?.();
      });
      panel.append(row);
    }

    root.append(panel);
    // Position under its button, clamped inside the window.
    const bounds = button.getBoundingClientRect();
    const rootBounds = root.getBoundingClientRect();
    panel.style.left = `${Math.min(bounds.left - rootBounds.left, window.innerWidth - 260)}px`;

    // Trigger the CSS animation on the next frame.
    requestAnimationFrame(() => panel.classList.add("open"));
    button.classList.add("active");
    dropdown = panel;
    activeButton = button;
    openIndex = index;
  };

  const render = () => {
    root.replaceChildren(
      ...menus.map((menu, index) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "menu-btn";
        button.textContent = menu.label;
        button.addEventListener("click", (event) => {
          event.stopPropagation();
          if (openIndex === index) close();
          else open(index, button);
        });
        button.addEventListener("mouseenter", () => {
          // Once a menu is open, hovering the others switches menus, like a
          // native menu bar.
          if (openIndex !== -1 && openIndex !== index) open(index, button);
        });
        return button;
      }),
    );
  };

  render();

  document.addEventListener("click", (event) => {
    if (!root.contains(event.target as Node)) close();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") close();
  });

  return {
    close,
    open: (index: number) => {
      const button = root.children[index] as HTMLElement | undefined;
      if (button) open(index, button);
    },
  };
}
