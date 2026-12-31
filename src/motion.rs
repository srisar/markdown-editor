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
        let size = size_of(window);
        unsafe {
            let screen = GetDC(Some(window));
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, size.0.max(1), size.1.max(1));
            ReleaseDC(Some(window), screen);
            let before = SelectObject(dc, bitmap.into());
            let to = WPARAM(dc.0 as usize);
            SendMessageW(window, WM_ERASEBKGND, Some(to), None);
            SendMessageW(window, WM_PRINTCLIENT, Some(to), Some(LPARAM(PRF_CLIENT as isize)));
            Picture { dc, bitmap, before, size }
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

/// Asks a window for a frame each time that the screen is ready for one, until it is dropped.
struct Ticker {
    is_over: Arc<AtomicBool>,
    is_asked: Arc<AtomicBool>,
}

impl Ticker {
    fn new(window: HWND) -> Ticker {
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
                    let _ = unsafe { PostMessageW(window, WM_FRAME, WPARAM(0), LPARAM(0)) };
                }
            }
        };
        // Without it, the movement ends with the next thing that is drawn.
        let _ = thread::Builder::new().spawn(run);
        ticker
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

/// Rows on their way in or out.
pub struct Folding {
    closed: Picture,
    open: Picture,
    is_open: bool,
    /// Where the rows start, and how much room they take, as far as it can be seen.
    top: i32,
    height: i32,
    /// How much of them was there at the start.
    from: f64,
    start: Instant,
    ticker: Ticker,
}

impl Folding {
    /// `before` is how the window looked. `running` is the movement that this one interrupts.
    pub fn new(
        window: HWND, before: Picture, top: i32, height: i32, is_open: bool, running: Option<Folding>,
    ) -> Option<Folding> {
        let after = Picture::of(window);
        let height = height.min(after.size.1 - top);
        if before.size != after.size || top < 0 || height <= 0 {
            return None;
        }
        // Somebody who clicks fast turns it around where it is.
        let running = running.filter(|running| (running.top, running.height) == (top, height));
        let from = running.map_or(if is_open { 0.0 } else { 1.0 }, |running| running.part());
        let (closed, open) = if is_open { (before, after) } else { (after, before) };
        Some(Folding { closed, open, is_open, top, height, from, start: Instant::now(), ticker: Ticker::new(window) })
    }

    /// How much of the rows is there now.
    fn part(&self) -> f64 {
        let to = if self.is_open { 1.0 } else { 0.0 };
        self.from + (to - self.from) * eased(self.start.elapsed().as_secs_f64() / TIME.as_secs_f64())
    }

    pub fn is_over(&self, window: HWND) -> bool {
        self.start.elapsed() >= TIME || size_of(window) != self.open.size
    }

    pub fn paint(&self, window: HWND) {
        self.ticker.is_asked.store(false, Ordering::Relaxed);
        let (width, bottom) = self.open.size;
        let edge = self.top + (self.part() * self.height as f64).round() as i32;
        let above = if self.is_open { &self.open } else { &self.closed };
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let _ = BitBlt(dc, 0, 0, width, self.top, Some(above.dc), 0, 0, SRCCOPY);
            let _ = BitBlt(dc, 0, self.top, width, edge - self.top, Some(self.open.dc), 0, self.top, SRCCOPY);
            let _ = BitBlt(dc, 0, edge, width, bottom - edge, Some(self.closed.dc), 0, self.top, SRCCOPY);
            let _ = EndPaint(window, &paint);
        }
    }
}
