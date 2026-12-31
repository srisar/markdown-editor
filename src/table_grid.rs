//! A small window with squares, for choosing how many columns and rows a new table gets.
use std::cell::Cell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::menu::{Look, round};
use crate::theme::bgr;

const COLUMNS: i32 = 10;
const ROWS: i32 = 8;
/// What Enter gives when nothing else was chosen.
pub const USUAL: (usize, usize) = (2, 3);

/// Sizes at 96 dots per inch.
const SQUARE: i32 = 20;
const STEP: i32 = 23;
const PAD: i32 = 10;
const TITLE: i32 = 32;

struct Grid<'a> {
    window: HWND,
    look: &'a Look,
    /// Columns and rows, counted from 1.
    size: Cell<(i32, i32)>,
    /// Where the mouse was last seen, to tell real movement from the window opening under it.
    mouse: Cell<Option<LPARAM>>,
    done: Cell<bool>,
    picked: Cell<bool>,
}

/// Opens the grid under `field`, a part of the screen. Returns the number of columns and rows, or
/// `None` if it was closed.
pub fn pick(owner: HWND, field: RECT, look: &Look) -> Result<Option<(usize, usize)>> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("StrykGrid"),
            ..Default::default()
        };
        // Fails harmlessly when the class is already there.
        RegisterClassExW(&class);
        let width = look.scale(2 * PAD + (COLUMNS - 1) * STEP + SQUARE);
        let height = look.scale(TITLE + (ROWS - 1) * STEP + SQUARE + PAD);
        let (left, top) = place(field, width, height, look.scale(3));
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("StrykGrid"),
            w!("Table size"),
            WS_POPUP,
            left,
            top,
            width,
            height,
            Some(GetAncestor(owner, GA_ROOT)),
            None,
            Some(instance),
            None,
        )?;
        let grid = Grid {
            window,
            look,
            size: Cell::new((USUAL.0 as i32, USUAL.1 as i32)),
            mouse: Cell::new(None),
            done: Cell::new(false),
            picked: Cell::new(false),
        };
        grid.run(field);
        let _ = DestroyWindow(window);
        let (columns, rows) = grid.size.get();
        Ok(grid.picked.get().then_some((columns as usize, rows as usize)))
    }
}

/// Where a square starts, counted from 0.
fn edge(index: i32, start: i32, scale: impl Fn(i32) -> i32) -> i32 {
    scale(start + index * STEP)
}

/// Which of the squares a point belongs to, counted from 1.
fn square(at: i32, start: i32, count: i32, scale: impl Fn(i32) -> i32) -> i32 {
    1 + (1..count).filter(|index| edge(*index, start, &scale) <= at).count() as i32
}

/// Under the field, or above it where there is no room below.
pub fn place(field: RECT, width: i32, height: i32, gap: i32) -> (i32, i32) {
    let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(&field, MONITOR_DEFAULTTONEAREST), &mut monitor);
    }
    let screen = monitor.rcWork;
    let (below, above) = (field.bottom + gap, field.top - gap - height);
    let top = if below + height > screen.bottom && above >= screen.top { above } else { below };
    // Where neither has enough room, it covers the field.
    let top = top.min(screen.bottom - height).max(screen.top);
    (field.left.min(screen.right - width).max(screen.left), top)
}

impl Grid<'_> {
    unsafe fn run(&self, field: RECT) {
        unsafe {
            round(self.window);
            SetWindowLongPtrW(self.window, GWLP_USERDATA, std::ptr::from_ref(self) as isize);
            let _ = ShowWindow(self.window, SW_SHOW);
            let _ = SetFocus(Some(self.window));
            let mut message = MSG::default();
            while !self.done.get() {
                if !GetMessageW(&mut message, None, 0, 0).as_bool() {
                    // The program is closing; let the outer loops see that too.
                    PostQuitMessage(message.wParam.0 as i32);
                    break;
                }
                // A click on the button closes the grid. It must not open it again as well.
                let on_field = PtInRect(&field, message.pt).as_bool();
                if self.done.get() && on_field && message.message == WM_LBUTTONDOWN {
                    break;
                }
                DispatchMessageW(&message);
            }
            // Destroying the window makes it inactive, which must not reach `self` any more.
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
        }
    }

    fn close(&self, picked: bool) {
        if !self.done.replace(true) {
            self.picked.set(picked);
            // Wakes the loop if this came from outside it.
            unsafe {
                let _ = PostMessageW(Some(self.window), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn set_size(&self, columns: i32, rows: i32) {
        let size = (columns.clamp(1, COLUMNS), rows.clamp(1, ROWS));
        if self.size.replace(size) != size {
            unsafe {
                let _ = InvalidateRect(Some(self.window), None, false);
            }
        }
    }

    /// The square under the mouse, or the nearest one inside the window. `None` for the title.
    fn square_at(&self, lparam: LPARAM) -> Option<(i32, i32)> {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        let scale = |size| self.look.scale(size);
        (y >= scale(TITLE)).then(|| (square(x, PAD, COLUMNS, scale), square(y, TITLE, ROWS, scale)))
    }

    fn key(&self, key: VIRTUAL_KEY) {
        let (columns, rows) = self.size.get();
        match key {
            VK_LEFT => self.set_size(columns - 1, rows),
            VK_RIGHT => self.set_size(columns + 1, rows),
            VK_UP => self.set_size(columns, rows - 1),
            VK_DOWN => self.set_size(columns, rows + 1),
            VK_RETURN | VK_SPACE => self.close(true),
            VK_ESCAPE | VK_TAB => self.close(false),
            _ => {}
        }
    }

    unsafe fn paint(&self) {
        let (look, theme) = (self.look, self.look.theme());
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.window, &mut paint);
            let mut client = RECT::default();
            let _ = GetClientRect(self.window, &mut client);
            // Drawn out of sight first, so that it doesn't flicker under the mouse.
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            let brush = |colour: u32| CreateSolidBrush(COLORREF(bgr(colour) as u32));
            let (back, line) = (brush(theme.bar), brush(theme.border));
            let (chosen, chosen_line) = (brush(look.flat().fill), brush(look.accent()));
            let square_line = brush(theme.faint);
            FillRect(dc, &client, back);
            FrameRect(dc, &client, line);
            let (columns, rows) = self.size.get();
            let side = look.scale(SQUARE);
            for row in 0..ROWS {
                for column in 0..COLUMNS {
                    let scale = |size| look.scale(size);
                    let (left, top) = (edge(column, PAD, scale), edge(row, TITLE, scale));
                    let area = RECT { left, top, right: left + side, bottom: top + side };
                    let is_chosen = column < columns && row < rows;
                    if is_chosen {
                        FillRect(dc, &area, chosen);
                    }
                    FrameRect(dc, &area, if is_chosen { chosen_line } else { square_line });
                }
            }
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(bgr(theme.text) as u32));
            let mut title: Vec<u16> = format!("Table: {columns} × {rows}").encode_utf16().collect();
            let mut area = RECT { left: look.scale(PAD), bottom: look.scale(TITLE), ..client };
            let font = SelectObject(dc, look.font().into());
            DrawTextW(dc, &mut title, &mut area, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, font);
            let _ = BitBlt(screen, 0, 0, client.right, client.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            for object in [back, line, chosen, chosen_line, square_line] {
                let _ = DeleteObject(object.into());
            }
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(self.window, &paint);
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let grid = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Grid).as_ref();
        let Some(grid) = grid else { return DefWindowProcW(window, message, wparam, lparam) };
        match message {
            WM_PAINT => grid.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => grid.close(false),
            WM_KEYDOWN => grid.key(VIRTUAL_KEY(wparam.0 as u16)),
            WM_MOUSEMOVE => {
                let moved = grid.mouse.replace(Some(lparam)).is_some_and(|before| before != lparam);
                if moved && let Some((columns, rows)) = grid.square_at(lparam) {
                    grid.set_size(columns, rows);
                }
            }
            WM_LBUTTONUP => {
                if let Some((columns, rows)) = grid.square_at(lparam) {
                    grid.set_size(columns, rows);
                    grid.close(true);
                }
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
    fn every_part_of_a_square_belongs_to_it() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let scale = |size: i32| size * dpi / 96;
            for index in 0..COLUMNS {
                let left = edge(index, PAD, scale);
                for x in [left, left + scale(SQUARE) - 1] {
                    assert_eq!(square(x, PAD, COLUMNS, scale), index + 1, "{dpi} {index}");
                }
            }
            assert_eq!(square(0, PAD, COLUMNS, scale), 1);
            assert_eq!(square(9999, PAD, COLUMNS, scale), COLUMNS);
        }
    }
}
