//! Rows that slide open and closed. Two pictures are taken, of before and after, and each frame is put together from
//! them. That takes far less time than drawing the rows again.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mdcore::motion::eased;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// Asks a window for the next frame.
pub const WM_FRAME: u32 = WM_APP + 49;

const TIME: Duration = Duration::from_millis(160);
/// Panels are larger and have a longer way.
const PANEL_TIME: Duration = Duration::from_millis(200);

/// Whether the user wants to see things move. It is a switch in the settings of Windows.
pub fn is_wanted() -> bool {
    let (mut on, none) = (BOOL(1), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), none) };
    on.as_bool()
}

/// What a window shows.
pub struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    size: (i32, i32),
}

impl Picture {
    pub fn of(window: HWND) -> Picture {
        let picture = Picture::empty(window);
        let to = Some(WPARAM(picture.dc.0 as usize));
        unsafe {
            SendMessageW(window, WM_ERASEBKGND, to, None);
            SendMessageW(window, WM_PRINTCLIENT, to, Some(LPARAM(PRF_CLIENT as isize)));
        }
        picture
    }

    /// As large as the window.
    fn empty(window: HWND) -> Picture {
        let size = size_of(window);
        unsafe {
            let screen = GetDC(Some(window));
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, size.0.max(1), size.1.max(1));
            ReleaseDC(Some(window), screen);
            let before = SelectObject(dc, bitmap.into());
            Picture { dc, bitmap, before, size }
        }
    }

    /// Answers `WM_PAINT` with it.
    pub fn paint(&self, window: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let _ = BitBlt(dc, 0, 0, self.size.0, self.size.1, Some(self.dc), 0, 0, SRCCOPY);
            let _ = EndPaint(window, &paint);
        }
    }

    /// Draws what fits between two heights, from as much further down in the picture.
    fn show(&self, dc: HDC, width: i32, (top, bottom): (i32, i32), further: i32) {
        let top = top.max(-further);
        let height = bottom.min(self.size.1 - further) - top;
        let own = self.size.0;
        if height <= 0 || own <= 0 {
            return;
        }
        unsafe {
            let _ = BitBlt(dc, 0, top, own.min(width), height, Some(self.dc), 0, top + further, SRCCOPY);
            if own < width {
                // There was the scroll bar. At its edge, a row has nothing but its background.
                let from = Some(self.dc);
                let _ = StretchBlt(dc, own, top, width - own, height, from, own - 1, top + further, 1, height, SRCCOPY);
            }
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn size_of(window: HWND) -> (i32, i32) {
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(window, &mut client);
    }
    (client.right, client.bottom)
}

/// Something that slides in or out.
#[derive(Clone, Copy)]
pub struct Slide {
    is_open: bool,
    /// How much of it was there at the start.
    from: f64,
    start: Instant,
}

impl Slide {
    /// Somebody who clicks fast turns the one that is `running` around where it is.
    pub fn new(is_open: bool, running: Option<Slide>) -> Slide {
        let from = running.map_or(if is_open { 0.0 } else { 1.0 }, |running| running.part());
        Slide { is_open, from, start: Instant::now() }
    }

    /// How much of it is there now, from 0 to 1.
    fn part(&self) -> f64 {
        let to = if self.is_open { 1.0 } else { 0.0 };
        self.from + (to - self.from) * eased(self.start.elapsed().as_secs_f64() / PANEL_TIME.as_secs_f64())
    }

    /// The same of a size in pixels.
    pub fn part_of(&self, size: i32) -> i32 {
        (self.part() * size as f64).round() as i32
    }

    pub fn is_over(&self) -> bool {
        self.start.elapsed() >= PANEL_TIME
    }
}

/// Asks a window for a frame each time that the screen is ready for one, until it is dropped.
pub struct Ticker {
    is_over: Arc<AtomicBool>,
    is_asked: Arc<AtomicBool>,
}

impl Ticker {
    pub fn new(window: HWND) -> Ticker {
        let ticker = Ticker { is_over: Arc::default(), is_asked: Arc::default() };
        let (is_over, is_asked, window) = (ticker.is_over.clone(), ticker.is_asked.clone(), window.0 as usize);
        let run = move || {
            let start = Instant::now();
            // Longer than any movement, if the window should be busy or gone.
            while !is_over.load(Ordering::Relaxed) && start.elapsed() < TIME * 10 {
                let waited = Instant::now();
                let is_ready = unsafe { DwmFlush() }.is_ok();
                // It doesn't wait on a screen that is switched off.
                if !is_ready || waited.elapsed() < Duration::from_millis(1) {
                    thread::sleep(Duration::from_millis(8));
                }
                if !is_asked.swap(true, Ordering::Relaxed) {
                    let window = Some(HWND(window as _));
                    let is_sent = unsafe { PostMessageW(window, WM_FRAME, WPARAM(0), LPARAM(0)) }.is_ok();
                    is_asked.fetch_and(is_sent, Ordering::Relaxed);
                }
            }
        };
        // Without it, the movement ends with the next thing that is drawn.
        let _ = thread::Builder::new().spawn(run);
        ticker
    }

    /// The window is about to show the frame that it was asked for, and can be asked for the next.
    pub fn is_answered(&self) {
        self.is_asked.store(false, Ordering::Relaxed);
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

/// The rows that move, in pixels. Tops are those in the whole list, also of what is scrolled out of sight.
#[derive(Clone, Copy)]
pub struct Fold {
    pub top: i32,
    pub height: i32,
    pub is_open: bool,
    /// How far the list was scrolled before, and how far it is now. A list that gets shorter can't stay at its end.
    pub scrolled: (i32, i32),
}

/// Rows on their way in or out.
pub struct Folding {
    closed: Picture,
    open: Picture,
    /// Where each frame is put together, so that nobody sees it half done.
    frame: Picture,
    fold: Fold,
    /// How much room the rows take, as far as it can be seen.
    room: i32,
    /// How much of them was there at the start, and how far the list was scrolled.
    from: (f64, f64),
    start: Instant,
    ticker: Ticker,
}

impl Folding {
    /// `before` is how the window looked. `running` is the movement that this one interrupts.
    pub fn new(window: HWND, before: Picture, fold: Fold, running: Option<Folding>) -> Option<Folding> {
        let after = Picture::of(window);
        // It can be narrower or wider, as the scroll bar comes and goes with the rows.
        let bottom = after.size.1;
        let is_in_sight = |scrolled: i32| (0..bottom).contains(&(fold.top - scrolled));
        if before.size.1 != bottom || !is_in_sight(fold.scrolled.0) || !is_in_sight(fold.scrolled.1) {
            return None;
        }
        // Somebody who clicks fast turns it around where it is.
        let is_same = |other: &Fold| (other.top, other.height) == (fold.top, fold.height);
        let from = match running.filter(|running| is_same(&running.fold)) {
            Some(running) => running.now(),
            None => (if fold.is_open { 0.0 } else { 1.0 }, fold.scrolled.0 as f64),
        };
        let scrolled = if fold.is_open { fold.scrolled.1 } else { fold.scrolled.0 };
        let room = fold.height.min(bottom - (fold.top - scrolled));
        let (closed, open) = if fold.is_open { (before, after) } else { (after, before) };
        let (frame, ticker) = (Picture::empty(window), Ticker::new(window));
        Some(Folding { closed, open, frame, fold, room, from, start: Instant::now(), ticker })
    }

    /// How much of the rows is there now, and how far the list is scrolled.
    fn now(&self) -> (f64, f64) {
        let done = eased(self.start.elapsed().as_secs_f64() / TIME.as_secs_f64());
        let between = |from: f64, to: f64| from + (to - from) * done;
        let part = if self.fold.is_open { 1.0 } else { 0.0 };
        (between(self.from.0, part), between(self.from.1, self.fold.scrolled.1 as f64))
    }

    pub fn is_over(&self, window: HWND) -> bool {
        let after = if self.fold.is_open { &self.open } else { &self.closed };
        self.start.elapsed() >= TIME || size_of(window) != after.size
    }

    pub fn paint(&self, window: HWND) {
        self.ticker.is_answered();
        let (part, scrolled) = self.now();
        let scrolled = scrolled.round() as i32;
        let (dc, (width, bottom)) = (self.frame.dc, self.frame.size);
        let (before, after) = self.fold.scrolled;
        let (first, second, when_open, when_closed) = if self.fold.is_open {
            (&self.closed, &self.open, after, before)
        } else {
            (&self.open, &self.closed, before, after)
        };
        let top = self.fold.top - scrolled;
        let edge = top + (part * self.room as f64).round() as i32;
        // What is above the rows. Each of the two pictures can have some of it that isn't in the other.
        first.show(dc, width, (0, top), scrolled - before);
        second.show(dc, width, (0, top), scrolled - after);
        self.open.show(dc, width, (top, edge), scrolled - when_open);
        // The rows below them were right at their top.
        self.closed.show(dc, width, (edge, bottom), self.fold.top - when_closed - edge);
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(window, &mut paint);
            let _ = BitBlt(screen, 0, 0, width, bottom, Some(dc), 0, 0, SRCCOPY);
            let _ = EndPaint(window, &paint);
        }
    }
}
