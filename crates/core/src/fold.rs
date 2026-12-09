//! Case-insensitive search that never corrupts offsets.
//!
//! `str::to_lowercase` is not length-preserving: `İ` (2 bytes) becomes `i̇`
//! (3 bytes), `ẞ` becomes `ß`, and so on. Matching in the lowercased copy and
//! then slicing the original with those offsets either panics on a char
//! boundary (`replace_in_text("İstanbul", "i", …)`) or silently drops the hit
//! (search fell back to a case-sensitive scan). This type keeps the mapping
//! between the two, so a match found in the folded text is reported as byte
//! offsets in the original.
//!
//! Matches that would start or end inside a multi-character lowercase
//! expansion (the `i` of `İ`, say) are skipped rather than guessed at: the
//! expanded form is not a character the user can point at.

/// One character, folded exactly the way `Folded` folds the haystack.
///
/// `str::to_lowercase` applies the Final_Sigma rule (a word-final `Σ` becomes
/// `ς`), while the index folds character by character. A query is folded with
/// the index's rule so that `ΟΔΟΣ` finds `οδοσ`, and both sigmas map to `σ`
/// because the index has no word context.
fn push_folded(ch: char, out: &mut String) {
    for lower in ch.to_lowercase() {
        out.push(if lower == 'ς' { 'σ' } else { lower });
    }
}

/// Fold a search query with the same rule `Folded` uses for the text.
pub fn fold_for_match(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        push_folded(ch, &mut out);
    }
    out
}

/// A string plus its lowercase expansion and the map between them.
pub struct Folded<'a> {
    original: &'a str,
    lowered: String,
    /// `(byte offset in `lowered`, byte offset in `original`)`, one per char,
    /// plus a final entry for the end of the string.
    bounds: Vec<(usize, usize)>,
}

impl<'a> Folded<'a> {
    pub fn new(original: &'a str) -> Self {
        let mut lowered = String::with_capacity(original.len());
        let mut bounds = Vec::with_capacity(original.len() + 1);
        for (original_at, ch) in original.char_indices() {
            bounds.push((lowered.len(), original_at));
            push_folded(ch, &mut lowered);
        }
        bounds.push((lowered.len(), original.len()));
        Self {
            original,
            lowered,
            bounds,
        }
    }

    /// The original text this was built from.
    pub fn original(&self) -> &'a str {
        self.original
    }

    /// Byte offset in `original` for a byte offset in the folded text, when it
    /// lands on a character boundary.
    fn original_at(&self, lowered_at: usize) -> Option<usize> {
        let index = self
            .bounds
            .binary_search_by_key(&lowered_at, |(lowered, _)| *lowered)
            .ok()?;
        Some(self.bounds[index].1)
    }

    /// Byte offset in the folded text for a byte offset in `original`.
    fn lower_at(&self, original_at: usize) -> usize {
        match self
            .bounds
            .binary_search_by(|(_, original)| original.cmp(&original_at))
        {
            Ok(index) => self.bounds[index].0,
            Err(index) => self.bounds[index.saturating_sub(1)].0,
        }
    }

    /// The first case-insensitive match at or after `from` (an offset in the
    /// original), as a byte range in the original.
    pub fn find(&self, needle_lower: &str, from: usize) -> Option<(usize, usize)> {
        if needle_lower.is_empty() || from > self.original.len() {
            return None;
        }
        let mut at = self.lower_at(from);
        while at < self.lowered.len() {
            let hit = self.lowered[at..].find(needle_lower)?;
            let start = at + hit;
            let end = start + needle_lower.len();
            if let (Some(original_start), Some(original_end)) =
                (self.original_at(start), self.original_at(end))
            {
                return Some((original_start, original_end));
            }
            // Started inside an expansion such as `İ` → `i̇`: move on a char.
            at = self.lowered[start..]
                .char_indices()
                .nth(1)
                .map(|(offset, _)| start + offset)?;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ascii_case_insensitively() {
        let folded = Folded::new("The Dataset is here");
        assert_eq!(folded.find("dataset", 0), Some((4, 11)));
        assert_eq!(folded.find("dataset", 11), None);
    }

    #[test]
    fn survives_characters_whose_lowercase_is_longer() {
        // `İ` lowercases to two chars; a query of "i" must not slice through it.
        let folded = Folded::new("İstanbul");
        assert_eq!(folded.find("i", 0), None);
        // …while a real match after it is still found, at correct offsets.
        let folded = Folded::new("İzmir and Ankara");
        let (start, end) = folded.find("ankara", 0).expect("match");
        assert_eq!(&folded.original()[start..end], "Ankara");
    }

    #[test]
    fn handles_sharp_s_and_multibyte_needles() {
        let folded = Folded::new("Straße ẞ");
        let (start, end) = folded.find("ß", 0).expect("straight ß");
        assert_eq!(&folded.original()[start..end], "ß");
        // Uppercase ẞ folds to ß as well.
        let (start, end) = folded.find("ß", end).expect("sharp s");
        assert_eq!(&folded.original()[start..end], "ẞ");
    }

    #[test]
    fn a_query_folds_like_the_haystack() {
        // `str::to_lowercase` gives `οδος` (final sigma); the index gives
        // `οδοσ`. A query that uses the former never matched.
        let folded = Folded::new("ΟΔΟΣ");
        let needle = fold_for_match("οδος");
        let (start, end) = folded.find(&needle, 0).expect("sigma folds together");
        assert_eq!(&folded.original()[start..end], "ΟΔΟΣ");
    }
}
