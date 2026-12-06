//! The command palette: what it can run, and how a query ranks it.
//!
//! The palette is one box for every action the app has. `commands()` is a
//! static table in the order the empty box shows (most-used first), and
//! `rank()` scores that table against what has been typed.
//!
//! Ranking is pure — no window, no theme, no editor state — so the behaviour
//! that matters, which row comes first, is tested without opening the app.
//! The view only draws the rows `rank()` returns and moves a cursor through
//! them.

// The view that draws the palette lands with the menu lane; until `main.rs`
// calls in, every public item here reads as dead code to the binary target.
#![allow(dead_code)]

#[derive(Clone, Copy, Debug)]
pub struct Command {
    /// Stable id, so the view can dispatch without matching on display text.
    pub id: &'static str,
    /// What the row shows.
    pub title: &'static str,
    /// The shortcut column, e.g. "Ctrl+Enter".
    pub keys: &'static str,
}

/// How many rows an empty palette shows: the actions people reach for first,
/// without scrolling.
const EMPTY_LIMIT: usize = 12;

/// Every command the palette offers, in table order.
///
/// The first entries are the app's most-used actions and are what an empty box
/// shows, so this order is the product decision; `rank()` only breaks ties with
/// it. The table is static so a command id cannot drift at runtime, and the
/// theme rows at the end mirror `theme::THEMES` one for one: a palette that
/// lists themes by name should list every theme by name.
pub fn commands() -> &'static [Command] {
    static COMMANDS: &[Command] = &[
        // File actions first: an empty palette should look like the menu
        // people open it from.
        Command {
            id: "compile",
            title: "Compile",
            keys: "Ctrl+Enter",
        },
        Command {
            id: "save",
            title: "Save",
            keys: "Ctrl+S",
        },
        Command {
            id: "project.open",
            title: "Open folder…",
            keys: "Ctrl+O",
        },
        Command {
            id: "search.project",
            title: "Search project",
            keys: "Ctrl+Shift+F",
        },
        Command {
            id: "goto.line",
            title: "Go to line…",
            keys: "Ctrl+G",
        },
        Command {
            id: "sidebar.toggle",
            title: "Toggle sidebar",
            keys: "Ctrl+B",
        },
        Command {
            id: "theme.next",
            title: "Next theme",
            keys: "Ctrl+T",
        },
        Command {
            id: "theme.pick",
            title: "Theme…",
            keys: "",
        },
        Command {
            id: "doc.open",
            title: "Open file…",
            keys: "",
        },
        Command {
            id: "doc.new",
            title: "New file",
            keys: "",
        },
        Command {
            id: "doc.save_as",
            title: "Save PDF as…",
            keys: "",
        },
        Command {
            id: "settings.open",
            title: "Settings…",
            keys: "",
        },
        Command {
            id: "save.as",
            title: "Save As…",
            keys: "Ctrl+Shift+S",
        },
        Command {
            id: "pdf.export",
            title: "Export PDF",
            keys: "",
        },
        Command {
            id: "project.export_zip",
            title: "Export project as .zip…",
            keys: "",
        },
        Command {
            id: "doc.reload",
            title: "Reload document",
            keys: "",
        },
        Command {
            id: "find.document",
            title: "Find in document",
            keys: "Ctrl+F",
        },
        Command {
            id: "find.pdf",
            title: "Find in PDF",
            keys: "Ctrl+F",
        },
        Command {
            id: "synctex.locate",
            title: "Locate in PDF",
            keys: "Ctrl+L",
        },
        Command {
            id: "editor.split",
            title: "Split editor",
            keys: "Ctrl+Shift+E",
        },
        Command {
            id: "zoom.in",
            title: "Zoom in",
            keys: "Ctrl++",
        },
        Command {
            id: "zoom.out",
            title: "Zoom out",
            keys: "Ctrl+-",
        },
        Command {
            id: "zoom.fit_width",
            title: "Fit to width",
            keys: "Ctrl+0",
        },
        Command {
            id: "zoom.fit_height",
            title: "Fit to height",
            keys: "Ctrl+9",
        },
        Command {
            id: "edit.undo",
            title: "Undo",
            keys: "Ctrl+Z",
        },
        Command {
            id: "edit.redo",
            title: "Redo",
            keys: "Ctrl+Shift+Z",
        },
        Command {
            id: "edit.comment",
            title: "Toggle comment",
            keys: "Ctrl+/",
        },
        Command {
            id: "format.bold",
            title: "Bold",
            keys: "Ctrl+Shift+B",
        },
        Command {
            id: "format.italic",
            title: "Italic",
            keys: "Ctrl+Shift+I",
        },
        Command {
            id: "list.bullet",
            title: "Bullet list",
            keys: "",
        },
        Command {
            id: "list.numbered",
            title: "Numbered list",
            keys: "",
        },
        Command {
            id: "insert.figure",
            title: "Insert figure…",
            keys: "",
        },
        Command {
            id: "insert.citation",
            title: "Insert citation…",
            keys: "",
        },
        Command {
            id: "insert.symbol",
            title: "Insert symbol…",
            keys: "",
        },
        Command {
            id: "insert.table",
            title: "Insert table…",
            keys: "",
        },
        Command {
            id: "project.new_folder",
            title: "New folder",
            keys: "",
        },
        Command {
            id: "doc.word_count",
            title: "Word count",
            keys: "",
        },
        Command {
            id: "fold.all",
            title: "Fold All",
            keys: "",
        },
        Command {
            id: "fold.none",
            title: "Unfold All",
            keys: "",
        },
        Command {
            id: "project.settings",
            title: "Project Settings…",
            keys: "",
        },
        Command {
            id: "view.sidebar_side",
            title: "Move Sidebar to the Other Side",
            keys: "",
        },
        Command {
            id: "view.preview_side",
            title: "Move Preview to the Other Side",
            keys: "",
        },
        Command {
            id: "word.count",
            title: "Word Count…",
            keys: "",
        },
        Command {
            id: "autosave.toggle",
            title: "Toggle Autosave",
            keys: "",
        },
        Command {
            id: "doc.history",
            title: "Version history",
            keys: "",
        },
        Command {
            id: "pdf.print",
            title: "Print",
            keys: "",
        },
        Command {
            id: "win.quit",
            title: "Quit",
            keys: "Ctrl+Q",
        },
        // One row per palette, so "dracula" or "solarized" is a query away.
        Command {
            id: "theme.use.default-dark",
            title: "Theme: Dark",
            keys: "",
        },
        Command {
            id: "theme.use.default-light",
            title: "Theme: Light",
            keys: "",
        },
        Command {
            id: "theme.use.one-dark",
            title: "Theme: One Dark",
            keys: "",
        },
        Command {
            id: "theme.use.dracula",
            title: "Theme: Dracula",
            keys: "",
        },
        Command {
            id: "theme.use.nord",
            title: "Theme: Nord",
            keys: "",
        },
        Command {
            id: "theme.use.gruvbox-dark",
            title: "Theme: Gruvbox Dark",
            keys: "",
        },
        Command {
            id: "theme.use.tokyo-night",
            title: "Theme: Tokyo Night",
            keys: "",
        },
        Command {
            id: "theme.use.catppuccin-mocha",
            title: "Theme: Catppuccin Mocha",
            keys: "",
        },
        Command {
            id: "theme.use.solarized-light",
            title: "Theme: Solarized Light",
            keys: "",
        },
        Command {
            id: "theme.use.solarized-dark",
            title: "Theme: Solarized Dark",
            keys: "",
        },
        Command {
            id: "theme.use.github-light",
            title: "Theme: GitHub Light",
            keys: "",
        },
        Command {
            id: "theme.use.monokai",
            title: "Theme: Monokai",
            keys: "",
        },
        Command {
            id: "theme.use.rose-pine",
            title: "Theme: Rosé Pine",
            keys: "",
        },
        Command {
            id: "theme.use.synthwave-84",
            title: "Theme: Synthwave '84",
            keys: "",
        },
        Command {
            id: "theme.use.cyberpunk",
            title: "Theme: Cyberpunk",
            keys: "",
        },
        Command {
            id: "theme.use.gruvbox-light",
            title: "Theme: Gruvbox Light",
            keys: "",
        },
    ];
    COMMANDS
}

/// Indices into `commands()` that match `query`, best first.
///
/// Matching is a case-insensitive subsequence of the title. Tiers, best first:
/// exact prefix, word-start match, contiguous run, scattered letters. A
/// word-start match outranks a contiguous run because typing initials (`ts` →
/// Toggle sidebar) is how people address long menu titles, while a contiguous
/// run is a spelling; both outrank scattered hits, which are the loosest
/// evidence of intent. Ties stay in table order, so a query always produces
/// the same list.
///
/// An empty or whitespace-only query returns the first `EMPTY_LIMIT` indices
/// in table order — the actions the app is most used for.
pub fn rank(query: &str, commands: &[Command]) -> Vec<usize> {
    let query = query.trim();
    if query.is_empty() {
        return (0..commands.len().min(EMPTY_LIMIT)).collect();
    }

    let mut hits: Vec<(u8, usize)> = commands
        .iter()
        .enumerate()
        .filter_map(|(index, command)| tier(query, command.title).map(|tier| (tier, index)))
        .collect();
    // `index` is part of the key, so equal tiers never depend on sort stability.
    hits.sort_unstable_by_key(|&(tier, index)| (tier, index));
    hits.into_iter().map(|(_, index)| index).collect()
}

/// Case-insensitive for ASCII and exact for everything else, which keeps
/// `Rosé` typable without allocating a folded copy of every title.
fn same(left: char, right: char) -> bool {
    left.eq_ignore_ascii_case(&right)
}

/// The best tier at which `query` matches `title`, or `None`.
///
/// Prefix, word-start and scattered matching are all decided in one pass over
/// the title; the contiguous check runs only when the cheaper tiers have
/// already failed. Nothing here allocates.
fn tier(query: &str, title: &str) -> Option<u8> {
    let mut prefix = query.chars();
    let mut prefix_ok = true;
    let mut word = query.chars();
    let mut next_word = word.next();
    let mut scattered = query.chars();
    let mut next_scattered = scattered.next();
    let mut previous: Option<char> = None;

    for (position, ch) in title.chars().enumerate() {
        if prefix_ok {
            match prefix.next() {
                Some(wanted) if same(ch, wanted) => {}
                // A mismatch ends the prefix; a `None` means the whole query
                // already matched and the title may simply continue.
                Some(_) => prefix_ok = false,
                None => {}
            }
        }

        if let Some(wanted) = next_scattered {
            if same(ch, wanted) {
                next_scattered = scattered.next();
            }
        }

        if let Some(wanted) = next_word {
            let at_word_start = position == 0 || previous.is_some_and(|p| !p.is_alphanumeric());
            if at_word_start && wanted.is_alphanumeric() && same(ch, wanted) {
                next_word = word.next();
            }
        }

        previous = Some(ch);
    }

    // The query can be longer than the title, in which case its iterator has
    // not been exhausted even though every title character was consumed.
    if prefix_ok && prefix.next().is_none() {
        return Some(0);
    }
    if next_word.is_none() {
        return Some(1);
    }
    if has_run(query, title) {
        return Some(2);
    }
    if next_scattered.is_none() {
        return Some(3);
    }
    None
}

/// Whether `query` occurs as one unbroken run anywhere in `title`.
fn has_run(query: &str, title: &str) -> bool {
    title.char_indices().any(|(start, _)| {
        let mut rest = title[start..].chars();
        query
            .chars()
            .all(|wanted| rest.next().is_some_and(|ch| same(ch, wanted)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(query: &str) -> Vec<&'static str> {
        let table = commands();
        rank(query, table)
            .into_iter()
            .map(|index| table[index].id)
            .collect()
    }

    #[test]
    fn cmp_finds_compile_first() {
        assert_eq!(ids("cmp").first(), Some(&"compile"));
        // Matching is case-insensitive.
        assert_eq!(ids("CMP").first(), Some(&"compile"));
    }

    #[test]
    fn sv_finds_save() {
        assert_eq!(ids("sv").first(), Some(&"save"));
    }

    const TIERS: &[Command] = &[
        // "ts" is scattered: t in "Cut" is not a word start, s is.
        Command {
            id: "scattered",
            title: "Cut selection",
            keys: "",
        },
        // "ts" is a contiguous run, but t is mid-word.
        Command {
            id: "contiguous",
            title: "Robots",
            keys: "",
        },
        // Both letters start words, so this outranks the spelling and the scatter.
        Command {
            id: "word-start",
            title: "Toggle sidebar",
            keys: "",
        },
    ];

    #[test]
    fn word_starts_beat_contiguous_and_scattered() {
        assert_eq!(rank("ts", TIERS), vec![2, 1, 0]);
    }

    #[test]
    fn prefix_beats_word_starts() {
        const PREFIX: &[Command] = &[
            Command {
                id: "word-start",
                title: "Select all",
                keys: "",
            },
            Command {
                id: "prefix",
                title: "Satin",
                keys: "",
            },
        ];
        // Table order would put "Select all" first; the prefix tier overrides it.
        assert_eq!(rank("sa", PREFIX), vec![1, 0]);
    }

    #[test]
    fn empty_query_returns_the_first_twelve_in_table_order() {
        let table = commands();
        assert!(table.len() >= EMPTY_LIMIT);
        let expected: Vec<usize> = (0..EMPTY_LIMIT).collect();
        assert_eq!(rank("", table), expected);
        assert_eq!(rank("   \t", table), expected);
    }

    #[test]
    fn ties_stay_in_table_order() {
        const SAME: &[Command] = &[
            Command {
                id: "a",
                title: "Open",
                keys: "",
            },
            Command {
                id: "b",
                title: "Open",
                keys: "",
            },
            Command {
                id: "c",
                title: "Open",
                keys: "",
            },
        ];
        assert_eq!(rank("op", SAME), vec![0, 1, 2]);
    }

    #[test]
    fn non_matching_query_returns_nothing() {
        assert!(rank("zzzz", commands()).is_empty());
    }

    #[test]
    fn every_id_and_title_is_present_and_unique() {
        let table = commands();
        assert!(table.len() >= 24);
        for (index, command) in table.iter().enumerate() {
            assert!(!command.id.is_empty(), "command {index} has no id");
            assert!(!command.title.is_empty(), "{} has no title", command.id);
            for earlier in &table[..index] {
                assert_ne!(command.id, earlier.id, "duplicate id {}", command.id);
            }
        }
    }
}
