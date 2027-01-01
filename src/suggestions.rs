//! The small list below a word that is being written. The keyboard stays in the text, which tells the list what to do.
use std::cell::{Cell, OnceCell, RefCell};

use mdcore::completion::{Source, Suggestion};
use mdcore::minimap::Scroll;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::canvas::{Round, mix};
use crate::dialog::track_leaving;
use crate::gloss::{Behind, EDGE, ROUND};
use crate::icons;
use crate::menu::{Look, round, text_size};
use crate::scroll_bar::{self, ScrollBar, WM_BAR_MOVED};
use crate::table_grid;
use crate::theme::bgr;

/// Tells the owner that a row was clicked, which is in `wparam`.
pub const WM_SUGGESTED: u32 = WM_APP + 46;
/// Sizes at 96 dots per inch: above and below the rows, the column with the icons, and what is right of the words.
const AROUND: i32 = 5;
const ICONS: i32 = 34;
const SIDE: i32 = 14;
const LEAST: i32 = 170;
const MOST: i32 = 460;
/// How many rows there are at once.
const ROWS: usize = 8;
/// The key that takes the chosen word.
const KEY: &str = "Enter";

#[derive(Default)]
pub struct List {
    /// It is made when it is needed for the first time. The window borrows it.
    window: OnceCell<Box<Window>>,
}

struct Window {
    hwnd: HWND,
    owner: HWND,
    bar: ScrollBar,
    shown: RefCell<Option<Shown>>,
    first: Cell<usize>,
    chosen: Cell<usize>,
    /// The row under the mouse.
    hot: Cell<Option<usize>>,
    wheel: Cell<i32>,
}

struct Shown {
    words: Vec<Suggestion>,
    /// How many letters of each are written already.
    typed: usize,
    look: Look,
    font: HFONT,
    row: i32,
}

impl Drop for Shown {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.into());
        }
    }
}

impl List {
    /// Shows these words at `place`, which is that of the written word on the screen. `font` is that of the editor, and
    /// its size in points.
    pub fn show(
        &self, owner: HWND, place: RECT, words: Vec<Suggestion>, typed: usize, look: &Look, font: (&str, i32),
    ) -> Result<()> {
        if self.window.get().is_none() {
            let _ = self.window.set(Window::new(owner)?);
        }
        if let Some(window) = self.window.get() {
            window.show(place, words, typed, look, font);
        }
        Ok(())
    }

    fn open(&self) -> Option<&Window> {
        self.window.get().map(|window| &**window).filter(|window| window.shown.borrow().is_some())
    }

    pub fn is_open(&self) -> bool {
        self.open().is_some()
    }

    pub fn hide(&self) {
        if let Some(window) = self.open() {
            window.shown.take();
            unsafe {
                let _ = ShowWindow(window.hwnd, SW_HIDE);
            }
        }
    }

    /// Puts the list where the written word is now.
    pub fn follow(&self, place: RECT) {
        if let Some(window) = self.open() {
            window.place(place);
        }
    }

    /// Goes down in the list, or up. A step at the end leads to the other one.
    pub fn step(&self, by: isize) {
        let Some(window) = self.open() else { return };
        let (count, chosen) = (window.count() as isize, window.chosen.get() as isize);
        let next = if by.abs() == 1 { (chosen + by).rem_euclid(count) } else { (chosen + by).clamp(0, count - 1) };
        window.choose(next as usize);
    }

    /// How far a page goes.
    pub fn page(&self) -> isize {
        ROWS as isize - 1
    }

    /// The word of a row, or the chosen one.
    pub fn word(&self, row: Option<usize>) -> Option<String> {
        let window = self.open()?;
        let shown = window.shown.borrow();
        shown.as_ref()?.words.get(row.unwrap_or(window.chosen.get())).map(|one| one.word.clone())
    }
}

impl Window {
    fn new(owner: HWND) -> Result<Box<Window>> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DROPSHADOW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykWords"),
                ..Default::default()
            };
            // Fails harmlessly when the class is already there.
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("StrykWords"), w!("Suggestions"), WS_POPUP | WS_CLIPCHILDREN,
                0, 0, 0, 0, Some(owner), None, Some(instance), None,
            )?;
            round(hwnd);
            let window = Box::new(Window {
                hwnd,
                owner,
                bar: ScrollBar::new(hwnd, hwnd, hwnd, false)?,
                shown: RefCell::default(),
                first: Cell::default(),
                chosen: Cell::default(),
                hot: Cell::default(),
                wheel: Cell::default(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(&*window) as isize);
            Ok(window)
        }
    }

    fn show(&self, place: RECT, words: Vec<Suggestion>, typed: usize, look: &Look, (name, points): (&str, i32)) {
        let font = unsafe {
            CreateFontW(
                -(points * look.dpi / 72), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(name),
            )
        };
        let (widest, high) = unsafe {
            let dc = CreateCompatibleDC(None);
            let sizes = words.iter().map(|one| text_size(dc, font, &one.word));
            let most = sizes.fold((0, 0), |most, size| (size.cx.max(most.0), size.cy.max(most.1)));
            let _ = DeleteDC(dc);
            most
        };
        let row = (high + look.scale(6)).max(look.scale(24));
        let key = look.text_width(KEY) + look.scale(2 * SIDE);
        let bar = if words.len() > ROWS { look.scale(scroll_bar::ROOM) } else { 0 };
        let width = (look.scale(ICONS) + widest + key + bar).clamp(look.scale(LEAST), look.scale(MOST));
        let height = words.len().min(ROWS) as i32 * row + 2 * look.scale(AROUND);
        self.first.set(0);
        self.chosen.set(0);
        self.hot.set(None);
        self.bar.set_look(look.theme(), look.gloss().flat());
        self.shown.replace(Some(Shown { words, typed, look: look.clone(), font, row }));
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.hwnd, None, 0, 0, width, height, flags);
        }
        self.place(place);
        let area = RECT {
            left: width - bar - look.scale(2),
            top: look.scale(AROUND),
            right: width - look.scale(2),
            bottom: height - look.scale(AROUND),
        };
        self.bar.place((bar > 0).then_some(area));
        self.bar.follow(self.scroll());
        self.redraw();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    /// The letters are right below those in the text.
    fn place(&self, place: RECT) {
        let (icons, gap) = match &*self.shown.borrow() {
            Some(shown) => (shown.look.scale(ICONS), shown.look.scale(3)),
            None => return,
        };
        let mut area = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut area);
            let place = RECT { left: place.left - icons, ..place };
            let (left, top) = table_grid::place(place, area.right - area.left, area.bottom - area.top, gap);
            let _ = SetWindowPos(self.hwnd, None, left, top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn count(&self) -> usize {
        self.shown.borrow().as_ref().map_or(0, |shown| shown.words.len())
    }

    fn scroll(&self) -> Scroll {
        Scroll { lines: self.count(), first: self.first.get(), page: ROWS, rows: 0 }
    }

    fn scroll_to(&self, first: usize) {
        self.first.set(first.min(self.count().saturating_sub(ROWS)));
        self.bar.follow(self.scroll());
        self.redraw();
    }

    fn choose(&self, row: usize) {
        self.chosen.set(row);
        self.scroll_to(self.first.get().clamp((row + 1).saturating_sub(ROWS), row));
    }

    fn row_at(&self, lparam: LPARAM) -> Option<usize> {
        let y = (lparam.0 >> 16) as i16 as i32;
        let shown = self.shown.borrow();
        let shown = shown.as_ref()?;
        let from = y - shown.look.scale(AROUND);
        let row = usize::try_from(from.div_euclid(shown.row)).ok().filter(|row| *row < ROWS)? + self.first.get();
        (row < shown.words.len()).then_some(row)
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    unsafe fn paint(&self) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        let shown = self.shown.borrow();
        let (width, height) = (client.right.max(1), client.bottom.max(1));
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.hwnd, &mut paint);
            if let Some(shown) = shown.as_ref() {
                let dc = CreateCompatibleDC(Some(screen));
                let bitmap = CreateCompatibleBitmap(screen, width, height);
                let before = SelectObject(dc, bitmap.into());
                self.draw(dc, shown, client);
                let _ = BitBlt(screen, 0, 0, width, height, Some(dc), 0, 0, SRCCOPY);
                SelectObject(dc, before);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
            }
            let _ = EndPaint(self.hwnd, &paint);
        }
    }

    unsafe fn draw(&self, dc: HDC, shown: &Shown, client: RECT) {
        let (look, theme, gloss) = (&shown.look, shown.look.theme(), shown.look.gloss());
        let bar = if shown.words.len() > ROWS { look.scale(scroll_bar::ROOM) } else { 0 };
        let area = |index: usize| {
            let top = look.scale(AROUND) + index as i32 * shown.row;
            RECT { left: 0, top, right: client.right - bar, bottom: top + shown.row }
        };
        let rows = shown.words.iter().enumerate().skip(self.first.get()).take(ROWS).enumerate();
        let mut canvas = gloss.surface(client.right.max(1), client.bottom.max(1), 0, client.bottom.max(1));
        for (index, (row, _)) in rows.clone() {
            let area = area(index);
            if row == self.chosen.get() {
                gloss.draw_behind(&mut canvas, area, Behind::Chosen, look.dpi);
            } else if Some(row) == self.hot.get() {
                let edge = look.scale(EDGE);
                let inner = RECT { left: area.left + edge, right: area.right - edge, ..area };
                let colour = mix(gloss.flat(), theme.text, 24);
                canvas.shape(inner, Round::all(look.scale(ROUND)), &[colour], 256);
            }
        }
        canvas.show(dc);
        unsafe { SetBkMode(dc, TRANSPARENT) };
        let write = |text: &str, font: HFONT, mut area: RECT, colour: u32, format: DRAW_TEXT_FORMAT| unsafe {
            let mut units: Vec<u16> = text.encode_utf16().collect();
            if !units.is_empty() && area.left < area.right {
                let before = SelectObject(dc, font.into());
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                DrawTextW(dc, &mut units, &mut area, format | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                SelectObject(dc, before);
            }
        };
        for (index, (row, one)) in rows {
            let (area, is_chosen) = (area(index), row == self.chosen.get());
            let (icon, colour) = match one.source {
                Source::Text => (icons::TEXT_STYLE, gloss.muted),
                Source::Language => (icons::CODE, theme.keyword),
                Source::Tab => (icons::FILES, gloss.muted),
            };
            let place = RECT { left: look.scale(EDGE), right: look.scale(ICONS), ..area };
            write(icon, look.small_icons, place, if is_chosen { gloss.on_glass } else { colour }, DT_CENTER);
            let mut right = area.right - look.scale(SIDE);
            if is_chosen {
                write(KEY, look.font(), RECT { right, ..area }, gloss.on_glass, DT_RIGHT);
                right -= look.text_width(KEY) + look.scale(SIDE);
            }
            // What is written already stands out.
            let split = one.word.char_indices().nth(shown.typed).map_or(one.word.len(), |(at, _)| at);
            let (typed, rest) = one.word.split_at(split);
            let left = look.scale(ICONS);
            let middle = left + text_size(dc, shown.font, typed).cx;
            let (strong, text) =
                if is_chosen { (gloss.on_glass, gloss.on_glass) } else { (gloss.accent, theme.text) };
            write(typed, shown.font, RECT { left, right, ..area }, strong, DT_LEFT);
            write(rest, shown.font, RECT { left: middle, right, ..area }, text, DT_LEFT | DT_END_ELLIPSIS);
        }
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let window = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref();
        let Some(window) = window else { return DefWindowProcW(hwnd, message, wparam, lparam) };
        let set_hot = |row| {
            if window.hot.replace(row) != row {
                window.redraw();
            }
        };
        match message {
            WM_PAINT => window.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            // The keyboard stays in the text.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                set_hot(window.row_at(lparam));
                track_leaving(hwnd);
            }
            WM_MOUSELEAVE => set_hot(None),
            WM_MOUSEWHEEL => {
                set_hot(None);
                window.scroll_to(scroll_bar::turned(window.scroll(), &window.wheel, wparam));
            }
            WM_BAR_MOVED => window.scroll_to(wparam.0),
            WM_LBUTTONUP => {
                if let Some(row) = window.row_at(lparam) {
                    // Once this is done, as the answer hides the window.
                    let _ = PostMessageW(Some(window.owner), WM_SUGGESTED, WPARAM(row), LPARAM(0));
                }
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}
