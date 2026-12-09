//! Minimal SyncTeX reader for forward/reverse search.
//!
//! Tectonic (and pdflatex with `-synctex=1`) emit a gzip'd text format
//! described by `synctex(5)`. We parse only the box records, which is all the
//! UI needs:
//!
//!   [tag,line:h,v:width,height,depth     <- vbox
//!   (tag,line:h,v:width,height,depth     <- hbox
//!   x|k|g|h|v|$tag,line:h,v[:W,H,D]      <- point records (nodes)
//!
//! Point records matter for reverse search: Tectonic emits only a handful of
//! boxes per page but hundreds of point records, one per word/kern, so the
//! nearest one is what makes a PDF click land on the right line.
//!
//! All coordinates are integers in scaled points (sp). One PDF point (bp) is
//! 65781.76 sp. `v` is measured from the top of the page, which is also the
//! origin that PDF.js uses after `viewport.convertToViewportPoint`.
//!
//! The parser is deliberately forgiving: unknown lines are skipped, so it
//! works across engine versions and platforms.

use flate2::read::GzDecoder;
use serde::Serialize;
use std::io::Read;
use std::path::Path;

/// 1 bp (PDF point) == 65781.76 sp (TeX scaled points).
pub const SP_PER_POINT: f64 = 65781.76;

/// Largest `Input:` tag accepted. A `.synctex` file lives inside the project,
/// so it can be corrupt or hand-edited: tag `0` would underflow and a huge tag
/// would try to allocate that many entries.
const MAX_INPUTS: usize = 65_535;

#[derive(Debug, Clone, Serialize)]
pub struct BoxRecord {
    /// Source file tag; index into `inputs` (1-based as in the file).
    pub tag: usize,
    pub page: u32,
    pub line: u32,
    /// Column, when the record carries one (often absent).
    pub column: Option<u32>,
    /// Box origin and size, already converted from sp to PDF points.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Descent below the baseline (the third size field). Ignoring it made
    /// clicks on descenders fall outside their line.
    pub depth: f64,
}

/// A point record: the position of one node (word, kern, glue) in the PDF,
/// carrying the source line it came from.
#[derive(Debug, Clone, Serialize)]
pub struct PointRecord {
    pub tag: usize,
    pub page: u32,
    pub line: u32,
    pub column: Option<u32>,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct SyncTeX {
    /// `inputs[tag]` is the source path for that tag (tag 1 = main file).
    pub inputs: Vec<String>,
    pub boxes: Vec<BoxRecord>,
    pub points: Vec<PointRecord>,
}

/// A forward-search hit: where a source line lives in the PDF.
#[derive(Debug, Serialize)]
pub struct ForwardHit {
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A reverse-search hit: which source line a PDF point maps to.
#[derive(Debug, Serialize)]
pub struct ReverseHit {
    pub file: String,
    pub line: u32,
    pub column: Option<u32>,
}

impl SyncTeX {
    /// Read a `.synctex.gz` (or plain `.synctex`) file from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let text = if path.extension().and_then(|e| e.to_str()) == Some("gz") {
            let mut decoder = GzDecoder::new(&raw[..]);
            let mut out = String::new();
            decoder
                .read_to_string(&mut out)
                .map_err(|e| format!("gunzip: {e}"))?;
            out
        } else {
            String::from_utf8_lossy(&raw).into_owned()
        };
        Ok(Self::parse(&text))
    }

    /// Parse the uncompressed text representation.
    pub fn parse(text: &str) -> Self {
        let mut synctex = SyncTeX::default();
        let mut page: u32 = 0;

        for line in text.lines() {
            let bytes = line.as_bytes();
            if bytes.is_empty() {
                continue;
            }
            match bytes[0] {
                // "Input:<tag>:<path>"
                b'I' if line.starts_with("Input:") => {
                    let rest = &line[6..];
                    if let Some((tag, path)) = rest.split_once(':') {
                        // Tags are 1-based indices into the input table. A `.synctex`
                        // file lives inside the project, so it can be corrupt or
                        // hand-edited: reject 0 (which would underflow) and anything
                        // absurd (which would try to allocate it).
                        if let Ok(tag) = tag.trim().parse::<usize>() {
                            if (1..=MAX_INPUTS).contains(&tag) {
                                if synctex.inputs.len() < tag {
                                    synctex.inputs.resize(tag, String::new());
                                }
                                synctex.inputs[tag - 1] = path.to_string();
                            }
                        }
                    }
                }
                // Page delimiters "{12" / "}12".
                b'{' => {
                    page = line[1..].trim().parse().unwrap_or(page);
                }
                b'}' => {}
                // Box sections: "[tag,line:h,v:W,H,D" or "(tag,line:h,v:W,H,D".
                // Point records use 'x', 'k', 'g', '$', 'v', 'h' and are ignored.
                b'[' | b'(' => {
                    if let Some(rec) = parse_box(&line[1..], page) {
                        if rec.width > 0.0 || rec.height > 0.0 {
                            synctex.boxes.push(rec);
                        }
                    }
                }
                // Point records: "g1,7:18769904,13518111" or
                // "k1,7:31409439,11617567:5929162" (the size is optional).
                b'g' | b'h' | b'v' | b'x' | b'k' | b'$' => {
                    if let Some(rec) = parse_point(&line[1..], page) {
                        synctex.points.push(rec);
                    }
                }
                _ => {}
            }
        }
        synctex
    }

    /// Source line -> PDF location. Picks the smallest non-degenerate box on
    /// that line (the innermost hbox), which is what a highlight wants.
    pub fn forward(&self, file: &Path, line: u32) -> Option<ForwardHit> {
        // No identifiable tag means no honest answer. Falling back to tag 1 used
        // to jump to the main document's line of the same number, which is a
        // wrong page, not a missing one.
        let tag = self.tag_for(file)?;
        let mut best: Option<&BoxRecord> = None;
        for b in &self.boxes {
            if b.line != line {
                continue;
            }
            if b.tag != tag {
                continue;
            }
            let better = match best {
                None => true,
                Some(cur) => area(b) < area(cur),
            };
            if better {
                best = Some(b);
            }
        }
        best.map(|b| ForwardHit {
            page: b.page,
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height.max(6.0),
        })
    }

    /// PDF point (in PDF points, origin top-left) -> source line.
    ///
    /// Three passes, most precise first:
    /// 1. a *line-sized* box containing the point (word or line hbox);
    /// 2. the nearest point record (Tectonic emits one per word/kern and only
    ///    a handful of boxes per page, so this is usually what decides);
    /// 3. the nearest box on the page (clicks in margins still go somewhere).
    pub fn reverse(&self, page: u32, x: f64, y: f64) -> Option<ReverseHit> {
        // 1. Containing text box, smallest wins. `height <= 40` rejects page and
        //    column vboxes, which would swallow every click.
        let mut best_box: Option<&BoxRecord> = None;
        for b in self.boxes.iter().filter(|b| b.page == page) {
            if b.width <= 0.5 || b.height <= 0.5 || b.height > 40.0 {
                continue;
            }
            let top = b.y - b.height;
            let bottom = b.y + b.depth.max(0.0);
            let inside =
                x >= b.x - 1.0 && x <= b.x + b.width + 1.0 && y >= top - 1.0 && y <= bottom + 1.0;
            if inside && best_box.is_none_or(|cur| area(b) < area(cur)) {
                best_box = Some(b);
            }
        }
        if let Some(b) = best_box {
            return Some(self.hit(b.tag, b.line, b.column));
        }

        // 2. Nearest point record, preferring the same baseline: a word on the
        //    clicked line beats a closer node on the line above.
        let mut best_point: Option<(f64, &PointRecord)> = None;
        for p in self.points.iter().filter(|p| p.page == page) {
            let dx = (p.x - x).abs();
            let dy = (p.y - y).abs();
            let score = if dy <= 8.0 {
                dx
            } else {
                1.0e6 + dy * 1.0e3 + dx
            };
            if best_point.is_none_or(|(s, _)| score < s) {
                best_point = Some((score, p));
            }
        }
        if let Some((_, p)) = best_point {
            return Some(self.hit(p.tag, p.line, p.column));
        }

        // 3. Nearest box, whatever its size.
        let mut nearest: Option<(f64, &BoxRecord)> = None;
        for b in self.boxes.iter().filter(|b| b.page == page) {
            let top = b.y - b.height;
            let bottom = b.y + b.depth.max(0.0);
            let dx = (b.x - x).max(0.0).max(x - (b.x + b.width));
            let dy = (top - y).max(0.0).max(y - bottom);
            let distance = (dx * dx + dy * dy).sqrt();
            if nearest.is_none_or(|(d, _)| distance < d) {
                nearest = Some((distance, b));
            }
        }
        nearest.map(|(_, b)| self.hit(b.tag, b.line, b.column))
    }

    /// Build the outward-facing hit, resolving the file tag to its path.
    fn hit(&self, tag: usize, line: u32, column: Option<u32>) -> ReverseHit {
        ReverseHit {
            file: self
                .inputs
                .get(tag.saturating_sub(1))
                .cloned()
                .unwrap_or_default(),
            line,
            column,
        }
    }

    /// Find the tag whose recorded path is `file`.
    ///
    /// Engines record input paths as TeX opened them — often relative to the
    /// build directory (`chapters/intro.tex`), sometimes with empty names for
    /// package files. Canonicalising a relative path against the *app's* working
    /// directory fails, and a strict equality test then failed too, so a
    /// chapter's forward search used to fall back to the main file and jump to
    /// an unrelated page with the same line number.
    fn tag_for(&self, file: &Path) -> Option<usize> {
        let target = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let mut by_name = Vec::new();
        for (index, recorded) in self.inputs.iter().enumerate() {
            if recorded.trim().is_empty() {
                continue;
            }
            let candidate = Path::new(recorded);
            let resolved = candidate
                .canonicalize()
                .unwrap_or_else(|_| candidate.to_path_buf());
            if resolved == target || shares_trailing_path(&resolved, &target) {
                return Some(index + 1);
            }
            if candidate.file_name() == target.file_name() {
                by_name.push(index + 1);
            }
        }
        // One recorded input with that file name is unambiguous enough; several
        // mean the name alone cannot decide, and guessing is what caused the bug.
        if by_name.len() == 1 {
            Some(by_name[0])
        } else {
            None
        }
    }
}

/// Whether two paths end with the same components, compared from the file
/// upwards. `chapters/intro.tex` matches `/home/me/paper/chapters/intro.tex`.
///
/// A single trailing component is not enough: `intro.tex` in two folders is a
/// different file, and a false match is worse than no match.
fn shares_trailing_path(candidate: &Path, target: &Path) -> bool {
    fn parts(path: &Path) -> Vec<String> {
        path.components()
            .filter_map(|component| match component {
                std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                std::path::Component::ParentDir => Some("..".to_string()),
                _ => None,
            })
            .collect()
    }
    let candidate = parts(candidate);
    let target = parts(target);
    candidate.len() >= 2
        && target.len() >= candidate.len()
        && target[target.len() - candidate.len()..] == candidate[..]
}

/// Box area, used to prefer the innermost (smallest) match.
fn area(b: &BoxRecord) -> f64 {
    b.width.max(0.0) * b.height.max(0.0)
}

/// Parse the body of a point record: `tag,line[:col]:h,v[:W,H,D]`.
fn parse_point(rest: &str, page: u32) -> Option<PointRecord> {
    let mut parts = rest.splitn(3, ':');
    let link = parts.next()?.trim();
    let point = parts.next()?.trim();

    let mut l = link.split(',');
    let tag = l.next()?.trim().parse::<usize>().ok()?;
    let line = l.next()?.trim().parse::<u32>().ok()?;
    let column = l.next().and_then(|c| c.trim().parse::<u32>().ok());

    let mut coords = point.split(',');
    let h = coords.next()?.trim().parse::<f64>().ok()?;
    let v = coords.next()?.trim().parse::<f64>().ok()?;

    Some(PointRecord {
        tag,
        page,
        line,
        column,
        x: h / SP_PER_POINT,
        y: v / SP_PER_POINT,
    })
}

/// Parse the body of a box record: `tag,line[:col]:h,v:width,height,depth`.
fn parse_box(rest: &str, page: u32) -> Option<BoxRecord> {
    // Split on ':' into link / point / size groups.
    let mut parts = rest.split(':');
    let link = parts.next()?;
    let point = parts.next()?;
    let size = parts.next()?;

    let mut link_parts = link.split(',');
    let tag: usize = link_parts.next()?.trim().parse().ok()?;
    let line: u32 = link_parts.next()?.trim().parse().ok()?;
    let column = link_parts.next().and_then(|c| c.trim().parse().ok());

    let mut p = point.split(',');
    let h: f64 = p.next()?.trim().parse::<f64>().ok()? / SP_PER_POINT;
    let v: f64 = p.next()?.trim().parse::<f64>().ok()? / SP_PER_POINT;

    let mut s = size.split(',');
    let width = s.next()?.trim().parse::<f64>().ok()? / SP_PER_POINT;
    let height = s.next()?.trim().parse::<f64>().ok()? / SP_PER_POINT;
    let depth = s
        .next()
        .and_then(|d| d.trim().parse::<f64>().ok())
        .unwrap_or(0.0)
        / SP_PER_POINT;

    Some(BoxRecord {
        tag,
        page,
        line,
        column,
        x: h,
        y: v,
        width,
        height,
        depth,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SyncTeX stores coordinates in scaled points, so fixtures must be written
    /// in sp too — plain numbers would be sub-pixel and unrealistically small.
    fn sp(points: f64) -> i64 {
        (points * SP_PER_POINT).round() as i64
    }

    /// One box record: `[tag,line:h,v:W,H,D` (no brace escaping games here).
    fn box_record(tag: u32, line: u32, x: f64, y: f64, w: f64, h: f64, d: f64) -> String {
        let mut rec = String::from("[");
        rec += &tag.to_string();
        rec += ",";
        rec += &line.to_string();
        rec += ":";
        rec += &sp(x).to_string();
        rec += ",";
        rec += &sp(y).to_string();
        rec += ":";
        rec += &sp(w).to_string();
        rec += ",";
        rec += &sp(h).to_string();
        rec += ",";
        rec += &sp(d).to_string();
        rec += "\n";
        rec
    }

    /// A point record line: `g<tag>,<line>:<h>,<v>`.
    fn point_record(tag: u32, line: u32, x: f64, y: f64) -> String {
        let mut rec = String::from("g");
        rec += &tag.to_string();
        rec += ",";
        rec += &line.to_string();
        rec += ":";
        rec += &sp(x).to_string();
        rec += ",";
        rec += &sp(y).to_string();
        rec += "\n";
        rec
    }

    fn document(boxes: &[String]) -> String {
        let mut text = String::from("SyncTeX Version:1\nInput:1:/tmp/a.tex\nContent:\n{1\n");
        for b in boxes {
            text += b;
        }
        text += ") \n}1\n";
        text
    }

    #[test]
    fn reverse_uses_depth_so_descenders_still_hit() {
        // One line box: left 10bp, baseline 100bp, 50bp wide, 10bp tall, 4bp deep.
        let text = document(&[box_record(1, 7, 10.0, 100.0, 50.0, 10.0, 4.0)]);
        let s = SyncTeX::parse(&text);
        assert_eq!(s.reverse(1, 20.0, 95.0).map(|h| h.line), Some(7));
        // Inside the descender (below the baseline) — used to miss entirely.
        assert_eq!(s.reverse(1, 20.0, 103.0).map(|h| h.line), Some(7));
        // Clear of the page: falls back to the nearest box instead of nothing.
        assert_eq!(s.reverse(1, 400.0, 400.0).map(|h| h.line), Some(7));
    }

    #[test]
    fn reverse_prefers_the_innermost_text_box() {
        // Outer page box (0,0)-(600,800), inner word box at (40,120).
        let text = document(&[
            box_record(1, 3, 0.0, 800.0, 600.0, 800.0, 0.0),
            box_record(1, 9, 40.0, 120.0, 80.0, 10.0, 2.0),
        ]);
        let s = SyncTeX::parse(&text);
        // Inside the word → the innermost record wins.
        assert_eq!(s.reverse(1, 50.0, 115.0).map(|h| h.line), Some(9));
        // Below the word but still on the page → the page's own record.
        assert_eq!(s.reverse(1, 300.0, 700.0).map(|h| h.line), Some(3));
    }

    #[test]
    fn reverse_falls_back_to_the_nearest_word_node() {
        // The real-world case: one page box, and the actual text positions are
        // point records (Tectonic emits these per word, not boxes).
        let mut text = document(&[box_record(1, 1, 0.0, 800.0, 600.0, 800.0, 0.0)]);
        text += &point_record(1, 12, 60.0, 200.0);
        text += &point_record(1, 14, 60.0, 216.0);
        let s = SyncTeX::parse(&text);

        assert_eq!(s.points.len(), 2);
        // A click on the first line picks the first word, not the page box.
        assert_eq!(s.reverse(1, 70.0, 203.0).map(|h| h.line), Some(12));
        // ...and on the second line it picks the second.
        assert_eq!(s.reverse(1, 120.0, 218.0).map(|h| h.line), Some(14));
    }

    #[test]
    fn parses_a_tiny_document() {
        let text = "SyncTeX Version:1\nInput:1:/tmp/a.tex\nMagnification:1000\nUnit:1\nContent:\n{1\n[1,9:1,2:3,4,0\n)\n}1\n";
        let s = SyncTeX::parse(text);
        assert_eq!(s.inputs[0], "/tmp/a.tex");
        assert_eq!(s.boxes.len(), 1);
        assert_eq!(s.boxes[0].line, 9);
        assert_eq!(s.boxes[0].page, 1);
    }

    /// A corrupt `Input:` tag must not panic or allocate the world: `0` used to
    /// underflow on `tag - 1`, and a huge tag would resize to it.
    #[test]
    fn rejects_impossible_input_tags() {
        let text = "SyncTeX Version:1\nInput:0:/tmp/zero.tex\nInput:4000000000:/tmp/huge.tex\nInput:2:/tmp/ok.tex\n{1\n[2,3:1,2:3,4,0\n}1\n";
        let s = SyncTeX::parse(text);
        assert_eq!(s.inputs, vec![String::new(), "/tmp/ok.tex".to_string()]);
        assert_eq!(s.boxes.len(), 1);
    }

    /// A page marker switches pages for subsequent boxes.
    #[test]
    fn forward_matches_a_relative_chapter_path() {
        let text = String::from(
            "SyncTeX Version:1\nInput:1:/tmp/book/main.tex\nInput:2:chapters/intro.tex\nContent:\n{1\n",
        ) + &box_record(1, 9, 10.0, 300.0, 50.0, 10.0, 0.0)
            + &box_record(2, 9, 10.0, 100.0, 50.0, 10.0, 0.0)
            + ") \n}1\n";
        let s = SyncTeX::parse(&text);
        // The engine recorded `chapters/intro.tex`; the app asks with an
        // absolute path. The chapter's own box must win, not the main file's.
        let hit = s
            .forward(Path::new("/tmp/book/chapters/intro.tex"), 9)
            .expect("chapter hit");
        // 100 bp, not the main file's 300 bp (the stored sp round-trips with a
        // last-bit float difference).
        assert!((hit.y - 100.0).abs() < 0.01, "y = {}", hit.y);
        // A file the index has never heard of gets no answer at all.
        assert!(s.forward(Path::new("/tmp/book/other.tex"), 9).is_none());
    }

    #[test]
    fn tracks_page_numbers() {
        let text = "{1\n[1,2:0,0:10,10,0\n{2\n[1,7:0,0:10,10,0\n";
        let s = SyncTeX::parse(text);
        assert_eq!(s.boxes[0].page, 1);
        assert_eq!(s.boxes[1].page, 2);
    }
}
