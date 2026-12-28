//! The box that asks for a line to go to.
use std::cell::Cell;

use mdcore::lines::place;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};
use windows::core::Result;

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const LINE: i32 = 10;

const WIDTH: i32 = 340;
const HEIGHT: i32 = 146;
const PAD: i32 = 16;
const BUTTON: i32 = 96;

struct GoTo {
    answer: Cell<Option<(usize, usize)>>,
}

/// Asks for a line, and perhaps a column. Both count from 1. `None` means it was cancelled.
pub fn ask(owner: HWND, look: Look, line: usize, lines: usize) -> Result<Option<(usize, usize)>> {
    let dialog = Dialog::new(owner, look, "Go to line", WIDTH, HEIGHT)?;
    dialog.label(&format!("Line, from 1 to {lines}"), PAD, PAD - 6, WIDTH - 2 * PAD)?;
    let field = dialog.text_field(LINE, &line.to_string(), PAD, PAD + 26, WIDTH - 2 * PAD)?;
    let (top, right) = (HEIGHT - PAD - FIELD, WIDTH - PAD - BUTTON);
    dialog.button(IDOK.0, "Go", right - BUTTON - 8, top, BUTTON)?;
    dialog.button(IDCANCEL.0, "Cancel", right, top, BUTTON)?;
    let content = GoTo { answer: Cell::new(None) };
    dialog.run(&content, field);
    Ok(content.answer.get())
}

impl Content for GoTo {
    fn role(&self, id: i32) -> Role {
        if id == IDOK.0 { Role::Main } else { Role::Normal }
    }

    fn default_button(&self) -> i32 {
        IDOK.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        if id == IDOK.0 {
            let field = dialog.control(LINE);
            self.answer.set(place(&Dialog::text_of(field)));
            if self.answer.get().is_none() {
                unsafe {
                    let _ = SetFocus(Some(field));
                }
                return;
            }
            dialog.close();
        } else if id == IDCANCEL.0 {
            dialog.close();
        }
    }
}
