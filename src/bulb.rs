//! The light bulb beside the text. A click on it shows what can be done at that place.
use std::cell::{Cell, OnceCell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::canvas::{Canvas, Round, mix};
use crate::dialog::track_leaving;
use crate::icons;
use crate::menu::Look;
use crate::theme::bgr;
use crate::tip::Tip;

/// Tells the owner that the bulb was clicked.
pub const WM_BULB: u32 = WM_APP + 47;
/// The width and height, at 96 dots per inch. In lines that are lower, it is smaller.
pub const SIDE: i32 = 22;
/// Below this, the icon is a small one.
const SMALL: i32 = 20;

#[derive(Default)]
pub struct Bulb {
    /// It is made when it is needed for the first time. The window borrows it.
    window: OnceCell<Box<Window>>,
}

struct Window {
    hwnd: HWND,
    owner: HWND,
    /// What the wheel is for.
    scrolled: HWND,
    look: RefCell<Option<Look>>,
    tip: Tip,
    /// Whether it is where the text says, even if that is out of sight.
    is_on: Cell<bool>,
    area: Cell<Option<RECT>>,
    is_hot: Cell<bool>,
    /// Whether its menu is open.
    is_open: Cell<bool>,
}

impl Bulb {
    /// Lights it. It is seen once it has a place.
    pub fn light(&self, owner: HWND, scrolled: HWND, look: &Look) -> Result<()> {
        if self.window.get().is_none() {
            let _ = self.window.set(Window::new(owner, scrolled)?);
        }
        if let Some(window) = self.window.get() {
            window.look.replace(Some(look.clone()));
            window.tip.set_look(look);
            window.is_on.set(true);
        }
        Ok(())
    }

    fn lit(&self) -> Option<&Window> {
        self.window.get().map(|window| &**window).filter(|window| window.is_on.get())
    }

    pub fn is_lit(&self) -> bool {
        self.lit().is_some()
    }

    pub fn hide(&self) {
        if let Some(window) = self.lit() {
            window.is_on.set(false);
            window.is_hot.set(false);
            window.place(None);
        }
    }

    /// Puts it into a part of the owner, or hides it while its line is out of sight.
    pub fn place(&self, room: Option<RECT>) {
        if let Some(window) = self.lit() {
            window.place(room);
        }
    }

    /// Where it is on the screen, if it can be seen.
    pub fn on_screen(&self) -> Option<RECT> {
        let window = self.lit().filter(|window| window.area.get().is_some())?;
        let mut area = RECT::default();
        unsafe { GetWindowRect(window.hwnd, &mut area) }.ok()?;
        Some(area)
    }

    pub fn set_open(&self, is_open: bool) {
        if let Some(window) = self.window.get() {
            window.is_open.set(is_open);
            window.redraw();
        }
    }
}

impl Window {
    fn new(owner: HWND, scrolled: HWND) -> Result<Box<Window>> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykBulb"),
                ..Default::default()
            };
            // Fails harmlessly when the class is already there.
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("StrykBulb"), w!("What can be done here"), WS_CHILD | WS_CLIPSIBLINGS,
                0, 0, 0, 0, Some(owner), None, Some(instance), None,
            )?;
            let window = Box::new(Window {
                hwnd,
                owner,
                scrolled,
                look: RefCell::default(),
                tip: Tip::new(hwnd),
                is_on: Cell::default(),
                area: Cell::default(),
                is_hot: Cell::default(),
                is_open: Cell::default(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(&*window) as isize);
            Ok(window)
        }
    }

    fn place(&self, area: Option<RECT>) {
        if self.area.replace(area) == area {
            return;
        }
        self.tip.hide();
        unsafe {
            let Some(area) = area else {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                return;
            };
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), area.left, area.top, width, height, flags);
        }
        self.redraw();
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
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.hwnd, &mut paint);
            if let Some(look) = self.look.borrow().as_ref()
                && client.right > 0
                && client.bottom > 0
            {
                let dc = CreateCompatibleDC(Some(screen));
                let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
                let before = SelectObject(dc, bitmap.into());
                self.draw(dc, look, client);
                let _ = BitBlt(screen, 0, 0, client.right, client.bottom, Some(dc), 0, 0, SRCCOPY);
                SelectObject(dc, before);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
            }
            let _ = EndPaint(self.hwnd, &paint);
        }
    }

    unsafe fn draw(&self, dc: HDC, look: &Look, client: RECT) {
        let theme = look.theme();
        let mut area = client;
        let mut canvas = Canvas::new(client.right, client.bottom);
        canvas.fill(client, &[theme.editor]);
        // A small button, as there can be text around it.
        let edge = look.scale(1).max(1);
        let inner = RECT { left: edge, top: edge, right: client.right - edge, bottom: client.bottom - edge };
        let is_hot = self.is_hot.get() || self.is_open.get();
        let [line, back] = if is_hot { [96, 40] } else { [56, 14] };
        canvas.shape(client, Round::all(look.scale(5)), &[mix(theme.editor, theme.text, line)], 256);
        canvas.shape(inner, Round::all(look.scale(4)), &[mix(theme.editor, theme.text, back)], 256);
        canvas.show(dc);
        let font = if client.bottom < look.scale(SMALL) { look.small_icons } else { look.icons };
        let colour = icons::colour(icons::ALERT, theme.dark).unwrap_or(theme.text);
        let mut units: Vec<u16> = icons::TIP.encode_utf16().collect();
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(bgr(colour) as u32));
            let before = SelectObject(dc, font.into());
            DrawTextW(dc, &mut units, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
            SelectObject(dc, before);
        }
    }

    fn set_hot(&self, is_hot: bool) {
        if self.is_hot.replace(is_hot) == is_hot {
            return;
        }
        self.redraw();
        let mut client = RECT::default();
        if is_hot && unsafe { GetClientRect(self.hwnd, &mut client) }.is_ok() {
            self.tip.show(0, client, "What can be done here (Ctrl+.)");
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
            // The keyboard stays in the text.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                window.set_hot(true);
                track_leaving(hwnd);
            }
            WM_MOUSELEAVE => window.set_hot(false),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => return SendMessageW(window.scrolled, message, Some(wparam), Some(lparam)),
            WM_LBUTTONUP => {
                window.tip.hide();
                let _ = PostMessageW(Some(window.owner), WM_BULB, WPARAM(0), LPARAM(0));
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
