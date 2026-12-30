//! Dialog windows in the program's own font and colours, and the controls inside them.
use std::cell::{Cell, RefCell};
use std::time::Instant;

use mdcore::minimap::Scroll;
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
use crate::gloss;
use crate::icons;
use crate::menu::{self, Look};
use crate::picker::{self, List, Picked};
use crate::scroll_bar::{self, ScrollBar, WM_BAR_MOVED};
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
/// Sent to a list, to open it.
const OPEN_LIST: u32 = WM_APP;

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
    /// One of several things to do, with an icon and the keys that do the same.
    Choice { icon: &'static str, keys: &'static str },
    /// Opens a page.
    Link,
    /// `Content::draw_item` draws it. It opens a page too.
    Own,
}

/// What a dialog does.
pub trait Content {
    /// Draws anything besides the controls.
    fn paint(&self, _dialog: &Dialog, _dc: HDC) {}
    fn role(&self, _id: i32) -> Role {
        Role::Normal
    }
    /// The colour that a button lies on.
    fn behind(&self, dialog: &Dialog, _id: i32) -> u32 {
        dialog.look.theme().editor
    }
    /// The button that Enter presses unless another button has the focus.
    fn default_button(&self) -> i32;
    /// The user came back to the dialog, from another program perhaps.
    fn activated(&self, _dialog: &Dialog) {}
    /// Draws a row of a table, or a button of its own.
    fn draw_item(&self, _dialog: &Dialog, _item: &DRAWITEMSTRUCT) {}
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
    /// The lists with a search box, and what is searched in them.
    searched: RefCell<Vec<(i32, &'static str)>>,
    /// Whether a list is open.
    is_open: Cell<bool>,
    /// Each has its place, with room for the bar that scrolls it.
    tables: RefCell<Vec<(HWND, RECT, ScrollBar)>>,
    /// The part of a turn of the wheel that wasn't enough to scroll a table yet.
    wheel: Cell<i32>,
    /// Where the mouse was last seen in a table.
    mouse: Cell<Option<(HWND, LPARAM)>>,
    /// The row of a table with the mouse on the part that takes it out.
    removing: Cell<Option<(HWND, usize)>>,
    /// When a row was last taken out by a click.
    removed: Cell<Option<Instant>>,
    /// Text fields, with the frames drawn around them.
    fields: RefCell<Vec<(HWND, RECT)>>,
    /// The button or field with the mouse on it.
    hot: Cell<HWND>,
    /// The control that had the keyboard when another window was last active.
    back: Cell<HWND>,
    done: Cell<bool>,
}

/// What the window procedure needs; the window points to it while the dialog runs.
struct Running<'a> {
    dialog: &'a Dialog,
    content: &'a dyn Content,
}

/// Where something of this size starts to be in the middle of `around`, but still on the screen. If it is larger than
/// that, its start is there.
fn middle(around: (i32, i32), size: i32, screen: (i32, i32)) -> i32 {
    ((around.0 + around.1 - size) / 2).min(screen.1 - size).max(screen.0)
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
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&around, MONITOR_DEFAULTTONEAREST), &mut monitor);
            let screen = monitor.rcWork;
            let left = middle((around.left, around.right), width, (screen.left, screen.right));
            let top = middle((around.top, around.bottom), height, (screen.top, screen.bottom));
            let window = CreateWindowExW(
                extended, w!("StrykDialog"), &HSTRING::from(title), style,
                left, top, width, height,
                Some(owner), None, Some(instance), None,
            )?;
            let theme = look.theme();
            let dialog = Dialog {
                background: Cell::default(),
                searched: RefCell::default(),
                is_open: Cell::new(false),
                tables: RefCell::default(),
                wheel: Cell::default(),
                mouse: Cell::default(),
                removing: Cell::default(),
                removed: Cell::default(),
                bold: bold(look.text),
                look,
                owner,
                window,
                instance,
                fields: RefCell::default(),
                hot: Cell::default(),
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
            let brush = CreateSolidBrush(COLORREF(bgr(theme.editor) as u32));
            let _ = DeleteObject(self.background.replace(brush).into());
        }
        for (_, _, bar) in self.tables.borrow().iter() {
            bar.set_look(theme, theme.editor);
        }
        self.redraw();
    }

    /// Shows how far a table is scrolled.
    fn follow_table(&self, table: HWND) -> Scroll {
        let ask = |message| unsafe { SendMessageW(table, message, None, None) }.0.max(0) as usize;
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(table, &mut client);
        }
        let page = client.bottom as usize / ask(LB_GETITEMHEIGHT).max(1);
        let scroll = Scroll { lines: ask(LB_GETCOUNT), first: ask(LB_GETTOPINDEX), page, rows: 0 };
        if let Some((_, _, bar)) = self.tables.borrow().iter().find(|(window, ..)| *window == table) {
            bar.follow(scroll);
        }
        scroll
    }

    /// Scrolls the table on the page that is shown, if it has one.
    fn turn_wheel(&self, wparam: WPARAM) {
        let tables = self.tables.borrow();
        let shown = tables.iter().find(|(table, ..)| unsafe { IsWindowVisible(*table) }.as_bool());
        let Some(table) = shown.map(|(table, ..)| *table) else { return };
        drop(tables);
        self.scroll_table(table, scroll_bar::turned(self.follow_table(table), &self.wheel, wparam));
    }

    /// The row of a table at a place, if a click there takes it out.
    fn row_to_remove(&self, table: HWND, at: LPARAM) -> Option<usize> {
        let mut area = RECT::default();
        let row = unsafe {
            let _ = GetClientRect(table, &mut area);
            SendMessageW(table, LB_ITEMFROMPOINT, None, Some(at)).0 as usize
        };
        let x = (at.0 & 0xFFFF) as i16 as i32;
        // The upper half says whether the mouse is outside of the rows.
        (row >> 16 == 0 && x >= area.right - self.look.scale(REMOVE_WIDTH)).then_some(row)
    }

    fn scroll_table(&self, table: HWND, first: usize) {
        unsafe { SendMessageW(table, LB_SETTOPINDEX, Some(WPARAM(first)), None) };
        self.follow_mouse();
    }

    /// Lights the cross with the mouse on it. The rows can also move while the mouse rests.
    fn follow_mouse(&self) {
        let row = self.mouse.get().and_then(|(table, at)| Some((table, self.row_to_remove(table, at)?)));
        let before = self.removing.replace(row);
        if before == row {
            return;
        }
        for (table, row) in [before, row].into_iter().flatten() {
            let mut area = RECT::default();
            unsafe {
                SendMessageW(table, LB_GETITEMRECT, Some(WPARAM(row)), Some(LPARAM(&raw mut area as isize)));
                let _ = InvalidateRect(Some(table), Some(&area), false);
            }
        }
    }

    /// Whether the mouse is on the part of this row that takes it out.
    pub fn is_removing(&self, table: HWND, row: usize) -> bool {
        self.removing.get() == Some((table, row))
    }

    /// Gives a table a bar beside its rows if there are too many of them.
    fn arrange_table(&self, table: HWND, is_shown: bool) {
        let has_bar = self.follow_table(table).moves();
        let tables = self.tables.borrow();
        let Some((_, area, bar)) = tables.iter().find(|(window, ..)| *window == table) else { return };
        let edge = area.right - if has_bar { self.look.scale(scroll_bar::ROOM) } else { 0 };
        unsafe {
            let (width, height) = (edge - area.left, area.bottom - area.top);
            let _ = SetWindowPos(table, None, 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        bar.place((has_bar && is_shown).then_some(RECT { left: edge, ..*area }));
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

    /// The same, up to the right edge.
    pub fn help_at_right(&self, text: &str, left: i32, top: i32, width: i32, height: i32) -> Result<HWND> {
        self.child(w!("STATIC"), text, 0x200 | 0x80 | 0x2, HELP, self.area(left, top, width, height))
    }

    /// Rows that `Content::draw_item` draws, each `row` high. While there are none, `empty` is shown.
    /// The last `REMOVE_WIDTH` of a row, and the Delete key, report `REMOVE`.
    pub fn table(&self, id: i32, empty: &str, [left, top, width, height]: [i32; 4], row: i32) -> Result<HWND> {
        let look = LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT;
        let style = (WS_TABSTOP.0 | WS_VSCROLL.0) as i32 | look;
        let area = self.area(left, top, width, height);
        let table = self.child(w!("LISTBOX"), empty, style, id, area)?;
        scroll_bar::hide_windows_bars(table);
        let bar = ScrollBar::new(self.window, table, table, false)?;
        bar.set_look(self.look.theme(), self.look.theme().editor);
        self.tables.borrow_mut().push((table, area, bar));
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
        let first = ask(LB_GETTOPINDEX, 0, 0).0.max(0) as usize;
        ask(WM_SETREDRAW, 0, 0);
        ask(LB_RESETCONTENT, 0, 0);
        for row in rows {
            // What is drawn is up to the content; this is for screen readers.
            ask(LB_ADDSTRING, 0, HSTRING::from(row).as_ptr() as isize);
        }
        // Choosing one brings it into sight.
        ask(LB_SETTOPINDEX, first, 0);
        ask(LB_SETCURSEL, chosen.unwrap_or(usize::MAX), 0);
        ask(WM_SETREDRAW, 1, 0);
        self.arrange_table(table, unsafe { GetWindowLongPtrW(table, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0);
        unsafe {
            let _ = InvalidateRect(Some(table), None, false);
        }
        self.follow_mouse();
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
            picker::keep_steady(edit);
        }
        self.fields.borrow_mut().push((edit, frame));
        Ok(edit)
    }

    pub fn button(&self, id: i32, text: &str, left: i32, top: i32, width: i32) -> Result<HWND> {
        self.own_button(id, text, self.area(left, top, width, FIELD))
    }

    /// The room that a text needs, at 96 dots per inch.
    pub fn width_of(&self, text: &str) -> i32 {
        self.look.text_width(text) * 96 / self.look.dpi + 3
    }

    /// Words that open a page, as wide as they are. Returns the width.
    pub fn link(&self, id: i32, text: &str, left: i32, top: i32, height: i32) -> Result<i32> {
        let width = self.width_of(text);
        self.own_button(id, text, self.area(left, top, width, height))?;
        Ok(width)
    }

    /// A button that is drawn here.
    fn own_button(&self, id: i32, text: &str, area: RECT) -> Result<HWND> {
        let button = self.child(w!("BUTTON"), text, WS_TABSTOP.0 as i32 | BS_OWNERDRAW, id, area)?;
        unsafe {
            let _ = SetWindowSubclass(button, Some(button_procedure), 1, 0);
        }
        Ok(button)
    }

    /// A button that shows a colour, with its name below.
    pub fn sample(&self, id: i32, text: &str, [left, top, width, height]: [i32; 4]) -> Result<HWND> {
        self.own_button(id, text, self.area(left, top, width, height))
    }

    pub fn check_box(&self, id: i32, text: &str, on: bool, left: i32, top: i32, width: i32) -> Result<HWND> {
        let style = WS_TABSTOP.0 as i32 | BS_AUTOCHECKBOX;
        let check = self.child(w!("BUTTON"), text, style, id, self.area(left, top, width, FIELD))?;
        unsafe {
            SendMessageW(check, BM_SETCHECK, Some(WPARAM(on as usize)), None);
            let _ = SetWindowSubclass(check, Some(check_procedure), 1, 0);
        }
        Ok(check)
    }

    /// A field that drops down a list of choices.
    pub fn list<T: AsRef<str>>(
        &self, id: i32, choices: &[T], chosen: usize, left: i32, top: i32, width: i32,
    ) -> Result<HWND> {
        let style = WS_TABSTOP.0 as i32 | CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS;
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
            let _ = SetWindowSubclass(list, Some(list_procedure), 1, 0);
        }
        Ok(list)
    }

    /// Gives a list a search box, for what `title` says.
    pub fn add_search(&self, id: i32, title: &'static str) {
        self.searched.borrow_mut().push((id, title));
    }

    /// Opens a list in our own drop-down, and tells the dialog about another choice as Windows would.
    unsafe fn open_list(&self, list: HWND) {
        if self.is_open.replace(true) {
            return;
        }
        unsafe {
            let id = GetDlgCtrlID(list);
            let count = SendMessageW(list, CB_GETCOUNT, None, None).0.max(0) as usize;
            let title = self.searched.borrow().iter().find(|searched| searched.0 == id).map(|searched| searched.1);
            let choices = List {
                title: title.map_or_else(|| label_of(list), str::to_string),
                names: (0..count).map(|index| choice_text(list, index)).collect(),
                fonts: Vec::new(),
                sample: "",
                words: Vec::new(),
                typed: None,
                can_search: title.is_some(),
            };
            let (chosen, mut field) = (self.chosen(id), RECT::default());
            let _ = GetWindowRect(list, &mut field);
            let picked = picker::pick(list, field, &self.look, &choices, chosen);
            self.is_open.set(false);
            if let Ok(Some(Picked::Item(picked))) = picked
                && Some(picked) != chosen
            {
                SendMessageW(list, CB_SETCURSEL, Some(WPARAM(picked)), None);
                let what = WPARAM((CBN_SELCHANGE as usize) << 16 | id as usize);
                SendMessageW(self.window, WM_COMMAND, Some(what), Some(LPARAM(list.0 as isize)));
            }
        }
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

    /// Notices when the mouse comes to a control or leaves it.
    fn follow_hover(&self, control: HWND, message: u32) {
        let hot = match message {
            WM_MOUSEMOVE => control,
            WM_MOUSELEAVE => HWND::default(),
            _ => return,
        };
        if self.hot.get() == hot || message == WM_MOUSELEAVE && self.hot.get() != control {
            return;
        }
        let before = self.hot.replace(hot);
        unsafe {
            for window in [before, hot].into_iter().filter(|window| !window.is_invalid()) {
                let _ = InvalidateRect(Some(window), None, false);
            }
        }
        if message == WM_MOUSEMOVE {
            track_leaving(control);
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

    pub fn set_checked(&self, id: i32, on: bool) {
        unsafe { SendMessageW(self.control(id), BM_SETCHECK, Some(WPARAM(on as usize)), None) };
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

    /// Whether the mouse is on this control.
    pub fn is_hot(&self, control: HWND) -> bool {
        self.hot.get() == control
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
            in_one_go(dc, paint.rcPaint, |dc| {
                FillRect(dc, &paint.rcPaint, self.background.get());
                content.paint(self, dc);
                let focus = GetFocus();
                for (edit, frame) in &*self.fields.borrow() {
                    self.look.show_box(dc, *frame, theme.editor, focus == *edit);
                }
            });
            let _ = EndPaint(self.window, &paint);
        }
    }

    unsafe fn draw_button(&self, item: &DRAWITEMSTRUCT, role: Role, behind: u32) {
        let theme = self.look.theme();
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        if let Role::Field = role {
            return self.draw_field(item.hDC, item.rcItem, item.hwndItem, has(ODS_FOCUS));
        }
        if let Role::Sample { accent, name, shown } = role {
            return self.draw_sample(item, accent, name, shown, behind);
        }
        if let Role::Link = role {
            return self.draw_link(item, self.is_hot(item.hwndItem) || has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT));
        }
        let area = item.rcItem;
        let (pressed, focus) = (has(ODS_SELECTED), has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT));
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
            canvas.fill(area, &[behind]);
            canvas
        };
        if !is_page || is_glass || pressed || focus {
            let button = gloss::Button { is_glass, pressed, focus, round: self.round() };
            gloss.draw_button(&mut canvas, area, button, self.look.dpi);
        }
        if self.is_hot(item.hwndItem) && !pressed {
            let round = Round::all(self.look.scale(self.round()));
            if is_glass {
                gloss.light_up(&mut canvas, area, round, self.look.dpi);
            } else {
                canvas.glass(area, round, (self.look.dpi / 96).max(1), &gloss::clear(theme, self.look.dpi));
            }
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
        let mut align = if is_page { DT_LEFT } else { DT_CENTER };
        if let Role::Choice { icon, keys } = role {
            self.icon(item.hDC, icon, self.page_icon(area));
            words.left += self.look.scale(PAGE_TEXT);
            words.right -= self.look.scale(12);
            self.write(item.hDC, keys, words, self.look.text, gloss.muted, DT_RIGHT);
            align = DT_LEFT;
        }
        let colour = if is_glass { gloss.on_glass } else { theme.text };
        self.write(item.hDC, &Self::text_of(item.hwndItem), words, self.look.text, colour, align);
    }

    fn draw_link(&self, item: &DRAWITEMSTRUCT, has_line: bool) {
        let (theme, area) = (self.look.theme(), item.rcItem);
        let mut canvas = Canvas::new(area.right, area.bottom);
        canvas.fill(area, &[theme.editor]);
        if has_line {
            let top = (area.bottom + self.look.text_height()) / 2;
            let right = area.right - self.look.scale(2);
            let below = RECT { top, right, bottom: top + self.look.scale(1).max(1), ..area };
            canvas.fill(below, &[theme.accent]);
        }
        canvas.show(item.hDC);
        self.write(item.hDC, &Self::text_of(item.hwndItem), area, self.look.text, theme.accent, DT_LEFT);
    }

    fn draw_sample(&self, item: &DRAWITEMSTRUCT, accent: Accent, name: &str, shown: bool, behind: u32) {
        let (theme, scale) = (self.look.theme(), |size| self.look.scale(size));
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        let all = item.rcItem;
        let gloss = self.look.gloss_in(accent);
        let mut canvas = Canvas::new(all.right, all.bottom);
        canvas.fill(all, &[behind]);
        let (width, margin, line) = (scale(SAMPLE[0]), scale(3), scale(1).max(1));
        let left = (all.right - width) / 2;
        let button = RECT { left, top: margin, right: left + width, bottom: margin + scale(SAMPLE[1]) };
        if has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT) {
            canvas.framed(inside(button, -margin), Round::all(scale(8)), line, gloss.accent, &[behind]);
        }
        let round = Round::all(scale(5));
        canvas.shape(button, round, &gloss.raised, 256);
        gloss.lay_glass(&mut canvas, button, round, has(ODS_SELECTED), false, self.look.dpi);
        let is_hot = self.is_hot(item.hwndItem);
        if is_hot {
            gloss.light_up(&mut canvas, button, round, self.look.dpi);
        }
        canvas.show(item.hDC);
        if shown {
            let colour = gloss.on_glass;
            self.write(item.hDC, icons::CHECK, button, self.look.icons, colour, DT_CENTER);
        }
        let colour = if shown || is_hot { theme.text } else { theme.muted };
        let below = RECT { top: button.bottom + margin, ..all };
        self.write(item.hDC, name, below, self.look.text, colour, DT_CENTER);
    }

    /// How round buttons are.
    fn round(&self) -> i32 {
        if self.look.glossy.get() { 6 } else { 4 }
    }

    /// Where the icon is on the button of a page.
    fn page_icon(&self, area: RECT) -> RECT {
        RECT { left: area.left + self.look.scale(8), right: area.left + self.look.scale(PAGE_TEXT - 6), ..area }
    }

    fn draw_check_box(&self, dc: HDC, item: &NMCUSTOMDRAW) {
        let (theme, area, is_hot) = (self.look.theme(), item.rc, self.is_hot(item.hdr.hwndFrom));
        let has = |state: NMCUSTOMDRAW_DRAW_STATE_FLAGS| item.uItemState.0 & state.0 != 0;
        let on = unsafe { SendMessageW(item.hdr.hwndFrom, BM_GETCHECK, None, None) }.0 != 0;
        self.fill(dc, area, theme.editor);
        if has(CDIS_FOCUS) && has(CDIS_SHOWKEYBOARDCUES) {
            self.look.frame(dc, area, theme.editor, self.look.accent());
        }
        let side = self.look.scale(18);
        let (left, top) = (area.left + self.look.scale(6), (area.top + area.bottom - side) / 2);
        let square = RECT { left, top, right: left + side, bottom: top + side };
        let gloss = self.look.gloss();
        if on || self.look.glossy.get() {
            let mut canvas = Canvas::new(side, side);
            let whole = RECT { left: 0, top: 0, right: side, bottom: side };
            canvas.fill(whole, &[theme.editor]);
            let button = gloss::Button { is_glass: on, pressed: has(CDIS_SELECTED), focus: false, round: 4 };
            gloss.draw_button(&mut canvas, whole, button, self.look.dpi);
            if is_hot && on {
                gloss.light_up(&mut canvas, whole, Round::all(self.look.scale(4)), self.look.dpi);
            } else if is_hot {
                let glass = gloss::clear(theme, self.look.dpi);
                canvas.glass(whole, Round::all(self.look.scale(4)), (self.look.dpi / 96).max(1), &glass);
            }
            canvas.show_at(dc, left, top);
        } else {
            let fill = if has(CDIS_SELECTED) || is_hot { theme.hover } else { theme.editor };
            self.look.frame(dc, square, fill, if is_hot { theme.muted } else { theme.faint });
        }
        if on {
            self.write(dc, icons::CHECK, square, self.look.small_icons, gloss.on_glass, DT_CENTER);
        }
        let words = RECT { left: square.right + self.look.scale(9), ..area };
        self.write(dc, &Self::text_of(item.hdr.hwndFrom), words, self.look.text, theme.text, DT_LEFT);
    }

    /// Draws a list's closed field.
    unsafe fn draw_list(&self, list: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(list, &mut paint);
            let mut area = RECT::default();
            let _ = GetClientRect(list, &mut area);
            in_one_go(dc, area, |dc| self.draw_field(dc, area, list, GetFocus() == list));
            let _ = EndPaint(list, &paint);
        }
    }

    fn draw_field(&self, dc: HDC, mut area: RECT, control: HWND, focus: bool) {
        let theme = self.look.theme();
        let gloss = self.look.gloss();
        let mut canvas = Canvas::new(area.right, area.bottom);
        canvas.fill(area, &[theme.editor]);
        let frame = match focus {
            true => gloss.accent,
            false if self.is_hot(control) => theme.muted,
            false => gloss::field_border(theme),
        };
        // There is no room for light around it.
        let field = gloss::Field { frame, has_glow: false, fill: &gloss.raised, shadow: 0 };
        gloss.draw_field(&mut canvas, area, field, theme, self.look.dpi);
        canvas.show(dc);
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
                    // Windows draws the text of a closed list over ours.
                    ODT_COMBOBOX => {
                        let _ = InvalidateRect(Some(item.hwndItem), None, false);
                    }
                    ODT_LISTBOX if item.itemID != u32::MAX => content.draw_item(dialog, item),
                    ODT_LISTBOX => {}
                    _ => in_one_go(item.hDC, item.rcItem, |dc| {
                        let item = DRAWITEMSTRUCT { hDC: dc, ..*item };
                        match content.role(item.CtlID as i32) {
                            Role::Own => content.draw_item(dialog, &item),
                            role => dialog.draw_button(&item, role, content.behind(dialog, item.CtlID as i32)),
                        }
                    }),
                }
                return LRESULT(1);
            }
            WM_SETCURSOR => {
                // The control with the mouse on it asks here first.
                let id = GetDlgCtrlID(HWND(wparam.0 as _));
                if id <= 0 || !matches!(content.role(id), Role::Link | Role::Own) {
                    return DefWindowProcW(window, message, wparam, lparam);
                }
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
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
                    in_one_go(item.hdc, item.rc, |dc| dialog.draw_check_box(dc, item));
                    return LRESULT(CDRF_SKIPDEFAULT as isize);
                }
                return LRESULT(CDRF_DODEFAULT as isize);
            }
            WM_COMMAND => {
                let (id, code) = ((wparam.0 & 0xFFFF) as i32, (wparam.0 >> 16) as u32);
                let field = dialog.fields.borrow().iter().find(|(edit, _)| edit.0 as isize == lparam.0).copied();
                match field {
                    Some((_, frame)) if code == EN_SETFOCUS || code == EN_KILLFOCUS => {
                        let all = inside(frame, -dialog.look.scale(gloss::GLOW));
                        let _ = InvalidateRect(Some(window), Some(&all), false);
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
            // Controls that don't use it pass it on. A page only has one thing that can be scrolled.
            WM_MOUSEWHEEL => dialog.turn_wheel(wparam),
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

/// Draws all of an area before any of it is seen, so that nothing shows without its text.
fn in_one_go(dc: HDC, area: RECT, draw: impl FnOnce(HDC)) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    unsafe {
        let buffer = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, width.max(1), height.max(1));
        let before = SelectObject(buffer, bitmap.into());
        let _ = SetViewportOrgEx(buffer, -area.left, -area.top, None);
        draw(buffer);
        let _ = BitBlt(dc, area.left, area.top, width, height, Some(buffer), area.left, area.top, SRCCOPY);
        SelectObject(buffer, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(buffer);
    }
}

/// Lets Windows tell when the mouse leaves a control.
pub fn track_leaving(control: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: control,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut track) };
}

/// The dialog that a control is in, while that runs.
unsafe fn dialog_of<'a>(control: HWND) -> Option<&'a Dialog> {
    unsafe { GetParent(control).ok().and_then(|parent| running(parent)).map(|running| running.dialog) }
}

/// Lights a button with the mouse on it.
extern "system" fn button_procedure(
    button: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        if let Some(dialog) = dialog_of(button) {
            dialog.follow_hover(button, message);
        }
        DefSubclassProc(button, message, wparam, lparam)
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

/// Keeps a check box from being drawn anew whenever the mouse comes or goes. It looks the same then.
extern "system" fn check_procedure(
    check: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        if let Some(dialog) = dialog_of(check) {
            dialog.follow_hover(check, message);
        }
        // While it is pressed, it follows whether the mouse is still on it. Otherwise Windows would only draw it anew.
        if message == WM_MOUSELEAVE || message == WM_MOUSEMOVE && GetCapture() != check {
            return LRESULT(0);
        }
        DefSubclassProc(check, message, wparam, lparam)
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
                if let Some(row) = dialog.row_to_remove(table, lparam) {
                    // The second click of a double click is meant for the row that is gone. Windows also calls it one
                    // when somebody takes out one row after the other.
                    let limit = GetDoubleClickTime() as u128 / 2;
                    let is_second = dialog.removed.get().is_some_and(|before| before.elapsed().as_millis() < limit);
                    if message == WM_LBUTTONDOWN || !is_second {
                        SendMessageW(table, LB_SETCURSEL, Some(WPARAM(row)), None);
                        remove();
                        dialog.removed.set(Some(Instant::now()));
                    }
                    return LRESULT(0);
                }
            }
            WM_MOUSEMOVE => {
                dialog.mouse.set(Some((table, lparam)));
                dialog.follow_mouse();
                track_leaving(table);
            }
            WM_MOUSELEAVE => {
                dialog.mouse.set(None);
                dialog.follow_mouse();
            }
            WM_MOUSEWHEEL => {
                dialog.turn_wheel(wparam);
                return LRESULT(0);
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
            // However it was scrolled, it has to be painted.
            WM_PAINT => {
                dialog.follow_table(table);
            }
            WM_SHOWWINDOW => dialog.arrange_table(table, wparam.0 != 0),
            WM_BAR_MOVED => {
                dialog.scroll_table(table, wparam.0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefSubclassProc(table, message, wparam, lparam)
    }
}

/// Draws lists ourselves, because Windows only lets a program draw what is inside the frame, and opens them in our
/// own drop-down.
/// The text of the label before a control.
fn label_of(control: HWND) -> String {
    unsafe {
        let label = GetWindow(control, GW_HWNDPREV).unwrap_or_default();
        let mut units = [0u16; 64];
        let len = GetWindowTextW(label, &mut units) as usize;
        String::from_utf16_lossy(&units[..len])
    }
}

extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        let dialog = dialog_of(list);
        if let Some(dialog) = dialog {
            dialog.follow_hover(list, message);
        }
        match (message, dialog) {
            (WM_PAINT, Some(dialog)) => {
                dialog.draw_list(list);
                return LRESULT(0);
            }
            (WM_ERASEBKGND, Some(_)) => return LRESULT(1),
            // Windows would draw it anew whenever the mouse comes or goes, though it looks the same.
            (WM_MOUSEMOVE | WM_MOUSELEAVE, _) => return LRESULT(0),
            // It would choose something else, which nobody expects of a closed list.
            (WM_MOUSEWHEEL, Some(dialog)) => {
                dialog.turn_wheel(wparam);
                return LRESULT(0);
            }
            (OPEN_LIST, Some(dialog)) => {
                dialog.open_list(list);
                return LRESULT(0);
            }
            _ => {}
        }
        // All the ways to open it. That waits until this message is done, as the drop-down has a loop of its own.
        let key = VIRTUAL_KEY(wparam.0 as u16);
        let is_opening = match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let _ = SetFocus(Some(list));
                true
            }
            WM_KEYDOWN => key == VK_F4,
            WM_SYSKEYDOWN => matches!(key, VK_UP | VK_DOWN),
            CB_SHOWDROPDOWN => wparam.0 != 0,
            _ => false,
        };
        if is_opening {
            let _ = PostMessageW(Some(list), OPEN_LIST, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        let result = DefSubclassProc(list, message, wparam, lparam);
        if matches!(message, WM_SETFOCUS | WM_KILLFOCUS | CB_SETCURSEL) {
            let _ = InvalidateRect(Some(list), None, false);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_stays_on_the_screen() {
        assert_eq!(middle((100, 500), 200, (0, 1000)), 200);
        assert_eq!(middle((0, 200), 400, (0, 1000)), 0);
        assert_eq!(middle((-900, -700), 400, (-1000, 0)), -1000);
        assert_eq!(middle((800, 1000), 400, (0, 1000)), 600);
        // The title is never cut off.
        assert_eq!(middle((100, 500), 1200, (40, 1000)), 40);
    }
}
