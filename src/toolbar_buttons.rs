//! Which buttons of the toolbar are hidden, and the window to choose them in.
use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use crate::canvas::{Canvas, Round, inside};
use crate::commands as cmd;
use crate::dialog::{Content, Dialog, FIELD, Role, Tick};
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
    (cmd::REVERT, "revert"),
    (cmd::SEARCH_FILES, "search_files"),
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

/// Hides all buttons of a group, or shows them if some are hidden.
fn switch_group(names: &mut Vec<String>, commands: &[u16]) {
    let hidden = Hidden::read(names);
    let are_shown = !commands.iter().any(|command| hidden.has(*command));
    for command in commands.iter().filter(|command| are_shown || hidden.has(**command)) {
        switch(names, *command);
    }
}

/// Sizes at 96 dots per inch.
const SIDE: i32 = 156;
const PAD: i32 = 20;
const LEFT: i32 = SIDE + PAD;
/// The bar that says what hiding does not change, as high as the page beside it.
const INFO: i32 = PAD - 6;
/// Where the boxes start.
const TOP: i32 = INFO + FIELD + GAP;
/// A box: the part with the name of its group, a row with a button, and what is around both, on all sides. These and all
/// other places of boxes are even, so that what is around rows is the same everywhere at 150 % too.
const HEAD: i32 = 36;
const ROW: i32 = 28;
const AROUND: i32 = 4;
const BELOW_HEAD: i32 = 2;
/// Between boxes.
const GAP: i32 = 12;
/// In a row: the square with the tick, the icon, and the name.
const TICK: i32 = 7;
const SQUARE: i32 = 18;
const ICON: i32 = 32;
const TEXT: i32 = 62;
/// How wide a column can be.
const LEAST: i32 = 230;
const MOST: i32 = 320;
/// The controls: all buttons again, the pages, and the first button of each page. The groups of a page come after its
/// buttons.
const ALL: i32 = 10;
const PAGE: i32 = 20;
const PART: i32 = 100;
const GROUP: i32 = 50;

const PAGES: [(&str, &str); 4] = [
    ("Main toolbar", icons::TOOLBAR),
    ("Markdown", icons::MARKDOWN),
    ("Source code", icons::FILE_CODE),
    ("Plain text", icons::PLAIN),
];

fn box_height(buttons: usize) -> i32 {
    HEAD + AROUND + buttons as i32 * ROW + AROUND
}

/// Where the row with the name is in a box. It reaches a little below what is drawn, see `draw_item`.
fn head_area([left, top, width, _]: [i32; 4]) -> [i32; 4] {
    [left + AROUND, top + AROUND, width - 2 * AROUND, HEAD - 2 * AROUND + BELOW_HEAD]
}

fn row_area([left, top, width, _]: [i32; 4], index: i32) -> [i32; 4] {
    [left + AROUND, top + HEAD + AROUND + index * ROW, width - 2 * AROUND, ROW]
}

/// The column and the top of each box with this many buttons. Each goes below the column that is shorter so far.
fn columns(buttons: &[usize]) -> Vec<(usize, i32)> {
    let mut ends = [0; 2];
    let place = |buttons: &usize| {
        let column = usize::from(ends[1] < ends[0]);
        let top = ends[column];
        ends[column] += box_height(*buttons) + GAP;
        (column, top)
    };
    buttons.iter().map(place).collect()
}

/// A group of the toolbar.
struct Group {
    name: &'static str,
    buttons: Vec<Choice>,
    /// Left, top, width and height of its box.
    area: [i32; 4],
}

struct Chooser<'a> {
    /// Those of the first row, and those for markdown, code and plain text.
    pages: [Vec<Group>; 4],
    page: Cell<usize>,
    height: i32,
    hidden: RefCell<Vec<String>>,
    apply: &'a dyn Fn(&[String]),
}

/// What a row is for.
enum Row<'a> {
    Group(&'a Group),
    Button(&'a Choice),
}

fn groups(buttons: Vec<Choice>, width: i32) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for button in buttons {
        match groups.last_mut().filter(|group| group.name == button.group) {
            Some(group) => group.buttons.push(button),
            None => groups.push(Group { name: button.group, buttons: vec![button], area: [0; 4] }),
        }
    }
    let counts: Vec<usize> = groups.iter().map(|group| group.buttons.len()).collect();
    for (group, (column, top)) in groups.iter_mut().zip(columns(&counts)) {
        let left = LEFT + column as i32 * (width + GAP);
        group.area = [left, TOP + top, width, box_height(group.buttons.len())];
    }
    groups
}

fn end_of(page: &[Group]) -> i32 {
    page.iter().map(|group| group.area[1] + group.area[3]).max().unwrap_or(TOP)
}

/// Lets somebody choose the buttons. Every change is applied at once. `page` is the one that is shown first.
pub fn show(
    owner: HWND, look: Look, pages: [Vec<Choice>; 4], page: usize, hidden: Vec<String>, apply: &dyn Fn(&[String]),
) -> Result<()> {
    let widest = pages.iter().flatten().map(|button| look.text_width(button.name)).max().unwrap_or(0);
    let column = (widest * 96 / look.dpi + 3 + TEXT + 8 + 2 * AROUND).clamp(LEAST, MOST) / 2 * 2;
    let pages = pages.map(|buttons| groups(buttons, column));
    let inner = 2 * column + GAP;
    let width = LEFT + inner + PAD;
    // The same for every page, so that the window keeps its size.
    let end = pages.iter().map(|page| end_of(page)).max().unwrap_or(TOP);
    let below = GAP + FIELD + PAD - 4;
    let height = (end + below).min(Dialog::room(owner, &look));
    let dialog = Dialog::new(owner, look, "Toolbar buttons", width, height)?;
    let chooser = Chooser { pages, page: Cell::new(page), height, hidden: RefCell::new(hidden), apply };
    let mut first = HWND::default();
    for (index, (name, _)) in PAGES.iter().enumerate() {
        let button = dialog.button(PAGE + index as i32, name, 10, INFO + index as i32 * 36, SIDE - 20)?;
        if index == page {
            first = button;
        }
    }
    dialog.start_body(SIDE, width - SIDE, height - below + 4)?;
    let help = "Hidden buttons stay in the menus, and their shortcuts still work.";
    dialog.info(help, [LEFT, INFO, inner, FIELD])?;
    for (index, page) in chooser.pages.iter().enumerate() {
        let (part, mut next) = (PART * (index as i32 + 1), 0);
        for (number, group) in page.iter().enumerate() {
            let text = chooser.spoken(&Row::Group(group));
            dialog.sample(part + GROUP + number as i32, &text, head_area(group.area))?;
            for (row, button) in group.buttons.iter().enumerate() {
                let area = row_area(group.area, row as i32);
                dialog.sample(part + next, &chooser.spoken(&Row::Button(button)), area)?;
                next += 1;
            }
        }
    }
    dialog.end_body();
    let bottom = height - PAD + 4 - FIELD;
    let text = "Show all again";
    dialog.button(ALL, text, LEFT, bottom, dialog.width_of(text) + 32)?;
    dialog.button(IDCANCEL.0, "Close", width - PAD - 92, bottom, 92)?;
    chooser.show_page(&dialog, page);
    dialog.run(&chooser, first);
    Ok(())
}

impl Chooser<'_> {
    fn is_shown(&self, button: &Choice) -> bool {
        !Hidden::read(&self.hidden.borrow()).has(button.command)
    }

    fn shown_of(&self, group: &Group) -> usize {
        group.buttons.iter().filter(|button| self.is_shown(button)).count()
    }

    /// For screen readers, which don't see the tick.
    fn spoken(&self, row: &Row) -> String {
        match row {
            Row::Button(button) if self.is_shown(button) => format!("{}, shown", button.name),
            Row::Button(button) => format!("{}, hidden", button.name),
            Row::Group(group) => match self.shown_of(group) {
                0 => format!("Group {}, hidden", group.name),
                shown => format!("Group {}, {shown} of {} shown", group.name, group.buttons.len()),
            },
        }
    }

    fn row(&self, id: i32) -> Option<Row<'_>> {
        let page = self.pages.get(usize::try_from(id / PART - 1).ok()?)?;
        let index = (id % PART) as usize;
        match index.checked_sub(GROUP as usize) {
            Some(group) => page.get(group).map(Row::Group),
            None => page.iter().flat_map(|group| &group.buttons).nth(index).map(Row::Button),
        }
    }

    /// The control numbers of all rows, with what they are for.
    fn rows(&self) -> impl Iterator<Item = (i32, Row<'_>)> {
        (PART..PART * (self.pages.len() as i32 + 1)).filter_map(|id| Some((id, self.row(id)?)))
    }

    fn show_page(&self, dialog: &Dialog, page: usize) {
        self.page.set(page);
        dialog.show_body(end_of(&self.pages[page]) + 4);
        for (id, _) in self.rows() {
            let is_shown = id / PART - 1 == page as i32;
            let _ = unsafe { ShowWindow(dialog.control(id), if is_shown { SW_SHOW } else { SW_HIDE }) };
        }
        dialog.redraw();
    }

    fn changed(&self, dialog: &Dialog) {
        // Some buttons are there for more than one kind of file, and the groups say how many are shown.
        for (id, row) in self.rows() {
            let (control, text) = (dialog.control(id), self.spoken(&row));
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
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        dialog.paint_side(dc, SIDE, self.height);
    }

    /// The boxes. The row with the name of the group has the colour of bars.
    fn paint_body(&self, dialog: &Dialog, dc: HDC) {
        let (look, theme) = (&dialog.look, dialog.look.theme());
        let width = self.pages.iter().flatten().map(|group| group.area[0] + group.area[2]).max().unwrap_or(LEFT) - LEFT;
        dialog.paint_info(dc, [LEFT, INFO, width, FIELD]);
        let line = look.scale(1).max(1);
        for group in &self.pages[self.page.get()] {
            let [left, top, width, height] = group.area;
            let (right, bottom, head) = (look.scale(left + width), look.scale(top + height), look.scale(top + HEAD));
            let (left, top) = (look.scale(left), look.scale(top));
            let (width, height, head) = (right - left, bottom - top, head - top);
            let whole = RECT { left: 0, top: 0, right: width, bottom: height };
            let mut canvas = Canvas::new(width, height);
            canvas.fill(whole, &[theme.editor]);
            let round = look.scale(6);
            canvas.framed(whole, Round::all(round), line, theme.border, &[theme.bar]);
            let below = RECT { top: head, ..inside(whole, line) };
            canvas.shape(below, Round::all(round - line), &[theme.editor], 256);
            canvas.fill(RECT { bottom: head + round, ..below }, &[theme.editor]);
            canvas.fill(RECT { bottom: head + line, ..below }, &[theme.border]);
            canvas.show_at(dc, left, top);
        }
    }

    fn role(&self, id: i32) -> Role {
        match id {
            PART.. => Role::Own,
            _ if id == IDCANCEL.0 => Role::Main,
            PAGE.. => {
                let page = (id - PAGE) as usize;
                Role::Page { shown: page == self.page.get(), icon: PAGES.get(page).map_or("", |page| page.1) }
            }
            _ => Role::Normal,
        }
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    /// A row with its tick. That of a group also says how many of its buttons are shown.
    fn draw_item(&self, dialog: &Dialog, item: &DRAWITEMSTRUCT) {
        let Some(row) = self.row(item.CtlID as i32) else { return };
        let (look, theme, mut area) = (&dialog.look, dialog.look.theme(), item.rcItem);
        let line = look.scale(1).max(1);
        let whole = area;
        if let Row::Group(_) = row {
            // As far from the line below it as from the one above.
            area.bottom += line - look.scale(BELOW_HEAD);
        }
        let has_focus = item.itemState.0 & (ODS_FOCUS.0 | ODS_NOFOCUSRECT.0) == ODS_FOCUS.0;
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        let is_hot = dialog.is_hot(item.hwndItem) || pressed;
        let behind = if let Row::Group(_) = row { theme.bar } else { theme.editor };
        let fill = if is_hot { theme.hover } else { behind };
        let mut canvas = Canvas::new(whole.right, whole.bottom);
        canvas.fill(whole, &[behind]);
        let round = Round::all(look.scale(4));
        if has_focus {
            canvas.framed(area, round, line, look.accent(), &[fill]);
        } else {
            canvas.shape(area, round, &[fill], 256);
        }
        canvas.show(item.hDC);
        let tick = match row {
            Row::Button(button) if self.is_shown(button) => Tick::On,
            Row::Button(_) => Tick::Off,
            Row::Group(group) => match self.shown_of(group) {
                0 => Tick::Off,
                shown if shown == group.buttons.len() => Tick::On,
                _ => Tick::Some,
            },
        };
        let side = look.scale(SQUARE);
        let (left, top) = (look.scale(TICK), (area.bottom - side) / 2);
        let square = RECT { left, top, right: left + side, bottom: top + side };
        dialog.draw_tick(item.hDC, square, tick, pressed, is_hot, fill);
        let colour = if tick == Tick::Off { theme.muted } else { theme.text };
        let words = RECT { left: look.scale(TEXT), right: area.right - look.scale(8), ..area };
        match row {
            Row::Button(button) => {
                let icon = RECT { left: look.scale(ICON), right: look.scale(TEXT - 4), ..area };
                match tick {
                    Tick::Off => dialog.write(item.hDC, button.icon, icon, look.icons, theme.faint, DT_CENTER),
                    _ => dialog.icon(item.hDC, button.icon, icon),
                }
                dialog.write(item.hDC, button.name, words, look.font(), colour, DT_LEFT);
            }
            Row::Group(group) => {
                let count = match self.shown_of(group) {
                    0 => "Hidden".to_string(),
                    shown => format!("{shown} of {}", group.buttons.len()),
                };
                dialog.write(item.hDC, &count, words, look.font(), theme.muted, DT_RIGHT);
                let name = RECT { left: look.scale(ICON + 2), right: words.right - look.text_width(&count), ..area };
                dialog.write(item.hDC, group.name, name, dialog.bold(), colour, DT_LEFT);
            }
        }
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        // The second click of two fast ones is reported as a double click.
        if code != BN_CLICKED && code != BN_DOUBLECLICKED {
            return;
        }
        match id {
            ALL => {
                // Also those that only another version knows.
                self.hidden.borrow_mut().clear();
                self.changed(dialog);
            }
            PART.. => {
                let Some(row) = self.row(id) else { return };
                match row {
                    Row::Button(button) => switch(&mut self.hidden.borrow_mut(), button.command),
                    Row::Group(group) => {
                        let commands: Vec<u16> = group.buttons.iter().map(|button| button.command).collect();
                        switch_group(&mut self.hidden.borrow_mut(), &commands);
                    }
                }
                self.changed(dialog);
            }
            _ if id == IDCANCEL.0 => dialog.close(),
            PAGE.. if PAGES.len() as i32 > id - PAGE => self.show_page(dialog, (id - PAGE) as usize),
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
    fn a_group_is_switched_as_a_whole() {
        let group = [cmd::CUT, cmd::COPY, cmd::PASTE];
        let hidden = |names: &[String]| group.map(|command| Hidden::read(names).has(command));
        let mut names = vec!["copy".to_string(), "save".to_string()];
        switch_group(&mut names, &group);
        assert_eq!((hidden(&names), names.len()), ([false; 3], 1));
        switch_group(&mut names, &group);
        assert_eq!((hidden(&names), names.len()), ([true; 3], 4));
        switch_group(&mut names, &group);
        assert_eq!(names, ["save"]);
    }

    #[test]
    fn there_is_as_much_on_all_sides_of_the_rows() {
        for dpi in [96, 120, 144, 168, 192, 240] {
            let scale = |size: i32| size * dpi / 96;
            let line = scale(1).max(1);
            for (left, top) in [(LEFT, TOP), (LEFT + LEAST + GAP, TOP + box_height(3) + GAP)] {
                let area = [left, top, LEAST, box_height(4)];
                let (first, last) = (row_area(area, 0), row_area(area, 3));
                // From the lines around them, which are inside the box, and the one below the name.
                let gaps = [
                    scale(first[0]) - scale(left) - line,
                    scale(left + LEAST) - line - scale(first[0] + first[2]),
                    scale(first[1]) - scale(top + HEAD) - line,
                    scale(top + area[3]) - line - scale(last[1] + last[3]),
                ];
                let (least, most) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
                assert!(most - least <= i32::from(dpi % 48 != 0) && *least >= 3, "{dpi}: {gaps:?}");
            }
        }
    }

    #[test]
    fn boxes_go_where_there_is_more_room() {
        let box_ = |buttons: i32| HEAD + 2 * AROUND + buttons * ROW;
        let places = columns(&[4, 5, 1, 4]);
        let below = |buttons: i32| box_(buttons) + GAP;
        assert_eq!(places, [(0, 0), (1, 0), (0, below(4)), (1, below(5))]);
        assert_eq!(columns(&[2, 2, 2]), [(0, 0), (1, 0), (0, below(2))]);
        assert!(columns(&[]).is_empty());
    }
}
