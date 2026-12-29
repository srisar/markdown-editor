//! The row of tabs above the text.
use mdcore::tabs::{self, Row, Sizes};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;

use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::tip::Tip;

/// Sizes at 96 dots per inch.
pub(super) const HEIGHT: i32 = 33;
/// Above the tabs.
const TOP: i32 = 4;
const MARGIN: i32 = 6;
const BUTTON: i32 = 30;
const LEAST: i32 = 108;
const MOST: i32 = 240;
/// Before the name, where the dot is, and after it, where the button for closing is.
const BEFORE: i32 = 18;
const AFTER: i32 = 30;
/// The size of the button for closing.
const CROSS: i32 = 18;
const ROUND: i32 = 6;
/// How much lower a tab under the mouse is than the one in use.
const LOWER: i32 = 2;
/// The mouse has to move this far to take a tab along.
const DRAG: i32 = 4;
/// `MK_LBUTTON`: the left button is down.
const MK_LEFT: usize = 1;

/// What can be clicked.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Tab(usize),
    Close(usize),
    Add,
    List,
}

/// A tab that follows the mouse.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the mouse went down, and how far from the left of the tab that was.
    from: i32,
    grip: i32,
    x: i32,
    is_moving: bool,
}

/// The colours of the row. Several shades go from top to bottom.
struct Skin {
    back: [u32; 2],
    line: u32,
    /// The tab in use, which joins the text below it.
    tab: [u32; 2],
    border: u32,
    /// How much a button under the mouse differs from the row.
    hover: (u32, u32),
}

const GROUPS_DARK: Skin =
    Skin { back: [0x24272B; 2], line: 0x15171A, tab: [0x1C1E21; 2], border: 0x3A3F46, hover: (0xFFFFFF, 18) };
const GROUPS_LIGHT: Skin =
    Skin { back: [0xE3E9F1; 2], line: 0xB9C4D2, tab: [0xFFFFFF; 2], border: 0xB9C4D2, hover: (0xFFFFFF, 130) };
const GLOSSY_DARK: Skin = Skin {
    back: [0x202327, 0x2B2F34],
    line: 0x141618,
    tab: [0x434950, 0x1C1E21],
    border: 0x14161A,
    hover: (0xFFFFFF, 18),
};
const GLOSSY_LIGHT: Skin = Skin {
    back: [0xC9CED6, 0xDDE1E7],
    line: 0xA9B0BA,
    tab: [0xF1F3F6, 0xFFFFFF],
    border: 0x9DA5B0,
    hover: (0xFFFFFF, 110),
};

pub(super) struct TabBar {
    pub hwnd: HWND,
    tip: Tip,
    scroll: Cell<i32>,
    hot: Cell<Option<Part>>,
    pressed: Cell<Option<Part>>,
    drag: Cell<Option<Drag>>,
    /// The part of a turn of the wheel that wasn't enough to scroll yet.
    wheel: Cell<i32>,
}

impl TabBar {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<TabBar> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykTabs"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("StrykTabs"), w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            Ok(TabBar {
                hwnd,
                tip: Tip::new(hwnd),
                scroll: Cell::new(0),
                hot: Cell::new(None),
                pressed: Cell::new(None),
                drag: Cell::new(None),
                wheel: Cell::new(0),
            })
        }
    }

    pub fn set_look(&self, look: &menu::Look) {
        self.tip.set_look(look);
        self.redraw();
    }

    pub fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn scroll(&self) -> i32 {
        self.scroll.get()
    }

    pub fn scroll_to(&self, scroll: i32) {
        self.scroll.set(scroll);
    }

    /// The mouse doesn't take the tab along any more.
    pub fn end_drag(&self) {
        self.drag.set(None);
    }

    pub fn size(&self) -> (i32, i32) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        (client.right, client.bottom)
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.tab_bar.hwnd == hwnd)
        .and_then(|app| app.tab_bar_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

impl App {
    /// How high the row is, or 0 without one. A single file only has a tab beside the explorer, and on the start page
    /// there is nothing to show in it.
    pub(super) fn tab_bar_height(&self) -> i32 {
        let has_row = self.tabs.borrow().len() > 1 || self.explorer_width() > 0;
        if has_row && !self.shows_guide() && !self.is_blank() { self.scale(HEIGHT) } else { 0 }
    }

    /// Something about the tabs is different. Shows the one in use.
    pub(super) fn tabs_changed(&self) {
        self.show_or_hide_row();
        self.show_tab();
    }

    /// The row stays where it is, so that several can be closed one after the other.
    pub(super) fn tab_closed(&self) {
        self.show_or_hide_row();
        self.place_row(None);
    }

    fn show_or_hide_row(&self) {
        if (self.tab_bar_height() > 0) != unsafe { IsWindowVisible(self.tab_bar.hwnd) }.as_bool() {
            self.arrange();
        }
    }

    /// Scrolls the row so that the tab in use is in sight.
    pub(super) fn show_tab(&self) {
        self.place_row(Some(self.tab.get()));
    }

    /// Scrolls the row so that it isn't further than it can be, and that the tab at `shown` is in sight.
    pub(super) fn place_row(&self, shown: Option<usize>) {
        let bar = &self.tab_bar;
        bar.scroll.set(self.tab_row(shown).scroll);
        bar.redraw();
        if bar.hot.get().is_some() {
            // Another one can be below the mouse now.
            let mut at = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut at);
                let _ = ScreenToClient(bar.hwnd, &mut at);
            }
            self.set_hot_tab(None);
            self.set_hot_tab(self.tab_part_at(at.x, at.y));
        }
    }

    fn tab_row(&self, shown: Option<usize>) -> Row {
        let look = self.menu_look();
        // Drawn letters can reach a bit further than their measured width.
        let around = look.scale(BEFORE) + look.scale(AFTER) + look.scale(3);
        let wanted: Vec<_> = self.tab_names().iter().map(|name| look.text_width(name) + around).collect();
        let sizes = Sizes {
            margin: look.scale(MARGIN),
            button: look.scale(BUTTON),
            least: look.scale(LEAST),
            most: look.scale(MOST),
        };
        tabs::lay_out(&wanted, self.tab_bar.size().0, &sizes, self.tab_bar.scroll.get(), shown)
    }

    /// The button for closing in a tab.
    fn cross(&self, tab: &std::ops::Range<i32>) -> RECT {
        let (size, height) = (self.scale(CROSS), self.tab_bar.size().1);
        let (right, top) = (tab.end - self.scale(6), (height + self.scale(TOP) - size) / 2);
        RECT { left: right - size, top, right, bottom: top + size }
    }

    fn tab_part_at(&self, x: i32, y: i32) -> Option<Part> {
        let row = self.tab_row(None);
        if !(0..self.tab_bar.size().1).contains(&y) {
            return None;
        }
        if row.add.contains(&x) {
            return Some(Part::Add);
        }
        if row.list.as_ref().is_some_and(|list| list.contains(&x)) {
            return Some(Part::List);
        }
        let tab = row.tab_at(x)?;
        let cross = self.cross(&row.tabs[tab]);
        let is_cross = (cross.left..cross.right).contains(&x) && (cross.top..cross.bottom).contains(&y);
        Some(if is_cross { Part::Close(tab) } else { Part::Tab(tab) })
    }

    fn tab_bar_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        let bar = &self.tab_bar;
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => self.paint_tabs(),
            WM_MOUSEMOVE => {
                if bar.drag.get().is_some() {
                    // Capturing the mouse reports where it is, also when no button is down.
                    if wparam.0 & MK_LEFT != 0 {
                        self.drag_tab(x);
                    }
                } else {
                    self.set_hot_tab(self.tab_part_at(x, y));
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: bar.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut track);
                    }
                }
            }
            WM_MOUSELEAVE => self.set_hot_tab(None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let part = self.tab_part_at(x, y);
                bar.pressed.set(part);
                unsafe {
                    SetCapture(bar.hwnd);
                }
                if let Some(Part::Tab(tab)) = part
                    && self.go_to_tab(tab)
                    // A message can have taken the mouse away.
                    && unsafe { GetCapture() } == bar.hwnd
                {
                    // Showing it can have scrolled the row.
                    let left = self.tab_row(None).tabs[tab].start;
                    bar.drag.set(Some(Drag { from: x, grip: x - left, x, is_moving: false }));
                }
                bar.redraw();
            }
            WM_MBUTTONDOWN => bar.pressed.set(self.tab_part_at(x, y)),
            WM_LBUTTONUP => {
                let pressed = bar.pressed.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                if pressed.is_some() && pressed == self.tab_part_at(x, y) {
                    match pressed {
                        Some(Part::Close(tab)) => self.close_tab(tab),
                        Some(Part::Add) => self.command(cmd::NEW),
                        Some(Part::List) => self.list_tabs(),
                        _ => {}
                    }
                }
            }
            WM_MBUTTONUP => {
                if let (Some(Part::Tab(from) | Part::Close(from)), Some(Part::Tab(tab) | Part::Close(tab))) =
                    (bar.pressed.take(), self.tab_part_at(x, y))
                    && from == tab
                {
                    self.close_tab(tab);
                }
            }
            WM_CAPTURECHANGED => {
                bar.pressed.set(None);
                bar.drag.set(None);
                bar.redraw();
            }
            WM_RBUTTONUP => {
                if let Some(Part::Tab(tab) | Part::Close(tab)) = self.tab_part_at(x, y) {
                    self.show_tab_menu(tab, x, y);
                }
            }
            WM_MOUSEWHEEL => {
                let turned = bar.wheel.get() + (wparam.0 >> 16) as i16 as i32;
                let steps = turned / 40;
                bar.wheel.set(turned - steps * 40);
                bar.scroll.set(bar.scroll.get() - steps * self.scale(LEAST) / 3);
                self.place_row(None);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn set_hot_tab(&self, part: Option<Part>) {
        let bar = &self.tab_bar;
        if bar.hot.replace(part) == part {
            return;
        }
        bar.redraw();
        let (row, height) = (self.tab_row(None), bar.size().1);
        let whole = |part: &std::ops::Range<i32>| RECT { left: part.start, top: 0, right: part.end, bottom: height };
        match part {
            Some(Part::Tab(tab)) => match self.path_of(tab) {
                Some(path) => bar.tip.show(tab, whole(&row.tabs[tab]), &path.to_string_lossy()),
                None => bar.tip.hide(),
            },
            Some(Part::Close(tab)) => bar.tip.show(tab, self.cross(&row.tabs[tab]), "Close  Ctrl+W"),
            Some(Part::Add) => bar.tip.show(0, whole(&row.add), "New  Ctrl+N"),
            Some(Part::List) => bar.tip.show(0, whole(&row.list.unwrap_or_default()), "All tabs"),
            None => bar.tip.hide(),
        }
    }

    /// The tab in use follows the mouse, and changes places with those that it passes.
    fn drag_tab(&self, x: i32) {
        let bar = &self.tab_bar;
        let Some(mut drag) = bar.drag.get() else { return };
        drag.x = x;
        drag.is_moving |= (x - drag.from).abs() >= self.scale(DRAG);
        bar.drag.set(Some(drag));
        if !drag.is_moving {
            return;
        }
        self.set_hot_tab(None);
        let (row, tab) = (self.tab_row(None), self.tab.get());
        let widths: Vec<_> = row.tabs.iter().map(|tab| tab.end - tab.start).collect();
        // Just far enough beyond the ends of the row to pass the next one there, which then comes into sight.
        let (first, last) = (row.room.start - widths[tab] - 1, row.room.end + 2);
        let middle = (x - drag.grip).clamp(first, last) + widths[tab] / 2;
        let to = tabs::dropped_at(&widths, tab, middle - row.tabs[0].start);
        if to != tab {
            self.move_tab(tab, to);
            self.show_tab();
        }
        bar.redraw();
    }

    fn list_tabs(&self) {
        let Ok(mut menu) = Menu::new() else { return };
        for (index, name) in self.tab_names().iter().enumerate() {
            menu.item(cmd::TAB + index as u16, name, true, index == self.tab.get());
        }
        let area = self.tab_row(None).list.unwrap_or_default();
        if let Some(command) = self.show_menu_here(&mut menu, area.start, self.tab_bar.size().1) {
            self.go_to_tab((command - cmd::TAB) as usize);
        }
    }

    fn show_tab_menu(&self, tab: usize, x: i32, y: i32) {
        let Ok(mut menu) = Menu::new() else { return };
        let path = self.path_of(tab);
        menu.item(cmd::TAB_CLOSE, "Close\tCtrl+W", true, false);
        menu.item(cmd::TAB_CLOSE_OTHERS, "Close the others", true, false);
        menu.item(cmd::TAB_CLOSE_ALL, "Close all", true, false);
        menu.separator();
        menu.item(cmd::TAB_COPY_PATH, "Copy path", path.is_some(), false);
        menu.item(cmd::TAB_FOLDER, "Show in folder", path.as_deref().is_some_and(Path::exists), false);
        match (self.show_menu_here(&mut menu, x, y), path) {
            (Some(cmd::TAB_CLOSE), _) => self.close_tab(tab),
            (Some(cmd::TAB_CLOSE_OTHERS), _) => self.close_tabs(Some(tab)),
            (Some(cmd::TAB_CLOSE_ALL), _) => self.close_tabs(None),
            (Some(cmd::TAB_COPY_PATH), Some(path)) => clipboard::copy(self.hwnd, &path.to_string_lossy()),
            (Some(cmd::TAB_FOLDER), Some(path)) => {
                if let Err(error) = show_in_folder(&path) {
                    self.notify(&format!("Can't show the folder: {error}"));
                }
            }
            _ => {}
        }
    }

    fn show_menu_here(&self, menu: &mut Menu, x: i32, y: i32) -> Option<u16> {
        let mut at = POINT { x, y };
        unsafe {
            let _ = ClientToScreen(self.tab_bar.hwnd, &mut at);
        }
        let chosen = menu.show(self.hwnd, at.x, at.y, &self.menu_look());
        self.set_hot_tab(None);
        chosen
    }

    fn paint_tabs(&self) {
        let (bar, look) = (&self.tab_bar, self.menu_look());
        let (width, height) = bar.size();
        let (row, names, active) = (self.tab_row(None), self.tab_names(), self.tab.get());
        let theme = look.theme();
        let skin = match (look.glossy.get(), theme.dark) {
            (true, true) => &GLOSSY_DARK,
            (true, false) => &GLOSSY_LIGHT,
            (false, true) => &GROUPS_DARK,
            (false, false) => &GROUPS_LIGHT,
        };
        let pixel = look.scale(1).max(1);
        let top = look.scale(TOP);
        let area = |part: &std::ops::Range<i32>| RECT { left: part.start, top, right: part.end, bottom: height };

        let mut canvas = Canvas::new(width, height);
        canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &skin.back);
        canvas.fill(RECT { left: 0, top: height - pixel, right: width, bottom: height }, &[skin.line]);
        let mut places = row.tabs.clone();
        if let Some(drag) = bar.drag.get().filter(|drag| drag.is_moving) {
            let size = places[active].end - places[active].start;
            let left = (drag.x - drag.grip).min(row.room.end - size).max(row.room.start);
            places[active] = left..left + size;
        }
        let hot = bar.hot.get();
        let hot_tab = match hot {
            Some(Part::Tab(tab) | Part::Close(tab)) if tab != active => Some(tab),
            _ => None,
        };
        for (index, place) in places.iter().enumerate().filter(|(index, _)| *index != active) {
            let is_beside = |tab: usize| tab == index || tab == index + 1;
            if !is_beside(active) && !hot_tab.is_some_and(is_beside) && index + 1 < places.len() {
                let (middle, half) = ((height + look.scale(TOP)) / 2, look.scale(8));
                canvas.fill(
                    RECT { left: place.end - pixel, top: middle - half, right: place.end, bottom: middle + half },
                    &[mix(skin.back[1], theme.faint, 128)],
                );
            }
        }
        if let Some(place) = hot_tab.and_then(|tab| places.get(tab)) {
            draw_tab(&mut canvas, area(place), skin, false, |size| look.scale(size));
        }
        let modified: Vec<_> = (0..names.len()).map(|tab| self.is_tab_modified(tab)).collect();
        let dot = |canvas: &mut Canvas, index: usize| {
            let (size, middle) = (look.scale(7), (height + look.scale(TOP)) / 2);
            let left = places[index].start + (look.scale(BEFORE) - size) / 2 + pixel;
            let area = RECT { left, top: middle - size / 2, right: left + size, bottom: middle - size / 2 + size };
            canvas.shape(area, Round::all(size), &[dot_colour(look.accent(), theme)], 256);
        };
        for index in (0..names.len()).filter(|index| *index != active && modified[*index]) {
            dot(&mut canvas, index);
        }
        let shown = area(&places[active]);
        draw_tab(&mut canvas, shown, skin, true, |size| look.scale(size));
        if modified[active] {
            dot(&mut canvas, active);
        }
        for (index, place) in places.iter().enumerate() {
            if hot == Some(Part::Close(index)) {
                canvas.shape(self.cross(place), Round::all(look.scale(4)), &[theme.muted], 90);
            }
        }
        // What is scrolled out goes behind the buttons.
        let buttons = RECT { left: row.room.end, top: 0, right: width, bottom: height };
        let margin = RECT { left: 0, top: 0, right: row.room.start, bottom: height };
        for area in [buttons, margin] {
            canvas.fill(area, &skin.back);
            canvas.fill(RECT { top: height - pixel, ..area }, &[skin.line]);
        }
        for (part, place) in [(Part::Add, Some(&row.add)), (Part::List, row.list.as_ref())] {
            if let Some(place) = place.filter(|_| hot == Some(part)) {
                let side = look.scale(3);
                let area = RECT {
                    left: place.start + side,
                    top: look.scale(TOP) + side,
                    right: place.end - side,
                    bottom: height - side - pixel,
                };
                canvas.shape(area, Round::all(look.scale(5)), &[skin.hover.0], skin.hover.1);
            }
        }

        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(bar.hwnd, &mut paint);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            canvas.show(dc);
            let write = |text: &str, mut area: RECT, colour: u32, font: HFONT, align: DRAW_TEXT_FORMAT| {
                let mut units: Vec<u16> = text.encode_utf16().collect();
                if units.is_empty() {
                    // `DrawTextW` crashes on empty text.
                    return;
                }
                SelectObject(dc, font.into());
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            };
            IntersectClipRect(dc, row.room.start, 0, row.room.end, height);
            let draw = |index: usize| {
                let (place, is_active) = (area(&places[index]), index == active);
                let colour = if is_active || hot_tab == Some(index) { theme.text } else { theme.muted };
                let left = place.left + look.scale(BEFORE);
                let name = RECT { left, right: place.right - look.scale(AFTER), ..place };
                write(&names[index], name, colour, look.text, DT_LEFT | DT_END_ELLIPSIS);
                write(icons::CLOSE, self.cross(&places[index]), colour, look.small_icons, DT_CENTER);
            };
            for index in (0..names.len()).filter(|index| *index != active) {
                // Below the one that is taken along, there is nothing to read.
                if places[index].end <= shown.left || places[index].start >= shown.right {
                    draw(index);
                } else {
                    let saved = SaveDC(dc);
                    ExcludeClipRect(dc, shown.left, 0, shown.right, height);
                    draw(index);
                    let _ = RestoreDC(dc, saved);
                }
            }
            draw(active);
            SelectClipRgn(dc, None);
            write(icons::PLUS, area(&row.add), theme.muted, look.small_icons, DT_CENTER);
            if let Some(list) = &row.list {
                write(icons::DOWN, area(list), theme.muted, look.small_icons, DT_CENTER);
            }
            let _ = BitBlt(screen, 0, 0, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(bar.hwnd, &paint);
        }
    }
}

/// Draws the tab in use, or the one under the mouse: a little lower and fainter, and still above the line.
fn draw_tab(canvas: &mut Canvas, area: RECT, skin: &Skin, is_active: bool, scale: impl Fn(i32) -> i32) {
    let pixel = scale(1).max(1);
    // Its lower edge is out of sight, so that the sides go straight down.
    let whole = RECT { bottom: area.bottom + scale(ROUND) + pixel, ..area };
    let round = Round::all(scale(ROUND));
    if is_active {
        return canvas.framed(whole, round, pixel, skin.border, &skin.tab);
    }
    let shades = [0, 1].map(|end| mix(skin.back[end], skin.tab[end], 144));
    canvas.framed(RECT { top: area.top + scale(LOWER), ..whole }, round, pixel, skin.border, &shades);
    canvas.fill(RECT { top: area.bottom - pixel, ..area }, &[skin.line]);
}

/// Opens the folder of a file, with the file selected.
pub(super) fn show_in_folder(path: &Path) -> Result<()> {
    unsafe {
        let mut item: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(path), None, &mut item, 0, None)?;
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        ILFree(Some(item));
        shown
    }
}

/// The dot of a tab that isn't saved.
pub(super) fn dot_colour(accent: u32, theme: &Theme) -> u32 {
    mix(accent, theme.text, 72)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdcore::settings::Accent;

    use crate::canvas::contrast;
    use crate::gloss::Gloss;
    use crate::theme::{DARK, LIGHT};

    #[test]
    fn the_dot_of_a_changed_tab_can_be_seen() {
        for (theme, groups, glossy) in [(&DARK, &GROUPS_DARK, &GLOSSY_DARK), (&LIGHT, &GROUPS_LIGHT, &GLOSSY_LIGHT)] {
            for (_, accent) in Accent::ALL {
                for (skin, gloss) in [(groups, Gloss::soft(theme, accent)), (glossy, Gloss::new(theme, accent))] {
                    let (dot, back) = (dot_colour(gloss.accent, theme), mix(skin.back[0], skin.back[1], 128));
                    assert!(contrast(dot, back) >= 3.0, "{accent:?} {} {dot:x} {back:x}", contrast(dot, back));
                }
            }
        }
    }

    #[test]
    fn a_tab_under_the_mouse_has_the_shape_of_the_one_in_use() {
        for skin in [&GROUPS_DARK, &GROUPS_LIGHT, &GLOSSY_DARK, &GLOSSY_LIGHT] {
            let (width, height) = (140, HEIGHT);
            let row = |tab: Option<bool>| {
                let mut canvas = Canvas::new(width, height);
                canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &skin.back);
                canvas.fill(RECT { left: 0, top: height - 1, right: width, bottom: height }, &[skin.line]);
                if let Some(is_active) = tab {
                    let area = RECT { left: 10, top: TOP, right: 130, bottom: height };
                    draw_tab(&mut canvas, area, skin, is_active, |size| size);
                }
                canvas
            };
            let (none, hot, active) = (row(None), row(Some(false)), row(Some(true)));
            for (tab, top) in [(&hot, TOP + LOWER), (&active, TOP)] {
                // Round at the top, and straight sides all the way down.
                for x in [10, 129] {
                    assert_eq!(tab.at(x, top), none.at(x, top));
                    assert_eq!(tab.at(x, height - 2), skin.border);
                }
                assert_eq!(tab.at(70, top), skin.border);
                assert_eq!(tab.at(70, top - 1), none.at(70, top - 1));
            }
            // Only the one in use joins the text.
            assert_eq!(hot.at(70, height - 1), skin.line);
            assert_ne!(active.at(70, height - 1), skin.line);
            assert_ne!(hot.at(70, height - 2), none.at(70, height - 2));
            assert_ne!(hot.at(70, height - 2), active.at(70, height - 2));
        }
    }
}
