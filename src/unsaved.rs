//! The question about several files with changes that aren't saved.
use std::cell::Cell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDNO, IDOK};
use windows::core::Result;

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const WIDTH: i32 = 420;
const PAD: i32 = 16;
const BUTTON: i32 = 106;
/// The height of a name, and how many are shown at most.
const ROW: i32 = 24;
const ROWS: usize = 8;
/// Where the first name is.
const FIRST: i32 = PAD + 34;

#[derive(Clone, Copy, PartialEq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

struct Unsaved {
    rows: Vec<String>,
    answer: Cell<Answer>,
}

/// Asks once what should happen to all of these files.
pub fn ask(owner: HWND, look: Look, names: &[String]) -> Result<Answer> {
    let rows = rows(names);
    let height = FIRST + rows.len() as i32 * ROW + PAD + FIELD + PAD;
    let dialog = Dialog::new(owner, look, "Save changes?", WIDTH, height)?;
    let question = format!("{} files have changes that aren't saved:", names.len());
    dialog.label(&question, PAD, PAD - 6, WIDTH - 2 * PAD)?;
    let (top, right) = (height - PAD - FIELD, WIDTH - PAD);
    let save = dialog.button(IDOK.0, "Save all", right - 3 * BUTTON - 16, top, BUTTON)?;
    dialog.button(IDNO.0, "Don't save", right - 2 * BUTTON - 8, top, BUTTON)?;
    dialog.button(IDCANCEL.0, "Cancel", right - BUTTON, top, BUTTON)?;
    let content = Unsaved { rows, answer: Cell::new(Answer::Cancel) };
    dialog.run(&content, save);
    Ok(content.answer.get())
}

/// The names, or as many as there is room for and how many more there are.
fn rows(names: &[String]) -> Vec<String> {
    if names.len() <= ROWS {
        return names.to_vec();
    }
    let mut rows = names[..ROWS - 1].to_vec();
    rows.push(format!("and {} more", names.len() - rows.len()));
    rows
}

impl Content for Unsaved {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let look = &dialog.look;
        for (row, name) in (0..).zip(&self.rows) {
            let top = look.scale(FIRST + row * ROW);
            let area = RECT {
                left: look.scale(PAD + 12),
                top,
                right: look.scale(WIDTH - PAD),
                bottom: top + look.scale(ROW),
            };
            dialog.write(dc, name, area, look.text, look.theme().text, DT_LEFT | DT_END_ELLIPSIS);
        }
    }

    fn role(&self, id: i32) -> Role {
        if id == IDOK.0 { Role::Main } else { Role::Normal }
    }

    fn default_button(&self) -> i32 {
        IDOK.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        self.answer.set(match id {
            _ if id == IDOK.0 => Answer::Save,
            _ if id == IDNO.0 => Answer::Discard,
            _ if id == IDCANCEL.0 => Answer::Cancel,
            _ => return,
        });
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_names_are_counted() {
        let names: Vec<_> = (1..=9).map(|n| format!("{n}.md")).collect();
        assert_eq!(rows(&names[..8]), names[..8]);
        let rows = rows(&names);
        assert_eq!((rows.len(), &rows[6][..], &rows[7][..]), (8, "7.md", "and 2 more"));
    }
}
