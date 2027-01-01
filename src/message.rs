//! A message or a question in the look of the program. It can have a list of files, and a click on one goes to it.
use std::cell::Cell;
use std::path::Path;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use crate::canvas::{Canvas, Round};
use crate::dialog::{Content, Dialog, FIELD, Role, height_of};
use crate::icons;
use crate::menu::Look;

const WIDTH: i32 = 460;
const PAD: i32 = 20;
/// The icon, and where the words beside it start.
const ICON: i32 = 24;
const WORDS: i32 = PAD + ICON + 10;
/// Between the first words and the others, and around the files.
const GAP: i32 = 4;
const AROUND: i32 = 14;
/// Words that need more than this can be scrolled.
const MOST_WORDS: i32 = 260;
/// Of the list with the files: a row, the room in its frame, and how many rows there are at most.
const ROW: i32 = 30;
const FRAME: i32 = 4;
pub const ROWS: usize = 8;
/// In a row: the icon, and the arrow at the end.
const ROW_ICON: i32 = 30;
const ARROW: i32 = 24;
/// Of a button: the least width, and what there is on both sides of its words.
const BUTTON: i32 = 92;
const BUTTON_PAD: i32 = 16;
/// The control number of the first file.
const FILE: i32 = 100;

pub struct Message<'a> {
    pub title: &'a str,
    pub icon: &'static str,
    /// What it is about, in bold.
    pub first: &'a str,
    pub text: &'a str,
    pub files: &'a [File],
    /// Below the files.
    pub note: &'a str,
    /// From the left.
    pub buttons: &'a [(MESSAGEBOX_RESULT, &'a str)],
    /// The button that Enter presses.
    pub main: MESSAGEBOX_RESULT,
}

pub struct File {
    /// With the folders that it is in.
    pub name: String,
    pub icon: &'static str,
    /// How many lines are new, and how many are gone.
    pub lines: Option<[usize; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    /// `IDCANCEL` also if the dialog was closed in another way.
    Button(MESSAGEBOX_RESULT),
    /// This one of the files was clicked.
    File(usize),
}

struct Shown<'a> {
    message: &'a Message<'a>,
    /// How many of the files have a row, and where the list is.
    rows: usize,
    list: [i32; 2],
    first_height: i32,
    answer: Cell<Answer>,
}

/// How many of the files are shown. If there are more than fit, the last row says how many.
fn rows(files: usize) -> usize {
    if files <= ROWS { files } else { ROWS - 1 }
}

/// For screen readers, which don't see the colours.
fn spoken(file: &File) -> String {
    let count = |count: usize, what: &str| match count {
        0 => String::new(),
        1 => format!(", 1 line {what}"),
        _ => format!(", {count} lines {what}"),
    };
    let [new, gone] = file.lines.unwrap_or_default();
    format!("{}{}{}", file.name, count(new, "added"), count(gone, "deleted"))
}

pub fn ask(owner: HWND, look: Look, message: &Message) -> Result<Answer> {
    let files = message.files;
    let rows = rows(files.len());
    let width = WIDTH - PAD - WORDS;
    let first = height_of(&look, message.first, width, true);
    let first_height = first.max(ICON);
    let top = PAD - 2;
    let words = top + first_height + GAP;
    let (all, high) = match message.text {
        "" => (0, 0),
        text => {
            let all = height_of(&look, text, width, false);
            (all, all.min(MOST_WORDS))
        }
    };
    let list_top = words + high + AROUND;
    let lines = rows + usize::from(rows < files.len());
    let list_height = if lines == 0 { 0 } else { lines as i32 * ROW + 2 * FRAME };
    let note = if message.note.is_empty() { 0 } else { height_of(&look, message.note, WIDTH - 2 * PAD, false) };
    let note_top = list_top + list_height + if lines == 0 { 0 } else { AROUND - GAP };
    let buttons = match (note, lines) {
        (0, 0) => list_top + GAP,
        (0, _) => list_top + list_height + AROUND + GAP,
        _ => note_top + note + AROUND + GAP,
    };
    let dialog = Dialog::new(owner, look, message.title, WIDTH, buttons + FIELD + PAD - 4)?;
    let is_long = all > high;
    if is_long {
        dialog.start_body(0, WIDTH, words + high)?;
    }
    // One line is as high as the middle of the icon.
    dialog.long_heading(message.first, [WORDS, top + (first_height - first) / 2, width, first])?;
    if all > 0 {
        dialog.long_help(message.text, [WORDS, words, width, all])?;
    }
    if is_long {
        dialog.end_body();
        dialog.show_body(words + all);
    }
    for (index, file) in files.iter().take(rows).enumerate() {
        let top = list_top + FRAME + index as i32 * ROW;
        dialog.sample(FILE + index as i32, &spoken(file), [PAD + FRAME, top, WIDTH - 2 * (PAD + FRAME), ROW])?;
    }
    if rows < files.len() {
        let top = list_top + FRAME + rows as i32 * ROW;
        let text = format!("and {} more", files.len() - rows);
        dialog.help(&text, PAD + FRAME + ROW_ICON, top, WIDTH - 2 * (PAD + FRAME) - ROW_ICON, ROW)?;
    }
    if note > 0 {
        dialog.long_help(message.note, [PAD, note_top, WIDTH - 2 * PAD, note])?;
    }
    let widths = message.buttons.iter().map(|(_, text)| (dialog.width_of(text) + 2 * BUTTON_PAD).max(BUTTON));
    let widths: Vec<i32> = widths.collect();
    let mut left = WIDTH - PAD - widths.iter().sum::<i32>() - 8 * (widths.len() as i32 - 1);
    let mut main = HWND::default();
    for ((id, text), width) in message.buttons.iter().zip(widths) {
        let button = dialog.button(id.0, text, left, buttons, width)?;
        if *id == message.main {
            main = button;
        }
        left += width + 8;
    }
    let list = [list_top, list_height];
    let shown = Shown { message, rows, list, first_height, answer: Cell::new(Answer::Button(IDCANCEL)) };
    dialog.run(&shown, main);
    Ok(shown.answer.get())
}

impl Shown<'_> {
    fn draw_icon(&self, dialog: &Dialog, dc: HDC) {
        let (look, theme) = (&dialog.look, dialog.look.theme());
        // Beside the first line, also if there are more.
        let (top, height) = (PAD - 2, self.first_height.min(ICON));
        let area = [PAD, top, PAD + ICON, top + height].map(|size| look.scale(size));
        let area = RECT { left: area[0], top: area[1], right: area[2], bottom: area[3] };
        dialog.write(dc, self.message.icon, area, look.icons, theme.changes[0], DT_CENTER);
    }
}

impl Content for Shown<'_> {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (look, theme) = (&dialog.look, dialog.look.theme());
        self.draw_icon(dialog, dc);
        let [top, height] = self.list;
        if height > 0 {
            let (width, height) = (look.scale(WIDTH - PAD) - look.scale(PAD), look.scale(height));
            let mut canvas = Canvas::new(width, height);
            let whole = RECT { left: 0, top: 0, right: width, bottom: height };
            canvas.fill(whole, &[theme.editor]);
            let line = look.scale(1).max(1);
            canvas.framed(whole, Round::all(look.scale(6)), line, theme.border, &[theme.editor]);
            canvas.show_at(dc, look.scale(PAD), look.scale(top));
        }
    }

    fn paint_body(&self, dialog: &Dialog, dc: HDC) {
        self.draw_icon(dialog, dc);
    }

    fn role(&self, id: i32) -> Role {
        match id {
            FILE.. => Role::Own,
            _ if id == self.message.main.0 => Role::Main,
            _ => Role::Normal,
        }
    }

    fn default_button(&self) -> i32 {
        self.message.main.0
    }

    /// A row with a file: its icon, its name and folder, and how many lines changed.
    fn draw_item(&self, dialog: &Dialog, item: &DRAWITEMSTRUCT) {
        let Some(file) = self.message.files.get((item.CtlID as i32 - FILE) as usize) else { return };
        let (look, theme, area) = (&dialog.look, dialog.look.theme(), item.rcItem);
        let has_focus = item.itemState.0 & (ODS_FOCUS.0 | ODS_NOFOCUSRECT.0) == ODS_FOCUS.0;
        let is_lit = has_focus || dialog.is_hot(item.hwndItem) || item.itemState.0 & ODS_SELECTED.0 != 0;
        let mut canvas = Canvas::new(area.right, area.bottom);
        canvas.fill(area, &[theme.editor]);
        let round = Round::all(look.scale(4));
        if has_focus {
            canvas.framed(area, round, look.scale(1).max(1), look.accent(), &[theme.hover]);
        } else if is_lit {
            canvas.shape(area, round, &[theme.hover], 256);
        }
        canvas.show(item.hDC);
        let coloured = icons::colour(file.icon, theme.dark).filter(|_| look.coloured.get());
        let icon = RECT { right: look.scale(ROW_ICON), ..area };
        dialog.write(item.hDC, file.icon, icon, look.small_icons, coloured.unwrap_or(theme.muted), DT_CENTER);
        let mut right = area.right - look.scale(ARROW);
        if is_lit {
            let arrow = RECT { left: right, ..area };
            dialog.write(item.hDC, icons::RIGHT, arrow, look.small_icons, theme.muted, DT_CENTER);
        }
        let [new, gone] = file.lines.unwrap_or_default();
        for (count, sign, colour) in [(gone, '−', theme.changes[2]), (new, '+', theme.changes[1])] {
            if count > 0 {
                let text = format!("{sign}{count}");
                let left = right - look.text_width(&text) - look.scale(2);
                dialog.write(item.hDC, &text, RECT { left, right, ..area }, look.font(), colour, DT_RIGHT);
                right = left - look.scale(6);
            }
        }
        let path = Path::new(&file.name);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let folder = path.parent().unwrap_or(Path::new("")).to_string_lossy();
        let left = look.scale(ROW_ICON);
        let end = (left + look.text_width(&name) + look.scale(2)).min(right);
        dialog.write(item.hDC, &name, RECT { left, right: end, ..area }, look.font(), theme.text, DT_LEFT);
        let beside = RECT { left: end + look.scale(8), right, ..area };
        // Less than this only has dots in it.
        if beside.right - beside.left > look.scale(24) {
            dialog.write(item.hDC, &folder, beside, look.font(), theme.faint, DT_LEFT);
        }
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        let button = self.message.buttons.iter().find(|(button, _)| button.0 == id);
        self.answer.set(match button {
            _ if code != BN_CLICKED => return,
            Some((button, _)) => Answer::Button(*button),
            None if id == IDCANCEL.0 => Answer::Button(IDCANCEL),
            None if (FILE..FILE + self.rows as i32).contains(&id) => Answer::File((id - FILE) as usize),
            None => return,
        });
        dialog.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_room_for_some_files() {
        assert_eq!([0, 1, 8, 9, 40].map(rows), [0, 1, 8, 7, 7]);
    }

    #[test]
    fn a_file_is_read_out_with_its_changes() {
        let file = |lines| spoken(&File { name: "src/a.rs".into(), icon: icons::NEW, lines });
        assert_eq!(file(None), "src/a.rs");
        assert_eq!(file(Some([0, 0])), "src/a.rs");
        assert_eq!(file(Some([2, 1])), "src/a.rs, 2 lines added, 1 line deleted");
    }
}
