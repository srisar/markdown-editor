//! The caret in a table cell, and the bar above the table.
//!
//! The text itself is changed elsewhere: this shows where typing goes and reports clicks.
use super::*;

/// Sent to the owner after a click or a selection; `wparam` says whether it was in a table cell.
pub const WM_VIEWER_PRESSED: u32 = WM_APP + 13;
/// Sent to the owner before a click is handled, so that it can bring the preview up to date.
pub const WM_VIEWER_PRESSING: u32 = WM_APP + 16;
/// Sent to the owner for a button of the table bar: `wparam` is its number in `BUTTONS`, and
/// `lparam` the place for a menu below it, in window coordinates.
pub const WM_VIEWER_TABLE: u32 = WM_APP + 14;

/// Sent to the owner for each character typed in a table cell; `wparam` is a UTF-16 unit.
pub const WM_VIEWER_TYPED: u32 = WM_APP + 15;

pub const BAR_MORE: usize = 3;
pub const BAR_DELETE: usize = 4;
/// Icons from Windows' icon font, and widths. "More actions" has text as well.
const BUTTONS: [(&str, f32); 5] =
    [("\u{E8E4}", 30.0), ("\u{E8E3}", 30.0), ("\u{E8E2}", 30.0), ("\u{E712}", 118.0), ("\u{E74D}", 30.0)];
const BAR_HEIGHT: f32 = 32.0;
/// Room between the bar and the table.
const BAR_GAP: f32 = 4.0;
pub(super) const BAR_ROOM: f32 = BAR_HEIGHT + BAR_GAP;
pub(super) const BLINK: usize = 2;

pub(super) struct Editing {
    pub block: usize,
    pub run: usize,
    /// Spaces after the text, which markdown leaves out but typing needs.
    pub spaces: usize,
    column: usize,
    visible: bool,
    /// Where the caret started when moving up and down.
    goal: Option<f32>,
    /// The button of the bar under the mouse.
    hot: Option<usize>,
}

/// Where the caret and the other end of the selection are in a cell, in bytes of its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub block: usize,
    pub row: usize,
    pub column: usize,
    pub anchor: usize,
    pub caret: usize,
}

fn cell_of(doc: &Document, block: usize, run: usize) -> Option<(&Cell, usize, usize)> {
    let Kind::Table { align, rows } = &doc.blocks.get(block)?.kind else { return None };
    let (row, column) = (run / align.len().max(1), run % align.len().max(1));
    Some((rows.get(row)?.get(column)?, row, column))
}

/// Beyond the end of the text are spaces, one unit each.
fn units_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].encode_utf16().count() + byte.saturating_sub(text.len())
}

fn bytes_of(text: &str, units: usize) -> usize {
    byte_offset(text, units) + units.saturating_sub(text.encode_utf16().count())
}

fn holds(area: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= area.left && x < area.right && y >= area.top && y < area.bottom
}

fn focused(hwnd: HWND) -> bool {
    unsafe { GetFocus() == hwnd }
}

impl State {
    /// Keeps the caret where it was in a new document, until its new place is known.
    pub(super) fn move_editing(&mut self, from: usize, to: usize) {
        let Some(mut editing) = self.editing.take() else { return };
        let block = if editing.block >= from { (editing.block + to).saturating_sub(from) } else { editing.block };
        if let Some((cell, _, column)) = cell_of(&self.doc, block, editing.run) {
            let last = cell.rich.text.encode_utf16().count() + editing.spaces;
            let at = |pos: Pos| Pos { block, run: editing.run, offset: pos.offset.min(last) };
            self.selection = (at(self.selection.0), at(self.selection.1));
            (editing.block, editing.column) = (block, column);
            self.editing = Some(editing);
        } else {
            self.selection = Default::default();
        }
    }

    /// The cell at a point: its block and run.
    pub(super) fn cell_at(&mut self, x: f32, y: f32) -> Option<(usize, usize)> {
        let left = self.column_x();
        self.walk(|state, index, top, height| {
            if y >= top + height {
                return None;
            }
            let laid = state.entries[index].laid.as_ref();
            let found = laid.and_then(|laid| laid.cells.iter().position(|cell| holds(cell, x - left, y - top)));
            Some(found.map(|run| (index, run)))
        })?
    }

    /// Where a position is, relative to its block: left, top and height.
    fn caret_area(&mut self, pos: Pos) -> Option<(f32, f32, f32)> {
        self.measure(pos.block);
        let run = self.entries[pos.block].laid.as_ref()?.runs.get(pos.run)?;
        let (mut x, mut y) = (0.0, 0.0);
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        unsafe { run.layout.HitTestTextPosition(pos.offset as u32, false, &mut x, &mut y, &mut hit).ok()? };
        Some((run.x + x, run.y + y, hit.height))
    }

    /// The top of a block in the view. Only for blocks that are on screen or just above.
    fn top_of(&mut self, block: usize) -> Option<f32> {
        let mut top = -self.offset;
        if block < self.anchor {
            for index in block..self.anchor {
                top -= self.measure(index);
            }
            return Some(top);
        }
        for index in self.anchor..block {
            top += self.measure(index);
            if top > self.height {
                return None;
            }
        }
        Some(top)
    }

    /// Scrolls just enough to show the caret.
    fn reveal(&mut self) {
        let Some(Editing { block, .. }) = self.editing else { return };
        let Some((_, y, height)) = self.caret_area(self.selection.1) else { return };
        if block + 50 < self.anchor || self.top_of(block).is_none() {
            (self.anchor, self.offset) = (block, y - self.height / 2.0);
            return self.settle();
        }
        let top = self.top_of(block).unwrap_or(0.0) + y;
        // The bar can cover the top of the view.
        let (above, below) = (BAR_HEIGHT + 12.0, self.height - 16.0);
        if top < above {
            self.offset -= above - top;
        } else if top + height > below {
            self.offset += (top + height - below).min(top - above);
        } else {
            return;
        }
        self.settle();
    }

    /// The buttons of the table bar in the view, and the whole bar.
    fn bar(&mut self) -> Option<(D2D_RECT_F, [D2D_RECT_F; BUTTONS.len()])> {
        let block = self.editing.as_ref()?.block;
        let top = self.top_of(block)?;
        let left = self.column_x();
        let cells = &self.entries[block].laid.as_ref()?.cells;
        let (first, last) = (cells.first()?, cells.last()?);
        if top + last.bottom < BAR_HEIGHT || top + first.top > self.height {
            return None;
        }
        let y = (top + first.top - BAR_HEIGHT - BAR_GAP).max(0.0);
        let least: f32 = BUTTONS.iter().map(|(_, width)| width).sum::<f32>() + 16.0;
        let width = (last.right - first.left).max(least);
        let bar = rect(left + first.left, y, width, BAR_HEIGHT);
        let mut x = bar.left + 3.0;
        let mut areas = [bar; BUTTONS.len()];
        for (index, (_, width)) in BUTTONS.iter().enumerate() {
            if index == BAR_MORE {
                x = bar.right - 3.0 - BUTTONS[BAR_MORE..].iter().map(|(_, width)| width).sum::<f32>();
            }
            areas[index] = rect(x, y + 3.0, *width, BAR_HEIGHT - 6.0);
            x += width;
        }
        Some((bar, areas))
    }

    pub(super) fn button_at(&mut self, x: f32, y: f32) -> Option<(usize, D2D_RECT_F)> {
        let (_, areas) = self.bar()?;
        areas.into_iter().enumerate().find(|(_, area)| holds(area, x, y))
    }

    pub(super) fn on_bar(&mut self, x: f32, y: f32) -> bool {
        self.bar().is_some_and(|(bar, _)| holds(&bar, x, y))
    }

    /// Draws the border of the cell with the caret, the caret, and the bar.
    pub(super) fn draw_editing(&mut self, target: &ID2D1HwndRenderTarget) -> Result<()> {
        let Some(Editing { block, run, column, visible, hot, .. }) = self.editing else { return Ok(()) };
        let Some(top) = self.top_of(block) else { return Ok(()) };
        let left = self.column_x();
        self.measure(block);
        let theme = self.gfx.theme;
        let fill = |state: &State, area: D2D_RECT_F, colour: u32| {
            if let Some(brush) = state.gfx.brush(colour) {
                unsafe { target.FillRectangle(&area, &brush) };
            }
        };
        let cell = self.entries[block].laid.as_ref().and_then(|laid| laid.cells.get(run)).copied();
        if let (Some(cell), Some(brush)) = (cell, self.gfx.brush(theme.accent)) {
            let area = D2D_RECT_F {
                left: left + cell.left + 0.5,
                top: top + cell.top + 0.5,
                right: left + cell.right - 0.5,
                bottom: top + cell.bottom + 0.5,
            };
            unsafe { target.DrawRectangle(&area, &brush, 1.0, None) };
        }
        if visible
            && focused(self.hwnd)
            && let Some((x, y, height)) = self.caret_area(self.selection.1)
        {
            let pixel = 96.0 / self.gfx.dpi;
            let x = ((left + x) / pixel).round() * pixel;
            fill(self, rect(x, top + y + 1.0, (1.5 / pixel).round() * pixel, height - 2.0), theme.text);
        }

        let Some((bar, areas)) = self.bar() else { return Ok(()) };
        // It covers part of the text above the table, so it has to look like it floats.
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: bar.left + 0.5, top: bar.top + 0.5, right: bar.right - 0.5, bottom: bar.bottom - 0.5 },
            radiusX: 5.0,
            radiusY: 5.0,
        };
        if let (Some(back), Some(border)) = (self.gfx.brush(theme.bar), self.gfx.brush(theme.border)) {
            unsafe {
                target.FillRoundedRectangle(&shape, &back);
                target.DrawRoundedRectangle(&shape, &border, 1.0, None);
            }
        }
        let align = match &self.doc.blocks[block].kind {
            Kind::Table { align, .. } => align.get(column).copied().unwrap_or(Align::Left),
            _ => Align::Left,
        };
        for (index, (icon, _)) in BUTTONS.iter().enumerate() {
            let area = &areas[index];
            let back = if hot == Some(index) {
                Some(theme.hover)
            } else {
                (index == align as usize).then_some(theme.pressed)
            };
            if let Some(brush) = back.and_then(|colour| self.gfx.brush(colour)) {
                let shape = D2D1_ROUNDED_RECT { rect: *area, radiusX: 4.0, radiusY: 4.0 };
                unsafe { target.FillRoundedRectangle(&shape, &brush) };
            }
            let mut x = area.left + 7.0;
            if index == BAR_MORE {
                let format = self.gfx.interface(w!("Segoe UI"), 13.0)?;
                x += self.write(target, "More actions", &format, x, area)? + 6.0;
            }
            let format = self.gfx.interface(self.gfx.icon_font, 15.0)?;
            self.write(target, icon, &format, x, area)?;
        }
        Ok(())
    }

    /// Writes a word of the interface in the middle of `area`'s height. Returns its width.
    fn write(
        &self, target: &ID2D1HwndRenderTarget, text: &str, format: &IDWriteTextFormat, x: f32, area: &D2D_RECT_F,
    ) -> Result<f32> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe { self.gfx.dwrite.CreateTextLayout(&units, format, 400.0, 100.0)? };
        let size = metrics(&layout);
        if let Some(brush) = self.gfx.brush(self.gfx.theme.text) {
            let origin = Vector2 { x, y: (area.top + area.bottom - size.height) / 2.0 };
            unsafe { target.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE) };
        }
        Ok(size.width)
    }

    /// The caret or selection, if it is all in one cell.
    fn selected_cell(&self) -> Option<Caret> {
        let (anchor, caret) = self.selection;
        if (anchor.block, anchor.run) != (caret.block, caret.run) {
            return None;
        }
        let (cell, row, column) = cell_of(&self.doc, caret.block, caret.run)?;
        let at = |pos: Pos| bytes_of(&cell.rich.text, pos.offset);
        Some(Caret { block: caret.block, row, column, anchor: at(anchor), caret: at(caret) })
    }
}

impl Gfx {
    fn interface(&self, font: PCWSTR, size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            self.dwrite.CreateTextFormat(
                font, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""),
            )
        }
    }
}

impl Viewer {
    pub fn document(&self) -> Arc<Document> {
        self.state.borrow().doc.clone()
    }

    pub fn selected_cell(&self) -> Option<Caret> {
        self.state.borrow().selected_cell()
    }

    /// Shows the caret in a cell, or stops editing.
    pub fn set_caret(&self, caret: Option<Caret>) {
        let goal = self.state.borrow_mut().editing.as_mut().and_then(|editing| editing.goal.take());
        self.show_caret(caret, goal);
    }

    fn show_caret(&self, caret: Option<Caret>, goal: Option<f32>) {
        let caret = caret.and_then(|caret| {
            let state = self.state.borrow();
            let Kind::Table { align, rows } = &state.doc.blocks.get(caret.block)?.kind else { return None };
            let text = &rows.get(caret.row)?.get(caret.column)?.rich.text;
            let at = |byte: usize| Pos {
                block: caret.block,
                run: caret.row * align.len() + caret.column,
                offset: units_of(text, byte),
            };
            Some((caret, at(caret.anchor), at(caret.caret), caret.anchor.max(caret.caret).saturating_sub(text.len())))
        });
        self.update(|state| {
            let before = state.editing.take();
            let had = before.as_ref().filter(|editing| editing.spaces > 0).map(|editing| (editing.block, editing.run, editing.spaces));
            let hot = before.as_ref().and_then(|editing| editing.hot);
            let has = caret.as_ref().filter(|caret| caret.3 > 0).map(|(_, _, at, spaces)| (at.block, at.run, *spaces));
            if had != has {
                for (block, ..) in had.into_iter().chain(has) {
                    let spaced = had.filter(|(at, ..)| *at == block).map(|(_, run, _)| run);
                    state.keep_table(block, spaced);
                }
            }
            if let Some((caret, anchor, at, spaces)) = caret {
                state.selection = (anchor, at);
                state.editing =
                    Some(Editing { block: at.block, run: at.run, spaces, column: caret.column, visible: true, goal, hot });
                state.reveal();
            } else if before.is_some() && state.selected_cell().is_some() {
                state.selection = Default::default();
            }
        });
        let (editing, area) = {
            let mut state = self.state.borrow_mut();
            let pos = state.selection.1;
            let editing = state.editing.is_some();
            (editing, if editing { state.caret_in_view(pos) } else { None })
        };
        unsafe {
            let _ = KillTimer(Some(self.hwnd), BLINK);
            if !editing {
                let _ = DestroyCaret();
                return;
            }
            let time = GetCaretBlinkTime();
            if time != u32::MAX && time > 0 {
                SetTimer(Some(self.hwnd), BLINK, time, None);
            }
            // Windows' own caret stays invisible, but tells magnifiers where typing goes.
            if let Some(area) = area
                && focused(self.hwnd)
            {
                let _ = CreateCaret(self.hwnd, None, 1, area.bottom - area.top);
                let _ = SetCaretPos(area.left, area.top);
            }
        }
    }

    /// Where the caret is, in pixels of the window.
    pub fn caret_place(&self) -> Option<RECT> {
        let mut state = self.state.borrow_mut();
        let pos = state.selection.1;
        state.editing.as_ref()?;
        state.caret_in_view(pos)
    }

    pub(super) fn blink(&self) {
        self.update(|state| {
            if let Some(editing) = &mut state.editing {
                editing.visible = !editing.visible;
            }
        });
    }

    /// Notes which button of the bar the mouse is over.
    pub(super) fn hover(&self, x: f32, y: f32) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let hot = state.button_at(x, y).map(|(index, _)| index);
            match &mut state.editing {
                Some(editing) if editing.hot != hot => {
                    editing.hot = hot;
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.update(|_| ());
        }
    }

    /// To be called before a click is matched with what is shown.
    pub(super) fn about_to_press(&self) {
        unsafe {
            SendMessageW(self.owner, WM_VIEWER_PRESSING, None, None);
        }
    }

    pub(super) fn button_pressed(&self, index: usize, area: D2D_RECT_F) {
        let scale = self.state.borrow().gfx.dpi / 96.0;
        let (x, y) = ((area.left * scale) as i32, (area.bottom * scale) as i32);
        let place = LPARAM((y << 16 | x & 0xFFFF) as isize);
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_VIEWER_TABLE, WPARAM(index), place);
        }
    }

    pub(super) fn pressed(&self, in_cell: bool) {
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_VIEWER_PRESSED, WPARAM(in_cell as usize), LPARAM(0));
        }
    }

    /// The place one letter or word from the caret, in bytes. `None` at the end of the cell.
    pub fn step(&self, forward: bool, by_word: bool) -> Option<usize> {
        let state = self.state.borrow();
        let caret = state.selected_cell()?;
        let (cell, ..) = cell_of(&state.doc, caret.block, state.selection.1.run)?;
        let text = &cell.rich.text;
        if caret.caret > text.len() || (forward && caret.caret == text.len()) {
            // Among the spaces after the text.
            let spaces = state.editing.as_ref().map_or(0, |editing| editing.spaces);
            let to = if forward { caret.caret + 1 } else { caret.caret - 1 };
            return (to <= text.len() + spaces).then_some(to).map(|to| cell.rich.snap(to, forward));
        }
        if by_word {
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            return if forward {
                let rest = &text[caret.caret..];
                let skip = |rest: &str| rest.trim_start_matches(char::is_whitespace).len();
                let word = rest.trim_start_matches(is_word);
                let word = if word.len() == rest.len() { rest.trim_start_matches(|c| !is_word(c)) } else { word };
                (!rest.is_empty()).then(|| text.len() - skip(word))
            } else {
                let rest = text[..caret.caret].trim_end();
                let word = rest.trim_end_matches(is_word);
                let word = if word.len() == rest.len() { rest.trim_end_matches(|c| !is_word(c)) } else { word };
                (caret.caret > 0).then_some(word.len())
            };
        }
        // Several characters can make up one letter, such as an emoji with a skin colour.
        let run = state.entries.get(caret.block)?.laid.as_ref()?.runs.get(state.selection.1.run)?;
        let mut count = 0;
        let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); text.len() + 64];
        unsafe { run.layout.GetClusterMetrics(Some(&mut clusters), &mut count).ok()? };
        let at = state.selection.1.offset;
        let (mut start, mut found) = (0, None);
        for cluster in &clusters[..(count as usize).min(clusters.len())] {
            let end = start + cluster.length as usize;
            if forward && end > at {
                found = Some(end);
                break;
            }
            if !forward && end >= at && start < at {
                found = Some(start);
                break;
            }
            start = end;
        }
        found.map(|units| cell.rich.snap(bytes_of(text, units), forward))
    }

    /// The place a line below or above the caret, in the same cell or the next one. The caret
    /// tries to stay at the same distance from the left.
    pub fn line_step(&self, down: bool) -> Option<Caret> {
        let mut state = self.state.borrow_mut();
        let pos = state.selection.1;
        let (x, y, height) = state.caret_area(pos)?;
        let x = state.editing.as_ref().and_then(|editing| editing.goal).unwrap_or(x);
        let columns = match &state.doc.blocks[pos.block].kind {
            Kind::Table { align, .. } => align.len(),
            _ => return None,
        };
        let laid = state.entries[pos.block].laid.as_ref()?;
        let place = |run: usize, y: f32| {
            let Run { layout, x: left, .. } = laid.runs.get(run)?;
            let (mut trailing, mut inside) = Default::default();
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            unsafe { layout.HitTestPoint(x - left, y, &mut trailing, &mut inside, &mut hit).ok()? };
            Some(hit.textPosition as usize + if trailing.as_bool() { hit.length as usize } else { 0 })
        };
        let run = &laid.runs[pos.run];
        let inside = y - run.y + if down { height * 1.5 } else { -height * 0.5 };
        let size = metrics(&run.layout).height;
        let (run, offset) = if inside >= 0.0 && inside < size {
            (pos.run, place(pos.run, inside)?)
        } else if down {
            (pos.run + columns, place(pos.run + columns, 1.0)?)
        } else {
            let above = pos.run.checked_sub(columns)?;
            (above, place(above, metrics(&laid.runs[above].layout).height - 1.0)?)
        };
        let (cell, row, column) = cell_of(&state.doc, pos.block, run)?;
        let caret = bytes_of(&cell.rich.text, offset).min(cell.rich.text.len());
        let found = Caret { block: pos.block, row, column, anchor: caret, caret };
        if let Some(editing) = &mut state.editing {
            editing.goal = Some(x);
        }
        Some(found)
    }

    /// As `set_caret`, but remembers where moving up and down started.
    pub fn set_caret_after_line_step(&self, caret: Caret) {
        let goal = self.state.borrow().editing.as_ref().and_then(|editing| editing.goal);
        self.show_caret(Some(caret), goal);
    }
}

impl State {
    fn caret_in_view(&mut self, pos: Pos) -> Option<RECT> {
        let (x, y, height) = self.caret_area(pos)?;
        let top = self.top_of(pos.block)? + y;
        let left = self.column_x() + x;
        let scale = self.gfx.dpi / 96.0;
        let pixels = |at: f32| (at * scale).round() as i32;
        Some(RECT { left: pixels(left), top: pixels(top), right: pixels(left) + 1, bottom: pixels(top + height) })
    }
}

/// The font that Windows' own icons are in; Windows 10 has it under an older name.
pub(super) fn icon_font(dwrite: &IDWriteFactory) -> PCWSTR {
    let mut found = windows::core::BOOL(0);
    let mut fonts = None;
    unsafe {
        if dwrite.GetSystemFontCollection(&mut fonts, false).is_ok()
            && let Some(fonts) = fonts
        {
            let _ = fonts.FindFamilyName(w!("Segoe Fluent Icons"), &mut 0, &mut found);
        }
    }
    if found.as_bool() { w!("Segoe Fluent Icons") } else { w!("Segoe MDL2 Assets") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_go_both_ways() {
        let text = "aé😀b";
        for (byte, units) in [(0, 0), (1, 1), (3, 2), (7, 4), (8, 5), (9, 6), (11, 8)] {
            assert_eq!((units_of(text, byte), bytes_of(text, units)), (units, byte));
        }
    }
}
