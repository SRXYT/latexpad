//! Word, character, sentence and reading-time counts for LaTeX prose.
//!
//! Why this is not `text.split_whitespace().count()`: "how long is this
//! document" means what a reader of the PDF sees, and a `.tex` file is not
//! that. A `%` comment never reaches the paper; `\section{Introduction}` is one
//! heading, not a command, a brace and a word; an equation is skimmed rather
//! than read. So every count here runs over one cleaned view of the source,
//! built by `scan`, which drops comments and markup while keeping two things
//! the reader does see: the characters of math (an equation occupies the page
//! even though nobody reads `\sum_{i=0}^n` as words) and the prose inside
//! command arguments (`\section{...}`, `\caption{...}`).
//!
//! Whitespace is collapsed to single spaces before counting, so source
//! indentation — which every LaTeX file has plenty of — does not inflate the
//! character count. Everything is counted in `char`s, never bytes, so multibyte
//! text cannot split a character in half or panic.

/// Headline counts for a stretch of LaTeX source.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub words: usize,
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub sentences: usize,
    pub reading_minutes: f32,
}

/// Average adult reading speed. 200 wpm is the usual figure quoted for prose.
const WORDS_PER_MINUTE: f32 = 200.0;

/// Statistics for a whole document.
pub fn document(text: &str) -> Stats {
    analyze(text)
}

/// Statistics for a selection.
///
/// A selection is a slice of the same source, so it gets the same cleaning: a
/// comment inside the selection is still a comment, and a `\ref` inside it is
/// still not a word. It differs from `document` only in the span it is given.
pub fn selection(text: &str) -> Stats {
    analyze(text)
}

/// One-line status-bar summary, e.g. `"1,204 words · 6,938 chars · 5 min read"`.
pub fn summary(stats: &Stats) -> String {
    let minutes = if stats.reading_minutes.is_finite() {
        stats.reading_minutes.max(0.0).round() as u64
    } else {
        0
    };
    format!(
        "{} {} · {} {} · {} min read",
        group_thousands(stats.words),
        plural(stats.words, "word"),
        group_thousands(stats.characters),
        plural(stats.characters, "char"),
        minutes
    )
}

fn analyze(text: &str) -> Stats {
    let source = strip_comments(text);
    let cleaned = scan(&source);
    let words = count_words(&cleaned.words);
    Stats {
        words,
        characters: cleaned.prose.chars().count(),
        characters_no_spaces: cleaned
            .prose
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .count(),
        // Sentence ends are read off the prose *without* math: a period inside
        // `$3.14$` is a number, not the end of a sentence.
        sentences: count_sentences(&cleaned.words),
        reading_minutes: reading_minutes(words),
    }
}

fn reading_minutes(words: usize) -> f32 {
    if words == 0 {
        0.0
    } else {
        // Round up: a 20-word abstract still takes a minute of your attention,
        // and "0 min read" on a non-empty document reads like a bug.
        ((words as f32) / WORDS_PER_MINUTE).ceil().max(1.0)
    }
}

fn plural(n: usize, singular: &str) -> String {
    if n == 1 {
        singular.to_string()
    } else {
        format!("{singular}s")
    }
}

/// Inserts thousands separators: 1204 -> "1,204".
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Drops `%` comments, keeping the newline that ends them so the words on
/// either side do not run together.
///
/// TeX decides whether a `%` is a comment by counting the backslashes in front
/// of it: `\%` is a literal percent sign, while `\\%` is a line break followed
/// by a comment.
fn strip_comments(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut backslashes = 0usize;
    let mut in_comment = false;
    for ch in text.chars() {
        if in_comment {
            if ch == '\n' {
                in_comment = false;
                out.push('\n');
            }
            continue;
        }
        if ch == '%' && backslashes.is_multiple_of(2) {
            in_comment = true;
            backslashes = 0;
            continue;
        }
        backslashes = if ch == '\\' { backslashes + 1 } else { 0 };
        out.push(ch);
    }
    out
}

/// The two views of the text the counters need, with whitespace runs already
/// collapsed and both ends trimmed.
#[derive(Default)]
struct Cleaned {
    /// What the reader's eye passes over: prose plus the characters of math.
    prose: String,
    /// What the reader actually reads: prose only, math and markup removed.
    words: String,
}

impl Cleaned {
    fn push(&mut self, ch: char) {
        self.push_prose(ch);
        self.push_word(ch);
    }

    fn push_prose(&mut self, ch: char) {
        if ch.is_whitespace() {
            if !self.prose.is_empty() && !self.prose.ends_with(' ') {
                self.prose.push(' ');
            }
        } else {
            self.prose.push(ch);
        }
    }

    fn push_word(&mut self, ch: char) {
        if ch.is_whitespace() {
            if !self.words.is_empty() && !self.words.ends_with(' ') {
                self.words.push(' ');
            }
        } else {
            self.words.push(ch);
        }
    }

    fn space(&mut self) {
        self.push(' ');
    }

    /// Math is on the page but is not prose: its characters count, its tokens
    /// do not. Spaces on either side keep neighbouring words from merging.
    fn math(&mut self, body: &[char]) {
        self.space();
        for &ch in body {
            self.push_prose(ch);
        }
        self.space();
    }

    fn finish(mut self) -> Self {
        self.prose = self.prose.trim().to_string();
        self.words = self.words.trim().to_string();
        self
    }
}

fn scan(src: &[char]) -> Cleaned {
    let mut out = Cleaned::default();
    let mut i = 0;
    while i < src.len() {
        i = match src[i] {
            '\\' => scan_command(src, i, &mut out),
            '$' => scan_dollar_math(src, i, &mut out),
            // Markup punctuation separates words but is not itself a word.
            '{' | '}' | '&' | '^' | '_' | '~' | '[' | ']' => {
                out.space();
                i + 1
            }
            // `--` and `---` are dashes between words, not part of a word.
            '-' if src.get(i + 1) == Some(&'-') => {
                out.space();
                let mut j = i;
                while src.get(j) == Some(&'-') {
                    j += 1;
                }
                j
            }
            ch => {
                out.push(ch);
                i + 1
            }
        };
    }
    out.finish()
}

/// Handles a control sequence (or escaped symbol) starting at `start`.
/// Returns the index just past whatever the command consumed.
fn scan_command(src: &[char], start: usize, out: &mut Cleaned) -> usize {
    let first = start + 1;
    if first >= src.len() {
        // Trailing backslash, e.g. while it is being typed. Drop it.
        return first;
    }

    if !src[first].is_alphabetic() {
        return scan_control_symbol(src, first, out);
    }

    let mut i = first;
    while i < src.len() && (src[i].is_alphabetic() || src[i] == '@') {
        i += 1;
    }
    let name: String = src[first..i].iter().collect();
    if src.get(i) == Some(&'*') {
        i += 1;
    }

    // A command name is markup: it separates the prose around it but is never
    // a word itself.
    out.space();

    if name == "begin" {
        // Environment names are labels, not prose; math environments also take
        // their whole body out of the word count.
        let after_opts = skip_optional_args(src, i);
        if let Some((env, after)) = group_at(src, after_opts) {
            if is_math_environment(&env) {
                if let Some(end) = find_env_end(src, after, &env) {
                    out.math(&src[after..end]);
                    return after_env(src, end);
                }
            }
            return after;
        }
        return after_opts;
    }

    // Optional arguments are metadata — `[12pt]`, `[p.~3]`, short titles — so
    // they are dropped rather than counted as prose.
    let mut i = skip_optional_args(src, i);
    for _ in 0..skipped_args(&name) {
        match group_at(src, i) {
            Some((_, after)) => i = skip_optional_args(src, after),
            None => break,
        }
    }
    i
}

/// Escaped symbols and two-character control sequences.
fn scan_control_symbol(src: &[char], at: usize, out: &mut Cleaned) -> usize {
    match src[at] {
        '[' => match find_pair(src, at + 1, ']') {
            Some(end) => {
                out.math(&src[at + 1..end]);
                end + 2
            }
            None => {
                out.space();
                at + 1
            }
        },
        '(' => match find_pair(src, at + 1, ')') {
            Some(end) => {
                out.math(&src[at + 1..end]);
                end + 2
            }
            None => {
                out.space();
                at + 1
            }
        },
        // `\%`, `\&`, ... are literal characters: one character, not two, and
        // `R\&D` is one word.
        '%' | '&' | '_' | '#' | '$' | '{' | '}' => {
            out.push(src[at]);
            at + 1
        }
        '\\' => {
            // Line break, possibly starred and followed by a length.
            let mut i = at + 1;
            if src.get(i) == Some(&'*') {
                i += 1;
            }
            i = skip_optional_args(src, i);
            out.space();
            i
        }
        // `\ `, `\,`, `\;`, `\:` and `\!` are all spacing commands.
        ' ' | ',' | ';' | ':' | '!' => {
            out.space();
            at + 1
        }
        // Accents (`\'e`), `\-`, `\@` and friends carry no word of their own.
        _ => at + 1,
    }
}

/// `$...$` and `$$...$$`: characters in, words out.
fn scan_dollar_math(src: &[char], start: usize, out: &mut Cleaned) -> usize {
    let width = if src.get(start + 1) == Some(&'$') {
        2
    } else {
        1
    };
    let mut k = start + width;
    while k < src.len() {
        if src[k] == '$' && !is_escaped(src, k) {
            let closes = if width == 2 {
                src.get(k + 1) == Some(&'$')
            } else {
                src.get(k + 1) != Some(&'$')
            };
            if closes {
                out.math(&src[start + width..k]);
                return k + width;
            }
        }
        k += 1;
    }
    // Unclosed: a lone `$` in a file being typed is a stray, not the start of a
    // document-wide formula, so count it as punctuation and move on.
    out.push('$');
    start + 1
}

/// Index of the next `\` + `closer` sequence, if any.
fn find_pair(src: &[char], from: usize, closer: char) -> Option<usize> {
    let mut k = from;
    while k + 1 < src.len() {
        if src[k] == '\\' && src[k + 1] == closer {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// Reads a braced group at or after `i`, returning its trimmed contents and the
/// index just past the closing brace. `None` when there is no complete group —
/// e.g. `\label` still being typed — so callers never swallow the text after a
/// half-written command.
fn group_at(src: &[char], i: usize) -> Option<(String, usize)> {
    let mut k = i;
    while k < src.len() && src[k].is_whitespace() {
        k += 1;
    }
    if src.get(k) != Some(&'{') {
        return None;
    }
    let content_start = k + 1;
    let mut depth = 0usize;
    while k < src.len() {
        match src[k] {
            // Skip the escaped character so `\}` cannot close the group.
            '\\' => {
                k += 2;
                continue;
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let content: String = src[content_start..k].iter().collect();
                    return Some((content.trim().to_string(), k + 1));
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// Skips `[..]` arguments directly after a command, including nested brackets.
fn skip_optional_args(src: &[char], i: usize) -> usize {
    let mut i = i;
    loop {
        let mut k = i;
        while k < src.len() && src[k].is_whitespace() {
            k += 1;
        }
        if src.get(k) != Some(&'[') {
            return i;
        }
        let mut depth = 0usize;
        let mut closed = None;
        while k < src.len() {
            match src[k] {
                '\\' => {
                    k += 2;
                    continue;
                }
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        closed = Some(k);
                        break;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        match closed {
            Some(end) => i = end + 1,
            None => return i,
        }
    }
}

/// How many mandatory brace arguments of `name` are labels, keys or numbers
/// rather than prose. Everything else counts: `\section{Introduction}` and
/// `\caption{A diagram}` are prose, `\ref{sec:intro}` and `\cite{knuth}` are
/// not.
fn skipped_args(name: &str) -> usize {
    if name.starts_with("cite") || name.starts_with("ref") || name.starts_with("Cref") {
        return 1;
    }
    match name {
        "label" | "eqref" | "pageref" | "autoref" | "nameref" | "vref" | "cref" | "Cref"
        | "crefrange" | "Crefrange" | "url" | "path" | "input" | "include" | "includeonly"
        | "bibliography" | "bibliographystyle" | "usepackage" | "documentclass"
        | "documentstyle" | "setlength" | "addtolength" | "hspace" | "vspace"
        | "includegraphics" | "href" | "textcolor" | "color" | "pagecolor" | "scalebox"
        | "raisebox" | "parbox" | "end" => 1,
        "resizebox" | "fontsize" => 2,
        _ => 0,
    }
}

fn is_math_environment(env: &str) -> bool {
    matches!(
        env,
        "math"
            | "displaymath"
            | "equation"
            | "equation*"
            | "align"
            | "align*"
            | "alignat"
            | "alignat*"
            | "gather"
            | "gather*"
            | "multline"
            | "multline*"
            | "eqnarray"
            | "eqnarray*"
            | "flalign"
            | "flalign*"
            | "split"
            | "cases"
            | "matrix"
            | "pmatrix"
            | "bmatrix"
            | "vmatrix"
            | "Vmatrix"
    )
}

/// Start of the matching `\end{env}`, searching forward from `from`.
fn find_env_end(src: &[char], from: usize, env: &str) -> Option<usize> {
    let mut k = from;
    while k + 4 <= src.len() {
        if src[k] == '\\' && src[k + 1] == 'e' && src[k + 2] == 'n' && src[k + 3] == 'd' {
            if let Some((found, _)) = group_at(src, k + 4) {
                if found == env {
                    return Some(k);
                }
            }
        }
        k += 1;
    }
    None
}

/// Index just past the `\end{env}` at `end_start`.
fn after_env(src: &[char], end_start: usize) -> usize {
    match group_at(src, end_start + 4) {
        Some((_, after)) => after,
        None => (end_start + 4).min(src.len()),
    }
}

/// Counts whitespace-separated tokens that contain at least one letter or
/// digit, so stray punctuation and dashes are not words. `1`, `2024` and
/// `state-of-the-art` are one word each.
fn count_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|token| token.chars().any(char::is_alphanumeric))
        .count()
}

/// Terminal `.`/`!`/`?` followed by whitespace (or the end), excluding
/// decimals and abbreviations like `e.g.` or `Fig.`.
fn count_sentences(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut count = 0;
    for (i, &ch) in chars.iter().enumerate() {
        if !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        if ch == '.'
            && (is_decimal_point(&chars, i)
                || is_abbreviation(&chars, i)
                || is_ellipsis_dot(&chars, i))
        {
            continue;
        }
        if ends_sentence(&chars, i) {
            count += 1;
        }
    }
    count
}

/// True when the punctuation at `i` is followed only by closing quotes or
/// brackets and then whitespace or the end of the text.
fn ends_sentence(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while chars
        .get(j)
        .is_some_and(|ch| matches!(ch, '"' | '\'' | ')' | ']' | '}' | '”' | '’' | '»'))
    {
        j += 1;
    }
    chars.get(j).is_none_or(|ch| ch.is_whitespace())
}

/// `3.14` has a dot between two digits; it is part of a number, not a full
/// stop.
fn is_decimal_point(chars: &[char], i: usize) -> bool {
    let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
    let next_digit = chars.get(i + 1).is_some_and(|ch| ch.is_ascii_digit());
    prev_digit && next_digit
}

/// `...` is an ellipsis, not three full stops.
fn is_ellipsis_dot(chars: &[char], i: usize) -> bool {
    (i > 0 && chars[i - 1] == '.') || chars.get(i + 1) == Some(&'.')
}

/// `e.g.`, `Fig.`, `et al.` and friends end in a dot that is not a sentence
/// end. Compared lowercase and without the trailing dot.
const ABBREVIATIONS: &[&str] = &[
    "e.g", "i.e", "etc", "fig", "figs", "eq", "eqs", "sec", "secs", "ch", "chs", "vol", "vols",
    "pp", "p", "vs", "cf", "al", "dr", "mr", "mrs", "ms", "prof", "approx", "resp",
];

fn is_abbreviation(chars: &[char], i: usize) -> bool {
    let mut start = i;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '.') {
        start -= 1;
    }
    let token: String = chars[start..i]
        .iter()
        .flat_map(|ch| ch.to_lowercase())
        .collect();
    ABBREVIATIONS.contains(&token.trim_end_matches('.'))
}

/// Is the character at `k` preceded by an odd number of backslashes?
fn is_escaped(src: &[char], k: usize) -> bool {
    let mut n = 0usize;
    let mut i = k;
    while i > 0 && src[i - 1] == '\\' {
        n += 1;
        i -= 1;
    }
    !n.is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_counts_nothing() {
        let stats = document("");
        assert_eq!(stats, Stats::default());
        assert_eq!(stats.reading_minutes, 0.0);
        assert_eq!(summary(&stats), "0 words · 0 chars · 0 min read");
    }

    #[test]
    fn whitespace_only_has_no_words() {
        let stats = document("  \n\t\n  ");
        assert_eq!(stats.words, 0);
        assert_eq!(stats.characters, 0);
        assert_eq!(stats.sentences, 0);
        assert_eq!(stats.reading_minutes, 0.0);
    }

    #[test]
    fn plain_prose() {
        let stats = document("Hello world. This is a test!");
        assert_eq!(stats.words, 6);
        assert_eq!(stats.characters, 28);
        assert_eq!(stats.characters_no_spaces, 23);
        assert_eq!(stats.sentences, 2);
        assert_eq!(stats.reading_minutes, 1.0);
    }

    #[test]
    fn comments_are_not_prose() {
        let stats = document("One two % three four\nfive six");
        assert_eq!(stats.words, 4); // One two five six
        assert_eq!(stats.sentences, 0);
    }

    #[test]
    fn escaped_percent_is_not_a_comment() {
        let stats = document(r"Only 50\% of it. Next");
        assert_eq!(stats.words, 5); // Only 50% of it. Next
        assert_eq!(stats.sentences, 1);
        assert_eq!(summary(&document(r"50\%")), "1 word · 3 chars · 1 min read");
    }

    #[test]
    fn double_backslash_then_percent_is_a_comment() {
        // `\\` is a line break, so the `%` after it still starts a comment.
        let stats = document(r"Line break \\% gone");
        assert_eq!(stats.words, 2);
    }

    #[test]
    fn command_arguments_are_prose() {
        let stats = document("\\section{Introduction}\n\\label{sec:intro}\nWe begin.");
        // The heading is prose; the label key is not.
        assert_eq!(stats.words, 3); // Introduction We begin
        assert_eq!(stats.sentences, 1);
    }

    #[test]
    fn environment_names_are_not_words() {
        let stats = document("\\begin{itemize}\n\\item First point\n\\end{itemize}");
        assert_eq!(stats.words, 2);
    }

    #[test]
    fn inline_math_is_not_words_but_is_characters() {
        let stats = document("The value $x^2 + y^2$ is fixed.");
        assert_eq!(stats.words, 4); // The value is fixed
        assert_eq!(stats.characters, 29); // "The value x^2 + y^2 is fixed."
        assert_eq!(stats.sentences, 1);
    }

    #[test]
    fn display_math_and_math_environments_are_not_words() {
        let display = document("\\[ E = mc^2 \\]\nDone.");
        assert_eq!(display.words, 1);
        assert_eq!(display.characters, 14);
        assert_eq!(display.sentences, 1);

        let env = document("\\begin{equation}\nE = mc^2\n\\end{equation}\nDone.");
        assert_eq!(env.words, 1);
        assert_eq!(env.characters, 14);
        assert_eq!(env.sentences, 1);
    }

    #[test]
    fn decimals_and_abbreviations_do_not_end_sentences() {
        let stats = document("Pi is 3.14. Fig. 3 shows e.g. two items.");
        assert_eq!(stats.words, 9);
        assert_eq!(stats.sentences, 2); // "3.14." and "items."
    }

    #[test]
    fn hyphenated_words_count_once() {
        let stats = document("A well-known state-of-the-art 10-20 range.");
        assert_eq!(stats.words, 5);
        assert_eq!(stats.sentences, 1);
    }

    #[test]
    fn thousands_are_grouped_in_summary() {
        let stats = Stats {
            words: 1204,
            characters: 6938,
            characters_no_spaces: 6000,
            sentences: 61,
            reading_minutes: 7.0,
        };
        assert_eq!(summary(&stats), "1,204 words · 6,938 chars · 7 min read");
        assert_eq!(document("One").sentences, 0); // sanity: no terminal dot
        assert_eq!(summary(&document("One")), "1 word · 3 chars · 1 min read");
    }

    #[test]
    fn long_document_reading_time_and_summary() {
        let stats = document(&"word ".repeat(1204));
        assert_eq!(stats.words, 1204);
        assert_eq!(stats.characters, 1204 * 5 - 1);
        assert_eq!(stats.reading_minutes, 7.0); // 6.02 rounded up
        assert_eq!(summary(&stats), "1,204 words · 6,019 chars · 7 min read");
    }

    #[test]
    fn reading_time_rounds_up_from_200_wpm() {
        assert_eq!(document(&"word ".repeat(200)).reading_minutes, 1.0);
        assert_eq!(document(&"word ".repeat(201)).reading_minutes, 2.0);
        assert_eq!(document(&"word ".repeat(0)).reading_minutes, 0.0);
    }

    #[test]
    fn multibyte_text_is_safe_and_counted_by_char() {
        let stats = document("Café naïve résumé. Ελληνικά 日本語 テスト.");
        assert_eq!(stats.words, 6);
        assert_eq!(stats.sentences, 2);
        assert_eq!(stats.characters, 36);
        assert_eq!(stats.characters_no_spaces, 31);
    }

    #[test]
    fn unterminated_constructs_do_not_eat_the_document() {
        // A lone `$` or `\` is normal mid-typing; the rest still counts.
        let dollar = document("Cost is $5 and up");
        assert_eq!(dollar.words, 5);
        let backslash = document("Done \\");
        assert_eq!(backslash.words, 1);
        let half_command = document("See \\label");
        assert_eq!(half_command.words, 1); // the command name is not a word
        assert_eq!(half_command.characters, 3);
    }

    #[test]
    fn selection_matches_document_for_the_same_text() {
        let text = "\\section{Methods}\nWe ran $n=3$ trials.";
        assert_eq!(selection(text), document(text));
        assert_eq!(selection(text).words, 4); // Methods We ran trials
    }

    #[test]
    fn punctuation_only_is_not_a_word() {
        let stats = document("--- ... ,,, ;;;");
        assert_eq!(stats.words, 0);
        assert_eq!(stats.sentences, 0);
    }

    #[test]
    fn every_prefix_of_a_document_is_safe_to_count() {
        // The editor calls this on every keystroke, so every half-typed state —
        // an open brace, an open `$`, a trailing backslash — must be countable.
        let doc = "\\section{Café $x_{i}^2$} 100\\% -- \\begin{align}a&=b\\end{align} end.";
        for (i, _) in doc.char_indices() {
            let stats = document(&doc[i..]); // mid-character boundaries are not valid slices
            let _ = summary(&stats);
            let _ = summary(&document(&doc[..i]));
            assert!(stats.reading_minutes >= 0.0);
        }
    }
}
