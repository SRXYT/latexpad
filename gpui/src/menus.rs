//! The menu bar, as data.
//!
//! Every item names a palette command id rather than carrying its own logic:
//! a menu entry and a palette entry are the same action reached two ways, and
//! two copies of the action would drift. `tests::every_item_names_a_real_command`
//! enforces that, so a menu item cannot point at an action the app does not have.
//!
//! Rendering lives in the view; this module only decides what the menus say.

/// One row in a menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// What the row shows.
    pub label: &'static str,
    /// The palette command to run. Empty for a separator.
    pub command: &'static str,
    /// The shortcut the row advertises, or empty when it has none.
    pub keys: &'static str,
}

impl Item {
    /// A separator: menus are easier to scan in groups, and a group boundary is
    /// not an action.
    pub const fn separator() -> Item {
        Item {
            label: "",
            command: "",
            keys: "",
        }
    }

    pub fn is_separator(&self) -> bool {
        self.command.is_empty()
    }
}

/// One top-level menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<Item>,
}

/// The whole menu bar, in order.
///
/// The grouping follows what a LaTeX author reaches for: the document actions,
/// then the editing verbs, then the things that insert boilerplate, then the
/// view controls. Anything that is a preference lives in the app and not here.
pub fn menus() -> Vec<Menu> {
    vec![
        Menu {
            title: "File",
            items: vec![
                Item {
                    label: "New Document",
                    command: "doc.new",
                    keys: "Ctrl+N",
                },
                Item {
                    label: "Open Project…",
                    command: "project.open",
                    keys: "Ctrl+O",
                },
                Item::separator(),
                Item {
                    label: "Save",
                    command: "save",
                    keys: "Ctrl+S",
                },
                Item {
                    label: "Save As…",
                    command: "save.as",
                    keys: "Ctrl+Shift+S",
                },
                Item {
                    label: "Revert to Saved",
                    command: "doc.reload",
                    keys: "",
                },
                Item::separator(),
                Item {
                    label: "Compile",
                    command: "compile",
                    keys: "Ctrl+Enter",
                },
                Item {
                    label: "Export PDF",
                    command: "pdf.export",
                    keys: "",
                },
                Item {
                    label: "Export project as .zip…",
                    command: "project.export_zip",
                    keys: "",
                },
                Item {
                    label: "Print…",
                    command: "pdf.print",
                    keys: "",
                },
                Item::separator(),
                Item {
                    label: "Project Settings…",
                    command: "project.settings",
                    keys: "",
                },
                Item {
                    label: "Settings",
                    command: "settings.open",
                    keys: "Ctrl+,",
                },
                Item {
                    label: "Quit",
                    command: "win.quit",
                    keys: "Ctrl+Q",
                },
            ],
        },
        Menu {
            title: "Edit",
            items: vec![
                Item {
                    label: "Undo",
                    command: "edit.undo",
                    keys: "Ctrl+Z",
                },
                Item {
                    label: "Redo",
                    command: "edit.redo",
                    keys: "Ctrl+Shift+Z",
                },
                Item::separator(),
                Item {
                    label: "Find in Document",
                    command: "find.document",
                    keys: "Ctrl+F",
                },
                Item {
                    label: "Find in Project",
                    command: "search.project",
                    keys: "Ctrl+Shift+F",
                },
                Item {
                    label: "Go to Line…",
                    command: "goto.line",
                    keys: "Ctrl+G",
                },
            ],
        },
        Menu {
            title: "Insert",
            items: vec![
                Item {
                    label: "Bold",
                    command: "format.bold",
                    keys: "Ctrl+Shift+B",
                },
                Item {
                    label: "Italic",
                    command: "format.italic",
                    keys: "Ctrl+Shift+I",
                },
                Item::separator(),
                Item {
                    label: "Bulleted List",
                    command: "list.bullet",
                    keys: "",
                },
                Item {
                    label: "Numbered List",
                    command: "list.numbered",
                    keys: "",
                },
                Item::separator(),
                Item {
                    label: "Figure…",
                    command: "insert.figure",
                    keys: "",
                },
                Item {
                    label: "Table…",
                    command: "insert.table",
                    keys: "",
                },
                Item {
                    label: "Citation…",
                    command: "insert.citation",
                    keys: "",
                },
                Item {
                    label: "Symbol…",
                    command: "insert.symbol",
                    keys: "",
                },
            ],
        },
        Menu {
            title: "View",
            items: vec![
                Item {
                    label: "Toggle Sidebar",
                    command: "sidebar.toggle",
                    keys: "Ctrl+B",
                },
                Item {
                    label: "Fold All",
                    command: "fold.all",
                    keys: "",
                },
                Item {
                    label: "Unfold All",
                    command: "fold.none",
                    keys: "",
                },
                Item {
                    label: "Sidebar on the Other Side",
                    command: "view.sidebar_side",
                    keys: "",
                },
                Item {
                    label: "Preview on the Other Side",
                    command: "view.preview_side",
                    keys: "",
                },
                Item {
                    label: "Word Count…",
                    command: "word.count",
                    keys: "",
                },
                Item {
                    label: "Split Editor",
                    command: "editor.split",
                    keys: "",
                },
                Item::separator(),
                Item {
                    label: "Zoom In",
                    command: "zoom.in",
                    keys: "Ctrl++",
                },
                Item {
                    label: "Zoom Out",
                    command: "zoom.out",
                    keys: "Ctrl+-",
                },
                Item::separator(),
                Item {
                    label: "Jump to Page Location",
                    command: "synctex.locate",
                    keys: "Ctrl+L",
                },
                Item {
                    label: "Find in PDF",
                    command: "find.pdf",
                    keys: "",
                },
                Item {
                    label: "Next Theme",
                    command: "theme.next",
                    keys: "Ctrl+T",
                },
            ],
        },
    ]
}

/// Shortcuts worth knowing, for a Help panel: (keys, what it does).
///
/// Kept next to the menus because a shortcut list that disagrees with the menu
/// labels is worse than no list at all.
#[allow(dead_code)] // the Help panel reads this; it is not built yet
pub fn shortcuts() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for menu in menus() {
        for item in menu.items {
            if !item.keys.is_empty() {
                out.push((item.keys, item.label));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette;

    #[test]
    fn every_item_names_a_real_command() {
        let known: Vec<&str> = palette::commands()
            .iter()
            .map(|command| command.id)
            .collect();
        for menu in menus() {
            for item in menu.items {
                if item.is_separator() {
                    continue;
                }
                assert!(
                    known.contains(&item.command),
                    "menu {:?} item {:?} names unknown command {:?}",
                    menu.title,
                    item.label,
                    item.command
                );
            }
        }
    }

    #[test]
    fn separators_carry_no_label_or_keys() {
        let separator = Item::separator();
        assert!(separator.is_separator());
        assert!(separator.label.is_empty());
        assert!(separator.keys.is_empty());
    }

    #[test]
    fn no_menu_starts_or_ends_with_a_separator() {
        for menu in menus() {
            assert!(!menu.items.is_empty(), "menu {} is empty", menu.title);
            assert!(
                !menu.items.first().unwrap().is_separator(),
                "menu {} starts with a separator",
                menu.title
            );
            assert!(
                !menu.items.last().unwrap().is_separator(),
                "menu {} ends with a separator",
                menu.title
            );
        }
    }

    #[test]
    fn no_two_separators_in_a_row() {
        for menu in menus() {
            let mut previous_was_separator = false;
            for item in &menu.items {
                if item.is_separator() {
                    assert!(
                        !previous_was_separator,
                        "menu {} has a doubled separator",
                        menu.title
                    );
                }
                previous_was_separator = item.is_separator();
            }
        }
    }

    #[test]
    fn shortcuts_are_listed_in_menu_order_and_never_blank() {
        let list = shortcuts();
        assert!(
            list.len() > 12,
            "expected a useful shortcut list, got {}",
            list.len()
        );
        assert!(list
            .iter()
            .all(|(keys, label)| !keys.is_empty() && !label.is_empty()));
        assert_eq!(list.first().map(|(keys, _)| *keys), Some("Ctrl+N"));
    }

    #[test]
    fn every_menu_has_a_title() {
        for menu in menus() {
            assert!(!menu.title.is_empty());
            assert!(menu.title.chars().count() < 12, "menu titles stay short");
        }
    }
}
