/**
 * PDF preview built on pdf.js.
 *
 * The PDF arrives from Rust as base64 (a few MB at most) so the webview never
 * needs filesystem access. Pages are rendered to canvases; clicks are converted
 * back into PDF points so the Rust side can do a SyncTeX reverse lookup.
 */
import * as pdfjs from "pdfjs-dist";
import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
import { TextLayer } from "pdfjs-dist";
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
  /**
   * The printed neighbours, split by side and nearest-first, so the editor can
   * compare the word immediately before and after each candidate occurrence.
   * A flat list is not enough: in a paragraph set as one long source line the
   * neighbours of one `AI` all turn up within a few characters of the next.
   */
  before?: string[];
  after?: string[];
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
  /** Holds every "find in PDF" box for this page (rebuilt on zoom). */
  findLayer: HTMLDivElement;
  /** Text items, loaded the first time a word is picked. */
  text: PdfTextItem[] | null;
  /**
   * Invisible DOM text layer, built on the first word pick on this page.
   *
   * The canvas paints the page and pdf.js gives us one text item per *line*;
   * dividing that line's width evenly per character is what made word boxes
   * drift into the neighbouring word. This layer is the same text with the
   * PDF's own font, so the browser can answer where a word really is.
   */
  textLayer: HTMLElement | null;
}

/** A box in PDF points, measured from the top of the page. */
interface PdfBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface PdfLine {
  text: string;
  /** Which item each character came from, so a match can be turned into boxes. */
  spans: { index: number; start: number; end: number }[];
}

/**
 * Lower-case `text` while remembering which original character each lower-case
 * character came from. `İ` lower-cases to two characters, so a match found in
 * the folded text is only accepted when both ends land on a character boundary
 * — the same rule as `Folded` on the Rust side.
 */
function foldedChars(text: string): { lower: string; origin: number[] } {
  const origin: number[] = [];
  const parts: string[] = [];
  for (let index = 0; index < text.length; index += 1) {
    const lower = text[index].toLowerCase();
    for (let k = 0; k < lower.length; k += 1) origin.push(index);
    parts.push(lower);
  }
  return { lower: parts.join(""), origin };
}

/**
 * Rebuild the page's text as lines: pdf.js hands back one item per run, so a
 * phrase split across a font change ("5.4" + " million") would never be found
 * by searching the items one by one.
 *
 * Items are grouped by baseline within a third of an em (superscripts sit
 * slightly off it), ordered left to right, and a single space is inserted where
 * the gap between two items is wide enough to be a word space rather than
 * kerning.
 */
function pdfLines(items: PdfTextItem[]): PdfLine[] {
  const groups: { y: number; parts: { item: PdfTextItem; index: number }[] }[] = [];
  items.forEach((item, index) => {
    if (!item.str) return;
    const y = item.transform[5];
    const tolerance = Math.max(1.5, (item.height || 10) * 0.35);
    const group = groups.find((candidate) => Math.abs(candidate.y - y) <= tolerance);
    if (group) group.parts.push({ item, index });
    else groups.push({ y, parts: [{ item, index }] });
  });

  return groups.map((group) => {
    const parts = [...group.parts].sort((a, b) => a.item.transform[4] - b.item.transform[4]);
    let text = "";
    const spans: PdfLine["spans"] = [];
    let previousEnd = Number.NEGATIVE_INFINITY;
    let previousHeight = 10;
    for (const { item, index } of parts) {
      const gap = item.transform[4] - previousEnd;
      if (text && gap > previousHeight * 0.22) text += " ";
      const start = text.length;
      text += item.str;
      spans.push({ index, start, end: text.length });
      previousEnd = item.transform[4] + item.width;
      previousHeight = item.height || 10;
    }
    return { text, spans };
  });
}

export class PdfPane {
  /** Dev aid: why the last word box was or was not snapped to the ink. */
  lastSnap: unknown = null;
  /** Dev aid: why the text layer could not be built, if it could not. */
  textLayerError: string | null = null;
  /** Dev aid: which path answered the last lookup. */
  lastWordSource: "layer" | "no-layer" | "layer-miss" | "items" | "none" = "none";
  /** Dev aid: where the text-layer lookup gave up. */
  lastLayerMiss: string | null = null;
  private doc: PDFDocumentProxy | null = null;
  /** The task that produced `doc`; destroying it releases the worker's memory. */
  private task: PDFDocumentLoadingTask | null = null;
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
  /** Pending "hide the outline" timers, one per page: two flashes in a row on
   * different pages must not cancel each other, which left a box on screen. */
  private flashTimers = new Map<number, number>();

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
    // Bumping the token also cancels a load that is still in flight: otherwise
    // it finished after the project switch and installed the old PDF.
    this.renderToken += 1;
    // The loading task owns the worker; `PDFDocumentProxy` has no `destroy`.
    void this.task?.destroy();
    this.task = null;
    this.doc = null;
    this.pages = [];
    for (const timer of this.flashTimers.values()) window.clearTimeout(timer);
    this.flashTimers.clear();
    this.stack.replaceChildren();
  }

  async load(base64: string): Promise<void> {
    const token = ++this.renderToken;
    const bytes = base64ToBytes(base64);
    const task = pdfjs.getDocument({ data: bytes });
    const doc = await task.promise;
    if (token !== this.renderToken) {
      void task.destroy();
      return;
    }

    const previousTask = this.task;
    this.task = task;
    this.doc = doc;
    this.pages = [];
    this.stack.replaceChildren();
    // PDF.js keeps every page's parsed content and worker buffers alive until
    // the loading task is destroyed; compiling ten times a minute leaked them.
    void previousTask?.destroy();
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
      const findLayer = document.createElement("div");
      findLayer.className = "pdf-find-layer";
      wrapper.append(canvas, findLayer, overlay);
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
        findLayer,
        text: null,
        textLayer: null,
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
    // Zoom and re-layout rebuild the page elements; the match boxes are kept in
    // PDF points, so they only need repainting onto the new layers.
    this.paintFind();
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

      const scaleX = view.points.width / rect.width;
      const scaleY = view.points.height / rect.height;
      const x = (clientX - rect.left) * scaleX;
      // PDF user space has y up, the pointer is measured from the top.
      const yUp = view.points.height - (clientY - rect.top) * scaleY;

      const items = await this.textItemsFor(view.page);

      // Maths first: TeX sets it in dedicated fonts and scatters one formula
      // across many tiny items, so the run is grown across the glyphs rather
      // than being looked up as a word.
      if (items?.length) {
        const seed = itemAt(items, x, yUp);
        if (seed) {
          const run = mathRun(items, seed.item);
          if (run && run.operators > 0) {
            const padX = (seed.item.height || 10) * 0.09;
            const padY = (seed.item.height || 10) * 0.12;
            return {
              page: view.page,
              hit: {
                kind: "math",
                word: run.text || seed.item.str,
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
        }
      }

      // Prose: measure it in the DOM text layer, where the browser has shaped
      // the same string with the PDF's own font. This is the accurate path —
      // a text item is usually a whole line, so geometry from item widths
      // cannot say where one word ends.
      const layer = await this.textLayerFor(view);
      if (layer) {
        const hit = this.wordFromLayer(view, layer, clientX, clientY);
        if (hit) {
          this.lastWordSource = "layer";
          return { page: view.page, hit };
        }
        this.lastWordSource = "layer-miss";
      } else {
        this.lastWordSource = "no-layer";
      }

      // Fallback for a page with no usable text layer: the old estimate.
      if (!items?.length) return null;
      const seed = itemAt(items, x, yUp);
      if (!seed) return null;
      const estimated = this.wordFromItems(view, items, seed.item, seed.index, x);
      if (!estimated) return null;
      this.lastWordSource = "items";
      return { page: view.page, hit: estimated };
    }
    return null;
  }

  /**
   * Build (once per page) an invisible text layer at scale 1, scaled by CSS to
   * the page's current size. Nothing is rendered: it exists so that a
   * `Range` over its text nodes returns real glyph boxes.
   */
  private async textLayerFor(view: PageView): Promise<HTMLElement | null> {
    if (view.textLayer) return view.textLayer;
    if (!this.doc) return null;
    try {
      const page = await this.doc.getPage(view.page);
      const viewport = page.getViewport({ scale: 1 });
      const container = document.createElement("div");
      container.className = "pdf-text-layer";
      // The layer fills the page box and pdf.js positions its spans in percent
      // of it, so the *viewport* stays at scale 1 (points) and the page scale
      // is handed over as `--total-scale-factor` — that is how the stock
      // viewer does it, and doing it any other way scales the text twice.
      container.style.setProperty("--total-scale-factor", String(view.scale));
      const layer = new TextLayer({
        textContentSource: await page.getTextContent(),
        container,
        viewport,
      });
      await layer.render();
      // pdf.js registers the embedded font with @font-face while rendering;
      // measuring before it arrives would use fallback glyph widths, and the
      // span's scaleX would then pin the line's ends while the middle drifts.
      await document.fonts.ready;
      view.element.append(container);
      view.textLayer = container;
      return container;
    } catch (error) {
      // No text layer means the geometric fallback takes over — but remember
      // why, so a silent failure cannot hide behind a plausible-looking box.
      this.textLayerError = String(error);
      return null;
    }
  }

  /** The word under the pointer, measured from the text layer's own glyphs. */
  private wordFromLayer(
    view: PageView,
    layer: HTMLElement,
    clientX: number,
    clientY: number,
  ): WordHit | null {
    // pdf.js emits one absolutely-positioned span per text item, so the span
    // under the pointer is the printed line (or a run of it).
    let span: HTMLElement | null = null;
    let spanRect: DOMRect | null = null;
    for (const node of layer.querySelectorAll<HTMLElement>("span")) {
      if (!(node.textContent ?? "").trim()) continue;
      const rect = node.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) continue;
      if (clientX < rect.left - 1 || clientX > rect.right + 1) continue;
      if (clientY < rect.top - 1 || clientY > rect.bottom + 1) continue;
      span = node;
      spanRect = rect;
      break;
    }
    if (!span || !spanRect) {
      this.lastLayerMiss = "no-span";
      return null;
    }

    const textNode = [...span.childNodes].find(
      (node): node is Text => node.nodeType === Node.TEXT_NODE && (node.textContent ?? "").trim() !== "",
    );
    if (!textNode) {
      this.lastLayerMiss = "no-text-node";
      return null;
    }

    const text = textNode.data;
    const index = characterAtX(textNode, clientX);
    if (index < 0) {
      this.lastLayerMiss = "no-character";
      return null;
    }
    const match = expandWord(text, index);
    if (!match) {
      this.lastLayerMiss = "no-token";
      return null;
    }

    // Measured from the first and last characters rather than from a Range
    // over the word: under WebKitGTK a range that starts mid-run reports its
    // left edge a space too early, which is exactly the "box is offset" look.
    const first = charRect(textNode, match.start);
    const last = charRect(textNode, match.end - 1);
    if (!first || !last || last.right - first.left < 0.5) {
      this.lastLayerMiss = "no-char-rect";
      return null;
    }
    const box = { left: first.left, right: last.right, top: first.top, bottom: first.bottom };

    const pageRect = view.element.getBoundingClientRect();
    const pointsX = view.points.width / pageRect.width;
    const pointsY = view.points.height / pageRect.height;

    // The strip of words on this printed line: same-line neighbours are what
    // tell a short word ("is") apart from the same letters inside another one.
    // The neighbours are the tokens either side of *this* occurrence. Looking
    // the word up by value would find the first of several `AI`s in the same
    // span and describe the wrong one.
    const tokens = tokensIn(text);
    const at = tokens.findIndex((token) => token.start === match.start);
    const before = at >= 0 ? tokens.slice(Math.max(0, at - 2), at).map((token) => token.text).reverse() : [];
    const after = at >= 0 ? tokens.slice(at + 1, at + 3).map((token) => token.text) : [];
    const context = at >= 0 ? [...before.slice().reverse(), ...after] : [];

    const measured = {
      x: (box.left - pageRect.left) * pointsX,
      y: (box.top - pageRect.top) * pointsY,
      width: (box.right - box.left) * pointsX,
      height: (box.bottom - box.top) * pointsY,
    };
    const snapped = this.snapToInk(view, measured);

    return {
      kind: "word",
      word: match.text,
      rect: snapped.rect,
      ratio: ((box.left + box.right) / 2 - spanRect.left) / Math.max(1, spanRect.width),
      context,
      before,
      after,
    };
  }

  /**
   * Snap a measured word box to the ink actually drawn on the canvas.
   *
   * The DOM layer knows *which* word it is, but not its exact edges: pdf.js can
   * only web-font the embedded fonts it understands, and for the Type1 CM
   * subsets TeX emits it falls back to a generic serif whose advances differ by
   * a few points across a line (endpoints are pinned by `scaleX`, the middle
   * drifts). The canvas is the printed truth, so the run of ink that best
   * overlaps the box wins — with a guard that refuses the swap when the run's
   * centre is more than half a word away, so a bad estimate can never make the
   * marker jump to the neighbouring word.
   */
  private snapToInk(
    view: PageView,
    rect: { x: number; y: number; width: number; height: number },
  ): { rect: { x: number; y: number; width: number; height: number }; applied: boolean } {
    const ink = this.inkRun(view.page, rect);
    if (!ink || ink.left === null || ink.right === null) {
      this.lastSnap = { reason: ink ? "no-ink" : "no-canvas", rect, ink };
      return { rect, applied: false };
    }
    const em = Math.max(rect.height, 4);
    const boxCentre = rect.x + rect.width / 2;
    const inkCentre = (ink.left + ink.right) / 2;
    const inkWidth = ink.right - ink.left;
    if (Math.abs(inkCentre - boxCentre) > em * 0.6) {
      this.lastSnap = { reason: "centre", em, boxCentre, inkCentre, rect, ink };
      return { rect, applied: false };
    }
    if (inkWidth < em * 0.25 || inkWidth > rect.width * 2.2 + em) {
      this.lastSnap = { reason: "width", em, inkWidth, rect, ink };
      return { rect, applied: false };
    }
    this.lastSnap = { reason: "applied", em, rect, ink };
    return { rect: { ...rect, x: ink.left, width: inkWidth }, applied: true };
  }

  /**
   * Geometric estimate from the text items: correct word, approximate box.
   * Only used when a page has no text layer to measure.
   */
  private wordFromItems(
    view: PageView,
    items: PdfTextItem[],
    item: PdfTextItem,
    index: number,
    _x: number,
  ): WordHit | null {
    const match = expandWord(item.str, index);
    if (!match) return null;

    const charWidth = item.width / Math.max(1, item.str.length);
    const left = item.transform[4] + match.start * charWidth;
    const right = item.transform[4] + match.end * charWidth;
    const height = item.height || 10;
    const baseline = item.transform[5];

    const sameLine = items.filter(
      (other) => other.str.trim() && Math.abs(other.transform[5] - baseline) < height * 0.6,
    );
    const words: { word: string; left: number; right: number }[] = [];
    for (const other of sameLine) {
      const text = other.str;
      const perChar = other.width / Math.max(1, text.length);
      for (const entry of text.matchAll(/[\p{L}\p{N}''’\-]+/gu)) {
        const at = entry.index ?? 0;
        words.push({
          word: entry[0],
          left: other.transform[4] + at * perChar,
          right: other.transform[4] + (at + entry[0].length) * perChar,
        });
      }
    }
    words.sort((a, b) => a.left - b.left);
    const wordIndex = words.findIndex((w) => w.left <= left + 0.5 && w.right >= right - 0.5);
    const lineLeft = words.length ? words[0].left : left;
    const lineRight = words.length ? words[words.length - 1].right : right;
    const span = Math.max(1, lineRight - lineLeft);

    const before =
      wordIndex >= 0 ? words.slice(Math.max(0, wordIndex - 2), wordIndex).map((w) => w.word).reverse() : [];
    const after = wordIndex >= 0 ? words.slice(wordIndex + 1, wordIndex + 3).map((w) => w.word) : [];

    return {
      kind: "word",
      word: match.text,
      rect: wordBox(view.points.height, left, right, baseline, height),
      ratio: ((left + right) / 2 - lineLeft) / span,
      context: [...before.slice().reverse(), ...after],
      before,
      after,
    };
  }

  /** Dev aid: geometry of the built text layer, for calibrating the probe. */
  textLayerDebug(): { layer: DOMRect | null; spans: { text: string; rect: DOMRect; fontSize: string }[] } | null {
    const container = document.querySelector<HTMLElement>(".pdf-text-layer");
    if (!container) return null;
    return {
      layer: container.getBoundingClientRect(),
      spans: [...container.querySelectorAll<HTMLElement>("span")].slice(0, 6).map((span) => ({
        text: (span.textContent ?? "").slice(0, 24),
        rect: span.getBoundingClientRect(),
        fontSize: getComputedStyle(span).fontSize,
        style: span.getAttribute("style"),
      })),
    };
  }

  /** Client rect of one page, for probes that need to pick a point. */
  pageClientRect(page: number): DOMRect | null {
    return this.pages.find((view) => view.page === page)?.element.getBoundingClientRect() ?? null;
  }

  /**
   * Horizontal extent of the printed ink through a box, in PDF points.
   *
   * Reads the rendered canvas rather than the text layer, so it is independent
   * evidence: if the text layer (and the box measured from it) is offset from
   * what is actually drawn, this returns a different interval.
   */
  inkRun(page: number, box: { x: number; y: number; width: number; height: number }): {
    left: number | null;
    right: number | null;
    inkedColumns: number;
    band: { top: number; bottom: number };
    canvas: { width: number; height: number };
    pxPerPoint: number;
  } | null {
    const view = this.pages.find((entry) => entry.page === page);
    const canvas = view?.element.querySelector("canvas");
    const context = canvas?.getContext("2d", { willReadFrequently: true });
    if (!view || !canvas || !context) return null;

    // Canvas pixels per PDF point.
    const pxPerPoint = canvas.width / view.points.width;
    const bandTop = Math.round((box.y + box.height * 0.3) * pxPerPoint);
    const bandBottom = Math.round((box.y + box.height * 0.7) * pxPerPoint);
    const height = Math.max(1, bandBottom - bandTop);
    const band = context.getImageData(0, bandTop, canvas.width, height).data;

    const inked = new Uint8Array(canvas.width);
    let inkedColumns = 0;
    for (let column = 0; column < canvas.width; column += 1) {
      for (let row = 0; row < height; row += 1) {
        const index = (row * canvas.width + column) * 4;
        // Anything darker than mid-grey counts as ink (the page is white).
        if (band[index] < 140 && band[index + 3] > 0) {
          inked[column] = 1;
          inkedColumns += 1;
          break;
        }
      }
    }

    const info = {
      left: null as number | null,
      right: null as number | null,
      inkedColumns,
      band: { top: bandTop, bottom: bandBottom },
      canvas: { width: canvas.width, height: canvas.height },
      pxPerPoint,
    };
    if (!inkedColumns) return info;

    // Letters have gaps inside a word, so the ink is grouped into runs with a
    // gap tolerance of about a fifth of an em; the run that overlaps the box
    // most is the printed word.
    const tolerance = Math.max(2, Math.round(box.height * 0.22 * pxPerPoint));
    const boxLeft = box.x * pxPerPoint;
    const boxRight = (box.x + box.width) * pxPerPoint;
    const from = Math.max(0, Math.floor(boxLeft - tolerance * 3));
    const to = Math.min(canvas.width - 1, Math.ceil(boxRight + tolerance * 3));

    // Runs of ink, closed where a gap is wider than the tolerance.
    interface InkRun {
      left: number;
      right: number;
      overlap: number;
    }
    const runs: InkRun[] = [];
    let runStart = -1;
    let lastInk = -1;
    for (let column = from; column <= to; column += 1) {
      if (!inked[column]) continue;
      if (runStart >= 0 && column - lastInk > tolerance) {
        runs.push({ left: runStart, right: lastInk + 1, overlap: 0 });
        runStart = -1;
      }
      if (runStart < 0) runStart = column;
      lastInk = column;
    }
    if (runStart >= 0) runs.push({ left: runStart, right: lastInk + 1, overlap: 0 });

    let best: InkRun | null = null;
    for (const run of runs) {
      run.overlap = Math.min(run.right, boxRight) - Math.max(run.left, boxLeft);
      if (!best || run.overlap > best.overlap) best = run;
    }
    if (!best) return info;

    info.left = Number((best.left / pxPerPoint).toFixed(2));
    info.right = Number((best.right / pxPerPoint).toFixed(2));
    return info;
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

    const pending = this.flashTimers.get(page);
    if (pending) window.clearTimeout(pending);
    this.flashTimers.set(
      page,
      window.setTimeout(() => {
        // Re-renders replace page views, so look the overlay up again.
        const current = this.pages.find((p) => p.page === page);
        if (current) current.overlay.hidden = true;
        this.flashTimers.delete(page);
      }, FLASH_MS),
    );
  }

  // ---------------------------------------------------------------- find

  private findHits: { page: number; boxes: PdfBox[] }[] = [];
  private findIndex = 0;
  /** Bumped per search so a slow page cannot overwrite a newer query's hits. */
  private findToken = 0;

  /**
   * Search every page's text for `query`.
   *
   * Pages are read one at a time and awaited, so a 167-page document keeps the
   * UI alive instead of blocking while every page is parsed.
   */
  async findText(query: string): Promise<{ matches: number; pages: number }> {
    const needle = query.trim().toLowerCase();
    const token = ++this.findToken;
    this.findHits = [];
    this.findIndex = 0;
    for (const view of this.pages) view.findLayer.replaceChildren();
    if (!needle || !this.doc) return { matches: 0, pages: 0 };

    let pages = 0;
    for (const view of this.pages) {
      const hits = await this.findOnPage(view, needle);
      if (token !== this.findToken) return { matches: 0, pages: 0 };
      if (!hits.length) continue;
      pages += 1;
      for (const boxes of hits) this.findHits.push({ page: view.page, boxes });
    }
    this.paintFind();
    return { matches: this.findHits.length, pages };
  }

  /** Highlight match `index` (wrapping) and bring its page into view. */
  showFind(index: number): { matches: number; index: number } {
    const count = this.findHits.length;
    if (!count) return { matches: 0, index: 0 };
    this.findIndex = ((index % count) + count) % count;
    this.paintFind();

    const hit = this.findHits[this.findIndex];
    const view = this.pages.find((page) => page.page === hit.page);
    // Scroll only when the page is out of sight: stepping through several hits
    // on the page you are reading should not move the view under you.
    const box = view?.element.getBoundingClientRect();
    const visible = box ? box.top >= -8 && box.top < window.innerHeight - 40 : false;
    if (view && !visible) view.element.scrollIntoView({ block: "center" });
    return { matches: count, index: this.findIndex };
  }

  clearFind(): void {
    this.findToken += 1;
    this.findHits = [];
    this.findIndex = 0;
    for (const view of this.pages) view.findLayer.replaceChildren();
  }

  private async findOnPage(view: PageView, needle: string): Promise<PdfBox[][]> {
    const items = await this.textItemsFor(view.page);
    if (!items?.length) return [];

    const found: PdfBox[][] = [];
    for (const line of pdfLines(items)) {
      const { lower, origin } = foldedChars(line.text);
      let from = 0;
      for (;;) {
        const at = lower.indexOf(needle, from);
        if (at < 0) break;
        const end = at + needle.length;
        // Only accept a hit that starts and ends on a whole original character.
        const startsChar = at === 0 || origin[at] !== origin[at - 1];
        const endsChar = end >= lower.length || origin[end] !== origin[end - 1];
        if (startsChar && endsChar) {
          const first = origin[at];
          const last = origin[end - 1];
          const boxes = line.spans
            .filter((span) => span.end > first && span.start <= last)
            .map((span) => this.itemBox(items[span.index], view));
          if (boxes.length) found.push(boxes);
        }
        from = at + 1;
      }
    }
    return found;
  }

  /** The printed box of one text item, in PDF points from the top of the page. */
  private itemBox(item: PdfTextItem, view: PageView): PdfBox {
    const height = item.height || 10;
    return {
      x: item.transform[4],
      y: view.points.height - item.transform[5] - height * 0.8,
      width: Math.max(item.width, 1),
      height: height,
    };
  }

  private paintFind(): void {
    for (const view of this.pages) view.findLayer.replaceChildren();
    this.findHits.forEach((hit, index) => {
      const view = this.pages.find((page) => page.page === hit.page);
      if (!view) return;
      for (const box of hit.boxes) {
        const div = document.createElement("div");
        div.className = "pdf-find-box";
        if (index === this.findIndex) div.classList.add("is-current");
        div.style.left = `${box.x * view.scale}px`;
        div.style.top = `${box.y * view.scale}px`;
        div.style.width = `${Math.max(box.width, 2) * view.scale}px`;
        div.style.height = `${Math.max(box.height, 2) * view.scale}px`;
        view.findLayer.append(div);
      }
    });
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

/**
 * Characters that continue a word: letters, digits, apostrophes, hyphens, and
 * the dot — `7.5` and `e.g` are single words, so splitting on the dot would
 * leave two one-character stumps that no click can select.
 */
const WORD_CHAR = /[\p{L}\p{N}''’\-.]/u;

/** Punctuation a word may pick up at its edges but does not own. */
const WORD_EDGE = /[.\-–]/;

/**
 * Words in a line of text, with their offsets.
 *
 * Runs of {@link WORD_CHAR} are trimmed of edge punctuation, so `end.` yields
 * `end` and `7.5` stays whole. Single characters are kept: they are useless as
 * targets but often the deciding neighbour (`out of 6 AI tools`).
 */
function tokensIn(text: string): { text: string; start: number; end: number }[] {
  const tokens: { text: string; start: number; end: number }[] = [];
  let start = -1;
  for (let index = 0; index <= text.length; index += 1) {
    const inWord = index < text.length && WORD_CHAR.test(text[index]);
    if (inWord && start < 0) {
      start = index;
    } else if (!inWord && start >= 0) {
      let from = start;
      let to = index;
      while (from < to && WORD_EDGE.test(text[from])) from += 1;
      while (to > from && WORD_EDGE.test(text[to - 1])) to -= 1;
      // Single characters stay: `6` in "(out of 6 AI tools)" is one of the
      // strongest cues for picking the right occurrence of a short word.
      if (to > from) tokens.push({ text: text.slice(from, to), start: from, end: to });
      start = -1;
    }
  }
  return tokens;
}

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
  // Two or more letters is a word — `AI`, `of`, `the`. Treating short words as
  // glyphs let a formula run swallow a whole prose line (any hyphen in it made
  // `operators > 0` true), so double-clicking a word selected the line.
  if (/[A-Za-z]{2,}/.test(text)) return false;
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
/** The text item whose box contains the point, preferring the nearest baseline. */
function itemAt(
  items: PdfTextItem[],
  x: number,
  yUp: number,
): { item: PdfTextItem; index: number } | null {
  let best: { item: PdfTextItem; index: number } | null = null;
  for (const item of items) {
    if (!item.str.trim()) continue;
    const [, , , , ex, ey] = item.transform;
    const width = item.width;
    const height = item.height;
    if (x < ex - 2 || x > ex + width + 2) continue;
    // The baseline sits at `ey`. The window is asymmetric — most of a glyph
    // sits above its baseline, a little below — and deliberately narrower than
    // the leading, so a click in the blank margin beside a short line cannot
    // be answered with a word from the line above.
    const em = height || 10;
    if (yUp < ey - em * 0.72 || yUp > ey + em * 0.38) continue;
    if (best && Math.abs(ey - yUp) >= Math.abs(best.item.transform[5] - yUp)) continue;
    const index = Math.min(
      item.str.length - 1,
      Math.max(0, Math.floor(((x - ex) / Math.max(width, 0.001)) * item.str.length)),
    );
    best = { item, index };
  }
  return best;
}

/** Client rect of one character in a text node, or null. */
function charRect(node: Text, index: number): DOMRect | null {
  const range = document.createRange();
  range.setStart(node, index);
  range.setEnd(node, Math.min(index + 1, node.data.length));
  return range.getClientRects()[0] ?? null;
}

/**
 * Index of the character whose glyph box contains `clientX`.
 *
 * Binary search over single-character ranges: `Range.getClientRects()` is the
 * only portable way to ask the browser where a character actually sits, and it
 * is exact — no assumptions about glyph widths.
 */
function characterAtX(node: Text, clientX: number): number {
  const length = node.data.length;
  if (!length) return -1;
  const rectAt = (index: number): DOMRect | null => charRect(node, index);
  let low = 0;
  let high = length - 1;
  let nearest = 0;
  let bestDistance = Number.POSITIVE_INFINITY;
  while (low <= high) {
    const mid = (low + high) >> 1;
    const rect = rectAt(mid);
    if (!rect) {
      low = mid + 1;
      continue;
    }
    if (clientX < rect.left) high = mid - 1;
    else if (clientX > rect.right) low = mid + 1;
    else return mid;
    const distance = Math.min(Math.abs(clientX - rect.left), Math.abs(clientX - rect.right));
    if (distance < bestDistance) {
      bestDistance = distance;
      nearest = mid;
    }
  }
  return nearest;
}

function expandWord(text: string, index: number): { text: string; start: number; end: number } | null {
  const tokens = tokensIn(text);
  const at = tokens.find((token) => index >= token.start && index < token.end);
  if (at) return at;
  // Clicked a space or punctuation: take the word just before it, if any.
  let best: { text: string; start: number; end: number } | null = null;
  for (const token of tokens) {
    if (token.end <= index + 1 && (!best || token.end > best.end)) best = token;
  }
  return best;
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
