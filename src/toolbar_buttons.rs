//! Which buttons of the toolbar are hidden, and the window to choose them in.
use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use crate::canvas::{Canvas, Round, mix};
use crate::commands as cmd;
use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::icons;
use crate::menu::Look;
use crate::toolbar::Choice;

/// The buttons that can be hidden, with their names in the settings file.
const NAMES: &[(u16, &str)] = &[
    (cmd::NEW, "new"),
    (cmd::OPEN, "open"),
    (cmd::SAVE, "save"),
    (cmd::UNDO, "undo"),
    (cmd::REDO, "redo"),
    (cmd::CUT, "cut"),
    (cmd::COPY, "copy"),
    (cmd::PASTE, "paste"),
    (cmd::FIND, "find"),
    (cmd::REPLACE, "replace"),
    (cmd::EXPLORER, "explorer"),
    (cmd::ON_TOP, "on_top"),
    (cmd::VIEW_EDITOR, "view_editor"),
    (cmd::VIEW_SPLIT, "view_split"),
    (cmd::VIEW_PREVIEW, "view_preview"),
    (cmd::HEADING_MENU, "heading"),
    (cmd::BOLD, "bold"),
    (cmd::ITALIC, "italic"),
    (cmd::STRIKE, "strike"),
    (cmd::CODE, "code"),
    (cmd::BULLETS, "bullets"),
    (cmd::NUMBERS, "numbers"),
    (cmd::TASKS, "tasks"),
    (cmd::QUOTE, "quote"),
    (cmd::ALERT_MENU, "alert"),
    (cmd::CODE_BLOCK, "code_block"),
    (cmd::LINK, "link"),
    (cmd::IMAGE, "picture"),
    (cmd::TABLE_SIZE, "table"),
    (cmd::FOOTNOTE, "footnote"),
    (cmd::RULE, "rule"),
    (cmd::COMMENT, "comment"),
    (cmd::DUPLICATE, "duplicate"),
    (cmd::MOVE_UP, "move_up"),
    (cmd::MOVE_DOWN, "move_down"),
    (cmd::FOLD, "collapse"),
    (cmd::UNFOLD, "expand"),
    (cmd::FOLD_ALL, "collapse_all"),
    (cmd::UNFOLD_ALL, "expand_all"),
    (cmd::PARTNER, "bracket"),
    (cmd::SORT, "sort"),
    (cmd::UNIQUE, "unique"),
    (cmd::NO_EMPTY, "no_empty"),
    (cmd::TRIM, "trim"),
    (cmd::UPPER, "upper"),
    (cmd::LOWER, "lower"),
    (cmd::DATE, "date"),
    (cmd::GO_TO, "go_to"),
    (cmd::WRAP, "wrap"),
    (cmd::LINE_NUMBERS, "line_numbers"),
    (cmd::SPACES, "spaces"),
    (cmd::MINIMAP, "minimap"),
];

/// The hidden buttons: a bit for each of `NAMES`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hidden(u64);

impl Hidden {
    pub fn read(names: &[String]) -> Hidden {
        let bits = names.iter().filter_map(|name| NAMES.iter().position(|(_, known)| known == name));
        Hidden(bits.fold(0, |all, bit| all | 1 << bit))
    }

    pub fn has(self, command: u16) -> bool {
        self.0 != 0 && NAMES.iter().position(|(known, _)| *known == command).is_some_and(|bit| self.0 >> bit & 1 != 0)
    }
}

/// The name of a button in the settings file, or `None` if it can't be hidden.
pub fn name(command: u16) -> Option<&'static str> {
    NAMES.iter().find(|(known, _)| *known == command).map(|(_, name)| *name)
}

/// Hides a button, or shows it again.
pub fn switch(names: &mut Vec<String>, command: u16) {
    let Some(name) = name(command) else { return };
    let before = names.len();
    names.retain(|hidden| hidden != name);
    if names.len() == before {
        names.push(name.to_string());
    }
}

/// Sizes at 96 dots per inch.
const WIDTH: i32 = 640;
const PAD: i32 = 20;
/// The room for the buttons. On their right is the bar that scrolls them if the screen is small.
const INNER: i32 = WIDTH - 2 * PAD;
const HELP: i32 = 24;
const TITLE: i32 = 24;
const BELOW_TITLE: i32 = 6;
const APART: i32 = 16;
/// Between two buttons, and inside one: for its icon, and for the tick.
const GAP: i32 = 6;
const ICON: i32 = 32;
const TICK: i32 = 26;
/// The controls: all buttons again, the kind of file, and the first button of each part.
const ALL: i32 = 10;
const KIND: i32 = 11;
const PART: i32 = 100;

const KINDS: [&str; 3] = ["Markdown", "Source code", "Plain text"];

/// Where things this wide go if as many as fit are in each line: the left side, and the line.
fn flow(widths: &[i32], most: i32, gap: i32) -> Vec<(i32, i32)> {
    let (mut left, mut line) = (0, 0);
    let place = |width: &i32| {
        if left > 0 && left + width > most {
            (left, line) = (0, line + 1);
        }
        let place = (left, line);
        left += width + gap;
        place
    };
    widths.iter().map(place).collect()
}

struct Chooser<'a> {
    /// The buttons for every file, and those for each of `KINDS`.
    parts: [Vec<Choice>; 4],
    /// The kind whose buttons are shown.
    kind: Cell<usize>,
    hidden: RefCell<Vec<String>>,
    apply: &'a dyn Fn(&[String]),
}

/// Lets somebody choose the buttons. Every change is applied at once. `kind` is which of `KINDS` comes first.
pub fn show(
    owner: HWND, look: Look, parts: [Vec<Choice>; 4], kind: usize, hidden: Vec<String>, apply: &dyn Fn(&[String]),
) -> Result<()> {
    let wide = |choice: &Choice| look.text_width(choice.name) * 96 / look.dpi + 3 + ICON + TICK;
    let widths = parts.each_ref().map(|part| part.iter().map(wide).collect::<Vec<i32>>());
    let places = widths.each_ref().map(|widths| flow(widths, INNER, GAP));
    let height = |part: usize| places[part].last().map_or(0, |(_, line)| (line + 1) * (FIELD + GAP) - GAP);
    let first = PAD - 6 + HELP + APART - 6 + TITLE + BELOW_TITLE;
    let second = first + height(0) + APART;
    let second_first = second + FIELD + BELOW_TITLE + 4;
    // The same for every kind, so that the window keeps its size.
    let end = second_first + (1..4).map(height).max().unwrap_or(0);
    let below = APART + FIELD + PAD - 4;
    let all = (end + below).min(Dialog::room(owner, &look));
    let dialog = Dialog::new(owner, look, "Toolbar buttons", WIDTH, all)?;
    dialog.start_body(0, WIDTH, all - below + APART / 2)?;
    let help = "Click a button to hide it or to show it. Hidden ones stay in the menus, and their shortcuts work.";
    dialog.help(help, PAD, PAD - 6, INNER - 8, HELP)?;
    dialog.heading("In every file", PAD, first - BELOW_TITLE - TITLE, INNER, TITLE)?;
    let chooser = Chooser { parts, kind: Cell::new(kind), hidden: RefCell::new(hidden), apply };
    let mut start = HWND::default();
    for (part, choices) in chooser.parts.iter().enumerate() {
        if part == 1 {
            dialog.heading("More in files with", PAD, second, 150, FIELD)?;
            dialog.list(KIND, &KINDS, kind, PAD + 150, second, 160)?;
        }
        let top = if part == 0 { first } else { second_first };
        for (index, choice) in choices.iter().enumerate() {
            let (left, line) = places[part][index];
            let area = [PAD + left, top + line * (FIELD + GAP), widths[part][index].min(INNER), FIELD];
            let button = dialog.sample(PART * (part as i32 + 1) + index as i32, &chooser.spoken(choice), area)?;
            if part == 0 && index == 0 {
                start = button;
            }
        }
    }
    dialog.end_body();
    dialog.show_body(end + 4);
    chooser.show_kind(&dialog);
    let bottom = all - PAD + 4 - FIELD;
    let text = "Show all again";
    dialog.button(ALL, text, PAD, bottom, dialog.width_of(text) + 32)?;
    dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - 92, bottom, 92)?;
    dialog.run(&chooser, start);
    Ok(())
}

impl Chooser<'_> {
    fn is_hidden(&self, choice: &Choice) -> bool {
        Hidden::read(&self.hidden.borrow()).has(choice.command)
    }

    /// For screen readers, which don't see the tick.
    fn spoken(&self, choice: &Choice) -> String {
        format!("{}, {}", choice.name, if self.is_hidden(choice) { "hidden" } else { "shown" })
    }

    fn choice(&self, id: i32) -> Option<&Choice> {
        self.parts.get(usize::try_from(id / PART - 1).ok()?)?.get((id % PART) as usize)
    }

    /// The control and the button for each of them.
    fn all(&self) -> impl Iterator<Item = (i32, &Choice)> {
        let of = |(part, choices): (usize, &'_ Vec<Choice>)| (part, choices.len());
        let counts: Vec<(usize, usize)> = self.parts.iter().enumerate().map(of).collect();
        let ids = counts.into_iter().flat_map(|(part, count)| {
            (0..count as i32).map(move |index| PART * (part as i32 + 1) + index)
        });
        ids.filter_map(|id| Some((id, self.choice(id)?)))
    }

    /// Shows the buttons for the chosen kind of file, and not those for the others.
    fn show_kind(&self, dialog: &Dialog) {
        for (id, _) in self.all().filter(|(id, _)| *id >= 2 * PART) {
            let is_shown = id / PART - 2 == self.kind.get() as i32;
            let _ = unsafe { ShowWindow(dialog.control(id), if is_shown { SW_SHOW } else { SW_HIDE }) };
        }
    }

    fn changed(&self, dialog: &Dialog) {
        // Some buttons are there for more than one kind of file.
        for (id, choice) in self.all() {
            let (control, text) = (dialog.control(id), self.spoken(choice));
            if Dialog::text_of(control) != text {
                unsafe {
                    let _ = SetWindowTextW(control, &HSTRING::from(text));
                    let _ = InvalidateRect(Some(control), None, false);
                }
            }
        }
        (self.apply)(&self.hidden.borrow());
    }
}

impl Content for Chooser<'_> {
    fn role(&self, id: i32) -> Role {
        match id {
            PART.. => Role::Own,
            _ if id == IDCANCEL.0 => Role::Main,
            _ => Role::Normal,
        }
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    /// A button with its icon and name. Those in the toolbar have a tick and the colour of what is turned on.
    fn draw_item(&self, dialog: &Dialog, item: &DRAWITEMSTRUCT) {
        let Some(choice) = self.choice(item.CtlID as i32) else { return };
        let (look, theme, area) = (&dialog.look, dialog.look.theme(), item.rcItem);
        let is_on = !self.is_hidden(choice);
        let has_focus = item.itemState.0 & (ODS_FOCUS.0 | ODS_NOFOCUSRECT.0) == ODS_FOCUS.0;
        let is_lit = dialog.is_hot(item.hwndItem) || item.itemState.0 & ODS_SELECTED.0 != 0;
        let mut fill = if is_on { mix(theme.editor, look.accent(), 48) } else { theme.editor };
        if is_lit {
            fill = mix(fill, theme.text, 20);
        }
        let mut canvas = Canvas::new(area.right, area.bottom);
        canvas.fill(area, &[theme.editor]);
        let border = if is_on || has_focus { look.accent() } else { mix(theme.border, theme.text, 40) };
        let line = look.scale(1).max(1) * if has_focus { 2 } else { 1 };
        canvas.framed(area, Round::all(look.scale(6)), line, border, &[fill]);
        canvas.show(item.hDC);
        let icon = RECT { right: look.scale(ICON), ..area };
        if is_on {
            dialog.icon(item.hDC, choice.icon, icon);
        } else {
            dialog.write(item.hDC, choice.icon, icon, look.icons, theme.muted, DT_CENTER);
        }
        let right = area.right - look.scale(TICK);
        let colour = if is_on { theme.text } else { theme.muted };
        let words = RECT { left: look.scale(ICON), right, ..area };
        dialog.write(item.hDC, choice.name, words, look.font(), colour, DT_LEFT);
        if is_on {
            dialog.write(item.hDC, icons::CHECK, RECT { left: right, ..area }, look.small_icons, theme.text, DT_CENTER);
        }
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        // The second click of two fast ones is reported as a double click.
        let is_click = code == BN_CLICKED || code == BN_DOUBLECLICKED;
        match id {
            KIND if code == CBN_SELCHANGE => {
                self.kind.set(dialog.chosen(KIND).unwrap_or(0));
                self.show_kind(dialog);
            }
            ALL if is_click => {
                // Also those that only another version knows.
                self.hidden.borrow_mut().clear();
                self.changed(dialog);
            }
            PART.. if is_click => {
                let Some(choice) = self.choice(id) else { return };
                switch(&mut self.hidden.borrow_mut(), choice.command);
                self.changed(dialog);
            }
            _ if id == IDCANCEL.0 => dialog.close(),
            _ => {}
        }
    }
}

#[cfg(test)]
pub fn all() -> impl Iterator<Item = &'static str> {
    NAMES.iter().map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands as cmd;

    #[test]
    fn every_button_has_a_name_of_its_own() {
        let mut names: Vec<&str> = all().collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert!(names.len() == count && count <= 64);
        assert!(names.iter().all(|name| name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_')));
    }

    #[test]
    fn what_this_version_does_not_know_stays() {
        let mut names = vec!["from_later".to_string(), "cut".to_string()];
        let has = |names: &[String]| [cmd::CUT, cmd::COPY].map(|command| Hidden::read(names).has(command));
        assert_eq!(has(&names), [true, false]);
        switch(&mut names, cmd::CUT);
        switch(&mut names, cmd::COPY);
        assert_eq!((has(&names), names.len()), ([false, true], 2));
        assert_eq!(names[0], "from_later");
        // The menus have no name, so nothing happens.
        switch(&mut names, cmd::FILE_MENU);
        assert!(names.len() == 2 && !Hidden::read(&names).has(cmd::FILE_MENU));
    }

    #[test]
    fn what_does_not_fit_goes_into_the_next_line() {
        assert_eq!(flow(&[40, 50, 60, 200, 10], 100, 6), [(0, 0), (46, 0), (0, 1), (0, 2), (0, 3)]);
        assert_eq!(flow(&[40, 54], 100, 6), [(0, 0), (46, 0)]);
        assert!(flow(&[], 100, 6).is_empty());
    }
}
