//! Dialog windows in the program's own font and colours, and the controls inside them.
use std::cell::{Cell, RefCell};

use mdcore::settings::Accent;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::canvas::{Canvas, Round, inside};
use crate::gloss::{self, Behind, EDGE, Flat, Gloss};
use crate::icons;
use crate::menu::{self, Look};
use crate::theme::{Theme, bgr};

/// Height of a text field, list or button at 96 dots per inch.
pub const FIELD: i32 = 30;
/// Where the text starts on the button of a page, after its icon.
const PAGE_TEXT: i32 = 40;
/// The control number of all lines of help.
const HELP: i32 = -2;
/// The glass of a sample.
const SAMPLE: [i32; 2] = [42, 28];
/// The part of a table's row that takes the row out.
pub const REMOVE_WIDTH: i32 = 34;
/// What a table reports for that.
pub const REMOVE: u32 = 0x1000;
/// Height of a line in an opened list.
const CHOICE: i32 = 26;
/// How many lines of an opened list are shown at most; the others need scrolling.
const CHOICES: usize = 12;

/// How a button is drawn.
pub enum Role {
    Normal,
    /// The one Enter presses.
    Main,
    /// Chooses a page.
    Page { shown: bool, icon: &'static str },
    /// Looks like a list, and opens something of its own.
    Field,
    /// Shows a colour, to choose it.
    Sample { accent: Accent, name: &'static str, shown: bool },
}

/// What a dialog does.
pub trait Content {
    /// Draws anything besides the controls.
    fn paint(&self, _dialog: &Dialog, _dc: HDC) {}
    fn role(&self, _id: i32) -> Role {
        Role::Normal
    }
    /// The button that Enter presses unless another button has the focus.
    fn default_button(&self) -> i32;
    /// The user came back to the dialog, from another program perhaps.
    fn activated(&self, _dialog: &Dialog) {}
    /// Draws a row of a table.
    fn draw_row(&self, _dialog: &Dialog, _item: &DRAWITEMSTRUCT) {}
    /// The control `id` reports `code`. Buttons only report being pressed.
    fn command(&self, dialog: &Dialog, id: i32, code: u32);
}

pub struct Dialog {
    pub look: Look,
    owner: HWND,
    window: HWND,
    instance: HINSTANCE,
    /// For headings.
    bold: HFONT,
    background: Cell<HBRUSH>,
    /// The background of an opened glossy list.
    glossy_background: Cell<HBRUSH>,
    /// Tables and opened lists.
    scrolled: RefCell<Vec<HWND>>,
    /// Text fields, with the frames drawn around them.
    fields: RefCell<Vec<(HWND, RECT)>>,
    /// The control that had the keyboard when another window was last active.
    back: Cell<HWND>,
    done: Cell<bool>,
}

/// What the window procedure needs; the window points to it while the dialog runs.
struct Running<'a> {
    dialog: &'a Dialog,
    content: &'a dyn Content,
}

impl Dialog {
    /// Creates a hidden dialog in the middle of its owner. Sizes and positions here and
    /// below are at 96 dots per inch.
    pub fn new(owner: HWND, look: Look, title: &str, width: i32, height: i32) -> Result<Dialog> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykDialog"),
                ..Default::default()
            };
            // Fails harmlessly when the class is already there.
            RegisterClassExW(&class);

            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
            let extended = WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT;
            let mut outer = RECT { left: 0, top: 0, right: look.scale(width), bottom: look.scale(height) };
            AdjustWindowRectExForDpi(&mut outer, style, false, extended, look.dpi as u32)?;
            let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
            let mut around = RECT::default();
            GetWindowRect(owner, &mut around)?;
            let window = CreateWindowExW(
                extended, w!("StrykDialog"), &HSTRING::from(title), style,
                (around.left + around.right - width) / 2, (around.top + around.bottom - height) / 2, width, height,
                Some(owner), None, Some(instance), None,
            )?;
            let theme = look.theme();
            let dialog = Dialog {
                background: Cell::default(),
                glossy_background: Cell::default(),
                scrolled: RefCell::default(),
                bold: bold(look.text),
                look,
                owner,
                window,
                instance,
                fields: RefCell::default(),
                back: Cell::default(),
                done: Cell::new(false),
            };
            dialog.set_theme(theme);
            Ok(dialog)
        }
    }

    pub fn set_theme(&self, theme: &'static Theme) {
        self.look.shown.set(theme);
        let dark = windows::core::BOOL::from(theme.dark);
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size_of_val(&dark) as u32,
            );
            for (brush, colour) in
                [(&self.background, theme.editor), (&self.glossy_background, self.look.gloss().flat())]
            {
                let _ = DeleteObject(brush.replace(CreateSolidBrush(COLORREF(bgr(colour) as u32))).into());
            }
        }
        for window in self.scrolled.borrow().iter() {
            self.theme_scroll_bar(*window);
        }
        self.redraw();
    }

    fn theme_scroll_bar(&self, window: HWND) {
        let name = if self.look.theme().dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
        unsafe {
            let _ = SetWindowTheme(window, name, None);
        }
    }

    /// For a window that can have a scroll bar, which Windows draws.
    fn add_scrolled(&self, window: HWND) {
        self.theme_scroll_bar(window);
        self.scrolled.borrow_mut().push(window);
    }

    /// Shows the dialog and waits until it is closed.
    pub fn run(&self, content: &dyn Content, first: HWND) {
        let running = Running { dialog: self, content };
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, &raw const running as isize);
            let _ = EnableWindow(self.owner, false);
            let _ = ShowWindow(self.window, SW_SHOW);
            let _ = SetFocus(Some(first));
            let mut message = MSG::default();
            while !self.done.get() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the main loop see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                if !IsDialogMessageW(self.window, &message).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
        }
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    pub fn close(&self) {
        self.done.set(true);
    }

    // ---- Controls

    fn area(&self, left: i32, top: i32, width: i32, height: i32) -> RECT {
        let scale = |size| self.look.scale(size);
        RECT { left: scale(left), top: scale(top), right: scale(left + width), bottom: scale(top + height) }
    }

    fn child(&self, class: PCWSTR, text: &str, style: i32, id: i32, area: RECT) -> Result<HWND> {
        unsafe {
            let child = CreateWindowExW(
                WINDOW_EX_STYLE(0), class, &HSTRING::from(text),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
                area.left, area.top, area.right - area.left, area.bottom - area.top,
                Some(self.window), Some(HMENU(id as usize as _)), Some(self.instance), None,
            )?;
            SendMessageW(child, WM_SETFONT, Some(WPARAM(self.look.text.0 as usize)), None);
            Ok(child)
        }
    }

    /// Text that names the control added after it, also for screen readers.
    pub fn label(&self, text: &str, left: i32, top: i32, width: i32) -> Result<HWND> {
        // SS_CENTERIMAGE | SS_NOPREFIX: centred vertically, and `&` is just a character.
        self.child(w!("STATIC"), text, 0x200 | 0x80, -1, self.area(left, top, width, FIELD))
    }

    /// The title of a part of the dialog.
    pub fn heading(&self, text: &str, left: i32, top: i32, width: i32, height: i32) -> Result<HWND> {
        let heading = self.child(w!("STATIC"), text, 0x200 | 0x80, -1, self.area(left, top, width, height))?;
        unsafe { SendMessageW(heading, WM_SETFONT, Some(WPARAM(self.bold.0 as usize)), None) };
        Ok(heading)
    }

    /// A quiet line that says what a part of the dialog is for.
    pub fn help(&self, text: &str, left: i32, top: i32, width: i32, height: i32) -> Result<HWND> {
        self.child(w!("STATIC"), text, 0x200 | 0x80, HELP, self.area(left, top, width, height))
    }

    /// Rows that `Content::draw_row` draws, each `row` high. While there are none, `empty` is shown.
    /// The last `REMOVE_WIDTH` of a row, and the Delete key, report `REMOVE`.
    pub fn table(&self, id: i32, empty: &str, [left, top, width, height]: [i32; 4], row: i32) -> Result<HWND> {
        let look = LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT;
        let style = (WS_TABSTOP.0 | WS_VSCROLL.0) as i32 | look;
        let table = self.child(w!("LISTBOX"), empty, style, id, self.area(left, top, width, height))?;
        self.add_scrolled(table);
        unsafe {
            SendMessageW(table, LB_SETITEMHEIGHT, None, Some(LPARAM(self.look.scale(row) as isize)));
            let _ = SetWindowSubclass(table, Some(table_procedure), 1, 0);
        }
        Ok(table)
    }

    /// Shows other rows in a table, and which of them is chosen.
    pub fn set_rows(&self, id: i32, rows: &[String], chosen: Option<usize>) {
        let table = self.control(id);
        let ask = |message, wparam: usize, lparam: isize| unsafe {
            SendMessageW(table, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)))
        };
        ask(WM_SETREDRAW, 0, 0);
        ask(LB_RESETCONTENT, 0, 0);
        for row in rows {
            // What is drawn is up to the content; this is for screen readers.
            ask(LB_ADDSTRING, 0, HSTRING::from(row).as_ptr() as isize);
        }
        ask(LB_SETCURSEL, chosen.unwrap_or(usize::MAX), 0);
        ask(WM_SETREDRAW, 1, 0);
        unsafe {
            let _ = InvalidateRect(Some(table), None, false);
        }
    }

    pub fn chosen_row(&self, id: i32) -> Option<usize> {
        usize::try_from(unsafe { SendMessageW(self.control(id), LB_GETCURSEL, None, None) }.0).ok()
    }

    pub fn text_field(&self, id: i32, text: &str, left: i32, top: i32, width: i32) -> Result<HWND> {
        let frame = self.area(left, top, width, FIELD);
        let (pad, line) = (self.look.scale(8), self.look.text_height());
        let top = (frame.top + frame.bottom - line) / 2;
        let inside = RECT { left: frame.left + pad, top, right: frame.right - pad, bottom: top + line };
        let edit = self.child(w!("EDIT"), text, WS_TABSTOP.0 as i32 | ES_AUTOHSCROLL, id, inside)?;
        unsafe { SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
        unsafe {
            let _ = SetWindowSubclass(edit, Some(edit_procedure), 1, 0);
        }
        self.fields.borrow_mut().push((edit, frame));
        Ok(edit)
    }

    pub fn button(&self, id: i32, text: &str, left: i32, top: i32, width: i32) -> Result<HWND> {
        let style = WS_TABSTOP.0 as i32 | BS_OWNERDRAW;
        self.child(w!("BUTTON"), text, style, id, self.area(left, top, width, FIELD))
    }

    /// A button that shows a colour, with its name below.
    pub fn sample(&self, id: i32, text: &str, [left, top, width, height]: [i32; 4]) -> Result<HWND> {
        let style = WS_TABSTOP.0 as i32 | BS_OWNERDRAW;
        self.child(w!("BUTTON"), text, style, id, self.area(left, top, width, height))
    }

    pub fn check_box(&self, id: i32, text: &str, on: bool, left: i32, top: i32, width: i32) -> Result<HWND> {
        let style = WS_TABSTOP.0 as i32 | BS_AUTOCHECKBOX;
        let check = self.child(w!("BUTTON"), text, style, id, self.area(left, top, width, FIELD))?;
        unsafe { SendMessageW(check, BM_SETCHECK, Some(WPARAM(on as usize)), None) };
        Ok(check)
    }

    /// A field that drops down a list of choices.
    pub fn list<T: AsRef<str>>(
        &self, id: i32, choices: &[T], chosen: usize, left: i32, top: i32, width: i32,
    ) -> Result<HWND> {
        let look = CBS_DROPDOWNLIST | CBS_OWNERDRAWVARIABLE | CBS_NOINTEGRALHEIGHT | CBS_HASSTRINGS;
        let style = (WS_TABSTOP.0 | WS_VSCROLL.0) as i32 | look;
        let list = self.child(w!("COMBOBOX"), "", style, id, self.area(left, top, width, FIELD))?;
        let ask = |message, wparam: usize, lparam: isize| unsafe {
            SendMessageW(list, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)))
        };
        for choice in choices {
            ask(CB_ADDSTRING, 0, HSTRING::from(choice.as_ref()).as_ptr() as isize);
        }
        // The closed field adds a border of its own to this height.
        ask(CB_SETITEMHEIGHT, usize::MAX, self.look.scale(FIELD) as isize - 6);
        ask(CB_SETCURSEL, chosen, 0);
        unsafe {
            let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
            if GetComboBoxInfo(list, &mut info).is_ok() {
                self.add_scrolled(info.hwndList);
            }
            let _ = SetWindowSubclass(list, Some(list_procedure), 1, 0);
        }
        Ok(list)
    }

    /// Before a list opens: makes it and its lines as high as they have to be. The first and the last line
    /// of a glossy list are higher, for the room at the edge.
    unsafe fn size_choices(&self, list: HWND) {
        let count = unsafe { SendMessageW(list, CB_GETCOUNT, None, None) }.0.max(0) as usize;
        let mut shown = 0;
        for index in 0..count {
            let height = self.look.scale(CHOICE) + self.edges(index, count).iter().sum::<i32>();
            unsafe { SendMessageW(list, CB_SETITEMHEIGHT, Some(WPARAM(index)), Some(LPARAM(height as isize))) };
            if index < CHOICES {
                shown += height;
            }
        }
        let mut field = RECT::default();
        unsafe {
            let _ = GetWindowRect(list, &mut field);
            let (width, height) = (field.right - field.left, field.bottom - field.top);
            // The height given to a list is that of the field, the lines, and a border around those.
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(list, None, 0, 0, width, height + shown + 2, flags);
        }
    }

    /// How much room there is above and below a line of an opened list.
    fn edges(&self, index: usize, count: usize) -> [i32; 2] {
        let edge = if self.look.glossy.get() { self.look.scale(EDGE) } else { 0 };
        [index == 0, index + 1 == count].map(|is_end| if is_end { edge } else { 0 })
    }

    pub fn set_glossy(&self, glossy: bool) {
        self.look.glossy.set(glossy);
        self.redraw();
    }

    pub fn set_colour(&self, accent: Accent) {
        self.look.colour.set(accent);
        self.redraw();
    }

    pub fn set_coloured(&self, coloured: bool) {
        self.look.coloured.set(coloured);
        self.redraw();
    }

    pub fn redraw(&self) {
        unsafe {
            let _ = RedrawWindow(Some(self.window), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }

    /// The text of a control.
    pub fn text_of(control: HWND) -> String {
        unsafe {
            let mut units = vec![0u16; GetWindowTextLengthW(control) as usize + 1];
            let len = GetWindowTextW(control, &mut units) as usize;
            String::from_utf16_lossy(&units[..len])
        }
    }

    pub fn control(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(Some(self.window), id) }.unwrap_or_default()
    }

    pub fn is_checked(&self, id: i32) -> bool {
        unsafe { SendMessageW(self.control(id), BM_GETCHECK, None, None) }.0 != 0
    }

    pub fn chosen(&self, id: i32) -> Option<usize> {
        usize::try_from(unsafe { SendMessageW(self.control(id), CB_GETCURSEL, None, None) }.0).ok()
    }

    // ---- Drawing

    pub fn fill(&self, dc: HDC, area: RECT, colour: u32) {
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// Draws an icon, coloured if icons are.
    pub fn icon(&self, dc: HDC, icon: &str, area: RECT) {
        let theme = self.look.theme();
        let colour = match self.look.coloured.get() {
            true => icons::colour(icon, theme.dark).unwrap_or(theme.accent),
            false => theme.text,
        };
        self.write(dc, icon, area, self.look.icons, colour, DT_CENTER);
    }

    pub fn write(&self, dc: HDC, text: &str, mut area: RECT, font: HFONT, colour: u32, align: DRAW_TEXT_FORMAT) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        if units.is_empty() {
            return; // `DrawTextW` crashes on empty text.
        }
        unsafe {
            let before = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(bgr(colour) as u32));
            let format = align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
            DrawTextW(dc, &mut units, &mut area, format);
            SelectObject(dc, before);
        }
    }

    unsafe fn paint(&self, content: &dyn Content) {
        let theme = self.look.theme();
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(self.window, &mut paint);
            FillRect(dc, &paint.rcPaint, self.background.get());
            content.paint(self, dc);
            let focus = GetFocus();
            for (edit, frame) in &*self.fields.borrow() {
                let border = if focus == *edit { self.look.accent() } else { theme.border };
                self.look.frame(dc, *frame, theme.editor, border);
            }
            let _ = EndPaint(self.window, &paint);
        }
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT, role: Role) {
        let theme = self.look.theme();
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        if let Role::Field = role {
            return self.draw_field(item.hDC, item.rcItem, item.hwndItem, has(ODS_FOCUS));
        }
        if let Role::Sample { accent, name, shown } = role {
            return self.draw_sample(item, accent, name, shown);
        }
        let mut area = item.rcItem;
        let focus = has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT);
        if self.look.glossy.get() {
            return self.draw_glossy_button(item, role, has(ODS_SELECTED), focus);
        }
        let (behind, fill, border, align) = match role {
            Role::Page { shown, .. } => {
                let fill = if shown { self.look.flat().fill } else { theme.bar };
                (theme.bar, fill, fill, DT_LEFT)
            }
            Role::Main => (theme.editor, self.look.flat().fill, theme.border, DT_CENTER),
            _ => (theme.editor, theme.bar, theme.border, DT_CENTER),
        };
        self.fill(item.hDC, area, behind);
        let fill = if has(ODS_SELECTED) { theme.hover } else { fill };
        self.look.frame(item.hDC, area, fill, if focus { self.look.accent() } else { border });
        if let Role::Page { icon, .. } = role {
            self.icon(item.hDC, icon, self.page_icon(area));
            area.left += self.look.scale(PAGE_TEXT);
        }
        self.write(item.hDC, &Self::text_of(item.hwndItem), area, self.look.text, theme.text, align);
    }

    fn draw_glossy_button(&self, item: &DRAWITEMSTRUCT, role: Role, pressed: bool, focus: bool) {
        let (theme, area) = (self.look.theme(), item.rcItem);
        let gloss = self.look.gloss();
        let is_page = matches!(role, Role::Page { .. });
        let is_glass = matches!(role, Role::Main | Role::Page { shown: true, .. });
        let mut canvas = if is_page {
            // It is part of the side, which has the shades of a menu.
            let (mut client, mut corner) = (RECT::default(), [POINT::default()]);
            unsafe {
                let _ = GetClientRect(self.window, &mut client);
                MapWindowPoints(Some(item.hwndItem), Some(self.window), &mut corner);
            }
            gloss.surface(area.right, area.bottom, corner[0].y, client.bottom)
        } else {
            let mut canvas = Canvas::new(area.right, area.bottom);
            canvas.fill(area, &[theme.editor]);
            canvas
        };
        if !is_page || is_glass || pressed || focus {
            let button = gloss::Button { is_glass, pressed, focus, round: 6 };
            gloss.draw_button(&mut canvas, area, button, self.look.dpi);
        }
        canvas.show(item.hDC);
        let mut words = area;
        if let Role::Page { icon, .. } = role {
            if is_glass {
                self.write(item.hDC, icon, self.page_icon(area), self.look.icons, gloss.on_glass, DT_CENTER);
            } else {
                self.icon(item.hDC, icon, self.page_icon(area));
            }
            words.left += self.look.scale(PAGE_TEXT);
        }
        let colour = if is_glass { gloss.on_glass } else { theme.text };
        let align = if is_page { DT_LEFT } else { DT_CENTER };
        self.write(item.hDC, &Self::text_of(item.hwndItem), words, self.look.text, colour, align);
    }

    fn draw_sample(&self, item: &DRAWITEMSTRUCT, accent: Accent, name: &str, shown: bool) {
        let (theme, scale) = (self.look.theme(), |size| self.look.scale(size));
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        let all = item.rcItem;
        let (gloss, flat) = (Gloss::new(theme, accent), Flat::new(theme, accent));
        let is_glossy = self.look.glossy.get();
        let mut canvas = Canvas::new(all.right, all.bottom);
        canvas.fill(all, &[theme.editor]);
        let (width, margin, line) = (scale(SAMPLE[0]), scale(3), scale(1).max(1));
        let left = (all.right - width) / 2;
        let button = RECT { left, top: margin, right: left + width, bottom: margin + scale(SAMPLE[1]) };
        if has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT) {
            let frame = if is_glossy { gloss.accent } else { flat.border };
            canvas.framed(inside(button, -margin), Round::all(scale(8)), line, frame, &[theme.editor]);
        }
        let round = Round::all(scale(5));
        if is_glossy {
            canvas.shape(button, round, &gloss.raised, 256);
            gloss.lay_glass(&mut canvas, button, round, has(ODS_SELECTED), false, self.look.dpi);
        } else {
            canvas.framed(button, round, line, flat.border, &[flat.fill]);
        }
        canvas.show(item.hDC);
        if shown {
            let colour = if is_glossy { gloss.on_glass } else { flat.text };
            self.write(item.hDC, icons::CHECK, button, self.look.icons, colour, DT_CENTER);
        }
        let colour = if shown { theme.text } else { theme.muted };
        let below = RECT { top: button.bottom + margin, ..all };
        self.write(item.hDC, name, below, self.look.text, colour, DT_CENTER);
    }

    /// Where the icon is on the button of a page.
    fn page_icon(&self, area: RECT) -> RECT {
        RECT { left: area.left + self.look.scale(8), right: area.left + self.look.scale(PAGE_TEXT - 6), ..area }
    }

    unsafe fn draw_check_box(&self, item: &NMCUSTOMDRAW) {
        let (theme, dc, area) = (self.look.theme(), item.hdc, item.rc);
        let has = |state: NMCUSTOMDRAW_DRAW_STATE_FLAGS| item.uItemState.0 & state.0 != 0;
        let on = unsafe { SendMessageW(item.hdr.hwndFrom, BM_GETCHECK, None, None) }.0 != 0;
        self.fill(dc, area, theme.editor);
        if has(CDIS_FOCUS) && has(CDIS_SHOWKEYBOARDCUES) {
            self.look.frame(dc, area, theme.editor, self.look.accent());
        }
        let side = self.look.scale(18);
        let (left, top) = (area.left + self.look.scale(6), (area.top + area.bottom - side) / 2);
        let square = RECT { left, top, right: left + side, bottom: top + side };
        let flat = self.look.flat();
        let fill = match (on, has(CDIS_SELECTED)) {
            (true, _) => flat.fill,
            (false, true) => theme.hover,
            (false, false) => theme.editor,
        };
        let glossy = self.look.glossy.get();
        if glossy {
            let mut canvas = Canvas::new(side, side);
            let whole = RECT { left: 0, top: 0, right: side, bottom: side };
            canvas.fill(whole, &[theme.editor]);
            let button = gloss::Button { is_glass: on, pressed: has(CDIS_SELECTED), focus: false, round: 4 };
            self.look.gloss().draw_button(&mut canvas, whole, button, self.look.dpi);
            canvas.show_at(dc, left, top);
        } else {
            self.look.frame(dc, square, fill, if on { flat.border } else { theme.faint });
        }
        if on {
            let colour = if glossy { self.look.gloss().on_glass } else { flat.text };
            self.write(dc, icons::CHECK, square, self.look.small_icons, colour, DT_CENTER);
        }
        let words = RECT { left: square.right + self.look.scale(9), ..area };
        self.write(dc, &Self::text_of(item.hdr.hwndFrom), words, self.look.text, theme.text, DT_LEFT);
    }

    /// Draws one line of an opened list.
    unsafe fn draw_choice(&self, item: &DRAWITEMSTRUCT) {
        if item.itemState.0 & ODS_COMBOBOXEDIT.0 != 0 || item.itemID == u32::MAX {
            // The closed field is drawn by `draw_list`.
            unsafe {
                let _ = InvalidateRect(Some(item.hwndItem), None, false);
            }
            return;
        }
        let theme = self.look.theme();
        let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let text = unsafe { choice_text(item.hwndItem, item.itemID as usize) };
        let count = unsafe { SendMessageW(item.hwndItem, CB_GETCOUNT, None, None) }.0.max(0) as usize;
        let [above, below] = self.edges(item.itemID as usize, count);
        let (whole, mut area) = (item.rcItem, item.rcItem);
        (area.top, area.bottom) = (area.top + above, area.bottom - below);
        let mut colour = theme.text;
        if self.look.glossy.get() {
            let gloss = self.look.gloss();
            let (width, height) = (whole.right - whole.left, whole.bottom - whole.top);
            let all = count as i32 * self.look.scale(CHOICE) + 2 * self.look.scale(EDGE);
            let mut canvas = if unsafe { opened_height(item.hwndItem) } >= all {
                gloss.surface(width, height, whole.top, all)
            } else {
                let mut canvas = Canvas::new(width, height);
                canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &[gloss.flat()]);
                canvas
            };
            if selected {
                let inside = RECT { left: 0, top: above, right: width, bottom: height - below };
                gloss.draw_behind(&mut canvas, inside, Behind::Chosen, self.look.dpi);
                colour = gloss.on_glass;
            }
            canvas.show_at(item.hDC, whole.left, whole.top);
        } else {
            self.fill(item.hDC, whole, if selected { self.look.flat().fill } else { theme.editor });
        }
        area.left += self.look.scale(9);
        self.write(item.hDC, &text, area, self.look.text, colour, DT_LEFT);
    }

    /// Draws a list's closed field.
    unsafe fn draw_list(&self, list: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(list, &mut paint);
            let mut area = RECT::default();
            let _ = GetClientRect(list, &mut area);
            self.draw_field(dc, area, list, GetFocus() == list);
            let _ = EndPaint(list, &paint);
        }
    }

    fn draw_field(&self, dc: HDC, mut area: RECT, control: HWND, focus: bool) {
        let theme = self.look.theme();
        if self.look.glossy.get() {
            let gloss = self.look.gloss();
            let mut canvas = Canvas::new(area.right, area.bottom);
            canvas.fill(area, &[theme.editor]);
            let (round, line) = (Round::all(self.look.scale(6)), self.look.scale(1).max(1));
            canvas.framed(area, round, line, if focus { gloss.accent } else { gloss.border }, &gloss.raised);
            canvas.show(dc);
        } else {
            self.fill(dc, area, theme.editor);
            self.look.frame(dc, area, theme.editor, if focus { self.look.accent() } else { theme.border });
        }
        area.left += self.look.scale(9);
        area.right -= self.look.scale(9);
        self.write(dc, icons::DOWN, area, self.look.small_icons, theme.muted, DT_RIGHT);
        area.right -= self.look.scale(14);
        self.write(dc, &Self::text_of(control), area, self.look.text, theme.text, DT_LEFT);
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            // Enable the owner first, or Windows brings another program to the front.
            let _ = EnableWindow(self.owner, true);
            let _ = DestroyWindow(self.window);
            let _ = DeleteObject(self.bold.into());
            let _ = DeleteObject(self.background.get().into());
            let _ = DeleteObject(self.glossy_background.get().into());
        }
    }
}

/// The same font, but bolder.
fn bold(font: HFONT) -> HFONT {
    let mut look = LOGFONTW::default();
    unsafe {
        GetObjectW(font.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut look).cast()));
        look.lfWeight = FW_SEMIBOLD.0 as i32;
        CreateFontIndirectW(&look)
    }
}

unsafe fn choice_text(list: HWND, index: usize) -> String {
    unsafe {
        let index = Some(WPARAM(index));
        let len = SendMessageW(list, CB_GETLBTEXTLEN, index, None).0.max(0) as usize;
        let mut units = vec![0u16; len + 1];
        SendMessageW(list, CB_GETLBTEXT, index, Some(LPARAM(units.as_mut_ptr() as isize)));
        String::from_utf16_lossy(&units[..len])
    }
}

/// The height of the part of a list that drops down.
unsafe fn opened_height(list: HWND) -> i32 {
    let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
    let mut area = RECT::default();
    unsafe {
        if GetComboBoxInfo(list, &mut info).is_ok() {
            let _ = GetClientRect(info.hwndList, &mut area);
        }
    }
    area.bottom
}

/// The dialog whose window this is, while it runs.
unsafe fn running<'a>(window: HWND) -> Option<&'a Running<'a>> {
    unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Running).as_ref() }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let Some(Running { dialog, content }) = running(window) else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        match message {
            WM_PAINT => dialog.paint(*content),
            WM_ERASEBKGND => return LRESULT(1),
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                let dc = HDC(wparam.0 as _);
                // A table is in the window itself, and the opened part of a list is not.
                let is_table = GetParent(HWND(lparam.0 as _)).is_ok_and(|parent| parent == window);
                if message == WM_CTLCOLORLISTBOX && dialog.look.glossy.get() && !is_table {
                    return LRESULT(dialog.glossy_background.get().0 as isize);
                }
                let theme = dialog.look.theme();
                let is_help = GetDlgCtrlID(HWND(lparam.0 as _)) == HELP;
                SetTextColor(dc, COLORREF(bgr(if is_help { theme.muted } else { theme.text }) as u32));
                SetBkColor(dc, COLORREF(bgr(theme.editor) as u32));
                return LRESULT(dialog.background.get().0 as isize);
            }
            WM_DRAWITEM => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                match item.CtlType {
                    ODT_MENU => menu::draw(item, &dialog.look),
                    ODT_COMBOBOX => dialog.draw_choice(item),
                    ODT_LISTBOX if item.itemID != u32::MAX => content.draw_row(dialog, item),
                    ODT_LISTBOX => {}
                    _ => dialog.draw_button(item, content.role(item.CtlID as i32)),
                }
                return LRESULT(1);
            }
            WM_MEASUREITEM => {
                let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    menu::measure(item, &dialog.look);
                }
                return LRESULT(1);
            }
            WM_NOTIFY => {
                let item = &*(lparam.0 as *const NMCUSTOMDRAW);
                if item.hdr.code == NM_CUSTOMDRAW && item.dwDrawStage == CDDS_PREPAINT {
                    dialog.draw_check_box(item);
                    return LRESULT(CDRF_SKIPDEFAULT as isize);
                }
                return LRESULT(CDRF_DODEFAULT as isize);
            }
            WM_COMMAND => {
                let (id, code) = ((wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32);
                let field = dialog.fields.borrow().iter().find(|(edit, _)| edit.0 as isize == lparam.0).copied();
                match field {
                    Some((_, frame)) if code == EN_SETFOCUS || code == EN_KILLFOCUS => {
                        let _ = InvalidateRect(Some(window), Some(&frame), false);
                    }
                    _ => content.command(dialog, id, code),
                }
            }
            DM_GETDEFID => {
                let focus = GetFocus();
                let is_button = GetWindowLongW(focus, GWL_STYLE) & BS_TYPEMASK == BS_OWNERDRAW;
                let id = if is_button { GetDlgCtrlID(focus) } else { content.default_button() };
                return LRESULT(((DC_HASDEFID << 16) | id as u32) as isize);
            }
            WM_CLOSE => dialog.close(),
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => {
                let focus = GetFocus();
                if IsChild(window, focus).as_bool() {
                    dialog.back.set(focus);
                }
            }
            WM_ACTIVATE => {
                // Windows would give the keyboard to the dialog, and not to the control that had it.
                let _ = SetFocus(Some(dialog.back.get()).filter(|back| !back.is_invalid()).or(Some(window)));
                content.activated(dialog);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// Gives text fields a right-click menu that fits.
extern "system" fn edit_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_CONTEXTMENU
            && let Ok(parent) = GetParent(edit)
            && let Some(running) = running(parent)
        {
            let _ = menu::show_for_text_box(edit, parent, &running.dialog.look, lparam);
            return LRESULT(0);
        }
        DefSubclassProc(edit, message, wparam, lparam)
    }
}

/// Lets a table take rows out, and say that it has none.
extern "system" fn table_procedure(
    table: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        let Some((parent, running)) = GetParent(table).ok().and_then(|parent| Some((parent, running(parent)?))) else {
            return DefSubclassProc(table, message, wparam, lparam);
        };
        let dialog = running.dialog;
        let remove = || {
            let id = GetDlgCtrlID(table) as usize;
            let what = WPARAM(id | (REMOVE as usize) << 16);
            SendMessageW(parent, WM_COMMAND, Some(what), Some(LPARAM(table.0 as isize)));
        };
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let mut area = RECT::default();
                let _ = GetClientRect(table, &mut area);
                let at = SendMessageW(table, LB_ITEMFROMPOINT, None, Some(lparam)).0;
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                // The upper half says whether the mouse is below the last row.
                if at >> 16 == 0 && x >= area.right - dialog.look.scale(REMOVE_WIDTH) {
                    // The second click of two is meant for the row that is gone.
                    if message == WM_LBUTTONDOWN {
                        SendMessageW(table, LB_SETCURSEL, Some(WPARAM(at as usize)), None);
                        remove();
                    }
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN if wparam.0 == VK_DELETE.0 as usize => {
                remove();
                return LRESULT(0);
            }
            WM_PAINT if SendMessageW(table, LB_GETCOUNT, None, None).0 == 0 => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(table, &mut paint);
                let mut area = RECT::default();
                let _ = GetClientRect(table, &mut area);
                dialog.fill(dc, area, dialog.look.theme().editor);
                dialog.write(dc, &Dialog::text_of(table), area, dialog.look.text, dialog.look.theme().muted, DT_CENTER);
                let _ = EndPaint(table, &paint);
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(table, message, wparam, lparam)
    }
}

/// Draws lists ourselves, because Windows only lets a program draw what is inside the frame.
extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        let dialog = GetParent(list).ok().and_then(|parent| running(parent)).map(|running| running.dialog);
        match (message, dialog) {
            (WM_PAINT, Some(dialog)) => {
                dialog.draw_list(list);
                return LRESULT(0);
            }
            (WM_ERASEBKGND, Some(_)) => return LRESULT(1),
            _ => {}
        }
        if let (CB_SHOWDROPDOWN | WM_LBUTTONDOWN | WM_KEYDOWN | WM_SYSKEYDOWN, Some(dialog)) = (message, dialog)
            && SendMessageW(list, CB_GETDROPPEDSTATE, None, None).0 == 0
        {
            // It may be about to open.
            dialog.size_choices(list);
        }
        let result = DefSubclassProc(list, message, wparam, lparam);
        if matches!(message, WM_SETFOCUS | WM_KILLFOCUS | CB_SETCURSEL) {
            let _ = InvalidateRect(Some(list), None, false);
        }
        result
    }
}
