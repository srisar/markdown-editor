//! The question where a folder should open if there is something in the window already.
use std::cell::Cell;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDNO, IDOK};
use windows::core::Result;

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const WIDTH: i32 = 420;
const PAD: i32 = 16;
const BUTTON: i32 = 112;
/// The height of the line about the other folder.
const LINE: i32 = 24;

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Here,
    NewWindow,
}

struct Question {
    answer: Cell<Option<Place>>,
}

/// Returns nothing if the folder shouldn't open after all. `closes` is the name of the folder that would close.
pub fn ask(owner: HWND, look: Look, name: &str, closes: Option<&str>) -> Result<Option<Place>> {
    let (width, line) = (WIDTH - 2 * PAD, if closes.is_some() { LINE } else { 0 });
    let top = PAD - 6 + FIELD + line + PAD;
    let dialog = Dialog::new(owner, look, "Open folder", WIDTH, top + FIELD + PAD)?;
    dialog.long_label(&format!("Open \"{name}\"?"), PAD, PAD - 6, width)?;
    if let Some(closes) = closes {
        let text = format!("Opening it here closes \"{closes}\" and its files.");
        dialog.help(&text, PAD, PAD - 6 + FIELD, width, LINE)?;
    }
    let right = WIDTH - PAD;
    let here = dialog.button(IDOK.0, "Open here", right - 3 * BUTTON - 16, top, BUTTON)?;
    dialog.button(IDNO.0, "New window", right - 2 * BUTTON - 8, top, BUTTON)?;
    dialog.button(IDCANCEL.0, "Cancel", right - BUTTON, top, BUTTON)?;
    let question = Question { answer: Cell::new(None) };
    dialog.run(&question, here);
    Ok(question.answer.get())
}

impl Content for Question {
    fn role(&self, id: i32) -> Role {
        if id == IDOK.0 { Role::Main } else { Role::Normal }
    }

    fn default_button(&self) -> i32 {
        IDOK.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        self.answer.set(match id {
            _ if id == IDOK.0 => Some(Place::Here),
            _ if id == IDNO.0 => Some(Place::NewWindow),
            _ if id == IDCANCEL.0 => None,
            _ => return,
        });
        dialog.close();
    }
}
