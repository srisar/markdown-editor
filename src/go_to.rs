//! The small window below the toolbar's button "Go to", which asks for a line. Below that, it lists the headings, or the
//! functions and classes of code.
use std::cell::{Cell, RefCell};

use mdcore::lines::place;
use mdcore::outline::Place;
use mdcore::search::search;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::canvas::{Canvas, mix};
use crate::dialog::Dialog;
use crate::gloss::Behind;
use crate::menu::{self, Look, round};
use crate::picker::{keep_steady, name_window, paint_cue};
use crate::row_list::RowList;
use crate::scroll_bar::{ROOM, WM_BAR_MOVED};
use crate::table_grid;
use crate::theme::bgr;

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 220;
/// With a list.
const WIDE: i32 = 380;
const PAD: i32 = 10;
const TITLE: i32 = 34;
const FIELD: i32 = 32;
/// Between the frame of the field and its text.
const INSIDE: i32 = 9;
/// In the list.
const ROW: i32 = 28;
const ROWS: usize = 12;
/// Less than this looks like a mistake.
const LEAST: usize = 3;
/// Between the box and the list, and below the list.
const GAP: i32 = 8;
const INDENT: i32 = 16;
/// What is deeper isn't indented any further.
const DEEPEST: usize = 6;

pub struct Question {
    /// How many there are. `None` where lines can't be seen.
    pub lines: Option<usize>,
    pub places: Vec<Place>,
    /// The line of each of them, from 1.
    pub numbers: Vec<usize>,
    /// The one that is shown now.
    pub current: usize,
    pub cue: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A line and a column, both from 1.
    Line(usize, usize),
    /// Which of the places.
    Place(usize),
}

struct GoTo<'a> {
    window: HWND,
    edit: HWND,
    look: &'a Look,
    question: &'a Question,
    /// Without places, there is none.
    list: Option<RowList>,
    /// What can be chosen in the list.
    rows: RefCell<Vec<Answer>>,
    /// Where the mouse was last. A list that opens or scrolls below it doesn't mean that it was moved.
    mouse: Cell<Option<(i32, i32)>>,
    background: HBRUSH,
    done: Cell<bool>,
    answer: Cell<Option<Answer>>,
}

/// What fits to what was typed, the best first. Without a text, that is everything.
fn rows(question: &Question, text: &str) -> Vec<Answer> {
    if text.trim().is_empty() {
        return (0..question.places.len()).map(Answer::Place).collect();
    }
    let names: Vec<&str> = question.places.iter().map(|place| place.name.as_str()).collect();
    let line = question.lines.and(place(text)).map(|(line, column)| Answer::Line(line, column));
    line.into_iter().chain(search(&names, text).into_iter().map(Answer::Place)).collect()
}

/// What a place is in, such as the class of a function.
fn around(places: &[Place], index: usize) -> Option<&str> {
    let depth = places[index].depth;
    places[..index].iter().rev().find(|other| other.depth < depth).map(|other| other.name.as_str())
}

/// Asks for a line or a place below `button`, a part of the screen. `None` means that it was closed.
pub fn ask(owner: HWND, button: RECT, look: &Look, question: &Question) -> Result<Option<Answer>> {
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
        let has_list = !question.places.is_empty();
        let room = question.places.len().clamp(LEAST, ROWS) as i32 * look.scale(ROW);
        let below = if has_list { look.scale(2 * GAP) + room } else { look.scale(PAD) };
        let (width, height) = (look.scale(wide(question)), look.scale(TITLE + FIELD) + below);
        let (left, top) = table_grid::place(button, width, height, look.scale(3));
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("StrykGoTo"), w!("Go to"), WS_POPUP | WS_CLIPCHILDREN, left, top, width, height,
            Some(GetAncestor(owner, GA_ROOT)), None, Some(instance), None,
        )?;
        let (field, line) = (field(look, question), look.text_height());
        let (left, top) = (field.left + look.scale(INSIDE), (field.top + field.bottom - line) / 2);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            left, top, field.right - look.scale(INSIDE) - left, line, Some(window), None, Some(instance), None,
        );
        let edit = edit.inspect_err(|_| {
            let _ = DestroyWindow(window);
        })?;
        keep_steady(edit);
        let list = has_list.then(|| RowList::new(window, instance, Some(list_procedure))).transpose();
        let list = list.inspect_err(|_| {
            let _ = DestroyWindow(window);
        })?;
        let go_to = GoTo {
            window,
            edit,
            look,
            question,
            list,
            rows: RefCell::default(),
            mouse: Cell::default(),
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

fn wide(question: &Question) -> i32 {
    if question.places.is_empty() { WIDTH } else { WIDE }
}

/// The frame around the text box.
fn field(look: &Look, question: &Question) -> RECT {
    let top = look.scale(TITLE);
    RECT { left: look.scale(PAD), top, right: look.scale(wide(question) - PAD), bottom: top + look.scale(FIELD) }
}

/// Whether a character can be part of a place. Those that aren't letters are for copying, going back and so on.
fn belongs(unit: u32) -> bool {
    char::from_u32(unit).is_some_and(|c| c.is_ascii_digit() || matches!(c, ':' | ',' | ' ') || c.is_control())
}

impl GoTo<'_> {
    unsafe fn run(&self, button: RECT) {
        unsafe {
            round(self.window);
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(self.look.font().0 as usize)), None);
            // It can be used without this too.
            let name = match self.question.lines {
                Some(lines) if self.list.is_none() => format!("Line, from 1 to {lines}"),
                _ => self.question.cue.to_string(),
            };
            let _ = name_window(self.edit, &name);
            let this = std::ptr::from_ref(self) as usize;
            SetWindowLongPtrW(self.window, GWLP_USERDATA, this as isize);
            let _ = SetWindowSubclass(self.edit, Some(edit_procedure), 1, this);
            if let Some(list) = &self.list {
                let _ = name_window(list.hwnd, "Places");
                let theme = self.look.theme();
                list.bar.set_look(theme, theme.bar);
                list.set_row_height(self.look.scale(ROW));
                self.fill();
            }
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

    /// Where the list is.
    fn list_area(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut client);
        }
        let (top, border) = (field(self.look, self.question).bottom + self.look.scale(GAP), 1);
        let bottom = client.bottom - self.look.scale(GAP);
        RECT { left: client.left + border, top, right: client.right - border, bottom }
    }

    /// Lists what fits to what was typed.
    fn fill(&self) {
        let Some(list) = &self.list else { return };
        let text = Dialog::text_of(self.edit);
        let rows = rows(self.question, &text);
        let (count, area) = (rows.len(), self.list_area());
        let page = ((area.bottom - area.top) / self.look.scale(ROW)) as usize;
        self.rows.replace(rows);
        let is_long = count > page;
        let bar = RECT { left: area.right - self.look.scale(ROOM), ..area };
        let right = if is_long { bar.left } else { area.right };
        unsafe {
            let shown = if count > 0 { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let (width, height) = (right - area.left, area.bottom - area.top);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | shown;
            let _ = SetWindowPos(list.hwnd, None, area.left, area.top, width, height, flags);
            if count == 0 {
                let _ = InvalidateRect(Some(self.window), Some(&area), false);
            }
        }
        let selected = if text.trim().is_empty() { self.question.current } else { 0 };
        // The one that is shown now has some others above it.
        list.fill(count, (count > 0).then_some(selected), selected.saturating_sub(page / 3));
        list.bar.place(is_long.then_some(bar));
        list.bar.follow(list.scroll());
        list.redraw();
    }

    /// Keys for the list. Returns false for all others.
    fn list_key(&self, key: VIRTUAL_KEY) -> bool {
        let Some(list) = &self.list else { return false };
        let (count, page) = (self.rows.borrow().len(), list.scroll().page.max(1));
        let selected = list.selected().unwrap_or(0);
        let row = match key {
            VK_DOWN => selected + 1,
            VK_NEXT => selected + page,
            VK_UP => selected.saturating_sub(1),
            VK_PRIOR => selected.saturating_sub(page),
            _ => return false,
        };
        if count > 0 {
            let row = row.min(count - 1);
            let first = list.scroll().first;
            list.select(Some(row));
            list.scroll_to(first.clamp((row + 1).saturating_sub(page), row));
        }
        true
    }

    fn turn_wheel(&self, wparam: WPARAM) {
        if let Some(list) = &self.list {
            list.turn_wheel(wparam);
        }
    }

    unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT) {
        let Some(row) = self.rows.borrow().get(item.itemID as usize).copied() else { return };
        let (look, theme, gloss) = (self.look, self.look.theme(), self.look.gloss());
        let (width, height) = (item.rcItem.right - item.rcItem.left, item.rcItem.bottom - item.rcItem.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let is_selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[theme.bar]);
        if is_selected {
            gloss.draw_behind(&mut canvas, whole, Behind::Chosen, look.dpi);
        }
        let (text, quiet) = if is_selected {
            (gloss.on_glass, gloss.on_glass)
        } else {
            (theme.text, mix(theme.muted, theme.text, 40))
        };
        // The best ones first have no order that could be shown.
        let is_all = Dialog::text_of(self.edit).trim().is_empty();
        let (name, inside, number, depth) = match row {
            Answer::Line(line, column) => {
                let line = line.min(self.question.lines.unwrap_or(line));
                let column = if column > 1 { format!(", column {column}") } else { String::new() };
                (format!("Line {line}{column}"), None, None, 0)
            }
            Answer::Place(index) => {
                let place = &self.question.places[index];
                let inside = if is_all { None } else { around(&self.question.places, index) };
                let number = self.question.lines.map(|_| self.question.numbers[index].to_string());
                (place.name.clone(), inside, number, if is_all { place.depth.min(DEEPEST) } else { 0 })
            }
        };
        unsafe {
            // In one go, so that a row never shows without its text.
            let dc = CreateCompatibleDC(Some(item.hDC));
            let bitmap = CreateCompatibleBitmap(item.hDC, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            let font = SelectObject(dc, look.font().into());
            SetBkMode(dc, TRANSPARENT);
            let write = |text: &str, colour: u32, left: i32, right: i32| {
                if left < right {
                    SetTextColor(dc, COLORREF(bgr(colour) as u32));
                    let mut units: Vec<u16> = text.encode_utf16().collect();
                    let style = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
                    DrawTextW(dc, &mut units, &mut RECT { left, right, ..whole }, style);
                }
            };
            let gap = look.scale(PAD);
            let left = gap + look.scale(INDENT * depth as i32);
            let mut right = width - gap;
            if let Some(number) = number {
                let start = right - look.text_width(&number);
                write(&number, quiet, start, right);
                right = start - gap;
            }
            write(&name, text, left, right);
            if let Some(inside) = inside {
                write(inside, quiet, left + look.text_width(&name) + gap, right);
            }
            SelectObject(dc, font);
            let _ = BitBlt(item.hDC, item.rcItem.left, item.rcItem.top, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    /// What a screen reader says for a row.
    fn row_text(&self, row: usize) -> String {
        match self.rows.borrow().get(row) {
            Some(Answer::Line(line, _)) => format!("Line {line}"),
            Some(&Answer::Place(index)) => {
                let name = &self.question.places[index].name;
                self.question.lines.map_or(name.clone(), |_| format!("{name}, line {}", self.question.numbers[index]))
            }
            None => String::new(),
        }
    }

    /// Takes what was typed, or what is selected in the list. What is no line is selected, to type something else.
    fn go(&self) {
        self.answer.set(match &self.list {
            Some(list) => list.selected().and_then(|row| self.rows.borrow().get(row).copied()),
            None => place(&Dialog::text_of(self.edit)).map(|(line, column)| Answer::Line(line, column)),
        });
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
            look.show_box(dc, field(look, self.question), theme.bar, true);
            SetBkMode(dc, TRANSPARENT);
            let font = SelectObject(dc, look.font().into());
            let write = |text: &str, colour: u32, mut area: RECT, side| {
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                let mut units: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(dc, &mut units, &mut area, side | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            };
            let pad = look.scale(PAD);
            let title = RECT { left: pad, right: client.right - pad, bottom: look.scale(TITLE), ..client };
            let (name, before) = if self.list.is_some() { ("Go to", "Lines ") } else { ("Go to line", "") };
            write(name, theme.text, title, DT_LEFT);
            if let Some(lines) = self.question.lines {
                write(&format!("{before}1 to {lines}"), theme.muted, title, DT_RIGHT);
            }
            if self.list.is_some() && self.rows.borrow().is_empty() {
                let area = self.list_area();
                write("Nothing found", theme.muted, RECT { bottom: area.top + look.scale(2 * ROW), ..area }, DT_CENTER);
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
            WM_CTLCOLORLISTBOX => return LRESULT(GetStockObject(NULL_BRUSH).0 as isize),
            // The text box tells its owner that something was typed.
            WM_COMMAND if lparam.0 == go_to.edit.0 as isize && (wparam.0 >> 16) as u32 == EN_CHANGE => go_to.fill(),
            WM_BAR_MOVED => {
                if let Some(list) = &go_to.list {
                    list.scroll_to(wparam.0);
                }
            }
            WM_MOUSEWHEEL => go_to.turn_wheel(wparam),
            // Those of a menu are for the text box.
            WM_MEASUREITEM => {
                let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    menu::measure(item, go_to.look);
                }
                return LRESULT(1);
            }
            WM_DRAWITEM => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU { menu::draw(item, go_to.look) } else { go_to.draw_row(item) };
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
            WM_KEYDOWN if go_to.list_key(key) => {}
            // Without this, Windows beeps for keys that the box can't use.
            WM_CHAR if matches!(wparam.0, 7 | 9 | 10 | 13 | 27 | 127) => {}
            WM_CHAR if go_to.list.is_none() && !belongs(wparam.0 as u32) => {}
            WM_MOUSEWHEEL => go_to.turn_wheel(wparam),
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, go_to.window, go_to.look, lparam);
            }
            WM_PAINT => {
                let result = DefSubclassProc(edit, message, wparam, lparam);
                paint_cue(edit, go_to.question.cue, go_to.look);
                return result;
            }
            _ => return DefSubclassProc(edit, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// Selects what the mouse is over, and goes there when it is clicked. The keyboard stays in the text box.
extern "system" fn list_procedure(
    window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    unsafe {
        let default = || DefSubclassProc(window, message, wparam, lparam);
        let go_to = GetParent(window).ok().map(|parent| GetWindowLongPtrW(parent, GWLP_USERDATA) as *const GoTo);
        let Some(go_to) = go_to.and_then(|go_to| go_to.as_ref()) else { return default() };
        let Some(list) = &go_to.list else { return default() };
        let at = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_MOUSEMOVE => {
                let is_moved = go_to.mouse.replace(Some(at)).is_some_and(|before| before != at);
                if let Some(row) = list.row_at(at.0, at.1)
                    && is_moved
                    && list.selected() != Some(row)
                {
                    list.select(Some(row));
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {}
            WM_LBUTTONUP => {
                if let Some(row) = list.row_at(at.0, at.1) {
                    list.select(Some(row));
                    go_to.go();
                }
            }
            WM_MOUSEWHEEL => go_to.turn_wheel(wparam),
            LB_GETTEXT | LB_GETTEXTLEN => {
                return list.give_text(message, wparam, lparam, &go_to.row_text(wparam.0));
            }
            WM_ERASEBKGND => return list.erase(wparam, go_to.look.theme().bar),
            _ => return default(),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(lines: Option<usize>) -> Question {
        let names = [("Notes", 0), ("Install", 1), ("On Windows", 2), ("Step 2", 1), ("Install again", 0)];
        let place = |(at, (name, depth)): (usize, &(&str, usize))| Place { name: name.to_string(), depth: *depth, at };
        let places: Vec<Place> = names.iter().enumerate().map(place).collect();
        Question { lines, places, numbers: vec![1, 3, 5, 7, 9], current: 0, cue: "" }
    }

    #[test]
    fn the_list_has_what_fits_and_the_line_with_that_number() {
        use Answer::*;
        let asks = question(Some(20));
        assert_eq!(rows(&asks, " "), [Place(0), Place(1), Place(2), Place(3), Place(4)]);
        assert_eq!(rows(&asks, "ins"), [Place(1), Place(4)]);
        assert_eq!(rows(&asks, "win"), [Place(2)]);
        assert_eq!(rows(&asks, "2"), [Line(2, 1), Place(3)]);
        assert_eq!(rows(&asks, "12:5"), [Line(12, 5)]);
        assert_eq!(rows(&asks, "xyz"), []);
        // The preview has no lines.
        assert_eq!(rows(&question(None), "2"), [Place(3)]);
    }

    #[test]
    fn what_is_found_tells_what_it_is_in() {
        let places = question(None).places;
        let all: Vec<_> = (0..places.len()).map(|index| around(&places, index)).collect();
        assert_eq!(all, [None, Some("Notes"), Some("Install"), Some("Notes"), None]);
    }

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
