//! The small window below the toolbar's button "Go to", which asks for a line.
use std::cell::Cell;

use mdcore::lines::place;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::dialog::Dialog;
use crate::menu::{self, Look, round};
use crate::picker::{keep_steady, name_window, paint_cue};
use crate::table_grid;
use crate::theme::bgr;

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 220;
const PAD: i32 = 10;
const TITLE: i32 = 34;
const FIELD: i32 = 32;
/// Between the frame of the field and its text.
const INSIDE: i32 = 9;

const CUE: &str = "Line, or line:column";

struct GoTo<'a> {
    window: HWND,
    edit: HWND,
    look: &'a Look,
    lines: usize,
    background: HBRUSH,
    done: Cell<bool>,
    answer: Cell<Option<(usize, usize)>>,
}

/// Asks for a line, and perhaps a column, below `button`, a part of the screen. Both count from 1. `None` means that it
/// was closed.
pub fn ask(owner: HWND, button: RECT, look: &Look, lines: usize) -> Result<Option<(usize, usize)>> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("StrykGoTo"),
            ..Default::default()
        };
        // Fails harmlessly when the class is already there.
        RegisterClassExW(&class);
        let (width, height) = (look.scale(WIDTH), look.scale(TITLE + FIELD + PAD));
        let (left, top) = table_grid::place(button, width, height, look.scale(3));
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("StrykGoTo"), w!("Go to line"), WS_POPUP | WS_CLIPCHILDREN, left, top, width, height,
            Some(GetAncestor(owner, GA_ROOT)), None, Some(instance), None,
        )?;
        let (field, line) = (field(look), look.text_height());
        let (left, top) = (field.left + look.scale(INSIDE), (field.top + field.bottom - line) / 2);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            left, top, field.right - look.scale(INSIDE) - left, line, Some(window), None, Some(instance), None,
        );
        let edit = edit.inspect_err(|_| {
            let _ = DestroyWindow(window);
        })?;
        keep_steady(edit);
        let go_to = GoTo {
            window,
            edit,
            look,
            lines,
            background: CreateSolidBrush(COLORREF(bgr(look.theme().editor) as u32)),
            done: Cell::new(false),
            answer: Cell::new(None),
        };
        go_to.run(button);
        let _ = DestroyWindow(window);
        let _ = DeleteObject(go_to.background.into());
        Ok(go_to.answer.get())
    }
}

/// The frame around the text box.
fn field(look: &Look) -> RECT {
    let top = look.scale(TITLE);
    RECT { left: look.scale(PAD), top, right: look.scale(WIDTH - PAD), bottom: top + look.scale(FIELD) }
}

/// Whether a character can be part of a place. Those that aren't letters are for copying, going back and so on.
fn belongs(unit: u32) -> bool {
    char::from_u32(unit).is_some_and(|c| c.is_ascii_digit() || matches!(c, ':' | ',' | ' ') || c.is_control())
}

impl GoTo<'_> {
    unsafe fn run(&self, button: RECT) {
        unsafe {
            round(self.window);
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(self.look.text.0 as usize)), None);
            // It can be used without this too.
            let _ = name_window(self.edit, &format!("Line, from 1 to {}", self.lines));
            let this = std::ptr::from_ref(self) as usize;
            SetWindowLongPtrW(self.window, GWLP_USERDATA, this as isize);
            let _ = SetWindowSubclass(self.edit, Some(edit_procedure), 1, this);
            let _ = ShowWindow(self.window, SW_SHOW);
            let _ = SetFocus(Some(self.edit));
            let mut message = MSG::default();
            while !self.done.get() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the outer loops see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                // A click on the button closes the window. It must not open it again as well.
                let on_button = PtInRect(&button, message.pt).as_bool();
                if self.done.get() && on_button && matches!(message.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            // Destroying the window makes it inactive, which must not reach `self` any more.
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
        }
    }

    fn close(&self) {
        if !self.done.replace(true) {
            // Wakes the loop if this came from outside it.
            unsafe {
                let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Takes what was typed. What is no line is selected, to type something else.
    fn go(&self) {
        self.answer.set(place(&Dialog::text_of(self.edit)));
        if self.answer.get().is_some() {
            return self.close();
        }
        unsafe { SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
    }

    unsafe fn paint(&self) {
        let (look, theme) = (self.look, self.look.theme());
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(self.window, &mut paint);
            let mut client = RECT::default();
            let _ = GetClientRect(self.window, &mut client);
            for (colour, is_frame) in [(theme.bar, false), (theme.border, true)] {
                let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                if is_frame { FrameRect(dc, &client, brush) } else { FillRect(dc, &client, brush) };
                let _ = DeleteObject(brush.into());
            }
            look.show_box(dc, field(look), theme.bar, true);
            SetBkMode(dc, TRANSPARENT);
            let font = SelectObject(dc, look.text.into());
            let mut title = RECT { left: look.scale(PAD), right: look.scale(WIDTH - PAD), ..client };
            title.bottom = look.scale(TITLE);
            let lines = format!("1 to {}", self.lines);
            for (text, colour, side) in [("Go to line", theme.text, DT_LEFT), (&lines, theme.muted, DT_RIGHT)] {
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                let mut units: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(dc, &mut units, &mut title, side | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            SelectObject(dc, font);
            let _ = EndPaint(self.window, &paint);
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let go_to = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const GoTo).as_ref();
        let Some(go_to) = go_to else { return DefWindowProcW(window, message, wparam, lparam) };
        match message {
            WM_PAINT => go_to.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            // Alt+F4 must not destroy the window while `run` still waits for it.
            WM_CLOSE => go_to.close(),
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => go_to.close(),
            WM_CTLCOLOREDIT => {
                let (dc, theme) = (HDC(wparam.0 as _), go_to.look.theme());
                SetTextColor(dc, COLORREF(bgr(theme.text) as u32));
                SetBkColor(dc, COLORREF(bgr(theme.editor) as u32));
                return LRESULT(go_to.background.0 as isize);
            }
            // For the menu of the text box.
            WM_MEASUREITEM => {
                menu::measure(&mut *(lparam.0 as *mut MEASUREITEMSTRUCT), go_to.look);
                return LRESULT(1);
            }
            WM_DRAWITEM => {
                menu::draw(&*(lparam.0 as *const DRAWITEMSTRUCT), go_to.look);
                return LRESULT(1);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

extern "system" fn edit_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, go_to: usize,
) -> LRESULT {
    unsafe {
        let go_to = &*(go_to as *const GoTo);
        let key = VIRTUAL_KEY(wparam.0 as u16);
        match message {
            WM_KEYDOWN if key == VK_RETURN => go_to.go(),
            WM_KEYDOWN if matches!(key, VK_ESCAPE | VK_TAB) => go_to.close(),
            // The keys that opened it.
            WM_KEYDOWN if key == VK_G && GetKeyState(VK_CONTROL.0 as i32) < 0 => go_to.close(),
            // Without this, Windows beeps for keys that the box can't use.
            WM_CHAR if matches!(wparam.0, 7 | 9 | 10 | 13 | 27) || !belongs(wparam.0 as u32) => {}
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, go_to.window, go_to.look, lparam);
            }
            WM_PAINT => {
                let result = DefSubclassProc(edit, message, wparam, lparam);
                paint_cue(edit, CUE, go_to.look);
                return result;
            }
            _ => return DefSubclassProc(edit, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_a_place_is_typed() {
        for c in "0123456789:, \u{8}\u{3}\u{16}".chars() {
            assert!(belongs(c as u32), "{c:?}");
        }
        for c in "abcZ-+.é".chars() {
            assert!(!belongs(c as u32), "{c:?}");
        }
    }
}
