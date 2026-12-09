/**
 * Modal dialogs: one host element, several small builders.
 *
 * Everything returns a Promise so call sites read as `const name = await
 * promptText(...)`. Escape and a click on the backdrop cancel.
 */
const modal = () => document.getElementById("modal") as HTMLElement;
const card = () => document.getElementById("modal-card") as HTMLElement;

let cancelCurrent: (() => void) | null = null;
/** Settles the open dialog's promise when it is dismissed rather than answered. */
let dismissCurrent: (() => void) | null = null;
/** The pending hide, and a counter that invalidates it when a new dialog opens. */
let hideTimer = 0;
let generation = 0;

/** Close the open dialog, settling its promise as a cancellation. */
export function closeModal(): void {
  if (cancelCurrent) cancelCurrent();
}

/** Open a modal; `build` fills the card and receives a `close` callback. */
export function openModal(
  title: string,
  build: (body: HTMLElement, close: (dismissed?: boolean) => void) => void,
): void {
  closeModal();

  // Closing a dialog removes the focused input, which drops focus to <body>
  // and leaves the next keystroke with nowhere to go. Remember where it was.
  const previousFocus =
    document.activeElement instanceof HTMLElement ? document.activeElement : null;

  // A hide scheduled by the dialog being replaced must not blank this one:
  // `close()` waits 90 ms for the fade, and dialogs are often opened back to
  // back (`closeModal(); showSettings();`).
  const mine = ++generation;
  window.clearTimeout(hideTimer);

  const host = modal();
  const box = card();
  box.replaceChildren();

  const header = document.createElement("div");
  header.className = "modal-head";
  const heading = document.createElement("span");
  heading.className = "modal-title";
  heading.id = "modal-title";
  heading.textContent = title;
  // Every dialog is announced by its own title rather than as a bare "dialog".
  box.setAttribute("aria-labelledby", "modal-title");
  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "btn tiny ghost";
  closeBtn.textContent = "Close";
  header.append(heading, closeBtn);

  const body = document.createElement("div");
  body.className = "modal-body";

  box.append(header, body);
  host.hidden = false;
  requestAnimationFrame(() => host.classList.add("open"));

  /**
   * Fade out and clean up. `dismissed` is false when a button in the body
   * already answered the promise — otherwise closing with ×, Escape or the
   * backdrop would leave the caller awaiting forever.
   */
  const close = (dismissed = true): void => {
    // A late close from a dialog that has already been replaced must not touch
    // the host: it would blank the new card and cancel its promise.
    if (mine !== generation) return;
    host.classList.remove("open");
    if (dismissed) dismissCurrent?.();
    dismissCurrent = null;
    cancelCurrent = null;
    window.clearTimeout(hideTimer);
    if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
    hideTimer = window.setTimeout(() => {
      if (mine !== generation) return; // a newer dialog owns the card now
      host.hidden = true;
      box.replaceChildren();
    }, 90);
  };
  cancelCurrent = () => close(true);

  closeBtn.addEventListener("click", () => close(true));
  host.onclick = (event) => {
    if (event.target === host) close(true);
  };

  build(body, close);
}

/** Single-line text prompt. Resolves with the trimmed value, or null. */
export function promptText(
  title: string,
  label: string,
  initial = "",
  placeholder = "",
  okLabel = "Create",
): Promise<string | null> {
  return new Promise((resolve) => {
    openModal(title, (body, close) => {
      const field = document.createElement("label");
      field.className = "field";
      const caption = document.createElement("span");
      caption.className = "field-label";
      caption.textContent = label;
      const input = document.createElement("input");
      input.className = "field-input";
      input.value = initial;
      input.placeholder = placeholder;
      field.append(caption, input);

      const actions = document.createElement("div");
      actions.className = "modal-actions";
      const cancel = document.createElement("button");
      cancel.type = "button";
      cancel.className = "btn ghost";
      cancel.textContent = "Cancel";
      const ok = document.createElement("button");
      ok.type = "button";
      ok.className = "btn primary";
      ok.textContent = okLabel;

      const submit = () => {
        const value = input.value.trim();
        if (!value) return;
        close(false);
        resolve(value);
      };

      dismissCurrent = () => resolve(null);
      cancel.addEventListener("click", () => {
        close(true);
        resolve(null);
      });
      ok.addEventListener("click", submit);
      input.addEventListener("keydown", (event) => {
        if (event.key === "Enter") submit();
      });

      actions.append(cancel, ok);
      body.append(field, actions);
      input.focus();
      input.select();
    });
  });
}

/** Yes/no confirmation. Resolves `true` only when the confirm button is used. */
export function confirmAction(title: string, message: string, okLabel = "Continue"): Promise<boolean> {
  return new Promise((resolve) => {
    openModal(title, (body, close) => {
      const text = document.createElement("p");
      text.className = "modal-text";
      text.textContent = message;

      const actions = document.createElement("div");
      actions.className = "modal-actions";
      const cancel = document.createElement("button");
      cancel.type = "button";
      cancel.className = "btn ghost";
      cancel.textContent = "Cancel";
      const ok = document.createElement("button");
      ok.type = "button";
      ok.className = "btn primary";
      ok.textContent = okLabel;

      dismissCurrent = () => resolve(false);
      cancel.addEventListener("click", () => {
        close(true);
        resolve(false);
      });
      ok.addEventListener("click", () => {
        close(false);
        resolve(true);
      });

      actions.append(cancel, ok);
      body.append(text, actions);
      ok.focus();
    });
  });
}
