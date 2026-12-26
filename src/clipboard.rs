//! Reading files and pictures from the clipboard, and writing text to it.
use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::{CF_BITMAP, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::w;

use crate::images;

pub enum Content {
    Files(Vec<PathBuf>),
    /// The contents of a PNG file.
    Picture(Vec<u8>),
}

/// The clipboard, closed again when this goes away.
struct Open;

impl Open {
    fn new(owner: HWND) -> Option<Open> {
        // Clipboard managers often hold it for a moment after every change.
        for _ in 0..10 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Whether there is anything the editor can paste.
pub fn can_paste() -> bool {
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    [CF_UNICODETEXT.0 as u32, CF_HDROP.0 as u32, CF_BITMAP.0 as u32, png]
        .into_iter()
        .any(|format| unsafe { IsClipboardFormatAvailable(format) }.is_ok())
}

/// Files or a picture. `None` if there is neither, or if there is text, which comes first:
/// programs such as Excel offer a picture of whatever text was copied.
pub fn read(owner: HWND) -> Option<Content> {
    unsafe {
        let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
        let png = RegisterClipboardFormatW(w!("PNG"));
        if has(CF_UNICODETEXT.0 as u32) {
            return None;
        }
        let _open = Open::new(owner)?;
        if has(CF_HDROP.0 as u32) {
            let drop = GetClipboardData(CF_HDROP.0 as u32).ok()?;
            return Some(Content::Files(files(HDROP(drop.0))));
        }
        if has(png)
            && let Ok(data) = GetClipboardData(png)
        {
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory) as *const u8;
            if !start.is_null() {
                let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
                let _ = GlobalUnlock(memory);
                if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    return Some(Content::Picture(bytes));
                }
            }
        }
        if has(CF_BITMAP.0 as u32) {
            let bitmap = GetClipboardData(CF_BITMAP.0 as u32).ok()?;
            return images::png(HBITMAP(bitmap.0)).ok().map(Content::Picture);
        }
        None
    }
}

/// Text as other programs see it.
pub fn text(owner: HWND) -> Option<String> {
    read_text(owner, CF_UNICODETEXT.0 as u32)
}

/// The markdown of text that was copied from the preview, which other programs can't see.
pub fn markdown(owner: HWND) -> Option<String> {
    read_text(owner, markdown_format())
}

fn markdown_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Markdown Editor text")) }
}

fn read_text(owner: HWND, format: u32) -> Option<String> {
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        let _open = Open::new(owner)?;
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let start = GlobalLock(memory) as *const u16;
        if start.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(start, GlobalSize(memory) / 2);
        let len = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..len]);
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

/// The files in a drop or on the clipboard.
pub fn files(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        (0..count)
            .map(|index| {
                let mut units = vec![0u16; DragQueryFileW(drop, index, None) as usize + 1];
                let len = DragQueryFileW(drop, index, Some(&mut units)) as usize;
                PathBuf::from(String::from_utf16_lossy(&units[..len]))
            })
            .collect()
    }
}

pub fn copy(owner: HWND, text: &str) {
    copy_with_markdown(owner, text, None);
}

pub fn copy_with_markdown(owner: HWND, text: &str, markdown: Option<&str>) {
    if text.is_empty() {
        return;
    }
    let Some(_open) = Open::new(owner) else { return };
    unsafe {
        let _ = EmptyClipboard();
    }
    write_text(CF_UNICODETEXT.0 as u32, &text.replace('\n', "\r\n"));
    if let Some(markdown) = markdown {
        write_text(markdown_format(), markdown);
    }
}

/// Only while the clipboard is open.
fn write_text(format: u32, text: &str) {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) {
            let target = GlobalLock(memory) as *mut u16;
            if !target.is_null() {
                target.copy_from_nonoverlapping(units.as_ptr(), units.len());
                let _ = GlobalUnlock(memory);
                // On success the clipboard owns the memory.
                if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
                    let _ = GlobalFree(Some(memory));
                }
            }
        }
    }
}
