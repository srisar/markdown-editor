//! What was put aside: the page of the panel with all of it, and bringing it back. After a switch to the branch that
//! something is from, the strip on the page with the changes offers it.
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use mdcore::git::{Aside, State, age};
use windows::Win32::UI::Controls::ODS_SELECTED;

use super::changes::{look_of, word_of};
use super::explorer::{file_icon, track_leaving, write};
use super::panel::{Page, hover_colour};
use super::review::ROW;
use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::git::aside::{self, Kept, Looked};
use crate::git::{self, Action, Blocking, Clash};
use crate::gloss::{EDGE, ROUND};
use crate::message::{Answer, File, Message};
use crate::picker::name_window;

/// In a row: before the icon, and where the words start.
const PAD: i32 = 12;
const WORDS: i32 = 34;

pub(super) struct Asides {
    pub list: RowList,
    /// The files of everything that was put aside, by the names of their commits, and where the repository is. Another
    /// folder for the same one has the same commits.
    files: RefCell<HashMap<String, Vec<Kept>>>,
    root: RefCell<Option<PathBuf>>,
    /// The one that shows its files, and which of these is shown, if it isn't just the first.
    opened: RefCell<String>,
    chosen: Cell<Option<usize>>,
    /// The branches where somebody closed the strip, until the next switch.
    closed: RefCell<Vec<(PathBuf, String)>>,
    /// The branch that somebody went to just now, until Git says that it is there.
    reached: RefCell<Option<(PathBuf, String)>>,
}

impl Asides {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<Asides> {
        let list = RowList::new(panel, instance, Some(list_procedure))?;
        let _ = name_window(list.hwnd, "Put aside");
        Ok(Asides {
            list,
            files: RefCell::default(),
            root: RefCell::default(),
            opened: RefCell::default(),
            chosen: Cell::default(),
            closed: RefCell::default(),
            reached: RefCell::default(),
        })
    }

    pub fn set_look(&self, look: &menu::Look) {
        let theme = look.theme();
        self.list.bar.set_look(theme, theme.bar);
        self.list.set_row_height(look.scale(ROW));
    }
}

extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.panel.aside.list.hwnd == list)
        .and_then(|app| app.asides_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(list, message, wparam, lparam) })
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Row {
    /// What was put aside together: its name, and below that where it is from.
    Name(usize),
    About(usize),
    /// One of the files of the one that is open.
    File(usize),
}

/// `opened` is the one that shows its files.
fn rows(count: usize, opened: usize, files: usize) -> Vec<Row> {
    let of = |index: usize| {
        let files = if index == opened { files } else { 0 };
        [Row::Name(index), Row::About(index)].into_iter().chain((0..files).map(Row::File))
    };
    (0..count).flat_map(of).collect()
}

/// Where the keyboard goes: the second row of a name can't be chosen.
fn landing(rows: &[Row], before: Option<usize>, row: usize) -> usize {
    match rows.get(row) {
        Some(Row::About(_)) if before.is_some_and(|before| before + 1 == row) && row + 1 < rows.len() => row + 1,
        Some(Row::About(_)) => row - 1,
        _ => row,
    }
}

fn files_text(count: usize) -> String {
    if count == 1 { "1 file".into() } else { format!("{count} files") }
}

fn age_of(aside: &Aside) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_secs() as i64);
    age(now - aside.time)
}

/// What the strip says.
pub(super) fn offer_text(aside: &Aside) -> String {
    format!("You put {} aside here {}.", files_text(aside.count.unwrap_or_default()), age_of(aside))
}

/// The name of what was put aside, and where it is from. `files` is how many there are, if that is known.
fn words_of(aside: &Aside, files: Option<usize>) -> [String; 2] {
    let files = aside.count.or(files).map(files_text);
    let branch = aside.branch.as_deref().unwrap_or("no branch");
    let mut about = format!("{branch}, {}", age_of(aside));
    if let (Some(_), Some(files)) = (&aside.name, &files) {
        about += &format!(", {files}");
    }
    [aside.name.clone().or(files).unwrap_or("Changes".into()), about]
}

impl App {
    // ---- After a switch

    /// What Stryk put aside on this branch. Others may keep something there for other reasons.
    pub(super) fn aside_here(&self) -> Option<Aside> {
        let here = self.branch_here()?;
        if self.panel.aside.closed.borrow().contains(&here) {
            return None;
        }
        self.asides().into_iter().find(|aside| aside.count.is_some() && aside.branch.as_ref() == Some(&here.1))
    }

    /// The repository that is shown, and its branch.
    fn branch_here(&self) -> Option<(PathBuf, String)> {
        self.panel.review.root().zip(self.branch_name())
    }

    /// Takes the strip away until somebody comes back to this branch.
    pub(super) fn forget_offer(&self) {
        self.panel.aside.closed.borrow_mut().extend(self.branch_here());
        self.arrange();
    }

    /// Somebody went to this branch. Once Git says what is there, the strip comes if there is something for it.
    pub(super) fn offer_on(&self, root: PathBuf, branch: String) {
        let place = (root, branch);
        self.panel.aside.closed.borrow_mut().retain(|closed| *closed != place);
        self.panel.aside.reached.replace(Some(place));
        // Git can have said so already, while it still did the rest.
        self.arrange_strip();
        self.offer_asides();
    }

    /// Git has answered.
    pub(super) fn offer_asides(&self) {
        let reached = &self.panel.aside.reached;
        if reached.borrow().is_none() || *reached.borrow() != self.branch_here() {
            return;
        }
        reached.take();
        let Some(aside) = self.aside_here() else { return };
        if self.panel_height() > 0 && self.is_page_shown(Page::Search) {
            // That is being used for something else.
            let count = aside.count.unwrap_or_default();
            let what = if count == 1 { "1 file is" } else { &format!("{count} files are") };
            return self.notify(&format!("{what} put aside here. Click Changes to bring them back"));
        }
        self.set_panel_page(Page::Changes);
        self.show_panel();
    }

    // ---- The page

    /// Opens the page.
    pub(super) fn show_asides(&self) {
        self.panel.aside.opened.borrow_mut().clear();
        self.set_panel_page(Page::Aside);
        if self.show_panel() && self.panel.page.get() == Page::Aside {
            let _ = unsafe { SetFocus(Some(self.panel.aside.list.hwnd)) };
        }
    }

    pub(super) fn aside_count(&self) -> usize {
        self.asides().len()
    }

    fn opened_aside(&self) -> Option<(usize, Aside)> {
        let opened = self.panel.aside.opened.borrow();
        self.asides().into_iter().enumerate().find(|(_, aside)| aside.id == *opened)
    }

    /// How many files something has, if that is known.
    fn known_files(&self, aside: &Aside) -> Option<usize> {
        self.panel.aside.files.borrow().get(&aside.id).map(Vec::len)
    }

    pub(super) fn aside_rows(&self) -> Vec<Row> {
        let Some((index, aside)) = self.opened_aside() else { return Vec::new() };
        rows(self.aside_count(), index, self.known_files(&aside).unwrap_or(0))
    }

    /// Fills the list. What was open stays open, if it is still there.
    pub(super) fn fill_asides(&self) {
        let (own, all) = (&self.panel.aside, self.asides());
        let Some(first) = all.first() else { return self.set_panel_page(Page::Changes) };
        if self.opened_aside().is_none() {
            own.opened.replace(first.id.clone());
            own.chosen.set(None);
        }
        if *own.root.borrow() != self.panel.review.root() {
            own.root.replace(self.panel.review.root());
            own.files.borrow_mut().clear();
        }
        if let Some(root) = self.panel.review.root()
            && all.iter().any(|aside| self.known_files(aside).is_none())
        {
            aside::look(self.hwnd, WM_ASIDES, root, all);
        }
        let rows = self.aside_rows();
        let chosen = own.chosen.get().and_then(|file| rows.iter().position(|row| *row == Row::File(file)));
        let name = self.opened_aside().and_then(|(index, _)| rows.iter().position(|row| *row == Row::Name(index)));
        let row = chosen.or(name);
        own.list.fill(rows.len(), row, own.list.scroll().first);
        own.list.show(row.unwrap_or(0));
        self.arrange_panel();
        self.show_kept();
    }

    /// The files of everything are there.
    pub(super) fn asides_looked_at(&self, Looked { root, files }: Looked) {
        // Without an answer, asking again would not end.
        if self.panel.review.root() != Some(root) || files.is_empty() {
            return;
        }
        self.panel.aside.files.replace(files);
        if self.panel.page.get() == Page::Aside {
            self.fill_asides();
        }
    }

    /// Shows the texts of the file that was chosen, or else of the first one.
    fn show_kept(&self) {
        let (own, review) = (&self.panel.aside, &self.panel.review);
        let kept = {
            let files = own.files.borrow();
            files.get(&*own.opened.borrow()).and_then(|all| all.get(own.chosen.get().unwrap_or(0))).cloned()
        };
        review.number.set(review.number.get() + 1);
        review.reaches.set(false);
        match kept.zip(review.root()) {
            Some((kept, root)) => {
                if review.wanted.replace(Some(kept.file.path.clone())).as_ref() != Some(&kept.file.path) {
                    review.trouble.set("");
                }
                aside::compare(self.hwnd, WM_REVIEWED, review.number.get(), root, kept);
            }
            None => {
                review.wanted.take();
                review.both.take();
                review.redraw_texts();
            }
        }
        self.panel.redraw_top();
    }

    /// Goes to a row: a file shows its texts, and a name opens what it is for.
    fn choose_row(&self, row: usize) {
        let (own, rows) = (&self.panel.aside, self.aside_rows());
        match rows.get(row) {
            Some(Row::File(file)) => {
                own.chosen.set(Some(*file));
                own.list.select(Some(row));
                own.list.show(row);
                own.list.redraw();
                self.show_kept();
            }
            Some(Row::Name(index) | Row::About(index)) => {
                if let Some(aside) = self.asides().get(*index) {
                    if own.opened.replace(aside.id.clone()) != aside.id {
                        // Its first file can be one that was shown before, with another text.
                        self.panel.review.is_other.set(true);
                    }
                    own.chosen.set(None);
                    self.fill_asides();
                }
            }
            None => {}
        }
    }

    fn asides_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let list = &self.panel.aside.list;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.notify("");
                let _ = unsafe { SetFocus(Some(list.hwnd)) };
                if let Some(row) = list.row_at(x, y) {
                    self.choose_row(row);
                }
            }
            // The list would follow the mouse while the button is down.
            WM_LBUTTONUP => {}
            WM_MOUSEMOVE => {
                let before = list.hot();
                list.set_hot(list.row_at(x, y));
                if list.hot() != before {
                    // Both rows of a name are lit together.
                    list.redraw();
                }
                track_leaving(list.hwnd);
            }
            WM_MOUSELEAVE => {
                list.set_hot(None);
                list.redraw();
            }
            WM_MOUSEWHEEL => list.turn_wheel(wparam),
            WM_KEYDOWN => match VIRTUAL_KEY(wparam.0 as u16) {
                VK_RETURN if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 => self.bring_chosen_back(),
                VK_RETURN | VK_SPACE | VK_TAB => {}
                VK_DELETE => self.delete_chosen(),
                VK_ESCAPE | VK_BACK => self.show_changes(),
                _ => {
                    let before = list.selected();
                    let done = list.at_once(|| unsafe { DefSubclassProc(list.hwnd, message, wparam, lparam) });
                    list.bar.follow(list.scroll());
                    if let Some(row) = list.selected().filter(|row| Some(*row) != before) {
                        self.choose_row(landing(&self.aside_rows(), before, row));
                    }
                    return Some(done);
                }
            },
            // The list would look for a row that starts with the letter.
            WM_CHAR => {}
            LB_GETTEXT | LB_GETTEXTLEN => {
                let text = self.row_text(wparam.0);
                return Some(list.give_text(message, wparam, lparam, &text));
            }
            WM_ERASEBKGND => return Some(list.erase(wparam, self.theme.get().bar)),
            WM_SETFOCUS | WM_KILLFOCUS => {
                list.redraw();
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// For screen readers.
    fn row_text(&self, row: usize) -> String {
        match self.aside_rows().get(row) {
            Some(Row::File(file)) => self.opened_file(*file).map_or(String::new(), |file| {
                let what = word_of(file.state);
                format!("{}, {what}", file.path.file_name().unwrap_or_default().to_string_lossy())
            }),
            Some(row @ (Row::Name(index) | Row::About(index))) => {
                let words = self.asides().get(*index).map(|aside| words_of(aside, self.known_files(aside)));
                words.map_or(String::new(), |[name, about]| if let Row::Name(_) = row { name } else { about })
            }
            None => String::new(),
        }
    }

    fn opened_file(&self, file: usize) -> Option<git::Listed> {
        let own = &self.panel.aside;
        own.files.borrow().get(&*own.opened.borrow())?.get(file).map(|kept| kept.file.clone())
    }

    /// What happened to the file whose texts are shown.
    pub(super) fn state_aside(&self, path: &Path) -> Option<State> {
        let own = &self.panel.aside;
        let files = own.files.borrow();
        files.get(&*own.opened.borrow())?.iter().find(|kept| kept.file.path == path).map(|kept| kept.file.state)
    }

    pub(super) fn draw_aside(&self, item: &DRAWITEMSTRUCT) {
        let (list, rows, index) = (&self.panel.aside.list, self.aside_rows(), item.itemID as usize);
        let Some(row) = rows.get(index).copied() else { return };
        let look = self.menu_look();
        let (theme, area) = (look.theme(), item.rcItem);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[theme.bar]);
        // Both rows of a name look like one.
        let first_of = |index: usize| index - usize::from(matches!(rows.get(index), Some(Row::About(_))));
        let is_same = |other: Option<usize>| other.is_some_and(|other| first_of(other) == first_of(index));
        let is_selected = match row {
            Row::File(_) => item.itemState.0 & ODS_SELECTED.0 != 0,
            _ => is_same(list.selected()),
        };
        let is_hot = is_same(list.hot());
        if is_selected || is_hot {
            let behind = if is_hot { hover_colour(&look) } else { theme.bar };
            let (strong, faint) = if theme.dark { (60, 36) } else { (30, 18) };
            let has_focus = unsafe { GetFocus() } == list.hwnd;
            let strength = if !is_selected { 0 } else if has_focus { strong } else { faint };
            // What is outside of the row isn't drawn, so the corners are only at both ends.
            let (top, bottom) = match row {
                Row::Name(_) => (0, 2 * height),
                Row::About(_) => (-height, height),
                Row::File(_) => (0, height),
            };
            let inner = RECT { left: look.scale(EDGE), top, right: width - look.scale(EDGE), bottom };
            canvas.shape(inner, Round::all(look.scale(ROUND)), &[mix(behind, look.gloss().accent, strength)], 256);
        }
        if let Row::Name(1..) = row {
            canvas.fill(RECT { bottom: look.scale(1).max(1), ..whole }, &[theme.border]);
        }
        let line = DT_VCENTER | DT_SINGLELINE;
        let (left, right) = (look.scale(WORDS), width - look.scale(PAD));
        let words = RECT { left, right, ..whole };
        unsafe {
            // In one go, so that a row never shows without its name.
            let dc = CreateCompatibleDC(Some(item.hDC));
            let bitmap = CreateCompatibleBitmap(item.hDC, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            match row {
                Row::File(file) => {
                    if let Some(file) = self.opened_file(file) {
                        self.write_file(dc, &look, &file, words);
                    }
                }
                Row::Name(_) | Row::About(_) => {
                    let text = self.row_text(index);
                    let (colour, moved) = match row {
                        Row::Name(_) => (theme.text, 2),
                        _ => (theme.muted, -3),
                    };
                    // Closer to each other than two rows are.
                    let words = RECT { top: look.scale(moved), bottom: height + look.scale(moved), ..words };
                    if let Row::Name(_) = row {
                        let icon = RECT { left: look.scale(PAD), right: left, ..words };
                        let own = icons::colour(icons::ASIDE, theme.dark).filter(|_| look.coloured.get());
                        write(dc, icons::ASIDE, look.small_icons, icon, own.unwrap_or(theme.muted), line);
                    }
                    write(dc, &text, look.font(), words, colour, line | DT_END_ELLIPSIS);
                }
            }
            let _ = BitBlt(item.hDC, area.left, area.top, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    /// The name of a file, its folder, and the letter for what happened to it.
    unsafe fn write_file(&self, dc: HDC, look: &menu::Look, file: &git::Listed, area: RECT) {
        let ((kind, letter), theme) = (look_of(file.state), look.theme());
        let (colour, line) = (theme.changes[kind], DT_VCENTER | DT_SINGLELINE);
        let root = self.panel.review.root().unwrap_or_default();
        let folder = file.path.parent().and_then(|folder| folder.strip_prefix(&root).ok());
        let folder = folder.map_or(String::new(), |folder| folder.to_string_lossy().into_owned());
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        let end = area.right - look.scale(16);
        let name_area = RECT { right: (area.left + look.text_width(&name)).min(end), ..area };
        let beside = RECT { left: name_area.right + look.scale(8), right: end, ..area };
        unsafe {
            write(dc, &name, look.font(), name_area, colour, line | DT_END_ELLIPSIS);
            // Less than this only has dots in it.
            if beside.right - beside.left > look.scale(24) {
                write(dc, &folder, look.font(), beside, theme.muted, line | DT_PATH_ELLIPSIS);
            }
            write(dc, letter, look.font(), RECT { left: end, ..area }, colour, line | DT_RIGHT);
        }
    }

    // ---- Bringing it back

    pub(super) fn bring_chosen_back(&self) {
        if let Some((_, aside)) = self.opened_aside() {
            self.bring_back(&aside, false);
        }
    }

    /// Brings changes back, on a new branch if `is_apart`.
    pub(super) fn bring_back(&self, aside: &Aside, is_apart: bool) {
        let Some(root) = self.panel.review.root() else { return };
        if self.panel.review.is_busy.get() {
            return self.notify("Git is still busy");
        }
        let folder = git::lower(&root);
        let is_inside = |path: &Path| Path::new(&git::lower(path)).starts_with(&folder);
        if self.save_for_git(is_inside, "Save before the other changes come back?") {
            self.act(root, Action::BringBack { id: aside.id.clone(), is_apart });
        }
    }

    /// Says which files are in the way of what was put aside. Nothing was changed.
    pub(super) fn say_clash(&self, root: PathBuf, id: &str, clash: Clash, files: &[Blocking]) {
        let of = |file: &Blocking| File { name: file.name.clone(), icon: file_icon(&file.path), lines: file.lines };
        let shown: Vec<File> = files.iter().map(of).collect();
        let what = match files {
            [file] => file.name.clone(),
            _ => files_text(files.len()),
        };
        let aside = self.asides().into_iter().find(|aside| aside.id == id);
        let all = match aside.as_ref().and_then(|aside| aside.count) {
            Some(1) => "Your file is still put aside".to_string(),
            Some(count) => format!("Your {count} files are still put aside"),
            None => "Everything is still put aside".into(),
        };
        let (was, has) = if files.len() == 1 { ("was", "has") } else { ("were", "have") };
        // Git doesn't know a new one that it leaves out on purpose.
        let is_known = files.iter().any(|file| self.changed(&file.path).is_some());
        let is = if files.len() == 1 { "is" } else { "are" };
        let (first, text, note, buttons) = match clash {
            Clash::Now if !is_known => (
                format!("{what} {is} there already"),
                format!("Nothing was overwritten, and nothing was changed. {all}."),
                "Move what is there now to another place, or delete it, and then try again.",
                [(IDOK, "Open file"), (IDCANCEL, "Close")],
            ),
            Clash::Now => (
                format!("{what} {has} changes now"),
                format!("They would be overwritten, so nothing was changed. {all}."),
                "Commit or discard the changes that are there now, and then try again.",
                [(IDOK, "Show changes"), (IDCANCEL, "Close")],
            ),
            _ => (
                format!("{what} {was} changed in the same place since then"),
                format!("Nothing was changed now. {all}."),
                "On a new branch, they come back exactly as they were.",
                [(IDYES, "Bring back on a new branch"), (IDCANCEL, "Close")],
            ),
        };
        let answer = self.ask_about(&Message {
            title: "Can't bring the changes back",
            icon: icons::WARNING,
            first: &first,
            text: &text,
            files: &shown,
            note,
            buttons: &buttons,
            main: buttons[0].0,
        });
        let is_here = self.panel.review.root().as_ref() == Some(&root);
        match answer {
            Answer::Button(IDYES) => {
                if let Some(aside) = aside.filter(|_| is_here) {
                    self.bring_back(&aside, true);
                }
            }
            Answer::Button(IDCANCEL) => {}
            _ => {
                let index = if let Answer::File(index) = answer { index } else { 0 };
                let Some(file) = files.get(index) else { return };
                match self.changed(&file.path).filter(|_| is_here && clash == Clash::Now) {
                    Some(path) => self.show_changes_of(&path),
                    None => self.open_file(&file.path),
                }
            }
        }
    }

    /// The file in the list of changes that is this one, or was it before it got another name.
    fn changed(&self, path: &Path) -> Option<PathBuf> {
        let root = self.panel.review.root()?;
        let is_it = |file: &&git::Listed| {
            let before = || file.from.as_ref().map(|from| root.join(from.replace('/', "\\")));
            file.path == path || before().is_some_and(|before| before == path)
        };
        self.panel.review.files.borrow().iter().find(is_it).map(|file| file.path.clone())
    }

    pub(super) fn delete_chosen(&self) {
        let Some(((_, aside), root)) = self.opened_aside().zip(self.panel.review.root()) else { return };
        if self.panel.review.is_busy.get() {
            return self.notify("Git is still busy");
        }
        let [name, about] = words_of(&aside, self.known_files(&aside));
        let answer = self.ask_about(&Message {
            title: "Delete what was put aside?",
            icon: icons::WARNING,
            first: &format!("Delete {name}?"),
            text: &format!("Put aside on {about}. These changes are nowhere else, and this can't be undone."),
            files: &[],
            note: "",
            buttons: &[(IDYES, "Delete"), (IDNO, "Cancel")],
            // Enter changes nothing.
            main: IDNO,
        });
        if answer == Answer::Button(IDYES) {
            self.act(root, Action::Forget(aside.id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_shows_its_files() {
        let all = rows(3, 1, 2);
        let expected = [
            Row::Name(0), Row::About(0), Row::Name(1), Row::About(1), Row::File(0), Row::File(1), Row::Name(2),
            Row::About(2),
        ];
        assert_eq!(all, expected);
        // Down goes past the second row of a name, and up to its first one.
        assert_eq!((landing(&all, Some(2), 3), landing(&all, Some(4), 3)), (4, 2));
        assert_eq!((landing(&all, Some(5), 6), landing(&all, Some(2), 1)), (6, 0));
        // At the end, there is nothing below it.
        assert_eq!((landing(&all, Some(6), 7), landing(&all, Some(0), 7)), (6, 6));
    }

    #[test]
    fn what_was_put_aside_has_a_name() {
        let of = |name: Option<&str>, branch: Option<&str>, count: Option<usize>| Aside {
            id: String::new(),
            time: 0,
            base: String::new(),
            new: None,
            branch: branch.map(str::to_string),
            name: name.map(str::to_string),
            count,
        };
        let [name, about] = words_of(&of(None, Some("main"), Some(8)), None);
        assert!(name == "8 files" && about.starts_with("main, ") && !about.contains("file"), "{name} {about}");
        // A file with another name is two files in the list, and one everywhere else.
        assert_eq!(words_of(&of(None, Some("main"), Some(8)), Some(9))[0], "8 files");
        let [name, about] = words_of(&of(Some("draft"), None, None), Some(1));
        assert!(name == "draft" && about.starts_with("no branch, ") && about.ends_with(", 1 file"), "{name} {about}");
        assert_eq!(words_of(&of(None, Some("main"), None), None)[0], "Changes");
        assert!(offer_text(&of(None, Some("main"), Some(1))).starts_with("You put 1 file aside here "));
    }
}
