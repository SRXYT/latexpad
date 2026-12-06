//! A small table builder: a spec in, compilable LaTeX out.
//!
//! Ported from the webview's `ui/tablewizard.ts` so the two frontends produce
//! the *same* text for the same choices — an author switching frontends should
//! not get a different table. The rules are the ones that file documents:
//! booktabs when a rule is asked for, a single `\hline` when none is, and the
//! caption/label only inside a float, where they are legal.

/// What the wizard lets a user choose. Counts are clamped by `count`.
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    pub rows: i32,
    pub cols: i32,
    /// One character per column: `l`, `c` or `r`. Short strings cycle, anything
    /// else is dropped.
    pub align: String,
    pub top_rule: bool,
    pub header_rule: bool,
    pub bottom_rule: bool,
    pub caption: String,
    pub label: String,
    /// Wrap in a `table` float with `\centering`, caption and label.
    pub float: bool,
}

impl Default for TableSpec {
    fn default() -> Self {
        TableSpec {
            rows: 3,
            cols: 3,
            align: String::new(),
            top_rule: true,
            header_rule: true,
            bottom_rule: true,
            caption: String::new(),
            label: String::new(),
            float: true,
        }
    }
}

/// Rows and columns the dialog offers. Twenty columns is already wider than a
/// page; the limits exist so a held arrow key cannot ask for a thousand.
pub const MIN_COUNT: i32 = 1;
pub const MAX_COUNT: i32 = 20;

/// Keep a count inside the range the wizard offers.
pub fn count(value: i32) -> usize {
    value.clamp(MIN_COUNT, MAX_COUNT) as usize
}

/// Pad or trim `align` to exactly `cols` characters, cycling the given pattern
/// ("lcr" for four columns becomes "lcrl"). Empty means left-aligned.
pub fn normalize_align(align: &str, cols: usize) -> String {
    let chars: Vec<char> = align
        .chars()
        .filter(|character| matches!(character, 'l' | 'c' | 'r'))
        .collect();
    if chars.is_empty() {
        return "l".repeat(cols);
    }
    (0..cols).map(|index| chars[index % chars.len()]).collect()
}

/// Escape the characters that would otherwise be LaTeX syntax or open maths
/// mode. One pass, so the braces the caption needs are not escaped again.
pub fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\textbackslash{}"),
            '&' => out.push_str("\\&"),
            '%' => out.push_str("\\%"),
            '$' => out.push_str("\\$"),
            '#' => out.push_str("\\#"),
            '_' => out.push_str("\\_"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            other => out.push(other),
        }
    }
    out
}

/// Labels are keys, not prose: drop what would break `\label`/`\ref`.
pub fn sanitize_label(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            !matches!(
                character,
                '{' | '}' | '\\' | '%' | '#' | '$' | '~' | '^' | '&'
            ) && !character.is_whitespace()
        })
        .collect()
}

/// Header letters: A, B, C … matching the webview.
fn column_letter(index: usize) -> char {
    char::from_u32('A' as u32 + index as u32).unwrap_or('A')
}

/// Build the LaTeX for `spec`.
pub fn table_latex(spec: &TableSpec) -> String {
    let cols = count(spec.cols);
    let rows = count(spec.rows);
    let align = normalize_align(&spec.align, cols);
    let booktabs = spec.top_rule || spec.header_rule || spec.bottom_rule;

    let base = if spec.float { "  " } else { "" };
    let inner = format!("{base}  ");
    let mut lines: Vec<String> = Vec::new();

    if spec.float {
        lines.push("\\begin{table}[h]".to_string());
        lines.push("  \\centering".to_string());
    }
    lines.push(format!("{base}\\begin{{tabular}}{{{align}}}"));

    if spec.top_rule {
        lines.push(format!("{inner}\\toprule"));
    }
    let header: Vec<String> = (0..cols)
        .map(|index| column_letter(index).to_string())
        .collect();
    lines.push(format!("{inner}{} \\\\", header.join(" & ")));

    if spec.header_rule {
        lines.push(format!("{inner}\\midrule"));
    } else if !booktabs {
        lines.push(format!("{inner}\\hline"));
    }

    let mut cell = 1;
    for _ in 0..rows {
        let values: Vec<String> = (0..cols)
            .map(|_| {
                let value = cell.to_string();
                cell += 1;
                value
            })
            .collect();
        lines.push(format!("{inner}{} \\\\", values.join(" & ")));
    }

    if spec.bottom_rule {
        lines.push(format!("{inner}\\bottomrule"));
    }
    lines.push(format!("{base}\\end{{tabular}}"));

    if spec.float {
        let caption: String = spec
            .caption
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let caption = escape_text(&caption);
        let label = sanitize_label(&spec.label);
        if !caption.is_empty() {
            lines.push(format!("  \\caption{{{caption}}}"));
        }
        if !label.is_empty() {
            lines.push(format!("  \\label{{{label}}}"));
        }
        lines.push("\\end{table}".to_string());
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(cols: i32, rows: i32) -> TableSpec {
        TableSpec {
            cols,
            rows,
            ..Default::default()
        }
    }

    #[test]
    fn a_three_by_three_matches_the_webview() {
        let latex = table_latex(&spec(3, 3));
        let expected = [
            "\\begin{table}[h]",
            "  \\centering",
            "  \\begin{tabular}{lll}",
            "    \\toprule",
            "    A & B & C \\\\",
            "    \\midrule",
            "    1 & 2 & 3 \\\\",
            "    4 & 5 & 6 \\\\",
            "    7 & 8 & 9 \\\\",
            "    \\bottomrule",
            "  \\end{tabular}",
            "\\end{table}",
        ]
        .join("\n");
        assert_eq!(latex, expected);
    }

    #[test]
    fn counts_are_clamped_both_ways() {
        assert_eq!(count(0), 1);
        assert_eq!(count(-4), 1);
        assert_eq!(count(999), 20);
        assert_eq!(count(4), 4);
    }

    #[test]
    fn alignment_cycles_and_trims() {
        assert_eq!(normalize_align("", 3), "lll");
        assert_eq!(normalize_align("lcr", 4), "lcrl");
        assert_eq!(normalize_align("ccc", 2), "cc");
        assert_eq!(normalize_align("xyz", 2), "ll");
        assert_eq!(normalize_align("r", 3), "rrr");
    }

    #[test]
    fn no_rules_falls_back_to_one_hline() {
        let mut table = spec(2, 1);
        table.top_rule = false;
        table.header_rule = false;
        table.bottom_rule = false;
        table.float = false;
        let latex = table_latex(&table);
        assert_eq!(
            latex,
            [
                "\\begin{tabular}{ll}",
                "  A & B \\\\",
                "  \\hline",
                "  1 & 2 \\\\",
                "\\end{tabular}"
            ]
            .join("\n")
        );
        // A float's caption is legal; a bare tabular's is not, so it is dropped.
        assert!(!latex.contains("\\caption"));
    }

    #[test]
    fn caption_and_label_only_inside_a_float() {
        let mut table = spec(1, 1);
        table.caption = "  A   caption ".to_string();
        table.label = "tab:one two{}".to_string();
        let latex = table_latex(&table);
        assert!(latex.contains("\\caption{A caption}"), "{latex}");
        assert!(latex.contains("\\label{tab:onetwo}"), "{latex}");

        table.float = false;
        let bare = table_latex(&table);
        assert!(!bare.contains("\\caption"));
        assert!(!bare.contains("\\label"));
    }

    #[test]
    fn caption_text_is_escaped_once() {
        assert_eq!(escape_text("50% & $5"), "50\\% \\& \\$5");
        assert_eq!(escape_text("a_b"), "a\\_b");
        // The braces we add are not escaped again.
        assert!(table_latex(&{
            let mut table = spec(1, 1);
            table.caption = "a&b".to_string();
            table
        })
        .contains("\\caption{a\\&b}"));
    }

    #[test]
    fn a_twenty_column_table_still_builds() {
        let latex = table_latex(&spec(40, 1));
        assert!(latex.contains("\\begin{tabular}{llllllllllllllllllll}"));
        assert!(latex.contains("A & B & C & D & E"));
    }
}
