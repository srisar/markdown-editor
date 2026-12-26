//! The bar with buttons above the table or the code with the caret.
use mdcore::listing::is_code;

use windows::Win32::Graphics::Gdi::ClientToScreen;

use super::editing::holds;
use super::*;

/// Sent to the owner for a button of the bar; `wparam` is its number.
pub const WM_VIEWER_BUTTON: u32 = WM_APP + 14;

/// The buttons for a table. The first three are the alignments.
pub const BAR_MORE: usize = 3;
pub const BAR_DELETE: usize = 4;
/// Icons from Windows' icon font, and widths. "More actions" has text as well.
const TABLE: [(&str, f32); 5] =
    [("\u{E8E4}", 30.0), ("\u{E8E3}", 30.0), ("\u{E8E2}", 30.0), ("\u{E712}", 118.0), ("\u{E74D}", 30.0)];
/// The buttons for code.
pub const BAR_LANGUAGE: usize = 0;
pub const BAR_COPY: usize = 1;
const CHEVRON: &str = "\u{E70D}";
const COPY: &str = "\u{E8C8}";
const COPY_WIDTH: f32 = 72.0;
/// What the language button has beside its name.
const LANGUAGE_ROOM: f32 = 30.0;

pub(super) const BAR_HEIGHT: f32 = 32.0;
/// Room between the bar and what it is for.
const BAR_GAP: f32 = 4.0;
pub(super) const BAR_ROOM: f32 = BAR_HEIGHT + BAR_GAP;
/// Between the edge of the bar and its buttons.
const EDGE: f32 = 3.0;

/// In the view.
struct Bar {
    area: D2D_RECT_F,
    buttons: Vec<D2D_RECT_F>,
}

/// Whether a block gets a bar when the caret is in it.
pub(super) fn has_bar(block: &Block) -> bool {
    matches!(block.kind, Kind::Table { .. }) || is_code(block)
}

impl State {
    fn bar(&mut self) -> Option<Bar> {
        let block = self.editing.as_ref()?.block;
        if is_code(&self.doc.blocks[block]) { self.code_bar(block) } else { self.table_bar(block) }
    }

    fn table_bar(&mut self, block: usize) -> Option<Bar> {
        let top = self.top_of(block)?;
        let left = self.column_x();
        let cells = &self.entries[block].laid.as_ref()?.cells;
        let (first, last) = (cells.first()?, cells.last()?);
        if top + last.bottom < BAR_HEIGHT || top + first.top > self.height {
            return None;
        }
        let y = (top + first.top - BAR_ROOM).max(0.0);
        let least = TABLE.iter().map(|(_, width)| width).sum::<f32>() + 16.0;
        let area = rect(left + first.left, y, (last.right - first.left).max(least), BAR_HEIGHT);
        let mut x = area.left + EDGE;
        let mut buttons = Vec::new();
        for (index, (_, width)) in TABLE.iter().enumerate() {
            if index == BAR_MORE {
                x = area.right - EDGE - TABLE[BAR_MORE..].iter().map(|(_, width)| width).sum::<f32>();
            }
            buttons.push(rect(x, y + EDGE, *width, BAR_HEIGHT - 2.0 * EDGE));
            x += width;
        }
        Some(Bar { area, buttons })
    }

    fn code_bar(&mut self, block: usize) -> Option<Bar> {
        let first = self.listing(block);
        // Long code is several blocks, and the ones above the view needn't be measured.
        let top = if first < self.anchor { 0.0 } else { self.top_of(first)? };
        let is_part = |index: &usize| matches!(self.doc.blocks[*index].kind, Kind::Code { first: false, .. });
        let last = (first + 1..self.doc.blocks.len()).take_while(is_part).last().unwrap_or(first);
        if last < self.anchor || (last == self.anchor && self.measure(last) - self.offset < BAR_HEIGHT) {
            return None;
        }
        let doc = self.doc.clone();
        let code = &doc.blocks[first];
        let above = gap(first.checked_sub(1).map(|index| &doc.blocks[index]), code);
        let inside = indent(code);
        let width = (self.column() - inside).max(40.0);
        let (x, y) = (self.column_x() + inside, (top + above - BAR_ROOM).max(0.0));
        let layout = self.word(&self.language(first), &self.gfx.words().ok()?).ok()?;
        let area = rect(x, y, width.max(COPY_WIDTH + 100.0), BAR_HEIGHT);
        let most = area.right - area.left - COPY_WIDTH - 2.0 * EDGE;
        let language = (metrics(&layout).width.ceil() + LANGUAGE_ROOM).min(most);
        let button = |x: f32, width: f32| rect(x, y + EDGE, width, BAR_HEIGHT - 2.0 * EDGE);
        let copy = button(area.right - EDGE - COPY_WIDTH, COPY_WIDTH);
        Some(Bar { area, buttons: vec![button(area.left + EDGE, language), copy] })
    }

    /// What the language of a code block is called.
    fn language(&self, block: usize) -> String {
        let Kind::Code { lang, .. } = &self.doc.blocks[block].kind else { return String::new() };
        match code::language_name(lang) {
            Some(name) => name.to_string(),
            None if lang.is_empty() => "Plain text".to_string(),
            None if lang.chars().count() > 30 => lang.chars().take(29).chain(['…']).collect(),
            None => lang.clone(),
        }
    }

    pub(super) fn button_at(&mut self, x: f32, y: f32) -> Option<usize> {
        self.bar()?.buttons.iter().position(|area| holds(area, x, y))
    }

    pub(super) fn on_bar(&mut self, x: f32, y: f32) -> bool {
        self.bar().is_some_and(|bar| holds(&bar.area, x, y))
    }

    pub(super) fn draw_bar(&mut self, target: &ID2D1HwndRenderTarget, hot: Option<usize>) -> Result<()> {
        let Some(bar) = self.bar() else { return Ok(()) };
        let Some(Editing { block, column, .. }) = self.editing else { return Ok(()) };
        let theme = self.gfx.theme;
        // It covers part of the text above, so it has to look like it floats.
        let D2D_RECT_F { left, top, right, bottom } = bar.area;
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: left + 0.5, top: top + 0.5, right: right - 0.5, bottom: bottom - 0.5 },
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
            Kind::Table { align, .. } => Some(align.get(column).copied().unwrap_or(Align::Left) as usize),
            _ => None,
        };
        let (words, icons) = (self.gfx.words()?, self.gfx.interface(self.gfx.icon_font, 15.0)?);
        for (index, area) in bar.buttons.iter().enumerate() {
            let back = if hot == Some(index) { Some(theme.hover) } else { (align == Some(index)).then_some(theme.pressed) };
            if let Some(brush) = back.and_then(|colour| self.gfx.brush(colour)) {
                let shape = D2D1_ROUNDED_RECT { rect: *area, radiusX: 4.0, radiusY: 4.0 };
                unsafe { target.FillRoundedRectangle(&shape, &brush) };
            }
            let x = area.left + 7.0;
            if align.is_some() {
                let after = if index == BAR_MORE { self.write(target, "More actions", &words, x, area)? + 6.0 } else { 0.0 };
                self.write(target, TABLE[index].0, &icons, x + after, area)?;
            } else if index == BAR_COPY {
                let small = self.gfx.interface(self.gfx.icon_font, 14.0)?;
                let icon = self.write(target, COPY, &small, x, area)?;
                self.write(target, "Copy", &words, x + icon + 7.0, area)?;
            } else {
                let small = self.gfx.interface(self.gfx.icon_font, 9.0)?;
                let room = D2D_RECT_F { right: area.right - 20.0, ..*area };
                unsafe { target.PushAxisAlignedClip(&room, D2D1_ANTIALIAS_MODE_ALIASED) };
                let written = self.write(target, &self.language(block), &words, x, area);
                unsafe { target.PopAxisAlignedClip() };
                written?;
                self.write(target, CHEVRON, &small, area.right - 17.0, area)?;
            }
        }
        Ok(())
    }

    fn word(&self, text: &str, format: &IDWriteTextFormat) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.gfx.dwrite.CreateTextLayout(&units, format, 400.0, 100.0) }
    }

    /// Writes a word of the interface in the middle of `area`'s height. Returns its width.
    fn write(
        &self, target: &ID2D1HwndRenderTarget, text: &str, format: &IDWriteTextFormat, x: f32, area: &D2D_RECT_F,
    ) -> Result<f32> {
        let layout = self.word(text, format)?;
        let size = metrics(&layout);
        if let Some(brush) = self.gfx.brush(self.gfx.theme.text) {
            let origin = Vector2 { x, y: (area.top + area.bottom - size.height) / 2.0 };
            unsafe { target.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE) };
        }
        Ok(size.width)
    }
}

impl Gfx {
    /// The font for words in the bar.
    fn words(&self) -> Result<IDWriteTextFormat> {
        self.interface(w!("Segoe UI"), 13.0)
    }

    fn interface(&self, font: PCWSTR, size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            self.dwrite.CreateTextFormat(
                font, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""),
            )
        }
    }
}

impl Viewer {
    /// Notes which button of the bar the mouse is over.
    pub(super) fn hover(&self, x: f32, y: f32) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let hot = state.button_at(x, y);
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

    pub(super) fn button_pressed(&self, index: usize) {
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_VIEWER_BUTTON, WPARAM(index), LPARAM(0));
        }
    }

    /// Where a button of the bar is on the screen, if the bar can be seen.
    pub fn button_place(&self, index: usize) -> Option<RECT> {
        let mut state = self.state.borrow_mut();
        let area = *state.bar()?.buttons.get(index)?;
        let scale = state.gfx.dpi / 96.0;
        let mut origin = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut origin);
        }
        let (x, y) = (|at: f32| origin.x + (at * scale) as i32, |at: f32| origin.y + (at * scale) as i32);
        Some(RECT { left: x(area.left), top: y(area.top), right: x(area.right), bottom: y(area.bottom) })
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
