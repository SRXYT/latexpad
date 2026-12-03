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
//!   2. the binary on `PATH` (with `.exe` tried on Windows),
//!   3. well-known install locations (a small cross-platform nicety).

use crate::synctex::SyncTeX;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    Tectonic,
    Latexmk,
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
pub fn find_engine() -> Result<Engine, String> {
    let exe = |name: &str| -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        }
    };

    // 1. Explicit overrides.
    for (var, kind) in [
        ("LATEXPAD_TECTONIC", EngineKind::Tectonic),
        ("LATEXPAD_LATEXMK", EngineKind::Latexmk),
    ] {
        if let Some(p) = std::env::var_os(var) {
            let path = PathBuf::from(p);
            if path.is_file() {
                return Ok(Engine { kind, path });
            }
        }
    }

    // 2. PATH lookup.
    let definitions = [
        ("tectonic", EngineKind::Tectonic),
        ("latexmk", EngineKind::Latexmk),
    ];
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    for (name, kind) in definitions {
        let file = exe(name);
        for dir in &path_dirs {
            let candidate = dir.join(&file);
            if is_executable(&candidate) {
                return Ok(Engine {
                    kind,
                    path: candidate,
                });
            }
        }
    }

    // 3. Common install locations (best effort; missing ones are skipped).
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut candidates: Vec<(PathBuf, EngineKind)> = vec![
        (
            PathBuf::from("/usr/local/bin/tectonic"),
            EngineKind::Tectonic,
        ),
        (
            PathBuf::from("/opt/homebrew/bin/tectonic"),
            EngineKind::Tectonic,
        ),
        (PathBuf::from("/usr/bin/tectonic"), EngineKind::Tectonic),
    ];
    if let Some(home) = home {
        candidates.push((home.join(".cargo/bin/tectonic"), EngineKind::Tectonic));
        candidates.push((home.join(".local/bin/tectonic"), EngineKind::Tectonic));
    }
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            candidates.push((
                PathBuf::from(local).join("Programs/tectonic/tectonic.exe"),
                EngineKind::Tectonic,
            ));
        }
    }
    for (candidate, kind) in candidates {
        if is_executable(&candidate) {
            return Ok(Engine {
                kind,
                path: candidate,
            });
        }
    }

    Err(
        "No LaTeX engine found. Install Tectonic (https://tectonic-typesetting.github.io) \
         or set LATEXPAD_TECTONIC to the path of the tectonic binary."
            .to_string(),
    )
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

/// Compile `root` into `<project>/.latexpad/`, returning the PDF bytes and
/// the parsed SyncTeX index.
pub fn compile(root: &Path) -> Result<CompileOutput, String> {
    let engine = find_engine()?;
    let project_dir = root
        .parent()
        .ok_or_else(|| "Document has no parent directory".to_string())?;
    let outdir = project_dir.join(BUILD_DIR);
    std::fs::create_dir_all(&outdir).map_err(|e| format!("create build dir: {e}"))?;

    let file_name = root
        .file_name()
        .ok_or_else(|| "Document has no file name".to_string())?;

    let started = Instant::now();
    let output = match engine.kind {
        EngineKind::Tectonic => Command::new(&engine.path)
            .current_dir(project_dir)
            .arg("-X")
            .arg("compile")
            .arg(file_name)
            // Emit .synctex.gz next to the PDF for bidirectional jumps.
            .arg("--synctex")
            // Keep the .log so we can show real TeX diagnostics.
            .arg("--keep-logs")
            .arg("--outdir")
            .arg(&outdir)
            .output(),
        EngineKind::Latexmk => Command::new(&engine.path)
            .current_dir(project_dir)
            .arg("-pdf")
            .arg("-interaction=nonstopmode")
            .arg("-synctex=1")
            .arg(format!("-outdir={}", outdir.display()))
            .arg(file_name)
            .output(),
    }
    .map_err(|e| format!("failed to run {}: {e}", engine.path.display()))?;

    let duration_ms = started.elapsed().as_millis();

    // Both engines write their human-readable diagnostics to stdout/stderr;
    // some TeX builds split them, so concatenate in a stable order.
    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));

    let stem = root
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_string());

    // The transcript — where every `LaTeX Warning:` and each `! error` banner
    // actually lives — is written to `<outdir>/<stem>.log`, never to stdout.
    // Append it (tail only: a runaway document can produce megabytes) so the
    // log pane shows what TeX really said and warnings can be counted.
    const MAX_TRANSCRIPT: usize = 200_000;
    if let Ok(transcript) = std::fs::read_to_string(outdir.join(format!("{stem}.log"))) {
        if !transcript.trim().is_empty() {
            let mut start = transcript.len().saturating_sub(MAX_TRANSCRIPT);
            while start < transcript.len() && !transcript.is_char_boundary(start) {
                start += 1;
            }
            log.push_str("\n--- TeX transcript ---\n");
            log.push_str(&transcript[start..]);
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
        engine: match engine.kind {
            EngineKind::Tectonic => format!("tectonic ({})", engine.path.display()),
            EngineKind::Latexmk => format!("latexmk ({})", engine.path.display()),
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
