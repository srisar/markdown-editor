//! A drop-down for choosing from a list. A long one, such as the fonts, has a search box above the names.
use std::cell::{Cell, RefCell};

use mdcore::minimap::Scroll;
use mdcore::search::search;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

use crate::canvas::Canvas;
use crate::gloss::{Behind, EDGE, Gloss};
use crate::icons;
use crate::menu::{self, Look, round};
use crate::scroll_bar;
use crate::theme::bgr;
use crate::viewer::colour;

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 320;
const SEARCH: i32 = 44;
const ROW: i32 = 32;
const ROWS: i32 = 11;
const PAD: i32 = 12;
/// The room for an icon before a name.
const ICON: i32 = 26;
/// The space around the search box.
const AROUND: i32 = 7;
/// The thin bar for scrolling: the room for it, how wide it is, and its least height.
const LEAST: i32 = 24;
const SAMPLE: f32 = 16.0;

/// `MK_LBUTTON`
const LEFT_IS_DOWN: usize = 1;

const EDIT: i32 = 1;
const LIST: i32 = 2;

/// The row for what was typed, which is not one of the names.
const TYPED: usize = usize::MAX;

/// What can be chosen.
pub struct List {
    pub title: String,
    /// What each choice is called.
    pub names: Vec<String>,
    /// An icon before each name, or none at all.
    pub icons: Vec<&'static str>,
    /// The font to show each name in, for a list of fonts.
    pub fonts: Vec<String>,
    /// Written beside each name, in its font.
    pub sample: &'static str,
    /// What to look for in the search instead of the names, if there is something else.
    pub words: Vec<String>,
    /// Whether something else can be typed: what the search box says then, and the word before what was typed.
    pub typed: Option<(&'static str, &'static str)>,
    /// Whether there is a search box. Without one, the list is as wide as its field.
    pub can_search: bool,
}

pub enum Picked {
    Item(usize),
    Typed(String),
}

struct Picker<'a> {
    window: HWND,
    edit: HWND,
    list: HWND,
    look: &'a Look,
    names: &'a List,
    chosen: Option<usize>,
    /// How many names can be seen at once.
    rows: i32,
    background: HBRUSH,
    /// Behind the names.
    surface: HBRUSH,
    drawing: Drawing,
    /// The choices in the list, as places in `names`, or `TYPED`.
    shown: RefCell<Vec<usize>>,
    /// Where the mouse was last seen, to tell real movement from the list scrolling under it.
    mouse: Cell<LPARAM>,
    /// Where the mouse took the thin bar, and which row was the first one then.
    drag: Cell<Option<(i32, usize)>>,
    is_hot: Cell<bool>,
    /// How far the wheel has turned that wasn't enough for a row yet.
    wheel: Cell<i32>,
    /// Whether letting go of the button chooses a name: it went down on the list, or came there from the field.
    /// The window can also open under the mouse while the button is still down from a double-click.
    pressed: Cell<bool>,
    /// Where the mouse came to the list with the button down.
    came: Cell<Option<(i32, i32)>>,
    done: Cell<bool>,
    picked: RefCell<Option<Picked>>,
}

/// Draws names with DirectWrite, like the editor and the preview.
pub struct Drawing {
    dwrite: IDWriteFactory,
    fonts: IDWriteFontCollection,
    target: ID2D1DCRenderTarget,
    /// The font of the interface, and its size.
    plain: (HSTRING, f32),
}

/// The colours of a row. A chosen one can have glass behind its name.
struct Row {
    fill: u32,
    glass: Option<Gloss>,
    text: u32,
}

/// Opens the drop-down under `field`, a part of the screen, and returns the choice, or `None` if it
/// was closed.
pub fn pick(owner: HWND, field: RECT, look: &Look, names: &List, chosen: Option<usize>) -> Result<Option<Picked>> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("StrykPicker"),
            ..Default::default()
        };
        // Fails harmlessly when the class is already there.
        RegisterClassExW(&class);
        let drawing = Drawing::new(look)?;
        let owner = GetAncestor(owner, GA_ROOT);
        let (area, rows) = place(field, look, names);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("StrykPicker"), &HSTRING::from(names.title.as_str()), WS_POPUP | WS_CLIPCHILDREN,
            area.left, area.top, area.right - area.left, area.bottom - area.top,
            Some(owner), None, Some(instance), None,
        )?;
        let child = |class: PCWSTR, style: i32, id: i32, area: RECT| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), class, None, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
                area.left, area.top, area.right - area.left, area.bottom - area.top,
                Some(window), Some(HMENU(id as usize as _)), Some(instance), None,
            )
        };
        let line = look.text_height();
        let top = (header(look, names) - line) / 2;
        let inside = RECT {
            left: icon_left(look) + look.scale(24),
            top,
            right: area.right - area.left - icon_left(look),
            bottom: top + line,
        };
        let list_style = LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOINTEGRALHEIGHT;
        let below = RECT {
            left: 1,
            top: header(look, names) + edge(look),
            right: area.right - area.left - 1,
            bottom: area.bottom - area.top - 1 - edge(look),
        };
        let edit = child(w!("EDIT"), ES_AUTOHSCROLL, EDIT, inside)?;
        keep_steady(edit);
        let picker = Picker {
            window,
            edit,
            list: child(w!("LISTBOX"), list_style, LIST, below)?,
            look,
            names,
            chosen,
            rows,
            background: CreateSolidBrush(COLORREF(bgr(look.theme().editor) as u32)),
            surface: CreateSolidBrush(COLORREF(bgr(surface(look)) as u32)),
            drawing,
            shown: RefCell::default(),
            mouse: Cell::new(LPARAM(-1)),
            drag: Cell::new(None),
            is_hot: Cell::new(false),
            wheel: Cell::new(0),
            pressed: Cell::new(false),
            came: Cell::new(None),
            done: Cell::new(false),
            picked: RefCell::new(None),
        };
        picker.run(field);
        let _ = DestroyWindow(window);
        let _ = DeleteObject(picker.background.into());
        let _ = DeleteObject(picker.surface.into());
        Ok(picker.picked.take())
    }
}

/// The height of the part with the search box, or of the border if there is none.
fn header(look: &Look, names: &List) -> i32 {
    if !names.can_search {
        return 1;
    }
    look.scale(SEARCH)
}

/// Where the icon for searching starts.
fn icon_left(look: &Look) -> i32 {
    look.scale(AROUND + 8)
}

/// The room above and below the names.
fn edge(look: &Look) -> i32 {
    look.scale(EDGE)
}

/// Writes what an empty search box is for. Windows would do it in a grey that is hard to read on a dark background.
pub fn paint_cue(edit: HWND, cue: &str, look: &Look) {
    unsafe {
        if GetWindowTextLengthW(edit) > 0 {
            return;
        }
        let mut units: Vec<u16> = cue.encode_utf16().collect();
        let mut area = RECT::default();
        // Where typed text goes.
        SendMessageW(edit, EM_GETRECT, None, Some(LPARAM(&raw mut area as isize)));
        let _ = HideCaret(Some(edit));
        let dc = GetDC(Some(edit));
        let before = SelectObject(dc, look.font().into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(bgr(look.theme().muted) as u32));
        DrawTextW(dc, &mut units, &mut area, DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, before);
        ReleaseDC(Some(edit), dc);
        let _ = ShowCaret(Some(edit));
    }
}

/// Keeps a text box from flickering. In the look of Windows, it would clear and write itself anew whenever the mouse
/// comes or goes, to colour a frame that it doesn't have here.
pub fn keep_steady(edit: HWND) {
    let _ = unsafe { SetWindowTheme(edit, w!(""), w!("")) };
}

/// Tells screen readers what a control without a label is for.
pub fn name_window(window: HWND, name: &str) -> Result<()> {
    unsafe {
        let names: IAccPropServices = CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)?;
        let itself = CHILDID_SELF;
        names.SetHwndPropStr(window, OBJID_CLIENT.0 as u32, itself, PROPID_ACC_NAME, &HSTRING::from(name))
    }
}

/// The colour behind the names.
fn surface(look: &Look) -> u32 {
    if look.glossy.get() { look.gloss().flat() } else { look.theme().editor }
}

/// Under the field, or above it where there is no room below. And how many names can be seen at once.
unsafe fn place(around: RECT, look: &Look, names: &List) -> (RECT, i32) {
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(&around, MONITOR_DEFAULTTONEAREST), &mut monitor);
    }
    let (screen, gap) = (monitor.rcWork, look.scale(3));
    let field = around.right - around.left;
    let width = if names.can_search { look.scale(WIDTH).max(field) } else { field };
    // What is searched stays as high, however many names match.
    let rows = if names.can_search { ROWS } else { ROWS.min(names.names.len() as i32) };
    let (rest, row) = (header(look, names) + 2 * edge(look) + 1, look.scale(ROW));
    let (top, rows) = fit((around.top - gap, around.bottom + gap), (screen.top, screen.bottom), rest, row, rows);
    let left = around.left.min(screen.right - width).max(screen.left);
    (RECT { left, top, right: left + width, bottom: top + rest + rows * row }, rows)
}

/// The top of a list between the ends of the `screen`, and how many rows it has room for. It goes below the field if
/// all of it fits there, or else above, or else where there is more room. `rest` is its height without the rows.
fn fit((above, below): (i32, i32), screen: (i32, i32), rest: i32, row: i32, rows: i32) -> (i32, i32) {
    let height = rest + rows * row;
    if below + height <= screen.1 {
        return (below, rows);
    }
    if above - height >= screen.0 {
        return (above - height, rows);
    }
    let room = (above - screen.0).max(screen.1 - below);
    let rows = ((room - rest) / row).clamp(1, rows.max(1));
    let height = rest + rows * row;
    let top = if screen.1 - below >= above - screen.0 { below } else { above - height };
    (top.min(screen.1 - height).max(screen.0), rows)
}

impl Picker<'_> {
    unsafe fn run(&self, field: RECT) {
        unsafe {
            round(self.window);
            self.ask(self.edit, WM_SETFONT, self.look.font().0 as usize, 0);
            self.ask(self.list, LB_SETITEMHEIGHT, 0, self.look.scale(ROW) as isize);
            let this = std::ptr::from_ref(self) as usize;
            SetWindowLongPtrW(self.window, GWLP_USERDATA, this as isize);
            let _ = SetWindowSubclass(self.edit, Some(edit_procedure), 1, this);
            let _ = SetWindowSubclass(self.list, Some(list_procedure), 1, this);
            self.fill();
            let _ = ShowWindow(self.window, SW_SHOW);
            if self.names.can_search {
                // Not needed to use the list, so it opens without this too.
                let _ = self.name_search();
                let _ = SetFocus(Some(self.edit));
            } else {
                let _ = ShowWindow(self.edit, SW_HIDE);
                let _ = SetFocus(Some(self.list));
            }

            let mut message = MSG::default();
            while !self.done.get() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the outer loops see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                // A click on the field closes the list. It must not open it again as well.
                let on_field = PtInRect(&field, message.pt).as_bool();
                if self.done.get() && on_field && matches!(message.message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                    break;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            // Destroying the window makes it inactive, which must not reach `self` any more.
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
        }
    }

    fn ask(&self, window: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
        unsafe { SendMessageW(window, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    fn cue(&self) -> String {
        let Some((cue, _)) = self.names.typed else { return format!("Search {}", self.names.title) };
        cue.into()
    }

    /// Tells screen readers what the search box is for.
    fn name_search(&self) -> Result<()> {
        name_window(self.edit, &self.cue())
    }

    /// What is in the search box.
    fn typed(&self) -> String {
        unsafe {
            let mut units = vec![0u16; GetWindowTextLengthW(self.edit) as usize + 1];
            let len = GetWindowTextW(self.edit, &mut units) as usize;
            String::from_utf16_lossy(&units[..len]).trim().to_string()
        }
    }

    /// What a row says.
    fn name(&self, row: usize) -> String {
        if row != TYPED {
            return self.names.names[row].clone();
        }
        format!("{} “{}”", self.names.typed.map_or("", |(_, word)| word), self.typed())
    }

    /// Lists what matches the search.
    fn fill(&self) {
        let query = self.typed();
        let words = if self.names.words.is_empty() { &self.names.names } else { &self.names.words };
        let mut shown = search(words, &query);
        let is_name = |index: &usize| words[*index].split(' ').any(|word| word.eq_ignore_ascii_case(&query));
        if self.names.typed.is_some() && !query.is_empty() && !shown.iter().any(is_name) {
            shown.push(TYPED);
        }
        // Start at the current choice; while searching, at the best match.
        let current = if query.is_empty() {
            shown.iter().position(|index| Some(*index) == self.chosen).unwrap_or(0)
        } else {
            0
        };
        self.shown.replace(shown.clone());
        self.ask(self.list, WM_SETREDRAW, 0, 0);
        self.ask(self.list, LB_RESETCONTENT, 0, 0);
        for index in &shown {
            // Not drawn from this text, but screen readers read it.
            self.ask(self.list, LB_ADDSTRING, 0, HSTRING::from(self.name(*index)).as_ptr() as isize);
        }
        self.make_room();
        self.ask(self.list, LB_SETCURSEL, current, 0);
        self.ask(self.list, LB_SETTOPINDEX, current.saturating_sub(self.rows as usize / 2), 0);
        self.ask(self.list, WM_SETREDRAW, 1, 0);
        unsafe {
            // An empty list makes room for a message.
            let _ = ShowWindow(self.list, if shown.is_empty() { SW_HIDE } else { SW_SHOWNA });
            let _ = InvalidateRect(Some(self.list), None, true);
            let _ = InvalidateRect(Some(self.window), None, false);
            let _ = InvalidateRect(Some(self.edit), None, true);
        }
    }

    // ---- Scrolling

    fn scroll(&self) -> Scroll {
        let first = self.ask(self.list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
        Scroll { lines: self.shown.borrow().len(), first, page: self.rows as usize, rows: 0 }
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut client);
        }
        client
    }

    /// The room for the thin bar, beside the names.
    fn bar(&self) -> RECT {
        let (client, look) = (self.client(), self.look);
        RECT {
            left: client.right - 1 - look.scale(scroll_bar::ROOM),
            top: header(look, self.names) + edge(look),
            right: client.right - 1,
            bottom: client.bottom - 1 - edge(look),
        }
    }

    /// The names have the whole width if all of them can be seen.
    fn make_room(&self) {
        let bar = self.bar();
        let right = if self.scroll().moves() { bar.left } else { bar.right };
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(self.list, None, 0, 0, right - 1, bar.bottom - bar.top, flags);
        }
    }

    fn redraw_bar(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.window), Some(&self.bar()), false);
        }
    }

    fn scroll_to(&self, first: usize) {
        self.ask(self.list, LB_SETTOPINDEX, first, 0);
        self.redraw_bar();
    }

    fn turn_wheel(&self, wparam: WPARAM) {
        self.scroll_to(scroll_bar::turned(self.scroll(), &self.wheel, wparam));
    }

    /// Takes the thin bar at the mouse. Elsewhere, it comes to the mouse first.
    fn press_bar(&self, x: i32, y: i32) {
        let (bar, least) = (self.bar(), self.look.scale(LEAST));
        let height = bar.bottom - bar.top;
        let Some((at, long)) = self.scroll().thumb(height, least) else { return };
        if x < bar.left || y < bar.top || y >= bar.bottom {
            return;
        }
        if !(at..at + long).contains(&(y - bar.top)) {
            self.scroll_to(self.scroll().first_for_thumb(y - bar.top - long / 2, height, least));
        }
        self.drag.set(Some((y, self.scroll().first)));
        self.redraw_bar();
        unsafe { SetCapture(self.window) };
    }

    fn mouse_moved(&self, x: i32, y: i32) {
        let bar = self.bar();
        if let Some((from, first)) = self.drag.get() {
            let first = self.scroll().thumb_moved(first, y - from, bar.bottom - bar.top, self.look.scale(LEAST));
            return self.scroll_to(first);
        }
        self.set_hot(x >= bar.left && y >= bar.top && y < bar.bottom);
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.window,
            dwHoverTime: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut track);
        }
    }

    fn set_hot(&self, is_hot: bool) {
        if self.is_hot.replace(is_hot) != is_hot {
            self.redraw_bar();
        }
    }

    fn close(&self, picked: Option<Picked>) {
        if !self.done.replace(true) {
            self.picked.replace(picked);
            // Wakes the loop if this came from outside it.
            unsafe {
                let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn pick_current(&self) {
        let current = usize::try_from(self.ask(self.list, LB_GETCURSEL, 0, 0)).ok();
        if let Some(index) = current.and_then(|current| self.shown.borrow().get(current).copied()) {
            self.close(Some(if index == TYPED { Picked::Typed(self.typed()) } else { Picked::Item(index) }));
        }
    }

    fn move_by(&self, rows: isize) {
        let last = self.shown.borrow().len() as isize - 1;
        let current = self.ask(self.list, LB_GETCURSEL, 0, 0);
        self.ask(self.list, LB_SETCURSEL, (current + rows).clamp(0, last.max(0)) as usize, 0);
        self.redraw_bar();
    }

    /// Handles a key, in the search box or in a list without one. Returns true if it did.
    fn key(&self, key: VIRTUAL_KEY) -> bool {
        match key {
            VK_DOWN => self.move_by(1),
            VK_UP => self.move_by(-1),
            VK_NEXT => self.move_by((self.rows as isize - 1).max(1)),
            VK_PRIOR => self.move_by((1 - self.rows as isize).min(-1)),
            // F4 also opens the lists of a dialog.
            VK_RETURN | VK_F4 => self.pick_current(),
            VK_ESCAPE | VK_TAB => self.close(None),
            _ => return false,
        }
        true
    }

    /// Everything but the names and the text.
    fn draw_behind(&self, client: RECT) -> Canvas {
        let (look, theme) = (self.look, self.look.theme());
        let (header, pixel) = (header(look, self.names), look.scale(1).max(1));
        let top = RECT { bottom: header, ..client };
        let mut canvas = Canvas::new(client.right, client.bottom);
        canvas.fill(client, &[surface(look)]);
        let border = if look.glossy.get() {
            look.gloss().border
        } else {
            theme.border
        };
        if !self.names.can_search {
            // The names start at the border.
        } else {
            let gloss = look.gloss();
            canvas.fill(top, &[gloss.shades[0], if look.glossy.get() { surface(look) } else { gloss.shades[1] }]);
            canvas.fill(RECT { top: header - 2 * pixel, bottom: header - pixel, ..client }, &gloss.line[..1]);
            canvas.fill(RECT { top: header - pixel, ..top }, &gloss.line[1..]);
            let side = look.scale(AROUND);
            let area = RECT { left: side, top: side, right: client.right - side, bottom: header - side - pixel };
            look.draw_box(&mut canvas, area, Some(gloss.accent));
        }
        for edge in [
            RECT { bottom: 1, ..client },
            RECT { top: client.bottom - 1, ..client },
            RECT { right: 1, ..client },
            RECT { left: client.right - 1, ..client },
        ] {
            canvas.fill(edge, &[border]);
        }
        let bar = self.bar();
        if let Some((at, long)) = self.scroll().thumb(bar.bottom - bar.top, look.scale(LEAST)) {
            let is_hot = self.is_hot.get() || self.drag.get().is_some();
            let (wide, end) = (look.scale(scroll_bar::THUMB), bar.right - look.scale(EDGE) + 1);
            let room = RECT { left: end - wide, right: end, ..bar };
            scroll_bar::draw(&mut canvas, room, (at, long), wide, is_hot, theme);
        }
        canvas
    }

    unsafe fn paint(&self) {
        let (look, theme) = (self.look, self.look.theme());
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(self.window, &mut paint);
            let client = self.client();
            let under = header(look, self.names) - 1;
            self.draw_behind(client).show(dc);
            if !self.names.can_search {
                let _ = EndPaint(self.window, &paint);
                return;
            }

            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(bgr(theme.muted) as u32));
            let write = |text: &str, font: HFONT, mut area: RECT, align| {
                let mut units: Vec<u16> = text.encode_utf16().collect();
                let before = SelectObject(dc, font.into());
                DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                SelectObject(dc, before);
            };
            write(icons::FIND, look.icons, RECT { left: icon_left(look), bottom: under, ..client }, DT_LEFT);
            if self.shown.borrow().is_empty() {
                let row = RECT { top: under, bottom: under + look.scale(3 * ROW), ..client };
                write("Nothing found", look.font(), row, DT_CENTER);
            }
            let _ = EndPaint(self.window, &paint);
        }
    }

    fn draw_row(&self, item: &DRAWITEMSTRUCT) {
        let Some(index) = self.shown.borrow().get(item.itemID as usize).copied() else { return };
        let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let theme = self.look.theme();
        let gloss = self.look.gloss();
        let row = Row {
            fill: surface(self.look),
            glass: selected.then_some(gloss),
            text: if selected { gloss.on_glass } else { theme.text },
        };
        if self.names.fonts.is_empty() {
            return self.draw_plain_row(item, &self.name(index), self.names.icons.get(index).copied(), row);
        }
        // Nothing useful can be done if a row can't be drawn; the others still can.
        let _ = self.drawing.row(item, &self.name(index), self.names.fonts.get(index), self.names.sample, row);
    }
}

impl Picker<'_> {
    /// Writes a name as in the menus. Unlike DirectWrite, that also finds the letters of other languages where
    /// the font of Windows was replaced by one without them.
    fn draw_plain_row(&self, item: &DRAWITEMSTRUCT, name: &str, icon: Option<&str>, row: Row) {
        let (dc, area) = (item.hDC, item.rcItem);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[row.fill]);
        if let Some(gloss) = &row.glass {
            gloss.draw_behind(&mut canvas, whole, Behind::Chosen, self.look.dpi);
        }
        canvas.show_at(dc, area.left, area.top);
        let pad = self.look.scale(PAD);
        let mut words = RECT { left: area.left + pad, right: area.right - pad, ..area };
        let mut units: Vec<u16> = name.encode_utf16().collect();
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            let before = SelectObject(dc, self.look.small_icons.into());
            if let Some(icon) = icon {
                let theme = self.look.theme();
                let own = icons::colour(icon, theme.dark).filter(|_| self.look.coloured.get() && row.glass.is_none());
                SetTextColor(dc, COLORREF(bgr(own.unwrap_or(row.text)) as u32));
                let mut units: Vec<u16> = icon.encode_utf16().collect();
                DrawTextW(dc, &mut units, &mut words, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            if !self.names.icons.is_empty() {
                words.left += self.look.scale(ICON);
            }
            SelectObject(dc, self.look.font().into());
            SetTextColor(dc, COLORREF(bgr(row.text) as u32));
            DrawTextW(dc, &mut units, &mut words, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(dc, before);
        }
    }
}

impl Drawing {
    pub fn new(look: &Look) -> Result<Drawing> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            dwrite.GetSystemFontCollection(&mut fonts, false)?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: look.dpi as f32,
                dpiY: look.dpi as f32,
                ..Default::default()
            })?;
            let mut font = LOGFONTW::default();
            GetObjectW(look.font().into(), size_of::<LOGFONTW>() as i32, Some(&mut font as *mut _ as *mut _));
            let end = font.lfFaceName.iter().position(|unit| *unit == 0).unwrap_or(font.lfFaceName.len());
            let size = if font.lfHeight < 0 { -font.lfHeight as f32 * 96.0 / look.dpi as f32 } else { SAMPLE };
            let plain = (HSTRING::from_wide(&font.lfFaceName[..end]), size);
            Ok(Drawing { dwrite, fonts: fonts.ok_or_else(windows::core::Error::empty)?, target, plain })
        }
    }

    /// Whether a font has the letters to write `text`. Symbol fonts would show it as pictures.
    fn can_write(&self, family: &HSTRING, text: &str) -> Result<bool> {
        unsafe {
            let (mut index, mut found) = (0, windows::core::BOOL(0));
            self.fonts.FindFamilyName(family, &mut index, &mut found)?;
            if !found.as_bool() {
                return Ok(false);
            }
            let font = self.fonts.GetFontFamily(index)?.GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
            )?;
            if font.IsSymbolFont().as_bool() {
                return Ok(false);
            }
            for c in text.chars().filter(|c| !c.is_whitespace()) {
                if !font.HasCharacter(c as u32)?.as_bool() {
                    return Ok(false);
                }
            }
            Ok(true)
        }
    }

    /// A picture of a chosen row, as large as `area`.
    fn glass_row(&self, area: RECT, fill: u32, gloss: &Gloss, dpi: i32) -> Result<ID2D1Bitmap> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let all = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(all, &[fill]);
        gloss.draw_behind(&mut canvas, all, Behind::Chosen, dpi);
        let about = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: dpi as f32,
            dpiY: dpi as f32,
        };
        let size = D2D_SIZE_U { width: width as u32, height: height as u32 };
        unsafe { self.target.CreateBitmap(size, Some(canvas.pixels().as_ptr().cast()), size.width * 4, &about) }
    }

    /// Writes text in a font, on an area filled with a colour.
    pub fn sample(&self, dc: HDC, area: RECT, text: &str, font: &str, [fill, ink]: [u32; 2]) -> Result<()> {
        let units: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let format = self.format(&HSTRING::from(font), SAMPLE)?;
            self.target.BindDC(dc, &area)?;
            let brush = self.target.CreateSolidColorBrush(&colour(ink), None)?;
            let size = self.target.GetSize();
            let area = D2D_RECT_F { left: 0.0, top: 0.0, right: size.width, bottom: size.height };
            self.target.BeginDraw();
            self.target.Clear(Some(&colour(fill)));
            let (options, mode) = (D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            self.target.DrawText(&units, &format, &area, &brush, options, mode);
            self.target.EndDraw(None, None)
        }
    }

    fn format(&self, family: &HSTRING, size: f32) -> Result<IDWriteTextFormat> {
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                family, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL,
                size, w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // The same line for every font, because some claim far too much room above or below.
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, ROW as f32, ROW as f32 * 0.66)?;
            Ok(format)
        }
    }

    /// Writes a name, in its own font if it is one of those.
    fn row(&self, item: &DRAWITEMSTRUCT, name: &str, font: Option<&String>, sample: &str, row: Row) -> Result<()> {
        let writes = |text: &str| font.map(HSTRING::from).filter(|font| self.can_write(font, text).unwrap_or(false));
        let own = writes(name);
        let (family, size) = own.as_ref().map_or((&self.plain.0, self.plain.1), |own| (own, SAMPLE));
        unsafe {
            let name_format = self.format(family, size)?;
            let sample_format = match writes(sample) {
                Some(font) if !sample.is_empty() => {
                    let format = self.format(&font, SAMPLE)?;
                    format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
                    Some(format)
                }
                _ => None,
            };
            let units: Vec<u16> = name.encode_utf16().collect();
            let target = &self.target;
            target.BindDC(item.hDC, &item.rcItem)?;
            let brush = target.CreateSolidColorBrush(&colour(row.text), None)?;
            let size = target.GetSize();
            let area = D2D_RECT_F { left: PAD as f32, top: 0.0, right: size.width - PAD as f32, bottom: size.height };
            let options = D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
            let mut dpi = [0.0; 2];
            target.GetDpi(&mut dpi[0], &mut dpi[1]);
            let picture = |gloss: Gloss| self.glass_row(item.rcItem, row.fill, &gloss, dpi[0] as i32);
            let glass = row.glass.map(picture).transpose()?;
            target.BeginDraw();
            target.Clear(Some(&colour(row.fill)));
            if let Some(glass) = &glass {
                target.DrawBitmap(glass, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            }
            target.DrawText(&units, &name_format, &area, &brush, options, DWRITE_MEASURING_MODE_NATURAL);
            if let Some(format) = sample_format {
                let units: Vec<u16> = sample.encode_utf16().collect();
                target.DrawText(&units, &format, &area, &brush, options, DWRITE_MEASURING_MODE_NATURAL);
            }
            target.EndDraw(None, None)
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let picker = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Picker).as_ref();
        let Some(picker) = picker else { return DefWindowProcW(window, message, wparam, lparam) };
        let point = || (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_PAINT => picker.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            // Alt+F4 must not destroy the window while `run` still waits for it.
            WM_CLOSE => picker.close(None),
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => picker.close(None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => picker.press_bar(point().0, point().1),
            WM_MOUSEMOVE => picker.mouse_moved(point().0, point().1),
            WM_MOUSELEAVE => picker.set_hot(false),
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                picker.drag.set(None);
                picker.redraw_bar();
            }
            WM_MOUSEWHEEL => picker.turn_wheel(wparam),
            WM_CTLCOLORLISTBOX => return LRESULT(picker.surface.0 as isize),
            WM_CTLCOLOREDIT => {
                let dc = HDC(wparam.0 as _);
                SetTextColor(dc, COLORREF(bgr(picker.look.theme().text) as u32));
                SetBkColor(dc, COLORREF(bgr(picker.look.theme().editor) as u32));
                return LRESULT(picker.background.0 as isize);
            }
            WM_MEASUREITEM => {
                let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    menu::measure(item, picker.look);
                }
                return LRESULT(1);
            }
            WM_DRAWITEM => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    menu::draw(item, picker.look);
                } else {
                    picker.draw_row(item);
                }
                return LRESULT(1);
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) as i32 == EDIT && (wparam.0 >> 16) as u32 == EN_CHANGE => {
                picker.fill();
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

/// Lets the search box, which has the focus if there is one, also move through the list.
extern "system" fn edit_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, picker: usize,
) -> LRESULT {
    unsafe {
        let picker = &*(picker as *const Picker);
        match message {
            WM_KEYDOWN if picker.key(VIRTUAL_KEY(wparam.0 as u16)) => LRESULT(0),
            WM_PAINT => {
                let result = DefSubclassProc(edit, message, wparam, lparam);
                paint_cue(edit, &picker.cue(), picker.look);
                result
            }
            // Without this, Windows beeps for keys the box can't use.
            WM_CHAR if matches!(wparam.0, 9 | 13 | 27) => LRESULT(0),
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, picker.window, picker.look, lparam);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                picker.turn_wheel(wparam);
                LRESULT(0)
            }
            _ => DefSubclassProc(edit, message, wparam, lparam),
        }
    }
}

/// Selects what the mouse is over and picks it when clicked, without taking the focus. Without a search box, the
/// list has the focus.
extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, picker: usize,
) -> LRESULT {
    unsafe {
        let picker = &*(picker as *const Picker);
        let under_mouse = || {
            let found = picker.ask(list, LB_ITEMFROMPOINT, 0, lparam.0);
            (found >> 16 == 0).then_some((found & 0xFFFF) as usize)
        };
        let key = VIRTUAL_KEY(wparam.0 as u16);
        match message {
            WM_KEYDOWN if picker.key(key) => LRESULT(0),
            WM_SYSKEYDOWN if matches!(key, VK_UP | VK_DOWN) => {
                picker.pick_current();
                LRESULT(0)
            }
            // Windows goes to the first and last name, and to the next one with a typed letter.
            WM_KEYDOWN | WM_CHAR => {
                let result = DefSubclassProc(list, message, wparam, lparam);
                picker.redraw_bar();
                result
            }
            WM_MOUSEMOVE => {
                let at = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
                if wparam.0 & LEFT_IS_DOWN == 0 {
                    picker.came.set(None);
                } else if let Some(from) = picker.came.get() {
                    let far = picker.look.scale(4);
                    if (at.0 - from.0).abs() > far || (at.1 - from.1).abs() > far {
                        picker.pressed.set(true);
                    }
                } else {
                    picker.came.set(Some(at));
                }
                if picker.mouse.replace(lparam) != lparam
                    && let Some(row) = under_mouse()
                    && picker.ask(list, LB_GETCURSEL, 0, 0) != row as isize
                {
                    picker.ask(list, LB_SETCURSEL, row, 0);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                picker.turn_wheel(wparam);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                picker.pressed.set(true);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if picker.pressed.take()
                    && let Some(row) = under_mouse()
                {
                    picker.ask(list, LB_SETCURSEL, row, 0);
                    picker.pick_current();
                }
                LRESULT(0)
            }
            _ => DefSubclassProc(list, message, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_never_leaves_the_screen() {
        // A field from 531 to 576, with a gap around it, and rows of 48.
        let fit = |field: (i32, i32), rows| fit((field.0 - 4, field.1 + 4), (0, 1008), 79, 48, rows);
        assert_eq!(fit((100, 145), 11), (149, 11));
        assert_eq!(fit((900, 945), 11), (900 - 4 - 79 - 11 * 48, 11));
        // Neither side has room for all of it.
        assert_eq!(fit((531, 576), 11), (527 - 79 - 9 * 48, 9));
        assert_eq!(fit((431, 476), 11), (480, 9));
        for top in 0..1000 {
            let (at, rows) = fit((top, top + 45), 11);
            assert!(rows >= 1 && at >= 0 && at + 79 + rows * 48 <= 1008, "{top}: {at}, {rows}");
        }
    }

    #[test]
    fn a_list_on_a_tiny_screen_has_a_name() {
        let (top, rows) = fit((36, 90), (0, 120), 79, 48, 11);
        assert_eq!((top, rows), (0, 1));
    }
}
