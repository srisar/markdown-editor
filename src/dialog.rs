//! The box for adding or changing a link, drawn in the program's own font and colours.
use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::menu::Look;
use crate::theme::bgr;

const LABEL: i32 = 10;
const ADDRESS: i32 = 11;
const REMOVE: i32 = 12;

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 440;
const HEIGHT: i32 = 164;
const PAD: i32 = 16;
const FIELD: i32 = 30;
const FIELD_LEFT: i32 = 84;
const BUTTON: i32 = 96;

pub enum Answer {
    Set { label: String, address: String },
    Remove,
}

struct Form {
    look: Look,
    background: HBRUSH,
    label: Cell<HWND>,
    address: Cell<HWND>,
    editing: bool,
    answer: RefCell<Option<Answer>>,
    done: Cell<bool>,
}

/// Asks for a link's text and address. `None` means it was cancelled.
pub fn ask_link(owner: HWND, look: Look, label: &str, address: &str, editing: bool) -> Result<Option<Answer>> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("MarkdownEditorDialog"),
            ..Default::default()
        };
        // Fails harmlessly when the class is already there.
        RegisterClassExW(&class);

        let form = Form {
            background: CreateSolidBrush(COLORREF(bgr(look.theme.editor) as u32)),
            look,
            label: Cell::default(),
            address: Cell::default(),
            editing,
            answer: RefCell::default(),
            done: Cell::new(false),
        };
        let result = form.run(owner, instance, label, address);
        let _ = DeleteObject(form.background.into());
        result?;
        Ok(form.answer.take())
    }
}

impl Form {
    unsafe fn run(&self, owner: HWND, instance: HINSTANCE, label: &str, address: &str) -> Result<()> {
        let scale = |size| self.look.scale(size);
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let extended = WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT;
        unsafe {
            let mut outer = RECT { left: 0, top: 0, right: scale(WIDTH), bottom: scale(HEIGHT) };
            AdjustWindowRectExForDpi(&mut outer, style, false, extended, self.look.dpi as u32)?;
            let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
            let mut around = RECT::default();
            GetWindowRect(owner, &mut around)?;
            let title = if self.editing { w!("Edit link") } else { w!("Add link") };
            let window = CreateWindowExW(
                extended, w!("MarkdownEditorDialog"), title, style,
                (around.left + around.right - width) / 2, (around.top + around.bottom - height) / 2, width, height,
                Some(owner), None, Some(instance), None,
            )?;
            let dark = windows::core::BOOL::from(self.look.theme.dark);
            let _ = DwmSetWindowAttribute(
                window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size_of_val(&dark) as u32,
            );

            let child = |class: PCWSTR, text: &str, style: i32, id: i32, area: RECT| {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), class, &HSTRING::from(text),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style as u32),
                    area.left, area.top, area.right - area.left, area.bottom - area.top,
                    Some(window), Some(HMENU(id as usize as _)), Some(instance), None,
                )
            };
            let line = self.text_height();
            for (id, text, slot) in [(LABEL, label, &self.label), (ADDRESS, address, &self.address)] {
                let mut area = self.field(id);
                area.left += scale(8);
                area.right -= scale(8);
                area.top = (area.top + area.bottom - line) / 2;
                area.bottom = area.top + line;
                let edit = child(w!("EDIT"), text, ES_AUTOHSCROLL, id, area)?;
                SendMessageW(edit, WM_SETFONT, Some(WPARAM(self.look.text.0 as usize)), None);
                SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                slot.set(edit);
            }
            let top = scale(HEIGHT - PAD - FIELD);
            let button = |text: &str, id: i32, left: i32| {
                let area = RECT { left, top, right: left + scale(BUTTON), bottom: top + scale(FIELD) };
                child(w!("BUTTON"), text, BS_OWNERDRAW, id, area)
            };
            let right = scale(WIDTH - PAD - BUTTON);
            button(if self.editing { "Update" } else { "Insert" }, IDOK.0, right - scale(BUTTON + 8))?;
            button("Cancel", IDCANCEL.0, right)?;
            if self.editing {
                button("Remove link", REMOVE, scale(PAD))?;
            }

            // From here on the window can find this form.
            SetWindowLongPtrW(window, GWLP_USERDATA, std::ptr::from_ref(self) as isize);
            let _ = EnableWindow(owner, false);
            let _ = ShowWindow(window, SW_SHOW);
            // Start at whatever is still missing.
            let first = if label.is_empty() || !address.is_empty() { &self.label } else { &self.address };
            let _ = SetFocus(Some(first.get()));

            let mut message = MSG::default();
            while !self.done.get() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the main loop see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                if !IsDialogMessageW(window, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            // Enable the owner first, or Windows brings another program to the front.
            let _ = EnableWindow(owner, true);
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(window);
        }
        Ok(())
    }

    fn text_height(&self) -> i32 {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, self.look.text.into());
            let mut metrics = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
            metrics.tmHeight
        }
    }

    fn field(&self, id: i32) -> RECT {
        let top = PAD + (id - LABEL) * (FIELD + 10);
        RECT {
            left: self.look.scale(FIELD_LEFT),
            top: self.look.scale(top),
            right: self.look.scale(WIDTH - PAD),
            bottom: self.look.scale(top + FIELD),
        }
    }

    fn text_of(edit: HWND) -> String {
        unsafe {
            let mut units = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
            let len = GetWindowTextW(edit, &mut units) as usize;
            String::from_utf16_lossy(&units[..len])
        }
    }

    /// Fills a rounded box with a one pixel border.
    fn rounded(&self, dc: HDC, area: RECT, fill: u32, border: u32) {
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(fill) as u32));
            let pen = CreatePen(PS_SOLID, self.look.scale(1).max(1), COLORREF(bgr(border) as u32));
            let (old_brush, old_pen) = (SelectObject(dc, brush.into()), SelectObject(dc, pen.into()));
            let round = self.look.scale(8);
            let _ = RoundRect(dc, area.left, area.top, area.right, area.bottom, round, round);
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
    }

    fn write(&self, dc: HDC, text: &str, mut area: RECT, colour: u32, align: DRAW_TEXT_FORMAT) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        if units.is_empty() {
            return; // `DrawTextW` crashes on empty text.
        }
        unsafe {
            let before = SelectObject(dc, self.look.text.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(bgr(colour) as u32));
            DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, before);
        }
    }

    unsafe fn paint(&self, window: HWND) {
        let theme = self.look.theme;
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            FillRect(dc, &paint.rcPaint, self.background);
            let focus = GetFocus();
            for (id, name, edit) in [(LABEL, "Text", &self.label), (ADDRESS, "Address", &self.address)] {
                let area = self.field(id);
                let border = if focus == edit.get() { theme.accent } else { theme.border };
                self.rounded(dc, area, theme.editor, border);
                self.write(dc, name, RECT { left: self.look.scale(PAD), ..area }, theme.text, DT_LEFT);
            }
            let _ = EndPaint(window, &paint);
        }
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let theme = self.look.theme;
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        unsafe { FillRect(item.hDC, &item.rcItem, self.background) };
        let main = item.CtlID == IDOK.0 as u32;
        let fill = match (has(ODS_SELECTED), main) {
            (true, _) => theme.hover,
            (false, true) => theme.pressed,
            (false, false) => theme.bar,
        };
        let border = if has(ODS_FOCUS) { theme.accent } else { theme.border };
        self.rounded(item.hDC, item.rcItem, fill, border);
        self.write(item.hDC, &Self::text_of(item.hwndItem), item.rcItem, theme.text, DT_CENTER);
    }

    fn command(&self, window: HWND, id: i32, code: u32) {
        match id {
            LABEL | ADDRESS if code == EN_SETFOCUS || code == EN_KILLFOCUS => unsafe {
                let _ = InvalidateRect(Some(window), Some(&self.field(id)), false);
            },
            _ if id == IDOK.0 => {
                let address = Self::text_of(self.address.get());
                if address.trim().is_empty() {
                    unsafe {
                        let _ = SetFocus(Some(self.address.get()));
                    }
                    return;
                }
                let label = Self::text_of(self.label.get());
                *self.answer.borrow_mut() = Some(Answer::Set { label, address });
                self.done.set(true);
            }
            REMOVE => {
                *self.answer.borrow_mut() = Some(Answer::Remove);
                self.done.set(true);
            }
            _ if id == IDCANCEL.0 => self.done.set(true),
            _ => {}
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let form = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Form).as_ref();
        let Some(form) = form else { return DefWindowProcW(window, message, wparam, lparam) };
        match message {
            WM_PAINT => form.paint(window),
            WM_ERASEBKGND => return LRESULT(1),
            WM_CTLCOLOREDIT => {
                let dc = HDC(wparam.0 as _);
                SetTextColor(dc, COLORREF(bgr(form.look.theme.text) as u32));
                SetBkColor(dc, COLORREF(bgr(form.look.theme.editor) as u32));
                return LRESULT(form.background.0 as isize);
            }
            WM_DRAWITEM => {
                form.draw_button(&*(lparam.0 as *const DRAWITEMSTRUCT));
                return LRESULT(1);
            }
            WM_COMMAND => form.command(window, (wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32),
            // Enter presses the focused button, or the first one from a text field.
            DM_GETDEFID => {
                let focused = GetDlgCtrlID(GetFocus());
                let id = if [REMOVE, IDCANCEL.0].contains(&focused) { focused } else { IDOK.0 };
                return LRESULT(((DC_HASDEFID << 16) | id as u32) as isize);
            }
            WM_CLOSE => form.done.set(true),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}
