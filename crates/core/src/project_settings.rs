//! Per-project settings: which engine to compile with, which file to compile,
//! extra command-line arguments.
//!
//! They live in `.latexpad/project.json` *inside* the project folder rather
//! than in a global config, so they travel with the folder: a git clone, a zip
//! import or a copied directory keeps the chosen engine and main document.
//! `.latexpad` is already the hidden build directory (`compiler::BUILD_DIR`), so
//! writing there adds no visible clutter and every tree walk already skips it.
//!
//! The JSON is read and written here, by hand, for two reasons. `serde_json` is
//! not a dependency of this crate (only the Tauri layer links it) and the format
//! is closed: three flat fields, written only by [`save`]. More importantly the
//! reader must be tolerant in a way a derived deserialiser is not — a
//! hand-edited file with a typo has to degrade to defaults, because a project
//! that will not open is much worse than one that opens with the default engine.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Directory holding this file and the build output.
pub const SETTINGS_DIR: &str = ".latexpad";

/// File name of the settings document; the full path comes from [`path_for`].
pub const SETTINGS_FILE: &str = "project.json";

/// Engine choices the rest of the app understands, in menu order.
///
/// `auto` is first because it is what a project gets until its author chooses,
/// and because it is the only value that is always valid: saving a name not in
/// this list would hand the compiler an engine it cannot start.
pub const ENGINES: [&str; 5] = [
    "auto",
    "tectonic",
    "latexmk",
    "latexmk-xelatex",
    "latexmk-lualatex",
];

/// A `.tex` file larger than this is not something anyone typed by hand (a
/// generated table dump, a machine-written data file). Scanning it would cost
/// more memory than a whole chapter just to look for one command, so it is
/// skipped instead.
const MAX_SCAN_BYTES: u64 = 2 * 1024 * 1024;

/// Ceiling on the number of `.tex` files examined in one detection. Templates
/// are sometimes copied wholesale, `figures/`-style trees included, and the
/// result is used on the file-open path where a multi-second walk is felt.
const MAX_SCAN_FILES: usize = 2000;

/// Cap on directory recursion depth. No LaTeX project nests chapters eight
/// folders deep, and the cap bounds the recursion when the tree contains a
/// symlink loop (a link to an ancestor is otherwise walked until the stack
/// runs out; the file budget alone does not help a loop with no `.tex` files).
const MAX_DEPTH: usize = 8;

/// Root-level names that conventionally hold `\documentclass`. Outside
/// `main.tex` these are the names people actually give a whole-document file.
const ROOT_NAMES: [&str; 4] = ["paper.tex", "thesis.tex", "report.tex", "document.tex"];

/// Everything a project remembers between sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectSettings {
    /// Main document, `/`-separated and relative to the project root.
    ///
    /// `None` means "detect one": a project imported from an archive or opened
    /// for the first time has no settings file at all.
    pub main: Option<String>,
    /// One of [`ENGINES`].
    pub engine: String,
    /// Extra arguments passed to the engine, e.g. `-shell-escape`.
    pub extra_args: Vec<String>,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            main: None,
            engine: "auto".to_string(),
            extra_args: Vec::new(),
        }
    }
}

/// Location of the settings file for `root` (whether or not it exists yet).
pub fn path_for(root: &Path) -> PathBuf {
    root.join(SETTINGS_DIR).join(SETTINGS_FILE)
}

/// Read the settings for `root`.
///
/// Never fails. A missing file, an unreadable one, a directory where the file
/// should be, or JSON that does not parse all mean the same thing to the app:
/// no preferences recorded, use the defaults. A `main` that would leave the
/// project is dropped even when the rest of the file is fine, because this file
/// can be hand-edited or arrive inside an imported archive and reading it must
/// not produce a path outside the folder the user opened.
pub fn load(root: &Path) -> ProjectSettings {
    let Ok(text) = std::fs::read_to_string(path_for(root)) else {
        return ProjectSettings::default();
    };
    let Some(fields) = parse_object(&text) else {
        return ProjectSettings::default();
    };

    let mut settings = ProjectSettings::default();

    if let Some(engine) = field(&fields, "engine").and_then(Value::as_str) {
        // An engine name written by another build of the app is not corruption:
        // `auto` still compiles, and discarding the file over it would take
        // `main` down with it.
        if ENGINES.contains(&engine) {
            settings.engine = engine.to_string();
        }
    }

    settings.main = field(&fields, "main")
        .and_then(Value::as_str)
        .and_then(safe_main);

    if let Some(items) = field(&fields, "extra_args").and_then(Value::as_array) {
        // Non-string entries are dropped rather than failing the load: the
        // arguments are advisory, and one bad element must not lose the rest.
        settings.extra_args = items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }

    settings
}

/// Write the settings for `root`, creating `.latexpad` if needed.
///
/// Fails on an engine outside [`ENGINES`] and on a `main` that is empty,
/// absolute or contains `..`, so a bad value is reported at the call site
/// instead of being stored and misread on the next load. The write is atomic
/// (temp file then rename) for the same reason document saves are: a crash or a
/// full disk mid-write must not leave a truncated settings file behind.
pub fn save(root: &Path, settings: &ProjectSettings) -> Result<(), String> {
    if !ENGINES.contains(&settings.engine.as_str()) {
        return Err(format!(
            "unknown engine {:?}: expected one of {}",
            settings.engine,
            ENGINES.join(", ")
        ));
    }
    // Normalise while validating, so what lands on disk is the same string
    // `detect_main` would produce: `./main.tex` and `main.tex` mean one file.
    let main = match &settings.main {
        Some(main) => Some(safe_main(main).ok_or_else(|| {
            format!("main document must be a relative path inside the project: {main:?}")
        })?),
        None => None,
    };

    let dir = root.join(SETTINGS_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    let path = path_for(root);
    let text = to_json(&ProjectSettings {
        main,
        ..settings.clone()
    });
    let tmp = dir.join(format!("{SETTINGS_FILE}.tmp"));
    std::fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;

    // `fs::rename` replaces the destination on Windows too; deleting it first
    // only opened a window where the saved settings did not exist.
    std::fs::rename(&tmp, &path).map_err(|e| format!("rename {}: {e}", path.display()))
}

/// Find the document a project compiles, as a `/`-separated path relative to
/// `root`.
///
/// `\documentclass` is the only reliable signal for a compilable root: chapter
/// files have none, and `\begin{document}` also appears in files that only
/// include each other. Among the files that have it, the ranking is
/// `main.tex` anywhere, then the conventional whole-document names at the root,
/// then the shallowest path, then alphabetical — the last step so the answer is
/// stable across runs and filesystems rather than "whichever `read_dir`
/// returned first".
pub fn detect_main(root: &Path) -> Option<String> {
    if !root.is_dir() {
        return None;
    }
    let mut found: Vec<(u8, usize, String)> = Vec::new();
    let mut budget = MAX_SCAN_FILES;
    walk_candidates(root, root, 0, &mut budget, &mut found);

    // The tuple is already the ranking, so a plain lexicographic sort is it.
    found.sort();
    found.into_iter().next().map(|(_, _, rel)| rel)
}

/// Collect `(rank, depth, relative path)` for every `.tex` file that has a
/// `\documentclass`, spending from `budget` one file at a time.
fn walk_candidates(
    root: &Path,
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    out: &mut Vec<(u8, usize, String)>,
) {
    if depth > MAX_DEPTH || *budget == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        // A folder we cannot read is one folder, not a failed detection: the
        // rest of the tree may still hold the main document.
        return;
    };
    // Sorted so that running out of budget always cuts the same tail; the
    // ranking below does not depend on visit order, but the budget boundary
    // otherwise would.
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();

    for path in paths {
        if *budget == 0 {
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Hidden entries: `.latexpad` (this file, and the build output),
        // VCS metadata, editor backups.
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk_candidates(root, &path, depth + 1, budget, out);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("tex") {
            continue;
        }
        *budget -= 1;

        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > MAX_SCAN_BYTES {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else {
            // Not UTF-8: not a document anyone can edit here, and certainly
            // not a root we could compile.
            continue;
        };
        if !source.contains("\\documentclass") {
            continue;
        }

        let Some(relative) = relative_string(root, &path) else {
            continue;
        };
        let depth = path
            .parent()
            .and_then(|parent| parent.strip_prefix(root).ok())
            .map_or(0, |parent| parent.components().count());
        let rank = if name == "main.tex" {
            0
        } else if depth == 0 && ROOT_NAMES.contains(&name.as_str()) {
            1
        } else {
            2
        };
        out.push((rank, depth, relative));
    }
}

/// Path of the document to compile: the saved main if it is still there, else
/// a fresh detection.
///
/// Falling back matters because a saved `main` outlives the file: renaming or
/// deleting the main document is a normal edit, and the project must still
/// open on whatever else has a `\documentclass`.
pub fn resolve_main(root: &Path, settings: &ProjectSettings) -> Option<PathBuf> {
    if let Some(main) = &settings.main {
        if let Some(safe) = safe_main(main) {
            let candidate = root.join(safe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    detect_main(root).map(|relative| root.join(relative))
}

/// Turn a candidate setting into a normalised project-relative path, or `None`
/// if it does not stay inside the project.
///
/// `RootDir` covers `/etc/passwd`, `Prefix` covers `C:` on Windows and
/// `ParentDir` is the `..` escape; `CurDir` is dropped rather than refused
/// because `./main.tex` is noise, not an escape. Backslashes are refused
/// outright: on Windows they are separators, on Unix a legal file-name
/// character, and this module never writes one — one spelling, one meaning.
fn safe_main(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains('\\') {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for component in Path::new(trimmed).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// `path` relative to `root`, with `/` separators, for storage and display.
fn relative_string(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let text = relative.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// A parsed JSON value, reduced to the shapes this file can contain.
#[derive(Debug)]
enum Value {
    Null,
    Bool,
    Number,
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// Parse `text` as a JSON object, or `None` if it is anything else.
fn parse_object(text: &str) -> Option<Vec<(String, Value)>> {
    match Json::new(text).parse()? {
        Value::Object(fields) => Some(fields),
        _ => None,
    }
}

/// First value stored under `name`; a repeated key keeps the first, like most
/// JSON readers.
fn field<'a>(fields: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    fields
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// Nesting limit for the settings reader. Real files are three levels deep; the
/// cap exists so a hostile file cannot recurse the stack to death.
const MAX_JSON_DEPTH: usize = 64;

/// A recursive-descent JSON reader, small on purpose: it accepts the whole
/// grammar (so an unknown key holding any value cannot make the file
/// unreadable) but only extracts strings, arrays and objects.
struct Json<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Json<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn parse(mut self) -> Option<Value> {
        let value = self.value()?;
        self.skip_ws();
        // Trailing garbage means a damaged file, not a file with extra data.
        (self.pos == self.bytes.len()).then_some(value)
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    /// Consume `byte` if it is next (after whitespace).
    fn eat(&mut self, byte: u8) -> bool {
        self.skip_ws();
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.value_at(0)
    }

    /// Recursion is bounded: `project.json` can arrive inside an imported
    /// archive, and 50 KB of `[` used to overflow the stack and abort the whole
    /// process (a stack overflow is not a catchable panic).
    fn value_at(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'{' => self.object(depth + 1),
            b'[' => self.array(depth + 1),
            b'"' => self.string().map(Value::String),
            b'-' | b'0'..=b'9' => self.number(),
            _ => self.keyword(),
        }
    }

    fn keyword(&mut self) -> Option<Value> {
        if self.take(b"true") || self.take(b"false") {
            return Some(Value::Bool);
        }
        if self.take(b"null") {
            return Some(Value::Null);
        }
        None
    }

    /// Consume `word` if it starts here.
    fn take(&mut self, word: &[u8]) -> bool {
        if self
            .bytes
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(word))
        {
            self.pos += word.len();
            true
        } else {
            false
        }
    }

    fn object(&mut self, depth: usize) -> Option<Value> {
        if !self.eat(b'{') {
            return None;
        }
        let mut fields = Vec::new();
        if self.eat(b'}') {
            return Some(Value::Object(fields));
        }
        loop {
            let key = self.string()?;
            if !self.eat(b':') {
                return None;
            }
            let value = self.value_at(depth)?;
            fields.push((key, value));
            if self.eat(b'}') {
                return Some(Value::Object(fields));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }

    fn array(&mut self, depth: usize) -> Option<Value> {
        if !self.eat(b'[') {
            return None;
        }
        let mut items = Vec::new();
        if self.eat(b']') {
            return Some(Value::Array(items));
        }
        loop {
            items.push(self.value_at(depth)?);
            if self.eat(b']') {
                return Some(Value::Array(items));
            }
            if !self.eat(b',') {
                return None;
            }
        }
    }

    fn number(&mut self) -> Option<Value> {
        // No field in this file is numeric, but a number under an unknown key
        // must not make the whole document unreadable, so it is scanned and
        // discarded. Being loose here is safe: nothing reads it.
        let start = self.pos;
        while matches!(
            self.peek(),
            Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        ) {
            self.pos += 1;
        }
        (self.pos > start).then_some(Value::Number)
    }

    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') {
            return None;
        }
        let mut out = String::new();
        loop {
            let byte = self.peek()?;
            match byte {
                b'"' => {
                    self.pos += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let escape = self.peek()?;
                    self.pos += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape()?),
                        _ => return None,
                    }
                }
                // Control characters must be escaped in JSON; a raw one means
                // the file is damaged, not merely unusual.
                0x00..=0x1f => return None,
                _ => {
                    // Copy the plain run up to the next quote, escape or control
                    // byte in one step; `from_utf8` validates it for us.
                    let start = self.pos;
                    while matches!(self.peek(), Some(b) if b != b'"' && b != b'\\' && b >= 0x20) {
                        self.pos += 1;
                    }
                    out.push_str(std::str::from_utf8(&self.bytes[start..self.pos]).ok()?);
                }
            }
        }
    }

    /// Four hex digits after `\u`, decoded to one `char`. A high surrogate must
    /// be followed by its low half: JSON writers emit astral characters as a
    /// pair (`\ud83d\ude00`), and refusing the pair made the whole settings file
    /// unreadable, silently dropping the saved main document and engine.
    fn unicode_escape(&mut self) -> Option<char> {
        let code = self.hex4()?;
        if (0xd800..=0xdbff).contains(&code) {
            if !self.take(b"\\u") {
                return None;
            }
            let low = self.hex4()?;
            if !(0xdc00..=0xdfff).contains(&low) {
                return None;
            }
            let combined = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
            return char::from_u32(combined);
        }
        char::from_u32(code)
    }

    /// Exactly four hexadecimal digits.
    fn hex4(&mut self) -> Option<u32> {
        let digits = self.bytes.get(self.pos..self.pos + 4)?;
        let code = u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
        self.pos += 4;
        Some(code)
    }
}

/// Serialise in the layout `serde_json::to_string_pretty` uses — two-space
/// indent, one field per line, `[]` for an empty array — because a file people
/// are expected to hand-edit should look like the JSON they already know.
fn to_json(settings: &ProjectSettings) -> String {
    let mut out = String::from("{\n  \"main\": ");
    match &settings.main {
        Some(main) => push_string(&mut out, main),
        None => out.push_str("null"),
    }
    out.push_str(",\n  \"engine\": ");
    push_string(&mut out, &settings.engine);
    out.push_str(",\n  \"extra_args\": ");
    if settings.extra_args.is_empty() {
        out.push_str("[]");
    } else {
        out.push_str("[\n");
        for (index, arg) in settings.extra_args.iter().enumerate() {
            out.push_str("    ");
            push_string(&mut out, arg);
            if index + 1 < settings.extra_args.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("  ]");
    }
    out.push_str("\n}\n");
    out
}

/// Write one JSON string literal. Control characters become `\u00xx` so an
/// argument containing a tab still produces a valid file that round-trips.
fn push_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if (control as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            plain => out.push(plain),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_round_trip() {
        let dir = scratch("round-trip");

        let defaults = ProjectSettings::default();
        assert_eq!(defaults.main, None);
        assert_eq!(defaults.engine, "auto");
        assert!(defaults.extra_args.is_empty());

        save(&dir, &defaults).unwrap();
        assert_eq!(load(&dir), defaults);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_creates_settings_dir() {
        let dir = scratch("creates-dir");
        assert!(!dir.join(SETTINGS_DIR).exists());

        let settings = ProjectSettings {
            main: Some("chapters/intro.tex".to_string()),
            engine: "latexmk-xelatex".to_string(),
            extra_args: vec!["-shell-escape".to_string()],
        };
        save(&dir, &settings).unwrap();

        assert!(path_for(&dir).is_file());
        // Pretty, hand-editable JSON rather than one long line.
        let text = std::fs::read_to_string(path_for(&dir)).unwrap();
        assert!(
            text.contains("\n  \"engine\": \"latexmk-xelatex\""),
            "not pretty-printed: {text}"
        );
        assert!(text.contains("\"main\": \"chapters/intro.tex\""), "{text}");
        assert_eq!(load(&dir), settings);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_loads_defaults() {
        let dir = scratch("corrupt");
        std::fs::create_dir_all(dir.join(SETTINGS_DIR)).unwrap();

        for damaged in [
            "{ not json",
            "",
            "{\"engine\": \"tectonic\"",
            "[]",
            "{\"main\": }",
            "null",
        ] {
            std::fs::write(path_for(&dir), damaged).unwrap();
            assert_eq!(
                load(&dir),
                ProjectSettings::default(),
                "accepted damaged settings: {damaged:?}"
            );
        }

        // A directory where the file should be makes the read fail too, which
        // must be the same "no preferences recorded" answer.
        let _ = std::fs::remove_file(path_for(&dir));
        std::fs::create_dir_all(path_for(&dir)).unwrap();
        assert_eq!(load(&dir), ProjectSettings::default());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file written by a newer build (or by hand) keeps everything it can:
    /// an unknown engine becomes `auto`, a traversing `main` is dropped, and
    /// the other fields survive instead of the whole file being discarded.
    #[test]
    fn unknown_engine_in_file_falls_back_to_auto() {
        let dir = scratch("engine-from-file");
        std::fs::create_dir_all(dir.join(SETTINGS_DIR)).unwrap();

        std::fs::write(
            path_for(&dir),
            r#"{"main": "main.tex", "engine": "pdflatex", "extra_args": ["-draftmode"]}"#,
        )
        .unwrap();
        let loaded = load(&dir);
        assert_eq!(loaded.engine, "auto");
        assert_eq!(loaded.main.as_deref(), Some("main.tex"));
        assert_eq!(loaded.extra_args, vec!["-draftmode".to_string()]);

        std::fs::write(path_for(&dir), r#"{"main": "../escape.tex"}"#).unwrap();
        assert_eq!(load(&dir).main, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_engine_is_rejected_on_save() {
        let dir = scratch("unknown-engine");

        let settings = ProjectSettings {
            engine: "pdflatex".to_string(),
            ..ProjectSettings::default()
        };
        let error = save(&dir, &settings).unwrap_err();
        assert!(error.contains("pdflatex"), "{error}");
        assert!(!path_for(&dir).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn main_escaping_the_root_is_rejected_on_save() {
        let dir = scratch("escaping-main");

        for main in [
            "../outside.tex",
            "chapters/../../outside.tex",
            "/etc/passwd",
            "",
            "   ",
        ] {
            let settings = ProjectSettings {
                main: Some(main.to_string()),
                ..ProjectSettings::default()
            };
            assert!(
                save(&dir, &settings).is_err(),
                "accepted a main outside the project: {main:?}"
            );
        }
        assert!(!path_for(&dir).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_main_prefers_main_tex() {
        let dir = scratch("prefers-main");
        std::fs::create_dir_all(dir.join("chapters")).unwrap();
        // `paper.tex` at the root is the stronger convention only when no file
        // is literally called main.tex; a nested main.tex still wins.
        std::fs::write(dir.join("paper.tex"), "\\documentclass{report}\n").unwrap();
        std::fs::write(dir.join("chapters/alpha.tex"), "\\documentclass{report}\n").unwrap();
        std::fs::write(dir.join("chapters/main.tex"), "\\documentclass{book}\n").unwrap();

        assert_eq!(detect_main(&dir), Some("chapters/main.tex".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_main_ignores_files_without_documentclass() {
        let dir = scratch("no-class");
        // A chapter with a suggestive name and no class line is not a root.
        std::fs::write(dir.join("main.tex"), "\\section{Intro}\nplain text\n").unwrap();
        assert_eq!(detect_main(&dir), None);

        std::fs::create_dir_all(dir.join("chapters")).unwrap();
        std::fs::write(dir.join("chapters/real.tex"), "\\documentclass{book}\n").unwrap();
        assert_eq!(detect_main(&dir), Some("chapters/real.tex".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_main_picks_the_shallowest() {
        let dir = scratch("shallowest");
        std::fs::create_dir_all(dir.join("chapters/part-one")).unwrap();
        std::fs::create_dir_all(dir.join(".latexpad")).unwrap();

        std::fs::write(
            dir.join("chapters/part-one/deep.tex"),
            "\\documentclass{book}\n",
        )
        .unwrap();
        std::fs::write(dir.join("chapters/mid.tex"), "\\documentclass{book}\n").unwrap();
        // Sorts before `chapters/mid.tex` and sits no deeper: only skipping the
        // build directory keeps it from winning.
        std::fs::write(dir.join(".latexpad/decoy.tex"), "\\documentclass{book}\n").unwrap();

        assert_eq!(detect_main(&dir), Some("chapters/mid.tex".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_main_falls_back_when_saved_main_is_gone() {
        let dir = scratch("resolve-fallback");
        std::fs::create_dir_all(dir.join("chapters")).unwrap();
        std::fs::write(dir.join("chapters/intro.tex"), "\\documentclass{book}\n").unwrap();

        let settings = ProjectSettings {
            main: Some("chapters/deleted.tex".to_string()),
            ..ProjectSettings::default()
        };
        assert_eq!(
            resolve_main(&dir, &settings),
            Some(dir.join("chapters/intro.tex"))
        );

        // Once the saved file exists again it is the answer, detection aside.
        std::fs::write(dir.join("chapters/deleted.tex"), "\\documentclass{book}\n").unwrap();
        assert_eq!(
            resolve_main(&dir, &settings),
            Some(dir.join("chapters/deleted.tex"))
        );

        // Nothing to open at all.
        let empty = scratch("resolve-empty");
        assert_eq!(resolve_main(&empty, &ProjectSettings::default()), None);

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn detect_main_skips_huge_files() {
        let dir = scratch("huge");

        // Sorts first alphabetically, so it would win if it were scanned.
        let mut huge = String::from("\\documentclass{article}\n");
        huge.push_str(&"x".repeat(MAX_SCAN_BYTES as usize + 1));
        std::fs::write(dir.join("huge.tex"), huge).unwrap();
        assert_eq!(detect_main(&dir), None);

        std::fs::write(dir.join("small.tex"), "\\documentclass{article}\n").unwrap();
        assert_eq!(detect_main(&dir), Some("small.tex".to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deeply_nested_json_is_refused_instead_of_aborting() {
        // A stack overflow is not a catchable panic: before the depth cap this
        // input aborted the whole editor.
        let hostile = "[".repeat(50_000);
        assert!(Json::new(&hostile).parse().is_none());

        let closed = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert!(Json::new(&closed).parse().is_none());
    }

    #[test]
    fn a_surrogate_pair_decodes_to_one_character() {
        let parsed =
            parse_object(r#"{"main":"\ud83d\ude00.tex","engine":"tectonic"}"#).expect("valid JSON");
        let main = field(&parsed, "main").expect("main");
        match main {
            Value::String(text) => assert_eq!(text, "😀.tex"),
            other => panic!("unexpected value: {other:?}"),
        }
    }
}
