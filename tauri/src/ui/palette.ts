/**
 * Command palette: one box for everything the app can do or open.
 *
 * The list is assembled by the app (menus, files, headings, symbols, settings)
 * and handed over as flat items; this module owns only matching, grouping,
 * keyboard navigation and the overlay. Matching is a subsequence score rather
 * than a prefix test, so `cpr` finds "Compile" and `al` finds `\alpha`.
 */
export interface PaletteItem {
  kind: "command" | "file" | "section" | "symbol" | "setting";
  title: string;
  /** Secondary text: the menu it lives in, the folder, the shortcut… */
  meta?: string;
  /** Right-aligned shortcut hint, shown as a key cap. */
  hint?: string;
  run: () => void;
}

export interface PaletteHandles {
  backdrop: HTMLElement;
  input: HTMLInputElement;
  list: HTMLElement;
  hint: HTMLElement;
}

export interface PaletteSnapshot {
  open: boolean;
  query: string;
  selected: number;
  rows: { kind: string; title: string }[];
}

/** Order the groups always read in, whatever matched. */
const GROUPS: { kind: PaletteItem["kind"]; label: string }[] = [
  { kind: "command", label: "Commands" },
  { kind: "file", label: "Files" },
  { kind: "section", label: "Sections" },
  { kind: "symbol", label: "Symbols" },
  { kind: "setting", label: "Settings" },
];

/** Rows shown per group: all of them are shortcuts, so a short list wins. */
const LIMIT_TYPED = 6;
/** With no query the palette is a launcher: things you do, not thousands of glyphs. */
const LIMIT_IDLE: Record<PaletteItem["kind"], number> = {
  command: 12,
  file: 8,
  section: 8,
  symbol: 0,
  setting: 0,
};

interface Scored {
  item: PaletteItem;
  score: number;
  /** Indices into `item.title` that matched, for the highlight. */
  hits: number[];
}

/**
 * Subsequence match with a bias for word starts and runs of adjacent letters.
 *
 * A plain `includes` would fail the whole point ("cmp" → "Compile"); this
 * rewards the letters being in the right places rather than merely present.
 */
function fuzzy(query: string, text: string): { score: number; hits: number[] } | null {
  const q = query.toLowerCase().replace(/\s+/g, "");
  if (!q) return { score: 0, hits: [] };
  const t = text.toLowerCase();

  const hits: number[] = [];
  let score = 0;
  let from = 0;
  let last = -2;
  for (const ch of q) {
    let found = -1;
    for (let at = from; at < t.length; at += 1) {
      if (t[at] === ch) {
        found = at;
        break;
      }
    }
    if (found < 0) return null;
    // Word boundaries are where people aim: `\a` should beat a match in the middle.
    const boundary = found === 0 || /[\s/._·:\-\\]/.test(t[found - 1]);
    score += boundary ? 6 : 1;
    if (found === last + 1) score += 4;
    hits.push(found);
    last = found;
    from = found + 1;
  }
  // Shorter titles are better candidates at equal score.
  score -= Math.min(8, Math.floor(t.length / 14));
  return { score, hits };
}

export function mountPalette(handles: PaletteHandles) {
  let items: PaletteItem[] = [];
  let query = "";
  let rows: { item: PaletteItem; hits: number[] }[] = [];
  let selected = 0;
  let isOpen = false;
  /** Where focus was before opening, so dismissing returns the keyboard there. */
  let previousFocus: HTMLElement | null = null;

  /** Rank one group and keep the best few. */
  const rank = (kind: PaletteItem["kind"]): Scored[] => {
    const limit = query ? LIMIT_TYPED : LIMIT_IDLE[kind];
    if (limit === 0) return [];
    const matches: Scored[] = [];
    for (const item of items) {
      if (item.kind !== kind) continue;
      const haystack = item.meta ? `${item.title} ${item.meta}` : item.title;
      const result = fuzzy(query, haystack);
      if (!result) continue;
      // Only positions inside the title can be highlighted; meta matches still rank.
      matches.push({
        item,
        score: result.score,
        hits: result.hits.filter((at) => at < item.title.length),
      });
    }
    // With no query there is nothing to rank by, so keep the order the app
    // built them in — File first, which is where people start.
    if (query) {
      matches.sort((a, b) => b.score - a.score || a.item.title.length - b.item.title.length);
    }
    return matches.slice(0, limit);
  };

  const paintSelection = (scroll: boolean): void => {
    const buttons = [...handles.list.querySelectorAll<HTMLElement>(".palette-row")];
    buttons.forEach((button, index) => {
      const active = index === selected;
      button.classList.toggle("is-selected", active);
      button.setAttribute("aria-selected", String(active));
    });
    const current = buttons[selected];
    if (current) {
      current.setAttribute("aria-selected", "true");
      // The input keeps focus, so the selection has to be announced from there.
      handles.input.setAttribute("aria-activedescendant", current.id);
      if (scroll) current.scrollIntoView({ block: "nearest" });
    } else {
      handles.input.removeAttribute("aria-activedescendant");
    }
  };

  const render = (): void => {
    handles.list.replaceChildren();
    rows = [];
    let count = 0;

    for (const group of GROUPS) {
      const matches = rank(group.kind);
      if (!matches.length) continue;

      const head = document.createElement("div");
      head.className = "palette-group";
      head.textContent = group.label;
      handles.list.append(head);

      for (const match of matches) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "palette-row";
        button.dataset.kind = match.item.kind;
        button.id = `palette-row-${count}`;
        button.setAttribute("role", "option");

        const title = document.createElement("span");
        title.className = "palette-title";
        const hitSet = new Set(match.hits);
        let buffer = "";
        let highlight = false;
        const flush = (): void => {
          if (!buffer) return;
          const node = document.createElement("span");
          if (highlight) node.className = "palette-hit";
          node.textContent = buffer;
          title.append(node);
          buffer = "";
        };
        [...match.item.title].forEach((char, index) => {
          const inHit = hitSet.has(index);
          if (inHit !== highlight) {
            flush();
            highlight = inHit;
          }
          buffer += char;
        });
        flush();
        button.append(title);

        if (match.item.meta) {
          const meta = document.createElement("span");
          meta.className = "palette-meta";
          meta.textContent = match.item.meta;
          button.append(meta);
        }
        if (match.item.hint) {
          const hint = document.createElement("kbd");
          hint.className = "palette-hint";
          hint.textContent = match.item.hint;
          button.append(hint);
        }

        // No hover selection: the pointer must not move the keyboard cursor out
        // from under someone who is arrowing through the list. Hovering shows a
        // quiet tint from CSS only; a click still runs that row.
        const index = count;
        button.addEventListener("click", () => run(index));
        handles.list.append(button);
        rows.push({ item: match.item, hits: match.hits });
        count += 1;
      }
    }

    if (!count) {
      const empty = document.createElement("p");
      empty.className = "palette-empty";
      empty.textContent = query ? `Nothing matches “${query}”` : "Nothing to show yet";
      handles.list.append(empty);
    }

    selected = Math.min(selected, Math.max(0, rows.length - 1));
    paintSelection(true);
    handles.hint.textContent = rows.length
      ? `${rows.length} ${rows.length === 1 ? "result" : "results"} · ↑↓ or Tab move · Enter run · Esc close`
      : "Esc close";
  };

  const close = (): void => {
    isOpen = false;
    document.removeEventListener("keydown", onKeyDown, true);
    document.removeEventListener("mousedown", onMouseDown, true);
    handles.backdrop.hidden = true;
    handles.backdrop.classList.remove("is-open");
    handles.input.value = "";
    query = "";
    rows = [];
    selected = 0;
    handles.list.replaceChildren();
    // Without this, Escape drops focus to <body> and typing goes nowhere.
    if (previousFocus?.isConnected) previousFocus.focus();
    previousFocus = null;
  };

  const run = (index: number): void => {
    const row = rows[index];
    if (!row) return;
    // Close first: the action may open a dialog or move focus into the editor.
    close();
    row.item.run();
  };

  const open = (next: PaletteItem[]): void => {
    // Idempotent: the View menu can ask for an open palette too, and two
    // document listeners would run every key twice.
    document.removeEventListener("keydown", onKeyDown, true);
    document.removeEventListener("mousedown", onMouseDown, true);
    items = next;
    query = "";
    selected = 0;
    handles.input.value = "";
    handles.backdrop.hidden = false;
    render();
    // A frame between `hidden` and the class, so the fade and the blur animate in.
    requestAnimationFrame(() => {
      if (isOpen) handles.backdrop.classList.add("is-open");
    });
    isOpen = true;
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("mousedown", onMouseDown, true);
    previousFocus =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    handles.input.focus();
  };

  const setQuery = (text: string): void => {
    handles.input.value = text;
    query = text;
    selected = 0;
    render();
  };

  handles.input.addEventListener("input", () => setQuery(handles.input.value));
  /**
   * One key handler for the whole document while the palette is open.
   *
   * It has to be document-level, not input-level: hovering or clicking a row
   * can move focus off the input, and a Tab that reaches the editor indents a
   * line instead of moving the selection. Capture phase, so CodeMirror never
   * sees the key first.
   */
  const onKeyDown = (event: KeyboardEvent): void => {
    if (!isOpen) return;
    // Enter that commits an IME composition is not "run the selected command".
    if (event.isComposing || event.keyCode === 229) return;

    // Keys the palette owns. Claiming them for the whole document is the point:
    // with focus anywhere at all, a Tab that reaches the editor indents a line.
    // GTK reports Shift+Tab as `ISO_Left_Tab` rather than `Tab` + shiftKey, and
    // WebKitGTK passes that through — so both spellings are the same key here.
    const isTab = event.key === "Tab" || event.key === "ISO_Left_Tab" || event.code === "Tab";
    const backwards = event.shiftKey || event.key === "ISO_Left_Tab";
    const owned =
      event.key === "Escape" ||
      event.key === "Enter" ||
      isTab ||
      event.key === "ArrowDown" ||
      event.key === "ArrowUp" ||
      event.key === "PageDown" ||
      event.key === "PageUp";
    if (!owned) {
      // Anything else is typing: make sure it is the box that receives it.
      if (document.activeElement !== handles.input) handles.input.focus();
      return;
    }
    event.preventDefault();
    event.stopPropagation();

    if (event.key === "Escape") {
      close();
      return;
    }
    if (event.key === "Enter") {
      run(selected);
      return;
    }
    // Tab is the second pair of arrows: the focus never leaves the box, so the
    // browser's default (moving focus out of the palette) is never what is meant.
    if (isTab) {
      if (rows.length) {
        selected = (selected + (backwards ? -1 : 1) + rows.length) % rows.length;
        paintSelection(true);
      }
      handles.input.focus();
      return;
    }
    if (event.key === "ArrowDown") {
      selected = rows.length ? (selected + 1) % rows.length : 0;
      paintSelection(true);
      return;
    }
    if (event.key === "ArrowUp") {
      selected = rows.length ? (selected - 1 + rows.length) % rows.length : 0;
      paintSelection(true);
      return;
    }
    if (event.key === "PageDown") {
      selected = Math.min(rows.length - 1, selected + 8);
      paintSelection(true);
      return;
    }
    if (event.key === "PageUp") {
      selected = Math.max(0, selected - 8);
      paintSelection(true);
    }
  };

  const card = (): HTMLElement | null =>
    handles.backdrop.querySelector<HTMLElement>(".palette-card");

  /**
   * A press anywhere outside the card closes the palette, and a press on a row
   * never takes focus from the input — a focused button would send the next
   * keystroke to the page rather than to the list.
   */
  const onMouseDown = (event: MouseEvent): void => {
    if (!isOpen) return;
    const target = event.target as Node | null;
    const box = card();
    if (target && box && box.contains(target)) {
      if ((target as HTMLElement).closest(".palette-row")) event.preventDefault();
      return;
    }
    close();
  };


  return {
    open,
    close,
    run,
    setQuery,
    isOpen: () => isOpen,
    snapshot: (): PaletteSnapshot => ({
      open: isOpen,
      query,
      selected,
      rows: rows.map((row) => ({ kind: row.item.kind, title: row.item.title })),
    }),
  };
}
