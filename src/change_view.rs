//! The small window below lines that changed. It shows the ones that were there before, and can bring them back.
use std::cell::Cell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::canvas::{Canvas, Round, mix};
use crate::icons;
use crate::menu::{Look, round};
use crate::scroll_bar;
use crate::table_grid;
use crate::theme::bgr;

/// Sizes at 96 dots per inch.
const HEADER: i32 = 34;
const PAD: i32 = 10;
const BUTTON: i32 = 28;
const LEAST: i32 = 340;
const MOST: i32 = 760;
/// Above and below the lines, and how many of them are shown at once.
const AROUND: i32 = 5;
const ROWS: usize = 12;

pub struct View<'a> {
    pub title: String,
    /// The lines that were there before, if there were any.
    pub lines: Vec<&'a str>,
    /// What brings them back is called.
    pub restore: &'static str,
    /// The font of the editor, and its size in points.
    pub font: (&'a str, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Previous,
    Next,
    Restore,
    Close,
}

const BUTTONS: [Answer; 4] = [Answer::Previous, Answer::Next, Answer::Restore, Answer::Close];

struct Window<'a> {
    hwnd: HWND,
    look: &'a Look,
    view: &'a View<'a>,
    font: HFONT,
    line: i32,
    first: Cell<usize>,
    wheel: Cell<i32>,
    /// The button under the mouse, and the one for the Enter key.
    hot: Cell<Option<usize>>,
    focus: Cell<Option<usize>>,
    answer: Cell<Option<Answer>>,
}

/// Shows the window below `lines`, a part of the screen, until it is answered or something else is clicked.
pub fn show(owner: HWND, lines: RECT, look: &Look, view: &View) -> Result<Answer> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("StrykChange"),
            ..Default::default()
        };
        // Fails harmlessly when the class is already there.
        RegisterClassExW(&class);
        let (name, points) = view.font;
        let font = CreateFontW(
            -(points.max(2) * look.dpi / 72), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(name),
        );
        let (widest, line) = measure(font, &view.lines);
        let line = line + look.scale(3);
        let rows = view.lines.len().min(ROWS) as i32;
        let below = if rows > 0 { rows * line + 2 * look.scale(AROUND) } else { 0 };
        let width = (widest + look.scale(2 * PAD + scroll_bar::ROOM)).clamp(look.scale(LEAST), look.scale(MOST));
        let height = look.scale(HEADER) + below;
        let (left, top) = table_grid::place(lines, width, height, look.scale(2));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("StrykChange"), &HSTRING::from(view.title.as_str()), WS_POPUP, left, top, width, height,
            Some(GetAncestor(owner, GA_ROOT)), None, Some(instance), None,
        );
        let hwnd = hwnd.inspect_err(|_| {
            let _ = DeleteObject(font.into());
        })?;
        let window = Window {
            hwnd,
            look,
            view,
            font,
            line,
            first: Cell::default(),
            wheel: Cell::default(),
            hot: Cell::default(),
            focus: Cell::default(),
            answer: Cell::default(),
        };
        window.run();
        let _ = DestroyWindow(hwnd);
        let _ = DeleteObject(font.into());
        Ok(window.answer.get().unwrap_or(Answer::Close))
    }
}

/// How wide the widest line is, and how high all of them are.
unsafe fn measure(font: HFONT, lines: &[&str]) -> (i32, i32) {
    unsafe {
        let dc = GetDC(None);
        let before = SelectObject(dc, font.into());
        let mut metrics = TEXTMETRICW::default();
        let _ = GetTextMetricsW(dc, &mut metrics);
        let width = |line: &&str| {
            // Nobody sees what is further to the right.
            let units: Vec<u16> = line.encode_utf16().take(1000).collect();
            if units.is_empty() { 0 } else { (GetTabbedTextExtentW(dc, &units, None) & 0xFFFF) as i32 }
        };
        let widest = lines.iter().take(1000).map(width).max().unwrap_or(0);
        SelectObject(dc, before);
        ReleaseDC(None, dc);
        (widest, metrics.tmHeight)
    }
}

impl Window<'_> {
    unsafe fn run(&self) {
        unsafe {
            round(self.hwnd);
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, std::ptr::from_ref(self) as isize);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetFocus(Some(self.hwnd));
            let mut message = MSG::default();
            while self.answer.get().is_none() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the outer loops see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            // Destroying the window makes it inactive, which must not reach `self` any more.
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
        }
    }

    fn give(&self, answer: Answer) {
        if self.answer.get().is_none() {
            self.answer.set(Some(answer));
            // Wakes the loop if this came from outside it.
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        client
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Where the buttons are, in the order of `BUTTONS`.
    fn places(&self) -> [RECT; 4] {
        let (look, header) = (self.look, self.look.scale(HEADER));
        let (inset, gap) = (look.scale(4), look.scale(2));
        let mut right = self.client().right - inset;
        let mut place = |width: i32| {
            let area = RECT { left: right - width, top: inset, right, bottom: header - inset };
            right = area.left - gap;
            area
        };
        let (small, wide) = (look.scale(BUTTON), look.text_width(self.view.restore) + look.scale(2 * PAD));
        let (close, restore, next, previous) = (place(small), place(wide), place(small), place(small));
        [previous, next, restore, close]
    }

    fn button_at(&self, at: LPARAM) -> Option<usize> {
        let at = POINT { x: at.0 as i16 as i32, y: (at.0 >> 16) as i16 as i32 };
        self.places().iter().position(|area| unsafe { PtInRect(area, at) }.as_bool())
    }

    fn scroll_to(&self, first: usize) {
        self.first.set(first.min(self.view.lines.len().saturating_sub(ROWS)));
        self.redraw();
    }

    fn key(&self, key: VIRTUAL_KEY) -> bool {
        let first = self.first.get();
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        match key {
            VK_ESCAPE => self.give(Answer::Close),
            // The keys that lead from one change to the next in the text as well.
            VK_F5 => self.give(if down(VK_SHIFT) { Answer::Previous } else { Answer::Next }),
            VK_UP => self.scroll_to(first.saturating_sub(1)),
            VK_DOWN => self.scroll_to(first + 1),
            VK_PRIOR => self.scroll_to(first.saturating_sub(ROWS)),
            VK_NEXT => self.scroll_to(first + ROWS),
            VK_TAB => {
                let count = BUTTONS.len();
                let next = match self.focus.get() {
                    Some(focus) if down(VK_SHIFT) => (focus + count - 1) % count,
                    Some(focus) => (focus + 1) % count,
                    None if down(VK_SHIFT) => count - 1,
                    None => 0,
                };
                self.focus.set(Some(next));
                self.redraw();
            }
            VK_RETURN | VK_SPACE => {
                if let Some(focus) = self.focus.get() {
                    self.give(BUTTONS[focus]);
                }
            }
            _ => return false,
        }
        true
    }

    unsafe fn paint(&self) {
        let (look, theme, client) = (self.look, self.look.theme(), self.client());
        let header = look.scale(HEADER);
        let mut canvas = Canvas::new(client.right, client.bottom);
        canvas.fill(client, &[theme.border]);
        let inner = RECT { left: 1, top: 1, right: client.right - 1, bottom: client.bottom - 1 };
        canvas.fill(inner, &[theme.bar]);
        if !self.view.lines.is_empty() {
            let deleted = theme.changes[2];
            canvas.fill(RECT { top: header, ..inner }, &[mix(theme.editor, deleted, if theme.dark { 40 } else { 26 })]);
            canvas.fill(RECT { top: header, right: inner.left + look.scale(3), ..inner }, &[deleted]);
        }
        let places = self.places();
        for (index, area) in places.iter().enumerate() {
            let is_focus = self.focus.get() == Some(index);
            if self.hot.get() == Some(index) || is_focus {
                let colour = if is_focus { look.accent() } else { theme.hover };
                canvas.shape(*area, Round::all(look.scale(4)), &[colour], 256);
                if is_focus {
                    let line = look.scale(1).max(1);
                    let inside = crate::canvas::inside(*area, line);
                    canvas.shape(inside, Round::all(look.scale(3)), &[theme.hover], 256);
                }
            }
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.hwnd, &mut paint);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            SetBkMode(dc, TRANSPARENT);
            let write = |text: &str, font: HFONT, mut area: RECT, colour: u32, format: DRAW_TEXT_FORMAT| {
                let mut units: Vec<u16> = text.encode_utf16().take(1000).collect();
                if !units.is_empty() {
                    SelectObject(dc, font.into());
                    SetTextColor(dc, COLORREF(bgr(colour) as u32));
                    let format = format | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                    DrawTextW(dc, &mut units, &mut area, format);
                }
            };
            let title = RECT { left: look.scale(PAD), top: 0, right: places[0].left, bottom: header };
            write(&self.view.title, look.font(), title, theme.text, DT_LEFT | DT_END_ELLIPSIS);
            for (button, area) in BUTTONS.iter().zip(places) {
                match button {
                    Answer::Previous => write(icons::UP, look.small_icons, area, theme.text, DT_CENTER),
                    Answer::Next => write(icons::DOWN, look.small_icons, area, theme.text, DT_CENTER),
                    Answer::Restore => write(self.view.restore, look.font(), area, theme.accent, DT_CENTER),
                    Answer::Close => write(icons::CLOSE, look.small_icons, area, theme.text, DT_CENTER),
                }
            }
            let mut top = header + look.scale(AROUND);
            for text in self.view.lines.iter().skip(self.first.get()).take(ROWS) {
                let area = RECT { left: look.scale(PAD), top, right: inner.right - 1, bottom: top + self.line };
                write(text, self.font, area, theme.text, DT_LEFT | DT_EXPANDTABS);
                top = area.bottom;
            }
            let _ = BitBlt(screen, 0, 0, client.right, client.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(self.hwnd, &paint);
        }
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let window = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref();
        let Some(window) = window else { return DefWindowProcW(hwnd, message, wparam, lparam) };
        match message {
            WM_PAINT => window.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            // Alt+F4 must not destroy the window while `run` still waits for it.
            WM_CLOSE => window.give(Answer::Close),
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => window.give(Answer::Close),
            WM_MOUSEMOVE => {
                let hot = window.button_at(lparam);
                if window.hot.replace(hot) != hot {
                    window.redraw();
                }
            }
            WM_LBUTTONUP => {
                if let Some(button) = window.button_at(lparam) {
                    window.give(BUTTONS[button]);
                }
            }
            WM_MOUSEWHEEL => {
                let scroll = mdcore::minimap::Scroll {
                    lines: window.view.lines.len(),
                    first: window.first.get(),
                    page: ROWS,
                    rows: 0,
                };
                window.scroll_to(scroll_bar::turned(scroll, &window.wheel, wparam));
            }
            // With Alt, a key comes as one for the system.
            WM_KEYDOWN | WM_SYSKEYDOWN if window.key(VIRTUAL_KEY(wparam.0 as u16)) => {}
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}
