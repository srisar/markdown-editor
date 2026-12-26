//! What the preview's caret can do in tables, apart from typing.
use mdcore::edit::Change;
use mdcore::model::{Align, Block, Kind};
use mdcore::table::{self, Action};

use super::*;
use crate::viewer::{BAR_DELETE, BAR_MORE, Caret};

impl App {
    /// Whether the source has nothing at all for the cell with the caret.
    pub(super) fn is_missing(&self) -> bool {
        let Some(caret) = self.viewer.caret() else { return false };
        match self.viewer.document().blocks.get(caret.block) {
            Some(Block { kind: Kind::Table { rows, .. }, .. }) => rows[caret.row][caret.column].missing,
            _ => false,
        }
    }

    /// The number of rows and columns of the table with the caret.
    fn table_size(&self, block: usize) -> (usize, usize) {
        match self.viewer.document().blocks.get(block) {
            Some(Block { kind: Kind::Table { align, rows }, .. }) => (rows.len(), align.len()),
            _ => (0, 0),
        }
    }

    pub(super) fn text_len(&self, row: usize, column: usize) -> usize {
        let Some(caret) = self.viewer.caret() else { return 0 };
        match self.viewer.document().blocks.get(caret.block) {
            Some(Block { kind: Kind::Table { rows, .. }, .. }) => {
                rows.get(row).and_then(|row| row.get(column)).map_or(0, |cell| cell.rich.text.len())
            }
            _ => 0,
        }
    }

    /// Goes to the end of the next cell, or of the one before. An arrow to the right goes to the
    /// start. With Tab, the last cell is followed by a new row. Returns false if there is no other cell.
    pub(super) fn next_cell(&self, forward: bool, by_tab: bool) -> bool {
        self.wait_for_preview();
        let Some(from) = self.viewer.caret() else { return false };
        let (rows, columns) = self.table_size(from.block);
        let index = from.row * columns + from.column;
        let to = if forward { index + 1 } else { index.wrapping_sub(1) };
        if to < rows * columns {
            let (row, column) = (to / columns, to % columns);
            let caret = if forward && !by_tab { 0 } else { self.text_len(row, column) };
            self.go_to(Caret { row, column, anchor: caret, caret, ..from }, false);
        } else if forward && by_tab {
            self.change_table_at(Action::RowBelow, from.row, 0);
        } else {
            return false;
        }
        true
    }

    pub(super) fn cell_below(&self) {
        self.wait_for_preview();
        let Some(from) = self.viewer.caret() else { return };
        if from.row + 1 < self.table_size(from.block).0 {
            let caret = self.text_len(from.row + 1, from.column);
            self.go_to(Caret { row: from.row + 1, anchor: caret, caret, ..from }, false);
        } else {
            self.change_table(Action::RowBelow);
        }
    }

    pub(super) fn change_table(&self, action: Action) {
        self.wait_for_preview();
        if let Some(caret) = self.viewer.caret() {
            self.change_table_at(action, caret.row, caret.column);
        }
    }

    fn change_table_at(&self, action: Action, row: usize, column: usize) {
        let Some(caret) = self.viewer.caret() else { return };
        let doc = self.viewer.document();
        let at = self.sci_caret().1;
        let change = self.sci.with_text(|text| {
            let change = table::apply(text, &doc.blocks[caret.block], row, column, at, action)?;
            let same = text[change.range.clone()] == change.text;
            Some(if same { Change { range: 0..0, text: String::new(), ..change } } else { change })
        });
        if let Some(change) = change {
            self.preview.missing.set(None);
            self.edit(change);
        }
    }

    /// Runs a command for the table with the caret. Returns false for commands that have nothing
    /// to do with it.
    pub(super) fn table_command(&self, command: u16) -> bool {
        match command {
            cmd::TABLE => self.insert_after_text(&blocks::new_table(self.eol()), blocks::TABLE_TITLE),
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
            _ => return false,
        }
        true
    }

    fn copy_table(&self) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.caret() else { return };
        let doc = self.viewer.document();
        clipboard::copy(self.hwnd, &self.sci.with_text(|text| table::markdown(text, &doc.blocks[caret.block])));
    }

    fn delete_table(&self) {
        self.wait_for_preview();
        let Some(caret) = self.viewer.caret() else { return };
        let doc = self.viewer.document();
        let change = self.sci.with_text(|text| table::delete(text, &doc.blocks[caret.block]));
        self.leave_preview();
        self.edit(change);
    }

    /// Adds everything that can be done to the table with the caret.
    pub(super) fn add_table_items(&self, menu: &mut Menu) {
        let Some(at) = self.viewer.caret() else { return };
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
