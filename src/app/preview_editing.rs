//! Typing in the preview.
//!
//! The text and the caret are Scintilla's, so there is one undo history and one place where text
//! is kept. This finds the place in the source for what happens in the preview, and shows
//! Scintilla's caret there again once the change has been parsed.
use std::ops::Range;

use mdcore::cells;
use mdcore::edit::Change;
use mdcore::flow::{Page, Point, fill_alert};
use mdcore::listing::{Listing, is_code};
use mdcore::model::{Block, Document, Kind, alert_title, block_at, is_empty_alert, open_place, parse_open, parse_with};
use mdcore::table::Action;
use mdcore::typing::Target as Text;

use super::*;
use crate::viewer::{Caret, PRESSED_BELOW, PRESSED_TEXT, PRESSED_TITLE, can_type, joined, neighbour, text_at, text_of};

#[derive(Default)]
pub(super) struct PreviewEditing {
    /// Whether the caret is in the preview, rather than in the editor.
    active: Cell<bool>,
    /// Whether everything is selected. That can start and end in something that can't be edited.
    all: Cell<bool>,
    /// The caret's cell, if the source has nothing there: the end of a row can be left out.
    pub(super) missing: Cell<Option<Caret>>,
    /// The place of the caret when the text was last parsed, if its line is empty or only has a
    /// half-typed mark. The preview shows such a line only while the caret is there.
    open: Cell<Option<usize>>,
    /// Changes come in several parts, and only the result should be parsed.
    changing: Cell<bool>,
    /// The first half of a character that takes two messages, such as an emoji.
    half: Cell<u16>,
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

/// Both ends of a selection in the text, in order.
pub(super) fn points(caret: Caret) -> (Point, Point) {
    let (a, b) = (Point { block: caret.from, offset: caret.anchor }, Point { block: caret.block, offset: caret.caret });
    (a.min(b), a.max(b))
}

fn is_table(doc: &Document, block: usize) -> bool {
    matches!(doc.blocks.get(block), Some(Block { kind: Kind::Table { .. }, .. }))
}

impl App {
    /// Whether the caret is in the preview.
    pub(super) fn in_preview(&self) -> bool {
        self.preview.active.get()
    }

    /// Whether it is in a table there.
    pub(super) fn in_table(&self) -> bool {
        self.in_preview() && self.viewer.caret().is_some_and(|caret| is_table(&self.viewer.document(), caret.block))
    }

    /// Whether the text must not be parsed yet, because a change to it is not finished.
    pub(super) fn is_changing(&self) -> bool {
        self.preview.changing.get()
    }

    /// What the preview has to show although markdown has nothing there yet.
    pub(super) fn open_line(&self) -> Option<usize> {
        let open = if self.in_preview() {
            let at = self.sci_caret().1;
            self.sci.with_text(|text| open_place(text, at))
        } else {
            None
        };
        self.preview.open.set(open);
        open
    }

    /// Parses again if the caret came to an empty line, or left one.
    fn show_open_line(&self) {
        let before = self.preview.open.get();
        if self.open_line() != before {
            self.text_changed();
        }
    }

    pub(super) fn sci_caret(&self) -> (usize, usize) {
        (self.sci.send(SCI_GETANCHOR, 0, 0) as usize, self.sci.send(SCI_GETCURRENTPOS, 0, 0) as usize)
    }

    /// The caret goes to the preview, or leaves it.
    fn set_in_preview(&self, active: bool) {
        if self.preview.active.replace(active) != active {
            // The toolbar has buttons that only do something in the text.
            self.update_status();
        }
    }

    pub(super) fn leave_preview(&self) {
        if self.in_preview() {
            self.set_in_preview(false);
            self.preview.missing.set(None);
            self.preview.all.set(false);
            self.viewer.set_caret(None);
            self.show_open_line();
        }
    }

    /// Waits until the preview shows the current text. Anything that depends on what is in it
    /// needs this; typing letters doesn't.
    pub(super) fn wait_for_preview(&self) {
        while self.parsing.get() {
            let mut message = MSG::default();
            unsafe {
                let more = GetMessageW(&mut message, Some(self.hwnd), WM_PARSED, WM_PARSED);
                if message.message != WM_PARSED {
                    if more.0 == 0 {
                        PostQuitMessage(message.wParam.0 as i32);
                    }
                    return;
                }
                DispatchMessageW(&message);
            }
        }
    }

    /// The mouse is about to be pressed in the preview: what it shows must be the current text.
    pub(super) fn prepare_press(&self) {
        self.wait_for_preview();
    }

    /// The mouse was pressed in the preview.
    pub(super) fn preview_pressed(&self, on: usize) {
        if self.shows_guide() {
            return;
        }
        self.wait_for_preview();
        match self.viewer.pressed_caret() {
            _ if on == PRESSED_BELOW && !self.viewer.has_selection() => self.go_below(),
            Some(caret) if on == PRESSED_TEXT || !caret.is_empty() => self.go_to(caret, false),
            _ => match self.viewer.pressed_title().filter(|_| on == PRESSED_TITLE) {
                Some(title) => self.go_into_alert(title, false),
                // Such as code, or a selection that starts in a table and ends below it. That can be
                // copied, but not typed over.
                None => self.leave_preview(),
            },
        }
    }

    /// Goes to the start of the text in an alert, whose title is a block. If it has none, the preview shows a
    /// line for it, which comes into the source when something is typed.
    fn go_into_alert(&self, title: usize, by_line: bool) {
        let doc = self.viewer.document();
        if !is_empty_alert(&doc.blocks, title) {
            return match doc.blocks.get(title + 1).and_then(|block| text_at(block, 0, 0)) {
                Some(_) => self.go_to(self.caret_at(title + 1, 0), by_line),
                None => self.leave_preview(),
            };
        }
        let Some((end, _)) = self.sci.with_text(|text| alert_title(text, doc.blocks[title].src.start)) else { return };
        self.set_in_preview(true);
        self.preview.all.set(false);
        self.preview.missing.set(None);
        self.sci.select(end..end);
        self.editor_followed();
        if !by_line {
            self.viewer.forget_line_step();
        }
        self.show_open_line();
        self.update_status();
    }

    /// Whether the caret is in an alert that shows a line for it which the source doesn't have.
    pub(super) fn needs_alert_line(&self) -> bool {
        self.wait_for_preview();
        let doc = self.viewer.document();
        let Some(caret) = self.viewer.caret() else { return false };
        let title = caret.block.checked_sub(1).map(|title| &doc.blocks[title].kind);
        matches!(title, Some(Kind::AlertTitle(_)))
            && text_of(&doc.blocks[caret.block]).is_some_and(|rich| rich.text.is_empty())
            && self.sci.with_text(|text| alert_title(text, self.sci_caret().1)).is_some()
    }

    pub(super) fn add_alert_line(&self) {
        let (at, eol) = (self.sci_caret().1, self.eol());
        if let Some(line) = self.sci.with_text(|text| fill_alert(text, at, eol)) {
            self.edit(line);
            self.wait_for_preview();
        }
    }

    /// Makes a change where the caret is. If that needs a new line in an alert, both are one step for undo.
    fn in_alert_line(&self, change: impl FnOnce()) {
        if !self.needs_alert_line() {
            return change();
        }
        self.as_one_step(|| {
            self.add_alert_line();
            change();
        });
    }

    /// Goes to the end of the last text. If the document ends with something else, or is empty,
    /// there will be a new paragraph.
    fn go_below(&self) {
        let doc = self.viewer.document();
        if let Some(last) = doc.blocks.last()
            && let Some(rich) = text_of(last)
        {
            return self.go_to(self.caret_at(doc.blocks.len() - 1, rich.text.len()), false);
        }
        let last = doc.blocks.len().checked_sub(1);
        let change = last.and_then(|last| {
            self.sci.with_text(|source| {
                let code = Listing::new(source, &doc.blocks, last, self.eol())?;
                // It goes on until the end of the document when nothing ends it.
                (!code.is_closed()).then(|| code.leave())
            })
        });
        if let Some(change) = change {
            self.set_in_preview(true);
            self.edit(change);
            return self.show_open_line();
        }
        let gap = self.sci.with_text(|text| {
            let end = text.trim_end_matches([' ', '\t', '\r', '\n']);
            let breaks = text[end.len()..].matches('\n').count();
            if end.is_empty() { 0 } else { 2usize.saturating_sub(breaks) }
        });
        let text = self.eol().repeat(gap);
        let syntax = self.settings.borrow().syntax;
        let is_apart = {
            let whole = self.sci.with_text(|source| format!("{source}{text}x"));
            let last = parse_with(&whole, syntax).blocks.pop();
            last.and_then(|last| text_of(&last).map(|rich| rich.text == "x")).unwrap_or(false)
        };
        if !is_apart {
            return self.leave_preview();
        }
        self.set_in_preview(true);
        let end = self.sci.len();
        let caret = end + text.len();
        self.edit(Change { range: end..end, text, select: caret..caret });
        self.show_open_line();
    }

    fn caret_at(&self, block: usize, offset: usize) -> Caret {
        Caret { from: block, block, row: 0, column: 0, anchor: offset, caret: offset }
    }

    /// Puts the caret in the text, in both panes.
    pub(super) fn go_to(&self, caret: Caret, by_line: bool) {
        let doc = self.viewer.document();
        let text = |block: usize| doc.blocks.get(block).and_then(|block| text_at(block, caret.row, caret.column));
        let (Some(first), Some(last)) = (text(caret.from), text(caret.block)) else { return };
        let forward = (caret.block, caret.caret) >= (caret.from, caret.anchor);
        let caret =
            Caret { anchor: first.snap(caret.anchor, !forward), caret: last.snap(caret.caret, forward), ..caret };
        let (mut column, mut missing) = (caret.column, false);
        if let Kind::Table { rows, .. } = &doc.blocks[caret.block].kind {
            missing = rows[caret.row][caret.column].missing;
            // For a missing cell, the closest place is the end of its row.
            column = column.min(rows[caret.row].iter().rposition(|cell| !cell.missing).unwrap_or(0));
        }
        self.preview.missing.set(missing.then_some(caret));
        let syntax = self.settings.borrow().syntax;
        let places = self.sci.with_text(|text| {
            if is_code(&doc.blocks[caret.block]) {
                let code = Listing::new(text, &doc.blocks, caret.block, self.eol())?;
                let place = |block, offset| code.to_source(Point { block, offset });
                return Some((place(caret.from, caret.anchor), place(caret.block, caret.caret)));
            }
            let target = |block: usize| Text::new(text, &doc.blocks[block], caret.row, column, syntax);
            let (first, last) = (target(caret.from)?, target(caret.block)?);
            Some(if missing {
                (last.content().end, last.content().end)
            } else if caret.is_empty() {
                let at = last.to_source(caret.caret, true);
                (at, at)
            } else {
                // A selection leaves out the marks around it.
                (first.to_source(caret.anchor, !forward), last.to_source(caret.caret, forward))
            })
        });
        let Some((anchor, at)) = places else { return };
        self.set_in_preview(true);
        self.preview.all.set(false);
        self.sci.send(SCI_SETSEL, anchor, at as isize);
        self.editor_followed();
        if !by_line {
            self.viewer.forget_line_step();
        }
        self.viewer.set_caret(Some(caret));
        self.show_open_line();
        self.update_status();
    }

    /// Puts the caret where it is in the source. If the preview can't show that, it leaves it.
    pub(super) fn go_to_selection(&self) {
        self.set_in_preview(true);
        self.preview.all.set(false);
        self.preview.missing.set(None);
        self.viewer.forget_line_step();
        self.editor_followed();
        self.show_preview_caret();
        self.show_open_line();
    }

    /// The editor may have scrolled to its caret, which must not move the preview.
    fn editor_followed(&self) {
        self.followed_to.set(self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0));
    }

    /// Shows the caret where it is in the source. For after the text was parsed.
    pub(super) fn show_preview_caret(&self) {
        if self.preview.all.get() {
            return self.viewer.select_all();
        }
        let doc = self.viewer.document();
        if let Some(caret) = self.preview.missing.get()
            && let Some(Block { kind: Kind::Table { rows, .. }, .. }) = doc.blocks.get(caret.block)
            && rows.get(caret.row).and_then(|row| row.get(caret.column)).is_some_and(|cell| cell.missing)
        {
            return self.viewer.set_caret(Some(caret));
        }
        if self.stale.get() || self.parsing.get() {
            // The text has changed since, and that version is on its way. Until then the preview
            // keeps the caret where it was.
            return;
        }
        self.preview.missing.set(None);
        let (anchor, at) = self.sci_caret();
        let syntax = self.settings.borrow().syntax;
        let find = |byte| {
            self.sci.with_text(|text| {
                // Undo can put the caret between two blocks, or below the last one.
                let above = || {
                    let block = block_at(&doc.blocks, byte)?.0;
                    let end = doc.blocks[block].src.end;
                    let is_near = text.get(end..byte)?.trim().is_empty() && text_of(&doc.blocks[block]).is_some();
                    is_near.then(|| cells::find(text, &doc.blocks, end, syntax))?
                };
                cells::find(text, &doc.blocks, byte, syntax).or_else(above)
            })
        };
        let caret = find(anchor).zip(find(at)).filter(|(anchor, at)| {
            (anchor.block, anchor.row, anchor.column) == (at.block, at.row, at.column)
                || (anchor.block != at.block && joined(&doc, anchor.block, at.block))
        });
        match caret {
            Some((anchor, at)) => self.viewer.set_caret(Some(Caret {
                from: anchor.block,
                block: at.block,
                row: at.row,
                column: at.column,
                anchor: anchor.offset,
                caret: at.offset,
            })),
            None => {
                self.leave_preview();
                if self.find.from_preview.get() {
                    // Shows at least what is around it.
                    self.followed_to.set(-1);
                    self.sync_viewer();
                }
            }
        }
    }

    /// Changes the text, as one step for undo.
    pub(super) fn edit(&self, change: Change) {
        self.preview.all.set(false);
        self.viewer.forget_line_step();
        self.while_changing(|| {
            if change.text.contains('\n') || change.text.chars().nth(2).is_some() {
                // Such as a new paragraph, or something pasted: a step of its own for undo.
                self.sci.replace(change.range, &change.text);
            } else if !change.range.is_empty() || !change.text.is_empty() {
                self.sci.type_over(change.range, &change.text);
            }
            self.sci.select(change.select);
            self.sci.send(SCI_CHOOSECARETX, 0, 0);
        });
    }

    pub(super) fn while_changing(&self, change: impl FnOnce()) {
        let before = self.preview.changing.replace(true);
        let modified = self.stale.replace(false);
        change();
        self.preview.changing.set(before);
        self.editor_followed();
        // While changing, `text_changed` only notes that there is something new.
        if self.stale.replace(modified) {
            self.text_changed();
        }
    }

    /// Several changes that depend on each other, as one step for undo.
    pub(super) fn as_one_step(&self, changes: impl FnOnce()) {
        self.sci.send(SCI_BEGINUNDOACTION, 0, 0);
        changes();
        self.sci.send(SCI_ENDUNDOACTION, 0, 0);
    }

    /// Runs `change` on the text with the caret, and the selection in the source.
    pub(super) fn edit_text(&self, change: impl FnOnce(&Text, Range<usize>) -> Change) {
        self.wait_for_preview();
        if self.is_missing() {
            self.change_table(Action::Tidy);
            self.wait_for_preview();
        }
        self.in_alert_line(|| self.change_text(change));
    }

    fn change_text(&self, change: impl FnOnce(&Text, Range<usize>) -> Change) {
        let Some(caret) = self.viewer.caret().filter(|caret| caret.from == caret.block) else { return };
        let doc = self.viewer.document();
        let syntax = self.settings.borrow().syntax;
        let selection = self.sci.selection();
        let change = self.sci.with_text(|text| {
            Text::new(text, &doc.blocks[caret.block], caret.row, caret.column, syntax)
                .map(|target| change(&target, selection))
        });
        if let Some(change) = change {
            self.edit(change);
        }
    }

    /// Runs `change` on the paragraphs with the selection. Does nothing in a table or in code.
    fn edit_page(&self, change: impl FnOnce(&Page, Point, Point) -> Option<Change>) {
        if !self.needs_alert_line() {
            return self.change_page(change);
        }
        // The line only comes into the source if there is something to change.
        let Some((from, to)) = self.viewer.caret().map(points) else { return };
        let (at, syntax, eol) = (self.sci_caret().1, self.settings.borrow().syntax, self.eol());
        let changes = self.sci.with_text(|text| {
            let line = fill_alert(text, at, eol)?;
            let mut source = text.to_string();
            source.replace_range(line.range.clone(), &line.text);
            let blocks = parse_open(&source, syntax, open_place(&source, line.select.end)).blocks;
            let change = change(&Page { source: &source, blocks: &blocks, syntax, eol }, from, to)?;
            Some((line, change))
        });
        if let Some((line, change)) = changes {
            self.as_one_step(|| {
                self.edit(line);
                self.wait_for_preview();
                self.edit(change);
            });
        }
    }

    fn change_page(&self, change: impl FnOnce(&Page, Point, Point) -> Option<Change>) {
        let doc = self.viewer.document();
        let is_page = |caret: &Caret| !is_table(&doc, caret.block) && !is_code(&doc.blocks[caret.block]);
        let Some(caret) = self.selected_text().filter(is_page) else { return };
        let (syntax, eol) = (self.settings.borrow().syntax, self.eol());
        let (from, to) = points(caret);
        let change = self.sci.with_text(|source| change(&Page { source, blocks: &doc.blocks, syntax, eol }, from, to));
        if let Some(change) = change {
            self.edit(change);
        }
    }

    /// The caret or selection. If everything is selected, from the first text to the last.
    fn selected_text(&self) -> Option<Caret> {
        if !self.preview.all.get() {
            return self.viewer.caret();
        }
        let doc = self.viewer.document();
        let from = doc.blocks.iter().position(|block| text_of(block).is_some())?;
        let block = doc.blocks.iter().rposition(|block| text_of(block).is_some())?;
        let end = text_of(&doc.blocks[block])?.text.len();
        Some(Caret { from, block, row: 0, column: 0, anchor: 0, caret: end })
    }

    /// The markdown of the selection, so that it keeps its look when it is pasted in the preview.
    fn selected_markdown(&self) -> Option<String> {
        if self.preview.all.get() {
            return Some(self.sci.with_text(str::to_string));
        }
        let caret = self.viewer.caret()?;
        let doc = self.viewer.document();
        let (syntax, eol) = (self.settings.borrow().syntax, self.eol());
        let (from, to) = points(caret);
        if is_code(&doc.blocks[caret.block]) {
            return None;
        }
        self.sci.with_text(|source| {
            if is_table(&doc, caret.block) {
                let target = Text::new(source, &doc.blocks[caret.block], caret.row, caret.column, syntax)?;
                // Elsewhere, a pipe is only a letter.
                return Some(target.part(from.offset..to.offset).replace("\\|", "|"));
            }
            Page { source, blocks: &doc.blocks, syntax, eol }.markdown(from, to)
        })
    }

    /// Whether the selection goes from one block to another.
    fn is_across(&self) -> bool {
        self.viewer.caret().is_some_and(|caret| caret.from != caret.block)
    }

    /// Puts markdown in the place of the selection.
    pub(super) fn insert_in_preview(&self, text: &str) {
        self.wait_for_preview();
        if self.preview.all.get() {
            let text = text.replace("\r\n", "\n").replace('\n', self.eol());
            let end = text.len();
            return self.edit(Change { range: 0..self.sci.len(), text, select: end..end });
        }
        if self.in_table() {
            return self.edit_text(|target, selection| target.insert(selection, &cells::clean(text)));
        }
        if self.in_code() {
            return self.edit_code(|code, from, to| code.replace(from, to, text));
        }
        let is_letter = text.chars().nth(1).is_none();
        if self.is_across() {
            if is_letter {
                return self.edit_page(|page, from, to| page.replace(from, to, text));
            }
            return self.as_one_step(|| {
                self.edit_page(|page, from, to| page.replace(from, to, ""));
                self.edit_page(|page, from, to| page.paste(from, to, text));
            });
        }
        if is_letter {
            self.edit_text(|target, selection| target.insert(selection, text));
        } else {
            self.edit_page(|page, from, to| page.paste(from, to, text));
        }
    }

    /// Replaces a part of the source in the text with the caret, such as a link.
    pub(super) fn replace_in_preview(&self, range: Range<usize>, text: &str) {
        self.edit_text(|target, _| target.replace_source(range, text));
    }

    /// Where the markdown of the cell or paragraph with the caret is.
    pub(super) fn source_of_text(&self) -> Option<Range<usize>> {
        let caret = self.viewer.caret()?;
        let doc = self.viewer.document();
        let block = doc.blocks.get(caret.block)?;
        let syntax = self.settings.borrow().syntax;
        self.sci.with_text(|text| Some(Text::new(text, block, caret.row, caret.column, syntax)?.all()))
    }

    fn delete_selected(&self) {
        if self.preview.all.get() {
            return self.edit(Change { range: 0..self.sci.len(), ..Default::default() });
        }
        let Some(caret) = self.viewer.caret() else { return };
        if self.in_code() {
            if !caret.is_empty() {
                self.edit_code(|code, from, to| code.replace(from, to, ""));
            }
        } else if caret.from != caret.block {
            self.edit_page(|page, from, to| page.replace(from, to, ""));
        } else if !caret.is_empty() {
            let text = caret.anchor.min(caret.caret)..caret.anchor.max(caret.caret);
            self.edit_text(|target, _| target.delete(text));
        }
    }

    /// Backspace, or Delete if `forward`.
    fn erase(&self, forward: bool, by_word: bool) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.caret().filter(Caret::is_empty) else { return self.delete_selected() };
        let other = self.viewer.step(forward, by_word);
        if self.in_code() {
            return self.erase_code(caret, other, forward);
        }
        match other {
            Some(other) => {
                let text = caret.caret.min(other)..caret.caret.max(other);
                if !text.is_empty() {
                    self.edit_text(|target, _| target.delete(text));
                }
            }
            None if forward => self.edit_page(|page, _, at| page.delete_after(at.block)),
            None => self.edit_page(|page, at, _| page.back_to_code(at.block).or_else(|| page.backspace(at.block))),
        }
    }

    /// Something was typed in the preview; `unit` is UTF-16.
    pub(super) fn typed_in_preview(&self, unit: u16) {
        if !self.in_preview() {
            return;
        }
        if (0xD800..0xDC00).contains(&unit) {
            return self.preview.half.set(unit);
        }
        let half = self.preview.half.take();
        let units = if (0xDC00..0xE000).contains(&unit) { vec![half, unit] } else { vec![unit] };
        let Ok(text) = String::from_utf16(&units) else { return };
        let Some(c) = text.chars().next().filter(|c| !c.is_control()) else { return };
        let caret = self.sci.selection();
        // Letters go in at the caret whatever is around them, once there is some text.
        if self.parsing.get() && c.is_alphanumeric() && caret.is_empty() && self.preview.missing.get().is_none() {
            let line = self.sci.line_range(self.sci.line_at(caret.end)).start;
            // Reading a long line takes longer than it saves.
            let before = self.sci.text_in(line.max(caret.end.saturating_sub(64))..caret.end);
            // Not where letters could complete an address for a link, which isn't shown.
            let is_plain = before.contains(char::is_alphabetic) && !before.contains(['[', '<', '&', '\\']);
            // Before the first line of code, the caret is after the language.
            let after_marks = before.contains("```") || before.contains("~~~");
            if self.in_table() || (is_plain && !after_marks) {
                let end = caret.end + text.len();
                return self.edit(Change { range: caret, text, select: end..end });
            }
        }
        self.insert_in_preview(&text);
    }

    /// Handles keys while the caret is in the preview. Returns true if it did.
    pub(super) fn preview_key(&self, message: &MSG) -> bool {
        if message.hwnd != self.viewer.hwnd || !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
            return false;
        }
        let key = VIRTUAL_KEY(message.wParam.0 as u16);
        let (control, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
        let undo = (control && !alt && key == VK_Z && !shift) || (alt && !control && key == VK_BACK);
        let redo = control && !alt && (key == VK_Y || (key == VK_Z && shift));
        if undo || redo {
            self.command(if undo { cmd::UNDO } else { cmd::REDO });
            return true;
        }
        if !self.in_preview() {
            return false;
        }
        if !self.notice.borrow().is_empty() {
            self.notify("");
        }
        // What a key does depends on where the caret is, and the last key may have changed that.
        if matches!(key, VK_TAB | VK_RETURN | VK_BACK | VK_DELETE) || (alt && matches!(key, VK_LEFT | VK_RIGHT)) {
            self.wait_for_preview();
            if !self.in_preview() {
                return false;
            }
        }
        let (in_table, in_code) = (self.in_table(), self.in_code());
        let command = match key {
            VK_LEFT if alt && !control && in_table => cmd::COLUMN_LEFT,
            VK_RIGHT if alt && !control && in_table => cmd::COLUMN_RIGHT,
            // Ctrl and Alt together type a character on many keyboards.
            _ if alt => return false,
            VK_X if control && !shift => cmd::CUT,
            VK_C if control && !shift => cmd::COPY,
            VK_V if control && !shift => cmd::PASTE,
            VK_A if control && !shift => cmd::SELECT_ALL,
            VK_INSERT if control => cmd::COPY,
            VK_INSERT if shift => cmd::PASTE,
            VK_DELETE if shift => cmd::CUT,
            VK_RETURN if control && in_table => cmd::ROW_BELOW,
            _ => 0,
        };
        if command != 0 {
            self.command(command);
            return true;
        }
        match key {
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END => {
                self.wait_for_preview();
                self.move_caret(key, control, shift);
            }
            VK_BACK | VK_DELETE => self.erase(key == VK_DELETE, control),
            VK_TAB if !control && in_table => {
                self.next_cell(!shift, true);
            }
            VK_TAB if !control && in_code => self.indent_in_preview(!shift),
            VK_TAB if !control => self.edit_page(|page, from, to| page.indent(from, to, !shift)),
            VK_RETURN if in_table && shift => self.edit_text(|target, selection| target.insert(selection, "<br>")),
            VK_RETURN if in_table => self.cell_below(),
            VK_RETURN if in_code && control => self.leave_code(),
            VK_RETURN if in_code => self.edit_code(|code, from, to| code.enter(from, to)),
            VK_RETURN => self.new_line(shift),
            VK_ESCAPE => {
                self.leave_preview();
                self.focus_document();
            }
            _ => return false,
        }
        true
    }

    /// Starts a paragraph or item, or only a line of the same paragraph.
    fn new_line(&self, same_paragraph: bool) {
        self.wait_for_preview();
        let language = self.settings.borrow().code_language.clone();
        let start = |page: &Page, from, to| {
            if same_paragraph {
                return page.line_break(from, to);
            }
            let code = if from == to { page.start_code(to, &language) } else { None };
            code.or_else(|| page.enter(from, to))
        };
        if self.preview.all.get() {
            self.delete_selected();
        } else if self.is_across() {
            self.as_one_step(|| {
                self.delete_selected();
                self.edit_page(start);
            });
        } else {
            self.edit_page(start);
        }
    }

    fn move_caret(&self, key: VIRTUAL_KEY, control: bool, shift: bool) {
        let doc = self.viewer.document();
        let forward = matches!(key, VK_RIGHT | VK_DOWN | VK_END);
        if self.preview.all.get() {
            // To where the selection starts or ends, if that is text.
            let Some(all) = self.selected_text() else { return };
            let (block, offset) = if forward { (all.block, all.caret) } else { (all.from, 0) };
            return self.go_to(self.caret_at(block, offset), false);
        }
        let Some(from) = self.viewer.caret() else { return };
        let (in_table, in_code) = (is_table(&doc, from.block), is_code(&doc.blocks[from.block]));
        // The other end of the selection stays where it is.
        let to = |to: Caret| if shift { Caret { from: from.from, anchor: from.anchor, ..to } } else { to };
        let here = |offset: usize| to(Caret { from: from.block, anchor: offset, caret: offset, ..from });
        let beside = || {
            // The nearest text in that direction, at its start or end.
            let block = neighbour(&doc, from.block, forward, shift)?;
            let (row, column) = match &doc.blocks[block].kind {
                Kind::Table { align, rows } if !forward => (rows.len() - 1, align.len() - 1),
                _ => (0, 0),
            };
            let end = text_at(&doc.blocks[block], row, column).map_or(0, |text| text.text.len());
            let offset = if forward { 0 } else { end };
            Some(to(Caret { row, column, ..self.caret_at(block, offset) }))
        };
        let found = match key {
            VK_LEFT | VK_RIGHT if !shift && !from.is_empty() => {
                let (first, last) = points(from);
                let end = if forward { last } else { first };
                Some(Caret { row: from.row, column: from.column, ..self.caret_at(end.block, end.offset) })
            }
            VK_LEFT | VK_RIGHT => match self.viewer.step(forward, control) {
                Some(offset) => Some(here(offset)),
                None if in_table && shift => None,
                None if in_table && self.next_cell(forward, false) => return,
                None => match beside() {
                    None if in_code && forward && !shift => return self.leave_code(),
                    found => found,
                },
            },
            VK_UP | VK_DOWN => match self.viewer.line_step(forward, shift) {
                Some(found) if in_table && shift => {
                    let is_same = (found.block, found.row, found.column) == (from.block, from.row, from.column);
                    is_same.then(|| to(found))
                }
                Some(found) => Some(to(found)),
                None if in_code && forward && !shift => return self.leave_code(),
                None => return,
            },
            _ if control && !in_table => {
                // A selection only goes as far as it can.
                let can_go = |block: &usize| {
                    if shift { joined(&doc, from.block, *block) } else { can_type(&doc, *block) }
                };
                let mut blocks = 0..doc.blocks.len();
                let block = if forward { blocks.rfind(can_go) } else { blocks.find(can_go) };
                block.map(|block| {
                    let (row, column) = match &doc.blocks[block].kind {
                        Kind::Table { align, rows } if forward => (rows.len() - 1, align.len() - 1),
                        _ => (0, 0),
                    };
                    let end = text_at(&doc.blocks[block], row, column).map_or(0, |text| text.text.len());
                    let offset = if forward { end } else { 0 };
                    to(Caret { row, column, ..self.caret_at(block, offset) })
                })
            }
            _ => self.viewer.line_edge(forward).map(|edge| {
                let text = text_at(&doc.blocks[from.block], from.row, from.column).map_or("", |text| text.text);
                // The first letter of the line first, and then the start.
                let first = edge + text[edge..].len() - text[edge..].trim_start_matches([' ', '\t']).len();
                let is_letter = in_code && !forward && text[first..].starts_with(|c| c != '\n');
                here(if is_letter && from.caret != first { first } else { edge })
            }),
        };
        if let Some(found) = found {
            let by_line = matches!(key, VK_UP | VK_DOWN);
            match doc.blocks[found.block].kind {
                Kind::AlertTitle(_) => self.go_into_alert(found.block, by_line),
                _ => self.go_to(found, by_line),
            }
        }
    }

    /// Runs a command at the caret in the preview. Returns false for commands that have nothing to
    /// do with it.
    pub(super) fn preview_command(&self, command: u16) -> bool {
        if self.shows_guide() {
            return false;
        }
        if matches!(command, cmd::UNDO | cmd::REDO) && (self.in_preview() || self.view() == View::Preview) {
            let message = if command == cmd::UNDO { SCI_UNDO } else { SCI_REDO };
            self.wait_for_preview();
            self.preview.all.set(false);
            self.while_changing(|| {
                self.sci.send(message, 0, 0);
            });
            // The selection is back too, and that can be everything.
            let selection = self.sci.selection();
            let is_all = selection == (0..self.sci.len()) && !selection.is_empty();
            self.preview.all.set(is_all && !self.in_table());
            if unsafe { GetFocus() } == self.viewer.hwnd {
                // Even after leaving the text, the caret shows what has changed.
                self.set_in_preview(true);
                if !self.parsing.get() {
                    self.show_preview_caret();
                }
            }
            return true;
        }
        // So does what a command does.
        self.wait_for_preview();
        if !self.in_preview() {
            return false;
        }
        match command {
            cmd::COPY | cmd::CUT => {
                self.wait_for_preview();
                if self.viewer.has_selection() {
                    let markdown = self.selected_markdown();
                    clipboard::copy_with_markdown(self.hwnd, &self.viewer.selected_text(), markdown.as_deref());
                    if command == cmd::CUT {
                        self.delete_selected();
                    }
                }
            }
            cmd::PASTE => {
                if self.in_code() {
                    if let Some(text) = clipboard::text(self.hwnd).filter(|text| !text.is_empty()) {
                        self.insert_in_preview(&text);
                    }
                } else if !self.paste_files_or_picture()
                    && let Some(text) = clipboard::markdown(self.hwnd)
                        .or_else(|| clipboard::text(self.hwnd))
                        .filter(|text| !text.is_empty())
                {
                    self.insert_in_preview(&text);
                }
            }
            cmd::DELETE => {
                self.wait_for_preview();
                self.delete_selected();
            }
            cmd::SELECT_ALL => self.select_all(),
            _ if self.in_code() && self.code_command(command) => {}
            cmd::BOLD => self.toggle_mark_in_preview("**"),
            cmd::ITALIC => self.toggle_mark_in_preview("*"),
            cmd::STRIKE => self.toggle_mark_in_preview("~~"),
            cmd::CODE => self.toggle_mark_in_preview("`"),
            cmd::LINK => {
                self.wait_for_preview();
                if self.is_missing() {
                    self.change_table(Action::Tidy);
                    self.wait_for_preview();
                }
                if !self.is_across() && !self.preview.all.get() {
                    self.edit_link();
                }
            }
            cmd::IMAGE => self.choose_picture(),
            // What is found is selected here too.
            cmd::FIND | cmd::REPLACE | cmd::FIND_NEXT | cmd::FIND_PREVIOUS => return false,
            cmd::FIND_CASE | cmd::FIND_WORD | cmd::FIND_CLOSE | cmd::REPLACE_ONE | cmd::REPLACE_ALL => return false,
            _ if self.in_table() => return self.table_command(command),
            // These are about lines, and a paragraph can have several.
            cmd::DUPLICATE | cmd::MOVE_UP | cmd::MOVE_DOWN => {}
            cmd::BULLETS => self.convert_text(|| self.convert_to_list(List::Bullets)),
            cmd::NUMBERS => self.convert_text(|| self.convert_to_list(List::Numbers)),
            cmd::TASKS => self.convert_text(|| self.convert_to_list(List::Tasks)),
            cmd::QUOTE => {
                let remove = |lines: &str| blocks::remove_alert(lines, self.eol());
                if !self.convert_alert(remove) {
                    // An alert in a list goes into the quote with its title.
                    self.convert_shown(|| self.convert_lines(|lines| edit::toggle_prefix(lines, "> ")));
                }
            }
            cmd::CODE_BLOCK => self.convert_text(|| self.toggle_code_block()),
            cmd::TABLE => self.in_alert_line(|| self.insert_after_text(&self.new_table(), blocks::TABLE_TITLE)),
            cmd::RULE => {
                let (text, select) = self.new_rule();
                self.in_alert_line(|| self.insert_after_text(&text, select));
            }
            cmd::FOOTNOTE => {
                self.in_alert_line(|| self.while_changing(|| self.insert_footnote()));
            }
            level if (cmd::HEADING..=cmd::HEADING + 6).contains(&level) => {
                let level = (level - cmd::HEADING) as usize;
                self.convert_text(|| self.convert_lines(|lines| blocks::set_heading(lines, level)));
            }
            alert if (cmd::ALERT..cmd::ALERT + ALERTS.len() as u16).contains(&alert) => {
                let (_, label) = ALERTS[(alert - cmd::ALERT) as usize];
                let set = |lines: &str| blocks::set_alert(lines, label, self.eol());
                self.in_alert_line(|| {
                    if !self.convert_alert(set) {
                        self.convert_text(|| self.make_alert(label));
                    }
                });
            }
            _ => return false,
        }
        true
    }

    /// A horizontal line, with a paragraph below it to go on in.
    pub(super) fn new_rule(&self) -> (String, Range<usize>) {
        let text = format!("---{0}{0}", self.eol());
        let end = text.len();
        (text, end..end)
    }

    fn select_all(&self) {
        self.wait_for_preview();
        if self.in_code() && self.select_code() {
            return;
        }
        if self.in_table()
            && let Some(at) = self.viewer.caret()
        {
            let end = self.text_len(at.row, at.column);
            return self.go_to(Caret { anchor: 0, caret: end, ..at }, false);
        }
        self.sci.send(SCI_SELECTALL, 0, 0);
        self.editor_followed();
        self.viewer.set_caret(None);
        self.preview.all.set(true);
        // This also selects everything in the preview.
        self.show_preview_caret();
        self.show_open_line();
    }

    /// Adds or removes marks around the selection, or around the word at the caret.
    fn toggle_mark_in_preview(&self, mark: &str) {
        self.wait_for_preview();
        if self.is_across() || self.preview.all.get() {
            self.edit_page(|page, from, to| page.toggle_mark(from, to, mark));
        } else {
            self.edit_text(|target, selection| target.toggle_mark(selection, mark));
        }
    }

    /// Changes the whole alert with the caret. Returns false if it isn't in one.
    fn convert_alert(&self, convert: impl FnOnce(&str) -> String) -> bool {
        self.wait_for_preview();
        let Some(caret) = self.selected_text() else { return false };
        let doc = self.viewer.document();
        let (syntax, eol) = (self.settings.borrow().syntax, self.eol());
        let lines = self.sci.with_text(|source| {
            let page = Page { source, blocks: &doc.blocks, syntax, eol };
            page.alert_of(caret.from).filter(|lines| page.alert_of(caret.block).as_ref() == Some(lines))
        });
        let Some(lines) = lines else { return false };
        let text = convert(&self.sci.text_in(lines.clone()));
        // The caret stays in its line: only the starts of lines change, and the first one.
        let at = self.sci_caret().1;
        let line = self.sci.line_at(at);
        let (below, after) = (self.sci.line_at(lines.end) - line, self.sci.line_range(line).end - at);
        let mut end = text.len();
        for _ in 0..below {
            end = text[..end].rfind(eol).unwrap_or(0);
        }
        let caret = lines.start + end.saturating_sub(after);
        self.edit(Change { range: lines, text, select: caret..caret });
        true
    }

    /// Runs something that turns whole lines into something else, on whole paragraphs.
    fn convert_text(&self, convert: impl FnOnce()) {
        let is_inside = self.viewer.caret().is_some_and(|caret| caret.from == caret.block);
        if is_inside && !self.preview.all.get() {
            // The title of an alert without text stays what it is.
            return self.in_alert_line(|| self.convert_shown(convert));
        }
        self.convert_shown(convert);
    }

    fn convert_shown(&self, convert: impl FnOnce()) {
        self.as_one_step(|| {
            let all = self.preview.all.get();
            self.edit_page(|page, from, to| page.unwrap(from.block, to.block));
            if all {
                self.sci.send(SCI_SELECTALL, 0, 0);
            }
            self.preview.all.set(false);
            self.while_changing(convert);
        });
        self.show_open_line();
    }

    /// Adds a block of its own below the text or table with the caret.
    pub(super) fn insert_after_text(&self, block: &str, select: Range<usize>) {
        self.wait_for_preview();
        let Some(caret) = self.selected_text() else { return };
        let doc = self.viewer.document();
        let block_at = |index: usize| {
            let src = doc.blocks[index].src.clone();
            src.start + self.sci.text_in(src).trim_end().len()
        };
        // Long code is several blocks.
        let is_part = |index: &usize| matches!(doc.blocks[*index].kind, Kind::Code { first: false, .. });
        let last = caret.block.max(caret.from);
        let end = block_at((last + 1..doc.blocks.len()).take_while(is_part).last().unwrap_or(last));
        self.preview.missing.set(None);
        self.preview.all.set(false);
        self.while_changing(|| {
            self.sci.select(end..end);
            self.insert_block(block, select);
        });
    }
}
