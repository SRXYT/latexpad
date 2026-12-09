//! Bringing outside images into a project's `figures/` folder.
//!
//! A picked or pasted image only becomes useful once it lives inside the
//! project: `\includegraphics{figures/plot.png}` needs a path relative to the
//! `.tex` file, and a document that moves with its folder must keep working.
//! So every import lands in `<root>/figures`, and the caller gets back both the
//! relative path (for the LaTeX source) and the absolute one (for the preview).
//!
//! Two rules keep the folder tidy and the project safe. Names are sanitised
//! down to a single path component, so a name like `../plot.png` can never
//! climb out of `figures/`. And nothing is ever overwritten: a second import
//! of the same name becomes `plot-2.png`, and so on. Bytes are written to a
//! temporary file next to the target and renamed into place, so an interrupted
//! paste cannot leave a half-written image behind that LaTeX would choke on.

use std::path::Path;

use serde::Serialize;

/// The folder imports go into, relative to the project root.
const FIGURES_DIR: &str = "figures";

/// Extensions `\includegraphics` understands; anything else is refused.
const EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "pdf", "eps", "svg", "gif", "webp"];

/// Larger files are almost certainly a wrong pick, not a figure.
const MAX_BYTES: u64 = 20 * 1024 * 1024;

/// Highest suffix tried on a name collision before giving up.
const MAX_COPIES: u32 = 999;

/// The name used when sanitising leaves nothing usable.
const FALLBACK_STEM: &str = "image";

/// An image now sitting inside the project.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImportedAsset {
    /// Project-relative path, forward slashes, e.g. `figures/plot.png` —
    /// ready to drop into `\includegraphics`.
    pub relative: String,
    /// Absolute path on disk, for showing the image in the UI.
    pub absolute: String,
}

/// Copy the image at `source` into `<root>/figures`.
///
/// `source` must be a regular file of reasonable size; the copy is named after
/// it, sanitised, and never clobbers an existing figure.
pub fn import_file(root: &Path, source: &Path) -> Result<ImportedAsset, String> {
    let meta =
        std::fs::metadata(source).map_err(|e| format!("Cannot read {}: {e}", source.display()))?;
    if !meta.is_file() {
        return Err(format!("Not a file: {}", source.display()));
    }
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if meta.len() > MAX_BYTES {
        return Err(format!("Image is too large: {name}"));
    }
    let bytes =
        std::fs::read(source).map_err(|e| format!("Cannot read {}: {e}", source.display()))?;
    // The metadata check can race with a growing file; trust the bytes we got.
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("Image is too large: {name}"));
    }
    store(root, &name, &bytes)
}

/// Write `bytes` into `<root>/figures` as `name` — the clipboard-paste path.
///
/// The name is sanitised the same way as a picked file's, so pasted data has
/// no way to pick its own folder.
pub fn import_bytes(root: &Path, name: &str, bytes: &[u8]) -> Result<ImportedAsset, String> {
    store(root, name, bytes)
}

/// Validate the name, then place the bytes in the first free slot.
///
/// Bytes are written to a temporary file in the same directory and renamed into
/// place, so a disk-full or quota failure cannot leave a truncated figure under
/// a name the document already points at. The size cap lives here, not only in
/// `import_file`: the clipboard path reaches this function directly.
fn store(root: &Path, name: &str, bytes: &[u8]) -> Result<ImportedAsset, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("Image is too large: {name}"));
    }
    let (stem, ext) = split_name(name)?;
    let dir = root.join(FIGURES_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;

    // Stage the bytes first.
    let mut temp = None;
    for attempt in 0..8u32 {
        let candidate = dir.join(format!(
            ".{stem}.{ext}.{}.{attempt}.tmp",
            std::process::id()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut handle) => {
                use std::io::Write as _;
                if let Err(error) = handle.write_all(bytes).and_then(|()| handle.sync_all()) {
                    drop(handle);
                    let _ = std::fs::remove_file(&candidate);
                    return Err(format!("write {}: {error}", candidate.display()));
                }
                temp = Some(candidate);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("create {}: {error}", candidate.display())),
        }
    }
    let temp = temp.ok_or_else(|| format!("Could not stage {stem}.{ext}"))?;

    let mut result = Err(format!("Too many figures named {stem}.{ext}"));
    for copy in 1..=MAX_COPIES {
        let file = if copy == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{copy}.{ext}")
        };
        let target = dir.join(&file);
        // `create_new` is the collision test: checking `exists()` first leaves a
        // window where two imports of the same name both pass and the second
        // rename clobbers the first, changing a figure under a document.
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(handle) => {
                drop(handle);
                match std::fs::rename(&temp, &target) {
                    Ok(()) => {
                        result = Ok(ImportedAsset {
                            relative: format!("{FIGURES_DIR}/{file}"),
                            absolute: target.to_string_lossy().into_owned(),
                        });
                    }
                    Err(error) => {
                        let _ = std::fs::remove_file(&target);
                        result = Err(format!("rename {}: {error}", target.display()));
                    }
                }
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                result = Err(format!("create {}: {error}", target.display()));
                break;
            }
        }
    }
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Split `name` into a sanitised stem and a lower-cased, allowed extension.
fn split_name(name: &str) -> Result<(String, String), String> {
    let dot = name
        .rfind('.')
        .ok_or_else(|| format!("Not an image: {name}"))?;
    let ext = name[dot + 1..].to_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("Not an image: {name}"));
    }
    Ok((sanitise(&name[..dot]), ext))
}

/// Reduce a file stem to one safe path component.
///
/// Letters, digits, `-`, `_` and `.` survive; every other character — spaces,
/// slashes, a leading `..` — becomes `-`. Repeated dashes collapse, and both
/// ends are trimmed of dashes and dots, so the result is never hidden and
/// never a directory reference. Anything left empty becomes `image`.
fn sanitise(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    for ch in stem.chars() {
        let ch = if ch.is_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            ch
        } else {
            '-'
        };
        if ch == '-' && out.ends_with('-') {
            continue;
        }
        out.push(ch);
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '.');
    if trimmed.is_empty() {
        FALLBACK_STEM.to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("latexpad-assets-{}", std::process::id()))
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn imports_into_figures_with_a_sanitised_name() {
        let root = scratch("pick");
        let source = root.join("my plot!.PNG");
        std::fs::write(&source, b"pixels").unwrap();

        let asset = import_file(&root, &source).unwrap();
        assert_eq!(asset.relative, "figures/my-plot.png");
        assert_eq!(
            asset.absolute,
            root.join("figures/my-plot.png").to_string_lossy()
        );
        assert_eq!(std::fs::read(&asset.absolute).unwrap(), b"pixels");
        // The source stays where it was: an import is a copy.
        assert!(source.exists());
    }

    #[test]
    fn a_second_import_gets_a_suffix_and_leaves_the_first_alone() {
        let root = scratch("collision");

        let first = import_bytes(&root, "plot.png", b"first").unwrap();
        let second = import_bytes(&root, "plot.png", b"second").unwrap();

        assert_eq!(first.relative, "figures/plot.png");
        assert_eq!(second.relative, "figures/plot-2.png");
        assert_eq!(std::fs::read(&first.absolute).unwrap(), b"first");
        assert_eq!(std::fs::read(&second.absolute).unwrap(), b"second");
    }

    #[test]
    fn rejects_non_images_and_confines_names_to_figures() {
        let root = scratch("safety");

        let err = import_bytes(&root, "notes.txt", b"text").unwrap_err();
        assert_eq!(err, "Not an image: notes.txt");

        let asset = import_bytes(&root, "../my plot.png", b"pixels").unwrap();
        assert_eq!(asset.relative, "figures/my-plot.png");
        assert!(
            Path::new(&asset.absolute).starts_with(root.join("figures")),
            "escaped figures/: {}",
            asset.absolute
        );
        assert!(Path::new(&asset.absolute).is_file());
    }
}
