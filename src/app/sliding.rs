//! The explorer and the panel below the text slide in and out.
//!
//! Wrapping the lines of a long text again for each frame would take too long. So while something slides, the text keeps
//! the size it has without it, and only moves. What is beside it covers the rest.
use super::*;
use crate::motion::{self, Slide, Ticker};

#[derive(Default)]
pub(super) struct Sliding {
    pub explorer: Cell<Option<Slide>>,
    pub panel: Cell<Option<Slide>>,
    ticker: RefCell<Option<Ticker>>,
    /// Whether only the places are different, and nothing in the explorer or the panel.
    pub is_frame: Cell<bool>,
    /// Whether a part of the editor is cut off, so that it doesn't cover the preview.
    is_cut: Cell<bool>,
}

impl App {
    /// Puts what covers something else while it slides above it.
    pub(super) fn stack_parts(&self) {
        let bars = [&self.viewer.bar, &self.bars[0], &self.bars[1]].map(|bar| bar.window());
        let parts = [self.viewer.hwnd, bars[0], self.map.hwnd, bars[1], bars[2], self.tab_bar.hwnd];
        for window in parts.into_iter().chain([self.explorer.hwnd, self.panel.hwnd]) {
            unsafe {
                let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    /// Has something slide that is wanted now, or no longer. What `arrange` does next is its first frame.
    pub(super) fn start_sliding(&self, part: &Cell<Option<Slide>>, is_open: bool) {
        let is_seen = unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() };
        if !is_seen || self.shows_guide() || !motion::is_wanted() {
            return part.set(None);
        }
        self.hide_words();
        self.hide_bulb();
        part.set(Some(Slide::new(is_open, part.get())));
        self.sliding.ticker.replace(Some(Ticker::new(self.hwnd)));
    }

    /// Puts everything where it belongs.
    pub(super) fn stop_sliding(&self) {
        self.sliding.ticker.take();
        let (explorer, panel) = (self.sliding.explorer.take(), self.sliding.panel.take());
        // A minimised window has no size. It is arranged as soon as it has one again.
        if (explorer.is_some() || panel.is_some()) && !unsafe { IsIconic(self.hwnd) }.as_bool() {
            self.arrange();
        }
    }

    /// Answers `WM_FRAME`.
    pub(super) fn next_frame(&self) {
        let sliding = &self.sliding;
        let parts = [&sliding.explorer, &sliding.panel];
        if parts.iter().all(|part| part.get().is_none()) {
            return;
        }
        if unsafe { IsIconic(self.hwnd) }.as_bool() {
            return self.stop_sliding();
        }
        if parts.iter().all(|part| part.get().is_none_or(|slide| slide.is_over())) {
            self.stop_sliding();
        } else {
            if let Some(ticker) = sliding.ticker.borrow().as_ref() {
                ticker.is_answered();
            }
            sliding.is_frame.set(true);
            self.arrange_text();
            sliding.is_frame.set(false);
            if sliding.explorer.get().is_some() || self.is_blank() {
                self.redraw_moved();
            }
        }
        unsafe {
            let _ = RedrawWindow(Some(self.hwnd), None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
    }

    /// Draws again what the window itself shows beside the text: the start page, or what is around the text.
    fn redraw_moved(&self) {
        let (client, top) = (self.client(), self.top());
        let bottom = client.bottom - self.scale(STATUS);
        let above = RECT { top, bottom: if self.is_blank() { bottom } else { top + self.scale(ABOVE_TEXT) }, ..client };
        let divider = (self.view() == View::Split).then(|| {
            let left = self.splitter_x();
            RECT { left, top, right: left + self.scale(SPLITTER), bottom }
        });
        for area in [Some(above), divider].into_iter().flatten() {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&area), false);
            }
        }
    }

    /// Cuts off what of the editor is over this size, or nothing.
    pub(super) fn cut_editor(&self, size: Option<(i32, i32)>) {
        if self.sliding.is_cut.replace(size.is_some()) || size.is_some() {
            unsafe {
                let region = size.map(|(width, height)| CreateRectRgn(0, 0, width.max(0), height.max(0)));
                // Windows keeps the region.
                SetWindowRgn(self.sci.hwnd, region, false);
            }
        }
    }
}
