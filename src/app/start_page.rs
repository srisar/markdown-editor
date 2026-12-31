//! What there is in place of a text while the explorer is open and no file is: what one can do next, with the
//! shortcuts for it.
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON};

use super::*;
use crate::canvas::{Canvas, Round};

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 400;
const SIDE: i32 = 24;
const ROW: i32 = 34;
const TITLE: i32 = 32;
const BETWEEN: i32 = 18;
/// Inside a row: before its icon, for the icon, and after the last key.
const PAD: i32 = 10;
const ICON: i32 = 30;
/// A key, the least width of one, and what is between two.
const KEY: i32 = 22;
const LEAST_KEY: i32 = 24;
const KEY_GAP: i32 = 4;
/// The logo in the corner, and the two lines beside it.
const LOGO: i32 = 40;
const LINE: i32 = 20;

struct Hint {
    /// What a click does, or 0 if it is only good to know.
    command: u16,
    icon: &'static str,
    name: &'static str,
    keys: &'static [&'static str],
}

struct Group {
    title: &'static str,
    hints: Vec<Hint>,
}

#[derive(Default)]
pub(super) struct StartPage {
    /// The command of the hint under the mouse.
    hot: Cell<Option<u16>>,
    /// The logo in the size that it was last needed in.
    logo: Cell<Option<(i32, HICON)>>,
}

impl Drop for StartPage {
    fn drop(&mut self) {
        if let Some((_, logo)) = self.logo.take() {
            let _ = unsafe { DestroyIcon(logo) };
        }
    }
}

fn groups(has_folder: bool) -> Vec<Group> {
    let hint = |command, name, keys| Hint { command, icon: icons::of(command).unwrap_or_default(), name, keys };
    let known = |icon, name, keys| Hint { command: 0, icon, name, keys };
    let folder = if has_folder { "Open another folder" } else { "Open a folder" };
    let mut start = vec![
        hint(cmd::NEW, "New file", &["Ctrl", "N"][..]),
        hint(cmd::OPEN, "Open a file", &["Ctrl", "O"]),
        hint(cmd::OPEN_FOLDER, folder, &["Ctrl", "Shift", "O"]),
    ];
    let mut more = vec![
        known(icons::ARROW_RIGHT, "Go to the next tab", &["Ctrl", "Tab"][..]),
        hint(cmd::EXPLORER, "Hide the explorer", &["Ctrl", "Shift", "B"]),
        hint(cmd::SETTINGS, "Settings", &["Ctrl", ","]),
        hint(cmd::HELP, "Help", &["F1"]),
    ];
    if has_folder {
        start.insert(0, hint(cmd::FIND_FILE, "Find a file by its name", &["Ctrl", "Shift", "P"]));
        start.insert(1, hint(cmd::SEARCH_FILES, "Search in all files", &["Ctrl", "Shift", "F"]));
        more.insert(0, known(icons::EDITOR, "Rename in the explorer", &["F2"]));
    }
    vec![Group { title: "Start", hints: start }, Group { title: "Good to know", hints: more }]
}

/// Where everything goes.
#[derive(Debug, PartialEq)]
struct Layout {
    /// The groups that fit: where the title is, and where the rows are.
    groups: Vec<(RECT, Vec<RECT>)>,
    has_keys: bool,
    /// The corner with the logo, if there is room for it.
    corner: Option<RECT>,
    /// Whether there is also room for the lines beside the logo, which is only below the rest.
    has_lines: bool,
}

/// Puts groups with these numbers of hints in the middle of the area, as many as fit from the first on.
fn lay_out(area: RECT, counts: &[usize], scale: impl Fn(i32) -> i32) -> Layout {
    let (wide, high) = (area.right - area.left, area.bottom - area.top);
    let width = scale(WIDTH).min(wide - 2 * scale(SIDE));
    let height = |counts: &[usize]| {
        let rows: i32 = counts.iter().map(|count| scale(TITLE) + *count as i32 * scale(ROW)).sum();
        rows + (counts.len() as i32 - 1).max(0) * scale(BETWEEN)
    };
    let room = high - 2 * scale(SIDE);
    let is_wide = width >= scale(160);
    let fit = (0..=counts.len()).rev().find(|count| height(&counts[..*count]) <= room).filter(|_| is_wide);
    let counts = &counts[..fit.unwrap_or(0)];
    let left = area.left + (wide - width) / 2;
    let mut top = area.top + (high - height(counts)) / 2;
    let mut next = |height: i32| {
        top += height;
        RECT { left, top: top - height, right: left + width, bottom: top }
    };
    let mut groups = Vec::new();
    for (index, count) in counts.iter().enumerate() {
        if index > 0 {
            next(scale(BETWEEN));
        }
        let title = next(scale(TITLE));
        groups.push((title, (0..*count).map(|_| next(scale(ROW))).collect()));
    }
    let bottom = area.bottom - scale(SIDE);
    let (from, to) = (area.left + scale(SIDE), area.right - scale(SIDE));
    let corner = RECT { left: from, top: bottom - scale(LOGO), right: to, bottom };
    let above = if groups.is_empty() { area.top } else { top };
    let has_lines = above + scale(SIDE) <= corner.top;
    let is_beside = !groups.is_empty() && left - area.left >= scale(LOGO) + scale(SIDE) + scale(KEY_GAP);
    let corner = (has_lines || is_beside).then_some(corner);
    Layout { groups, has_keys: width >= scale(320), corner, has_lines }
}

impl App {
    /// Whether no file is open, and the window shows what one can do instead. Without the explorer, there is always a
    /// text to write in.
    pub(super) fn is_blank(&self) -> bool {
        self.no_file.get() && self.explorer_state() == Some(true) && self.tabs.borrow().len() == 1
    }

    /// Notes whether there is a document that the user knows of.
    pub(super) fn set_no_file(&self, no_file: bool) {
        if self.no_file.replace(no_file) != no_file && self.explorer_state() == Some(true) {
            self.follow_start_page();
        }
        if !no_file {
            self.explorer.want_focus(false);
        }
    }

    /// Shows the start page, or the text again.
    pub(super) fn follow_start_page(&self) {
        self.start_page.hot.set(None);
        if self.is_blank() && self.find.is_open() {
            self.hide_find();
        }
        self.arrange();
        self.update_title();
        self.update_status();
    }

    /// The part of the window with the start page.
    fn start_area(&self) -> RECT {
        let across = self.text_area();
        RECT { left: across.start, top: self.top(), right: across.end, bottom: self.text_bottom() }
    }

    fn start_layout(&self) -> (Vec<Group>, Layout) {
        let groups = groups(self.has_folder());
        let counts: Vec<_> = groups.iter().map(|group| group.hints.len()).collect();
        let layout = lay_out(self.start_area(), &counts, |size| self.scale(size));
        (groups, layout)
    }

    /// The command of the hint at a place in the window.
    pub(super) fn start_hint_at(&self, x: i32, y: i32) -> Option<u16> {
        if !self.is_blank() {
            return None;
        }
        let (groups, layout) = self.start_layout();
        let is_here = |area: &RECT| (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
        let hints = groups.iter().zip(&layout.groups).flat_map(|(group, (_, rows))| group.hints.iter().zip(rows));
        hints.filter(|(_, area)| is_here(area)).map(|(hint, _)| hint.command).find(|command| *command != 0)
    }

    pub(super) fn set_start_hot(&self, command: Option<u16>) {
        if self.start_page.hot.replace(command) != command {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&self.start_area()), false);
            }
        }
    }

    pub(super) fn draw_start_page(&self, dc: HDC, look: &menu::Look) {
        let ((groups, layout), theme) = (self.start_layout(), look.theme());
        let pixel = look.scale(1).max(1);
        let write = |text: &str, mut area: RECT, colour: u32, font: HFONT, align| unsafe {
            let mut units: Vec<u16> = text.encode_utf16().collect();
            if units.is_empty() || area.right <= area.left {
                return; // `DrawTextW` crashes on empty text.
            }
            SelectObject(dc, font.into());
            SetTextColor(dc, COLORREF(bgr(colour) as u32));
            DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        for (group, (title, rows)) in groups.iter().zip(&layout.groups) {
            write(group.title, RECT { left: title.left + look.scale(PAD), ..*title }, theme.muted, look.font(), DT_LEFT);
            for (hint, row) in group.hints.iter().zip(rows) {
                let (width, height) = (row.right - row.left, row.bottom - row.top);
                let whole = RECT { left: 0, top: 0, right: width, bottom: height };
                let mut canvas = Canvas::new(width, height);
                canvas.fill(whole, &[theme.page]);
                let is_hot = hint.command != 0 && self.start_page.hot.get() == Some(hint.command);
                if is_hot {
                    canvas.shape(whole, Round::all(look.scale(6)), &[theme.hover], 256);
                }
                let mut right = width - look.scale(PAD);
                let mut keys = Vec::new();
                for key in hint.keys.iter().rev().filter(|_| layout.has_keys) {
                    let wide = (look.text_width(key) + look.scale(14)).max(look.scale(LEAST_KEY));
                    let top = (height - look.scale(KEY)) / 2;
                    let area = RECT { left: right - wide, top, right, bottom: top + look.scale(KEY) };
                    canvas.framed(area, Round::all(look.scale(4)), pixel, theme.border, &[theme.bar]);
                    let (left, top) = (row.left + area.left, row.top + area.top);
                    keys.push((key, RECT { left, top, right: left + wide, bottom: top + look.scale(KEY) }));
                    right = area.left - look.scale(KEY_GAP);
                }
                canvas.show_at(dc, row.left, row.top);
                for (key, area) in keys {
                    write(key, area, theme.muted, look.font(), DT_CENTER);
                }
                let left = row.left + look.scale(PAD);
                let own = icons::colour(hint.icon, theme.dark).filter(|_| look.coloured.get());
                let colour = own.unwrap_or(theme.muted);
                write(hint.icon, RECT { left, right: left + look.scale(20), ..*row }, colour, look.icons, DT_CENTER);
                let name = RECT { left: left + look.scale(ICON), right: row.left + right - look.scale(4), ..*row };
                write(hint.name, name, if hint.command == 0 { theme.muted } else { theme.text }, look.font(), DT_LEFT);
            }
        }
        let Some(corner) = layout.corner else { return };
        let lines = ["Stryk", "Instant editing. Zero friction."];
        let wide = lines.iter().map(|line| look.text_width(line)).max().unwrap_or(0) + look.scale(4);
        let size = look.scale(LOGO);
        let left = corner.right - wide;
        let has_lines = layout.has_lines && left - look.scale(12) - size >= corner.left;
        if let Some(logo) = self.logo(size) {
            let left = if has_lines { left - look.scale(12) } else { corner.right } - size;
            unsafe {
                let _ = DrawIconEx(dc, left, corner.top, logo, size, size, 0, None, DI_NORMAL);
            }
        }
        if !has_lines {
            return;
        }
        for (index, (line, colour)) in lines.into_iter().zip([theme.text, theme.muted]).enumerate() {
            let top = corner.top + index as i32 * look.scale(LINE);
            let area = RECT { left, top, right: corner.right, bottom: top + look.scale(LINE) };
            write(line, area, colour, look.font(), DT_LEFT);
        }
    }

    fn logo(&self, size: i32) -> Option<HICON> {
        let kept = &self.start_page.logo;
        if let Some((_, logo)) = kept.get().filter(|(before, _)| *before == size) {
            return Some(logo);
        }
        let logo = icons::program(size).ok()?;
        if let Some((_, before)) = kept.replace(Some((size, logo))) {
            let _ = unsafe { DestroyIcon(before) };
        }
        Some(logo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNTS: [usize; 2] = [4, 5];

    fn at(width: i32, height: i32, dpi: i32) -> Layout {
        let scale = |size: i32| size * dpi / 96;
        lay_out(RECT { left: 300, top: 100, right: 300 + scale(width), bottom: 100 + scale(height) }, &COUNTS, scale)
    }

    #[test]
    fn hints_are_in_the_middle_and_below_each_other() {
        for dpi in [96, 120, 144, 192, 288] {
            let layout = at(900, 700, dpi);
            assert_eq!(layout.groups.iter().map(|(_, rows)| rows.len()).collect::<Vec<_>>(), COUNTS);
            let areas = layout.groups.iter().flat_map(|(title, rows)| [vec![*title], rows.clone()].concat());
            let all: Vec<_> = areas.collect();
            assert!(all.windows(2).all(|two| two[0].bottom <= two[1].top));
            let (first, last) = (all[0], all[all.len() - 1]);
            let (right, bottom) = (300 + 900 * dpi / 96, 100 + 700 * dpi / 96);
            assert!(((first.left - 300) - (right - first.right)).abs() <= 1);
            assert!(((first.top - 100) - (bottom - last.bottom)).abs() <= 1);
            assert!(layout.has_keys && layout.corner.is_some_and(|corner| corner.top > last.bottom));
        }
    }

    #[test]
    fn what_has_no_room_is_left_out() {
        for dpi in [96, 144, 192] {
            // The lines and the corner first, then the second group, then the keys, then everything.
            let shown = |width, height| {
                let layout = at(width, height, dpi);
                (layout.groups.len(), layout.has_keys, layout.corner.is_some(), layout.has_lines)
            };
            assert_eq!(shown(900, 480), (2, true, true, false));
            assert_eq!(shown(500, 480), (2, true, false, false));
            assert_eq!(shown(500, 360), (1, true, true, true));
            assert_eq!(shown(500, 240), (1, true, false, false));
            assert_eq!(shown(300, 700), (2, false, true, true));
            assert_eq!(shown(180, 700), (0, false, true, true));
            assert_eq!(shown(900, 80), (0, true, false, false));
        }
    }

    #[test]
    fn hints_name_the_shortcuts_that_there_are() {
        let all: Vec<_> = [true, false].into_iter().flat_map(groups).flat_map(|group| group.hints).collect();
        assert!(all.iter().all(|hint| !hint.icon.is_empty() && !hint.keys.is_empty()));
        assert!(!all.iter().any(|hint| cmd::needs_text(hint.command)));
        assert!(groups(false).iter().all(|group| group.hints.iter().all(|hint| hint.command != cmd::FIND_FILE)));
    }
}
