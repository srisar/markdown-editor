//! The caret in the text, the tables and the code.
//!
//! The text itself is changed elsewhere: this shows where typing goes and reports clicks.
use super::bar::{BAR_HEIGHT, has_bar};
use super::*;
use mdcore::listing::is_code;
use mdcore::model::is_empty_alert;

/// Sent to the owner after a click or a selection; `wparam` is one of `PRESSED_…`.
pub const WM_VIEWER_PRESSED: u32 = WM_APP + 13;
/// On something that can't be edited.
pub const PRESSED_OTHER: usize = 0;
/// On text or code, or in a cell of a table.
pub const PRESSED_TEXT: usize = 1;
/// Below the last block, or in an empty document.
pub const PRESSED_BELOW: usize = 2;
/// On the title of an alert.
pub const PRESSED_TITLE: usize = 3;
/// Sent to the owner before a click is handled, so that it can bring the preview up to date.
pub const WM_VIEWER_PRESSING: u32 = WM_APP + 16;
/// Sent to the owner for each character typed in the preview; `wparam` is a UTF-16 unit.
pub const WM_VIEWER_TYPED: u32 = WM_APP + 15;

pub(super) const BLINK: usize = 2;
/// How much code to show beside the caret after scrolling sideways.
const CARET_ROOM: f32 = 48.0;

pub(super) struct Editing {
    pub block: usize,
    pub run: usize,
    /// Spaces after the text, which markdown leaves out but typing needs.
    pub spaces: usize,
    pub column: usize,
    visible: bool,
    /// Where the caret started when moving up and down.
    goal: Option<f32>,
    /// The button of the bar under the mouse.
    pub hot: Option<usize>,
}

/// Where the caret and the other end of the selection are: in a cell, or in other text, which only
/// has row and column 0. `anchor` and `caret` are bytes of the text there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    /// The block of the other end of the selection. A selection in a cell stays there.
    pub from: usize,
    pub block: usize,
    pub row: usize,
    pub column: usize,
    pub anchor: usize,
    pub caret: usize,
}

impl Caret {
    pub fn is_empty(&self) -> bool {
        (self.from, self.anchor) == (self.block, self.caret)
    }
}

/// Text that the caret can go through.
#[derive(Clone, Copy)]
pub struct Editable<'a> {
    pub text: &'a str,
    /// Not for code, where every letter is one in the source.
    rich: Option<&'a Rich>,
}

impl Editable<'_> {
    /// Moves out of the middle of something that counts as one letter.
    pub fn snap(&self, offset: usize, forward: bool) -> usize {
        self.rich.map_or(offset, |rich| rich.snap(offset, forward))
    }
}

/// The text of a paragraph, heading or code block that can be edited, or of a cell. HTML can't.
pub fn text_at(block: &Block, row: usize, column: usize) -> Option<Editable<'_>> {
    let rich = match &block.kind {
        Kind::Table { rows, .. } => &rows.get(row)?.get(column)?.rich,
        Kind::Code { text, .. } if is_code(block) => return Some(Editable { text, rich: None }),
        _ => text_of(block)?,
    };
    Some(Editable { text: &rich.text, rich: Some(rich) })
}

/// Whether the caret can go to a block: to its text, or into an alert that has only its title.
pub fn can_type(doc: &Document, block: usize) -> bool {
    text_at(&doc.blocks[block], 0, 0).is_some() || is_empty_alert(&doc.blocks, block)
}

/// Whether a selection can go from one block to another: text outside of tables, or parts of the same
/// code. A block is joined with itself unless it is a table.
pub fn joined(doc: &Document, a: usize, b: usize) -> bool {
    if is_code(&doc.blocks[a]) {
        let is_part = |block: usize| matches!(doc.blocks[block].kind, Kind::Code { first: false, .. });
        return (a.min(b) + 1..=a.max(b)).all(is_part);
    }
    text_of(&doc.blocks[a]).is_some() && text_of(&doc.blocks[b]).is_some()
}

/// The text of a paragraph or heading that can be edited.
pub fn text_of(block: &Block) -> Option<&Rich> {
    match &block.kind {
        Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => {
            Some(rich).filter(|rich| rich.text.is_empty() || !rich.pieces.is_empty())
        }
        _ => None,
    }
}

/// The text of a run, with its row and column.
fn run_of(doc: &Document, block: usize, run: usize) -> Option<(Editable<'_>, usize, usize)> {
    let block = doc.blocks.get(block)?;
    let (row, column) = match &block.kind {
        Kind::Table { align, .. } => (run / align.len().max(1), run % align.len().max(1)),
        _ => (0, 0),
    };
    Some((text_at(block, row, column)?, row, column))
}

/// Beyond the end of the text are spaces, one unit each.
fn units_of(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].encode_utf16().count() + byte.saturating_sub(text.len())
}

fn bytes_of(text: &str, units: usize) -> usize {
    byte_offset(text, units) + units.saturating_sub(text.encode_utf16().count())
}

pub(super) fn holds(area: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= area.left && x < area.right && y >= area.top && y < area.bottom
}

fn focused(hwnd: HWND) -> bool {
    unsafe { GetFocus() == hwnd }
}

impl State {
    /// Keeps the caret where it was in a new document, until its new place is known.
    pub(super) fn move_editing(&mut self, from: usize, to: usize) {
        let Some(mut editing) = self.editing.take() else { return };
        let moved = |block: usize| if block >= from { (block + to).saturating_sub(from) } else { block };
        let last = |pos: Pos| Some(run_of(&self.doc, moved(pos.block), pos.run)?.0.text.encode_utf16().count());
        let block = moved(editing.block);
        let (anchor, caret) = self.selection;
        if let (Some(first), Some(last), Some((.., column))) =
            (last(anchor), last(caret), run_of(&self.doc, block, editing.run))
        {
            let at = |pos: Pos, last: usize| Pos {
                block: moved(pos.block),
                offset: pos.offset.min(last + editing.spaces),
                ..pos
            };
            self.selection = (at(anchor, first), at(caret, last));
            (editing.block, editing.column) = (block, column);
            self.editing = Some(editing);
        } else {
            self.selection = Default::default();
        }
    }

    /// The cell or the text to edit at a point: its block and run.
    pub(super) fn editable_at(&mut self, x: f32, y: f32) -> Option<(usize, usize)> {
        if self.is_below(y) {
            return None;
        }
        self.cell_at(x, y).or_else(|| {
            let (pos, _) = self.locate(x, y)?;
            let block = &self.doc.blocks[pos.block];
            (text_of(block).is_some() || is_code(block)).then_some((pos.block, 0))
        })
    }

    /// Whether a point is below everything there is.
    pub(super) fn is_below(&mut self, y: f32) -> bool {
        let count = self.entries.len();
        let end = self.walk(|_, index, top, height| (index + 1 == count).then_some(top + height));
        count == 0 || end.is_some_and(|end| y >= end)
    }

    pub(super) fn pressed_at(&mut self, x: f32, y: f32) -> usize {
        if self.is_below(y) {
            PRESSED_BELOW
        } else if self.editable_at(x, y).is_some() {
            PRESSED_TEXT
        } else if self.locate(x, y).is_some_and(|(pos, _)| self.is_title(pos.block)) {
            PRESSED_TITLE
        } else {
            PRESSED_OTHER
        }
    }

    fn is_title(&self, block: usize) -> bool {
        matches!(self.doc.blocks.get(block), Some(Block { kind: Kind::AlertTitle(_), .. }))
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
    pub(super) fn top_of(&mut self, block: usize) -> Option<f32> {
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

    /// The part of the page that code is shown in, if its lines aren't wrapped.
    fn clip_of(&self, block: usize) -> Option<D2D_RECT_F> {
        self.entries[block].laid.as_ref()?.clip
    }

    /// Scrolls code sideways if the caret is out of view.
    fn reveal_across(&mut self) {
        let pos = self.selection.1;
        let Some((x, ..)) = self.caret_area(pos) else { return };
        let Some(clip) = self.clip_of(pos.block) else { return };
        let (at, view, across) = (x - clip.left, clip.right - clip.left, self.across_of(pos.block));
        let room = CARET_ROOM.min(view / 3.0);
        let to = if at < across {
            (at - room).max(0.0)
        } else if at + 2.0 > across + view {
            at + room - view
        } else {
            return;
        };
        self.across.insert(self.listing(pos.block), to);
    }

    /// Scrolls just enough to show the caret.
    fn reveal(&mut self) {
        self.reveal_across();
        let Some(Editing { block, .. }) = self.editing else { return };
        let Some((_, y, height)) = self.caret_area(self.selection.1) else { return };
        if block + 50 < self.anchor || self.top_of(block).is_none() {
            (self.anchor, self.offset) = (block, y - self.height / 2.0);
            return self.settle();
        }
        let top = self.top_of(block).unwrap_or(0.0) + y;
        // The bar can cover the top of the view.
        let (above, below) = (if has_bar(&self.doc.blocks[block]) { BAR_HEIGHT + 12.0 } else { 12.0 }, self.height - 16.0);
        let first = self.entries[0].laid.as_ref().and_then(|laid| laid.runs.first()).map_or(0.0, |run| run.y);
        if top < above && block == 0 && y < first + height {
            // The first line: show the margin above it too.
            (self.anchor, self.offset) = (0, 0.0);
        } else if top < above {
            self.offset -= above - top;
        } else if top + height > below {
            self.offset += (top + height - below).min(top - above);
        } else {
            return;
        }
        // Whole pixels, so that there is no line between the parts of long code.
        let pixel = 96.0 / self.gfx.dpi;
        self.offset = (self.offset / pixel).round() * pixel;
        self.settle();
    }

    /// Draws the border of the cell with the caret, the caret, and the bar.
    pub(super) fn draw_editing(&mut self, target: &ID2D1HwndRenderTarget) -> Result<()> {
        let Some(Editing { block, run, visible, hot, .. }) = self.editing else { return Ok(()) };
        // The bar can be in view when the caret isn't, above long code.
        let Some(top) = self.top_of(block) else { return self.draw_bar(target, hot) };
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
            && let x = x - self.across_of(block)
            && self.clip_of(block).is_none_or(|clip| x > clip.left - 2.0 && x < clip.right + 2.0)
        {
            let pixel = 96.0 / self.gfx.dpi;
            let x = ((left + x) / pixel).round() * pixel;
            fill(self, rect(x, top + y + 1.0, (1.5 / pixel).round() * pixel, height - 2.0), theme.text);
        }
        self.draw_bar(target, hot)
    }

    /// The caret or selection, if all of it can be edited: it is in one cell, or both ends are in
    /// text outside of tables.
    fn caret(&self) -> Option<Caret> {
        let (anchor, caret) = self.selection;
        if (anchor.block, anchor.run) != (caret.block, caret.run) {
            let count = self.doc.blocks.len();
            let is_joined = anchor.block.max(caret.block) < count && joined(&self.doc, anchor.block, caret.block);
            if anchor.block == caret.block || !is_joined {
                return None;
            }
        }
        let (text, row, column) = run_of(&self.doc, caret.block, caret.run)?;
        let (first, ..) = run_of(&self.doc, anchor.block, anchor.run)?;
        Some(Caret {
            from: anchor.block,
            block: caret.block,
            row,
            column,
            anchor: bytes_of(first.text, anchor.offset),
            caret: bytes_of(text.text, caret.offset),
        })
    }
}

impl Viewer {
    pub fn document(&self) -> Arc<Document> {
        self.state.borrow().doc.clone()
    }

    /// The caret or selection that is being edited.
    pub fn caret(&self) -> Option<Caret> {
        let state = self.state.borrow();
        state.editing.as_ref()?;
        state.caret()
    }

    /// The place or selection that the mouse has made, if all of it can be edited.
    pub fn pressed_caret(&self) -> Option<Caret> {
        self.state.borrow().caret()
    }

    /// The title of an alert that was clicked.
    pub fn pressed_title(&self) -> Option<usize> {
        let state = self.state.borrow();
        let (from, to) = state.selection;
        (from == to && state.is_title(to.block)).then_some(to.block)
    }

    /// Shows the caret, or stops editing.
    pub fn set_caret(&self, caret: Option<Caret>) {
        let goal = self.state.borrow().editing.as_ref().and_then(|editing| editing.goal);
        self.show_caret(caret, goal);
    }

    /// The caret moved by itself or something was typed: moving up and down starts from the new place.
    pub fn forget_line_step(&self) {
        if let Some(editing) = &mut self.state.borrow_mut().editing {
            editing.goal = None;
        }
    }

    fn show_caret(&self, caret: Option<Caret>, goal: Option<f32>) {
        let caret = caret.and_then(|caret| {
            let state = self.state.borrow();
            let block = state.doc.blocks.get(caret.block)?;
            let text = text_at(block, caret.row, caret.column)?.text;
            let columns = if let Kind::Table { align, .. } = &block.kind { align.len() } else { 0 };
            let run = caret.row * columns + caret.column;
            let at = Pos { block: caret.block, run, offset: units_of(text, caret.caret) };
            let anchor = if caret.from == caret.block {
                Pos { offset: units_of(text, caret.anchor), ..at }
            } else {
                let text = text_at(state.doc.blocks.get(caret.from)?, 0, 0)?.text;
                Pos { block: caret.from, run: 0, offset: units_of(text, caret.anchor.min(text.len())) }
            };
            let most = if caret.from == caret.block { caret.anchor.max(caret.caret) } else { caret.caret };
            Some((caret, anchor, at, most.saturating_sub(text.len())))
        });
        self.update(|state| {
            let before = state.editing.take();
            let had = before.as_ref().filter(|editing| editing.spaces > 0);
            let had = had.map(|editing| (editing.block, editing.run, editing.spaces));
            let hot = before.as_ref().and_then(|editing| editing.hot);
            let has = caret.as_ref().filter(|caret| caret.3 > 0).map(|(_, _, at, spaces)| (at.block, at.run, *spaces));
            if had != has {
                for (block, ..) in had.into_iter().chain(has) {
                    let spaced = had.filter(|(at, ..)| *at == block).map(|(_, run, _)| run);
                    state.lay_out_again(block, spaced);
                }
            }
            if let Some((caret, anchor, at, spaces)) = caret {
                state.selection = (anchor, at);
                let (block, run, column) = (at.block, at.run, caret.column);
                state.editing = Some(Editing { block, run, spaces, column, visible: true, goal, hot });
                state.reveal();
            } else if before.is_some() && state.caret().is_some() {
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
                // With the keyboard elsewhere, the caret is that of a field.
                if focused(self.hwnd) {
                    let _ = DestroyCaret();
                }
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

    /// To be called before a click is matched with what is shown.
    pub(super) fn about_to_press(&self) {
        unsafe {
            SendMessageW(self.owner, WM_VIEWER_PRESSING, None, None);
        }
    }

    pub(super) fn pressed(&self, on: usize) {
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_VIEWER_PRESSED, WPARAM(on), LPARAM(0));
        }
    }

    /// The place one letter or word from the caret, in bytes. `None` at the end of the text.
    pub fn step(&self, forward: bool, by_word: bool) -> Option<usize> {
        let state = self.state.borrow();
        let caret = state.caret()?;
        let (editable, ..) = run_of(&state.doc, caret.block, state.selection.1.run)?;
        let text = editable.text;
        if caret.caret > text.len() || (forward && caret.caret == text.len()) {
            // Among the spaces after the text.
            let spaces = state.editing.as_ref().map_or(0, |editing| editing.spaces);
            let to = if forward { caret.caret + 1 } else { caret.caret - 1 };
            return (to <= text.len() + spaces).then_some(to).map(|to| editable.snap(to, forward));
        }
        if by_word {
            let is_code = editable.rich.is_none();
            let can_move = forward || caret.caret > 0;
            return can_move.then(|| word_step(text, caret.caret, forward, is_code));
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
        found.map(|units| editable.snap(bytes_of(text, units), forward))
    }

    /// The place a line below or above the caret: in the same text, the next cell, or the next block
    /// with text. The caret tries to stay at the same distance from the left. A selection
    /// (`in_text`) goes past tables.
    pub fn line_step(&self, down: bool, in_text: bool) -> Option<Caret> {
        let mut state = self.state.borrow_mut();
        let pos = state.selection.1;
        let (x, y, height) = state.caret_area(pos)?;
        let x = state.editing.as_ref().and_then(|editing| editing.goal).unwrap_or(x);
        if let Some(editing) = &mut state.editing {
            editing.goal = Some(x);
        }
        let laid = state.entries[pos.block].laid.as_ref()?;
        let run = &laid.runs[pos.run];
        let inside = y - run.y + if down { height * 1.5 } else { -height * 0.5 };
        let size = metrics(&run.layout).height;
        if inside >= 0.0 && inside < size {
            return state.place_in(pos.block, pos.run, x, inside);
        }
        if let Kind::Table { align, rows } = &state.doc.blocks[pos.block].kind {
            let next = if down { Some(pos.run + align.len()) } else { pos.run.checked_sub(align.len()) };
            if let Some(run) = next.filter(|run| *run < rows.len() * align.len()) {
                return state.place_at_edge(pos.block, run, x, down);
            }
        }
        let block = neighbour(&state.doc, pos.block, down, in_text)?;
        if state.is_title(block) {
            return Some(Caret { from: block, block, row: 0, column: 0, anchor: 0, caret: 0 });
        }
        state.measure(block);
        let run = match &state.doc.blocks[block].kind {
            Kind::Table { align, rows } => {
                let cells = &state.entries[block].laid.as_ref()?.cells;
                let first = if down { 0 } else { (rows.len() - 1) * align.len() };
                let row = cells.get(first..first + align.len())?;
                first + row.iter().position(|cell| x < cell.right).unwrap_or(align.len() - 1)
            }
            _ => 0,
        };
        state.place_at_edge(block, run, x, down)
    }

    /// The start or end of the line on the screen that the caret is on.
    pub fn line_edge(&self, end: bool) -> Option<usize> {
        let state = self.state.borrow();
        let pos = state.selection.1;
        let (editable, ..) = run_of(&state.doc, pos.block, pos.run)?;
        let layout = &state.entries.get(pos.block)?.laid.as_ref()?.runs.get(pos.run)?.layout;
        let mut count = 0;
        let mut lines = vec![DWRITE_LINE_METRICS::default(); metrics(layout).lineCount as usize];
        unsafe { layout.GetLineMetrics(Some(&mut lines), &mut count).ok()? };
        let (mut start, last) = (0, lines.len().saturating_sub(1));
        for (index, line) in lines.iter().enumerate() {
            let next = start + line.length as usize;
            if pos.offset < next || index == last {
                // The space where a line wraps is at its end, and going past it is on the next line.
                let rest = if index == last { 0 } else { line.trailingWhitespaceLength.max(line.newlineLength) };
                let at = if end { next - rest as usize } else { start };
                return Some(editable.snap(bytes_of(editable.text, at), end));
            }
            start = next;
        }
        None
    }

}

/// The next block above or below that has text to edit, or is an alert without any. A selection (`in_text`)
/// can't go to all of them.
pub fn neighbour(doc: &Document, block: usize, down: bool, in_text: bool) -> Option<usize> {
    let has_text = |index: &usize| {
        if in_text { joined(doc, block, *index) } else { can_type(doc, *index) }
    };
    if down { (block + 1..doc.blocks.len()).find(has_text) } else { (0..block).rev().find(has_text) }
}

impl State {
    /// The place in a run at a point in its block; `y` is from the top of the run.
    fn place_in(&self, block: usize, run: usize, x: f32, y: f32) -> Option<Caret> {
        let Run { layout, x: left, .. } = self.entries[block].laid.as_ref()?.runs.get(run)?;
        let (mut trailing, mut inside) = Default::default();
        let mut hit = DWRITE_HIT_TEST_METRICS::default();
        unsafe { layout.HitTestPoint(x - left, y, &mut trailing, &mut inside, &mut hit).ok()? };
        let offset = hit.textPosition as usize + if trailing.as_bool() { hit.length as usize } else { 0 };
        let (Editable { text, .. }, row, column) = run_of(&self.doc, block, run)?;
        let caret = bytes_of(text, offset).min(text.len());
        Some(Caret { from: block, block, row, column, anchor: caret, caret })
    }

    /// The place in the first or last line of a run.
    fn place_at_edge(&self, block: usize, run: usize, x: f32, first: bool) -> Option<Caret> {
        let height = metrics(&self.entries[block].laid.as_ref()?.runs.get(run)?.layout).height;
        self.place_in(block, run, x, if first { 1.0 } else { height - 1.0 })
    }

    fn caret_in_view(&mut self, pos: Pos) -> Option<RECT> {
        let (x, y, height) = self.caret_area(pos)?;
        let top = self.top_of(pos.block)? + y;
        let left = self.column_x() + x - self.across_of(pos.block);
        let scale = self.gfx.dpi / 96.0;
        let pixels = |at: f32| (at * scale).round() as i32;
        Some(RECT { left: pixels(left), top: pixels(top), right: pixels(left) + 1, bottom: pixels(top + height) })
    }
}

/// The place a word further in a text, which must not end there. In code, a step stays in its line,
/// and the line break is a step of its own.
fn word_step(text: &str, at: usize, forward: bool, is_code: bool) -> usize {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if forward {
        let end = text[at..].find('\n').filter(|_| is_code).map_or(text.len(), |len| at + len);
        if at == end {
            return end + 1;
        }
        let rest = &text[at..end];
        let word = rest.trim_start_matches(is_word);
        let word = if word.len() == rest.len() { rest.trim_start_matches(|c| !is_word(c)) } else { word };
        return end - word.trim_start().len();
    }
    let start = text[..at].rfind('\n').filter(|_| is_code).map_or(0, |line| line + 1);
    if at == start {
        return at - 1;
    }
    let rest = text[start..at].trim_end();
    let word = rest.trim_end_matches(is_word);
    let word = if word.len() == rest.len() { rest.trim_end_matches(|c| !is_word(c)) } else { word };
    start + word.len()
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

    #[test]
    fn words_in_code_end_with_the_line() {
        let code = "foo()\n    bar  \nend";
        for (at, back, on) in [(10, 6, 15), (6, 5, 10), (12, 10, 15), (15, 10, 16), (5, 3, 6), (4, 3, 5), (3, 0, 5)] {
            assert_eq!((word_step(code, at, false, true), word_step(code, at, true, true)), (back, on), "{at}");
        }
        assert_eq!((word_step(code, 19, false, true), word_step(code, 16, true, true)), (16, 19));
        assert_eq!((word_step("ab  cd", 4, false, false), word_step("ab  cd", 0, true, false)), (0, 4));
    }
}
