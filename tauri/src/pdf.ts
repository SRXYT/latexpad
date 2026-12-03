/**
 * PDF preview built on pdf.js.
 *
 * The PDF arrives from Rust as base64 (a few MB at most) so the webview never
 * needs filesystem access. Pages are rendered to canvases; clicks are converted
 * back into PDF points so the Rust side can do a SyncTeX reverse lookup.
 */
import * as pdfjs from "pdfjs-dist";
import type { PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

/** One word (or formula) picked out of the PDF's text layer. */
export interface WordHit {
  /** "word" for prose, "math" for an equation or inline formula. */
  kind: "word" | "math";
  /** The word as printed on the page (for math: the run of symbols). */
  word: string;
  /** Word box in PDF points, origin top-left. */
  rect: { x: number; y: number; width: number; height: number };
  /** Where the word sits across its printed line, 0 (start) … 1 (end). */
  ratio: number;
  /** Up to two words on each side, used to pick the right occurrence. */
  context: string[];
}

/**
 * Called on double-click. `hit` is null when the point carries no text (a
 * picture, for instance), in which case `point` is the PDF position clicked.
 */
export type WordPickHandler = (
  page: number,
  hit: WordHit | null,
  point: { x: number; y: number },
) => void;

/** The subset of pdf.js text items this module needs. */
interface PdfTextItem {
  str: string;
  /** Font name, which is how maths is told apart from prose. */
  fontName: string;
  /** Text matrix: [a, b, c, d, e, f] in PDF user space (y up). */
  transform: number[];
  /** Advance width in PDF points. */
  width: number;
  /** Em height in PDF points. */
  height: number;
}

interface PageView {
  page: number;
  element: HTMLDivElement;
  /** CSS pixels per PDF point. */
  scale: number;
  /** Page size in PDF points (the scale-1 viewport). */
  points: { width: number; height: number };
  overlay: HTMLDivElement;
  /** Text layer, loaded the first time a word is picked. */
  text: PdfTextItem[] | null;
}

export class PdfPane {
  private doc: PDFDocumentProxy | null = null;
  private pages: PageView[] = [];
  private renderToken = 0;
  /** Percentage, or one of the fit modes. */
  private zoom: number | "fit-width" | "fit-height" = "fit-width";
  /** Last effective zoom, used to step in/out and to label the button. */
  private percent = 100;
  /** Pages live in their own element so a zoom animation can scale them as one. */
  private readonly stack: HTMLDivElement;
  /** Scale applied on top of the rendered pages while a zoom animates (1 = settled). */
  private animScale = 1;
  private animFrame = 0;
  private settleTimer = 0;
  /** True between the first animation frame and the settled swap. */
  private animating = false;
  /** Hides the last flash/outline. */
  private flashTimer = 0;

  constructor(
    private readonly container: HTMLElement,
    /** Called whenever the effective zoom changes (fit modes move with the pane). */
    private readonly onZoom?: (percent: number) => void,
    /** Called on double-click with the word under the pointer. */
    private readonly onWordPick?: WordPickHandler,
  ) {
    this.stack = document.createElement("div");
    this.stack.className = "pdf-pages";
    this.container.append(this.stack);

    window.addEventListener("resize", () => this.scheduleRender());
    // The splitter changes the pane's width without resizing the window, so the
    // page has to follow the container, not just the viewport.
    new ResizeObserver(() => this.scheduleRender()).observe(this.container);
  }

  private resizeTimer = 0;

  private scheduleRender(): void {
    // Scrollbars appearing mid-animation would otherwise schedule a second,
    // competing re-render right where the settle is happening.
    if (this.animating) return;
    clearTimeout(this.resizeTimer);
    this.resizeTimer = window.setTimeout(() => this.rerender(), 200);
  }

  clear(): void {
    this.pages = [];
    this.doc = null;
    this.stack.replaceChildren();
  }

  async load(base64: string): Promise<void> {
    const token = ++this.renderToken;
    const bytes = base64ToBytes(base64);
    const doc = await pdfjs.getDocument({ data: bytes }).promise;
    if (token !== this.renderToken) return;

    this.doc = doc;
    this.pages = [];
    this.stack.replaceChildren();
    await this.renderAll(token);
  }

  // ---------------------------------------------------------------- zoom

  /** Effective zoom in percent (fit modes resolve to a number). */
  get zoomPercent(): number {
    return this.percent;
  }

  get zoomMode(): number | "fit-width" | "fit-height" {
    return this.zoom;
  }

  /**
   * Change the zoom.
   *
   * The visible pages are scaled with a short CSS transform first — that is what
   * makes it read as a camera zoom rather than a re-layout — and only once the
   * gesture settles are the canvases re-rendered at the new resolution. Scale
   * mode resolution (fit modes) happens against the current pane size.
   *
   * `anchor` is the client coordinate the zoom should pivot on; by default the
   * pane centre, which is what the pill and the menu use.
   */
  setZoom(
    mode: number | "fit-width" | "fit-height",
    anchor?: { clientX: number; clientY: number },
  ): void {
    const clamped = typeof mode === "number" ? Math.min(400, Math.max(25, Math.round(mode))) : mode;
    if (clamped === this.zoom) return;
    this.zoom = clamped;

    const target = this.scaleFor(clamped);
    if (!this.pages.length || !target || prefersReducedMotion()) {
      void this.rerender();
      return;
    }
    this.animateTo(target, anchor);
  }

  /** CSS px per PDF point that a zoom mode resolves to at the current pane size. */
  private scaleFor(mode: number | "fit-width" | "fit-height"): number | null {
    const first = this.pages[0];
    if (!first) return null;
    // A PDF point is 1/72 inch; 96 px per inch is the CSS reference, so 100%
    // zoom means "actual size" on a standard display.
    const pointScale = 96 / 72;
    const availableWidth = Math.max(120, this.container.clientWidth - 32);
    const availableHeight = Math.max(120, this.container.clientHeight - 32);
    if (mode === "fit-width") return availableWidth / first.points.width;
    if (mode === "fit-height") return availableHeight / first.points.height;
    return (mode / 100) * pointScale;
  }

  /** Animate the page stack towards `targetScale`, pivoting on the pointer. */
  private animateTo(targetScale: number, anchor?: { clientX: number; clientY: number }): void {
    const first = this.pages[0];
    if (!first) return;

    const pane = this.container;
    const rect = pane.getBoundingClientRect();
    const viewX = anchor ? anchor.clientX - rect.left : rect.width / 2;
    const viewY = anchor ? anchor.clientY - rect.top : rect.height / 2;
    // The pivot is expressed two ways: where it is on the page (points, used to
    // reproduce it after the re-render) and where it must stay on screen.
    const pageRect = first.element.getBoundingClientRect();
    const pivot = {
      page: first.page,
      x: (rect.left + viewX - pageRect.left) / first.scale,
      y: (rect.top + viewY - pageRect.top) / first.scale,
      clientX: rect.left + viewX,
      clientY: rect.top + viewY,
    };

    this.stack.style.transformOrigin = `${pane.scrollLeft + viewX}px ${pane.scrollTop + viewY}px`;
    // Compositing is only worth the layer while something is moving.
    this.stack.classList.add("is-zooming");

    const from = this.animScale;
    const to = targetScale / first.scale;
    this.animating = true;
    const start = performance.now();
    window.cancelAnimationFrame(this.animFrame);

    const tick = (now: number): void => {
      const t = Math.min(1, (now - start) / ZOOM_ANIMATION_MS);
      const eased = 1 - Math.pow(1 - t, 3); // ease-out: quick start, soft landing
      this.animScale = from + (to - from) * eased;
      this.stack.style.transform = `scale(${this.animScale})`;
      this.reportZoom(first.scale * this.animScale);
      if (t < 1) this.animFrame = window.requestAnimationFrame(tick);
    };
    this.animFrame = window.requestAnimationFrame(tick);

    window.clearTimeout(this.settleTimer);
    this.settleTimer = window.setTimeout(
      () => void this.settle(pivot),
      ZOOM_ANIMATION_MS + ZOOM_SETTLE_DELAY_MS,
    );
  }

  /** Drop the transform and re-render sharp pages at the requested zoom. */
  private async settle(pivot: ZoomPivot): Promise<void> {
    const token = ++this.renderToken;
    const built = await this.buildPages(token);
    if (!built || token !== this.renderToken) {
      this.animating = false;
      return;
    }

    // One task for all three: swap the pages, drop the transform, release the
    // compositing layer. Any frame between them would show the preview snapping
    // back to the previous size, which is the glitch this avoids.
    this.pages = built.views;
    this.stack.replaceChildren(...built.nodes);
    this.stack.style.transform = "";
    this.stack.style.transformOrigin = "";
    this.animScale = 1;
    this.animating = false;

    // Correct the scroll in the same task as the swap: doing it a frame later
    // lets the browser paint the new pages at the wrong offset for one frame,
    // which reads as a small sideways jolt exactly when the zoom lands.
    this.restorePivot(pivot);

    // Drop the compositing layer only after the swap has been painted, so
    // releasing it cannot flash.
    window.requestAnimationFrame(() => this.stack.classList.remove("is-zooming"));
  }

  /** Nudge the scroll so `pivot` sits at the client position it had before. */
  private restorePivot(pivot: ZoomPivot): void {
    const view = this.pages.find((p) => p.page === pivot.page) ?? this.pages[0];
    if (!view) return;
    const pane = this.container;
    const rect = view.element.getBoundingClientRect();
    pane.scrollLeft += rect.left + pivot.x * view.scale - pivot.clientX;
    pane.scrollTop += rect.top + pivot.y * view.scale - pivot.clientY;
  }

  /** Push the effective zoom (during an animation too) to the label. */
  private reportZoom(scale: number): void {
    const pointScale = 96 / 72;
    const percent = Math.round((scale / pointScale) * 100);
    if (percent === this.percent) return;
    this.percent = percent;
    this.onZoom?.(percent);
  }

  zoomIn(): void {
    this.setZoom(this.percent + 10);
  }

  zoomOut(): void {
    this.setZoom(this.percent - 10);
  }

  setInvert(on: boolean): void {
    this.container.classList.toggle("pdf-invert", on);
  }

  /**
   * Re-render every page at the current zoom.
   *
   * With a `pivot` (a zoom animation settling) the same page point is put back
   * under the same pointer offset; otherwise the scroll ratio is preserved,
   * which is what a resize wants.
   */
  private async rerender(pivot?: ZoomPivot): Promise<void> {
    if (!this.doc) return;
    const pane = this.container;
    const ratio = pane.scrollTop / Math.max(1, pane.scrollHeight - pane.clientHeight);
    const token = ++this.renderToken;
    const built = await this.buildPages(token);
    if (!built || token !== this.renderToken) return;
    this.pages = built.views;
    this.stack.replaceChildren(...built.nodes);

    if (pivot) {
      this.restorePivot(pivot);
    } else {
      pane.scrollTop = ratio * Math.max(0, pane.scrollHeight - pane.clientHeight);
    }
  }

  /**
   * Build every page at the current zoom *without* touching the DOM.
   *
   * Callers swap the result in themselves, which is what keeps a re-render
   * invisible: the old pages (or the scaled preview) stay on screen until the
   * new canvases are ready, then both the swap and any transform reset happen
   * in one task, so nothing is ever painted half-built or snapped back.
   */
  private async buildPages(
    token: number,
  ): Promise<{ views: PageView[]; nodes: HTMLElement[] } | null> {
    const doc = this.doc;
    if (!doc) return null;

    const views: PageView[] = [];
    const nodes: HTMLElement[] = [];

    const dpr = window.devicePixelRatio || 1;
    // A PDF point is 1/72 inch; 96 px per inch is the CSS reference, so 100%
    // zoom means "actual size" on a standard display.
    const pointScale = 96 / 72;
    const availableWidth = Math.max(120, this.container.clientWidth - 32);
    const availableHeight = Math.max(120, this.container.clientHeight - 32);

    for (let index = 1; index <= doc.numPages; index++) {
      const page = await doc.getPage(index);
      if (token !== this.renderToken) return null;

      const base = page.getViewport({ scale: 1 });
      const scale =
        this.zoom === "fit-width"
          ? availableWidth / base.width
          : this.zoom === "fit-height"
            ? availableHeight / base.height
            : (this.zoom / 100) * pointScale;
      this.percent = Math.round((scale / pointScale) * 100);
      this.onZoom?.(this.percent);
      const viewport = page.getViewport({ scale });

      const wrapper = document.createElement("div");
      wrapper.className = "pdf-page";
      wrapper.dataset.page = String(index);
      wrapper.style.width = `${viewport.width}px`;
      wrapper.style.height = `${viewport.height}px`;

      const canvas = document.createElement("canvas");
      canvas.width = Math.floor(viewport.width * dpr);
      canvas.height = Math.floor(viewport.height * dpr);
      canvas.style.width = `${viewport.width}px`;
      canvas.style.height = `${viewport.height}px`;

      const overlay = document.createElement("div");
      overlay.className = "pdf-hit";
      overlay.hidden = true;
      wrapper.append(canvas, overlay);
      await page.render({
        canvas,
        viewport,
        transform: dpr === 1 ? undefined : [dpr, 0, 0, dpr, 0, 0],
      }).promise;
      if (token !== this.renderToken) return null;

      // Double-click is the only jump gesture: it resolves the word under the
      // pointer and asks the app to select that exact word in the editor.
      wrapper.addEventListener("dblclick", (event) => {
        void this.wordPick(index, event);
      });

      nodes.push(wrapper);
      views.push({
        page: index,
        element: wrapper,
        scale,
        points: { width: base.width, height: base.height },
        overlay,
        text: null,
      });
    }
    return { views, nodes };
  }

  /** Render at the current zoom and put the pages on screen. */
  private async renderAll(token: number): Promise<void> {
    const built = await this.buildPages(token);
    if (!built || token !== this.renderToken) return;
    this.pages = built.views;
    this.stack.replaceChildren(...built.nodes);
  }

  /**
   * The PDF point under a client coordinate, or null when the pointer is not
   * over a page. Uses live rects, so it stays correct mid-animation and after
   * any zoom or scroll.
   */
  pointAt(
    clientX: number,
    clientY: number,
  ): { page: number; x: number; y: number; element: HTMLDivElement } | null {
    for (const view of this.pages) {
      const rect = view.element.getBoundingClientRect();
      if (clientX < rect.left || clientX > rect.right) continue;
      if (clientY < rect.top || clientY > rect.bottom) continue;
      return {
        page: view.page,
        x: (clientX - rect.left) * (view.points.width / rect.width),
        y: (clientY - rect.top) * (view.points.height / rect.height),
        element: view.element,
      };
    }
    return null;
  }

  /**
   * The word under a client coordinate.
   *
   * pdf.js gives one text item per run (usually per word, sometimes per line);
   * the item's transform places it in PDF user space, so a pointer position is
   * mapped into that space, the item is found, and the character index inside
   * its string is interpolated from the horizontal offset. The characters
   * around that index are expanded to word boundaries.
   */
  async wordAt(clientX: number, clientY: number): Promise<{ page: number; hit: WordHit } | null> {
    for (const view of this.pages) {
      const rect = view.element.getBoundingClientRect();
      if (clientX < rect.left || clientX > rect.right) continue;
      if (clientY < rect.top || clientY > rect.bottom) continue;

      const items = await this.textItemsFor(view.page);
      if (!items?.length) return null;

      const scaleX = view.points.width / rect.width;
      const scaleY = view.points.height / rect.height;
      const x = (clientX - rect.left) * scaleX;
      const yUp = view.points.height - (clientY - rect.top) * scaleY;

      let best: { item: PdfTextItem; index: number } | null = null;
      for (const item of items) {
        if (!item.str.trim()) continue;
        const [, , , , ex, ey] = item.transform;
        const width = item.width;
        const height = item.height;
        if (x < ex - 2 || x > ex + width + 2) continue;
        // The baseline sits at `ey`. Accept anything within about one and a
        // half line heights and let the closest baseline win, so a click in the
        // gap between two lines still lands on the nearer one.
        if (yUp < ey - height * 1.6 || yUp > ey + height * 1.8) continue;
        if (best && Math.abs(ey - yUp) >= Math.abs(best.item.transform[5] - yUp)) continue;
        const index = Math.min(
          item.str.length - 1,
          Math.max(0, Math.floor(((x - ex) / Math.max(width, 0.001)) * item.str.length)),
        );
        best = { item, index };
      }
      if (!best) return null;

      const { item, index } = best;

      // Maths: TeX sets it in dedicated fonts (CMMI, CMSY, CMEX, MSAM, …) and
      // scatters a single formula across many tiny items. When the click lands
      // on one, the run is grown across the neighbouring glyphs of the same
      // baseline so the marker covers the whole formula, not one letter.
      const run = mathRun(items, item);
      // A run only counts as maths when it actually contains an operator; a
      // lone glyph such as the article "a" falls through to the word path.
      if (run && run.operators > 0) {
        const padX = (item.height || 10) * 0.09;
        const padY = (item.height || 10) * 0.12;
        return {
          page: view.page,
          hit: {
            kind: "math",
            word: run.text || item.str,
            rect: {
              x: run.left - padX,
              y: view.points.height - run.topY - padY,
              width: Math.max(2, run.right - run.left + padX * 2),
              height: Math.max(4, run.topY - run.bottomY + padY * 2),
            },
            ratio: 0.5,
            context: [],
          },
        };
      }

      const match = expandWord(item.str, index);
      if (!match) return null;

      const charWidth = item.width / Math.max(1, item.str.length);
      const left = item.transform[4] + match.start * charWidth;
      const right = item.transform[4] + match.end * charWidth;
      const height = item.height || 10;
      const baseline = item.transform[5];

      // Rebuild the printed line as words with positions: it gives both the
      // word's place along the line and its neighbours, which is what tells a
      // short word like "is" apart from the same letters inside another word.
      const sameLine = items.filter(
        (other) => other.str.trim() && Math.abs(other.transform[5] - baseline) < height * 0.6,
      );
      const words: { word: string; left: number; right: number }[] = [];
      for (const other of sameLine) {
        const text = other.str;
        const perChar = other.width / Math.max(1, text.length);
        for (const match of text.matchAll(/[\p{L}\p{N}''’\-]+/gu)) {
          const at = match.index ?? 0;
          words.push({
            word: match[0],
            left: other.transform[4] + at * perChar,
            right: other.transform[4] + (at + match[0].length) * perChar,
          });
        }
      }
      words.sort((a, b) => a.left - b.left);
      const wordIndex = words.findIndex((w) => w.left <= left + 0.5 && w.right >= right - 0.5);
      const lineLeft = words.length ? words[0].left : left;
      const lineRight = words.length ? words[words.length - 1].right : right;
      const span = Math.max(1, lineRight - lineLeft);
      const context =
        wordIndex >= 0
          ? [
              ...words.slice(Math.max(0, wordIndex - 2), wordIndex).map((w) => w.word),
              ...words.slice(wordIndex + 1, wordIndex + 3).map((w) => w.word),
            ]
          : [];

      return {
        page: view.page,
        hit: {
          kind: "word",
          word: match.text,
          rect: wordBox(view.points.height, left, right, baseline, height),
          ratio: ((left + right) / 2 - lineLeft) / span,
          context,
        },
      };
    }
    return null;
  }

  /** One-line summary of the text layer, for calibrating the probe. */
  async debugText(page: number): Promise<string> {
    const items = await this.textItemsFor(page);
    const view = this.pages.find((p) => p.page === page);
    if (!items || !view) return "debugText: no items";
    const first = items.find((item) => item.str.trim());
    if (!first) return `debugText: n=${items.length} (no text) page=${view.points.width}x${view.points.height}`;
    const [a, , , , e, f] = first.transform;
    const fonts = [...new Set(items.map((item) => item.fontName))].slice(0, 6).join(" | ");
    const maths = items.filter((item) => isMathGlyph(item)).length;
    return (
      `textprobe n=${items.length} maths=${maths} ` +
      `page=${view.points.width.toFixed(0)}x${view.points.height.toFixed(0)} ` +
      `e=${e.toFixed(1)} f=${f.toFixed(1)} w=${first.width.toFixed(1)} h=${first.height.toFixed(1)} ` +
      `a=${a.toFixed(2)} fonts="${fonts}" str="${first.str.slice(0, 14)}"`
    );
  }

  /** Outline a rectangle for a moment, so the picked word is visible. */
  flash(
    page: number,
    rect: { x: number; y: number; width: number; height: number },
    kind: "word" | "line" = "word",
  ): void {
    const view = this.pages.find((p) => p.page === page);
    if (!view) return;
    const { overlay } = view;

    overlay.classList.toggle("is-word", kind === "word");
    overlay.style.left = `${rect.x * view.scale}px`;
    overlay.style.top = `${rect.y * view.scale}px`;
    overlay.style.width = `${Math.max(rect.width, 4) * view.scale}px`;
    overlay.style.height = `${Math.max(rect.height, 4) * view.scale}px`;
    overlay.hidden = false;

    // Replay the pop: without the reflow the animation only runs the first time
    // the class was applied.
    overlay.style.animation = "none";
    void overlay.offsetWidth;
    overlay.style.animation = "";

    window.clearTimeout(this.flashTimer);
    this.flashTimer = window.setTimeout(() => {
      overlay.hidden = true;
    }, FLASH_MS);
  }

  /** Load and cache the text items of one page. */
  private async textItemsFor(page: number): Promise<PdfTextItem[] | null> {
    const view = this.pages.find((p) => p.page === page);
    if (!view || !this.doc) return null;
    if (view.text) return view.text;
    const pdfPage = await this.doc.getPage(page);
    const content = await pdfPage.getTextContent();
    view.text = content.items
      .filter((item) => typeof (item as { str?: unknown }).str === "string")
      .map((item) => {
        const text = item as unknown as {
          str: string;
          transform: number[];
          width: number;
          height: number;
        };
        return {
          str: text.str,
          fontName: (item as unknown as { fontName?: string }).fontName ?? "",
          transform: text.transform,
          width: text.width,
          height: text.height,
        };
      });
    return view.text;
  }

  private async wordPick(page: number, event: MouseEvent): Promise<void> {
    if (!this.onWordPick) return;
    const point = this.pointAt(event.clientX, event.clientY);
    if (!point) return;
    const found = await this.wordAt(event.clientX, event.clientY);
    // A picture has no text layer: report the plain position so the app can
    // still resolve the float around it.
    this.onWordPick(found?.page === page ? page : point.page, found?.hit ?? null, {
      x: point.x,
      y: point.y,
    });
  }

  /** Page size in PDF points, for callers that map clicks to points. */
  pagePoints(page: number): { width: number; height: number } | null {
    return this.pages.find((p) => p.page === page)?.points ?? null;
  }

  /** Scroll to a page and outline the given rectangle (PDF points). */
  scrollTo(page: number, x: number, y: number, width: number, height: number): void {
    const view = this.pages.find((p) => p.page === page);
    if (!view) return;

    this.flash(page, { x, y, width, height }, "line");
    view.element.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  get pageCount(): number {
    return this.pages.length;
  }
}

/** Characters that continue a word: letters, digits, apostrophes, hyphens. */
const WORD_CHAR = /[\p{L}\p{N}''’\-]/u;

/** Characters that only appear inside a formula, never in prose. */
const MATH_OPERATOR = /[=+−\-×÷∫∑∏√∞≤≥≈≠±⋅·^_{}|<>]/;

/**
 * A glyph that could belong to a formula. TeX sets each symbol of `E = mc^2`
 * as its own item, so maths glyphs are short; a word is prose. Brackets and
 * parentheses deliberately do not count as operators — `[1]` is a citation.
 */
function isMathGlyph(item: PdfTextItem): boolean {
  const text = item.str.trim();
  if (!text) return true; // spacing inside a formula
  // Sentence punctuation after a formula is prose, not part of it.
  if (/^[.,;:!?]+$/.test(text)) return false;
  return text.length <= 3;
}

/**
 * Grow a formula around the clicked item.
 *
 * Expansion walks outwards in x order while the neighbour still looks like a
 * glyph (short, or in the same font as the seed — a formula is typeset in one
 * maths font, the prose around it is not) and its gap stays under ~2.5 em: TeX
 * spaces operators far more loosely than letters.
 *
 * The box then takes the vertical extent of the glyphs it covers, capped to the
 * line band, so superscripts are enclosed but the lines above and below are not.
 */
function mathRun(
  items: PdfTextItem[],
  seed: PdfTextItem,
): { left: number; right: number; topY: number; bottomY: number; text: string; operators: number } | null {
  if (!isMathGlyph(seed)) return null;

  const baseline = seed.transform[5];
  const em = seed.height || 10;
  const band = items
    .filter((item) => item.str.trim() && Math.abs(item.transform[5] - baseline) <= em * 1.2)
    .map((entry) => ({
      item: entry,
      left: entry.transform[4],
      right: entry.transform[4] + entry.width,
      baseline: entry.transform[5],
    }))
    .sort((a, b) => a.left - b.left);

  const seedIndex = band.findIndex((entry) => entry.item === seed);
  if (seedIndex < 0) return null;

  const maxGap = em * 2.5;
  const joins = (entry: { item: PdfTextItem; left: number; right: number }): boolean =>
    isMathGlyph(entry.item) || entry.item.fontName === seed.fontName;

  let first = seedIndex;
  let last = seedIndex;
  while (first > 0 && band[first].left - band[first - 1].right <= maxGap && joins(band[first - 1])) {
    first -= 1;
  }
  while (last < band.length - 1 && band[last + 1].left - band[last].right <= maxGap && joins(band[last + 1])) {
    last += 1;
  }

  const slice = band.slice(first, last + 1);
  const left = Math.min(...slice.map((entry) => entry.left));
  const right = Math.max(...slice.map((entry) => entry.right));

  // Vertical extent from glyphs inside the span, capped at one line band so a
  // superscript is enclosed but the neighbouring lines are not.
  const inside = slice.filter((entry) => entry.right > left && entry.left < right);
  const top = Math.max(...inside.map((entry) => entry.baseline + (entry.item.height || em) * 0.78));
  const bottom = Math.min(...inside.map((entry) => entry.baseline - (entry.item.height || em) * 0.3));
  const topY = Math.min(top, baseline + em * 1.1);
  const bottomY = Math.max(bottom, baseline - em * 0.45);

  return {
    left,
    right,
    topY,
    bottomY,
    text: slice.map((entry) => entry.item.str).join("").trim(),
    operators: slice.filter((entry) => MATH_OPERATOR.test(entry.item.str)).length,
  };
}

/**
 * Word box in PDF points (origin top-left).
 *
 * A text item only gives the baseline and the em size, so the box is derived
 * from typical metrics — about 0.78 em above the baseline, 0.24 em below — plus
 * a small margin, which is what makes the highlight cover ascenders, descenders
 * and the side bearings instead of clipping the word.
 */
function wordBox(
  pageHeight: number,
  left: number,
  right: number,
  baseline: number,
  height: number,
): { x: number; y: number; width: number; height: number } {
  const em = height || 10;
  const padX = em * 0.09;
  const padY = em * 0.1;
  const ascender = em * 0.78;
  const descender = em * 0.24;
  return {
    x: left - padX,
    y: pageHeight - (baseline + ascender) - padY,
    width: Math.max(2, right - left + padX * 2),
    height: ascender + descender + padY * 2,
  };
}

/** Grow `index` inside `text` to the word around it; returns offsets or null. */
function expandWord(text: string, index: number): { text: string; start: number; end: number } | null {
  if (!WORD_CHAR.test(text[index] ?? "")) {
    // Clicked a space: take the word just before it, if any.
    let back = index - 1;
    while (back >= 0 && !WORD_CHAR.test(text[back])) back -= 1;
    if (back < 0) return null;
    index = back;
  }
  let start = index;
  while (start > 0 && WORD_CHAR.test(text[start - 1])) start -= 1;
  let end = index + 1;
  while (end < text.length && WORD_CHAR.test(text[end])) end += 1;
  const word = text.slice(start, end).replace(/^[-–]+|[-–]+$/g, "");
  if (word.length < 2) return null;
  return { text: word, start, end };
}

/** A point on a page, plus the client coordinate it must stay under. */
interface ZoomPivot {
  page: number;
  /** Position on that page, in PDF points. */
  x: number;
  y: number;
  clientX: number;
  clientY: number;
}

/** How long a word/line marker stays on the page. */
const FLASH_MS = 1100;

/** How long a zoom takes to travel, and how long before the sharp re-render. */
const ZOOM_ANIMATION_MS = 190;
const ZOOM_SETTLE_DELAY_MS = 70;

/** Honour the desktop's reduced-motion preference: zoom becomes instant. */
function prefersReducedMotion(): boolean {
  return window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
}

/** Decode the base64 payload the compile command returns into bytes for pdf.js. */
function base64ToBytes(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}
