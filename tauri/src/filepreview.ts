/**
 * Previews for files the text editor cannot hold: images and PDFs.
 *
 * These are project files the user clicked in the tree, not the compiled output
 * — that one lives in the right-hand pane and is wired to SyncTeX. Nothing here
 * is editable, so the surface is deliberately plain: fit to the pane, scroll,
 * and get out of the way.
 */
import * as pdfjs from "pdfjs-dist";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

export type PreviewKind = "text" | "image" | "pdf" | "other";

const IMAGE_EXTENSIONS = new Set(["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"]);
/** Text files the LaTeX editor can edit without pretending they are LaTeX. */
const TEXT_EXTENSIONS = new Set([
  "tex", "bib", "sty", "cls", "txt", "md", "markdown", "csv", "tsv",
  "json", "yaml", "yml", "toml", "ini", "cfg", "conf", "log", "out",
  "bbl", "aux", "toc", "lco", "def", "dtx", "ins", "ltx",
]);

/** What the editor should do with this path. */
export function previewKind(path: string): PreviewKind {
  const name = path.split(/[\\/]/).pop() ?? path;
  const dot = name.lastIndexOf(".");
  // Dotfiles are text, not an extension called "".
  if (dot <= 0) return "text";
  const extension = name.slice(dot + 1).toLowerCase();
  if (IMAGE_EXTENSIONS.has(extension)) return "image";
  if (extension === "pdf") return "pdf";
  if (TEXT_EXTENSIONS.has(extension)) return "text";
  return "other";
}

const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  svg: "image/svg+xml",
  bmp: "image/bmp",
  avif: "image/avif",
};

export function imageMime(path: string): string {
  const extension = path.split(".").pop()?.toLowerCase() ?? "";
  return MIME[extension] ?? "application/octet-stream";
}

/** One rendered image, sized to the pane and centred. */
export function renderImage(host: HTMLElement, path: string, base64: string): void {
  const image = document.createElement("img");
  image.className = "preview-image";
  image.alt = path.split(/[\\/]/).pop() ?? "image";
  image.src = `data:${imageMime(path)};base64,${base64}`;
  host.replaceChildren(image);
}

/**
 * Render every page of a PDF into the pane, fit to its width.
 *
 * A second PDF viewer on purpose: the compiled-output preview owns SyncTeX,
 * zoom persistence and the find bar, and none of that applies to a paper the
 * user opened to read. This one is a stack of canvases and a `ResizeObserver`.
 */
export async function renderPdf(
  host: HTMLElement,
  base64: string,
  isCurrent: () => boolean,
): Promise<void> {
  const bytes = base64ToBytes(base64);
  const task = pdfjs.getDocument({ data: bytes });
  const doc = await task.promise;
  if (!isCurrent()) {
    await task.destroy();
    return;
  }

  const pages = document.createElement("div");
  pages.className = "preview-pages";
  host.replaceChildren(pages);

  const dpr = window.devicePixelRatio || 1;
  const render = async (): Promise<void> => {
    const available = Math.max(320, host.clientWidth - 48);
    pages.replaceChildren();
    for (let number = 1; number <= doc.numPages; number += 1) {
      if (!isCurrent()) return;
      const page = await doc.getPage(number);
      const base = page.getViewport({ scale: 1 });
      const scale = Math.min(available / base.width, 3);
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement("canvas");
      canvas.className = "preview-page";
      canvas.width = Math.floor(viewport.width * dpr);
      canvas.height = Math.floor(viewport.height * dpr);
      canvas.style.width = `${Math.floor(viewport.width)}px`;
      canvas.style.height = `${Math.floor(viewport.height)}px`;
      pages.append(canvas);
      await page.render({
        canvas,
        viewport,
        transform: dpr === 1 ? undefined : [dpr, 0, 0, dpr, 0, 0],
      }).promise;
    }
  };

  await render();

  // The divider and the window both resize this pane. Re-render after the drag
  // settles rather than per animation frame.
  let timer = 0;
  const observer = new ResizeObserver(() => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (!isCurrent()) {
        observer.disconnect();
        return;
      }
      void render();
    }, 250);
  });
  observer.observe(host);
}

/** Bytes out of the base64 the Rust command returns. */
export function base64ToBytes(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

/** A card for a file that has no preview: size, and a way out to its app. */
export function renderOther(host: HTMLElement, name: string, size: number | null): HTMLElement {
  const card = document.createElement("div");
  card.className = "preview-card";
  const extension = name.includes(".") ? name.split(".").pop()!.toUpperCase() : "FILE";
  const badge = document.createElement("span");
  badge.className = "preview-badge";
  badge.textContent = extension;
  const title = document.createElement("p");
  title.className = "preview-name";
  title.textContent = name;
  const meta = document.createElement("p");
  meta.className = "preview-meta";
  meta.textContent = size === null ? "No preview for this file type" : `${formatBytes(size)} · no preview`;
  const open = document.createElement("button");
  open.type = "button";
  open.className = "btn small";
  open.textContent = "Open with the system app";
  card.append(badge, title, meta, open);
  host.replaceChildren(card);
  return open;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}
