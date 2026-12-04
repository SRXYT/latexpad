/**
 * Context menu: the one popup shared by the tab strip, the file tree, the
 * editor and the PDF pane.
 *
 * A menu is not a dialog — nothing is trapped, it sits at the pointer, and a
 * press, scroll or keystroke anywhere else dismisses it — so it shares none of
 * the modal machinery. Only one may be open at a time, which makes the open
 * instance module state instead of a handle every caller has to carry around
 * and eventually forget to close.
 *
 * Surface classes, styled by the parent sheet; keep in sync with styles.css:
 *   .ctx-menu  .ctx-item  .ctx-item.is-active  .ctx-item.is-disabled
 *   .ctx-item.is-danger  .ctx-label  .ctx-hint  .ctx-check  .ctx-sep
 * `.ctx-menu` must also carry `user-select: none`: a drag across a label would
 * otherwise select the menu's own text and leave that selection behind after
 * the menu is gone.
 */
export interface MenuItem {
  label: string;
  /** Right-aligned shortcut or modifier text, muted. */
  hint?: string;
  /** Destructive action: drawn in the error colour. */
  danger?: boolean;
  disabled?: boolean;
  checked?: boolean;
  run?: () => void;
}

export type MenuEntry = MenuItem | { separator: true };

interface Row {
  item: MenuItem;
  node: HTMLButtonElement;
  /** Not disabled: the only rows the arrow keys may land on. */
  usable: boolean;
}

/** Gap kept between the menu and the window edges. */
const EDGE = 8;

/** The open menu, if there is one. */
let current: { node: HTMLElement; close: () => void } | null = null;

export function contextMenuOpen(): boolean {
  return current !== null;
}

export function closeContextMenu(): void {
  current?.close();
}

export function showContextMenu(options: {
  x: number;
  y: number;
  items: MenuEntry[];
  ariaLabel?: string;
}): void {
  closeContextMenu();

  // Captured before the rows take focus, so Escape can put the keyboard back
  // where the menu found it (editor, tab, tree node).
  const previousFocus =
    document.activeElement instanceof HTMLElement ? document.activeElement : null;

  const rows: Row[] = [];
  let active = -1;
  let closed = false;

  const menu = document.createElement("div");
  menu.className = "ctx-menu";
  menu.setAttribute("role", "menu");
  if (options.ariaLabel) menu.setAttribute("aria-label", options.ariaLabel);
  // `left`/`top` below are viewport coordinates, so the box must not end up
  // positioned against whichever ancestor happens to be relative.
  menu.style.position = "fixed";

  for (const entry of options.items) {
    if ("separator" in entry) {
      const line = document.createElement("div");
      line.className = "ctx-sep";
      line.setAttribute("role", "separator");
      menu.append(line);
      continue;
    }

    const node = document.createElement("button");
    node.type = "button";
    node.className = "ctx-item";
    node.setAttribute("role", "menuitem");
    // Reachable only through the menu's own keys: a Tab that lands inside a
    // menu has to be undone before the page is usable again.
    node.tabIndex = -1;
    node.disabled = entry.disabled === true;
    if (node.disabled) node.classList.add("is-disabled");
    if (entry.danger) node.classList.add("is-danger");

    // Always rendered, so labels line up whether or not anything is checked.
    const check = document.createElement("span");
    check.className = "ctx-check";
    check.textContent = entry.checked ? "✓" : "";
    node.append(check);

    const label = document.createElement("span");
    label.className = "ctx-label";
    label.textContent = entry.label;
    node.append(label);

    if (entry.hint) {
      const hint = document.createElement("span");
      hint.className = "ctx-hint";
      hint.textContent = entry.hint;
      node.append(hint);
    }

    const index = rows.length;
    node.addEventListener("mouseenter", () => {
      if (!closed && !node.disabled) setActive(index, false);
    });
    node.addEventListener("click", () => run(index));

    menu.append(node);
    rows.push({ item: entry, node, usable: !node.disabled });
  }

  const paint = (): void => {
    rows.forEach((row, index) => row.node.classList.toggle("is-active", index === active));
  };

  /**
   * Move the highlight to `index`. Hover passes `takeFocus: false`: a pointer
   * drifting over the menu must not pull the keyboard out from under someone
   * who is arrowing through it. Highlight and focus may therefore sit on
   * different rows for a moment, and the next arrow key settles it by moving
   * on from the highlighted row rather than from the focused one.
   */
  const setActive = (index: number, takeFocus: boolean): void => {
    active = index;
    paint();
    if (index < 0) return;
    const node = rows[index]?.node;
    if (takeFocus && node) node.focus({ preventScroll: true });
  };

  const firstUsable = (): number => rows.findIndex((row) => row.usable);

  const lastUsable = (): number => {
    for (let index = rows.length - 1; index >= 0; index -= 1) {
      if (rows[index].usable) return index;
    }
    return -1;
  };

  /** Next usable row in `direction`, wrapping: the ends are not dead stops. */
  const step = (direction: 1 | -1): number => {
    if (!rows.length) return -1;
    // From "nothing highlighted", up means the last row rather than the
    // second to last.
    let index = active < 0 ? (direction === 1 ? -1 : rows.length) : active;
    for (let tries = 0; tries < rows.length; tries += 1) {
      index = (index + direction + rows.length) % rows.length;
      if (rows[index].usable) return index;
    }
    return active;
  };

  const close = (): void => {
    if (closed) return;
    closed = true;
    if (current?.node === menu) current = null;
    document.removeEventListener("keydown", onKeyDown, true);
    document.removeEventListener("pointerdown", onPointerDown, true);
    window.removeEventListener("blur", close);
    window.removeEventListener("resize", close);
    window.removeEventListener("wheel", onWheel, true);
    window.removeEventListener("scroll", onScroll, true);

    // Removing the focused node would drop focus to <body>, where the next
    // keystroke goes nowhere: hand it back to where the menu took it from.
    const hadFocus = menu.contains(document.activeElement);
    menu.remove();
    if (hadFocus && previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
  };

  const run = (index: number): void => {
    const row = rows[index];
    if (closed || !row || !row.usable) return;
    // Close first: the action may open a dialog or move focus into the editor,
    // and neither wants a menu still pinned over it.
    close();
    row.item.run?.();
  };

  const onPointerDown = (event: PointerEvent): void => {
    const target = event.target;
    // Presses inside belong to the rows; everything else dismisses.
    if (target instanceof Node && menu.contains(target)) return;
    close();
  };

  const onWheel = (event: WheelEvent): void => {
    // Scrolling the menu itself is not a dismissal — a long menu has to be
    // reachable — but anything behind it has moved, so its anchor is gone.
    if (event.target instanceof Node && menu.contains(event.target)) return;
    close();
  };

  const onScroll = (event: Event): void => {
    if (event.target instanceof Node && menu.contains(event.target)) return;
    close();
  };

  /**
   * One document-level handler while the menu is open, in the capture phase so
   * the editor never sees an arrow key first. The keys are claimed whenever
   * the menu is open, not only when a row has focus: hover leaves focus where
   * it was, and Enter must still run whatever is highlighted.
   */
  const onKeyDown = (event: KeyboardEvent): void => {
    if (closed) return;
    // Enter that commits an IME composition is text, not a command.
    if (event.isComposing || event.keyCode === 229) return;

    const key = event.key;
    if (key === "Escape") {
      // Consumed, not merely handled: an Escape that keeps travelling also
      // closes the editor's completion popup or a parent dialog.
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    if (key === "Tab") {
      // Not a menu key. Close, then let the browser tab on from the element
      // `close` has just given focus back to.
      close();
      return;
    }

    const space = key === " " || key === "Spacebar";
    const owned =
      key === "Enter" ||
      space ||
      key === "ArrowDown" ||
      key === "ArrowUp" ||
      key === "Home" ||
      key === "End";
    if (!owned) return;
    event.preventDefault();
    event.stopPropagation();

    if (key === "Enter" || space) run(active);
    else if (key === "Home") setActive(firstUsable(), true);
    else if (key === "End") setActive(lastUsable(), true);
    else if (key === "ArrowDown") setActive(step(1), true);
    else setActive(step(-1), true);
  };

  document.body.append(menu);

  const bounds = menu.getBoundingClientRect();
  // Rounded up: a fractional width would leave the right edge a pixel past the
  // window even after the clamp.
  const width = Math.ceil(bounds.width);
  const height = Math.ceil(bounds.height);
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;

  // Flip above the pointer rather than open downwards into nothing, then clamp
  // both axes — which also covers a window too short to hold it either side.
  let top = options.y;
  if (top + height > viewportHeight - EDGE) top = options.y - height;
  top = Math.max(EDGE, Math.min(top, viewportHeight - height - EDGE));

  let left = options.x;
  if (left + width > viewportWidth - EDGE) left = viewportWidth - width - EDGE;
  left = Math.max(EDGE, left);

  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;

  document.addEventListener("keydown", onKeyDown, true);
  // pointerdown, not click: the menu has to be gone before the press lands, so
  // a click in the editor still puts the caret where it was aimed.
  document.addEventListener("pointerdown", onPointerDown, true);
  window.addEventListener("blur", close);
  window.addEventListener("resize", close);
  window.addEventListener("wheel", onWheel, { capture: true, passive: true });
  window.addEventListener("scroll", onScroll, true);

  current = { node: menu, close };

  // No entrance animation and no first-frame trick: the element is measured,
  // placed and focused inside this one task, so the frame that paints it
  // paints it where it belongs.
  setActive(firstUsable(), true);
}
