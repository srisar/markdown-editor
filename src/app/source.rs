//! Editing source code: comments, indentation, brackets and folding.
use mdcore::{comments, indent};

use super::*;

impl App {
    fn code(&self) -> Option<&'static Language> {
        match self.kind() {
            Kind::Code(language) => Some(language),
            _ => None,
        }
    }

    pub(super) fn add_folding(&self, menu: &mut Menu) -> Result<()> {
        let enabled = self.code().is_some_and(Language::folds);
        let mut folding = Menu::new()?;
        folding.item(cmd::FOLD, "Fold this block\tCtrl+Shift+[", enabled, false);
        folding.item(cmd::UNFOLD, "Unfold this block\tCtrl+Shift+]", enabled, false);
        folding.separator();
        folding.item(cmd::FOLD_ALL, "Fold all", enabled, false);
        folding.item(cmd::UNFOLD_ALL, "Unfold all", enabled, false);
        menu.submenu(icons::FOLDING, "Folding", folding, enabled);
        Ok(())
    }

    /// Whether the document has comments that can be made of lines.
    pub(super) fn has_comments(&self) -> bool {
        self.code().is_some_and(|language| comments::marks(language, "", 0).is_some())
    }

    pub(super) fn has_brackets(&self) -> bool {
        self.code().is_some()
    }

    pub(super) fn source_command(&self, command: u16) {
        let Some(language) = self.code() else { return };
        match command {
            cmd::COMMENT if self.can_type() => self.toggle_comment(language),
            cmd::PARTNER => self.go_to_partner(),
            _ if !language.folds() => {}
            cmd::FOLD => self.fold_here(),
            cmd::UNFOLD => {
                let line = self.sci.line_at(self.sci.selection().end);
                self.sci.send(SCI_FOLDLINE, line, SC_FOLDACTION_EXPAND as isize);
            }
            cmd::FOLD_ALL => {
                self.sci.fold_all();
                self.leave_folded();
            }
            cmd::UNFOLD_ALL => {
                self.sci.unfold_all();
                self.sci.send(SCI_SCROLLCARET, 0, 0);
            }
            _ => {}
        }
    }

    // ---- Comments

    fn toggle_comment(&self, language: &Language) {
        let range = self.selected_lines();
        let text = self.sci.text_in(range.clone());
        let path = self.path.borrow();
        let end = path.as_deref().and_then(Path::extension).map(|end| end.to_string_lossy().to_lowercase());
        let end = end.as_deref().or(language.ends.first().copied()).unwrap_or_default();
        // A page can have scripts, which have marks of their own.
        let start = range.start + text.len() - text.trim_start().len();
        self.sci.colour_code_to(start + 1);
        let style = self.sci.send(SCI_GETSTYLEINDEXAT, start, 0) as u8;
        let Some(marks) = comments::marks(language, end, style) else { return };
        let Some(edits) = comments::toggle(&text, marks) else {
            self.notify("There is a comment in these lines already");
            return;
        };
        self.as_one_step(|| {
            for edit in edits.iter().rev() {
                let at = range.start + edit.at;
                self.sci.replace(at..at + edit.remove, &edit.insert);
            }
        });
        if text.trim().is_empty() && self.sci.selection().is_empty() {
            // Between the marks, to write the comment.
            let inside = match marks {
                comments::Marks::Line(mark) => mark.len(),
                comments::Marks::Around(open, _) => open.len(),
            };
            let caret = range.start + edits[0].at + inside + 1;
            self.sci.select(caret..caret);
        }
        self.sci.send(SCI_CHOOSECARETX, 0, 0);
    }

    // ---- Indentation

    /// Indents code the way the file does, or as in the settings if it doesn't tell.
    pub(super) fn set_indent(&self, kind: Kind) {
        let (tabs, width) = match kind {
            Kind::Markdown => (false, 0),
            // Tabs are kept in files that are made with them, such as tables for other programs.
            Kind::Plain => (self.sci.with_text(|text| text.contains('\t')), 0),
            Kind::Code(language) => {
                let usual = code_indent(&self.settings.borrow()).max(1) as usize;
                match self.sci.with_text(indent::of) {
                    Some(found) if found.tabs => (true, 0),
                    Some(found) => (false, found.width.unwrap_or(usual)),
                    None if language.tabs => (true, 0),
                    None => (false, usual),
                }
            }
        };
        self.sci.send(SCI_SETUSETABS, tabs as usize, 0);
        // 0 is the width of a tab.
        self.sci.send(SCI_SETINDENT, width, 0);
    }

    /// One level of indentation.
    fn indent_unit(&self) -> String {
        if self.sci.send(SCI_GETUSETABS, 0, 0) != 0 {
            return "\t".to_string();
        }
        let width = match self.sci.send(SCI_GETINDENT, 0, 0) {
            0 => self.sci.send(SCI_GETTABWIDTH, 0, 0),
            width => width,
        };
        " ".repeat(width.max(1) as usize)
    }

    /// Starts a new line at the caret, between `before` and `after` on its line.
    pub(super) fn enter_in_code(&self, caret: usize, before: &str, after: &str) {
        let Some(language) = self.code() else { return };
        let last = before.trim_end();
        let is_code = !last.is_empty() && !self.sci.is_quoted(caret - before.len() + last.len() - 1);
        let colon = language.has_colon_blocks();
        let done = indent::enter(before, after, self.eol(), &self.indent_unit(), colon, is_code);
        let to = caret + done.caret;
        self.change(caret..caret + done.skip, &done.text, to..to);
        self.sci.send(SCI_SCROLLCARET, 0, 0);
    }

    /// Writes a closing bracket. The first thing on a line goes below the start of the line that opened it.
    pub(super) fn close_block(&self, caret: usize, before: &str, bracket: char) {
        self.as_one_step(|| {
            self.change(caret..caret, bracket.encode_utf8(&mut [0; 4]), caret + 1..caret + 1);
            if self.sci.is_quoted(caret) {
                return;
            }
            let Ok(partner) = usize::try_from(self.sci.send(SCI_BRACEMATCH, caret, 0)) else { return };
            let line = self.sci.line_range(self.sci.line_at(partner));
            let opened = self.sci.text_in(line);
            let indent = &opened[..opened.len() - opened.trim_start_matches([' ', '\t']).len()];
            if indent != before {
                let start = caret - before.len();
                let end = start + indent.len() + 1;
                self.change(start..caret, indent, end..end);
            }
        });
        self.sci.send(SCI_SCROLLCARET, 0, 0);
    }

    // ---- Brackets

    /// Puts boxes around the bracket beside the caret and its partner.
    pub(super) fn show_brackets(&self) {
        let selection = self.sci.selection();
        let is_caret = self.code().is_some() && selection.is_empty();
        let found = is_caret.then(|| self.sci.bracket_at(selection.end)).flatten();
        match found {
            Some((place, Some(partner))) => self.sci.send(SCI_BRACEHIGHLIGHT, place, partner as isize),
            Some((place, None)) => self.sci.send(SCI_BRACEBADLIGHT, place, 0),
            None => self.sci.send(SCI_BRACEHIGHLIGHT, usize::MAX, -1),
        };
    }

    /// Goes behind the partner of the bracket beside the caret, so that the next time leads back.
    fn go_to_partner(&self) {
        if let Some((_, Some(partner))) = self.sci.bracket_at(self.sci.selection().end) {
            self.sci.select(partner + 1..partner + 1);
            self.sci.send(SCI_CHOOSECARETX, 0, 0);
        }
    }

    // ---- Folding

    pub(super) fn fold_margin(&self) -> i32 {
        if self.code().is_some_and(Language::folds) { self.scale(12) } else { 0 }
    }

    fn is_fold(&self, line: usize) -> bool {
        self.sci.send(SCI_GETFOLDLEVEL, line, 0) as u32 & SC_FOLDLEVELHEADERFLAG != 0
    }

    /// Folds the innermost block with the caret that isn't folded yet.
    fn fold_here(&self) {
        let line = self.sci.line_at(self.sci.selection().end);
        self.sci.colour_code_to(self.sci.line_range(line).end + 1);
        let mut block = Some(line);
        while let Some(line) = block {
            if self.is_fold(line) && self.sci.send(SCI_GETFOLDEXPANDED, line, 0) != 0 {
                self.sci.fold(line);
                self.leave_folded();
                return;
            }
            block = usize::try_from(self.sci.send(SCI_GETFOLDPARENT, line, 0)).ok();
        }
    }

    /// After a click beside the line numbers.
    pub(super) fn margin_clicked(&self, margin: i32, position: usize) {
        let line = self.sci.line_at(position);
        if margin as usize == FOLD_MARGIN && self.is_fold(line) {
            if self.sci.send(SCI_GETFOLDEXPANDED, line, 0) == 0 {
                self.sci.send(SCI_FOLDLINE, line, SC_FOLDACTION_EXPAND as isize);
            } else {
                self.sci.fold(line);
                self.leave_folded();
            }
        }
    }

    /// Takes the caret out of what has just been folded, to the line that still shows.
    fn leave_folded(&self) {
        let is_hidden = |line: usize| self.sci.send(SCI_GETLINEVISIBLE, line, 0) == 0;
        let mut line = self.sci.line_at(self.sci.selection().end);
        if !is_hidden(line) {
            return;
        }
        while is_hidden(line) {
            let Ok(parent) = usize::try_from(self.sci.send(SCI_GETFOLDPARENT, line, 0)) else { return };
            line = parent;
        }
        let end = self.sci.line_range(line).end;
        self.sci.select(end..end);
        self.sci.send(SCI_SCROLLCARET, 0, 0);
    }
}
