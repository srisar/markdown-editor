//! A list whose rows the program draws itself, with a thin scroll bar.
use std::cell::{Cell, RefCell};

use mdcore::explorer::Folded;
use mdcore::minimap::Scroll;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::{SUBCLASSPROC, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::motion::{Fold, Folding, Picture};
use crate::scroll_bar::{self, ScrollBar};
use crate::theme::bgr;

pub struct RowList {
    /// A list of Windows. Screen readers and the keyboard know what to do with it.
    pub hwnd: HWND,
    pub bar: ScrollBar,
    count: Cell<usize>,
    /// The row under the mouse.
    hot: Cell<Option<usize>>,
    /// The part of a turn of the wheel that wasn't enough to scroll yet.
    wheel: Cell<i32>,
    told: Told,
    /// Whether nothing is drawn on the screen, as the rows are about to slide.
    is_held: Cell<bool>,
    /// How it looks, while the whole list slides. Drawing the rows again for each frame would take longer.
    still: RefCell<Option<Picture>>,
    /// The rows that slide in or out just now.
    folding: RefCell<Option<Folding>>,
}

impl RowList {
    /// `procedure` answers for the list, also with the text of a row to `LB_GETTEXT`.
    pub fn new(parent: HWND, instance: HINSTANCE, procedure: SUBCLASSPROC) -> Result<RowList> {
        unsafe {
            let none = WINDOW_EX_STYLE(0);
            // It only knows how many rows there are. Windows announces every name that a list is given to all programs,
            // which takes long for thousands of them.
            let style = LBS_OWNERDRAWFIXED | LBS_NODATA | LBS_NOINTEGRALHEIGHT | LBS_NOTIFY;
            let hwnd = CreateWindowExW(
                none, w!("LISTBOX"), w!(""), WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(style as u32), 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            let _ = SetWindowSubclass(hwnd, procedure, 1, 0);
            // `procedure` gives the names to screen readers, but Windows only passes them on for a list with this.
            SetWindowLongPtrW(hwnd, GWL_STYLE, GetWindowLongPtrW(hwnd, GWL_STYLE) | LBS_HASSTRINGS as isize);
            Ok(RowList {
                hwnd,
                bar: ScrollBar::new(parent, hwnd, parent, false)?,
                count: Cell::default(),
                hot: Cell::default(),
                wheel: Cell::default(),
                told: Told::default(),
                is_held: Cell::default(),
                still: RefCell::default(),
                folding: RefCell::default(),
            })
        }
    }

    pub fn ask(&self, message: u32, wparam: usize, lparam: isize) -> isize {
        unsafe { SendMessageW(self.hwnd, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    /// Fills the list with this many rows, which can be others than before.
    pub fn fill(&self, count: usize, selected: Option<usize>, first: usize) {
        self.still.take();
        self.hot.set(None);
        self.ask(WM_SETREDRAW, 0, 0);
        self.count.set(count);
        self.ask(LB_SETCOUNT, count, 0);
        if let Some(selected) = selected {
            self.ask(LB_SETCURSEL, selected, 0);
        }
        self.ask(LB_SETTOPINDEX, first, 0);
        self.ask(WM_SETREDRAW, 1, 0);
    }

    /// Windows draws some of a change at once, which would be seen for a moment before the rows slide. It even draws the
    /// selected row on the screen when it is asked for a picture of the list.
    pub fn hold(&self, is_held: bool) {
        self.is_held.set(is_held);
    }

    /// Whether to draw nothing there now.
    pub fn is_held(&self, dc: HDC) -> bool {
        self.is_held.get() && unsafe { GetObjectType(HGDIOBJ(dc.0)) } != OBJ_MEMDC.0 as u32
    }

    /// Lets rows slide in or out that came or went. `before` is how the list looked with those of then, and which row
    /// was its first.
    pub fn slide(&self, (before, scrolled): (Picture, usize), Folded { first, count, is_open }: Folded) {
        let height = self.row_height();
        let place = |rows: usize| i32::try_from(rows).unwrap_or(i32::MAX).saturating_mul(height);
        let scrolled = (place(scrolled), place(self.scroll().first));
        let fold = Fold { top: place(first), height: place(count), is_open, scrolled };
        let running = self.folding.take();
        let next = Folding::new(self.hwnd, before, fold, running);
        self.folding.replace(next);
        self.hold(false);
        self.redraw();
        unsafe {
            let _ = UpdateWindow(self.hwnd);
        }
    }

    /// Shows the rows where they belong.
    pub fn stop(&self) {
        if self.folding.take().is_some() {
            self.redraw();
        }
    }

    /// Has the list look as it does now until its rows are others, or `end_still`.
    pub fn keep_still(&self) {
        if self.still.borrow().is_none() {
            self.stop();
            self.still.replace(Some(Picture::of(self.hwnd)));
        }
    }

    pub fn end_still(&self) {
        self.still.take();
    }

    /// Answers `WM_PAINT` while rows are sliding, or the whole list.
    pub fn paint_sliding(&self) -> bool {
        if let Some(still) = self.still.borrow().as_ref() {
            still.paint(self.hwnd);
            return true;
        }
        // Also if no frame came for a while, as in a window that is minimized.
        if self.is_done_sliding() {
            self.stop();
        }
        let folding = self.folding.borrow();
        folding.as_ref().map(|folding| folding.paint(self.hwnd)).is_some()
    }

    fn is_done_sliding(&self) -> bool {
        self.folding.borrow().as_ref().is_some_and(|folding| folding.is_over(self.hwnd))
    }

    /// Answers `WM_FRAME`.
    pub fn next_frame(&self) {
        if self.is_done_sliding() {
            self.stop();
        } else if self.folding.borrow().is_some() {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
                let _ = UpdateWindow(self.hwnd);
            }
        }
    }

    pub fn set_row_height(&self, height: i32) {
        self.ask(LB_SETITEMHEIGHT, 0, height as isize);
    }

    pub fn redraw(&self) {
        unsafe {
            // The rows paint themselves, but what is below them is only painted when it is erased.
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }

    /// Answers `LB_GETTEXT` and `LB_GETTEXTLEN` with the text of a row, for screen readers.
    pub fn give_text(&self, message: u32, row: WPARAM, lparam: LPARAM, text: &str) -> LRESULT {
        self.told.answer(message, row.0, lparam, text)
    }

    pub fn selected(&self) -> Option<usize> {
        usize::try_from(self.ask(LB_GETCURSEL, 0, 0)).ok().filter(|&row| row < self.count.get())
    }

    /// Selects a row, or none.
    pub fn select(&self, row: Option<usize>) {
        self.at_once(|| self.ask(LB_SETCURSEL, row.unwrap_or(usize::MAX), 0));
        self.bar.follow(self.scroll());
    }

    /// Scrolls to a row if it is out of sight.
    pub fn show(&self, row: usize) {
        let Scroll { first, page, .. } = self.scroll();
        if !(first..first + page).contains(&row) {
            self.scroll_to(row.saturating_sub(page / 3));
        }
    }

    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let mut area = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut area);
        }
        // Asked for the row at a place, Windows would only count to 65535.
        let Scroll { lines, first, .. } = self.scroll();
        let height = self.row_height();
        let is_in = (0..area.right).contains(&x) && (0..area.bottom).contains(&y);
        is_in.then(|| first + (y / height) as usize).filter(|&row| row < lines)
    }

    fn row_height(&self) -> i32 {
        self.ask(LB_GETITEMHEIGHT, 0, 0).max(1) as i32
    }

    pub fn scroll(&self) -> Scroll {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        Scroll {
            lines: self.count.get(),
            first: self.ask(LB_GETTOPINDEX, 0, 0).max(0) as usize,
            page: (client.bottom / self.row_height()) as usize,
            rows: 0,
        }
    }

    pub fn scroll_to(&self, first: usize) {
        if !self.is_held.get() {
            self.stop();
        }
        self.at_once(|| self.ask(LB_SETTOPINDEX, first, 0));
        self.bar.follow(self.scroll());
    }

    /// Does something that can scroll the list. By itself, Windows would let it glide there after each pause, and hold
    /// up the program for a third of a second.
    pub fn at_once<T>(&self, change: impl FnOnce() -> T) -> T {
        self.ask(WM_SETREDRAW, 0, 0);
        let done = change();
        self.ask(WM_SETREDRAW, 1, 0);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
        done
    }

    pub fn turn_wheel(&self, wparam: WPARAM) {
        self.scroll_to(scroll_bar::turned(self.scroll(), &self.wheel, wparam));
    }

    pub fn hot(&self) -> Option<usize> {
        self.hot.get()
    }

    pub fn set_hot(&self, row: Option<usize>) {
        let before = self.hot.replace(row);
        if before != row {
            for row in [before, row].into_iter().flatten() {
                self.redraw_row(row);
            }
        }
    }

    pub fn redraw_row(&self, row: usize) {
        let mut area = RECT::default();
        if self.ask(LB_GETITEMRECT, row, &raw mut area as isize) != LB_ERR as isize {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&area), false);
            }
        }
    }

    /// Answers `WM_ERASEBKGND`. Windows would wipe the whole list in each new size, but the rows are drawn over what
    /// was there.
    pub fn erase(&self, wparam: WPARAM, colour: u32) -> LRESULT {
        if self.is_held(HDC(wparam.0 as _)) {
            return LRESULT(1);
        }
        let mut below = RECT::default();
        let Scroll { lines, first, .. } = self.scroll();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut below);
            below.top = ((lines - first.min(lines)) * self.row_height() as usize).min(below.bottom as usize) as i32;
            let (dc, brush) = (HDC(wparam.0 as _), GetStockObject(DC_BRUSH));
            SetDCBrushColor(dc, COLORREF(bgr(colour) as u32));
            FillRect(dc, &below, HBRUSH(brush.0));
        }
        LRESULT(1)
    }
}

/// The row and the length that somebody was told last, and has made room for.
#[derive(Default)]
struct Told(Cell<Option<(usize, usize)>>);

impl Told {
    /// Answers `LB_GETTEXT` and `LB_GETTEXTLEN`.
    fn answer(&self, message: u32, row: usize, lparam: LPARAM, text: &str) -> LRESULT {
        let units: Vec<u16> = text.encode_utf16().collect();
        let told = self.0.take().filter(|(other, _)| *other == row).map(|(_, len)| len);
        if message == LB_GETTEXTLEN {
            // If two ask at the same time, neither gets more than it has room for.
            let len = told.map_or(units.len(), |told| told.min(units.len()));
            self.0.set(Some((row, len)));
            return LRESULT(len as isize);
        }
        // The row can have another text by now. Without knowing how much room there is, nothing can be written.
        let Some(len) = told.map(|told| told.min(units.len())) else { return LRESULT(LB_ERR as isize) };
        let room = lparam.0 as *mut u16;
        unsafe {
            room.copy_from_nonoverlapping(units.as_ptr(), len);
            room.add(len).write(0);
        }
        LRESULT(len as isize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_never_needs_more_room_than_was_told() {
        let told = Told::default();
        let mut room = [7u16; 12];
        let place = LPARAM(room.as_mut_ptr() as isize);
        // Nobody asked how long it is, or it was another row.
        assert_eq!(told.answer(LB_GETTEXT, 1, place, "city").0, LB_ERR as isize);
        assert_eq!(told.answer(LB_GETTEXTLEN, 1, LPARAM(0), "city").0, 4);
        assert_eq!(told.answer(LB_GETTEXT, 2, place, "city").0, LB_ERR as isize);
        assert_eq!(room, [7; 12]);
        // It became longer in between, or shorter.
        told.answer(LB_GETTEXTLEN, 1, LPARAM(0), "city");
        assert_eq!(told.answer(LB_GETTEXT, 1, place, "cities of the world").0, 4);
        assert_eq!((String::from_utf16_lossy(&room[..4]), &room[4..6]), ("citi".into(), &[0, 7][..]));
        told.answer(LB_GETTEXTLEN, 1, LPARAM(0), "city");
        assert_eq!(told.answer(LB_GETTEXT, 1, place, "a").0, 1);
        assert_eq!(room[..2], [97, 0]);
        // Two ask at the same time.
        told.answer(LB_GETTEXTLEN, 1, LPARAM(0), "city");
        assert_eq!(told.answer(LB_GETTEXTLEN, 1, LPARAM(0), "cities").0, 4);
        assert_eq!(told.answer(LB_GETTEXT, 1, place, "cities").0, 4);
    }
}
