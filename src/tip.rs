//! The small window with an explanation of what is under the mouse.
use std::cell::Cell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HFONT;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, w};

use crate::menu::Look;

pub struct Tip {
    /// Made for the first tip, as that takes longer than all the other small windows, and many are never needed.
    hwnd: Cell<Option<HWND>>,
    owner: HWND,
    look: Cell<Option<TipLook>>,
    /// What the shown one is about.
    about: Cell<Option<usize>>,
}

#[derive(Clone, Copy)]
struct TipLook {
    is_dark: bool,
    font: HFONT,
    width: i32,
}

impl Tip {
    /// For things in the window `owner`.
    pub fn new(owner: HWND) -> Tip {
        Tip { hwnd: Cell::default(), owner, look: Cell::default(), about: Cell::default() }
    }

    fn window(&self) -> HWND {
        if let Some(hwnd) = self.hwnd.get() {
            return hwnd;
        }
        let (style, any) = (WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP), CW_USEDEFAULT);
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, style, any, any, any, any, Some(self.owner), None, None, None,
            )
        };
        // Everything works without tips too.
        let hwnd = hwnd.unwrap_or_default();
        self.hwnd.set(Some(hwnd));
        self.follow_look();
        hwnd
    }

    /// The font and colours have changed.
    pub fn set_look(&self, look: &Look) {
        // Without a largest width, Windows leaves out the shortcut in some tips.
        self.look.set(Some(TipLook { is_dark: look.theme().dark, font: look.font(), width: look.scale(400) }));
        self.follow_look();
    }

    fn follow_look(&self) {
        let (Some(hwnd), Some(look)) = (self.hwnd.get(), self.look.get()) else { return };
        unsafe {
            let _ = SetWindowTheme(hwnd, if look.is_dark { w!("DarkMode_Explorer") } else { w!("Explorer") }, None);
            SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(look.font.0 as usize)), Some(LPARAM(0)));
            SendMessageW(hwnd, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(look.width as isize)));
        }
    }

    /// Shows `text` when the mouse rests in `area`, in place of what there was. `about` is any number for the thing.
    pub fn show(&self, about: usize, area: RECT, text: &str) {
        self.hide();
        let text = HSTRING::from(text);
        let mut info = self.info(about);
        info.rect = area;
        info.lpszText = PWSTR(text.as_ptr().cast_mut());
        self.send(TTM_ADDTOOLW, &info);
        self.about.set(Some(about));
    }

    pub fn hide(&self) {
        if let Some(about) = self.about.take() {
            self.send(TTM_DELTOOLW, &self.info(about));
        }
    }

    fn info(&self, about: usize) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            uId: about,
            ..Default::default()
        }
    }

    fn send(&self, message: u32, info: &TTTOOLINFOW) {
        unsafe {
            SendMessageW(self.window(), message, None, Some(LPARAM(std::ptr::from_ref(info) as isize)));
        }
    }
}
