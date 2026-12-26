//! What the preview's caret can do in code blocks.
use mdcore::edit::Change;
use mdcore::flow::Point;
use mdcore::listing::{Listing, is_code};

use super::preview_editing::points;
use super::*;
use crate::viewer::Caret;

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

    /// Selects all of the code. Returns false if it is already selected.
    pub(super) fn select_code(&self) -> bool {
        let selected = self.with_code(|code, from, to| {
            let (first, last) = (Point { block: code.blocks().start, offset: 0 }, code.end());
            (first, last, (from, to) == (first, last))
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
            cmd::CODE_BLOCK => self.edit_code(|code, from, _| code.unwrap(from)),
            cmd::TABLE => self.insert_after_code(&blocks::new_table(self.eol()), blocks::TABLE_TITLE),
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
