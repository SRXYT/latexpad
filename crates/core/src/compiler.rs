//! LaTeX engine discovery and invocation.
//!
//! The app prefers Tectonic (self-contained, downloads only the packages a
//! document needs) and falls back to a TeX Live style `latexmk` if Tectonic
//! is not installed. Both are invoked directly — never through a shell — so
//! paths containing spaces or non-ASCII characters behave identically on
//! Linux, macOS and Windows.
//!
//! Engine lookup order:
//!   1. `LATEXPAD_TECTONIC` / `LATEXPAD_LATEXMK` environment variables
//!      (absolute path to the binary),
//!   2. the Tectonic binary shipped inside the installer, if the desktop shell
//!      registered one with [`set_bundled_tectonic`],
//!   3. the binary on `PATH` (with `.exe` tried on Windows),
//!   4. well-known install locations (a small cross-platform nicety).
//!
//! The bundled engine sits before `PATH` on purpose: the app then behaves the
//! same on every machine that installed it, instead of compiling with whatever
//! Tectonic happened to be installed later. The environment variable still wins
//! so a user can point at a different build.

use crate::synctex::SyncTeX;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Instant;

/// Path to the Tectonic binary bundled in the installer, registered once at
/// startup by the desktop shell.
///
/// It lives here, not in the Tauri crate, because engine discovery is core
/// logic and the tests run without a window. `OnceLock` because the process
/// has exactly one application bundle; the first registration wins.
static BUNDLED_TECTONIC: OnceLock<PathBuf> = OnceLock::new();

/// Register the Tectonic binary that shipped with the app.
///
/// Ignored when the file is missing (a `tauri dev` build without a fetched
/// sidecar) so development still falls back to `PATH`.
pub fn set_bundled_tectonic(path: PathBuf) {
    if is_executable(&path) {
        let _ = BUNDLED_TECTONIC.set(path);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    Tectonic,
    Latexmk,
}

/// Which engine the user asked for.
///
/// `latexmk` drives pdfLaTeX by default, but a thesis with `fontspec` needs
/// XeLaTeX and one with Lua callbacks needs LuaLaTeX — asking latexmk for the
/// right one is far more reliable than discovering a bare `xelatex` binary and
/// reproducing latexmk's multi-pass logic ourselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineChoice {
    #[default]
    Auto,
    Tectonic,
    Latexmk,
    LatexmkXe,
    LatexmkLua,
}

impl EngineChoice {
    /// Parse the value stored in `project.json`. An unknown string is `Auto`
    /// rather than an error: the settings file can outlive a renamed option,
    /// and a document still has to compile.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "tectonic" => Self::Tectonic,
            "latexmk" => Self::Latexmk,
            "latexmk-xelatex" => Self::LatexmkXe,
            "latexmk-lualatex" => Self::LatexmkLua,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Tectonic => "tectonic",
            Self::Latexmk => "latexmk",
            Self::LatexmkXe => "latexmk-xelatex",
            Self::LatexmkLua => "latexmk-lualatex",
        }
    }

    /// True for every choice that latexmk can serve, whatever its flavour.
    pub fn is_latexmk(self) -> bool {
        matches!(self, Self::Latexmk | Self::LatexmkXe | Self::LatexmkLua)
    }
}

/// What to pass to the engine, beyond the document itself.
#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    pub engine: EngineChoice,
    /// Passed through verbatim, e.g. `-shell-escape`.
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Engine {
    pub kind: EngineKind,
    pub path: PathBuf,
}

/// Name of the hidden per-project build directory.
pub const BUILD_DIR: &str = ".latexpad";

/// Result of one compile, ready to hand to the UI.
pub struct CompileOutput {
    pub ok: bool,
    pub log: String,
    pub engine: String,
    pub duration_ms: u128,
    pub pdf: Option<Vec<u8>>,
    /// Where the PDF was written (used to rasterise pages for the preview).
    pub pdf_path: Option<PathBuf>,
    pub synctex: Option<SyncTeX>,
}

/// Locate a usable engine, or explain what to install.
///
/// The automatic order is Tectonic first: it fetches only the packages a
/// document needs, so a fresh machine can compile without a 3 GB TeX Live.
pub fn find_engine() -> Result<Engine, String> {
    find_named("tectonic", EngineKind::Tectonic)
        .or_else(|_| find_named("latexmk", EngineKind::Latexmk))
        .map_err(|_| {
            "No LaTeX engine found. Install Tectonic (https://tectonic-typesetting.github.io) \
         or set LATEXPAD_TECTONIC to the path of the tectonic binary."
                .to_string()
        })
}

/// The engine the user asked for. A choice that is not installed is an error
/// naming that engine, not a silent fallback: compiling with a different engine
/// than the one in the project's settings would produce a PDF that disagrees
/// with the settings the user can see.
pub fn find_engine_for(choice: EngineChoice) -> Result<Engine, String> {
    resolve_choice(choice, find_named)
}

/// The choice-to-binary mapping, with the lookup injected so the error message
/// can be tested on a machine that does have an engine installed.
fn resolve_choice(
    choice: EngineChoice,
    lookup: impl Fn(&str, EngineKind) -> Result<Engine, String>,
) -> Result<Engine, String> {
    match choice {
        EngineChoice::Auto => lookup("tectonic", EngineKind::Tectonic)
            .or_else(|_| lookup("latexmk", EngineKind::Latexmk))
            .map_err(|_| {
                "No LaTeX engine found. Install Tectonic (https://tectonic-typesetting.github.io) \
                 or set LATEXPAD_TECTONIC to the path of the tectonic binary."
                    .to_string()
            }),
        EngineChoice::Tectonic => lookup("tectonic", EngineKind::Tectonic).map_err(|_| {
            "Tectonic is selected in the project settings but is not installed.".to_string()
        }),
        EngineChoice::Latexmk | EngineChoice::LatexmkXe | EngineChoice::LatexmkLua => {
            lookup("latexmk", EngineKind::Latexmk).map_err(|_| {
                "latexmk is selected in the project settings but is not installed.".to_string()
            })
        }
    }
}

/// Find one engine by binary name: environment override, then `PATH`, then the
/// usual install locations.
fn find_named(name: &str, kind: EngineKind) -> Result<Engine, String> {
    let exe = |name: &str| -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        }
    };
    let override_var = match kind {
        EngineKind::Tectonic => "LATEXPAD_TECTONIC",
        EngineKind::Latexmk => "LATEXPAD_LATEXMK",
    };
    if let Some(p) = std::env::var_os(override_var) {
        let path = PathBuf::from(p);
        if path.is_file() {
            return Ok(Engine { kind, path });
        }
    }

    // The installer's own Tectonic, for the automatic and explicit Tectonic
    // choices alike. Not consulted for latexmk: there is no bundled latexmk.
    if kind == EngineKind::Tectonic {
        if let Some(path) = BUNDLED_TECTONIC.get() {
            if is_executable(path) {
                return Ok(Engine {
                    kind,
                    path: path.clone(),
                });
            }
        }
    }

    let file = exe(name);
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(&file);
            if is_executable(&candidate) {
                return Ok(Engine {
                    kind,
                    path: candidate,
                });
            }
        }
    }

    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from(format!("/usr/local/bin/{name}")),
        PathBuf::from(format!("/opt/homebrew/bin/{name}")),
        PathBuf::from(format!("/usr/bin/{name}")),
    ];
    if let Some(home) = home {
        candidates.push(home.join(format!(".cargo/bin/{name}")));
        candidates.push(home.join(format!(".local/bin/{name}")));
    }
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join(format!("Programs/{name}/{name}.exe")));
        }
    }
    candidates
        .into_iter()
        .find(|candidate| is_executable(candidate))
        .map(|path| Ok(Engine { kind, path }))
        .unwrap_or_else(|| Err(format!("{name} not found")))
}

/// The engine's command line, as a pure function so the flags can be tested on
/// a machine with no TeX installed.
///
/// Extra arguments go before the file name: both engines treat the last bare
/// argument as the document, so anything after it would be parsed as another.
fn engine_args(
    kind: EngineKind,
    choice: EngineChoice,
    file_name: &std::ffi::OsStr,
    outdir: &Path,
    extra: &[String],
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    match kind {
        EngineKind::Tectonic => {
            args.push("-X".into());
            args.push("compile".into());
            // Emit .synctex.gz next to the PDF for bidirectional jumps.
            args.push("--synctex".into());
            // Keep the .log so we can show real TeX diagnostics.
            args.push("--keep-logs".into());
            args.push("--outdir".into());
            args.push(outdir.as_os_str().to_os_string());
            for arg in extra {
                args.push(arg.into());
            }
            args.push(file_name.to_os_string());
        }
        EngineKind::Latexmk => {
            args.push(
                match choice {
                    EngineChoice::LatexmkXe => "-xelatex",
                    EngineChoice::LatexmkLua => "-lualatex",
                    // `-pdf` is latexmk's default, but say it: a project that
                    // switches back from XeLaTeX must not keep xelatex.
                    _ => "-pdf",
                }
                .into(),
            );
            args.push("-interaction=nonstopmode".into());
            args.push("-synctex=1".into());
            args.push(format!("-outdir={}", outdir.display()).into());
            for arg in extra {
                args.push(arg.into());
            }
            args.push(file_name.to_os_string());
        }
    }
    args
}

/// Engine arguments that would move the build out of `.latexpad`, or pick a
/// different engine than the project chose.
///
/// `.latexpad/project.json` travels with the folder and can arrive inside an
/// imported archive, so these are refused rather than trusted: a later
/// `--outdir` wins over the app's own flag and the preview then reads a PDF that
/// was never written. Both `-outdir=/tmp` and `-outdir /tmp` forms are dropped,
/// the second together with its value.
fn sanitize_extra_args(args: &[String]) -> (Vec<String>, Vec<String>) {
    const VALUE_FLAGS: &[&str] = &[
        "-outdir",
        "--outdir",
        "-output-directory",
        "--output-directory",
        "-aux-directory",
        "--aux-directory",
        "-jobname",
        "--jobname",
        // latexmk: run a Perl expression / a rules file.
        "-e",
        "-r",
    ];
    const DROP: &[&str] = &["--", "-pdf", "-xelatex", "-lualatex"];
    let mut kept = Vec::new();
    let mut rejected = Vec::new();
    let mut skip_value = false;
    for arg in args {
        if skip_value {
            rejected.push(arg.clone());
            skip_value = false;
            continue;
        }
        let name = arg.split('=').next().unwrap_or(arg);
        if DROP.contains(&name) {
            rejected.push(arg.clone());
            continue;
        }
        if VALUE_FLAGS.contains(&name) {
            rejected.push(arg.clone());
            if !arg.contains('=') {
                skip_value = true;
            }
            continue;
        }
        kept.push(arg.clone());
    }
    (kept, rejected)
}

/// A file counts as executable if it exists; on Unix we also check the mode bit.
fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Compile with the automatic engine and no extra arguments.
pub fn compile(root: &Path) -> Result<CompileOutput, String> {
    compile_with(root, &CompileOptions::default())
}

/// Absolute form of a document path, without resolving symlinks.
///
/// `is_absolute` alone is not enough: the compiler joins `.latexpad` onto the
/// document's parent, and that join is only correct when the parent is absolute.
fn absolute_document(root: &Path) -> Result<PathBuf, String> {
    if root.is_absolute() {
        return Ok(root.to_path_buf());
    }
    std::path::absolute(root).map_err(|e| format!("resolve document path: {e}"))
}

/// Build the engine invocation.
///
/// On Windows the app is a GUI binary (`windows_subsystem = "windows"`), and a
/// GUI process that starts a console program gets a console window unless it
/// asks for `CREATE_NO_WINDOW` — a black window flashing on every compile.
fn engine_command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Compile `root` into `<project>/.latexpad/`, returning the PDF bytes and the
/// parsed SyncTeX index.
///
/// The build directory stays `.latexpad` whatever the settings say: it is the
/// app's own scratch space (PDF, log, SyncTeX all land there and the preview
/// reads them from there), so a user-chosen output directory would only mean
/// two places to look. The document's *directory* is the working directory, so
/// `\input{chapters/x}` and `\includegraphics{figures/y}` resolve the same way
/// the author wrote them.
pub fn compile_with(root: &Path, options: &CompileOptions) -> Result<CompileOutput, String> {
    // The engine runs with the document's directory as its working directory,
    // so a relative path would make `<dir>/.latexpad` point inside itself:
    // `latexpad papers` would ask TeX for `papers/papers/.latexpad`. Resolve
    // once, here, before the command line is built.
    let root = absolute_document(root)?;
    let engine = find_engine_for(options.engine)?;
    let project_dir = root
        .parent()
        .ok_or_else(|| "Document has no parent directory".to_string())?;
    let outdir = project_dir.join(BUILD_DIR);
    std::fs::create_dir_all(&outdir).map_err(|e| format!("create build dir: {e}"))?;

    let file_name = root
        .file_name()
        .ok_or_else(|| "Document has no file name".to_string())?;

    let started = Instant::now();
    // The build directory and the engine are the app's business: an argument
    // that redirects output (or asks latexmk to run Perl) would make the PDF
    // land somewhere the preview never looks, and `.latexpad/project.json`
    // travels with an imported folder. Everything else is passed through.
    let (extra_args, rejected) = sanitize_extra_args(&options.extra_args);
    let args = engine_args(engine.kind, options.engine, file_name, &outdir, &extra_args);
    let output = engine_command(&engine.path)
        .current_dir(project_dir)
        .args(&args)
        .output()
        .map_err(|e| format!("failed to run {}: {e}", engine.path.display()))?;

    let duration_ms = started.elapsed().as_millis();

    // Both engines write their human-readable diagnostics to stdout/stderr;
    // some TeX builds split them, so concatenate in a stable order.
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    if !rejected.is_empty() {
        log.insert_str(
            0,
            &format!(
                "latexpad: ignored engine arguments that would redirect the build: {}\n",
                rejected.join(" ")
            ),
        );
    }

    let stem = root
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_string());

    // The transcript — where every `LaTeX Warning:` and each `! error` banner
    // actually lives — is written to `<outdir>/<stem>.log`, never to stdout.
    // Append it (tail only: a runaway document can produce megabytes) so the
    // log pane shows what TeX really said and warnings can be counted.
    //
    // Read from the end instead of reading the whole file: the old code
    // allocated the full log before trimming it. Decode lossily: a single byte
    // in an 8-bit source encoding used to make `read_to_string` fail, which
    // silently dropped every warning and error banner from a "successful" run.
    const MAX_TRANSCRIPT: u64 = 200_000;
    let transcript_path = outdir.join(format!("{stem}.log"));
    if let Ok(mut file) = std::fs::File::open(&transcript_path) {
        use std::io::{Read, Seek, SeekFrom};
        let len = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        let start = len.saturating_sub(MAX_TRANSCRIPT);
        let seek_ok = start == 0 || file.seek(SeekFrom::Start(start)).is_ok();
        let mut tail = Vec::new();
        if seek_ok && file.read_to_end(&mut tail).is_ok() {
            let mut transcript = String::from_utf8_lossy(&tail).into_owned();
            // The cut may land mid-line; the first fragment is not a message.
            if start > 0 {
                if let Some(newline) = transcript.find('\n') {
                    transcript.drain(..=newline);
                }
            }
            if !transcript.trim().is_empty() {
                log.push_str("\n--- TeX transcript ---\n");
                log.push_str(&transcript);
            }
        }
    }

    let pdf_path = outdir.join(format!("{stem}.pdf"));
    let synctex_path = outdir.join(format!("{stem}.synctex.gz"));

    let pdf = std::fs::read(&pdf_path).ok();
    let synctex = SyncTeX::load(&synctex_path).ok();
    let ok = output.status.success() && pdf.is_some();

    Ok(CompileOutput {
        ok,
        log,
        engine: match (engine.kind, options.engine) {
            (EngineKind::Tectonic, _) => format!("tectonic ({})", engine.path.display()),
            (EngineKind::Latexmk, EngineChoice::LatexmkXe) => {
                format!("latexmk xelatex ({})", engine.path.display())
            }
            (EngineKind::Latexmk, EngineChoice::LatexmkLua) => {
                format!("latexmk lualatex ({})", engine.path.display())
            }
            (EngineKind::Latexmk, _) => format!("latexmk ({})", engine.path.display()),
        },
        duration_ms,
        pdf_path: pdf.as_ref().map(|_| pdf_path.clone()),
        pdf,
        synctex,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flags are the part that can be wrong on a machine with no TeX, so
    /// they are tested as a pure function.
    #[test]
    fn latexmk_flags_follow_the_requested_engine() {
        let outdir = Path::new("/tmp/build");
        let file = std::ffi::OsStr::new("main.tex");
        let flags = |choice| {
            engine_args(EngineKind::Latexmk, choice, file, outdir, &[])
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };

        assert!(flags(EngineChoice::Latexmk).contains(&"-pdf".to_string()));
        assert!(flags(EngineChoice::LatexmkXe).contains(&"-xelatex".to_string()));
        assert!(flags(EngineChoice::LatexmkLua).contains(&"-lualatex".to_string()));
        assert!(!flags(EngineChoice::LatexmkXe).contains(&"-pdf".to_string()));

        // SyncTeX and non-stop mode are not optional: the preview and the
        // problem list both depend on them.
        let pdf = flags(EngineChoice::Latexmk);
        assert!(pdf.contains(&"-synctex=1".to_string()));
        assert!(pdf.contains(&"-interaction=nonstopmode".to_string()));
        assert!(pdf.contains(&"-outdir=/tmp/build".to_string()));
    }

    #[test]
    fn extra_arguments_are_passed_through_before_the_file() {
        let outdir = Path::new("/tmp/build");
        let file = std::ffi::OsStr::new("main.tex");
        let extra = vec!["-shell-escape".to_string()];
        for kind in [EngineKind::Latexmk, EngineKind::Tectonic] {
            let args = engine_args(kind, EngineChoice::Auto, file, outdir, &extra);
            let rendered: Vec<String> = args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            assert!(
                rendered.iter().any(|arg| arg == "-shell-escape"),
                "{kind:?} dropped the extra argument: {rendered:?}"
            );
            assert_eq!(
                rendered.last().map(String::as_str),
                Some("main.tex"),
                "the document must be the last argument: {rendered:?}"
            );
        }
    }

    #[test]
    fn extra_args_cannot_redirect_the_build() {
        let args: Vec<String> = [
            "-shell-escape",
            "-outdir",
            "/tmp/elsewhere",
            "--outdir=/tmp/x",
            "-e",
            "print 1",
            "-interaction=nonstopmode",
        ]
        .iter()
        .map(|arg| (*arg).to_string())
        .collect();
        let (kept, rejected) = sanitize_extra_args(&args);
        // shell-escape is a documented feature and survives; the value of an
        // output flag must not be left behind as a stray positional argument.
        assert_eq!(
            kept,
            vec![
                "-shell-escape".to_string(),
                "-interaction=nonstopmode".to_string()
            ]
        );
        assert_eq!(rejected.len(), 5);
    }

    #[test]
    fn a_relative_document_path_is_made_absolute() {
        let abs = absolute_document(Path::new("papers/thesis/main.tex")).unwrap();
        assert!(abs.is_absolute());
        assert!(abs.ends_with("papers/thesis/main.tex"));
        // An absolute path is returned untouched, so callers that already hold
        // one do not pay for a second resolution.
        assert_eq!(absolute_document(&abs).unwrap(), abs);
    }

    #[test]
    fn tectonic_keeps_synctex_and_an_outdir() {
        let outdir = Path::new("/tmp/build");
        let args = engine_args(
            EngineKind::Tectonic,
            EngineChoice::Tectonic,
            std::ffi::OsStr::new("thesis.tex"),
            outdir,
            &[],
        );
        let rendered: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(rendered[..2], ["-X", "compile"]);
        assert!(rendered.contains(&"--synctex".to_string()));
        assert!(rendered.contains(&"/tmp/build".to_string()));
    }

    #[test]
    fn an_unknown_engine_setting_means_automatic() {
        assert_eq!(EngineChoice::parse("tectonic"), EngineChoice::Tectonic);
        assert_eq!(
            EngineChoice::parse("latexmk-xelatex"),
            EngineChoice::LatexmkXe
        );
        assert_eq!(
            EngineChoice::parse("LaTeXmk-LuaLaTeX"),
            EngineChoice::LatexmkLua
        );
        // A settings file can outlive an option that was renamed or removed.
        assert_eq!(EngineChoice::parse("nonesuch"), EngineChoice::Auto);
        assert_eq!(EngineChoice::parse(""), EngineChoice::Auto);
        assert_eq!(EngineChoice::Auto.as_str(), "auto");
    }

    #[test]
    fn a_missing_engine_is_named_in_the_error() {
        // The lookup is injected, so this holds whether or not the machine has
        // TeX installed: a settings file naming an engine that is missing must
        // say which engine, not fall back silently.
        let none = |_: &str, _: EngineKind| Err::<Engine, String>("not installed".to_string());
        let latexmk = resolve_choice(EngineChoice::LatexmkXe, none).unwrap_err();
        assert!(latexmk.contains("latexmk"), "{latexmk}");
        let tectonic = resolve_choice(EngineChoice::Tectonic, none).unwrap_err();
        assert!(tectonic.contains("Tectonic"), "{tectonic}");
        let automatic = resolve_choice(EngineChoice::Auto, none).unwrap_err();
        assert!(automatic.contains("No LaTeX engine found"), "{automatic}");
    }

    /// End-to-end backend check: write a small document, compile it, and make
    /// sure the PDF and SyncTeX index are usable. Skipped automatically when no
    /// engine is installed, so `cargo test` stays green on a bare machine.
    #[test]
    fn compiles_a_document_and_indexes_it() {
        if find_engine().is_err() {
            eprintln!("no LaTeX engine installed — skipping compile test");
            return;
        }

        let dir = std::env::temp_dir().join(format!("latexpad-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = dir.join("doc.tex");
        std::fs::write(
            &tex,
            "\\documentclass{article}\n\\begin{document}\n\\section{Hello}\nSome text.\n\\end{document}\n",
        )
        .unwrap();

        let out = compile(&tex).expect("compile should not error");
        assert!(out.ok, "compile failed, log:\n{}", out.log);
        let pdf = out.pdf.expect("pdf bytes");
        assert!(pdf.starts_with(b"%PDF"), "not a PDF");

        let synctex = out.synctex.expect("synctex index");
        // The heading sits on source line 3 of the generated file.
        let hit = synctex.forward(&tex, 3).expect("forward hit for line 3");
        assert_eq!(hit.page, 1);

        // Reverse lookup just inside that box must land back on the same line.
        let back = synctex
            .reverse(hit.page, hit.x + 2.0, hit.y - 2.0)
            .expect("reverse hit");
        assert_eq!(back.line, 3);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
