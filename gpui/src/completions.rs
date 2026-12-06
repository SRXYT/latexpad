//! Completion data and matching for the editor.
//!
//! The webview build got this from CodeMirror's `@codemirror/autocomplete`: the
//! option list plus a fuzzy matcher that reordered it for the caret's context.
//! The rewrite draws its own list, so the data and the ranking live here as pure
//! functions: they are tested without a window, and the view only has to draw
//! what [`matches`] returns.
//!
//! # Labels and inserts
//!
//! `label` is the text the user types towards, minus the backslash that already
//! opened the list, so commands and symbols are labelled `\section` and
//! `\alpha`. Environments are labelled with the bare name (`equation`), because
//! the query for them arrives after `\begin{`; the view strips that prefix, or
//! passes it through and [`matches`] strips it. `insert` is the exact text put
//! into the buffer, braces and all: `\section{}`, `\alpha `, and
//! `\begin{equation}` followed by a blank line and the matching `\end`.
//!
//! Symbols carry their glyph (`α`) in `detail` for the right-hand column;
//! commands and environments carry a short word instead, because a glyph would
//! say nothing about `\cite`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Environment,
    Symbol,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// What the list shows and what the user types towards: `\section`.
    pub label: &'static str,
    /// What accepting the item inserts.
    pub insert: &'static str,
    /// The right-hand column: a glyph for a symbol, a word for a command.
    pub detail: &'static str,
    pub kind: Kind,
}

/// Commands that only make sense inside maths, so they rank with symbols there.
///
/// The list is checked by label rather than carried in a field: `Kind` is part of
/// the frozen API, and twelve extra enum variants would leak into every match.
const MATH_COMMANDS: &[&str] = &[
    "\\frac",
    "\\sqrt",
    "\\text",
    "\\left",
    "\\right",
    "\\mathbf",
    "\\mathcal",
    "\\vec",
    "\\hat",
    "\\bar",
    "\\quad",
    "\\qquad",
];

/// Environments whose body is maths, not prose.
const MATH_ENVIRONMENTS: &[&str] = &[
    "equation", "align", "gather", "cases", "matrix", "pmatrix", "bmatrix", "split", "multline",
];

/// The whole option list, built once: answering a keystroke is matching only.
///
/// Order is commands, then environments, then symbols; it is the order an empty
/// query shows, so the everyday commands come first.
static ITEMS: &[Item] = &[
    // Sectioning and structure.
    Item {
        label: "\\section",
        insert: "\\section{}",
        detail: "section",
        kind: Kind::Command,
    },
    Item {
        label: "\\subsection",
        insert: "\\subsection{}",
        detail: "subsection",
        kind: Kind::Command,
    },
    Item {
        label: "\\subsubsection",
        insert: "\\subsubsection{}",
        detail: "subsubsection",
        kind: Kind::Command,
    },
    Item {
        label: "\\paragraph",
        insert: "\\paragraph{}",
        detail: "paragraph",
        kind: Kind::Command,
    },
    Item {
        label: "\\chapter",
        insert: "\\chapter{}",
        detail: "chapter",
        kind: Kind::Command,
    },
    Item {
        label: "\\begin",
        insert: "\\begin{}\n\n\\end{}",
        detail: "environment",
        kind: Kind::Command,
    },
    Item {
        label: "\\end",
        insert: "\\end{}",
        detail: "environment",
        kind: Kind::Command,
    },
    Item {
        label: "\\label",
        insert: "\\label{}",
        detail: "label",
        kind: Kind::Command,
    },
    Item {
        label: "\\ref",
        insert: "\\ref{}",
        detail: "reference",
        kind: Kind::Command,
    },
    Item {
        label: "\\cite",
        insert: "\\cite{}",
        detail: "citation",
        kind: Kind::Command,
    },
    Item {
        label: "\\item",
        insert: "\\item ",
        detail: "item",
        kind: Kind::Command,
    },
    Item {
        label: "\\textbf",
        insert: "\\textbf{}",
        detail: "bold",
        kind: Kind::Command,
    },
    Item {
        label: "\\textit",
        insert: "\\textit{}",
        detail: "italic",
        kind: Kind::Command,
    },
    Item {
        label: "\\emph",
        insert: "\\emph{}",
        detail: "emphasis",
        kind: Kind::Command,
    },
    Item {
        label: "\\underline",
        insert: "\\underline{}",
        detail: "underline",
        kind: Kind::Command,
    },
    Item {
        label: "\\footnote",
        insert: "\\footnote{}",
        detail: "footnote",
        kind: Kind::Command,
    },
    Item {
        label: "\\includegraphics",
        insert: "\\includegraphics{}",
        detail: "graphic",
        kind: Kind::Command,
    },
    Item {
        label: "\\caption",
        insert: "\\caption{}",
        detail: "caption",
        kind: Kind::Command,
    },
    Item {
        label: "\\bibliography",
        insert: "\\bibliography{}",
        detail: "bibliography",
        kind: Kind::Command,
    },
    Item {
        label: "\\bibliographystyle",
        insert: "\\bibliographystyle{}",
        detail: "style",
        kind: Kind::Command,
    },
    Item {
        label: "\\maketitle",
        insert: "\\maketitle",
        detail: "title",
        kind: Kind::Command,
    },
    Item {
        label: "\\newpage",
        insert: "\\newpage",
        detail: "page break",
        kind: Kind::Command,
    },
    Item {
        label: "\\clearpage",
        insert: "\\clearpage",
        detail: "page break",
        kind: Kind::Command,
    },
    Item {
        label: "\\tableofcontents",
        insert: "\\tableofcontents",
        detail: "contents",
        kind: Kind::Command,
    },
    Item {
        label: "\\input",
        insert: "\\input{}",
        detail: "input",
        kind: Kind::Command,
    },
    Item {
        label: "\\include",
        insert: "\\include{}",
        detail: "include",
        kind: Kind::Command,
    },
    // Maths-side commands; ranked with symbols inside maths.
    Item {
        label: "\\frac",
        insert: "\\frac{}{}",
        detail: "fraction",
        kind: Kind::Command,
    },
    Item {
        label: "\\sqrt",
        insert: "\\sqrt{}",
        detail: "root",
        kind: Kind::Command,
    },
    Item {
        label: "\\text",
        insert: "\\text{}",
        detail: "text in maths",
        kind: Kind::Command,
    },
    Item {
        label: "\\left",
        insert: "\\left(",
        detail: "delimiter",
        kind: Kind::Command,
    },
    Item {
        label: "\\right",
        insert: "\\right)",
        detail: "delimiter",
        kind: Kind::Command,
    },
    Item {
        label: "\\mathbf",
        insert: "\\mathbf{}",
        detail: "bold maths",
        kind: Kind::Command,
    },
    Item {
        label: "\\mathcal",
        insert: "\\mathcal{}",
        detail: "calligraphic",
        kind: Kind::Command,
    },
    Item {
        label: "\\vec",
        insert: "\\vec{}",
        detail: "vector",
        kind: Kind::Command,
    },
    Item {
        label: "\\hat",
        insert: "\\hat{}",
        detail: "hat",
        kind: Kind::Command,
    },
    Item {
        label: "\\bar",
        insert: "\\bar{}",
        detail: "bar",
        kind: Kind::Command,
    },
    Item {
        label: "\\quad",
        insert: "\\quad ",
        detail: "quad space",
        kind: Kind::Command,
    },
    Item {
        label: "\\qquad",
        insert: "\\qquad ",
        detail: "wide space",
        kind: Kind::Command,
    },
    // Environments: the label is the bare name, because the query arrives after
    // `\begin{`.
    Item {
        label: "equation",
        insert: "\\begin{equation}\n\n\\end{equation}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "align",
        insert: "\\begin{align}\n\n\\end{align}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "gather",
        insert: "\\begin{gather}\n\n\\end{gather}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "cases",
        insert: "\\begin{cases}\n\n\\end{cases}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "figure",
        insert: "\\begin{figure}\n\n\\end{figure}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "table",
        insert: "\\begin{table}\n\n\\end{table}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "tabular",
        insert: "\\begin{tabular}\n\n\\end{tabular}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "itemize",
        insert: "\\begin{itemize}\n\n\\end{itemize}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "enumerate",
        insert: "\\begin{enumerate}\n\n\\end{enumerate}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "description",
        insert: "\\begin{description}\n\n\\end{description}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "verbatim",
        insert: "\\begin{verbatim}\n\n\\end{verbatim}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "abstract",
        insert: "\\begin{abstract}\n\n\\end{abstract}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "theorem",
        insert: "\\begin{theorem}\n\n\\end{theorem}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "proof",
        insert: "\\begin{proof}\n\n\\end{proof}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "matrix",
        insert: "\\begin{matrix}\n\n\\end{matrix}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "pmatrix",
        insert: "\\begin{pmatrix}\n\n\\end{pmatrix}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "bmatrix",
        insert: "\\begin{bmatrix}\n\n\\end{bmatrix}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "split",
        insert: "\\begin{split}\n\n\\end{split}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "center",
        insert: "\\begin{center}\n\n\\end{center}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "flushleft",
        insert: "\\begin{flushleft}\n\n\\end{flushleft}",
        detail: "environment",
        kind: Kind::Environment,
    },
    Item {
        label: "multline",
        insert: "\\begin{multline}\n\n\\end{multline}",
        detail: "environment",
        kind: Kind::Environment,
    },
    // Symbols: the glyph is the right-hand column.
    Item {
        label: "\\alpha",
        insert: "\\alpha ",
        detail: "α",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\beta",
        insert: "\\beta ",
        detail: "β",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\gamma",
        insert: "\\gamma ",
        detail: "γ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\delta",
        insert: "\\delta ",
        detail: "δ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\epsilon",
        insert: "\\epsilon ",
        detail: "ε",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\theta",
        insert: "\\theta ",
        detail: "θ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\lambda",
        insert: "\\lambda ",
        detail: "λ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\mu",
        insert: "\\mu ",
        detail: "μ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\pi",
        insert: "\\pi ",
        detail: "π",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\sigma",
        insert: "\\sigma ",
        detail: "σ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\phi",
        insert: "\\phi ",
        detail: "φ",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\omega",
        insert: "\\omega ",
        detail: "ω",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\sum",
        insert: "\\sum ",
        detail: "∑",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\prod",
        insert: "\\prod ",
        detail: "∏",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\int",
        insert: "\\int ",
        detail: "∫",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\infty",
        insert: "\\infty ",
        detail: "∞",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\partial",
        insert: "\\partial ",
        detail: "∂",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\nabla",
        insert: "\\nabla ",
        detail: "∇",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\times",
        insert: "\\times ",
        detail: "×",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\cdot",
        insert: "\\cdot ",
        detail: "·",
        kind: Kind::Symbol,
    },
    Item {
        label: "\\pm",
        insert: "\\pm ",
        detail: "±",
        kind: Kind::Symbol,
    },
];

/// The option table. Static, so the view can hold on to it without copying.
pub fn items() -> &'static [Item] {
    ITEMS
}

/// Whether the caret sits inside maths on its line.
///
/// Counts `$` and `$$` delimiters before the caret, ignoring `\$`, and gives up
/// as soon as an unescaped `%` opens a comment: a comment hides the rest of the
/// line from the document, so nothing there should be offered, maths or not.
/// `\[…\]` and display environments are not looked at here — the view knows the
/// enclosing environment and passes the answer in as `math`.
pub fn in_math(line_before_caret: &str) -> bool {
    let bytes = line_before_caret.as_bytes();
    let mut index = 0;
    let mut open = false;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                // Skip the escaped byte, whatever it is: `\$` is a dollar sign
                // and `\\` is a line break, neither of which changes the mode.
                index += 1;
            }
            b'%' => return false,
            b'$' => {
                // `$$` is one delimiter, so parity survives display maths.
                if bytes.get(index + 1) == Some(&b'$') {
                    index += 1;
                }
                open = !open;
            }
            _ => {}
        }
        index += 1;
    }
    open
}

/// Items matching `query`, best first, at most `limit`.
///
/// The query is what follows the backslash the user typed; a leading backslash
/// and a trailing brace are tolerated so `\ref{` and `ref` behave alike. A query
/// that is only the backslash returns nothing: `\\` is a line break, and popping
/// a list open on it would fight the user mid-sentence. An empty query returns
/// the head of the table in table order, which is what `Ctrl+Space` shows.
///
/// One `Vec` is built for the result — the ranking has to sort — but matching
/// itself works on byte slices and allocates nothing per item.
pub fn matches(query: &str, math: bool, limit: usize) -> Vec<&'static Item> {
    if limit == 0 {
        return Vec::new();
    }
    let query = query.trim();
    if query == "\\" {
        return Vec::new();
    }
    let body = query.strip_prefix('\\').unwrap_or(query);

    // `\begin{eq` names an environment; the rest of the query is the name.
    let (body, only) = match body.strip_prefix("begin{") {
        Some(rest) => (rest, Some(Kind::Environment)),
        None => (body, None),
    };
    let body = body.trim_end_matches(['{', '}']);
    if body.is_empty() {
        return match only {
            Some(kind) => items()
                .iter()
                .filter(|item| item.kind == kind)
                .take(limit)
                .collect(),
            None => items().iter().take(limit).collect(),
        };
    }

    let mut ranked: Vec<(u8, u8, usize, usize, &'static Item)> = Vec::with_capacity(items().len());
    for (index, item) in items().iter().enumerate() {
        if only.is_some_and(|kind| item.kind != kind) {
            continue;
        }
        let name = name_of(item.label);
        let Some(quality) = quality(name, body) else {
            continue;
        };
        ranked.push((quality, context_rank(item, math), name.len(), index, item));
    }
    ranked.sort_by_key(|&(quality, context, len, index, _)| (quality, context, len, index));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, _, _, item)| item)
        .collect()
}

/// The label without its leading backslash: the part the user types against.
fn name_of(label: &str) -> &str {
    label.strip_prefix('\\').unwrap_or(label)
}

/// Whether the item belongs to maths rather than to structure.
fn is_math_ish(item: &Item) -> bool {
    match item.kind {
        Kind::Symbol => true,
        Kind::Command => MATH_COMMANDS.contains(&item.label),
        Kind::Environment => MATH_ENVIRONMENTS.contains(&item.label),
    }
}

/// How strongly the context favours the item; lower sorts first.
///
/// Inside maths a symbol is the likeliest thing wanted, then a maths command or
/// maths environment, and structure last. In prose that is exactly reversed.
fn context_rank(item: &Item, math: bool) -> u8 {
    if math {
        match item.kind {
            Kind::Symbol => 0,
            _ if is_math_ish(item) => 1,
            _ => 2,
        }
    } else if !is_math_ish(item) {
        0
    } else if item.kind == Kind::Symbol {
        2
    } else {
        1
    }
}

/// Match quality of `name` against `query`, lower is better; `None` is no match.
///
/// Four tiers, in the order a typist expects them: a name that starts with the
/// query, a match at a word start, a match buried inside one word, and finally a
/// scattered subsequence (`nbl` → `nabla`). Tiers are coarse on purpose, so a
/// short prefix always beats a longer cleverer match and the list does not
/// reshuffle under the caret while the user keeps typing.
fn quality(name: &str, query: &str) -> Option<u8> {
    let hay = name.as_bytes();
    let needle = query.as_bytes();
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    if let Some(at) = find_ci(hay, needle) {
        return Some(if at == 0 {
            0
        } else if is_word_start(hay, at) {
            1
        } else {
            2
        });
    }
    is_subsequence(hay, needle).then_some(3)
}

/// Position of `needle` in `hay`, ASCII case-insensitively.
fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

/// Whether `needle` appears in `hay` in order, ASCII case-insensitively.
fn is_subsequence(hay: &[u8], needle: &[u8]) -> bool {
    let mut rest = hay.iter();
    needle
        .iter()
        .all(|wanted| rest.any(|byte| byte.eq_ignore_ascii_case(wanted)))
}

/// Whether `at` starts a word: the name's start, after punctuation, or a
/// camel-case hump (`\mathbf`'s `m` is not, `\textBf`'s would be).
fn is_word_start(hay: &[u8], at: usize) -> bool {
    if at == 0 {
        return true;
    }
    let previous = hay[at - 1];
    !previous.is_ascii_alphanumeric()
        || (previous.is_ascii_lowercase() && hay[at].is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(query: &str, math: bool, limit: usize) -> Vec<&'static str> {
        matches(query, math, limit)
            .iter()
            .map(|item| item.label)
            .collect()
    }

    fn position(all: &[&'static Item], label: &str) -> usize {
        all.iter()
            .position(|item| item.label == label)
            .unwrap_or_else(|| panic!("{label} missing from the list"))
    }

    #[test]
    fn table_has_the_promised_size_and_shape() {
        let all = items();
        assert!(all.iter().filter(|i| i.kind == Kind::Command).count() >= 25);
        assert!(all.iter().filter(|i| i.kind == Kind::Environment).count() >= 20);
        assert!(all.iter().filter(|i| i.kind == Kind::Symbol).count() >= 20);
    }

    #[test]
    fn labels_are_non_empty_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for item in items() {
            assert!(!item.label.is_empty());
            assert!(seen.insert(item.label), "duplicate label {}", item.label);
        }
    }

    #[test]
    fn inserts_and_details_are_present() {
        for item in items() {
            assert!(!item.insert.is_empty(), "{}", item.label);
            assert!(!item.detail.is_empty(), "{}", item.label);
            match item.kind {
                Kind::Command | Kind::Symbol => {
                    assert!(item.insert.starts_with(item.label), "{}", item.label);
                }
                Kind::Environment => {
                    assert!(item.insert.starts_with("\\begin{"), "{}", item.label);
                    assert!(item.insert.contains(item.label), "{}", item.label);
                    assert!(item.insert.contains("\\end{"), "{}", item.label);
                }
            }
        }
        for symbol in items().iter().filter(|i| i.kind == Kind::Symbol) {
            assert_eq!(symbol.detail.chars().count(), 1, "{}", symbol.label);
        }
    }

    #[test]
    fn prefix_beats_scattered() {
        let all = matches("al", true, items().len());
        let alpha = position(&all, "\\alpha");
        let nabla = position(&all, "\\nabla");
        assert_eq!(all[0].label, "\\alpha");
        assert!(alpha < nabla);
    }

    #[test]
    fn math_context_promotes_symbols() {
        let math = matches("s", true, items().len());
        let prose = matches("s", false, items().len());
        assert_eq!(math[0].kind, Kind::Symbol);
        assert_eq!(prose[0].label, "\\section");
        assert!(position(&math, "\\sum") < position(&math, "\\section"));
        assert!(position(&prose, "\\section") < position(&prose, "\\sum"));
    }

    #[test]
    fn comments_never_offer_anything() {
        assert!(in_math("$x"));
        assert!(!in_math("$x$"));
        assert!(in_math("$$x"));
        assert!(!in_math("$$x$$"));
        assert!(!in_math("\\$x"));
        assert!(in_math("50\\% $x"));
        assert!(!in_math("% $x"));
        assert!(!in_math("$x % y$"));
        assert!(!in_math("text % comment"));
    }

    #[test]
    fn bare_backslash_is_silence() {
        assert!(matches("\\", false, 10).is_empty());
        assert!(matches("\\\\", false, 10).is_empty());
    }

    #[test]
    fn matching_ignores_case() {
        assert_eq!(labels("SEC", false, 5)[0], "\\section");
        assert_eq!(labels("Alpha", true, 1)[0], "\\alpha");
        assert_eq!(labels("beg", false, 1)[0], "\\begin");
    }

    #[test]
    fn subsequence_matches_across_a_name() {
        let all = labels("am", false, items().len());
        assert!(all.contains(&"\\lambda"));
        let all = labels("nbl", true, items().len());
        assert!(all.contains(&"\\nabla"));
    }

    #[test]
    fn begin_opens_environment_names() {
        let envs = matches("\\begin{eq", false, 10);
        assert!(!envs.is_empty());
        assert!(envs.iter().all(|item| item.kind == Kind::Environment));
        assert_eq!(envs[0].label, "equation");
        assert_eq!(labels("begin{tab", false, 1)[0], "table");
        assert_eq!(labels("begin{tabu", false, 1)[0], "tabular");
    }

    #[test]
    fn limit_is_respected() {
        assert_eq!(matches("", false, 5).len(), 5);
        assert_eq!(matches("a", false, 3).len(), 3);
        assert!(matches("", false, 0).is_empty());
        assert!(matches("a", false, 1000).len() > 3);
    }

    #[test]
    fn empty_query_keeps_table_order() {
        let head: Vec<_> = items().iter().take(4).map(|item| item.label).collect();
        let shown = labels("", false, 4);
        assert_eq!(shown, head);
    }
}
