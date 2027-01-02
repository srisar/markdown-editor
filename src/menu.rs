//! Popup menus, drawn by us because Windows ignores the program's font and colours in its own.
use std::cell::Cell;
use std::path::Path;

use mdcore::settings::{Accent, Design};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_CANUNDO, EM_GETSEL, EM_SETSEL, MEASUREITEMSTRUCT, ODS_CHECKED, ODS_FLAGS, ODS_GRAYED,
    ODS_SELECTED,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, Result, w};

use crate::canvas::Canvas;
use crate::commands::needs_text;
use crate::gloss::{self, Behind, EDGE, Field, Flat, Gloss};
use crate::icons;
use crate::theme::{Theme, bgr};

/// Sizes at 96 dots per inch.
const ITEM_HEIGHT: i32 = 28;
const SEPARATOR_HEIGHT: i32 = 9;
/// Room for check marks or icons on the left, and for the arrow on the right.
const SIDE: i32 = 32;
/// What is left of a line that only says something.
const NOTE_SIDE: i32 = 10;
/// Room for check marks beside icons.
const CHECKS: i32 = 26;
const GAP: i32 = 32;
/// Text sizes for the heading levels in the heading menu.
const HEADING_POINTS: [i32; 6] = [19, 16, 14, 12, 11, 10];
/// The size of the line below a label, in percent of the label, and what it can be wide.
const DETAIL_SIZE: i32 = 85;
const DETAIL_WIDTH: i32 = 440;

/// Where the items of a menu are on the screen, all together. `None` if it isn't shown.
pub unsafe fn items_area(menu: HMENU) -> Option<RECT> {
    let (mut first, mut last) = (RECT::default(), RECT::default());
    unsafe {
        let count = GetMenuItemCount(Some(menu));
        let found = count > 0
            && GetMenuItemRect(None, menu, 0, &mut first).is_ok()
            && GetMenuItemRect(None, menu, count as u32 - 1, &mut last).is_ok();
        found.then_some(RECT { bottom: last.bottom, ..first })
    }
}

/// What an item shows. Windows hands back a pointer to it when the item is measured or drawn.
struct Item {
    label: String,
    /// A smaller line below the label, or nothing.
    detail: String,
    shortcut: String,
    separator: bool,
    /// Whether it only says something. It is a separator with a text, so that nobody can choose it.
    is_note: bool,
    submenu: bool,
    /// Shows the label as a heading of this level looks; 0 for normal text.
    heading: usize,
    icon: Option<&'static str>,
    /// Whether there are check marks and icons in its menu, which then have a column of their own.
    columns: [bool; 2],
    /// Whether it is the first or the last of its menu. Those are higher, for the room at the edge.
    first: bool,
    last: bool,
}

impl Item {
    /// How far the check mark, the icon and the label are from the left, at 96 dots per inch.
    fn lefts(&self) -> [i32; 3] {
        match self.columns {
            [true, true] => [0, CHECKS, CHECKS + SIDE],
            _ => [0, 0, SIDE],
        }
    }

    /// How much room there is above and below the item, inside its area.
    fn edges(&self, look: &Look) -> [i32; 2] {
        [self.first, self.last].map(|is_there| if is_there { look.scale(EDGE) } else { 0 })
    }
}

pub struct Menu {
    handle: HMENU,
    // Boxed, so that the pointers given to Windows stay valid.
    #[allow(clippy::vec_box)]
    items: Vec<Box<Item>>,
    /// The places in `items` of those that aren't of a submenu.
    own: Vec<usize>,
    has_checks: bool,
    /// Whether no document is open, so that nothing can be done with one.
    pub is_textless: bool,
}

/// The room that `DrawTextW` needs for a text in one line. Only that function itself knows: `GetTextExtentPoint32W` says
/// a bit less for names such as `a.js`, which then have dots at their end.
pub fn text_size(dc: HDC, font: HFONT, text: &str) -> SIZE {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        return SIZE::default(); // `DrawTextW` crashes on empty text.
    }
    let mut area = RECT::default();
    unsafe {
        let before = SelectObject(dc, font.into());
        DrawTextW(dc, &mut units, &mut area, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, before);
    }
    SIZE { cx: area.right, cy: area.bottom }
}

#[derive(Clone)]
pub struct Look {
    pub shown: Cell<&'static Theme>,
    /// Another one can be chosen while the settings are open.
    pub text: Cell<HFONT>,
    pub icons: HFONT,
    pub small_icons: HFONT,
    pub dpi: i32,
    pub design: Cell<Design>,
    /// The colour of what is chosen or turned on.
    pub colour: Cell<Accent>,
    /// Whether icons have colours.
    pub coloured: Cell<bool>,
}

impl Look {
    pub fn theme(&self) -> &'static Theme {
        self.shown.get()
    }

    pub fn font(&self) -> HFONT {
        self.text.get()
    }

    /// Whether surfaces have shades.
    pub fn is_glossy(&self) -> bool {
        self.design.get() == Design::Glossy
    }

    pub fn gloss(&self) -> Gloss {
        self.gloss_in(self.colour.get())
    }

    /// The same with another colour.
    pub fn gloss_in(&self, colour: Accent) -> Gloss {
        Gloss::of(self.design.get(), self.theme(), colour)
    }

    /// Draws a box to write in. `frame` is the colour of its frame while the keyboard writes there.
    pub fn draw_box(&self, canvas: &mut Canvas, area: RECT, frame: Option<u32>) {
        let theme = self.theme();
        let room = (area.bottom - area.top - self.text_height()) / 2 - gloss::field_line(self.dpi);
        let field = Field {
            frame: frame.unwrap_or_else(|| gloss::field_border(theme)),
            has_glow: frame.is_some(),
            fill: &[theme.editor],
            shadow: self.scale(3).min(room),
        };
        self.gloss().draw_field(canvas, area, field, theme, self.dpi);
    }

    /// The same on a surface that has this colour.
    pub fn show_box(&self, dc: HDC, area: RECT, surface: u32, has_focus: bool) {
        let around = self.scale(gloss::GLOW);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let mut canvas = Canvas::new(width + 2 * around, height + 2 * around);
        canvas.fill(RECT { left: 0, top: 0, right: width + 2 * around, bottom: height + 2 * around }, &[surface]);
        let inner = RECT { left: around, top: around, right: around + width, bottom: around + height };
        self.draw_box(&mut canvas, inner, has_focus.then(|| self.accent()));
        canvas.show_at(dc, area.left - around, area.top - around);
    }

    pub fn flat(&self) -> Flat {
        Flat::new(self.theme(), self.colour.get())
    }

    /// The frame of what has the focus.
    pub fn accent(&self) -> u32 {
        self.gloss().accent
    }

    pub fn scale(&self, size: i32) -> i32 {
        size * self.dpi / 96
    }

    /// How thick an edge is that the mouse has and can drag. It has the colour of the accent.
    pub fn held_edge(&self) -> i32 {
        2 * self.scale(1).max(1)
    }

    /// The height of a line of text, in pixels.
    pub fn text_height(&self) -> i32 {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, self.font().into());
            let mut metrics = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
            metrics.tmHeight
        }
    }

    pub fn text_width(&self, text: &str) -> i32 {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let width = text_size(dc, self.font(), text).cx;
            let _ = DeleteDC(dc);
            width
        }
    }

    /// Fills a rounded box with a one pixel border.
    pub fn frame(&self, dc: HDC, area: RECT, fill: u32, border: u32) {
        unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(fill) as u32));
            let pen = CreatePen(PS_SOLID, self.scale(1).max(1), COLORREF(bgr(border) as u32));
            let (old_brush, old_pen) = (SelectObject(dc, brush.into()), SelectObject(dc, pen.into()));
            let round = self.scale(8);
            let _ = RoundRect(dc, area.left, area.top, area.right, area.bottom, round, round);
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(pen.into());
        }
    }

    /// Calls `body` with the font for a menu label.
    fn with_label_font<T>(&self, item: &Item, body: impl FnOnce(HFONT) -> T) -> T {
        if item.heading == 0 {
            return body(self.font());
        }
        let change = |font: &mut LOGFONTW| {
            font.lfHeight = -HEADING_POINTS[item.heading - 1] * self.dpi / 72;
            font.lfWeight = FW_SEMIBOLD.0 as i32;
        };
        self.with_other_font(change, body)
    }

    /// The same for the line below it.
    fn with_detail_font<T>(&self, body: impl FnOnce(HFONT) -> T) -> T {
        self.with_other_font(|font| font.lfHeight = font.lfHeight * DETAIL_SIZE / 100, body)
    }

    fn with_other_font<T>(&self, change: impl FnOnce(&mut LOGFONTW), body: impl FnOnce(HFONT) -> T) -> T {
        unsafe {
            let mut font = LOGFONTW::default();
            GetObjectW(self.font().into(), size_of::<LOGFONTW>() as i32, Some((&raw mut font).cast()));
            change(&mut font);
            let font = CreateFontIndirectW(&font);
            let result = body(font);
            let _ = DeleteObject(font.into());
            result
        }
    }
}

impl Menu {
    pub fn new() -> Result<Menu> {
        let (handle, items, own) = (unsafe { CreatePopupMenu()? }, Vec::new(), Vec::new());
        Ok(Menu { handle, items, own, has_checks: false, is_textless: false })
    }

    /// `text` may hold a shortcut after a tab.
    pub fn item(&mut self, command: u16, text: &str, enabled: bool, checked: bool) {
        let enabled = enabled && !(self.is_textless && needs_text(command));
        self.add(icons::of(command), text, MFT_OWNERDRAW, command, enabled, checked, None);
    }

    /// An item that looks like the heading it makes.
    pub fn heading(&mut self, command: u16, text: &str, level: usize, checked: bool) {
        self.item(command, text, true, checked);
        if let Some(item) = self.items.last_mut() {
            item.heading = level;
        }
    }

    /// A folder, with its name above the whole path.
    pub fn folder(&mut self, command: u16, path: &str, checked: bool) {
        let name = Path::new(path).file_name().map(|name| name.to_string_lossy());
        let Some(name) = name else { return self.item(command, path, true, checked) };
        // Both are for screen readers.
        self.item(command, &format!("{name}, {path}"), true, checked);
        if let Some(item) = self.items.last_mut() {
            (item.label, item.detail) = (name.into_owned(), path.to_string());
        }
    }

    pub fn separator(&mut self) {
        self.add(None, "", MFT_OWNERDRAW | MFT_SEPARATOR, 0, true, false, None);
    }

    /// A line with information about what the others are for.
    pub fn about(&mut self, text: &str) {
        self.add(None, text, MFT_OWNERDRAW | MFT_SEPARATOR, 0, true, false, None);
        if let Some(item) = self.items.last_mut() {
            item.is_note = true;
        }
    }

    /// Adds `menu` as a submenu, which then owns it.
    pub fn submenu(&mut self, icon: &'static str, text: &str, mut menu: Menu, enabled: bool) {
        menu.finish();
        self.items.append(&mut menu.items);
        self.add(Some(icon), text, MFT_OWNERDRAW, 0, enabled, false, Some(menu.handle));
        std::mem::forget(menu);
    }

    pub fn handle(&self) -> HMENU {
        self.handle
    }

    /// Tells the items what they need to know about the others.
    fn finish(&mut self) {
        let columns = [self.has_checks, self.own.iter().any(|index| self.items[*index].icon.is_some())];
        for index in &self.own {
            let item = &mut self.items[*index];
            item.columns = columns;
            item.first = Some(index) == self.own.first();
            item.last = Some(index) == self.own.last();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self, icon: Option<&'static str>, text: &str, kind: MENU_ITEM_TYPE, command: u16, enabled: bool,
        checked: bool, submenu: Option<HMENU>,
    ) {
        let (label, shortcut) = text.split_once('\t').unwrap_or((text, ""));
        let item = Box::new(Item {
            label: label.to_string(),
            detail: String::new(),
            shortcut: shortcut.to_string(),
            separator: kind.contains(MFT_SEPARATOR),
            is_note: false,
            submenu: submenu.is_some(),
            heading: 0,
            icon,
            columns: [false; 2],
            first: false,
            last: false,
        });
        self.own.push(self.items.len());
        self.has_checks |= checked;
        let mut state = MENU_ITEM_STATE(0);
        if !enabled {
            state |= MFS_DISABLED;
        }
        if checked {
            state |= MFS_CHECKED;
        }
        // Windows doesn't draw this text, but uses it for keyboard selection and screen readers.
        let name = HSTRING::from(label.replace('&', "&&"));
        let info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_DATA | MIIM_STRING | MIIM_SUBMENU,
            fType: kind,
            fState: state,
            wID: command as u32,
            hSubMenu: submenu.unwrap_or_default(),
            dwItemData: &raw const *item as usize,
            dwTypeData: PWSTR(name.as_ptr().cast_mut()),
            ..Default::default()
        };
        unsafe {
            let _ = InsertMenuItemW(self.handle, u32::MAX, true, &info);
        }
        self.items.push(item);
    }

    /// Shows the menu and returns the chosen command, if any.
    pub fn show(&mut self, owner: HWND, x: i32, y: i32, look: &Look) -> Option<u16> {
        self.track(owner, x, y, look, TPM_TOPALIGN)
    }

    /// The same, but the place is that of the bottom left corner.
    pub fn show_above(&mut self, owner: HWND, x: i32, y: i32, look: &Look) -> Option<u16> {
        self.track(owner, x, y, look, TPM_BOTTOMALIGN)
    }

    fn track(&mut self, owner: HWND, x: i32, y: i32, look: &Look, align: TRACK_POPUP_MENU_FLAGS) -> Option<u16> {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe { drop_old_shadow() });
        self.finish();
        unsafe {
            let colour = look.gloss().shades[1];
            let background = CreateSolidBrush(COLORREF(bgr(colour) as u32));
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
                hbrBack: background,
                ..Default::default()
            };
            let _ = SetMenuInfo(self.handle, &info);
            let chosen = TrackPopupMenu(self.handle, TPM_RETURNCMD | TPM_NOANIMATION | align, x, y, None, owner, None);
            let _ = DeleteObject(background.into());
            (chosen.0 != 0).then_some(chosen.0 as u16)
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.handle);
        }
    }
}

/// Shows the menu for a text box after a right click. `owner` has to pass `WM_MEASUREITEM` and
/// `WM_DRAWITEM` on to this module. `lparam` is the one of `WM_CONTEXTMENU`.
pub fn show_for_text_box(edit: HWND, owner: HWND, look: &Look, lparam: LPARAM) -> Result<()> {
    let ask = |message, wparam, lparam| unsafe {
        SendMessageW(edit, message, Some(WPARAM(wparam)), Some(LPARAM(lparam))).0
    };
    let (selection, len) = (ask(EM_GETSEL, 0, 0), ask(WM_GETTEXTLENGTH, 0, 0));
    let selected = selection & 0xFFFF != selection >> 16 & 0xFFFF;
    let can_paste = unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32) }.is_ok();
    let actions = [WM_UNDO, WM_CUT, WM_COPY, WM_PASTE, WM_CLEAR, EM_SETSEL];
    let mut menu = Menu::new()?;
    let item = |menu: &mut Menu, number, icon, text, enabled| {
        menu.add(Some(icon), text, MFT_OWNERDRAW, number, enabled, false, None);
    };
    item(&mut menu, 1, icons::UNDO, "Undo\tCtrl+Z", ask(EM_CANUNDO, 0, 0) != 0);
    menu.separator();
    item(&mut menu, 2, icons::CUT, "Cut\tCtrl+X", selected);
    item(&mut menu, 3, icons::COPY, "Copy\tCtrl+C", selected);
    item(&mut menu, 4, icons::PASTE, "Paste\tCtrl+V", can_paste);
    item(&mut menu, 5, icons::DELETE, "Delete\tDel", selected);
    menu.separator();
    item(&mut menu, 6, icons::SELECT_ALL, "Select all\tCtrl+A", len > 0);
    let point = clicked(lparam).unwrap_or_else(|| {
        // Opened with the keyboard: show it under the box.
        let mut area = RECT::default();
        unsafe {
            let _ = GetWindowRect(edit, &mut area);
        }
        POINT { x: area.left, y: area.bottom }
    });
    if let Some(command) = menu.show(owner, point.x, point.y, look) {
        // Only selecting everything looks at the last number.
        ask(actions[command as usize - 1], 0, -1);
    }
    Ok(())
}

/// Where `WM_CONTEXTMENU` says the mouse was, or `None` if it came from the keyboard.
pub fn clicked(lparam: LPARAM) -> Option<POINT> {
    (lparam.0 as i32 != -1).then(|| POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 })
}

/// Answers `WM_MEASUREITEM`. The item must come from a `Menu` that is being shown.
pub unsafe fn measure(request: &mut MEASUREITEMSTRUCT, look: &Look) {
    let item = unsafe { &*(request.itemData as *const Item) };
    let edges = item.edges(look).iter().sum::<i32>();
    if item.is_note {
        request.itemWidth = (look.text_width(&item.label) + look.scale(SIDE)) as u32;
        request.itemHeight = (look.scale(ITEM_HEIGHT) + edges) as u32;
        return;
    }
    if item.separator {
        request.itemHeight = look.scale(SEPARATOR_HEIGHT) as u32;
        return;
    }
    let mut width = look.scale(item.lefts()[2] + SIDE);
    let mut height = look.scale(ITEM_HEIGHT);
    unsafe {
        let dc = CreateCompatibleDC(None);
        let measure = |text: &str, font: HFONT| text_size(dc, font, text);
        let label = look.with_label_font(item, |font| measure(&item.label, font));
        width += label.cx + measure(&item.shortcut, look.font()).cx;
        height = height.max(label.cy + look.scale(6));
        if !item.detail.is_empty() {
            let detail = look.with_detail_font(|font| measure(&item.detail, font));
            width += (detail.cx.min(look.scale(DETAIL_WIDTH)) - label.cx).max(0);
            height = label.cy + detail.cy + look.scale(10);
        }
        let _ = DeleteDC(dc);
        // Windows adds room for its own check mark, which isn't used. It is about this much, not exactly.
        width -= GetSystemMetrics(SM_CXMENUCHECK);
    }
    if !item.shortcut.is_empty() {
        width += look.scale(GAP);
    }
    request.itemWidth = width.max(0) as u32;
    request.itemHeight = (height + edges) as u32;
}

/// Answers `WM_DRAWITEM`. The item must come from a `Menu` that is being shown.
pub unsafe fn draw(request: &DRAWITEMSTRUCT, look: &Look) {
    let item = unsafe { &*(request.itemData as *const Item) };
    let (dc, whole_area, theme, gloss) = (request.hDC, request.rcItem, look.theme(), look.gloss());
    let [above, below] = item.edges(look);
    let area = RECT { top: whole_area.top + above, bottom: whole_area.bottom - below, ..whole_area };
    let write = |text: &str, font: HFONT, colour: u32, mut area: RECT, align| unsafe {
        if text.is_empty() {
            return; // `DrawTextW` crashes on empty text.
        }
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let before = SelectObject(dc, font.into());
        SetTextColor(dc, COLORREF(bgr(colour) as u32));
        // The menu can be a little narrower than what was asked for, see `measure`. There is room on the right.
        DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
        SelectObject(dc, before);
    };
    let has = |state: ODS_FLAGS| request.itemState.0 & state.0 != 0;
    let grayed = has(ODS_GRAYED);
    let selected = has(ODS_SELECTED) && !grayed && !item.separator;
    let behind = match (item.separator && !item.is_note, selected) {
        (true, _) => Behind::Line,
        (_, true) => Behind::Chosen,
        _ => Behind::Nothing,
    };
    let (width, height) = (area.right - area.left, whole_area.bottom - whole_area.top);
    // For a menu, this is not a window but the menu.
    let whole = unsafe { items_area(HMENU(request.hwndItem.0)) }.map_or(height, |all| all.bottom - all.top);
    let mut canvas = gloss.surface(width, height, whole_area.top, whole);
    let inside = RECT { left: 0, top: above, right: width, bottom: height - below };
    gloss.draw_behind(&mut canvas, inside, behind, look.dpi);
    canvas.show_at(dc, area.left, whole_area.top);
    if item.is_note {
        unsafe { SetBkMode(dc, TRANSPARENT) };
        let place = RECT { left: area.left + look.scale(NOTE_SIDE), ..area };
        write(&item.label, look.font(), gloss.muted, place, DT_LEFT);
    } else if !item.separator {
        unsafe { SetBkMode(dc, TRANSPARENT) };
        let side = look.scale(SIDE);
        let (text, muted) = if grayed {
            (gloss.faint, gloss.faint)
        } else if selected {
            (gloss.on_glass, gloss.on_glass)
        } else {
            (theme.text, gloss.muted)
        };
        let [check, icon, label] = item.lefts().map(|left| area.left + look.scale(left));
        let middle = RECT { left: label, right: area.right - side, ..area };
        if item.detail.is_empty() {
            look.with_label_font(item, |font| write(&item.label, font, text, middle, DT_LEFT));
        } else {
            let (top, bottom) = (area.top + look.scale(5), area.bottom - look.scale(5));
            let name = RECT { top, bottom: top + look.text_height(), ..middle };
            write(&item.label, look.font(), text, name, DT_LEFT);
            // The menu can be a little narrower than what was asked for, but only long paths are to be cut.
            let path = RECT { top: name.bottom, bottom, right: middle.right + side / 2, ..middle };
            look.with_detail_font(|font| write(&item.detail, font, muted, path, DT_LEFT | DT_PATH_ELLIPSIS));
        }
        write(&item.shortcut, look.font(), muted, middle, DT_RIGHT);
        if has(ODS_CHECKED) {
            write(icons::CHECK, look.icons, text, RECT { left: check, right: if icon > check { icon } else { label }, ..area }, DT_CENTER);
        }
        if let Some(shown) = item.icon {
            let own = icons::colour(shown, theme.dark).filter(|_| look.coloured.get());
            let colour = if grayed || selected { text } else { own.unwrap_or(text) };
            write(shown, look.icons, colour, RECT { left: icon, right: label, ..area }, DT_CENTER);
        }
        if item.submenu {
            write(icons::RIGHT, look.icons, muted, RECT { left: area.right - side, ..area }, DT_CENTER);
        }
    }
    unsafe { frame(WindowFromDC(dc), HMENU(request.hwndItem.0), look) };
    // Windows would draw its own arrow on top, in a colour that doesn't fit.
    unsafe { ExcludeClipRect(dc, area.left, whole_area.top, area.right, whole_area.bottom) };
}

/// Gives the menu's window rounded corners and a border that fits. With our own background,
/// Windows falls back to square corners and a light grey line.
unsafe fn frame(window: HWND, menu: HMENU, look: &Look) {
    if window.is_invalid() {
        return;
    }
    let theme = look.theme();
    let gloss = look.is_glossy().then(|| look.gloss());
    let colour = |rgb: u32| COLORREF(bgr(rgb) as u32);
    unsafe {
        round(window);
        let border = colour(gloss.map_or(theme.border, |gloss| gloss.border));
        let size = size_of_val(&border) as u32;
        let rounded = DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, (&raw const border).cast(), size).is_ok();

        let mut area = RECT::default();
        let _ = GetWindowRect(window, &mut area);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let dc = GetWindowDC(Some(window));
        if let (Some(gloss), Some(items)) = (gloss, items_area(menu)) {
            // The items don't reach the edges of the window.
            let (top, whole) = (items.top - area.top, items.bottom - items.top);
            let below = top + whole;
            let sides = [(0, items.left - area.left), (items.right - area.left, area.right - items.right)];
            for (left, width) in sides {
                gloss.surface(width, whole, 0, whole).show_at(dc, left, top);
            }
            let mut canvas = Canvas::new(width, top);
            canvas.fill(RECT { left: 0, top: 0, right: width, bottom: top }, &gloss.shades[..1]);
            canvas.fill(RECT { left: 0, top: 0, right: width, bottom: look.scale(1).max(1) }, &[gloss.shine]);
            canvas.show(dc);
            let mut canvas = Canvas::new(width, height - below);
            canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height - below }, &gloss.shades[1..]);
            canvas.show_at(dc, 0, below);
        }
        let area = RECT { left: 0, top: 0, right: width, bottom: height };
        let brush = CreateSolidBrush(if rounded { colour(theme.bar) } else { border });
        if !rounded || gloss.is_none() {
            FrameRect(dc, &area, brush);
        }
        ReleaseDC(Some(window), dc);
        let _ = DeleteObject(brush.into());
    }
}

/// Rounds a window's corners. Returns false on Windows 10, which can't.
pub unsafe fn round(window: HWND) -> bool {
    let corners = DWMWCP_ROUNDSMALL;
    let size = size_of_val(&corners) as u32;
    unsafe {
        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), size).is_ok()
    }
}

/// Rounded windows get a soft shadow, so this turns off the hard one that menus also have.
/// It is a setting of the menu window class in this process, reached through a hidden window.
unsafe fn drop_old_shadow() {
    unsafe {
        let Ok(window) =
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("#32768"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None)
        else {
            return;
        };
        if round(window) {
            let style = GetClassLongPtrW(window, GCL_STYLE);
            SetClassLongPtrW(window, GCL_STYLE, (style & !(CS_DROPSHADOW.0 as usize)) as isize);
        }
        let _ = DestroyWindow(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is as wide as `text_width` says must not get dots at its end.
    #[test]
    fn a_text_fits_into_its_own_width() {
        let words = ["eslint.config", "profile", "Waffle", "AVATAR", "To", "fjord", "a", "index.test", "Type_Of", "x-y"];
        let ends = ["js", "ts", "tsx", "json", "py", "rs", "md", "jpg", "f", "T"];
        let mut cut = Vec::new();
        for dpi in [96, 120, 144, 168, 192] {
            let text = unsafe {
                CreateFontW(
                    -12 * dpi / 96, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, Default::default(), Default::default(),
                    CLEARTYPE_QUALITY, 0, w!("Segoe UI"),
                )
            };
            let (none, theme) = (HFONT::default(), &crate::theme::DARK);
            let (shown, colour) = (Cell::new(theme), Cell::new(Accent::Blue));
            let (design, coloured) = (Cell::new(Design::Matte), Cell::new(false));
            let text = Cell::new(text);
            let look = Look { shown, colour, text, icons: none, small_icons: none, dpi, design, coloured };
            for name in words.iter().flat_map(|word| ends.map(|end| format!("{word}.{end}"))) {
                let mut units: Vec<u16> = name.encode_utf16().collect();
                let long = units.len();
                // Room for the dots that would be written.
                units.extend([0; 5]);
                unsafe {
                    let dc = CreateCompatibleDC(None);
                    let before = SelectObject(dc, look.font().into());
                    let mut area = RECT { left: 0, top: 0, right: look.text_width(&name), bottom: 100 };
                    let format = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_MODIFYSTRING;
                    let units_ = std::slice::from_raw_parts_mut(units.as_mut_ptr(), long);
                    DrawTextW(dc, units_, &mut area, format);
                    SelectObject(dc, before);
                    let _ = DeleteDC(dc);
                }
                if String::from_utf16_lossy(&units[..long]) != name {
                    cut.push((dpi, name));
                }
            }
            unsafe {
                let _ = DeleteObject(look.font().into());
            }
        }
        assert!(cut.is_empty(), "{} are cut off: {cut:?}", cut.len());

        let dc = unsafe { CreateCompatibleDC(None) };
        let width = |text: &str| text_size(dc, HFONT::default(), text).cx;
        assert!(width("a  ") > width("a") && width("&a") > width("a"));
        assert_eq!(width(""), 0);
        unsafe {
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn the_ends_of_a_menu_have_room_at_the_edge() {
        let mut inner = Menu::new().unwrap();
        inner.item(1, "a", true, false);
        let mut menu = Menu::new().unwrap();
        menu.item(2, "b", true, false);
        menu.submenu(icons::HEADING, "c", inner, true);
        menu.item(3, "d", true, false);
        menu.finish();
        let none = HFONT::default();
        let theme = &crate::theme::DARK;
        let colour = Cell::new(Accent::Blue);
        let shown = Cell::new(theme);
        let (design, coloured) = (Cell::new(Design::Glossy), Cell::new(true));
        let text = Cell::new(none);
        let look = Look { shown, colour, text, icons: none, small_icons: none, dpi: 96, design, coloured };
        let heights = || -> Vec<(&str, u32)> {
            menu.items.iter().map(|item| (item.label.as_str(), size(item, &look)[1])).collect()
        };
        assert_eq!(heights(), [("b", 32), ("a", 36), ("c", 28), ("d", 32)]);
        look.design.set(Design::Matte);
        assert_eq!(heights(), [("b", 32), ("a", 36), ("c", 28), ("d", 32)]);
    }

    fn size(item: &Item, look: &Look) -> [u32; 2] {
        let data = std::ptr::from_ref(item) as usize;
        let mut request = MEASUREITEMSTRUCT { itemData: data, ..Default::default() };
        unsafe { measure(&mut request, look) };
        [request.itemWidth, request.itemHeight]
    }

    #[test]
    fn folders_have_their_name_above_the_path() {
        let mut menu = Menu::new().unwrap();
        let long = format!(r"D:\{}\end", "long name\\".repeat(60));
        for path in ["D:\\", r"D:\work & more\app", r"\\server\share", &long] {
            menu.folder(1, path, false);
        }
        let shown: Vec<_> = menu.items.iter().map(|item| (item.label.as_str(), item.detail.as_str())).collect();
        let share = r"\\server\share";
        assert_eq!(shown[..3], [("D:\\", ""), ("app", r"D:\work & more\app"), (share, "")]);
        assert_eq!(shown[3], ("end", long.as_str()));

        let none = HFONT::default();
        let (shown, colour) = (Cell::new(&crate::theme::DARK), Cell::new(Accent::Blue));
        let (design, coloured) = (Cell::new(Design::Glossy), Cell::new(true));
        let text = Cell::new(none);
        let look = Look { shown, colour, text, icons: none, small_icons: none, dpi: 96, design, coloured };
        let [drive, app, _, long] = [0, 1, 2, 3].map(|index| size(&menu.items[index], &look));
        assert!(app[1] >= drive[1] + 10, "{app:?} {drive:?}");
        // Not as wide as the screen.
        assert!(long[0] > app[0] && long[0] < 600, "{long:?}");
    }

    #[test]
    fn check_marks_and_icons_have_their_own_columns() {
        let lefts = |command, checked| {
            let mut menu = Menu::new().unwrap();
            menu.item(command, "a", true, checked);
            menu.finish();
            menu.items[0].lefts()
        };
        assert_eq!(lefts(1, true), [0, 0, 32]);
        assert_eq!(lefts(crate::commands::SAVE, false), [0, 0, 32]);
        assert_eq!(lefts(crate::commands::WRAP, true), [0, 26, 58]);
    }
}
