//! What the preview's caret can do in code blocks.
use mdcore::code::{LANGUAGES, SHORT_NAMES, language_name};
use mdcore::edit::Change;
use mdcore::flow::Point;
use mdcore::listing::{Listing, is_code};

use super::preview_editing::points;
use super::*;
use crate::picker::{self, List, Picked};
use crate::viewer::{BAR_LANGUAGE, Caret};

impl App {
    /// Whether the caret is in a code block of the preview.
    pub(super) fn in_code(&self) -> bool {
        self.in_preview() && self.viewer.caret().is_some_and(|caret| self.is_code_at(caret.block))
    }

    fn is_code_at(&self, block: usize) -> bool {
        self.viewer.document().blocks.get(block).is_some_and(is_code)
    }

    /// Runs `read` on the listing with the caret, and both ends of the selection in order.
    fn with_code<R>(&self, read: impl FnOnce(&Listing, Point, Point) -> R) -> Option<R> {
        self.wait_for_preview();
        let caret = self.viewer.caret()?;
        let doc = self.viewer.document();
        let (from, to) = points(caret);
        self.sci.with_text(|source| {
            let listing = Listing::new(source, &doc.blocks, caret.block, self.eol())?;
            Some(read(&listing, from, to))
        })
    }

    pub(super) fn edit_code(&self, change: impl FnOnce(&Listing, Point, Point) -> Change) {
        if let Some(change) = self.with_code(change) {
            self.edit(change);
        }
    }

    /// Backspace, or Delete if `forward`, without a selection. Code never runs into the text around it.
    pub(super) fn erase_code(&self, caret: Caret, other: Option<usize>, forward: bool) {
        let at = Point { block: caret.block, offset: caret.caret };
        if let Some(offset) = other {
            return self.edit_code(|code, _, _| code.replace(at, Point { offset, ..at }, ""));
        }
        let doc = self.viewer.document();
        let change = self.with_code(|code, _, _| {
            if !forward && code.text().is_empty() {
                return Some(code.remove());
            }
            // Long code is shown in parts, with a line break between two of them.
            let beside = if forward { at.block + 1 } else { at.block.checked_sub(1)? };
            if !code.blocks().contains(&beside) {
                return None;
            }
            let len = mdcore::model::runs(&doc.blocks[beside]).first()?.len();
            Some(code.replace(at, Point { block: beside, offset: if forward { 0 } else { len } }, ""))
        });
        if let Some(change) = change.flatten() {
            self.edit(change);
        }
    }

    pub(super) fn indent_in_preview(&self, inward: bool) {
        let width = code_indent(&self.settings.borrow()).max(1) as usize;
        self.edit_code(|code, from, to| code.indent(from, to, width, inward));
    }

    /// Goes to a new paragraph below the code.
    pub(super) fn leave_code(&self) {
        self.edit_code(|code, _, _| code.leave());
    }

    /// Selects all of the code. Returns false if it is already selected, which code without a letter
    /// never is: the next letter would take the place of the whole document.
    pub(super) fn select_code(&self) -> bool {
        let selected = self.with_code(|code, from, to| {
            let (first, last) = (Point { block: code.blocks().start, offset: 0 }, code.end());
            (first, last, (from, to) == (first, last) && from != to)
        });
        let Some((first, last, false)) = selected else { return false };
        let caret =
            Caret { from: first.block, block: last.block, row: 0, column: 0, anchor: first.offset, caret: last.offset };
        self.go_to(caret, false);
        true
    }

    /// Runs a command for the code with the caret. Returns false for commands that have nothing to
    /// do with it.
    pub(super) fn code_command(&self, command: u16) -> bool {
        match command {
            cmd::CODE_LANGUAGE => self.choose_language(),
            cmd::CODE_COPY => {
                if let Some(text) = self.with_code(|code, _, _| code.text()) {
                    clipboard::copy(self.hwnd, &text);
                    self.notify("Copied the code");
                }
            }
            cmd::CODE_BLOCK => self.edit_code(|code, from, _| code.unwrap(from)),
            cmd::TABLE => self.insert_after_code(&self.new_table(), blocks::TABLE_TITLE),
            cmd::RULE => {
                let (text, select) = self.new_rule();
                self.insert_after_code(&text, select);
            }
            // These are about text.
            cmd::BOLD | cmd::ITALIC | cmd::STRIKE | cmd::CODE | cmd::LINK | cmd::IMAGE | cmd::BULLETS | cmd::NUMBERS
            | cmd::TASKS | cmd::QUOTE | cmd::FOOTNOTE | cmd::DUPLICATE | cmd::MOVE_UP | cmd::MOVE_DOWN => {}
            other if (cmd::HEADING..=cmd::HEADING + 6).contains(&other) => {}
            other if (cmd::ALERT..cmd::ALERT + ALERTS.len() as u16).contains(&other) => {}
            _ => return false,
        }
        true
    }

    /// A button of the bar above the code was pressed.
    pub(super) fn code_button(&self, button: usize) {
        self.command(if button == BAR_LANGUAGE { cmd::CODE_LANGUAGE } else { cmd::CODE_COPY });
    }

    /// Shows the list of languages.
    fn choose_language(&self) {
        let Some(tag) = self.with_code(|code, _, _| code.language().to_string()) else { return };
        let mut tags = vec![String::new()];
        let mut names = vec!["Plain text".to_string()];
        let mut words = names.clone();
        let known = language_name(&tag);
        if known.is_none() && !tag.is_empty() {
            tags.push(tag.clone());
            names.push(tag.clone());
            words.push(tag.clone());
        }
        for (name, tag) in LANGUAGES {
            let short = SHORT_NAMES.iter().filter(|short| short.1 == tag).map(|short| short.0);
            words.push([name, tag].into_iter().chain(short).collect::<Vec<_>>().join(" "));
            tags.push(tag.to_string());
            names.push(name.to_string());
        }
        let chosen = match known {
            Some(name) => names.iter().position(|other| other == name),
            None => tags.iter().position(|other| *other == tag),
        };
        let place = self.viewer.button_place(BAR_LANGUAGE).or_else(|| {
            // The bar can be out of view, but the command still works.
            let mut place = self.viewer.caret_place()?;
            unsafe {
                MapWindowPoints(Some(self.viewer.hwnd), None, std::slice::from_raw_parts_mut((&raw mut place).cast(), 2));
            }
            Some(place)
        });
        let (icons, fonts) = (Vec::new(), Vec::new());
        let title = "languages".into();
        let typed = Some(("Search, or type another name", "Use"));
        let list = List { title, names, icons, fonts, sample: "", words, typed, can_search: true };
        let picked = picker::pick(self.viewer.hwnd, place.unwrap_or_default(), &self.menu_look(), &list, chosen);
        self.focus_document();
        let tag = match picked {
            Ok(Some(Picked::Item(index))) if Some(index) != chosen => tags[index].clone(),
            Ok(Some(Picked::Typed(name))) => name,
            Ok(_) => return,
            Err(error) => return self.notify(&format!("Can't show the languages: {error}")),
        };
        let caret = self.sci_caret().1;
        self.edit_code(|code, _, _| code.set_language(&tag, caret));
    }

    fn insert_after_code(&self, block: &str, select: std::ops::Range<usize>) {
        if self.with_code(|code, _, _| code.is_closed()) == Some(true) {
            return self.insert_after_text(block, select);
        }
        // What comes below would be code too.
        self.as_one_step(|| {
            self.leave_code();
            self.insert_after_text(block, select);
        });
    }
}
