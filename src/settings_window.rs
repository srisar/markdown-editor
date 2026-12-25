//! The settings window. Every change is applied at once, so there is nothing to confirm.
use std::cell::{Cell, RefCell};

use mdcore::settings::{Font, Settings};
use mdcore::text::Eol;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const WIDTH: i32 = 610;
const HEIGHT: i32 = 330;
const SIDE: i32 = 140;
const PAD: i32 = 20;
const ROW: i32 = 40;
const LEFT: i32 = SIDE + PAD;
const NAME: i32 = 130;

const PAGES: [&str; 2] = ["Fonts", "Editor"];
/// Control numbers. `PAGE + index` for pages; `FONT + 2 * index` for fonts, plus 1 for their sizes.
const PAGE: i32 = 20;
const FONT: i32 = 30;
const INDENT: i32 = 40;
const NEW_EOL: i32 = 41;
/// `CHECK + index` into `CHECKS`.
const CHECK: i32 = 50;

const SIZES: [i32; 14] = [8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28];
const INDENTS: std::ops::RangeInclusive<i32> = 1..=8;

type Get<T> = fn(&mut Settings) -> &mut T;

const FONTS: [(&str, Get<Font>); 3] = [
    ("Editor", |settings| &mut settings.editor_font),
    ("Preview", |settings| &mut settings.preview_font),
    ("Code in preview", |settings| &mut settings.code_font),
];
const CHECKS: [(&str, Get<bool>); 5] = [
    ("Close brackets and quotes as I type", |settings| &mut settings.close_brackets),
    ("Close markdown marks as I type, such as ** and `", |settings| &mut settings.close_marks),
    ("Suggest emoji after a colon, such as :smile", |settings| &mut settings.emoji),
    ("Copy or cut the whole line when nothing is selected", |settings| &mut settings.copy_line),
    ("Keep the line I'm writing in the middle", |settings| &mut settings.typewriter),
];

struct SettingsWindow<'a> {
    settings: RefCell<Settings>,
    apply: &'a dyn Fn(&Settings),
    families: Vec<String>,
    sizes: [Vec<i32>; 3],
    page: Cell<usize>,
    controls: [Vec<HWND>; 2],
}

/// Shows the settings until the window is closed. `families` are the installed fonts, and
/// `defaults` the names of the fonts used for the editor, the preview and code by default.
pub fn show(
    owner: HWND, look: Look, settings: &Settings, families: Vec<String>, defaults: [&str; 3],
    apply: &dyn Fn(&Settings),
) -> Result<()> {
    let dialog = Dialog::new(owner, look, "Settings", WIDTH, HEIGHT)?;
    let mut settings = settings.clone();
    let mut first = HWND::default();
    for (index, name) in PAGES.iter().enumerate() {
        let button = dialog.button(PAGE + index as i32, name, 10, PAD - 6 + index as i32 * 34, SIDE - 20)?;
        if index == 0 {
            first = button;
        }
    }

    let mut fonts = Vec::new();
    let mut sizes = [const { Vec::new() }; 3];
    for (index, (name, font)) in FONTS.iter().enumerate() {
        let font = font(&mut settings);
        let top = PAD + index as i32 * ROW;
        let id = FONT + 2 * index as i32;
        let mut names = vec![format!("Default ({})", defaults[index])];
        names.extend(families.iter().cloned());
        let family = families.iter().position(|family| family.eq_ignore_ascii_case(&font.name));
        // A font that isn't installed here is shown by name only.
        let chosen = match family {
            Some(index) => index + 1,
            None if font.name.is_empty() => 0,
            None => usize::MAX,
        };
        sizes[index] = SIZES.to_vec();
        if let Err(place) = SIZES.binary_search(&font.size) {
            sizes[index].insert(place, font.size);
        }
        let size = sizes[index].iter().position(|size| *size == font.size).unwrap_or(0);
        let points: Vec<_> = sizes[index].iter().map(i32::to_string).collect();
        fonts.push(dialog.label(name, LEFT, top, NAME)?);
        let size_left = WIDTH - PAD - 66;
        fonts.push(dialog.list(id, &names, chosen, LEFT + NAME, top, size_left - 8 - LEFT - NAME)?);
        fonts.push(dialog.list(id + 1, &points, size, size_left, top, 66)?);
    }

    let mut editor = Vec::new();
    let widths: Vec<_> = INDENTS.map(|width| format!("{width} space{}", if width == 1 { "" } else { "s" })).collect();
    let chosen = (settings.indent - INDENTS.start()) as usize;
    editor.push(dialog.label("Indent", LEFT, PAD, NAME)?);
    editor.push(dialog.list(INDENT, &widths, chosen, LEFT + NAME, PAD, 220)?);
    let endings = ["Windows (CRLF)", "Linux and macOS (LF)"];
    let chosen = (settings.new_eol == Eol::Lf) as usize;
    editor.push(dialog.label("New file line endings", LEFT, PAD + ROW, NAME)?);
    editor.push(dialog.list(NEW_EOL, &endings, chosen, LEFT + NAME, PAD + ROW, 220)?);
    for (index, (name, value)) in CHECKS.iter().enumerate() {
        let top = PAD + 2 * ROW + 4 + index as i32 * 32;
        let on = *value(&mut settings);
        editor.push(dialog.check_box(CHECK + index as i32, name, on, LEFT - 6, top, WIDTH - PAD - LEFT)?);
    }
    dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - 96, HEIGHT - 14 - FIELD, 96)?;

    let window = SettingsWindow {
        settings: RefCell::new(settings),
        apply,
        families,
        sizes,
        page: Cell::new(0),
        controls: [fonts, editor],
    };
    window.show_page(0);
    dialog.run(&window, first);
    Ok(())
}

impl SettingsWindow<'_> {
    fn show_page(&self, page: usize) {
        self.page.set(page);
        for (index, controls) in self.controls.iter().enumerate() {
            for control in controls {
                unsafe {
                    let _ = ShowWindow(*control, if index == page { SW_SHOW } else { SW_HIDE });
                }
            }
        }
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.borrow().clone();
        change(&mut settings);
        if settings != *self.settings.borrow() {
            (self.apply)(&settings);
            *self.settings.borrow_mut() = settings;
        }
    }
}

impl Content for SettingsWindow<'_> {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (side, height) = (dialog.look.scale(SIDE), dialog.look.scale(HEIGHT));
        let line = dialog.look.scale(1).max(1);
        dialog.fill(dc, RECT { left: 0, top: 0, right: side, bottom: height }, dialog.look.theme.bar);
        let edge = RECT { left: side - line, top: 0, right: side, bottom: height };
        dialog.fill(dc, edge, dialog.look.theme.border);
    }

    fn role(&self, id: i32) -> Role {
        match usize::try_from(id - PAGE) {
            Ok(page) if page < PAGES.len() => Role::Page(page == self.page.get()),
            _ => Role::Normal,
        }
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        let fonts = FONT..FONT + 2 * FONTS.len() as i32;
        let checks = CHECK..CHECK + CHECKS.len() as i32;
        let chosen = || dialog.chosen(id).filter(|_| code == CBN_SELCHANGE);
        if id == IDCANCEL.0 {
            dialog.close();
        } else if (PAGE..PAGE + PAGES.len() as i32).contains(&id) {
            self.show_page((id - PAGE) as usize);
            for page in 0..PAGES.len() as i32 {
                unsafe {
                    let _ = InvalidateRect(Some(dialog.control(PAGE + page)), None, false);
                }
            }
        } else if fonts.contains(&id) {
            let index = (id - FONT) as usize / 2;
            let is_size = (id - FONT) % 2 == 1;
            if let Some(chosen) = chosen() {
                self.change(|settings| {
                    let font = FONTS[index].1(settings);
                    if is_size {
                        font.size = self.sizes[index][chosen];
                    } else {
                        font.name = if chosen == 0 { String::new() } else { self.families[chosen - 1].clone() };
                    }
                });
            }
        } else if checks.contains(&id) {
            let on = dialog.is_checked(id);
            self.change(|settings| *CHECKS[(id - CHECK) as usize].1(settings) = on);
        } else if let (INDENT, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.indent = INDENTS.start() + chosen as i32);
        } else if let (NEW_EOL, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.new_eol = if chosen == 1 { Eol::Lf } else { Eol::CrLf });
        }
    }
}
