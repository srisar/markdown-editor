//! A thin bar for scrolling, in place of the one that Windows draws.
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use mdcore::minimap::{Scroll, nearest, places};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::canvas::{Canvas, Round};
use crate::theme::Theme;

/// Sent to the target of a bar when it was moved, with what should be first on the screen and the bar.
pub const WM_BAR_MOVED: u32 = WM_APP + 30;

/// The same when a mark was clicked, with its place in the `rows` and the bar.
pub const WM_MARK_PRESSED: u32 = WM_APP + 31;

/// Sizes at 96 dots per inch: the room for a bar, how wide it is itself, and its least length.
pub const ROOM: i32 = 12;
pub const THUMB: i32 = 5;
pub const LEAST: i32 = 28;

/// How high a mark is, and how far from it the mouse can be.
pub const MARK: i32 = 3;
pub const NEAR: i32 = 4;

/// Places in the text to see at a glance, such as what was searched for. They can be for anything, in any colours.
#[derive(Default)]
pub struct Marks {
    /// The lines of the screen with them, from the top. Several can be in one line.
    pub rows: Vec<usize>,
    /// Which one stands out from the others.
    pub current: Cell<Option<usize>>,
    /// Their colour, and that of the current one.
    pub colours: [u32; 2],
    /// Parts of the text with a narrow line at the left side in their colour, from the top. Some are between two lines.
    pub sides: Vec<(Range<usize>, u32)>,
}

impl Marks {
    /// Draws them into the room of a bar for all the `lines`. `draw_thumb` is for the bar, which comes between them.
    pub fn draw(
        &self, canvas: &mut Canvas, room: RECT, lines: usize, dpi: i32, draw_thumb: impl FnOnce(&mut Canvas),
    ) {
        let high = (MARK * dpi / 96).max(1);
        let (edge, height) = ((dpi / 96).max(1), room.bottom - room.top - high);
        let (left, width) = (room.left + edge, room.right - room.left - 2 * edge);
        for (rows, colour) in &self.sides {
            let place = |row: usize| places(&[row], lines, height).first().copied().unwrap_or(0);
            let (top, end) = (place(rows.start), place(rows.end.saturating_sub(1).max(rows.start)) + high);
            canvas.tint(room.left, room.top + top, high, end - top, *colour, 256);
        }
        for place in places(&self.rows, lines, height) {
            canvas.tint(left, room.top + place, width, high, self.colours[0], 256);
        }
        draw_thumb(canvas);
        // Over all, and a little bigger.
        if let Some(row) = self.current.get().and_then(|index| self.rows.get(index)) {
            for place in places(&[*row], lines, height) {
                let (top, high) = (room.top + place - edge, high + 2 * edge);
                canvas.tint(room.left, top, room.right - room.left, high, self.colours[1], 256);
            }
        }
    }

    /// The one that the mouse is on in such a room, at `y` from its top.
    pub fn at(&self, y: i32, height: i32, lines: usize, dpi: i32) -> Option<usize> {
        let high = MARK * dpi / 96;
        let row = lines as f64 / (height - high).max(1) as f64;
        nearest(&self.rows, (y - high / 2) as f64 * row, (NEAR * dpi / 96) as f64 * row)
    }
}

/// Draws a bar like `draw` where there are marks. They stop a little before it, at the colour `behind`.
pub fn draw_apart(
    canvas: &mut Canvas, room: RECT, (at, long): (i32, i32), wide: i32, is_hot: bool, theme: &Theme, behind: u32,
) {
    let edge = (wide / THUMB).max(1);
    let around = place(room, (at - edge, long + 2 * edge), wide + 2 * edge);
    canvas.shape(around, Round::all(wide / 2 + edge), &[behind], 256);
    draw(canvas, room, (at, long), wide, is_hot, theme);
}

/// Draws a bar in the middle of its room, from `at` for `long` pixels, `wide` across.
pub fn draw(canvas: &mut Canvas, room: RECT, thumb: (i32, i32), wide: i32, is_hot: bool, theme: &Theme) {
    let colour = if is_hot { theme.text } else { theme.muted };
    canvas.shape(place(room, thumb, wide), Round::all(wide / 2), &[colour], 170);
}

fn place(room: RECT, (at, long): (i32, i32), wide: i32) -> RECT {
    let is_across = room.right - room.left > room.bottom - room.top;
    if is_across {
        let top = room.top + (room.bottom - room.top - wide) / 2;
        RECT { left: room.left + at, top, right: room.left + at + long, bottom: top + wide }
    } else {
        let left = room.left + (room.right - room.left - wide) / 2;
        RECT { left, top: room.top + at, right: left + wide, bottom: room.top + at + long }
    }
}

/// Takes the room from the bars that Windows would draw in a window. It still scrolls and knows its place.
pub fn hide_windows_bars(window: HWND) {
    extern "system" fn procedure(
        window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
    ) -> LRESULT {
        match message {
            // All of the window is for its content, and nothing is painted around that.
            WM_NCCALCSIZE | WM_NCPAINT => LRESULT(0),
            // Windows would still give the mouse to its bars where they would be.
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
        }
    }
    unsafe {
        let _ = SetWindowSubclass(window, Some(procedure), 2, 0);
        let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(window, None, 0, 0, 0, 0, same | SWP_FRAMECHANGED);
    }
}

/// The first row of a list after a turn of the wheel. `rest` keeps what wasn't enough for a row yet.
pub fn turned(scroll: Scroll, rest: &Cell<i32>, wparam: WPARAM) -> usize {
    // How many rows go with a step of the wheel is a setting of Windows. All bits mean a whole page.
    let mut rows = 3u32;
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES, 0, Some((&raw mut rows).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let turned = rest.get() + (wparam.0 >> 16) as i16 as i32 * rows.min(scroll.page as u32) as i32;
    rest.set(turned % WHEEL_DELTA as i32);
    // Windows doesn't scroll a list at all when it is asked for a row that it doesn't have.
    let most = scroll.lines.saturating_sub(scroll.page) as i64;
    (scroll.first as i64 - (turned / WHEEL_DELTA as i32) as i64).clamp(0, most) as usize
}

/// What Windows knows about a bar that isn't drawn.
pub fn place_of(window: HWND, bar: SCROLLBAR_CONSTANTS) -> Scroll {
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
        ..Default::default()
    };
    unsafe {
        let _ = GetScrollInfo(window, bar, &mut info);
    }
    let lines = (info.nMax - info.nMin + 1).max(0) as usize;
    Scroll { lines, first: info.nPos.max(0) as usize, page: info.nPage as usize, rows: 0 }
}

pub struct ScrollBar {
    // The window borrows it.
    state: Box<State>,
}

struct State {
    hwnd: HWND,
    /// What is scrolled, for the wheel.
    scrolled: HWND,
    /// Who moves it.
    target: HWND,
    is_across: bool,
    scroll: Cell<Option<Scroll>>,
    /// The theme and the colour behind the bar.
    look: Cell<Option<(&'static Theme, u32)>>,
    /// Where the mouse took the bar, and what was first on the screen then.
    drag: Cell<Option<(i32, usize)>>,
    /// The mark that the mouse was pressed at, until it moves away from there.
    pressed: Cell<Option<usize>>,
    is_hot: Cell<bool>,
    /// How much of its right side is for the mouse of its parent, such as to drag an edge there.
    left_free: Cell<i32>,
    marks: RefCell<Rc<Marks>>,
}

impl ScrollBar {
    /// A bar in `parent` that scrolls `scrolled`, by asking `target`. It has to live as long as its window.
    pub fn new(parent: HWND, scrolled: HWND, target: HWND, is_across: bool) -> Result<ScrollBar> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                // In another size, all of it looks different.
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykScrollBar"),
                ..Default::default()
            };
            // Fails harmlessly when the class is already there.
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("StrykScrollBar"), w!(""), WS_CHILD | WS_CLIPSIBLINGS, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            let state = Box::new(State {
                hwnd,
                scrolled,
                target,
                is_across,
                scroll: Cell::default(),
                look: Cell::default(),
                drag: Cell::default(),
                pressed: Cell::default(),
                is_hot: Cell::default(),
                left_free: Cell::default(),
                marks: RefCell::default(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::ptr::from_ref(&*state) as isize);
            Ok(ScrollBar { state })
        }
    }

    /// Shows how far something is scrolled.
    pub fn follow(&self, scroll: Scroll) {
        if self.state.scroll.replace(Some(scroll)) != Some(scroll) {
            self.state.redraw();
        }
    }

    /// Shows these marks beside the bar, also when only the current one is different.
    pub fn show_marks(&self, marks: &Rc<Marks>) {
        self.state.marks.replace(marks.clone());
        self.state.redraw();
    }

    pub fn window(&self) -> HWND {
        self.state.hwnd
    }

    /// Puts it into this area of its parent, or hides it.
    pub fn place(&self, area: Option<RECT>) {
        let RECT { left, top, right, bottom } = area.unwrap_or_default();
        let shown = if area.is_some() { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        unsafe {
            let _ = SetWindowPos(
                self.state.hwnd, None, left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE | shown,
            );
        }
    }

    /// Leaves the mouse on this much of its right side to its parent.
    pub fn leave_free(&self, width: i32) {
        self.state.left_free.set(width);
    }

    /// Whether this bar sent `WM_BAR_MOVED`.
    pub fn sent(&self, lparam: LPARAM) -> bool {
        self.state.hwnd.0 as isize == lparam.0
    }

    pub fn set_look(&self, theme: &'static Theme, behind: u32) {
        let is_same = |(before, colour): (&Theme, u32)| std::ptr::eq(before, theme) && colour == behind;
        if !self.state.look.replace(Some((theme, behind))).is_some_and(is_same) {
            self.state.redraw();
        }
    }
}

impl State {
    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        client
    }

    /// Whether this place on the screen is in the part for its parent.
    fn is_free(&self, place: LPARAM) -> bool {
        let mut at = POINT { x: place.0 as i16 as i32, y: (place.0 >> 16) as i16 as i32 };
        unsafe {
            let _ = ScreenToClient(self.hwnd, &mut at);
        }
        at.x >= self.client().right - self.left_free.get()
    }

    fn dpi(&self) -> i32 {
        unsafe { GetDpiForWindow(self.hwnd) as i32 }
    }

    /// How long the way of the bar is, and its least length.
    fn way(&self) -> (i32, i32) {
        let client = self.client();
        (if self.is_across { client.right } else { client.bottom }, LEAST * self.dpi() / 96)
    }

    fn scroll_to(&self, first: usize) {
        if self.scroll.get().is_some_and(|scroll| scroll.first != first) {
            unsafe {
                SendMessageW(self.target, WM_BAR_MOVED, Some(WPARAM(first)), Some(LPARAM(self.hwnd.0 as isize)));
                // Both at once, also while the mouse keeps the program busy.
                let _ = UpdateWindow(self.scrolled);
                let _ = UpdateWindow(self.hwnd);
            }
        }
    }

    /// Takes the bar at the mouse. Elsewhere, it comes to the mouse first.
    fn press(&self, at: i32) {
        let (way, least) = self.way();
        let Some(scroll) = self.scroll.get() else { return };
        let Some((start, long)) = scroll.thumb(way, least) else { return };
        let mut first = scroll.first;
        // A click on a mark goes there, but it can also be the start of a drag.
        self.pressed.set(self.marks.borrow().at(at, way, scroll.lines, self.dpi()));
        if !(start..start + long).contains(&at) {
            first = scroll.first_for_thumb(at - long / 2, way, least);
            if self.pressed.get().is_none() {
                self.scroll_to(first);
            }
        }
        self.drag.set(Some((at, first)));
        self.redraw();
        unsafe { SetCapture(self.hwnd) };
    }

    /// Tells that a mark was clicked, once this is done, as the answer can be other marks.
    fn go_to(&self, mark: usize) {
        let _ = unsafe {
            PostMessageW(Some(self.target), WM_MARK_PRESSED, WPARAM(mark), LPARAM(self.hwnd.0 as isize))
        };
    }

    fn mouse_moved(&self, at: i32) {
        if let (Some((from, first)), Some(scroll)) = (self.drag.get(), self.scroll.get()) {
            if self.pressed.get().is_some() && (at - from).abs() <= NEAR * self.dpi() / 96 {
                return;
            }
            self.pressed.set(None);
            let (way, least) = self.way();
            return self.scroll_to(scroll.thumb_moved(first, at - from, way, least));
        }
        if !self.is_hot.replace(true) {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.redraw();
        }
    }

    fn paint(&self) {
        let client = self.client();
        let mut canvas = Canvas::new(client.right, client.bottom);
        if let Some((theme, behind)) = self.look.get() {
            canvas.fill(client, &[behind]);
            let (way, least) = self.way();
            if let Some(thumb) = self.scroll.get().and_then(|scroll| scroll.thumb(way, least)) {
                let is_hot = self.is_hot.get() || self.drag.get().is_some();
                let (wide, lines) = ((THUMB * self.dpi() / 96).max(1), self.scroll.get().map_or(0, |s| s.lines));
                self.marks.borrow().draw(&mut canvas, client, lines, self.dpi(), |canvas| {
                    draw_apart(canvas, client, thumb, wide, is_hot, theme, behind);
                });
            }
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            canvas.show(BeginPaint(self.hwnd, &mut paint));
            let _ = EndPaint(self.hwnd, &paint);
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let state = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref();
        let Some(state) = state else { return DefWindowProcW(window, message, wparam, lparam) };
        let at = || if state.is_across { lparam.0 as i16 as i32 } else { (lparam.0 >> 16) as i16 as i32 };
        match message {
            WM_ERASEBKGND => return LRESULT(1),
            WM_NCHITTEST if state.is_free(lparam) => return LRESULT(HTTRANSPARENT as isize),
            WM_PAINT => state.paint(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => state.press(at()),
            WM_MOUSEMOVE => state.mouse_moved(at()),
            WM_MOUSELEAVE => {
                state.is_hot.set(false);
                state.redraw();
            }
            WM_LBUTTONUP => {
                if let Some(mark) = state.pressed.take() {
                    state.go_to(mark);
                }
                let _ = ReleaseCapture();
            }
            WM_CAPTURECHANGED => {
                state.drag.set(None);
                state.pressed.set(None);
                state.redraw();
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                return SendMessageW(state.scrolled, message, Some(wparam), Some(lparam));
            }
            // The owner lets go of the rest after this.
            WM_NCDESTROY => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                return DefWindowProcW(window, message, wparam, lparam);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_of_the_wheel_stays_in_the_list() {
        let turn = |lines, first, rest: &Cell<i32>, by: i16| {
            turned(Scroll { lines, first, page: 4, rows: 0 }, rest, WPARAM((by as u16 as usize) << 16))
        };
        let rest = Cell::new(0);
        // How far one step goes is a setting of Windows.
        assert_eq!(turn(10, 0, &rest, i16::MIN), 6);
        assert_eq!(turn(10, 6, &Cell::new(0), i16::MAX), 0);
        assert_eq!(turn(3, 0, &Cell::new(0), -120), 0);
        assert_eq!(turn(0, 0, &Cell::new(0), -120), 0);
    }

    #[test]
    fn the_mouse_reaches_all_of_a_window_without_the_bars_of_windows() {
        unsafe {
            // An empty list has no bars, unless it is told to keep them.
            let style = WS_POPUP | WS_VSCROLL | WS_HSCROLL | WINDOW_STYLE(LBS_DISABLENOSCROLL as u32);
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("LISTBOX"), w!(""), style, 0, 0, 200, 200, None, None, None, None,
            )
            .unwrap();
            let hit = SendMessageW(window, WM_NCHITTEST, None, Some(LPARAM(100 << 16 | 195)));
            assert_eq!(hit.0, HTVSCROLL as isize, "there is a bar to hide");
            hide_windows_bars(window);
            for (x, y) in [(5, 5), (190, 5), (199, 100), (100, 195), (199, 199)] {
                let hit = SendMessageW(window, WM_NCHITTEST, None, Some(LPARAM(y << 16 | x)));
                assert_eq!(hit.0, HTCLIENT as isize, "{x}, {y}");
            }
            let _ = DestroyWindow(window);
        }
    }
}
