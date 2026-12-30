//! The bar for Find and Replace below the toolbar: its two text fields, and where everything in it goes.
use std::cell::{Cell, RefCell};
use std::ops::Range;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::dialog::Dialog;
use crate::menu::Look;
use crate::picker::{keep_steady, name_window, paint_cue};
use crate::theme::bgr;

/// Sizes at 96 dots per inch.
const FIELD: i32 = 30;
const FIELD_WIDTH: i32 = 270;
/// Fields that would be narrower than this don't go in one line.
const LEAST_WIDTH: i32 = 200;
const PAD: i32 = 7;
const LEFT: i32 = 12;
const GAP: i32 = 8;
const BUTTON: i32 = 34;
const BUTTON_GAP: i32 = 2;
const BUTTON_HEIGHT: i32 = 28;
const LINE: i32 = 9;
/// Between the close button and the edge, as in the toolbar.
const RIGHT: i32 = 6;
/// Matches that are counted and marked. Going to the next one works for all.
pub const LIMIT: usize = 10_000;

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Shown {
    #[default]
    Closed,
    Find,
    Replace,
}

/// Where the parts of the bar go.
#[derive(Debug, PartialEq)]
pub struct Places {
    /// The height of the whole bar.
    pub height: i32,
    pub needle: RECT,
    pub replacement: RECT,
    /// Previous, next, match case, whole word, close, replace, replace all.
    pub buttons: [RECT; 7],
    /// The lines between two groups of buttons.
    pub lines: Vec<POINT>,
}

/// Places everything in a bar that is `width` wide and starts at `top`. The parts to replace go below the
/// others if there is no room beside them. `words` are the widths of the two buttons to replace, and
/// `scale` turns a size into pixels.
pub fn places(width: i32, top: i32, shown: Shown, words: [i32; 2], scale: impl Fn(i32) -> i32) -> Places {
    let (button, gap, small) = (scale(BUTTON), scale(GAP), scale(BUTTON_GAP));
    let left = scale(LEFT);
    let close = width - scale(RIGHT) - button;
    // Everything beside a field: first what is for finding, then what is for replacing.
    let tools = gap + 4 * button + 3 * small + scale(LINE) + gap;
    let actions = gap + words[0] + gap + words[1] + gap;
    let shared = (close - left - tools - gap - actions) / 2;
    let both = shown == Shown::Replace;
    let beside = both && shared >= scale(LEAST_WIDTH);
    let most = if beside { shared } else { (close - tools - left).min(width - left - actions) };
    let field_width = most.min(scale(FIELD_WIDTH)).max(scale(60));

    let row = |index: i32| top + scale(PAD) + index * (scale(FIELD) + scale(PAD) - scale(1));
    let middle = |index: i32| row(index) + scale(FIELD) / 2;
    let field = |index, x: i32| {
        let top = row(index);
        RECT { left: x, top, right: x + field_width, bottom: top + scale(FIELD) }
    };
    let at = |index, x: i32, width: i32| {
        let top = row(index) + (scale(FIELD) - scale(BUTTON_HEIGHT)) / 2;
        RECT { left: x, top, right: x + width, bottom: top + scale(BUTTON_HEIGHT) }
    };
    let up = left + field_width + gap;
    let next = up + button + small;
    let case = next + button + small + scale(LINE);
    let word = case + button + small;
    let mut lines = vec![POINT { x: (next + button + case) / 2, y: middle(0) }];
    let (second, start) = if beside { (0, word + button + 2 * gap) } else { (1, left) };
    if beside {
        lines.push(POINT { x: word + button + gap, y: middle(0) });
    }
    let one = start + field_width + gap;
    Places {
        height: match shown {
            Shown::Closed => 0,
            Shown::Replace if !beside => row(1) + scale(FIELD) + scale(PAD) - top,
            _ => scale(FIELD) + 2 * scale(PAD),
        },
        needle: field(0, left),
        replacement: field(second, start),
        buttons: [
            at(0, up, button),
            at(0, next, button),
            at(0, case, button),
            at(0, word, button),
            at(0, close, button),
            at(second, one, words[0]),
            at(second, one + words[0] + gap, words[1]),
        ],
        lines,
    }
}

/// What the field says about the matches: `current` is the one that is selected.
fn count_text(asked: bool, current: Option<usize>, count: usize) -> String {
    let all = if count > LIMIT { "10,000+".to_string() } else { count.to_string() };
    match current {
        _ if !asked => String::new(),
        _ if count == 0 => "No results".to_string(),
        Some(index) => format!("{} of {all}", index + 1),
        None => format!("{all} found"),
    }
}

pub struct FindBar {
    pub needle: HWND,
    pub replacement: HWND,
    pub shown: Cell<Shown>,
    pub case: Cell<bool>,
    pub word: Cell<bool>,
    /// All places with the text, up to one more than `LIMIT`.
    pub matches: RefCell<Vec<Range<usize>>>,
    /// The one that is selected, which has a mark of its own.
    pub current: Cell<Option<usize>>,
    /// Whether the text has changed since the matches were looked up.
    pub stale: Cell<bool>,
    /// Whether the search began in the preview, so that what is found is selected there too.
    pub from_preview: Cell<bool>,
    /// Set while the program itself fills in a field.
    filling: Cell<bool>,
    /// The field that gets the keyboard back when the window becomes active again.
    back: Cell<Option<HWND>>,
    background: Cell<HBRUSH>,
}

/// What the two fields are for.
const HINTS: [&str; 2] = ["Find", "Replace with"];

impl FindBar {
    pub fn new(owner: HWND, instance: HINSTANCE) -> Result<FindBar> {
        let field = |hint: &str| unsafe {
            let style = WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
            let class = w!("EDIT");
            let none = WINDOW_EX_STYLE(0);
            let edit =
                CreateWindowExW(none, class, None, style, 0, 0, 0, 0, Some(owner), None, Some(instance), None)?;
            let _ = name_window(edit, hint);
            keep_steady(edit);
            let _ = SetWindowSubclass(edit, Some(field_procedure), 1, 0);
            Result::Ok(edit)
        };
        Ok(FindBar {
            needle: field(HINTS[0])?,
            replacement: field(HINTS[1])?,
            shown: Cell::default(),
            case: Cell::default(),
            word: Cell::default(),
            matches: RefCell::default(),
            current: Cell::default(),
            stale: Cell::default(),
            from_preview: Cell::default(),
            filling: Cell::default(),
            back: Cell::default(),
            background: Cell::default(),
        })
    }

    pub fn is_open(&self) -> bool {
        self.shown.get() != Shown::Closed
    }

    pub fn is_field(&self, window: HWND) -> bool {
        !window.is_invalid() && (window == self.needle || window == self.replacement)
    }

    /// Whether there is typing to take back in the field with the keyboard.
    pub fn can_undo(&self) -> bool {
        self.focused().is_some_and(|field| unsafe { SendMessageW(field, EM_CANUNDO, None, None) }.0 != 0)
    }

    pub fn undo(&self) {
        if let Some(field) = self.focused() {
            unsafe { SendMessageW(field, WM_UNDO, None, None) };
        }
    }

    /// The field with the keyboard.
    pub fn focused(&self) -> Option<HWND> {
        Some(unsafe { GetFocus() }).filter(|window| self.is_field(*window))
    }

    /// The window is no longer the active one.
    pub fn remember_focus(&self) {
        self.back.set(self.focused());
    }

    /// Gives the keyboard back to the field that had it. Returns false if none had.
    pub fn restore_focus(&self) -> bool {
        let field = self.back.take().filter(|_| self.is_open());
        if let Some(field) = field {
            unsafe {
                let _ = SetFocus(Some(field));
            }
        }
        field.is_some()
    }

    pub fn text(&self) -> String {
        Dialog::text_of(self.needle)
    }

    /// Fills in what to look for, without looking for it.
    pub fn fill(&self, text: &str) {
        self.filling.set(true);
        unsafe {
            let _ = SetWindowTextW(self.needle, &HSTRING::from(text));
        }
        self.filling.set(false);
    }

    pub fn is_filling(&self) -> bool {
        self.filling.get()
    }

    /// Puts the keyboard in a field, with its text selected.
    pub fn focus(&self, field: HWND) {
        unsafe {
            let _ = SetFocus(Some(field));
            SendMessageW(field, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    /// Deletes the word before the caret.
    pub fn delete_word(&self, field: HWND) {
        let (mut start, mut end) = (0u32, 0u32);
        let ask = |message, wparam, lparam| unsafe {
            SendMessageW(field, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)));
        };
        ask(EM_GETSEL, &raw mut start as usize, &raw mut end as isize);
        if start == end {
            let text: Vec<u16> = Dialog::text_of(field).encode_utf16().take(start as usize).collect();
            let is_space = |unit: &u16| *unit == ' ' as u16;
            let word = text.iter().rposition(|unit| !is_space(unit)).map_or(0, |last| last + 1);
            start = text[..word].iter().rposition(is_space).map_or(0, |space| space + 1) as u32;
            ask(EM_SETSEL, start as usize, end as isize);
        }
        let nothing = [0u16];
        ask(EM_REPLACESEL, 1, nothing.as_ptr() as isize);
    }

    /// The font and colours have changed.
    pub fn set_look(&self, look: &Look) {
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(look.theme().editor) as u32));
            let _ = DeleteObject(self.background.replace(brush).into());
            for field in [self.needle, self.replacement] {
                SendMessageW(field, WM_SETFONT, Some(WPARAM(look.text.0 as usize)), Some(LPARAM(1)));
            }
        }
    }

    /// Writes what a field is for while it is empty.
    pub fn draw_hint(&self, field: HWND, look: &Look) {
        paint_cue(field, HINTS[(field == self.replacement) as usize], look);
    }

    /// Windows only paints the letter that was taken out, and not the hint that can be seen after the last one.
    pub fn replacement_typed(&self) {
        unsafe {
            if GetWindowTextLengthW(self.replacement) == 0 {
                let _ = InvalidateRect(Some(self.replacement), None, true);
            }
        }
    }

    /// Answers `WM_CTLCOLOREDIT` for a field.
    pub fn colours(&self, dc: HDC, look: &Look) -> LRESULT {
        unsafe {
            SetTextColor(dc, COLORREF(bgr(look.theme().text) as u32));
            SetBkColor(dc, COLORREF(bgr(look.theme().editor) as u32));
        }
        LRESULT(self.background.get().0 as isize)
    }

    fn count(&self) -> String {
        let asked = unsafe { GetWindowTextLengthW(self.needle) } > 0;
        count_text(asked, self.current.get(), self.matches.borrow().len())
    }

    /// Puts the fields in their frames, or hides them.
    pub fn arrange(&self, places: Option<&Places>, look: &Look) {
        let place = |field: HWND, frame: Option<RECT>, room: i32| unsafe {
            let Some(frame) = frame else {
                let _ = ShowWindow(field, SW_HIDE);
                return;
            };
            let (pad, line) = (look.scale(10), look.text_height());
            let top = (frame.top + frame.bottom - line) / 2;
            let width = (frame.right - frame.left - 2 * pad - room).max(0);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(field, None, frame.left + pad, top, width, line, flags);
        };
        let count = self.count();
        let room = if count.is_empty() { 0 } else { look.text_width(&count) + look.scale(8) };
        place(self.needle, places.map(|places| places.needle), room);
        let both = self.shown.get() == Shown::Replace;
        place(self.replacement, places.filter(|_| both).map(|places| places.replacement), 0);
    }

    /// Draws the frames of the fields, and the number of matches.
    pub fn draw(&self, dc: HDC, places: &Places, look: &Look) {
        let (theme, focus) = (look.theme(), self.focused());
        let frame = |field: HWND, area| {
            look.show_box(dc, area, theme.bar, focus == Some(field));
        };
        frame(self.needle, places.needle);
        if self.shown.get() == Shown::Replace {
            frame(self.replacement, places.replacement);
        }
        let count = self.count();
        if count.is_empty() {
            return; // `DrawTextW` crashes on empty text.
        }
        let mut units: Vec<u16> = count.encode_utf16().collect();
        let mut area = RECT { right: places.needle.right - look.scale(10), ..places.needle };
        let colour = if self.matches.borrow().is_empty() { theme.alerts[4] } else { theme.muted };
        unsafe {
            SelectObject(dc, look.text.into());
            SetTextColor(dc, COLORREF(bgr(colour) as u32));
            DrawTextW(dc, &mut units, &mut area, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
    }
}

/// The field with the handle in `wparam` was painted.
pub const WM_FIELD_PAINTED: u32 = WM_APP + 8;

/// Lets the window show its own menu for a right click, and write in an empty field.
extern "system" fn field_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_CONTEXTMENU
            && let Ok(owner) = GetParent(edit)
        {
            return SendMessageW(owner, message, Some(WPARAM(edit.0 as usize)), Some(lparam));
        }
        let done = DefSubclassProc(edit, message, wparam, lparam);
        if message == WM_PAINT
            && let Ok(owner) = GetParent(edit)
        {
            SendMessageW(owner, WM_FIELD_PAINTED, Some(WPARAM(edit.0 as usize)), None);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_says_how_many_there_are() {
        assert_eq!(count_text(false, None, 0), "");
        assert_eq!(count_text(true, None, 0), "No results");
        assert_eq!(count_text(true, None, 1), "1 found");
        assert_eq!(count_text(true, Some(1), 5), "2 of 5");
        assert_eq!(count_text(true, Some(9_999), LIMIT), "10000 of 10000");
        assert_eq!(count_text(true, Some(3), LIMIT + 1), "4 of 10,000+");
    }

    /// The parts of the bar in a window that is `width` wide, both in pixels at 96 dots per inch.
    fn at(width: i32, dpi: i32, shown: Shown) -> Places {
        let scale = |size: i32| size * dpi / 96;
        places(scale(width), scale(78), shown, [scale(66), scale(84)], scale)
    }

    #[test]
    fn everything_fits_in_the_narrowest_window() {
        for dpi in [96, 120, 144, 168, 192, 288] {
            let scale = |size: i32| size * dpi / 96;
            for width in [404, 600, 700] {
                let places = at(width, dpi, Shown::Replace);
                let [up, next, case, word, close, one, all] = places.buttons;
                let row = [places.needle, up, next, case, word, close];
                assert!(row.windows(2).all(|two| two[0].right < two[1].left), "{width} at {dpi}: {places:?}");
                assert!(places.replacement.right < one.left && one.right < all.left, "{width} at {dpi}");
                assert!(close.right <= scale(width) && all.right <= scale(width), "{width} at {dpi}");
                assert!(places.needle.right - places.needle.left >= scale(150), "{width} at {dpi}");
                assert!(places.needle.bottom < places.replacement.top);
                assert!(places.replacement.bottom < scale(78) + places.height);
                assert!(next.right < places.lines[0].x && places.lines[0].x < case.left);
            }
        }
    }

    #[test]
    fn a_wide_window_shows_all_in_one_line() {
        for dpi in [96, 120, 144, 168, 192, 288] {
            let scale = |size: i32| size * dpi / 96;
            for width in [820, 1000, 1300, 2500] {
                let places = at(width, dpi, Shown::Replace);
                let [up, next, case, word, close, one, all] = places.buttons;
                let row = [places.needle, up, next, case, word, places.replacement, one, all, close];
                assert!(row.windows(2).all(|two| two[0].right < two[1].left), "{width} at {dpi}: {places:?}");
                assert_eq!(places.needle.top, places.replacement.top, "{width} at {dpi}");
                assert_eq!(places.height, at(width, dpi, Shown::Find).height);
                assert!(close.right <= scale(width));
                let wide = |field: RECT| field.right - field.left;
                assert!(wide(places.needle) >= scale(200) && wide(places.replacement) >= scale(200));
                assert!(word.right < places.lines[1].x && places.lines[1].x < places.replacement.left);
            }
        }
    }

    #[test]
    fn only_replacing_needs_a_second_line() {
        let heights = [Shown::Closed, Shown::Find, Shown::Replace].map(|shown| at(500, 96, shown).height);
        assert_eq!(heights[0], 0);
        assert!(heights[1] > 0 && heights[2] > heights[1]);
        assert_eq!(at(500, 96, Shown::Find).lines.len(), 1);
        assert_eq!(at(500, 96, Shown::Find).needle, at(1300, 96, Shown::Find).needle);
    }
}
