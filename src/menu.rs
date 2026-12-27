//! Popup menus, drawn by us because Windows ignores the program's font and colours in its own.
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

use crate::canvas::{Canvas, Round};
use crate::icons;
use crate::theme::{Theme, bgr};

/// Sizes at 96 dots per inch.
const ITEM_HEIGHT: i32 = 28;
const SEPARATOR_HEIGHT: i32 = 9;
/// Room for the check mark on the left, and for the arrow on the right.
const SIDE: i32 = 32;
const GAP: i32 = 32;
/// Text sizes for the heading levels in the heading menu.
const HEADING_POINTS: [i32; 6] = [19, 16, 14, 12, 11, 10];

/// The colours of glossy menus. Several shades go from top to bottom.
struct Gloss {
    shades: [u32; 2],
    border: u32,
    /// The bright line along the top.
    shine: u32,
    /// The two lines of a separator.
    line: [u32; 2],
    /// Text of shortcuts, and of items that can't be chosen.
    muted: u32,
    faint: u32,
}

const GLOSS_DARK: Gloss = Gloss {
    shades: [0x434950, 0x2A2D32],
    border: 0x14161A,
    shine: 0x5C646E,
    line: [0x1D2023, 0x4E555E],
    muted: 0xB4BCC6,
    faint: 0x848D98,
};
const GLOSS_LIGHT: Gloss = Gloss {
    shades: [0xFFFFFF, 0xE0E4EA],
    border: 0x9DA5B0,
    shine: 0xFFFFFF,
    line: [0xBCC3CD, 0xFFFFFF],
    muted: 0x59636E,
    faint: 0x8F98A3,
};
/// The chosen item of a glossy menu: its shades and its border.
const CHOSEN: ([u32; 3], u32) = ([0x4A8CE0, 0x2F6FC8, 0x2560B4], 0x1A4A90);

/// What an item shows behind its text.
#[derive(Clone, Copy, PartialEq)]
enum Behind {
    Nothing,
    Chosen,
    Line,
}

impl Gloss {
    fn of(theme: &Theme) -> &'static Gloss {
        if theme.dark { &GLOSS_DARK } else { &GLOSS_LIGHT }
    }

    /// The part of a menu's surface that starts `above` pixels from the top. The menu is `whole` pixels high.
    fn surface(&self, width: i32, height: i32, above: i32, whole: i32) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        canvas.fill(RECT { left: 0, top: -above, right: width, bottom: whole - above }, &self.shades);
        canvas
    }

    fn draw_behind(&self, canvas: &mut Canvas, width: i32, height: i32, behind: Behind, dpi: i32) {
        let scale = |size: i32| (size * dpi / 96).max(1);
        let pixel = scale(1);
        match behind {
            Behind::Nothing => {}
            Behind::Chosen => {
                let area = RECT { left: scale(4), top: 0, right: width - scale(4), bottom: height };
                canvas.framed(area, Round::all(scale(5)), pixel, CHOSEN.1, &CHOSEN.0);
            }
            Behind::Line => {
                let (left, right, middle) = (scale(8), width - scale(8), height / 2);
                let mut area = RECT { left, top: middle - pixel, right, bottom: middle };
                canvas.fill(area, &self.line[..1]);
                (area.top, area.bottom) = (area.bottom, area.bottom + pixel);
                canvas.fill(area, &self.line[1..]);
            }
        }
    }
}

/// Where the items of a menu are on the screen, all together. `None` if it isn't shown.
unsafe fn items_area(menu: HMENU) -> Option<RECT> {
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
    shortcut: String,
    separator: bool,
    submenu: bool,
    /// Shows the label as a heading of this level looks; 0 for normal text.
    heading: usize,
}

pub struct Menu {
    handle: HMENU,
    // Boxed, so that the pointers given to Windows stay valid.
    #[allow(clippy::vec_box)]
    items: Vec<Box<Item>>,
}

pub struct Look {
    pub theme: &'static Theme,
    pub text: HFONT,
    pub icons: HFONT,
    pub small_icons: HFONT,
    pub dpi: i32,
    /// Whether menus have the glossy look of the toolbar.
    pub glossy: bool,
}

impl Look {
    pub fn scale(&self, size: i32) -> i32 {
        size * self.dpi / 96
    }

    /// The height of a line of text, in pixels.
    pub fn text_height(&self) -> i32 {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, self.text.into());
            let mut metrics = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
            metrics.tmHeight
        }
    }

    pub fn text_width(&self, text: &str) -> i32 {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, self.text.into());
            let _ = GetTextExtentPoint32W(dc, &units, &mut size);
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
        }
        size.cx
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
            return body(self.text);
        }
        unsafe {
            let mut font = LOGFONTW::default();
            GetObjectW(self.text.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut font).cast()));
            font.lfHeight = -HEADING_POINTS[item.heading - 1] * self.dpi / 72;
            font.lfWeight = FW_SEMIBOLD.0 as i32;
            let font = CreateFontIndirectW(&font);
            let result = body(font);
            let _ = DeleteObject(font.into());
            result
        }
    }
}

impl Menu {
    pub fn new() -> Result<Menu> {
        Ok(Menu { handle: unsafe { CreatePopupMenu()? }, items: Vec::new() })
    }

    /// `text` may hold a shortcut after a tab.
    pub fn item(&mut self, command: u16, text: &str, enabled: bool, checked: bool) {
        self.add(text, MFT_OWNERDRAW, command, enabled, checked, None);
    }

    /// An item that looks like the heading it makes.
    pub fn heading(&mut self, command: u16, text: &str, level: usize, checked: bool) {
        self.item(command, text, true, checked);
        if let Some(item) = self.items.last_mut() {
            item.heading = level;
        }
    }

    pub fn separator(&mut self) {
        self.add("", MFT_OWNERDRAW | MFT_SEPARATOR, 0, true, false, None);
    }

    /// Adds `menu` as a submenu, which then owns it.
    pub fn submenu(&mut self, text: &str, mut menu: Menu, enabled: bool) {
        self.items.append(&mut menu.items);
        self.add(text, MFT_OWNERDRAW, 0, enabled, false, Some(menu.handle));
        std::mem::forget(menu);
    }

    fn add(
        &mut self, text: &str, kind: MENU_ITEM_TYPE, command: u16, enabled: bool, checked: bool,
        submenu: Option<HMENU>,
    ) {
        let (label, shortcut) = text.split_once('\t').unwrap_or((text, ""));
        let item = Box::new(Item {
            label: label.to_string(),
            shortcut: shortcut.to_string(),
            separator: kind.contains(MFT_SEPARATOR),
            submenu: submenu.is_some(),
            heading: 0,
        });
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
    pub fn show(&self, owner: HWND, x: i32, y: i32, look: &Look) -> Option<u16> {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| unsafe { drop_old_shadow() });
        unsafe {
            let colour = if look.glossy { Gloss::of(look.theme).shades[1] } else { look.theme.bar };
            let background = CreateSolidBrush(COLORREF(bgr(colour) as u32));
            let info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
                hbrBack: background,
                ..Default::default()
            };
            let _ = SetMenuInfo(self.handle, &info);
            let chosen = TrackPopupMenu(self.handle, TPM_RETURNCMD | TPM_NOANIMATION, x, y, None, owner, None);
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
    menu.item(1, "Undo\tCtrl+Z", ask(EM_CANUNDO, 0, 0) != 0, false);
    menu.separator();
    menu.item(2, "Cut\tCtrl+X", selected, false);
    menu.item(3, "Copy\tCtrl+C", selected, false);
    menu.item(4, "Paste\tCtrl+V", can_paste, false);
    menu.item(5, "Delete\tDel", selected, false);
    menu.separator();
    menu.item(6, "Select all\tCtrl+A", len > 0, false);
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
    if item.separator {
        request.itemHeight = look.scale(SEPARATOR_HEIGHT) as u32;
        return;
    }
    let mut width = look.scale(2 * SIDE);
    let mut height = look.scale(ITEM_HEIGHT);
    unsafe {
        let dc = CreateCompatibleDC(None);
        let measure = |text: &str, font: HFONT| {
            let before = SelectObject(dc, font.into());
            let units: Vec<u16> = text.encode_utf16().collect();
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &units, &mut size);
            SelectObject(dc, before);
            size
        };
        let label = look.with_label_font(item, |font| measure(&item.label, font));
        width += label.cx + measure(&item.shortcut, look.text).cx;
        height = height.max(label.cy + look.scale(6));
        let _ = DeleteDC(dc);
        // Windows adds room for its own check mark, which isn't used. It is about this much, not exactly.
        width -= GetSystemMetrics(SM_CXMENUCHECK);
    }
    if !item.shortcut.is_empty() {
        width += look.scale(GAP);
    }
    request.itemWidth = width.max(0) as u32;
    request.itemHeight = height as u32;
}

/// Answers `WM_DRAWITEM`. The item must come from a `Menu` that is being shown.
pub unsafe fn draw(request: &DRAWITEMSTRUCT, look: &Look) {
    let item = unsafe { &*(request.itemData as *const Item) };
    let (dc, area, theme) = (request.hDC, request.rcItem, look.theme);
    let fill = |area: RECT, colour: u32| unsafe {
        let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
        FillRect(dc, &area, brush);
        let _ = DeleteObject(brush.into());
    };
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
    if look.glossy {
        let behind = match (item.separator, selected) {
            (true, _) => Behind::Line,
            (_, true) => Behind::Chosen,
            _ => Behind::Nothing,
        };
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let gloss = Gloss::of(theme);
        // For a menu, this is not a window but the menu.
        let whole = unsafe { items_area(HMENU(request.hwndItem.0)) }.map_or(height, |all| all.bottom - all.top);
        let mut canvas = gloss.surface(width, height, area.top, whole);
        gloss.draw_behind(&mut canvas, width, height, behind, look.dpi);
        canvas.show_at(dc, area.left, area.top);
    } else {
        fill(area, if selected { theme.hover } else { theme.bar });
    }
    if item.separator && !look.glossy {
        let top = (area.top + area.bottom) / 2;
        let pad = look.scale(8);
        let line = RECT { left: area.left + pad, top, right: area.right - pad, bottom: top + look.scale(1).max(1) };
        fill(line, theme.border);
    } else if !item.separator {
        unsafe { SetBkMode(dc, TRANSPARENT) };
        let side = look.scale(SIDE);
        let gloss = Gloss::of(theme);
        let (muted, faint) = if look.glossy { (gloss.muted, gloss.faint) } else { (theme.muted, theme.faint) };
        let (text, muted) = if grayed {
            (faint, faint)
        } else if selected && look.glossy {
            (0xFFFFFF, 0xFFFFFF)
        } else {
            (theme.text, muted)
        };
        let middle = RECT { left: area.left + side, right: area.right - side, ..area };
        look.with_label_font(item, |font| write(&item.label, font, text, middle, DT_LEFT));
        write(&item.shortcut, look.text, muted, middle, DT_RIGHT);
        if has(ODS_CHECKED) {
            write(icons::CHECK, look.icons, text, RECT { right: area.left + side, ..area }, DT_CENTER);
        }
        if item.submenu {
            write(icons::RIGHT, look.icons, muted, RECT { left: area.right - side, ..area }, DT_CENTER);
        }
    }
    unsafe { frame(WindowFromDC(dc), HMENU(request.hwndItem.0), look) };
    // Windows would draw its own arrow on top, in a colour that doesn't fit.
    unsafe { ExcludeClipRect(dc, area.left, area.top, area.right, area.bottom) };
}

/// Gives the menu's window rounded corners and a border that fits. With our own background,
/// Windows falls back to square corners and a light grey line.
unsafe fn frame(window: HWND, menu: HMENU, look: &Look) {
    if window.is_invalid() {
        return;
    }
    let theme = look.theme;
    let gloss = look.glossy.then(|| Gloss::of(theme));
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

    #[test]
    fn the_items_of_a_glossy_menu_join_into_one_surface() {
        for gloss in [&GLOSS_DARK, &GLOSS_LIGHT] {
            let whole = gloss.surface(4, 100, 0, 100);
            let item = gloss.surface(4, 28, 40, 100);
            assert_eq!([whole.at(0, 0), whole.at(0, 99)], gloss.shades);
            assert!((0..28).all(|y| item.at(2, y) == whole.at(2, 40 + y)));
        }
    }

    #[test]
    fn a_chosen_item_is_blue_with_round_corners() {
        let mut canvas = GLOSS_DARK.surface(200, 28, 0, 28);
        let before = canvas.at(4, 0);
        GLOSS_DARK.draw_behind(&mut canvas, 200, 28, Behind::Chosen, 96);
        assert_eq!([canvas.at(4, 0), canvas.at(100, 0)], [before, CHOSEN.1]);
        assert_eq!([canvas.at(100, 1), canvas.at(100, 26)], [CHOSEN.0[0], CHOSEN.0[2]]);
        assert_eq!(canvas.at(1, 14), GLOSS_DARK.surface(200, 28, 0, 28).at(1, 14));
    }

    #[test]
    fn a_separator_is_a_dark_and_a_bright_line() {
        let mut canvas = GLOSS_DARK.surface(200, 9, 0, 9);
        GLOSS_DARK.draw_behind(&mut canvas, 200, 9, Behind::Line, 96);
        assert_eq!([canvas.at(100, 3), canvas.at(100, 4)], GLOSS_DARK.line);
        assert_ne!(canvas.at(2, 3), GLOSS_DARK.line[0]);
    }
}
