/**
 * Per-project LaTeX build settings: which file is the main document, which
 * engine compiles it, and the extra arguments passed through to that engine.
 *
 * The dialog is built on `openModal` from ./dialogs, so the themed card, the
 * backdrop, the fade and the `aria-labelledby` wiring are inherited. Nothing
 * else is imported — main.ts imports this module, so importing it back (or any
 * module that imports it) would create the kind of cycle that throws while the
 * module graph is still initialising.
 *
 * Fields are appended straight into `.modal-body`, whose own `display:flex;
 * flex-direction:column; gap:12px` spaces them; a wrapper element would need a
 * new class just to repeat that layout, so there is no wrapper.
 *
 * New CSS class the parent needs to add to styles.css (none exists yet):
 *   .project-settings-warning  the "engine is not installed" line:
 *                              margin:0; font-size:12px; color:var(--error)
 *
 * Existing classes reused as-is: .field, .field-label, .field-input,
 * .modal-text, .modal-actions, .btn, .btn.ghost, .btn.primary, .btn.tiny.
 */
import { openModal } from "./dialogs";

/** Engine ids in the order the select lists them. `auto` is always first. */
export const ENGINES = [
  "auto",
  "tectonic",
  "latexmk",
  "latexmk-xelatex",
  "latexmk-lualatex",
] as const;

export interface ProjectSettingsView {
  /** Relative path of the main document, or "" when nothing is chosen. */
  main: string;
  /** One of ENGINES; kept as a string because it round-trips through config. */
  engine: string;
  /** Space-separated, exactly as the user types it. */
  extraArgs: string;
}

export interface ProjectSettingsDialogOptions {
  current: ProjectSettingsView;
  /** Every .tex in the project, relative paths, sorted. */
  texFiles: string[];
  /** Detected main document, offered as "Detected: …" next to a Use button. */
  detected: string;
  /** Live engine availability from the backend, e.g. { tectonic: true, latexmk: false }. */
  available: Record<string, boolean>;
  onSave: (next: ProjectSettingsView) => void;
}

interface EngineChoice {
  value: string;
  label: string;
  /**
   * The binary availability is keyed by, or null for `auto` (which needs none
   * in particular — it falls back). All three latexmk modes share one binary,
   * so keying on `available[value]` would wrongly disable XeLaTeX/LuaLaTeX
   * when the backend only reports "latexmk".
   */
  binary: string | null;
}

const ENGINE_CHOICES: EngineChoice[] = [
  { value: "auto", label: "Automatic (Tectonic, else latexmk)", binary: null },
  { value: "tectonic", label: "Tectonic", binary: "tectonic" },
  { value: "latexmk", label: "latexmk (pdfLaTeX)", binary: "latexmk" },
  { value: "latexmk-xelatex", label: "latexmk (XeLaTeX)", binary: "latexmk" },
  { value: "latexmk-lualatex", label: "latexmk (LuaLaTeX)", binary: "latexmk" },
];

/**
 * Whether an engine's binary is usable. A key the backend did not report is
 * treated as present: an incomplete map must not disable the whole list, and
 * an optimistic select at worst produces the warning the compile would have
 * produced anyway.
 */
function isInstalled(choice: EngineChoice, available: Record<string, boolean>): boolean {
  return choice.binary === null || available[choice.binary] !== false;
}

/**
 * The warning text for `engine`, or null when it can run. `auto` only warns
 * when neither engine exists, because it is a fallback rather than a pick.
 */
function unavailableText(engine: string, available: Record<string, boolean>): string | null {
  if (engine === "auto") {
    const anyEngine = available.tectonic !== false || available.latexmk !== false;
    return anyEngine ? null : "No LaTeX engine is installed — compile will fail.";
  }

  const choice = ENGINE_CHOICES.find((entry) => entry.value === engine);
  if (!choice || choice.binary === null) return null;
  if (available[choice.binary] !== false) return null;
  return `${choice.binary} is not installed — compile will fail.`;
}

/**
 * Open the project settings dialog. `onSave` is called once, with trimmed
 * values, only when Save (or Enter in the arguments field) is used; every
 * dismissal path leaves the project untouched.
 */
export function openProjectSettingsDialog(options: ProjectSettingsDialogOptions): void {
  const { available } = options;
  const detected = options.detected.trim();

  openModal("Project settings", (body, close) => {
    // A saved engine that is not in the list (older build, hand-edited config)
    // would leave the select blank; fall back to `auto` so the dialog still
    // describes a valid build rather than silently keeping an unknown id.
    const engineValue = ENGINE_CHOICES.some((choice) => choice.value === options.current.engine)
      ? options.current.engine
      : "auto";

    // --- main document -----------------------------------------------------

    const mainField = document.createElement("div");
    mainField.className = "field";

    const mainLabel = document.createElement("label");
    mainLabel.className = "field-label";
    mainLabel.htmlFor = "project-settings-main";
    mainLabel.textContent = "Main document";

    const mainSelect = document.createElement("select");
    mainSelect.className = "field-input";
    mainSelect.id = "project-settings-main";

    // "" is the documented "nothing chosen" value. Without this first option a
    // select cannot represent it, so saving an untouched dialog would silently
    // promote whichever .tex happens to sort first.
    const autoMain = document.createElement("option");
    autoMain.value = "";
    autoMain.textContent = "Detect automatically";
    mainSelect.append(autoMain);

    const files = Array.from(new Set(options.texFiles.map((file) => file.trim()).filter(Boolean)));
    // A main document outside the scanned set (deleted file, unlisted folder)
    // is kept as an option so opening the dialog cannot rewrite the setting.
    const currentMain = options.current.main.trim();
    if (currentMain && !files.includes(currentMain)) files.push(currentMain);

    for (const file of files) {
      const option = document.createElement("option");
      option.value = file;
      option.textContent = file;
      mainSelect.append(option);
    }
    mainSelect.value = currentMain;

    mainField.append(mainLabel, mainSelect);

    // --- detected main document -------------------------------------------

    const detectedRow = document.createElement("p");
    detectedRow.className = "modal-text";
    const detectedText = document.createElement("span");
    const useDetected = document.createElement("button");
    useDetected.type = "button";
    useDetected.className = "btn tiny ghost";
    useDetected.textContent = "Use";
    detectedRow.append(detectedText, document.createTextNode(" "), useDetected);
    mainField.append(detectedRow);

    /** Shown only while there is a detection the current pick does not already use. */
    function syncDetected(): void {
      const applies = detected !== "" && detected !== mainSelect.value;
      detectedRow.hidden = !applies;
      if (!applies) return;
      detectedText.textContent = `Detected: ${detected}`;
      // "Use" alone is meaningless out of context in a screen reader's list.
      useDetected.setAttribute("aria-label", `Use the detected main document, ${detected}`);
    }

    useDetected.addEventListener("click", () => {
      mainSelect.value = detected;
      syncDetected();
      mainSelect.focus();
    });

    // --- engine ------------------------------------------------------------

    const engineField = document.createElement("div");
    engineField.className = "field";

    const engineLabel = document.createElement("label");
    engineLabel.className = "field-label";
    engineLabel.htmlFor = "project-settings-engine";
    engineLabel.textContent = "Engine";

    const engineSelect = document.createElement("select");
    engineSelect.className = "field-input";
    engineSelect.id = "project-settings-engine";
    engineSelect.setAttribute("aria-describedby", "project-settings-engine-warning");

    for (const choice of ENGINE_CHOICES) {
      const option = document.createElement("option");
      option.value = choice.value;
      option.textContent = choice.label;
      // Disabled rather than hidden: hiding would make the list differ between
      // machines for no visible reason, and would hide the reason a saved
      // project suddenly fails to compile. Disabled still shows the current
      // pick, so the warning below can point at it.
      option.disabled = !isInstalled(choice, available);
      engineSelect.append(option);
    }
    engineSelect.value = engineValue;

    const warning = document.createElement("p");
    warning.className = "project-settings-warning";
    warning.id = "project-settings-engine-warning";
    warning.setAttribute("role", "alert");

    /** Keep the alert's text and its visibility in one place, after any change. */
    function updateWarning(): void {
      const text = unavailableText(engineSelect.value, available);
      warning.textContent = text ?? "";
      warning.hidden = text === null;
    }

    engineSelect.addEventListener("change", updateWarning);
    engineField.append(engineLabel, engineSelect, warning);

    // --- extra arguments ---------------------------------------------------

    const argsField = document.createElement("div");
    argsField.className = "field";

    const argsLabel = document.createElement("label");
    argsLabel.className = "field-label";
    argsLabel.htmlFor = "project-settings-args";
    argsLabel.textContent = "Extra arguments";

    const argsInput = document.createElement("input");
    argsInput.className = "field-input";
    argsInput.id = "project-settings-args";
    argsInput.type = "text";
    argsInput.value = options.current.extraArgs;
    // A bare example beats a placeholder: the value survives as the user reads.
    argsInput.setAttribute("aria-describedby", "project-settings-args-hint");

    const argsHint = document.createElement("p");
    argsHint.className = "modal-text";
    argsHint.id = "project-settings-args-hint";
    argsHint.textContent = "Passed to the engine, e.g. -shell-escape";

    argsField.append(argsLabel, argsInput, argsHint);

    // --- actions -----------------------------------------------------------

    const actions = document.createElement("div");
    actions.className = "modal-actions";
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.className = "btn ghost";
    cancel.textContent = "Cancel";
    const save = document.createElement("button");
    save.type = "button";
    save.className = "btn primary";
    save.textContent = "Save";

    function submit(): void {
      const next: ProjectSettingsView = {
        main: mainSelect.value.trim(),
        engine: engineSelect.value,
        extraArgs: argsInput.value.trim(),
      };
      close(false);
      options.onSave(next);
    }

    actions.append(cancel, save);
    cancel.addEventListener("click", () => close(true));
    save.addEventListener("click", submit);

    argsInput.addEventListener("keydown", (event) => {
      // Enter while an IME is composing belongs to the IME, not to Save.
      if (event.isComposing) return;
      if (event.key !== "Enter") return;
      event.preventDefault();
      submit();
    });

    mainSelect.addEventListener("change", syncDetected);

    // dialogs.ts advertises Escape-to-dismiss but the host installs no listener
    // for it today. The defaultPrevented guard keeps this from acting twice if
    // the host ever grows one ahead of this handler.
    body.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      close(true);
    });

    body.append(mainField, engineField, argsField, actions);

    syncDetected();
    updateWarning();
    mainSelect.focus();
  });
}
