//! The box for adding or changing a link.
use std::cell::RefCell;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};
use windows::core::Result;

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const LABEL: i32 = 10;
const ADDRESS: i32 = 11;
const REMOVE: i32 = 12;

const WIDTH: i32 = 440;
const HEIGHT: i32 = 164;
const PAD: i32 = 16;
const FIELD_LEFT: i32 = 84;
const BUTTON: i32 = 96;

pub enum Answer {
    Set { label: String, address: String },
    Remove,
}

#[derive(Default)]
struct LinkBox {
    answer: RefCell<Option<Answer>>,
}

/// Asks for a link's text and address. `None` means it was cancelled.
pub fn ask(owner: HWND, look: Look, label: &str, address: &str, editing: bool) -> Result<Option<Answer>> {
    let title = if editing { "Edit link" } else { "Add link" };
    let dialog = Dialog::new(owner, look, title, WIDTH, HEIGHT)?;
    let mut fields = [HWND::default(); 2];
    for (row, (id, name, text)) in [(LABEL, "Text", label), (ADDRESS, "Address", address)].into_iter().enumerate() {
        let top = PAD + row as i32 * (FIELD + 10);
        dialog.label(name, PAD, top, FIELD_LEFT - PAD)?;
        fields[row] = dialog.text_field(id, text, FIELD_LEFT, top, WIDTH - PAD - FIELD_LEFT)?;
    }
    let (top, right) = (HEIGHT - PAD - FIELD, WIDTH - PAD - BUTTON);
    dialog.button(IDOK.0, if editing { "Update" } else { "Insert" }, right - BUTTON - 8, top, BUTTON)?;
    dialog.button(IDCANCEL.0, "Cancel", right, top, BUTTON)?;
    if editing {
        dialog.button(REMOVE, "Remove link", PAD, top, BUTTON)?;
    }
    // Start at whatever is still missing.
    let first = if label.is_empty() || !address.is_empty() { fields[0] } else { fields[1] };
    let content = LinkBox::default();
    dialog.run(&content, first);
    Ok(content.answer.take())
}

impl Content for LinkBox {
    fn role(&self, id: i32) -> Role {
        if id == IDOK.0 { Role::Main } else { Role::Normal }
    }

    fn default_button(&self) -> i32 {
        IDOK.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        match id {
            _ if id == IDOK.0 => {
                let field = dialog.control(ADDRESS);
                let address = Dialog::text_of(field);
                if address.trim().is_empty() {
                    unsafe {
                        let _ = SetFocus(Some(field));
                    }
                    return;
                }
                let label = Dialog::text_of(dialog.control(LABEL));
                *self.answer.borrow_mut() = Some(Answer::Set { label, address });
                dialog.close();
            }
            REMOVE => {
                *self.answer.borrow_mut() = Some(Answer::Remove);
                dialog.close();
            }
            _ if id == IDCANCEL.0 => dialog.close(),
            _ => {}
        }
    }
}
