//! Minimal ZIP reader for importing Overleaf-style project archives.
//!
//! There is no `zip` crate in this workspace and importing a project is not a
//! good reason to add one. `flate2` is already linked for `.synctex.gz`, so the
//! only missing piece is the container format, and an import needs exactly one
//! pass over the archive:
//!
//!   End Of Central Directory (0x06054b50)  -> where the directory starts
//!   Central Directory entries (0x02014b50) -> names, sizes, compression
//!   Local file headers (0x04034b50)        -> where the payload starts
//!
//! Sizes come from the central directory, not the local header: streamed
//! archives (Overleaf's exporter writes through a pipe) leave the local sizes
//! at zero and put the real values in the directory, and a data descriptor
//! would otherwise have to be parsed. The payload offset still has to be read
//! from the local header because the central directory does not record it
//! directly — only the header's own offset.
//!
//! ZIP deflate is *raw* deflate: `DeflateDecoder`, never `GzDecoder`, which
//! expects the gzip wrapper and fails on the first byte.
//!
//! Extraction is bounded on purpose. An archive from a user (or a link) can be
//! a zip bomb, so the entry count and the total expanded size are checked
//! against the declared sizes *before* anything is decompressed, and each
//! deflate stream is read through a `take` limit so a lying header cannot
//! expand past what it promised.

use flate2::read::DeflateDecoder;
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Entries in one archive. A LaTeX project is a few dozen files; Overleaf's
/// largest exports are still in the hundreds. 5000 leaves room for a bundled
/// `node_modules`-sized tree without letting a directory bomb through.
pub const MAX_FILES: usize = 5000;

/// Total expanded bytes accepted from one archive. A thesis with figures is
/// tens of MiB; 200 MiB is generous and still small enough that an accidental
/// or malicious bomb fails instead of filling the disk.
pub const MAX_TOTAL_BYTES: u64 = 200 * 1024 * 1024;

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;

/// Size of an End Of Central Directory record without its trailing comment.
const EOCD_LEN: usize = 22;
/// The trailing comment is a u16 length, so the record starts at most 65535
/// bytes before the end of the file.
const MAX_COMMENT: usize = 0xffff;
/// Central directory entry up to (not including) the variable-length name.
const CENTRAL_LEN: usize = 46;
/// Local file header up to (not including) name and extra fields.
const LOCAL_LEN: usize = 30;

/// What an import wrote, for the UI to show and for the project to index.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZipReport {
    /// Files written to disk.
    pub files: usize,
    /// Entries rejected (traversal, absolute or Windows-style names, symlinks).
    /// Directory entries are structural, not rejected, so they are not counted.
    pub skipped: usize,
    /// Total uncompressed bytes written.
    pub bytes: u64,
    /// Project-relative paths, in archive order, using `/` separators.
    pub paths: Vec<String>,
}

/// Extract every safe file entry of `bytes` into `dest`.
///
/// A bad entry name is skipped and counted, because one odd file should not
/// sink a whole import; a structural problem (not a zip, truncated directory,
/// unsupported method, size cap exceeded) fails the import with `Err`.
pub fn extract_zip(bytes: &[u8], dest: &Path) -> Result<ZipReport, String> {
    let eocd = find_eocd(bytes).ok_or("not a zip archive: no end of central directory record")?;

    let total_entries = le_u16(bytes, eocd + 10)
        .ok_or("truncated archive: end of central directory record")?
        as usize;
    let dir_size = le_u32(bytes, eocd + 12)
        .ok_or("truncated archive: end of central directory record")? as u64;
    let dir_offset = le_u32(bytes, eocd + 16)
        .ok_or("truncated archive: end of central directory record")? as u64;

    // Zip64 moves these fields into an extra record we do not parse. Refusing is
    // honest: a truncated-looking count would silently import part of a project.
    if total_entries == 0xffff || dir_size == 0xffff_ffff || dir_offset == 0xffff_ffff {
        return Err("zip64 archives are not supported".to_string());
    }
    if total_entries > MAX_FILES {
        return Err(format!(
            "archive has {total_entries} entries, limit is {MAX_FILES}"
        ));
    }

    let dir_start = dir_offset as usize;
    let dir_end = dir_start
        .checked_add(dir_size as usize)
        .filter(|end| *end <= bytes.len())
        .ok_or("truncated archive: central directory runs past end of file")?;

    fs::create_dir_all(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    // Every write must stay under the real destination. Checking the archive's
    // own names is not enough: a project that already contains `figures ->
    // /elsewhere` would route `figures/x.png` outside the folder.
    let canonical_dest =
        fs::canonicalize(dest).map_err(|e| format!("resolve {}: {e}", dest.display()))?;

    let mut report = ZipReport {
        files: 0,
        skipped: 0,
        bytes: 0,
        paths: Vec::new(),
    };
    let mut pos = dir_start;

    for _ in 0..total_entries {
        let (entry, next) = parse_central_entry(bytes, pos, dir_end)?;
        pos = next;

        // A directory entry ends in '/' and carries no payload. It is not a
        // rejected file: the paths we do write get their parents created.
        if entry.name.ends_with('/') {
            continue;
        }
        let Some(relative) = safe_relative(&entry.name) else {
            report.skipped += 1;
            continue;
        };
        // Encrypted entries cannot be read without a password we do not have,
        // and ZIP external attributes can mark symlinks; writing either would
        // put something into the project that is not its file contents.
        if entry.flags & 1 != 0 || is_symlink(entry.external_attrs) {
            report.skipped += 1;
            continue;
        }
        if entry.method != 0 && entry.method != 8 {
            return Err(format!(
                "{}: unsupported compression method {}",
                entry.name, entry.method
            ));
        }

        // Check the declared size before decompressing: this is what turns a
        // bomb into an error rather than a full disk.
        let total_after = report.bytes.saturating_add(entry.uncompressed_size);
        if total_after > MAX_TOTAL_BYTES {
            return Err(format!(
                "archive expands to more than {} MiB at {}",
                MAX_TOTAL_BYTES / (1024 * 1024),
                entry.name
            ));
        }

        let data = entry_payload(bytes, &entry)?;
        let mut contents = Vec::new();
        match entry.method {
            0 => {
                // Stored: the payload *is* the file. A mismatch means the
                // directory and the data disagree, i.e. a damaged archive.
                if data.len() as u64 != entry.uncompressed_size {
                    return Err(format!(
                        "truncated archive: {} stores {} bytes, header says {}",
                        entry.name,
                        data.len(),
                        entry.uncompressed_size
                    ));
                }
                contents.extend_from_slice(data);
            }
            _ => {
                // Read one byte past the declared size so an over-long stream
                // is detected here instead of being trusted.
                let limit = entry.uncompressed_size.saturating_add(1);
                DeflateDecoder::new(data)
                    .take(limit)
                    .read_to_end(&mut contents)
                    .map_err(|e| format!("inflate {}: {e}", entry.name))?;
            }
        }
        if contents.len() as u64 != entry.uncompressed_size {
            return Err(format!(
                "truncated archive: {} expanded to {} bytes, header says {}",
                entry.name,
                contents.len(),
                entry.uncompressed_size
            ));
        }

        let target = dest.join(&relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
            let canonical_parent = fs::canonicalize(parent)
                .map_err(|e| format!("resolve {}: {e}", parent.display()))?;
            if !canonical_parent.starts_with(&canonical_dest) {
                return Err(format!(
                    "archive entry {} would be written outside the project",
                    entry.name
                ));
            }
        }
        // A file that is already a symlink would make `fs::write` follow it.
        if fs::symlink_metadata(&target)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(format!(
                "archive entry {} would overwrite a symlink",
                entry.name
            ));
        }
        fs::write(&target, &contents).map_err(|e| format!("write {}: {e}", target.display()))?;

        report.files += 1;
        report.bytes += contents.len() as u64;
        report.paths.push(entry.name);
    }

    Ok(report)
}

/// One central-directory entry, reduced to the fields extraction needs.
struct Entry {
    name: String,
    flags: u16,
    method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    external_attrs: u32,
    local_offset: u64,
}

/// Parse an entry at `pos`; returns it and the offset of the next one.
fn parse_central_entry(bytes: &[u8], pos: usize, dir_end: usize) -> Result<(Entry, usize), String> {
    if le_u32(bytes, pos) != Some(CENTRAL_SIG) {
        return Err("corrupt archive: bad central directory signature".to_string());
    }
    let field = |at: usize| -> Result<u32, String> {
        le_u32(bytes, pos + at)
            .ok_or_else(|| "truncated archive: central directory entry".to_string())
    };
    let field16 = |at: usize| -> Result<u16, String> {
        le_u16(bytes, pos + at)
            .ok_or_else(|| "truncated archive: central directory entry".to_string())
    };

    let flags = field16(8)?;
    let method = field16(10)?;
    let compressed_size = field(20)? as u64;
    let uncompressed_size = field(24)? as u64;
    let name_len = field16(28)? as usize;
    let extra_len = field16(30)? as usize;
    let comment_len = field16(32)? as usize;
    let external_attrs = field(38)?;
    let local_offset = field(42)? as u64;

    if compressed_size == 0xffff_ffff
        || uncompressed_size == 0xffff_ffff
        || local_offset == 0xffff_ffff
    {
        return Err("zip64 archives are not supported".to_string());
    }

    let name_end = pos
        .checked_add(CENTRAL_LEN)
        .and_then(|at| at.checked_add(name_len))
        .ok_or("truncated archive: central directory entry")?;
    let raw_name = bytes
        .get(pos + CENTRAL_LEN..name_end)
        .ok_or("truncated archive: central directory name runs past end of file")?;

    let next = name_end
        .checked_add(extra_len)
        .and_then(|at| at.checked_add(comment_len))
        .ok_or("truncated archive: central directory entry")?;
    if next > dir_end {
        return Err("truncated archive: central directory entry runs past directory".to_string());
    }

    Ok((
        Entry {
            // Names are UTF-8 in every archive Overleaf produces. Lossy decoding
            // keeps one odd name from failing the import; the result is then
            // subject to the same path checks as everything else.
            name: String::from_utf8_lossy(raw_name).into_owned(),
            flags,
            method,
            compressed_size,
            uncompressed_size,
            external_attrs,
            local_offset,
        },
        next,
    ))
}

/// Locate an entry's payload through its local header and return the bytes.
///
/// The local header repeats the name and extra fields, so the payload offset
/// differs from the header offset; this is the one thing the central directory
/// does not tell us.
fn entry_payload<'a>(bytes: &'a [u8], entry: &Entry) -> Result<&'a [u8], String> {
    let start = entry.local_offset as usize;
    if le_u32(bytes, start) != Some(LOCAL_SIG) {
        return Err(format!("{}: bad local header signature", entry.name));
    }
    let name_len = le_u16(bytes, start + 26)
        .ok_or_else(|| format!("truncated archive: {} local header", entry.name))?
        as usize;
    let extra_len = le_u16(bytes, start + 28)
        .ok_or_else(|| format!("truncated archive: {} local header", entry.name))?
        as usize;

    let data_start = start
        .checked_add(LOCAL_LEN)
        .and_then(|at| at.checked_add(name_len))
        .and_then(|at| at.checked_add(extra_len))
        .ok_or_else(|| format!("truncated archive: {} local header", entry.name))?;
    let data_end = data_start
        .checked_add(entry.compressed_size as usize)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| {
            format!(
                "truncated archive: {} payload runs past end of file",
                entry.name
            )
        })?;

    Ok(&bytes[data_start..data_end])
}

/// Scan backwards for the End Of Central Directory record, skipping the
/// optional archive comment (which can be up to 65535 bytes and may itself
/// contain the signature, so the search starts at the latest valid position).
fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < EOCD_LEN {
        return None;
    }
    let last = bytes.len() - EOCD_LEN;
    let first = last.saturating_sub(MAX_COMMENT);
    (first..=last)
        .rev()
        .find(|&at| le_u32(bytes, at) == Some(EOCD_SIG))
}

/// Validate an archive name and turn it into a path relative to the project.
///
/// Returns `None` for every name we refuse to write: empty, absolute, any `..`
/// component, backslash separators (a Windows-built archive, where `a\b` would
/// otherwise be one very odd file name on Unix), and drive prefixes. `./` is
/// dropped rather than rejected — it is noise, not an escape.
fn safe_relative(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('\\') {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            // RootDir covers `/etc/passwd`; Prefix covers `C:`; ParentDir is
            // the `..` escape. None of them can stay inside `dest`.
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// ZIP external attributes keep the Unix mode in the high 16 bits; S_IFLNK
/// marks a symlink, which we never create (a link could point outside `dest`).
fn is_symlink(external_attrs: u32) -> bool {
    ((external_attrs >> 16) & 0o170000) == 0o120000
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    bytes
        .get(at..at.checked_add(2)?)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..at.checked_add(4)?)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("latexpad-archive-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// One file to place in a hand-built archive.
    struct Fixture {
        name: &'static str,
        data: Vec<u8>,
        method: u16,
        external_attrs: u32,
    }

    fn stored(name: &'static str, data: &[u8]) -> Fixture {
        Fixture {
            name,
            data: data.to_vec(),
            method: 0,
            external_attrs: 0,
        }
    }

    fn deflated(name: &'static str, data: &[u8]) -> Fixture {
        Fixture {
            name,
            data: data.to_vec(),
            method: 8,
            external_attrs: 0,
        }
    }

    /// `(name, data)` pairs in archive order, with the reported uncompressed
    /// sizes so a test can lie about them without lying about the payload.
    fn build_zip_with_sizes(fixtures: &[Fixture], sizes: &[(u64, u64)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();

        for (fixture, (declared_stored, declared_uncompressed)) in fixtures.iter().zip(sizes) {
            let payload = match fixture.method {
                0 => fixture.data.clone(),
                _ => {
                    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                    encoder.write_all(&fixture.data).unwrap();
                    encoder.finish().unwrap()
                }
            };
            let local_offset = out.len() as u32;
            let name = fixture.name.as_bytes();

            // Local header. The CRC is left at zero: extraction never reads it,
            // and this test helper is not a zip writer.
            out.extend_from_slice(&LOCAL_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&fixture.method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // mod time
            out.extend_from_slice(&0u16.to_le_bytes()); // mod date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32
            out.extend_from_slice(&(*declared_stored as u32).to_le_bytes());
            out.extend_from_slice(&(*declared_uncompressed as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name);
            let payload_at = out.len();
            out.extend_from_slice(&payload);

            central.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes()); // version made by
            central.extend_from_slice(&20u16.to_le_bytes()); // version needed
            central.extend_from_slice(&0u16.to_le_bytes()); // flags
            central.extend_from_slice(&fixture.method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // mod time
            central.extend_from_slice(&0u16.to_le_bytes()); // mod date
            central.extend_from_slice(&0u32.to_le_bytes()); // crc32
            central.extend_from_slice(&(*declared_stored as u32).to_le_bytes());
            central.extend_from_slice(&(*declared_uncompressed as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes()); // extra len
            central.extend_from_slice(&0u16.to_le_bytes()); // comment len
            central.extend_from_slice(&0u16.to_le_bytes()); // disk start
            central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            central.extend_from_slice(&fixture.external_attrs.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name);

            assert_eq!(payload_at, local_offset as usize + LOCAL_LEN + name.len());
        }

        let dir_offset = out.len() as u32;
        out.extend_from_slice(&central);

        // End of central directory, no comment.
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // this disk
        out.extend_from_slice(&0u16.to_le_bytes()); // directory's disk
        out.extend_from_slice(&(fixtures.len() as u16).to_le_bytes());
        out.extend_from_slice(&(fixtures.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&dir_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out
    }

    fn build_zip(fixtures: &[Fixture]) -> Vec<u8> {
        let sizes: Vec<(u64, u64)> = fixtures
            .iter()
            .map(|f| {
                let stored = match f.method {
                    0 => f.data.len() as u64,
                    _ => {
                        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                        encoder.write_all(&f.data).unwrap();
                        encoder.finish().unwrap().len() as u64
                    }
                };
                (stored, f.data.len() as u64)
            })
            .collect();
        build_zip_with_sizes(fixtures, &sizes)
    }

    #[test]
    fn extracts_stored_entry() {
        let dir = scratch("stored");
        let zip = build_zip(&[stored("main.tex", b"\\documentclass{article}\n")]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(report.skipped, 0);
        assert_eq!(report.paths, vec!["main.tex".to_string()]);
        assert_eq!(report.bytes, b"\\documentclass{article}\n".len() as u64);
        assert_eq!(
            fs::read(dir.join("main.tex")).unwrap(),
            b"\\documentclass{article}\n"
        );
    }

    #[test]
    fn extracts_deflate_entry() {
        let dir = scratch("deflate");
        // Long and repetitive so deflate actually shrinks it and any
        // stored/deflate mix-up changes the output.
        let body = "\\section{Introduction}\n".repeat(40);
        let zip = build_zip(&[deflated("chapter.tex", body.as_bytes())]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(report.bytes, body.len() as u64);
        assert_eq!(fs::read(dir.join("chapter.tex")).unwrap(), body.as_bytes());
    }

    #[test]
    fn creates_nested_directories() {
        let dir = scratch("nested");
        let zip = build_zip(&[
            stored("sections/intro/notes.tex", b"notes"),
            stored("figures/plot.pdf", b"%PDF-1.4"),
        ]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 2);
        assert_eq!(
            report.paths,
            vec![
                "sections/intro/notes.tex".to_string(),
                "figures/plot.pdf".to_string()
            ]
        );
        assert_eq!(
            fs::read(dir.join("sections/intro/notes.tex")).unwrap(),
            b"notes"
        );
        assert_eq!(fs::read(dir.join("figures/plot.pdf")).unwrap(), b"%PDF-1.4");
    }

    #[test]
    fn rejects_traversal_but_writes_the_sibling() {
        let dir = scratch("traversal");
        // `../escape.txt` must not land outside `dir`; the good file next to it
        // still has to be imported.
        let zip = build_zip(&[
            stored("../escape.txt", b"escaped"),
            stored("good.tex", b"fine"),
        ]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.paths, vec!["good.tex".to_string()]);
        assert_eq!(fs::read(dir.join("good.tex")).unwrap(), b"fine");
        assert!(!dir.parent().unwrap().join("escape.txt").exists());
    }

    #[test]
    fn rejects_absolute_and_backslash_names() {
        let dir = scratch("bad-names");
        let zip = build_zip(&[
            stored("/etc/passwd", b"root"),
            stored("windows\\style.tex", b"nope"),
            stored("", b"nameless"),
            stored("ok.tex", b"ok"),
        ]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(report.skipped, 3);
        assert_eq!(report.paths, vec!["ok.tex".to_string()]);
    }

    #[test]
    fn skips_directory_entries() {
        let dir = scratch("directories");
        let zip = build_zip(&[stored("chapters/", b""), stored("chapters/one.tex", b"one")]);
        let report = extract_zip(&zip, &dir).unwrap();

        // Directories are structural, not rejected entries.
        assert_eq!(report.files, 1);
        assert_eq!(report.skipped, 0);
        assert_eq!(report.paths, vec!["chapters/one.tex".to_string()]);
        assert!(dir.join("chapters").is_dir());
    }

    #[test]
    fn skips_symlink_entries() {
        let dir = scratch("symlinks");
        let mut link = stored("link.tex", b"/etc/passwd");
        // S_IFLNK | 0777, as a Unix archiver would record it.
        link.external_attrs = (0o120777 << 16) | 0o777;
        let zip = build_zip(&[link, stored("real.tex", b"real")]);
        let report = extract_zip(&zip, &dir).unwrap();

        assert_eq!(report.files, 1);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.paths, vec!["real.tex".to_string()]);
        assert!(!dir.join("link.tex").exists());
    }

    #[test]
    fn truncated_archive_is_an_error() {
        let dir = scratch("truncated");
        let zip = build_zip(&[stored("main.tex", b"\\documentclass{article}\n")]);

        // Cutting the central directory leaves a file that ends mid-record.
        for cut in [10, zip.len() - 30, zip.len() - 1] {
            let error = extract_zip(&zip[..cut], &dir).unwrap_err();
            assert!(!error.is_empty());
        }

        // A header claiming more payload than the file holds must fail instead
        // of reading past the slice.
        let lying = build_zip_with_sizes(&[stored("main.tex", b"short")], &[(500, 500)]);
        assert!(extract_zip(&lying, &dir).is_err());
    }

    #[test]
    fn zip_bomb_is_rejected() {
        let dir = scratch("bomb");
        // One entry declaring 300 MiB: rejected on the declared size, before a
        // single byte is decompressed or written.
        let zip = build_zip_with_sizes(&[stored("bomb.bin", b"x")], &[(1, 300 * 1024 * 1024)]);
        let error = extract_zip(&zip, &dir).unwrap_err();
        assert!(error.contains("MiB"), "{error}");
        assert!(!dir.join("bomb.bin").exists());
    }

    #[test]
    fn rejects_a_deflate_entry_that_expands_past_its_header() {
        let dir = scratch("liar");
        // Compressed data is real but the directory promises only two bytes;
        // reading stops one byte past the declared size and the mismatch is an
        // error, so the stream cannot expand to more than it declared.
        let body = b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(body).unwrap();
        let compressed = encoder.finish().unwrap();
        let zip = build_zip_with_sizes(
            &[deflated("liar.tex", body)],
            &[(compressed.len() as u64, 2)],
        );
        assert!(extract_zip(&zip, &dir).is_err());
    }
}
