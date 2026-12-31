//! The small picture of the text beside the editor, which scrolls it.
use std::ops::Range;
use std::rc::Rc;

use mdcore::minimap::{Scroll, ink, letter, nearest, part, row_of};
use mdcore::settings::{MapBackground, MapColour, Side};

use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::find_bar::LIMIT;
use crate::scroll_bar::{self, LEAST, MARK, Marks, NEAR};

/// How much has to be left for the editor.
const ROOM: i32 = 330;
/// Colouring this many bytes takes too long to do it at once, as after a jump to the end.
const FAR: usize = 300_000;

/// What was typed is in the picture after this time at the latest, in milliseconds.
const PAUSE: u32 = 150;

/// The box or the thin bar follows the mouse, from where it was taken.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    is_bar: bool,
    y: i32,
    /// The first line on the screen at that time.
    first: usize,
}

#[derive(Default)]
pub(super) struct Minimap {
    pub hwnd: HWND,
    is_shown: Cell<bool>,
    drag: Cell<Option<Drag>>,
    /// The mark that the mouse was pressed at, until it moves away from there.
    pressed: Cell<Option<usize>>,
    /// Whether the mouse is over it.
    is_hot: Cell<bool>,
    /// Whether the text was changed, and the picture waits for more to come.
    is_late: Cell<bool>,
    /// Up to where the text needs its colours, if that was too far to do it at once.
    missing: Cell<Option<usize>>,
    /// What the picture was painted for.
    painted: Cell<Option<Scroll>>,
    /// What was found, and how many lines the screen would need when these were made.
    marks: RefCell<Rc<Marks>>,
    marked: Cell<isize>,
}

impl Minimap {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<Minimap> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                // In another size, all of it looks different.
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("MarkdownMinimap"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("MarkdownMinimap"), w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            Ok(Minimap { hwnd, ..Default::default() })
        }
    }

    fn size(&self) -> (i32, i32) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        (client.right, client.bottom)
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.map.hwnd == hwnd)
        .and_then(|app| app.map_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

impl App {
    /// How wide the map is beside an editor of this width, or 0 without one.
    pub(super) fn give_map_room(&self, width: i32) -> i32 {
        let (is_on, picture) = {
            let settings = self.settings.borrow();
            (settings.minimap, settings.minimap_width)
        };
        // Beside a preview there is no room, and it already shows the text.
        let map = self.scale(picture) + self.map_bar();
        let has_map = is_on && self.view() == View::Editor && width >= map + self.scale(ROOM);
        self.map.is_shown.set(has_map);
        if has_map { map } else { 0 }
    }

    /// How wide the thin bar is, or 0 without it.
    fn map_bar(&self) -> i32 {
        if self.settings.borrow().minimap_bar { self.scale(scroll_bar::ROOM) } else { 0 }
    }

    /// Where the picture and the thin bar are, from left to right. The bar is at the edge of the window.
    fn map_parts(&self) -> [Range<i32>; 2] {
        let (width, bar) = (self.map.size().0, self.map_bar());
        match self.settings.borrow().minimap_side {
            Side::Left => [bar..width, 0..bar],
            Side::Right => [0..width - bar, width - bar..width],
        }
    }

    pub(super) fn map_background(&self) -> u32 {
        let theme = self.theme.get();
        match self.settings.borrow().minimap_background {
            MapBackground::Soft => mix(theme.editor, theme.text, 14),
            MapBackground::Darker => theme.desk,
            MapBackground::Same => theme.editor,
        }
    }

    /// The map goes up to the toolbar, but its window starts where the text does. This is the part above, for the
    /// main window to paint.
    pub(super) fn above_map(&self) -> Option<RECT> {
        if !self.map.is_shown.get() || self.is_blank() {
            return None;
        }
        let mut area = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.map.hwnd, &mut area);
            let corners = std::slice::from_raw_parts_mut((&raw mut area).cast::<POINT>(), 2);
            MapWindowPoints(None, Some(self.hwnd), corners);
        }
        Some(RECT { top: area.top - self.scale(ABOVE_TEXT), bottom: area.top, ..area })
    }

    /// The only colour of the picture, unless it has those of the text.
    fn map_colour(&self) -> Option<u32> {
        let theme = self.theme.get();
        match self.settings.borrow().minimap_colour {
            MapColour::Text => None,
            MapColour::Grey => Some(theme.muted),
            MapColour::Blue => Some(theme.accent),
            MapColour::Teal => Some(theme.special),
            MapColour::Green => Some(theme.string),
            MapColour::Orange => Some(theme.types),
            MapColour::Red => Some(theme.keyword),
            MapColour::Purple => Some(theme.names),
        }
    }

    /// After a change to the text. The picture can wait a little, so that it takes no time from each key.
    pub(super) fn map_typed(&self) {
        if self.map.is_shown.get() && !self.map.is_late.replace(true) {
            self.map_later();
        }
    }

    fn map_later(&self) {
        unsafe {
            SetTimer(Some(self.map.hwnd), 1, PAUSE, None);
        }
    }

    /// The text or its look is another one.
    pub(super) fn map_changed(&self) {
        self.map.is_late.set(false);
        self.map.painted.set(None);
        if self.map.is_shown.get() {
            self.map.redraw();
        }
    }

    /// After the editor was painted, which can be for no reason but the blinking caret.
    pub(super) fn follow_editor(&self) {
        self.bars[0].follow(self.map_scroll());
        self.bars[1].follow(self.across());
        if self.map.marked.get() != self.screen_lines() {
            // Something was folded or wrapped, or a line was added.
            self.place_marks();
        }
        if !self.map.is_shown.get() {
            return;
        }
        let (now, painted) = (self.map_scroll(), self.map.painted.get());
        // A new line alone can wait as well.
        let is_same = painted.is_some_and(|painted| {
            painted == now || self.map.is_late.get() && painted == Scroll { lines: painted.lines, ..now }
        });
        if !is_same {
            self.map.redraw();
        }
    }

    /// Puts a mark for each match beside the text.
    pub(super) fn place_marks(&self) {
        let theme = self.theme.get();
        self.map.marked.set(self.screen_lines());
        let rows: Vec<_> = {
            let matches = self.find.matches.borrow();
            matches.iter().take(LIMIT).map(|range| self.row_on_screen(range.start)).collect()
        };
        let last = self.sci.line_at(self.sci.len());
        let start_of = |line: usize| self.row_on_screen(self.sci.line_range(line.min(last)).start);
        // The last line has none below it that would start where it ends.
        let end_of = |line: usize| if line > last { self.row_on_screen(self.sci.len()) + 1 } else { start_of(line) };
        let rows_of = |lines: Range<usize>| {
            let start = start_of(lines.start);
            start..if lines.is_empty() { start } else { end_of(lines.end) }
        };
        let sides: Vec<_> =
            self.changed_lines().into_iter().map(|(lines, colour)| (rows_of(lines), colour)).collect();
        let is_empty = |marks: &Marks| marks.rows.is_empty() && marks.sides.is_empty();
        if rows.is_empty() && sides.is_empty() && is_empty(&self.map.marks.borrow()) {
            return;
        }
        // Those of a word that is only selected are quieter.
        let is_same = self.find.same.borrow().is_some();
        let colours = [if is_same { theme.muted } else { theme.found[0] }, theme.current];
        self.map.marks.replace(Rc::new(Marks { rows, colours, sides, ..Default::default() }));
        self.show_marks();
    }

    /// Shows the marks, with the current one as it is now.
    pub(super) fn show_marks(&self) {
        let marks = self.map.marks.borrow();
        marks.current.set(self.find.current.get());
        self.bars[0].show_marks(&marks);
        if self.map.is_shown.get() {
            self.map.redraw();
        }
    }

    /// The line of the screen that a place in the text is in, counted from the first one of all.
    fn row_on_screen(&self, at: usize) -> usize {
        let first_of = |line| self.sci.send(SCI_VISIBLEFROMDOCLINE, line, 0).max(0) as usize;
        let line = self.sci.line_at(at);
        let (first, next) = (first_of(line), first_of(line + 1));
        if next == first {
            // It is in something folded, which has its first line above.
            return first.saturating_sub(1);
        }
        if next == first + 1 {
            return first;
        }
        let range = self.sci.line_range(line);
        first + row_of(range.len(), next - first, at.saturating_sub(range.start))
    }

    /// Scrolls so that the caret, which is at this place, is in the middle.
    pub(super) fn scroll_around(&self, at: usize) {
        self.scroll_below(at, self.sci.send(SCI_LINESONSCREEN, 0, 0) / 2);
    }

    /// Scrolls so that the caret, which is at this place, has this many rows above it.
    pub(super) fn scroll_below(&self, at: usize, above: isize) {
        let page = self.sci.send(SCI_LINESONSCREEN, 0, 0).max(1);
        let height = self.sci.send(SCI_TEXTHEIGHT, 0, 0).max(1);
        // How many rows it is below the first one. A long line is divided exactly here, unlike in `row_on_screen`.
        let below = || self.sci.send(SCI_POINTYFROMPOSITION, 0, at as isize).div_euclid(height);
        let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        self.scroll_to((first + below() - above).max(0) as usize);
        if !(0..page).contains(&below()) {
            // Lines above it were only wrapped now, as they came into sight.
            self.sci.send(SCI_SCROLLCARET, 0, 0);
        }
    }

    /// How far the editor is scrolled to the side.
    fn across(&self) -> Scroll {
        // It has noted the width of a longer line, but tells Windows a little later.
        let known = scroll_bar::place_of(self.sci.hwnd, SB_HORZ);
        let widest = self.sci.send(SCI_GETSCROLLWIDTH, 0, 0).max(0) as usize + 1;
        let first = self.sci.send(SCI_GETXOFFSET, 0, 0).max(0) as usize;
        Scroll { lines: known.lines.max(widest), first, ..known }
    }

    /// The thin bar at the side or below the editor was moved.
    pub(super) fn bar_moved(&self, first: usize, bar: LPARAM) {
        let message = if self.bars[1].sent(bar) { SCI_SETXOFFSET } else { SCI_SETFIRSTVISIBLELINE };
        self.sci.send(message, first, 0);
    }

    fn map_scroll(&self) -> Scroll {
        let ask = |message| self.sci.send(message, 0, 0).max(0) as usize;
        let page = ask(SCI_LINESONSCREEN);
        let below = if ask(SCI_GETENDATLASTLINE) == 0 { page.saturating_sub(1) } else { 0 };
        Scroll {
            lines: self.screen_lines().max(0) as usize + below,
            first: ask(SCI_GETFIRSTVISIBLELINE),
            page,
            rows: (self.map.size().1 / self.row_height()).max(0) as usize,
        }
    }

    /// How wide a letter of the picture is, which starts a little inside.
    fn letter_width(&self) -> i32 {
        letter(self.map_parts()[0].len() as i32 - self.scale(4))
    }

    /// How high a line of the picture is.
    fn row_height(&self) -> i32 {
        self.scale(2).max(2 * self.letter_width())
    }

    fn map_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => self.paint_map(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                unsafe {
                    SetCapture(self.map.hwnd);
                }
                self.press_map(x, y);
            }
            WM_MOUSEMOVE => {
                if !self.map.is_hot.replace(true) {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.map.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut track);
                    }
                    self.map.redraw();
                }
                self.drag_map(y);
            }
            WM_TIMER => {
                unsafe {
                    let _ = KillTimer(Some(self.map.hwnd), wparam.0);
                }
                // The editor only colours as far as it shows the text, so the rest comes from here, piece by piece.
                if let Some(end) = self.map.missing.take().filter(|_| matches!(self.kind(), Kind::Code(_))) {
                    let piece = self.sci.send(SCI_GETENDSTYLED, 0, 0).max(0) as usize + FAR;
                    self.sci.colour_to(self.sci.line_range(self.sci.line_at(piece) + 1).start.min(end));
                }
                self.map_changed();
            }
            WM_MOUSELEAVE => {
                self.map.is_hot.set(false);
                self.map.redraw();
            }
            WM_LBUTTONUP => {
                let pressed = self.map.pressed.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                if let Some(mark) = pressed {
                    self.go_to_match(mark);
                }
            }
            WM_CAPTURECHANGED => {
                self.map.drag.set(None);
                self.map.pressed.set(None);
                self.map.redraw();
            }
            WM_MOUSEWHEEL => return Some(unsafe { SendMessageW(self.sci.hwnd, message, Some(wparam), Some(lparam)) }),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Takes the box or the thin bar at the mouse. Elsewhere, it comes to the mouse first.
    fn press_map(&self, x: i32, y: i32) {
        let scroll = self.map_scroll();
        let (height, least, row) = (self.map.size().1, self.scale(LEAST), self.row_height());
        let is_bar = self.map_parts()[1].contains(&x);
        let thumb = scroll.thumb(height, least);
        let is_held = if is_bar {
            let Some((at, long)) = thumb else { return };
            (at..at + long).contains(&y)
        } else {
            let shown = scroll.shown();
            (shown.start as i32 * row..shown.end as i32 * row).contains(&y)
        };
        let first = match thumb {
            _ if is_held => scroll.first,
            Some((_, long)) if is_bar => scroll.first_for_thumb(y - long / 2, height, least),
            _ => scroll.first_around(y as f32 / row as f32),
        };
        // A click on a mark goes there, but it can also be the start of a drag.
        self.map.pressed.set(self.mark_at(&scroll, is_bar, y));
        if !is_held && self.map.pressed.get().is_none() {
            self.scroll_to(first);
        }
        self.map.drag.set(Some(Drag { is_bar, y, first }));
    }

    /// The mark at the mouse.
    fn mark_at(&self, scroll: &Scroll, is_bar: bool, y: i32) -> Option<usize> {
        let (marks, height) = (self.map.marks.borrow(), self.map.size().1);
        if is_bar {
            return marks.at(y, height, scroll.lines, self.scale(96));
        }
        let row = self.row_height();
        let place = scroll.top() as f64 + (y - row / 2) as f64 / row as f64;
        nearest(&marks.rows, place, self.scale(NEAR) as f64 / row as f64)
    }

    fn drag_map(&self, y: i32) {
        let Some(drag) = self.map.drag.get() else { return };
        let (scroll, by) = (self.map_scroll(), y - drag.y);
        if self.map.pressed.get().is_some() && by.abs() <= self.scale(NEAR) {
            return;
        }
        self.map.pressed.set(None);
        let first = if drag.is_bar {
            scroll.thumb_moved(drag.first, by, self.map.size().1, self.scale(LEAST))
        } else {
            scroll.box_moved(drag.first, by as f32 / self.row_height() as f32)
        };
        if first != scroll.first {
            self.scroll_to(first);
        }
    }

    fn scroll_to(&self, first: usize) {
        self.sci.send(SCI_SETFIRSTVISIBLELINE, first, 0);
        // Both at once, also while the mouse keeps the program busy.
        unsafe {
            let _ = UpdateWindow(self.sci.hwnd);
            self.map.redraw();
            let _ = UpdateWindow(self.map.hwnd);
        }
    }

    fn paint_map(&self) {
        let (width, height) = self.map.size();
        let mut canvas = Canvas::new(width, height);
        let theme = self.theme.get();
        canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &[self.map_background()]);
        let scroll = self.map_scroll();
        self.draw_text(&mut canvas, &scroll);

        let is_hot = self.map.is_hot.get() || self.map.drag.get().is_some();
        let [picture, bar] = self.map_parts();
        if scroll.moves() {
            let (shown, row) = (scroll.shown(), self.row_height());
            let area = RECT {
                left: picture.start,
                top: shown.start as i32 * row,
                right: picture.end,
                bottom: shown.end as i32 * row,
            };
            canvas.shape(area, Round::all(0), &[theme.text], if is_hot { 48 } else { 28 });
        }
        let marks = self.map.marks.borrow().clone();
        self.draw_marks(&mut canvas, &scroll, &marks);
        if let Some((at, long)) = scroll.thumb(height, self.scale(LEAST)).filter(|_| !bar.is_empty()) {
            let room = RECT { left: bar.start, top: 0, right: bar.end, bottom: height };
            let wide = self.scale(scroll_bar::THUMB);
            marks.draw(&mut canvas, room, scroll.lines, self.scale(96), |canvas| {
                scroll_bar::draw_apart(canvas, room, (at, long), wide, is_hot, theme, self.map_background());
            });
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            canvas.show(BeginPaint(self.map.hwnd, &mut paint));
            let _ = EndPaint(self.map.hwnd, &paint);
        }
        self.map.painted.set(Some(scroll));
    }

    /// Marks the lines of the picture that have something, all across and stronger at its left side.
    fn draw_marks(&self, canvas: &mut Canvas, scroll: &Scroll, marks: &Marks) {
        let (row, high) = (self.row_height(), self.row_height().max(self.scale(MARK)));
        let (picture, top) = (self.map_parts()[0].clone(), scroll.top());
        let side = self.scale(MARK);
        let draw = |canvas: &mut Canvas, at: usize, colour: u32, amount: u32| {
            let y = (at - top) as i32 * row - (high - row) / 2;
            canvas.tint(picture.start, y, picture.len() as i32, high, colour, amount);
            canvas.tint(picture.start, y, side, high, colour, 256);
        };
        let shown = top..top + scroll.rows + 1;
        for (rows, colour) in &marks.sides {
            // One between two lines is on the edge of them.
            let (start, end) = (rows.start.max(top), rows.end.min(shown.end));
            if start < end {
                let y = (start - top) as i32 * row;
                canvas.tint(picture.start, y, side, (end - start) as i32 * row, *colour, 256);
            } else if rows.is_empty() && shown.contains(&rows.start) {
                let y = (rows.start - top) as i32 * row;
                canvas.tint(picture.start, y, 3 * side, self.scale(1).max(1), *colour, 256);
            }
        }
        let first = marks.rows.partition_point(|at| *at < top);
        let mut rows: Vec<_> = marks.rows[first..].iter().copied().take_while(|at| shown.contains(at)).collect();
        rows.dedup();
        let current = marks.current.get().and_then(|index| marks.rows.get(index)).copied();
        for at in rows.into_iter().filter(|at| Some(*at) != current) {
            draw(canvas, at, marks.colours[0], 90);
        }
        if let Some(at) = current.filter(|at| shown.contains(at)) {
            draw(canvas, at, marks.colours[1], 160);
        }
    }

    /// Draws the lines of the text, each letter as a dot in its colour.
    fn draw_text(&self, canvas: &mut Canvas, scroll: &Scroll) {
        let ask = |message, line: usize| self.sci.send(message, line, 0).max(0) as usize;
        let (row, letter) = (self.row_height(), self.letter_width());
        let height = row - (row / 4).max(1);
        let picture = self.map_parts()[0].clone();
        let left = picture.start + self.scale(4);
        let columns = ((picture.end - left) / letter).max(0) as usize;
        let tab = ask(SCI_GETTABWIDTH, 0);
        let top = scroll.top();
        let lines = (self.screen_lines().max(0) as usize).min(top + scroll.rows);
        if lines <= top {
            return;
        }
        let one_colour = self.map_colour();
        if one_colour.is_none() {
            // The editor has only coloured what it shows. Up to a line's end, some languages lose what can be folded.
            let end = ask(SCI_POSITIONFROMLINE, ask(SCI_DOCLINEFROMVISIBLE, lines - 1) + 1);
            let is_far = matches!(self.kind(), Kind::Code(_)) && end > ask(SCI_GETENDSTYLED, 0) + FAR;
            if is_far {
                self.map.missing.set(Some(end));
                self.map_later();
            } else if !self.map.is_late.get() {
                // The editor paints itself again after that, so not for each key.
                self.sci.colour_to(end);
            }
        }
        let mut colours = [None; 256];
        for on_screen in top..lines {
            let line = ask(SCI_DOCLINEFROMVISIBLE, on_screen);
            let first = ask(SCI_VISIBLEFROMDOCLINE, line);
            // Asking how a line wraps would lay it out again.
            let count = ask(SCI_VISIBLEFROMDOCLINE, line + 1).saturating_sub(first);
            let index = on_screen.saturating_sub(first);
            let range = self.sci.line_range(line);
            let part = part(range.len(), count, index);
            // A letter has up to four bytes.
            let start = range.start + part.start;
            let (text, styles) = self.sci.styled_text(start..start + part.len().min(columns * 4));
            let indent = if index == 0 { 0 } else { ask(SCI_GETLINEINDENTATION, line) };
            let y = (on_screen - top) as i32 * row;
            ink(&text, indent, tab, |at, column, amount| {
                if column < columns {
                    let style = styles[at] as usize;
                    let colour = one_colour.unwrap_or_else(|| {
                        // The same order as `bgr` makes, so this turns it back.
                        *colours[style]
                            .get_or_insert_with(|| bgr(self.sci.send(SCI_STYLEGETFORE, style, 0) as u32) as u32)
                    });
                    canvas.tint(left + column as i32 * letter, y, letter, height, colour, amount);
                }
            });
        }
    }
}
