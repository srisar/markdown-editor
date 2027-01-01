//! Editing source code: comments, indentation, brackets and folding.
use mdcore::languages::Look;
use mdcore::{comments, indent};

use super::*;

/// With more changes than this, all of the lines are replaced at once, which is a lot faster.
const MANY: usize = 500;
/// How many bytes can get their colours to find a bracket's partner, each time the caret moves.
const NEARBY: usize = 100_000;

impl App {
    pub(super) fn code(&self) -> Option<&'static Language> {
        match self.kind() {
            Kind::Code(language) => Some(language),
            _ => None,
        }
    }

    pub(super) fn add_folding(&self, menu: &mut Menu) -> Result<()> {
        let enabled = self.code().is_some_and(Language::folds) && !self.is_blank();
        let mut folding = Menu::new()?;
        folding.item(cmd::FOLD, "Collapse block\tCtrl+Shift+[", enabled, false);
        folding.item(cmd::UNFOLD, "Expand block\tCtrl+Shift+]", enabled, false);
        folding.separator();
        folding.item(cmd::FOLD_ALL, "Collapse all blocks", enabled, false);
        folding.item(cmd::UNFOLD_ALL, "Expand all blocks", enabled, false);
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
        self.sci.colour_to(start + 1);
        // There is no style after the end.
        let styled = start.min(self.sci.len().saturating_sub(1));
        let style = self.sci.send(SCI_GETSTYLEINDEXAT, styled, 0) as u8;
        let Some(mut marks) = comments::marks(language, end, style) else { return };
        let is_page = language.lexer == "hypertext" && matches!(marks, comments::Marks::Around(..));
        if is_page && self.sci.with_text(|text| text.get(..start).is_some_and(comments::is_in_style)) {
            marks = comments::Marks::Around("/*", "*/");
        }
        // Lines in the middle of a comment would end it.
        let is_inside = match marks {
            comments::Marks::Around(open, _) => {
                start < self.sci.len()
                    && self.sci.look_at(start) == Look::Comment
                    && !text.trim_start().starts_with(open)
            }
            comments::Marks::Line(_) => false,
        };
        let Some(edits) = comments::toggle(&text, marks).filter(|_| !is_inside) else {
            self.notify("There is a comment in these lines already");
            return;
        };
        if edits.len() > MANY {
            let (mut changed, mut from) = (String::with_capacity(text.len() + 4 * edits.len()), 0);
            for edit in &edits {
                changed += &text[from..edit.at];
                changed += &edit.insert;
                from = edit.at + edit.remove;
            }
            changed += &text[from..];
            self.sci.replace(range.clone(), &changed);
            self.sci.select(range.start..range.start + changed.len());
            self.sci.send(SCI_CHOOSECARETX, 0, 0);
            return;
        }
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

    /// Indents code the way the file does, or as in the settings if it doesn't tell. Lines show the levels.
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
        let lines = match kind {
            // An empty line has those of the lines around it. Where a block has no end, only of the one below.
            Kind::Code(language) if self.settings.borrow().indent_lines => {
                if language.has_colon_blocks() { SC_IV_LOOKFORWARD } else { SC_IV_LOOKBOTH }
            }
            _ => SC_IV_NONE,
        };
        self.sci.send(SCI_SETINDENTATIONGUIDES, lines as usize, 0);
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
        let found = is_caret.then(|| self.sci.bracket_at(selection.end, NEARBY)).flatten();
        match found {
            Some((place, Some(partner))) => self.sci.send(SCI_BRACEHIGHLIGHT, place, partner as isize),
            Some((place, None)) => self.sci.send(SCI_BRACEBADLIGHT, place, 0),
            None => self.sci.send(SCI_BRACEHIGHLIGHT, usize::MAX, -1),
        };
    }

    /// Goes behind the partner of the bracket beside the caret, so that the next time leads back.
    fn go_to_partner(&self) {
        if let Some((_, Some(partner))) = self.sci.bracket_at(self.sci.selection().end, usize::MAX) {
            self.sci.select(partner + 1..partner + 1);
            self.sci.send(SCI_CHOOSECARETX, 0, 0);
        }
    }

    // ---- Folding

    pub(super) fn fold_margin(&self) -> i32 {
        if self.code().is_some_and(Language::folds) { self.scale(16) } else { 0 }
    }

    fn is_fold(&self, line: usize) -> bool {
        self.sci.send(SCI_GETFOLDLEVEL, line, 0) as u32 & SC_FOLDLEVELHEADERFLAG != 0
    }

    /// Folds the innermost block with the caret that isn't folded yet.
    fn fold_here(&self) {
        let line = self.sci.line_at(self.sci.selection().end);
        // Up to a line's end, some languages lose what can be folded.
        self.sci.colour_to(self.sci.send(SCI_POSITIONFROMLINE, line + 1, 0) as usize);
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
        if margin as usize == CHANGES {
            return self.change_clicked(line);
        }
        if margin as usize == FOLD_MARGIN && self.is_fold(line) {
            if self.is_folded(line) {
                self.sci.send(SCI_FOLDLINE, line, SC_FOLDACTION_EXPAND as isize);
            } else {
                self.sci.fold(line);
                self.leave_folded();
            }
        }
    }

    fn is_folded(&self, line: usize) -> bool {
        self.sci.send(SCI_GETFOLDEXPANDED, line, 0) == 0
    }

    /// The folded block whose three dots are at a place in the editor.
    fn dots_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.code().is_some_and(Language::folds) {
            return None;
        }
        let line = self.sci.line_at(self.sci.send(SCI_POSITIONFROMPOINT, x as usize, y as isize) as usize);
        if !self.is_fold(line) || !self.is_folded(line) {
            return None;
        }
        let end = self.sci.line_range(line).end as isize;
        let (mut left, top) =
            (self.sci.send(SCI_POINTXFROMPOSITION, 0, end), self.sci.send(SCI_POINTYFROMPOSITION, 0, end));
        if self.sci.send(SCI_GETVIEWEOL, 0, 0) != 0 {
            // They are after the sign for the end of the line.
            left += self.sci.send_str(SCI_TEXTWIDTH, STYLE_CONTROLCHAR as usize, LINE_END);
        }
        let bottom = top + self.sci.send(SCI_TEXTHEIGHT, line, 0);
        // `DrawFoldDisplayText` in Scintilla draws them, with these sizes. A bit beside them is fine too.
        let letters: String = ('a'..='z').chain('A'..='Z').collect();
        let width = self.sci.send_str(SCI_TEXTWIDTH, STYLE_DEFAULT as usize, &letters) as f32 / letters.len() as f32;
        let dot = (width * 0.2).round().max(2.0);
        let dots = 5.0 * dot + 2.0 * (width * 0.4).round();
        let across = left as f32 + width * 0.6..left as f32 + width * 1.4 + dots;
        (across.contains(&(x as f32)) && (top..bottom).contains(&(y as isize))).then_some(line)
    }

    /// A click on the three dots of a folded block unfolds it, and the mouse shows that. Returns true if it did.
    pub(super) fn dots_pressed(&self, message: &MSG) -> bool {
        let is_press = matches!(message.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK);
        if message.hwnd != self.sci.hwnd || !(is_press || message.message == WM_MOUSEMOVE) {
            return false;
        }
        // With a button down, text is being selected. With a key, a click selects too.
        let keys = message.wParam.0 & !(is_press as usize);
        let (x, y) = (message.lParam.0 as i16 as i32, (message.lParam.0 >> 16) as i16 as i32);
        let line = if keys == 0 { self.dots_at(x, y) } else { None };
        let is_hand = line.is_some() && !is_press;
        if self.on_dots.replace(is_hand) != is_hand {
            let cursor = if is_hand { CURSOR_HAND } else { SC_CURSORNORMAL };
            self.sci.send(SCI_SETCURSOR, cursor as usize, 0);
        }
        let Some(line) = line.filter(|_| is_press) else { return false };
        self.leave_preview();
        self.focus_document();
        self.sci.send(SCI_FOLDLINE, line, SC_FOLDACTION_EXPAND as isize);
        true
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
