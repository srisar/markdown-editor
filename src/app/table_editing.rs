//! Typing in the tables of the preview.
//!
//! The text and the caret are Scintilla's, so there is one undo history and one place where text
//! is kept. This finds the place in the source for what happens in the preview, and shows
//! Scintilla's caret there again once the change has been parsed.
use std::ops::Range;

use mdcore::cells::{self, Target as CellText};
use mdcore::edit::Change;
use mdcore::model::{Align, Block, Kind};
use mdcore::table::{self, Action};

use super::*;
use crate::viewer::{BAR_DELETE, BAR_MORE, Caret};

#[derive(Default)]
pub(super) struct TableEditing {
    /// Whether the caret is in a table of the preview, rather than in the editor.
    active: Cell<bool>,
    /// The caret's cell, if the source has nothing there: the end of a row can be left out.
    missing: Cell<Option<Caret>>,
    /// Changes come in several parts, and only the result should be parsed.
    changing: Cell<bool>,
    /// The first half of a character that takes two messages, such as an emoji.
    half: Cell<u16>,
}

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key.0 as i32) < 0 }
}

impl App {
    pub(super) fn in_table(&self) -> bool {
        self.table.active.get()
    }

    /// Whether the text must not be parsed yet, because a change to it is not finished.
    pub(super) fn is_changing(&self) -> bool {
        self.table.changing.get()
    }

    fn sci_caret(&self) -> (usize, usize) {
        (self.sci.send(SCI_GETANCHOR, 0, 0) as usize, self.sci.send(SCI_GETCURRENTPOS, 0, 0) as usize)
    }

    /// The caret goes to a table, or leaves it.
    fn set_in_table(&self, active: bool) {
        if self.table.active.replace(active) != active && self.view() == View::Preview {
            // The toolbar has the text buttons only when there is something to use them on.
            self.redraw();
        }
    }

    pub(super) fn leave_table(&self) {
        if self.in_table() {
            self.set_in_table(false);
            self.table.missing.set(None);
            self.viewer.set_caret(None);
        }
    }

    /// Waits until the preview shows the current text. Anything that depends on what is in it
    /// needs this; typing letters doesn't.
    fn wait_for_preview(&self) {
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
    pub(super) fn preview_pressed(&self, in_cell: bool) {
        if !in_cell {
            return self.leave_table();
        }
        self.wait_for_preview();
        match self.viewer.selected_cell() {
            Some(caret) => self.go_to(caret, false),
            // Selected across cells: that can be copied, but not typed over.
            None => self.leave_table(),
        }
    }

    /// Puts the caret in a cell, in both panes.
    fn go_to(&self, caret: Caret, by_line: bool) {
        let doc = self.viewer.document();
        let Some(Block { kind: Kind::Table { rows, .. }, .. }) = doc.blocks.get(caret.block) else { return };
        let Some(cell) = rows.get(caret.row).and_then(|row| row.get(caret.column)) else { return };
        let forward = caret.caret >= caret.anchor;
        let caret = Caret { anchor: cell.rich.snap(caret.anchor, !forward), caret: cell.rich.snap(caret.caret, forward), ..caret };
        self.table.missing.set(cell.missing.then_some(caret));
        // For a missing cell, the closest place is the end of its row.
        let there = rows[caret.row].iter().rposition(|cell| !cell.missing).unwrap_or(0);
        let column = caret.column.min(there);
        let syntax = self.settings.borrow().syntax;
        let places = self.sci.with_text(|text| {
            let target = CellText::new(text, &doc.blocks[caret.block], caret.row, column, syntax)?;
            Some(if cell.missing {
                (target.content().end, target.content().end)
            } else if caret.anchor == caret.caret {
                let at = target.to_source(caret.caret, true);
                (at, at)
            } else {
                // A selection leaves out the marks around it.
                let forward = caret.anchor < caret.caret;
                (target.to_source(caret.anchor, !forward), target.to_source(caret.caret, forward))
            })
        });
        let Some((anchor, at)) = places else { return };
        self.set_in_table(true);
        self.sci.send(SCI_SETSEL, anchor, at as isize);
        self.editor_followed();
        if by_line {
            self.viewer.set_caret_after_line_step(caret);
        } else {
            self.viewer.set_caret(Some(caret));
        }
        self.update_status();
    }

    /// The editor may have scrolled to its caret, which must not move the preview.
    fn editor_followed(&self) {
        self.followed_to.set(self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0));
    }

    /// Shows the caret where it is in the source. For after the text was parsed.
    pub(super) fn show_table_caret(&self) {
        let doc = self.viewer.document();
        if let Some(caret) = self.table.missing.get()
            && let Some(Block { kind: Kind::Table { rows, .. }, .. }) = doc.blocks.get(caret.block)
            && rows.get(caret.row).and_then(|row| row.get(caret.column)).is_some_and(|cell| cell.missing)
        {
            return self.viewer.set_caret(Some(caret));
        }
        if self.stale.get() {
            // The text has changed since, and that version is on its way. Until then the preview
            // keeps the caret where it was.
            return;
        }
        self.table.missing.set(None);
        let (anchor, at) = self.sci_caret();
        let syntax = self.settings.borrow().syntax;
        let find = |byte| self.sci.with_text(|text| cells::find(text, &doc.blocks, byte, syntax));
        let caret = find(anchor).zip(find(at)).filter(|(anchor, at)| {
            (anchor.block, anchor.row, anchor.column) == (at.block, at.row, at.column)
        });
        match caret {
            Some((anchor, at)) => self.viewer.set_caret(Some(Caret {
                block: at.block,
                row: at.row,
                column: at.column,
                anchor: anchor.offset,
                caret: at.offset,
            })),
            None => self.leave_table(),
        }
    }

    /// Changes the text for the table with the caret, as one step for undo.
    fn edit_table(&self, change: Change) {
        self.while_changing(|| {
            if !change.range.is_empty() || !change.text.is_empty() {
                self.sci.type_over(change.range, &change.text);
            }
            self.sci.select(change.select);
            self.sci.send(SCI_CHOOSECARETX, 0, 0);
        });
    }

    fn while_changing(&self, change: impl FnOnce()) {
        let before = self.table.changing.replace(true);
        let modified = self.stale.replace(false);
        change();
        self.table.changing.set(before);
        self.editor_followed();
        // While changing, `text_changed` only notes that there is something new.
        if self.stale.replace(modified) {
            self.text_changed();
        }
    }

    /// Whether the source has nothing at all for the cell with the caret.
    fn is_missing(&self) -> bool {
        let Some(caret) = self.viewer.selected_cell() else { return false };
        match self.viewer.document().blocks.get(caret.block) {
            Some(Block { kind: Kind::Table { rows, .. }, .. }) => rows[caret.row][caret.column].missing,
            _ => false,
        }
    }

    /// Runs `change` on the cell with the caret and the selection in the source.
    fn edit_cell(&self, change: impl FnOnce(&CellText, Range<usize>) -> Change) {
        self.wait_for_preview();
        if self.is_missing() {
            self.change_table(Action::Tidy);
            self.wait_for_preview();
        }
        let Some(caret) = self.viewer.selected_cell() else { return };
        let doc = self.viewer.document();
        let syntax = self.settings.borrow().syntax;
        let selection = self.sci.selection();
        let change = self.sci.with_text(|text| {
            CellText::new(text, &doc.blocks[caret.block], caret.row, caret.column, syntax)
                .map(|target| change(&target, selection))
        });
        if let Some(change) = change {
            self.edit_table(change);
        }
    }

    /// Puts markdown in the place of the selection.
    pub(super) fn insert_in_cell(&self, text: &str) {
        self.edit_cell(|target, selection| target.insert(selection, text));
    }

    /// Replaces a part of the source in the cell, such as a link.
    pub(super) fn replace_in_cell(&self, range: Range<usize>, text: &str) {
        self.edit_cell(|target, _| target.replace_source(range, text));
    }

    /// Where the markdown of the cell with the caret is.
    pub(super) fn cell_source(&self) -> Option<Range<usize>> {
        let caret = self.viewer.selected_cell()?;
        let doc = self.viewer.document();
        let block = doc.blocks.get(caret.block)?;
        let syntax = self.settings.borrow().syntax;
        self.sci.with_text(|text| Some(CellText::new(text, block, caret.row, caret.column, syntax)?.all()))
    }

    fn delete_in_cell(&self, text: Range<usize>) {
        if !text.is_empty() {
            self.edit_cell(|target, _| target.delete(text));
        }
    }

    /// The selected part of the cell's text.
    fn selected_in_cell(&self) -> Range<usize> {
        self.viewer.selected_cell().map_or(0..0, |at| at.anchor.min(at.caret)..at.anchor.max(at.caret))
    }

    /// Something was typed in the preview; `unit` is UTF-16.
    pub(super) fn typed_in_table(&self, unit: u16) {
        if !self.in_table() {
            return;
        }
        if (0xD800..0xDC00).contains(&unit) {
            return self.table.half.set(unit);
        }
        let half = self.table.half.take();
        let units = if (0xDC00..0xE000).contains(&unit) { vec![half, unit] } else { vec![unit] };
        let Ok(text) = String::from_utf16(&units) else { return };
        let Some(c) = text.chars().next().filter(|c| !c.is_control()) else { return };
        let caret = self.sci.selection();
        // Letters go in at the caret whatever is around them.
        if self.parsing.get() && c.is_alphanumeric() && caret.is_empty() && self.table.missing.get().is_none() {
            let end = caret.end + text.len();
            return self.edit_table(Change { range: caret, text, select: end..end });
        }
        self.insert_in_cell(&cells::clean(&text));
    }

    /// Handles keys while the caret is in a table of the preview. Returns true if it did.
    pub(super) fn table_key(&self, message: &MSG) -> bool {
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
        if !self.in_table() {
            return false;
        }
        if !self.notice.borrow().is_empty() {
            self.notify("");
        }
        let command = match key {
            VK_LEFT if alt && !control => cmd::COLUMN_LEFT,
            VK_RIGHT if alt && !control => cmd::COLUMN_RIGHT,
            // Ctrl and Alt together type a character on many keyboards.
            _ if alt => return false,
            VK_X if control && !shift => cmd::CUT,
            VK_C if control && !shift => cmd::COPY,
            VK_V if control && !shift => cmd::PASTE,
            VK_A if control && !shift => cmd::SELECT_ALL,
            VK_INSERT if control => cmd::COPY,
            VK_INSERT if shift => cmd::PASTE,
            VK_DELETE if shift => cmd::CUT,
            VK_RETURN if control => cmd::ROW_BELOW,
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
            VK_BACK | VK_DELETE => {
                self.wait_for_preview();
                let selected = self.selected_in_cell();
                let other = self.viewer.step(key == VK_DELETE, control).unwrap_or(selected.start);
                let range = if !selected.is_empty() {
                    selected
                } else {
                    selected.start.min(other)..selected.start.max(other)
                };
                self.delete_in_cell(range);
            }
            VK_TAB if !control => self.next_cell(!shift, true),
            VK_RETURN if shift => self.insert_in_cell("<br>"),
            VK_RETURN => self.cell_below(),
            VK_ESCAPE => {
                self.leave_table();
                self.focus_document();
            }
            _ => return false,
        }
        true
    }

    fn move_caret(&self, key: VIRTUAL_KEY, control: bool, shift: bool) {
        let Some(from) = self.viewer.selected_cell() else { return };
        let to = |caret: usize| Caret { anchor: if shift { from.anchor } else { caret }, caret, ..from };
        let selected = from.anchor != from.caret && !shift;
        match key {
            VK_LEFT if selected => self.go_to(to(from.anchor.min(from.caret)), false),
            VK_RIGHT if selected => self.go_to(to(from.anchor.max(from.caret)), false),
            VK_LEFT | VK_RIGHT => match self.viewer.step(key == VK_RIGHT, control) {
                Some(caret) => self.go_to(to(caret), false),
                None if shift => {}
                None => self.next_cell(key == VK_RIGHT, false),
            },
            VK_UP | VK_DOWN => match self.viewer.line_step(key == VK_DOWN) {
                Some(found) if (found.row, found.column) == (from.row, from.column) => {
                    self.go_to(to(found.caret), true);
                }
                Some(found) if !shift => self.go_to(found, true),
                _ => {}
            },
            VK_HOME => self.go_to(to(0), false),
            _ => self.go_to(to(self.text_len(from.row, from.column)), false),
        }
    }

    /// The number of rows and columns of the table with the caret.
    fn table_size(&self, block: usize) -> (usize, usize) {
        match self.viewer.document().blocks.get(block) {
            Some(Block { kind: Kind::Table { align, rows }, .. }) => (rows.len(), align.len()),
            _ => (0, 0),
        }
    }

    fn text_len(&self, row: usize, column: usize) -> usize {
        let Some(caret) = self.viewer.selected_cell() else { return 0 };
        match self.viewer.document().blocks.get(caret.block) {
            Some(Block { kind: Kind::Table { rows, .. }, .. }) => {
                rows.get(row).and_then(|row| row.get(column)).map_or(0, |cell| cell.rich.text.len())
            }
            _ => 0,
        }
    }

    /// Goes to the end of the next cell, or of the one before. An arrow to the right goes to the
    /// start. With Tab, the last cell is followed by a new row.
    fn next_cell(&self, forward: bool, by_tab: bool) {
        self.wait_for_preview();
        let Some(from) = self.viewer.selected_cell() else { return };
        let (rows, columns) = self.table_size(from.block);
        let index = from.row * columns + from.column;
        let to = if forward { index + 1 } else { index.wrapping_sub(1) };
        if to < rows * columns {
            let (row, column) = (to / columns, to % columns);
            let caret = if forward && !by_tab { 0 } else { self.text_len(row, column) };
            self.go_to(Caret { row, column, anchor: caret, caret, ..from }, false);
        } else if forward && by_tab {
            self.change_table_at(Action::RowBelow, from.row, 0);
        }
    }

    fn cell_below(&self) {
        self.wait_for_preview();
        let Some(from) = self.viewer.selected_cell() else { return };
        if from.row + 1 < self.table_size(from.block).0 {
            let caret = self.text_len(from.row + 1, from.column);
            self.go_to(Caret { row: from.row + 1, anchor: caret, caret, ..from }, false);
        } else {
            self.change_table(Action::RowBelow);
        }
    }

    fn change_table(&self, action: Action) {
        self.wait_for_preview();
        if let Some(caret) = self.viewer.selected_cell() {
            self.change_table_at(action, caret.row, caret.column);
        }
    }

    fn change_table_at(&self, action: Action, row: usize, column: usize) {
        let Some(caret) = self.viewer.selected_cell() else { return };
        let doc = self.viewer.document();
        let at = self.sci_caret().1;
        let change = self.sci.with_text(|text| {
            let change = table::apply(text, &doc.blocks[caret.block], row, column, at, action)?;
            let same = text[change.range.clone()] == change.text;
            Some(if same { Change { range: 0..0, text: String::new(), ..change } } else { change })
        });
        if let Some(change) = change {
            self.table.missing.set(None);
            self.edit_table(change);
        }
    }

    /// Adds or removes marks around the selection, or around the word at the caret.
    fn toggle_mark_in_cell(&self, mark: &str) {
        self.edit_cell(|target, selection| target.toggle_mark(selection, mark));
    }

    /// Runs a command for the table with the caret. Returns false for commands that have nothing
    /// to do with it.
    pub(super) fn table_command(&self, command: u16) -> bool {
        if matches!(command, cmd::UNDO | cmd::REDO) && (self.in_table() || self.view() == View::Preview) {
            let message = if command == cmd::UNDO { SCI_UNDO } else { SCI_REDO };
            self.wait_for_preview();
            self.while_changing(|| {
                self.sci.send(message, 0, 0);
            });
            return true;
        }
        if !self.in_table() {
            return false;
        }
        match command {
            cmd::COPY | cmd::CUT => {
                self.wait_for_preview();
                clipboard::copy(self.hwnd, &self.viewer.selected_text());
                if command == cmd::CUT {
                    self.delete_in_cell(self.selected_in_cell());
                }
            }
            cmd::PASTE => {
                if !self.paste_files_or_picture()
                    && let Some(text) = clipboard::text(self.hwnd)
                {
                    self.insert_in_cell(&cells::clean(&text));
                }
            }
            cmd::DELETE => {
                self.wait_for_preview();
                self.delete_in_cell(self.selected_in_cell());
            }
            cmd::SELECT_ALL => {
                self.wait_for_preview();
                if let Some(at) = self.viewer.selected_cell() {
                    self.go_to(Caret { anchor: 0, caret: self.text_len(at.row, at.column), ..at }, false);
                }
            }
            cmd::BOLD => self.toggle_mark_in_cell("**"),
            cmd::ITALIC => self.toggle_mark_in_cell("*"),
            cmd::STRIKE => self.toggle_mark_in_cell("~~"),
            cmd::CODE => self.toggle_mark_in_cell("`"),
            cmd::LINK => {
                // Completes the row first if the cell is missing.
                self.insert_nothing();
                self.edit_link();
            }
            cmd::IMAGE => self.choose_picture(),
            cmd::TABLE => self.insert_table_after(),
            cmd::MOVE_UP => self.change_table(Action::RowUp),
            cmd::MOVE_DOWN => self.change_table(Action::RowDown),
            cmd::ROW_ABOVE => self.change_table(Action::RowAbove),
            cmd::ROW_BELOW => self.change_table(Action::RowBelow),
            cmd::ROW_DELETE => self.change_table(Action::DeleteRow),
            cmd::COLUMN_BEFORE => self.change_table(Action::ColumnBefore),
            cmd::COLUMN_AFTER => self.change_table(Action::ColumnAfter),
            cmd::COLUMN_LEFT => self.change_table(Action::ColumnLeft),
            cmd::COLUMN_RIGHT => self.change_table(Action::ColumnRight),
            cmd::COLUMN_DELETE => self.change_table(Action::DeleteColumn),
            cmd::TABLE_TIDY => self.change_table(Action::Tidy),
            cmd::TABLE_COPY => self.copy_table(),
            cmd::TABLE_DELETE => self.delete_table(),
            // These turn whole lines into something else, which can't be done in a cell.
            cmd::BULLETS | cmd::NUMBERS | cmd::TASKS | cmd::QUOTE | cmd::CODE_BLOCK | cmd::RULE | cmd::FOOTNOTE
            | cmd::DUPLICATE => {}
            other if (cmd::HEADING..=cmd::HEADING + 6).contains(&other) => {}
            other if (cmd::ALERT..cmd::ALERT + ALERTS.len() as u16).contains(&other) => {}
            // Searching selects what it finds in the editor.
            cmd::FIND | cmd::REPLACE | cmd::FIND_NEXT | cmd::FIND_PREVIOUS => {
                self.leave_table();
                return false;
            }
            _ => return false,
        }
        true
    }

    fn insert_nothing(&self) {
        self.edit_cell(|_, selection| Change { select: selection.clone(), range: 0..0, text: String::new() });
        self.wait_for_preview();
    }

    fn copy_table(&self) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.selected_cell() else { return };
        let doc = self.viewer.document();
        clipboard::copy(self.hwnd, &self.sci.with_text(|text| table::markdown(text, &doc.blocks[caret.block])));
    }

    fn delete_table(&self) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.selected_cell() else { return };
        let doc = self.viewer.document();
        let change = self.sci.with_text(|text| table::delete(text, &doc.blocks[caret.block]));
        self.leave_table();
        self.edit_table(change);
    }

    fn insert_table_after(&self) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.selected_cell() else { return };
        let doc = self.viewer.document();
        let table = doc.blocks[caret.block].src.clone();
        let end = table.start + self.sci.text_in(table.clone()).trim_end().len();
        self.table.missing.set(None);
        self.while_changing(|| {
            self.sci.select(end..end);
            self.insert_block(&blocks::new_table(self.eol()), blocks::TABLE_TITLE);
        });
    }

    /// Adds everything that can be done to the table with the caret.
    pub(super) fn add_table_items(&self, menu: &mut Menu) {
        let Some(at) = self.viewer.selected_cell() else { return };
        let (rows, columns) = self.table_size(at.block);
        let item = |menu: &mut Menu, command, text, action: Action| {
            menu.item(command, text, table::can(rows, columns, at.row, at.column, action), false);
        };
        item(menu, cmd::ROW_ABOVE, "Add row above", Action::RowAbove);
        item(menu, cmd::ROW_BELOW, "Add row below\tCtrl+Enter", Action::RowBelow);
        item(menu, cmd::COLUMN_BEFORE, "Add column before", Action::ColumnBefore);
        item(menu, cmd::COLUMN_AFTER, "Add column after", Action::ColumnAfter);
        menu.separator();
        item(menu, cmd::MOVE_UP, "Move row up\tAlt+Up", Action::RowUp);
        item(menu, cmd::MOVE_DOWN, "Move row down\tAlt+Down", Action::RowDown);
        item(menu, cmd::COLUMN_LEFT, "Move column left\tAlt+Left", Action::ColumnLeft);
        item(menu, cmd::COLUMN_RIGHT, "Move column right\tAlt+Right", Action::ColumnRight);
        menu.separator();
        item(menu, cmd::ROW_DELETE, "Delete row", Action::DeleteRow);
        item(menu, cmd::COLUMN_DELETE, "Delete column", Action::DeleteColumn);
        menu.separator();
        menu.item(cmd::TABLE_COPY, "Copy table", true, false);
        menu.item(cmd::TABLE_TIDY, "Tidy up the markdown", true, false);
        menu.separator();
        menu.item(cmd::TABLE_DELETE, "Delete table", true, false);
    }

    /// A button of the bar above the table was pressed.
    pub(super) fn table_button(&self, button: usize, place: LPARAM) {
        if !self.in_table() {
            return;
        }
        match button {
            BAR_MORE => {
                self.wait_for_preview();
                let mut point = POINT { x: place.0 as i16 as i32, y: (place.0 >> 16) as i16 as i32 };
                unsafe {
                    let _ = ClientToScreen(self.viewer.hwnd, &mut point);
                }
                let Ok(mut menu) = Menu::new() else { return };
                self.add_table_items(&mut menu);
                if let Some(command) = menu.show(self.hwnd, point.x, point.y, self.theme.get()) {
                    self.command(command);
                }
            }
            BAR_DELETE => self.command(cmd::TABLE_DELETE),
            0 => self.change_table(Action::Align(Align::Left)),
            1 => self.change_table(Action::Align(Align::Center)),
            _ => self.change_table(Action::Align(Align::Right)),
        }
    }
}
