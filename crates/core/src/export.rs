//! Export a project as a ZIP that Overleaf and arXiv accept.
//!
//! Import (`archive.rs`) reads the container by hand: one pass over bytes, and
//! a dependency is not worth it. Writing is the opposite problem. The archive
//! has to be byte-for-byte readable by `unzip -t`, Overleaf's uploader and
//! arXiv's smart build, and the parts that are easy to get subtly wrong (CRC-32,
//! data descriptors, central directory offsets) are exactly the parts a
//! hand-rolled writer gets wrong silently. So the container is written by the
//! `zip` crate: the same version `harper-core` already links, so it adds no
//! build cost to the workspace.
//!
//! What goes in is a *source* tree, not a build tree:
//!
//!   - dot-entries are dropped: `.latexpad/` is our own metadata, `.git/` is
//!     not part of the document, and a hidden editor swap file is never meant
//!     to be shipped; `__MACOSX/` is macOS zip litter and travels with any
//!     archive that went through Finder;
//!   - LaTeX auxiliaries are dropped (`BUILD_SUFFIXES`). Overleaf recompiles
//!     from sources, and arXiv rejects uploads that carry a stale `.aux`;
//!   - the PDF this app compiles is dropped when the caller says which stem is
//!     the main file. arXiv wants sources and builds the PDF itself, and a
//!     70-page PDF that nothing references only wastes the upload. Other PDFs
//!     in the tree stay: they are figures;
//!   - anything over 40 MiB is dropped. A real figure is a few MiB; a 40 MiB
//!     file in a LaTeX project is a video or a dataset the user did not mean
//!     to upload, and zipping it would stall the export for no reason.
//!
//! Every entry gets the same modification time (1980-01-01, the zip epoch, the
//! earliest date the DOS timestamp can express), and entries are written in
//! sorted order. Reproducible output lets a user diff two exports to see
//! whether a change is real or just a re-run.

use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

/// Modification time stamped on every entry: 1980-01-01 00:00:00, the zip
/// epoch. A constant timestamp is what makes two exports of an unchanged tree
/// byte-identical.
const ZIP_EPOCH: DateTime = DateTime::DEFAULT;

/// Largest single file accepted. See the module comment: past this size the
/// file is media, not a source, and shipping it is almost never intended.
const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;

/// Extensions a LaTeX run leaves behind, written with the leading dot so a
/// plain `ends_with` also catches the two-part ones (`main.synctex.gz`,
/// `main.run.xml`). Matched against the lowercased file name: engines disagree
/// about nothing here, but files copied from Windows are not always lowercase.
const BUILD_SUFFIXES: &[&str] = &[
    ".aux",
    ".log",
    ".out",
    ".toc",
    ".lof",
    ".lot",
    ".fls",
    ".fdb_latexmk",
    ".synctex",
    ".synctex.gz",
    ".bbl",
    ".blg",
    ".nav",
    ".snm",
    ".vrb",
    ".bcf",
    ".run.xml",
    ".spl",
    ".idx",
    ".ilg",
    ".ind",
    ".glo",
    ".gls",
    ".acn",
    ".acr",
    ".alg",
];

/// Knobs for one export.
#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// Stem of the main document, e.g. `Some("main")` for `main.tex`. When set,
    /// `<stem>.pdf` at the project root is treated as this app's build product
    /// and left out.
    pub main_stem: Option<String>,
}

/// What an export wrote, for the UI to show.
#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    /// Files in the archive.
    pub files: usize,
    /// Total uncompressed bytes, i.e. the sum of the source files.
    pub bytes: u64,
}

/// Write the project at `root` to a zip at `dest`.
///
/// The destination is replaced atomically: the archive is built in a hidden
/// temp file beside it and renamed into place, so a crash or a full disk leaves
/// the previous export intact instead of a truncated zip that looks valid.
pub fn export_zip(
    root: &Path,
    dest: &Path,
    options: &ExportOptions,
) -> Result<ExportReport, String> {
    let sources = collect_sources(root, options)?;

    // `dest` may be a bare file name, in which case it has no parent worth
    // creating; `.` is the right place for the temp file.
    let parent = match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;

    let temp = temp_path(dest, parent);
    let report = match write_zip(&sources, &temp) {
        Ok(report) => report,
        Err(error) => {
            // A half-written archive is worse than none: it would upload as a
            // corrupt project.
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
    };
    fs::rename(&temp, dest).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("replace {}: {e}", dest.display())
    })?;
    Ok(report)
}

/// One file selected for the archive.
struct Source {
    /// Path inside the archive, always `/`-separated and relative to `root`.
    relative: String,
    /// Path on disk to read the bytes from.
    absolute: PathBuf,
    /// Size in bytes at selection time.
    bytes: u64,
}

/// Walk `root` and return the files to ship, sorted by archive path.
fn collect_sources(root: &Path, options: &ExportOptions) -> Result<Vec<Source>, String> {
    if !root.is_dir() {
        return Err(format!("{} is not a directory", root.display()));
    }
    let mut sources = Vec::new();
    walk(root, "", options, &mut sources)?;
    // Sorted here rather than relying on the walk order: the archive layout then
    // depends only on the tree, which is what makes the bytes reproducible.
    sources.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(sources)
}

/// Recurse into `dir`, appending files with `prefix` prepended to their names.
fn walk(
    dir: &Path,
    prefix: &str,
    options: &ExportOptions,
    out: &mut Vec<Source>,
) -> Result<(), String> {
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(dir)
        .map_err(|e| format!("read {}: {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("read {}: {e}", dir.display()))?;
    // `read_dir` yields whatever order the filesystem feels like; sorting by
    // name here keeps the recursion (and so the archive) deterministic.
    entries.sort_by_key(fs::DirEntry::file_name);

    let compiled_pdf = options.main_stem.as_ref().map(|stem| format!("{stem}.pdf"));

    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        // `.latexpad`, `.git`, `.DS_Store`, editor swap files: the first rule
        // covers all of them. `__MACOSX` has no dot but is the same kind of
        // noise.
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }

        let relative = format!("{prefix}{name}");
        let path = entry.path();
        // `DirEntry::file_type` does not follow symlinks, which is what we
        // want: a link's target can live outside the project, and an archive
        // is supposed to contain the project.
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;

        if file_type.is_dir() {
            walk(&path, &format!("{relative}/"), options, out)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if is_build_output(&name) {
            continue;
        }
        // Root-level only: `figures/main.pdf` is a figure, not the build
        // product, even though the name matches the main stem.
        if compiled_pdf.as_deref() == Some(relative.as_str()) {
            continue;
        }

        let bytes = entry
            .metadata()
            .map_err(|e| format!("stat {}: {e}", path.display()))?
            .len();
        if bytes > MAX_FILE_BYTES {
            continue;
        }

        out.push(Source {
            relative,
            absolute: path,
            bytes,
        });
    }

    Ok(())
}

/// Does `name` belong to a LaTeX build rather than to the sources?
fn is_build_output(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    BUILD_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

/// Build the archive at `temp`. The caller renames it into place.
fn write_zip(sources: &[Source], temp: &Path) -> Result<ExportReport, String> {
    let file = File::create(temp).map_err(|e| format!("create {}: {e}", temp.display()))?;
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let entry_options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(ZIP_EPOCH)
        // Regular file, world-readable: the mode an uploader expects, and the
        // one that makes the central directory identical from run to run.
        .unix_permissions(0o644);

    let mut report = ExportReport { files: 0, bytes: 0 };
    for source in sources {
        zip.start_file(source.relative.as_str(), entry_options)
            .map_err(|e| format!("add {}: {e}", source.relative))?;
        let mut input = File::open(&source.absolute)
            .map_err(|e| format!("open {}: {e}", source.absolute.display()))?;
        // Stream rather than read-to-Vec: a legitimate project can hold a 30 MiB
        // figure, and there is no reason to have it in memory twice.
        let written = io::copy(&mut input, &mut zip)
            .map_err(|e| format!("write {}: {e}", source.relative))?;
        report.files += 1;
        report.bytes += written;
    }

    let buffered = zip
        .finish()
        .map_err(|e| format!("finish {}: {e}", temp.display()))?;
    let file = buffered
        .into_inner()
        .map_err(|e| format!("write {}: {}", temp.display(), e.error()))?;
    // Flush to the device before the rename: otherwise a power loss can leave
    // the new name pointing at blocks that were never written.
    file.sync_all()
        .map_err(|e| format!("sync {}: {e}", temp.display()))?;

    debug_assert_eq!(report.bytes, sources.iter().map(|s| s.bytes).sum::<u64>());
    Ok(report)
}

/// Hidden temp path beside `dest`, unique per process so two exports in flight
/// do not clobber each other.
fn temp_path(dest: &Path, parent: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "export.zip".to_string());
    parent.join(format!(".{name}.{}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use zip::ZipArchive;

    /// Fresh directory under the system temp dir, named per test and process.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-export-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A project root plus a destination outside it, so the archive never walks
    /// into its own output.
    fn fixture(name: &str) -> (PathBuf, PathBuf) {
        let base = scratch(name);
        let root = base.join("project");
        fs::create_dir_all(&root).unwrap();
        let dest = base.join("export.zip");
        (root, dest)
    }

    /// A project with sources, figures, build output and OS metadata.
    fn write_project(root: &Path) {
        for (path, contents) in [
            (
                "main.tex",
                "\\documentclass{article}\n\\begin{document}hi\\end{document}\n",
            ),
            ("chapters/a.tex", "\\section{A}\n"),
            ("refs.bib", "@article{a, title={A}}\n"),
            ("figures/p.png", "\u{89}PNG\r\n\u{1a}\n"),
            ("main.aux", "\\relax\n"),
            ("main.log", "This is pdfTeX\n"),
            ("main.pdf", "%PDF-1.5 compiled output\n"),
            (".latexpad/project.json", "{\"main\":\"main.tex\"}\n"),
            (".git/config", "[core]\n"),
            ("__MACOSX/junk", "resource fork\n"),
        ] {
            let target = root.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, contents).unwrap();
        }
    }

    /// Entry names in archive order.
    fn names(zip_path: &Path) -> Vec<String> {
        let file = File::open(zip_path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let mut out = Vec::new();
        for index in 0..archive.len() {
            out.push(archive.by_index(index).unwrap().name().to_string());
        }
        out
    }

    /// Contents of one entry, read through the standard reader so the test also
    /// proves the archive is not just self-consistent.
    fn entry(zip_path: &Path, name: &str) -> String {
        let file = File::open(zip_path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    fn options(stem: &str) -> ExportOptions {
        ExportOptions {
            main_stem: Some(stem.to_string()),
        }
    }

    #[test]
    fn exports_project_sources_only() {
        let (root, dest) = fixture("sources");
        write_project(&root);

        let report = export_zip(&root, &dest, &options("main")).unwrap();

        let expected = ["chapters/a.tex", "figures/p.png", "main.tex", "refs.bib"];
        assert_eq!(names(&dest), expected);
        assert_eq!(report.files, expected.len());
        let total: u64 = expected
            .iter()
            .map(|name| fs::metadata(root.join(name)).unwrap().len())
            .sum();
        assert_eq!(report.bytes, total);
        assert!(entry(&dest, "main.tex").starts_with("\\documentclass{article}"));
        assert_eq!(entry(&dest, "chapters/a.tex"), "\\section{A}\n");
    }

    #[test]
    fn reexport_is_byte_identical() {
        let (root, first) = fixture("reproducible");
        write_project(&root);
        let second = first.with_file_name("second.zip");

        let a = export_zip(&root, &first, &options("main")).unwrap();
        // Same tree, later in time, different destination: the archive must not
        // remember either fact.
        let b = export_zip(&root, &second, &options("main")).unwrap();

        assert_eq!(a.files, b.files);
        assert_eq!(a.bytes, b.bytes);
        let bytes_a = fs::read(&first).unwrap();
        let bytes_b = fs::read(&second).unwrap();
        // Hash equality first: a failure reads better than a 2 KiB diff.
        assert_eq!(fnv1a(&bytes_a), fnv1a(&bytes_b));
        assert_eq!(bytes_a, bytes_b);
    }

    #[test]
    fn entries_carry_the_zip_epoch() {
        let (root, dest) = fixture("epoch");
        write_project(&root);

        export_zip(&root, &dest, &options("main")).unwrap();

        let file = File::open(&dest).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        for index in 0..archive.len() {
            let entry = archive.by_index(index).unwrap();
            // Without a constant time, two exports could still agree just by
            // happening inside the same two-second DOS timestamp window, and
            // the reproducibility test above would pass for the wrong reason.
            assert_eq!(entry.last_modified(), Some(ZIP_EPOCH), "{}", entry.name());
        }
    }

    #[test]
    fn replaces_existing_destination() {
        let (root, dest) = fixture("replace");
        write_project(&root);
        export_zip(&root, &dest, &options("main")).unwrap();
        // A stale archive large enough that a non-truncating write would leave
        // visible garbage behind.
        fs::write(&dest, vec![b'x'; 512 * 1024]).unwrap();

        // Drop a source: the old entry must not survive in the new archive.
        fs::remove_file(root.join("refs.bib")).unwrap();
        let report = export_zip(&root, &dest, &options("main")).unwrap();

        assert_eq!(report.files, 3);
        assert_eq!(
            names(&dest),
            ["chapters/a.tex", "figures/p.png", "main.tex"]
        );
        // Still a valid, fully readable archive, not a prefix of the old one.
        assert!(entry(&dest, "main.tex").contains("\\end{document}"));
    }

    #[test]
    fn creates_destination_parent_directory() {
        let (root, _) = fixture("parent");
        write_project(&root);
        let dest = root
            .parent()
            .unwrap()
            .join("nested")
            .join("deeper")
            .join("export.zip");
        assert!(!dest.parent().unwrap().exists());

        export_zip(&root, &dest, &options("main")).unwrap();

        assert!(dest.is_file());
        assert_eq!(names(&dest).len(), 4);
    }

    #[test]
    fn archive_names_use_forward_slashes() {
        let (root, dest) = fixture("slashes");
        write_project(&root);

        export_zip(&root, &dest, &options("main")).unwrap();

        let found = names(&dest);
        for name in &found {
            assert!(!name.contains('\\'), "{name}");
            assert!(!name.starts_with('/'), "{name}");
        }
        assert!(found.iter().any(|name| name == "chapters/a.tex"));
        assert!(found.iter().any(|name| name == "figures/p.png"));
    }

    #[test]
    fn skips_compiled_pdf_but_keeps_figure_pdfs() {
        let (root, dest) = fixture("pdfs");
        write_project(&root);
        fs::write(root.join("figures/plot.pdf"), "%PDF-1.4 figure\n").unwrap();

        export_zip(&root, &dest, &options("main")).unwrap();

        let found = names(&dest);
        // The build product at the root is gone; the figure PDF stays.
        assert!(!found.iter().any(|name| name == "main.pdf"));
        assert!(found.iter().any(|name| name == "figures/plot.pdf"));
        assert_eq!(entry(&dest, "figures/plot.pdf"), "%PDF-1.4 figure\n");
    }

    #[test]
    fn keeps_pdf_figure_in_a_pdf_only_project() {
        let (root, dest) = fixture("pdf-only");
        // Nothing but a figure. A stem of "main" must not match `diagram.pdf`,
        // and a project must not export empty just because it has no `.tex`.
        fs::write(root.join("diagram.pdf"), "%PDF-1.4 diagram\n").unwrap();

        let report = export_zip(&root, &dest, &options("main")).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(names(&dest), ["diagram.pdf"]);
    }

    #[test]
    fn skips_every_build_output_extension() {
        let (root, dest) = fixture("build-output");
        fs::write(root.join("main.tex"), "\\documentclass{article}\n").unwrap();
        for suffix in BUILD_SUFFIXES {
            // `main.<suffix>` so both the one-part and two-part names are built
            // exactly as an engine writes them.
            fs::write(root.join(format!("main{suffix}")), "junk").unwrap();
        }

        let report = export_zip(&root, &dest, &options("main")).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(names(&dest), ["main.tex"]);
    }

    #[test]
    fn skips_files_over_the_size_cap() {
        let (root, dest) = fixture("oversized");
        fs::write(root.join("main.tex"), "\\documentclass{article}\n").unwrap();
        let big = root.join("talk.mp4");
        // Sparse: the test allocates nothing but the file still reports 40 MiB+.
        let file = File::create(&big).unwrap();
        file.set_len(MAX_FILE_BYTES + 1).unwrap();
        drop(file);

        let report = export_zip(&root, &dest, &options("main")).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(names(&dest), ["main.tex"]);
    }

    #[test]
    fn without_a_main_stem_the_compiled_pdf_is_kept() {
        let (root, dest) = fixture("no-stem");
        write_project(&root);

        // No stem means the caller does not know which PDF is the build
        // product, so it is treated as content like any other file.
        export_zip(&root, &dest, &ExportOptions::default()).unwrap();

        assert!(names(&dest).iter().any(|name| name == "main.pdf"));
    }

    /// FNV-1a, just to report "different bytes" as two numbers.
    fn fnv1a(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }
}
