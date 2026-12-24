//! Command numbers, keyboard shortcuts and menus.
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

pub const FILE_MENU: u16 = 50;
pub const EDIT_MENU: u16 = 51;
pub const VIEW_MENU: u16 = 52;
pub const NEW: u16 = 100;
pub const OPEN: u16 = 101;
pub const SAVE: u16 = 102;
pub const SAVE_AS: u16 = 103;
pub const EXIT: u16 = 104;
pub const UNDO: u16 = 110;
pub const REDO: u16 = 111;
pub const CUT: u16 = 112;
pub const COPY: u16 = 113;
pub const PASTE: u16 = 114;
pub const SELECT_ALL: u16 = 115;
pub const FIND: u16 = 116;
pub const FIND_NEXT: u16 = 117;
pub const FIND_PREVIOUS: u16 = 118;
pub const REPLACE: u16 = 119;
pub const BOLD: u16 = 130;
pub const ITALIC: u16 = 131;
pub const STRIKE: u16 = 132;
pub const CODE: u16 = 133;
pub const LINK: u16 = 134;
pub const BULLETS: u16 = 135;
pub const QUOTE: u16 = 136;
/// `HEADING + level`.
pub const HEADING: u16 = 140;
pub const VIEW_EDITOR: u16 = 150;
pub const VIEW_SPLIT: u16 = 151;
pub const VIEW_PREVIEW: u16 = 152;
pub const WRAP: u16 = 153;
pub const LINE_NUMBERS: u16 = 154;
pub const ZOOM_IN: u16 = 155;
pub const ZOOM_OUT: u16 = 156;
pub const ZOOM_RESET: u16 = 157;
pub const THEME_SYSTEM: u16 = 158;
pub const THEME_LIGHT: u16 = 159;
pub const THEME_DARK: u16 = 160;
/// `RECENT + index`.
pub const RECENT: u16 = 200;

pub fn accelerators() -> Result<HACCEL> {
    let (c, s, a) = (FCONTROL, FSHIFT, FALT);
    let mut table = vec![
        (c, VK_N, NEW), (c, VK_O, OPEN), (c, VK_S, SAVE), (c | s, VK_S, SAVE_AS),
        (c, VK_F, FIND), (c, VK_H, REPLACE), (ACCEL_VIRT_FLAGS(0), VK_F3, FIND_NEXT), (s, VK_F3, FIND_PREVIOUS),
        (c, VK_B, BOLD), (c, VK_I, ITALIC), (c, VK_E, CODE), (c, VK_K, LINK), (c | s, VK_X, STRIKE),
        (c | s, VK_8, BULLETS), (c | s, VK_9, QUOTE),
        (c | s, VK_1, VIEW_EDITOR), (c | s, VK_2, VIEW_SPLIT), (c | s, VK_3, VIEW_PREVIEW),
        (a, VK_Z, WRAP), (a, VK_F, FILE_MENU), (a, VK_E, EDIT_MENU), (a, VK_V, VIEW_MENU),
        (c, VK_OEM_PLUS, ZOOM_IN), (c, VK_ADD, ZOOM_IN), (c, VK_OEM_MINUS, ZOOM_OUT), (c, VK_SUBTRACT, ZOOM_OUT),
        (c, VK_0, ZOOM_RESET),
    ];
    for level in 1..=6 {
        table.push((c, VIRTUAL_KEY(VK_0.0 + level), HEADING + level));
    }
    let table: Vec<ACCEL> = table
        .into_iter()
        .map(|(modifiers, key, cmd)| ACCEL { fVirt: FVIRTKEY | modifiers, key: key.0, cmd })
        .collect();
    unsafe { CreateAcceleratorTableW(&table) }
}

pub struct Menu(HMENU);

impl Menu {
    pub fn new() -> Result<Menu> {
        unsafe { CreatePopupMenu().map(Menu) }
    }

    pub fn item(&self, command: u16, text: &str, enabled: bool, checked: bool) {
        let mut flags = MF_STRING;
        if !enabled {
            flags |= MF_GRAYED;
        }
        if checked {
            flags |= MF_CHECKED;
        }
        unsafe {
            let _ = AppendMenuW(self.0, flags, command as usize, &HSTRING::from(text));
        }
    }

    pub fn separator(&self) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_SEPARATOR, 0, None);
        }
    }

    /// Adds `menu` as a submenu, which then owns it.
    pub fn submenu(&self, text: &str, menu: Menu, enabled: bool) {
        let flags = if enabled { MF_POPUP } else { MF_POPUP | MF_GRAYED };
        unsafe {
            let _ = AppendMenuW(self.0, flags, menu.0.0 as usize, &HSTRING::from(text));
        }
        std::mem::forget(menu);
    }

    /// Shows the menu and returns the chosen command, if any.
    pub fn show(&self, owner: windows::Win32::Foundation::HWND, x: i32, y: i32) -> Option<u16> {
        let chosen = unsafe { TrackPopupMenu(self.0, TPM_RETURNCMD | TPM_NONOTIFY, x, y, None, owner, None) };
        (chosen.0 != 0).then_some(chosen.0 as u16)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}
