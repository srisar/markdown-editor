//! The small picture of the text at the right edge of the editor, which scrolls it.
use mdcore::minimap::{Scroll, ink, part};

use super::*;
use crate::canvas::{Canvas, Round};

/// How wide the picture and the thin bar beside it are.
const PICTURE: i32 = 80;
const BAR: i32 = 12;
/// The thin bar is at least this long.
const LEAST: i32 = 28;
/// How wide the editor has to be to have room for it.
const ROOM: i32 = 420;

/// Colours that wait come after this pause, in milliseconds.
const PAUSE: u32 = 150;

/// What follows the mouse, and how far below its top it was taken.
#[derive(Clone, Copy, Default, PartialEq)]
enum Drag {
    #[default]
    Nothing,
    Box(i32),
    Bar(i32),
}

#[derive(Default)]
pub(super) struct Minimap {
    pub hwnd: HWND,
    is_shown: Cell<bool>,
    drag: Cell<Drag>,
    /// Whether the mouse is over it.
    is_hot: Cell<bool>,
    /// Whether the lines below the editor still have the colours from before a change.
    is_late: Cell<bool>,
    /// What the picture was painted for.
    painted: Cell<Option<Scroll>>,
}

impl Minimap {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<Minimap> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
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
    /// How wide the map is beside an editor of this width, or 0 without one. Also shows the usual scroll bar then.
    pub(super) fn give_map_room(&self, width: i32) -> i32 {
        // Beside a preview there is no room, and it already shows the text.
        let has_map = self.settings.borrow().minimap && self.view() == View::Editor && width >= self.scale(ROOM);
        if self.map.is_shown.replace(has_map) != has_map {
            self.sci.send(SCI_SETVSCROLLBAR, !has_map as usize, 0);
        }
        if has_map { self.scale(PICTURE + BAR) } else { 0 }
    }

    /// After a change to the text. New colours for the lines below can wait, since the editor paints itself again when
    /// it finds them, which would double the time a key takes.
    pub(super) fn map_typed(&self) {
        self.map_changed();
        self.map.is_late.set(true);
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
        if self.map.is_shown.get() && self.map.painted.get() != Some(self.map_scroll()) {
            self.map.redraw();
        }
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

    /// How high a line of the picture is.
    fn row_height(&self) -> i32 {
        self.scale(2).max(2)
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
                self.map_changed();
            }
            WM_MOUSELEAVE => {
                self.map.is_hot.set(false);
                self.map.redraw();
            }
            WM_LBUTTONUP => unsafe {
                let _ = ReleaseCapture();
            },
            WM_CAPTURECHANGED => {
                self.map.drag.set(Drag::Nothing);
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
        let (width, height) = self.map.size();
        let row = self.row_height();
        if x >= width - self.scale(BAR) {
            let Some((at, long)) = scroll.thumb(height, self.scale(LEAST)) else { return };
            let inside = (at..at + long).contains(&y);
            self.map.drag.set(Drag::Bar(if inside { y - at } else { long / 2 }));
            self.drag_map(y);
            return;
        }
        let place = |scroll: Scroll| scroll.shown().start as i32 * row..scroll.shown().end as i32 * row;
        if !place(scroll).contains(&y) {
            self.scroll_to(scroll.first_around(y as f32 / row as f32));
        }
        // The picture can have moved.
        let shown = place(self.map_scroll());
        self.map.drag.set(Drag::Box((y - shown.start).clamp(0, shown.len() as i32)));
    }

    fn drag_map(&self, y: i32) {
        let scroll = self.map_scroll();
        let first = match self.map.drag.get() {
            Drag::Nothing => return,
            Drag::Box(taken) => scroll.first_for_box((y - taken) as f32 / self.row_height() as f32),
            Drag::Bar(taken) => scroll.first_for_thumb(y - taken, self.map.size().1, self.scale(LEAST)),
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
        canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &[theme.editor]);
        let scroll = self.map_scroll();
        self.draw_text(&mut canvas, &scroll);

        let is_hot = self.map.is_hot.get() || self.map.drag.get() != Drag::Nothing;
        if scroll.moves() {
            let (shown, row) = (scroll.shown(), self.row_height());
            let area = RECT {
                left: 0,
                top: shown.start as i32 * row,
                right: width - self.scale(BAR),
                bottom: shown.end as i32 * row,
            };
            canvas.shape(area, Round::all(0), &[theme.text], if is_hot { 48 } else { 28 });
        }
        if let Some((at, long)) = scroll.thumb(height, self.scale(LEAST)) {
            let side = self.scale(3);
            let area = RECT { left: width - self.scale(BAR) + side, top: at, right: width - side, bottom: at + long };
            canvas.shape(area, Round::all(self.scale(3)), &[theme.faint], if is_hot { 230 } else { 140 });
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            canvas.show(BeginPaint(self.map.hwnd, &mut paint));
            let _ = EndPaint(self.map.hwnd, &paint);
        }
        self.map.painted.set(Some(scroll));
    }

    /// Draws the lines of the text, each letter as a dot in its colour.
    fn draw_text(&self, canvas: &mut Canvas, scroll: &Scroll) {
        let ask = |message, line: usize| self.sci.send(message, line, 0).max(0) as usize;
        let (row, letter) = (self.row_height(), (self.scale(96) / 96).max(1));
        let left = self.scale(4);
        let columns = ((self.map.size().0 - self.scale(BAR) - left) / letter).max(0) as usize;
        let tab = ask(SCI_GETTABWIDTH, 0);
        let top = scroll.top();
        let lines = (self.screen_lines().max(0) as usize).min(top + scroll.rows);
        if lines <= top {
            return;
        }
        if self.map.is_late.get() {
            // Each key starts the pause again.
            unsafe {
                SetTimer(Some(self.map.hwnd), 1, PAUSE, None);
            }
        } else {
            // The editor has only coloured what it shows.
            self.sci.colour_to(self.sci.line_range(ask(SCI_DOCLINEFROMVISIBLE, lines - 1)).end);
        }
        let mut colours = [None; 256];
        for on_screen in top..lines {
            let line = ask(SCI_DOCLINEFROMVISIBLE, on_screen);
            let index = on_screen.saturating_sub(ask(SCI_VISIBLEFROMDOCLINE, line));
            let range = self.sci.line_range(line);
            let part = part(range.len(), ask(SCI_WRAPCOUNT, line), index);
            // A letter has up to four bytes.
            let start = range.start + part.start;
            let (text, styles) = self.sci.styled_text(start..start + part.len().min(columns * 4));
            let indent = if index == 0 { 0 } else { ask(SCI_GETLINEINDENTATION, line) };
            let y = (on_screen - top) as i32 * row;
            ink(&text, indent, tab, |at, column, amount| {
                if column < columns {
                    let style = styles[at] as usize;
                    // The same order as `bgr` makes, so this turns it back.
                    let colour = *colours[style]
                        .get_or_insert_with(|| bgr(self.sci.send(SCI_STYLEGETFORE, style, 0) as u32) as u32);
                    canvas.tint(left + column as i32 * letter, y, letter, row - 1, colour, amount);
                }
            });
        }
    }
}
