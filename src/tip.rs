//! The small window with an explanation of what is under the mouse.
use std::cell::Cell;

use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, w};

use crate::menu::Look;

pub struct Tip {
    hwnd: HWND,
    owner: HWND,
    /// What the shown one is about.
    about: Cell<Option<usize>>,
}

impl Tip {
    /// For things in the window `owner`.
    pub fn new(owner: HWND) -> Tip {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner),
                None,
                None,
                None,
            )
        };
        // Everything works without tips too.
        Tip { hwnd: hwnd.unwrap_or_default(), owner, about: Cell::new(None) }
    }

    /// The font and colours have changed.
    pub fn set_look(&self, look: &Look) {
        unsafe {
            let name = if look.theme().dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
            let _ = SetWindowTheme(self.hwnd, name, None);
            SendMessageW(self.hwnd, WM_SETFONT, Some(WPARAM(look.text.0 as usize)), Some(LPARAM(0)));
            // Without a largest width, Windows leaves out the shortcut in some tips.
            SendMessageW(self.hwnd, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(look.scale(400) as isize)));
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
            SendMessageW(self.hwnd, message, None, Some(LPARAM(std::ptr::from_ref(info) as isize)));
        }
    }
}
