//! The page of the panel with all files that changed since the last commit, and the old and the new text of one of them
//! beside each other.
use std::collections::HashSet;
use std::ops::Range;

use mdcore::changes::{Pair, different_part, side_by_side};
use mdcore::git::{State, plain_answer};
use mdcore::minimap::Scroll;
use windows::Win32::UI::Controls::{EM_SETSEL, ODS_SELECTED};

use super::blocked::Blocked;
use super::changes::{look_of, word_of};
use super::explorer::{file_icon, track_leaving, write};
use super::panel::{Page, hover_colour};
use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::code_colours::colour_of;
use crate::file_work;
use crate::git::branches::Branches;
use crate::git::{self, Action, Listed};
use crate::gloss::{EDGE, ROUND};
use crate::message::{Answer, File, Message};
use crate::picker::{self, List, Picked, keep_steady, name_window, paint_cue};
use crate::scroll_bar::Marks;

/// Sizes at 96 dots per inch: a row of the list, the least width of that, and the row above the texts.
pub(super) const ROW: i32 = 26;
const LEAST_LIST: i32 = 120;
/// What is left for the texts beside the list, and how far from the edge between them the mouse can take it.
const LEAST_TEXTS: i32 = 200;
pub(super) const REACH: i32 = 4;
const HEAD: i32 = 24;
/// Between the number of a line and its text, and before the number.
const GAP: i32 = 8;
/// Between the letters of two lines.
const LINE_ROOM: i32 = 4;
/// How many rows are above a change that was gone to.
const ABOVE: usize = 2;
/// The box to tick in front of a file, and the room for it.
const TICK: i32 = 15;
const TICK_ROOM: i32 = 34;
/// Below the list: around the box for the message, how high that is, and the button. A low panel has a lower box.
pub(super) const AROUND: i32 = 8;
const MESSAGE: i32 = 54;
const LOW_MESSAGE: i32 = 27;
const BUTTON: i32 = 28;
/// Below this height of the panel it is low.
const LOW: i32 = 240;

const CUE: &str = "What you changed";

/// What can be chosen for a file with a right click.
const OPEN: u16 = 1;
const DISCARD: u16 = 2;
const TICK_ALL: u16 = 3;
const TICK_NONE: u16 = 4;

/// What is written above the texts.
pub(super) struct Reviewed {
    pub state: Option<State>,
    /// With an arrow to the name that it has now.
    pub before: String,
    pub name: String,
    /// How many changes, or which of them.
    pub number: String,
    /// All that can be there instead, for how wide it is. None of it if there is no number.
    pub counts: Vec<String>,
}

/// Nobody reads further to the right than this, in letters.
const LONGEST: usize = 2000;

/// Where a renamed file was in the last commit, from the folder of the repository.
fn name_before(file: &Listed) -> Option<String> {
    file.from.as_ref().filter(|_| file.state == State::Renamed).map(|from| from.replace('/', "\\"))
}

/// Both texts of a file.
pub(super) struct Both {
    path: PathBuf,
    texts: [Arc<str>; 2],
    styles: [Option<git::Styles>; 2],
    /// Where the lines are in each, in bytes.
    lines: [Vec<Range<usize>>; 2],
    rows: Vec<Pair>,
    /// The rows where changes start.
    starts: Vec<usize>,
    /// How many letters the longest line has.
    widest: usize,
}

impl Both {
    fn new(
        path: PathBuf, texts: [Arc<str>; 2], changes: &[mdcore::changes::Change], styles: [Option<git::Styles>; 2],
    ) -> Both {
        let lines_of = |text: &str| -> Vec<Range<usize>> {
            let start = |line: &str| line.as_ptr() as usize - text.as_ptr() as usize;
            mdcore::changes::lines(text).map(|line| start(line)..start(line) + line.len()).collect()
        };
        let lines = [lines_of(&texts[0]), lines_of(&texts[1])];
        let (rows, starts) = side_by_side(changes, (lines[0].len(), lines[1].len()));
        let letters = |side: usize| {
            let text = &texts[side];
            lines[side].iter().map(|line| text[line.clone()].chars().map(|c| if c == '\t' { 8 } else { 1 }).sum())
        };
        let widest = letters(0).chain(letters(1)).max().unwrap_or(0usize).min(LONGEST);
        Both { path, texts, styles, lines, rows, starts, widest }
    }

    /// The parts of a line that have the same colour, in their order.
    fn parts(&self, side: usize, line: usize, theme: &Theme) -> Vec<(&str, u32)> {
        let text = self.line(side, line);
        let Some((kind, styles)) = &self.styles[side] else { return vec![(text, theme.text)] };
        let start = self.lines[side][line].start;
        let mut parts: Vec<(Range<usize>, u32)> = Vec::new();
        let mut last = None;
        for (at, letter) in text.char_indices() {
            let (style, end) = (styles.get(start + at).copied().unwrap_or(0), at + letter.len_utf8());
            match parts.last_mut().filter(|_| last == Some(style)) {
                Some((part, _)) => part.end = end,
                None => parts.push((at..end, colour_of(theme, *kind, style))),
            }
            last = Some(style);
        }
        parts.into_iter().map(|(part, colour)| (&text[part], colour)).collect()
    }

    fn line(&self, side: usize, line: usize) -> &str {
        let range = self.lines[side][line].clone();
        let text = &self.texts[side][range];
        text.char_indices().nth(LONGEST).map_or(text, |(end, _)| &text[..end])
    }
}

pub(super) struct Review {
    pub list: RowList,
    /// The window with the texts, and its bars.
    pub hwnd: HWND,
    bars: [ScrollBar; 2],
    /// The box for what the commit is about.
    pub edit: HWND,
    pub(super) files: RefCell<Vec<Listed>>,
    /// The files that aren't for the next commit, by their paths in small letters. All others are.
    pub(super) unticked: RefCell<HashSet<String>>,
    /// The branch that files are in the way of.
    pub(super) blocked: RefCell<Option<Blocked>>,
    /// Whether Git is doing something that was asked for.
    pub(super) is_busy: Cell<bool>,
    /// The file that gets its text from the last commit again, and whether the one before is in the Recycle Bin.
    restored: RefCell<Option<(PathBuf, bool)>>,
    pub(super) root: RefCell<Option<PathBuf>>,
    /// The file that is to be shown.
    pub(super) wanted: RefCell<Option<PathBuf>>,
    pub(super) both: RefCell<Option<Both>>,
    /// Whether the caret goes to the first change of the file when its texts are there.
    pub(super) reaches: Cell<bool>,
    /// Whether the next texts are others than before, also if they are of the same file.
    pub(super) is_other: Cell<bool>,
    /// Why a file has no texts.
    pub(super) trouble: Cell<&'static str>,
    /// Counts the questions, so that an answer about another file isn't used.
    pub(super) number: Cell<usize>,
    /// The last question that was answered.
    answered: Cell<usize>,
    first: Cell<usize>,
    /// How far to the right it is scrolled, in pixels.
    across: Cell<i32>,
    wheel: [Cell<i32>; 2],
    /// The change that was gone to, until somebody scrolls.
    current: Cell<Option<usize>>,
    font: Cell<HFONT>,
    /// How high a line is, and how wide a letter.
    letter: Cell<(i32, i32)>,
}

impl Review {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<Review> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykReview"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("StrykReview"), w!(""), WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 0, 0, 0, 0,
                Some(panel), None, Some(instance), None,
            )?;
            let list = RowList::new(panel, instance, Some(list_procedure))?;
            let _ = name_window(list.hwnd, "Changed files");
            let lines = WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("EDIT"), None, WS_CHILD | WS_CLIPSIBLINGS | lines, 0, 0, 0, 0, Some(panel), None,
                Some(instance), None,
            )?;
            let _ = SetWindowSubclass(edit, Some(edit_procedure), 1, 0);
            let _ = name_window(edit, CUE);
            keep_steady(edit);
            Ok(Review {
                list,
                hwnd,
                bars: [ScrollBar::new(hwnd, hwnd, hwnd, false)?, ScrollBar::new(hwnd, hwnd, hwnd, true)?],
                edit,
                files: RefCell::default(),
                unticked: RefCell::default(),
                blocked: RefCell::default(),
                is_busy: Cell::default(),
                restored: RefCell::default(),
                root: RefCell::default(),
                wanted: RefCell::default(),
                both: RefCell::default(),
                reaches: Cell::default(),
                is_other: Cell::default(),
                trouble: Cell::default(),
                number: Cell::default(),
                answered: Cell::default(),
                first: Cell::default(),
                across: Cell::default(),
                wheel: Default::default(),
                current: Cell::default(),
                font: Cell::default(),
                letter: Cell::new((16, 8)),
            })
        }
    }

    pub fn set_look(&self, look: &menu::Look, code_font: &str) {
        let theme = look.theme();
        self.list.bar.set_look(theme, theme.bar);
        self.list.set_row_height(look.scale(ROW));
        for bar in &self.bars {
            bar.set_look(theme, theme.editor);
        }
        unsafe {
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(look.font().0 as usize)), Some(LPARAM(1)));
            let font = CreateFontW(
                -look.scale(13), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, &HSTRING::from(code_font),
            );
            let _ = DeleteObject(self.font.replace(font).into());
            let dc = GetDC(None);
            let before = SelectObject(dc, font.into());
            let mut metrics = TEXTMETRICW::default();
            let _ = GetTextMetricsW(dc, &mut metrics);
            self.letter.set((metrics.tmHeight + look.scale(LINE_ROOM), metrics.tmAveCharWidth.max(1)));
            SelectObject(dc, before);
            ReleaseDC(None, dc);
        }
    }

    pub fn redraw(&self) {
        self.list.redraw();
        self.redraw_texts();
    }

    pub fn redraw_texts(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn count(&self) -> usize {
        self.files.borrow().len()
    }

    pub(super) fn root(&self) -> Option<PathBuf> {
        self.root.borrow().clone()
    }

    /// How many of these files, by their paths in small letters, are in the list.
    pub(super) fn count_of(&self, paths: &HashSet<String>) -> usize {
        let root = self.root().unwrap_or_default();
        self.files.borrow().iter().filter(|file| file.is_one_of(&root, paths)).count()
    }

    /// A file or a folder got another name. What has no tick has none under its new name.
    pub(super) fn follow_ticks(&self, from: &Path, to: &Path) {
        let follow = |paths: &mut HashSet<String>| {
            let all = std::mem::take(paths).into_iter();
            paths.extend(all.map(|path| git::moved(&path, from, to).unwrap_or(path)));
        };
        follow(&mut self.unticked.borrow_mut());
        if let Some(blocked) = self.blocked.borrow_mut().as_mut() {
            blocked.ticks().into_iter().for_each(follow);
        }
    }

    /// Ticks these files and no others. Returns the ones that had no tick before, and those without one now.
    pub(super) fn tick_only(&self, paths: &HashSet<String>) -> (HashSet<String>, HashSet<String>) {
        let (all, root) = (self.files.borrow(), self.root().unwrap_or_default());
        let (meant, others): (Vec<&Listed>, Vec<&Listed>) = all.iter().partition(|file| file.is_one_of(&root, paths));
        let mut now = self.unticked.borrow_mut();
        let before = now.clone();
        now.retain(|path| !paths.contains(path));
        for file in meant {
            now.remove(&git::lower(&file.path));
        }
        now.extend(others.into_iter().map(|file| git::lower(&file.path)));
        (before, now.clone())
    }

    fn is_ticked(&self, file: &Listed) -> bool {
        !self.unticked.borrow().contains(&git::lower(&file.path))
    }

    /// The files for the next commit.
    fn ticked(&self) -> Vec<Listed> {
        self.files.borrow().iter().filter(|file| self.is_ticked(file)).cloned().collect()
    }

    fn tick(&self, files: &[Listed], is_on: bool) {
        let mut unticked = self.unticked.borrow_mut();
        for path in files.iter().map(|file| git::lower(&file.path)) {
            if is_on { unticked.remove(&path) } else { unticked.insert(path) };
        }
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        client
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.panel.review.hwnd == hwnd)
        .and_then(|app| app.review_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.panel.review.list.hwnd == list)
        .and_then(|app| app.changed_files_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(list, message, wparam, lparam) })
}

extern "system" fn edit_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.panel.review.edit == edit)
        .and_then(|app| app.message_box_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(edit, message, wparam, lparam) })
}

/// Where the message and the button are, below the list.
pub(super) struct CommitPlaces {
    pub field: RECT,
    pub button: RECT,
}

impl App {
    // ---- The files

    /// Opens the page, or goes to it.
    pub(super) fn show_changes(&self) {
        if self.shows_guide() {
            return;
        }
        if !self.has_repository() {
            let trouble = self.git_trouble();
            let why = trouble.as_deref().unwrap_or("This isn't in a Git repository");
            return self.notify(why);
        }
        self.set_panel_page(Page::Changes);
        if self.show_panel() {
            if self.may_trust_git() {
                self.trust_git();
            }
            let list = &self.panel.review.list;
            let window = if self.panel.review.count() > 0 { list.hwnd } else { self.panel.hwnd };
            let _ = unsafe { SetFocus(Some(window)) };
        }
    }

    /// Git has answered: there may be other files.
    pub(super) fn list_changes(&self, root: Option<PathBuf>, mut files: Vec<Listed>) {
        let review = &self.panel.review;
        let selected = review.list.selected();
        review.root.replace(root);
        self.forget_reached();
        // The others keep their order.
        files.sort_by_key(|file| !self.is_in_the_way(file));
        review.files.replace(files);
        self.arrange_strip();
        match self.panel.page.get() {
            Page::Changes => self.fill_changes(selected),
            Page::Aside => self.fill_asides(),
            Page::Search => {}
        }
        self.offer_asides();
        self.panel.redraw_top();
    }

    /// Fills the list. The file that was shown stays, or else the one that took its place.
    pub(super) fn fill_changes(&self, selected: Option<usize>) {
        let review = &self.panel.review;
        let count = review.count();
        let place = |path: &Path| review.files.borrow().iter().position(|file| file.path == path);
        let row = review.wanted.borrow().as_deref().and_then(place);
        let row = row.or(selected).or_else(|| self.path.borrow().as_deref().and_then(place));
        let row = (count > 0).then(|| row.unwrap_or(0).min(count - 1));
        review.list.fill(count, row, review.list.scroll().first);
        if let Some(row) = row {
            review.list.show(row);
        }
        self.arrange_panel();
        self.show_file(row);
    }

    /// Opens the page with this file.
    pub(super) fn show_changes_of(&self, path: &Path) {
        self.show_changes();
        let review = &self.panel.review;
        let (root, own) = (review.root().unwrap_or_default(), HashSet::from([git::lower(path)]));
        let row = review.files.borrow().iter().position(|file| file.is_one_of(&root, &own));
        if row.is_none() {
            // Git may not have said yet that it changed.
            review.wanted.replace(Some(path.to_path_buf()));
            return;
        }
        review.list.select(row);
        review.list.show(row.unwrap_or(0));
        self.show_file(row);
    }

    /// Shows the texts of the file in a row.
    fn show_file(&self, row: Option<usize>) {
        let review = &self.panel.review;
        let file = row.and_then(|row| review.files.borrow().get(row).cloned());
        review.number.set(review.number.get() + 1);
        let (Some(file), Some(root)) = (file, review.root.borrow().clone()) else {
            review.wanted.take();
            review.both.take();
            return review.redraw_texts();
        };
        if review.wanted.replace(Some(file.path.clone())).as_ref() != Some(&file.path) {
            // Until its texts are there, nothing is known about it.
            review.trouble.set("");
            review.reaches.set(false);
        }
        // What is typed and not saved yet is what somebody wants to see.
        let small = git::lower(&file.path);
        let unsaved = self.unsaved_texts().into_iter().find(|(path, _)| git::lower(path) == small);
        git::compare(self.hwnd, WM_REVIEWED, review.number.get(), root, file, unsaved.map(|(_, text)| text));
        self.panel.redraw_top();
        self.file_moved();
    }

    /// The text of a file changed, or it was saved. `is_own` is for the file in use only.
    pub(super) fn review_again(&self, is_own: bool) {
        let review = &self.panel.review;
        let is_shown = self.is_page_shown(Page::Changes) && review.wanted.borrow().is_some();
        if is_shown && (!is_own || *review.wanted.borrow() == *self.path.borrow()) {
            self.show_file(review.list.selected());
        }
    }

    pub(super) fn reviewed(&self, texts: git::Texts) {
        let review = &self.panel.review;
        if texts.number != review.number.get() {
            return;
        }
        review.answered.set(texts.number);
        let is_path = review.both.borrow().as_ref().is_some_and(|both| both.path == texts.path);
        let is_same = !review.is_other.take() && is_path;
        match texts.both {
            Ok((old, new, changes)) => {
                review.trouble.set("");
                review.both.replace(Some(Both::new(texts.path, [old, new], &changes, texts.styles)));
            }
            Err(why) => {
                review.trouble.set(why);
                review.both.take();
            }
        }
        if !is_same {
            review.across.set(0);
            review.current.set(None);
            let start = review.both.borrow().as_ref().and_then(|both| both.starts.first().copied());
            review.first.set(start.unwrap_or(0).saturating_sub(ABOVE));
        }
        // There can be fewer changes than before.
        let count = review.both.borrow().as_ref().map_or(0, |both| both.starts.len());
        review.current.set(review.current.get().filter(|current| *current < count));
        self.arrange_texts();
        self.panel.redraw_top();
        self.file_moved();
        if review.reaches.take() {
            let path = review.wanted.borrow().clone().unwrap_or_default();
            self.reach_reviewed(&path);
        }
    }

    /// The file that is shown, and how many changes are in it.
    pub(super) fn shown_file(&self) -> Option<Reviewed> {
        let review = &self.panel.review;
        let (wanted, root) = (review.wanted.borrow(), review.root.borrow());
        let path = wanted.as_deref()?;
        let name = path.strip_prefix(root.as_deref()?).unwrap_or(path).to_string_lossy().into_owned();
        let is_page = self.panel.page.get() == Page::Changes;
        let (state, before) = if is_page {
            let files = review.files.borrow();
            let file = files.iter().find(|file| file.path == path);
            (file.map(|file| file.state), file.and_then(name_before))
        } else {
            (self.state_aside(path), None)
        };
        let both = review.both.borrow();
        let is_read = both.as_ref().is_some_and(|both| both.path == path);
        let count = both.as_ref().map_or(0, |both| both.starts.len());
        // The line ends can be others, and how the letters are stored.
        let has_all_lines = count == 0 && is_read && matches!(state, Some(State::Renamed | State::Changed));
        let counts = match count {
            0 if has_all_lines => vec!["No line changed".to_string()],
            0 => Vec::new(),
            1 => vec!["1 change".into(), "1 of 1".into()],
            _ => vec![format!("{count} changes"), format!("{count} of {count}")],
        };
        let number = match review.current.get() {
            // Until the texts are read, only the room for the number stays.
            _ if !is_read => String::new(),
            Some(current) if count > 0 => format!("{} of {count}", current + 1),
            _ => counts.first().cloned().unwrap_or_default(),
        };
        let before = before.map_or(String::new(), |before| format!("{before} → "));
        Some(Reviewed { state, before, name, number, counts })
    }

    /// Why there is nothing to see.
    pub(super) fn changes_hint(&self) -> Option<String> {
        if self.panel.review.count() > 0 {
            return None;
        }
        let trouble = self.git_trouble();
        let hint = match () {
            _ if self.may_trust_git() => "Click “Show Git changes…” in the status bar to use Git in this folder",
            _ if self.has_repository() => "Nothing changed since the last commit",
            _ => trouble.as_deref().unwrap_or("This isn't in a Git repository"),
        };
        Some(hint.to_string())
    }

    /// Goes to the next change in the texts, or the one before.
    pub(super) fn step_in_review(&self, forward: bool) {
        let review = &self.panel.review;
        let index = {
            let both = review.both.borrow();
            let starts = both.as_ref().map(|both| &both.starts).filter(|starts| !starts.is_empty());
            let Some(starts) = starts else { return };
            let (at, count) = (review.first.get() + ABOVE, starts.len());
            let index = match (review.current.get(), forward) {
                (Some(current), true) => (current + 1) % count,
                (Some(current), false) => (current + count - 1) % count,
                (None, true) => starts.iter().position(|start| *start > at).unwrap_or(0),
                (None, false) => starts.iter().rposition(|start| *start < at).unwrap_or(count - 1),
            };
            review.first.set(starts[index].saturating_sub(ABOVE));
            index
        };
        review.current.set(Some(index));
        self.scroll_texts(review.first.get());
        self.panel.redraw_top();
    }

    /// Opens the file that is shown in the editor, at the change that is in sight.
    pub(super) fn open_reviewed(&self) {
        let review = &self.panel.review;
        let Some(path) = review.wanted.borrow().clone() else { return };
        let is_deleted = |file: &Listed| file.path == path && file.state == State::Deleted;
        if review.files.borrow().iter().any(is_deleted) {
            return self.notify("This file was deleted. It is only in the last commit");
        }
        self.open_file(&path);
        self.reach_reviewed(&path);
    }

    /// Puts the caret on the change of the file in use that is in sight in the panel, or as soon as its texts are there.
    fn reach_reviewed(&self, path: &Path) {
        let review = &self.panel.review;
        if self.path.borrow().as_deref() != Some(path) || self.view() == View::Preview {
            return;
        }
        // Other ones may be on their way, as the file was changed.
        let is_waiting = review.answered.get() != review.number.get();
        let is_there = !is_waiting && review.both.borrow().as_ref().is_some_and(|both| both.path == path);
        review.reaches.set(is_waiting || !is_there && review.trouble.get().is_empty());
        let line = review.both.borrow().as_ref().filter(|_| is_there).and_then(|both| {
            let current = review.current.get().and_then(|current| both.starts.get(current).copied());
            let at = current.unwrap_or(review.first.get());
            let start = both.starts.iter().copied().find(|start| *start >= at).or(both.starts.last().copied())?;
            both.rows[start..].iter().find_map(|row| row.new)
        });
        if let Some(line) = line {
            let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
            let at = self.sci.line_range(line.min(last)).start;
            self.leave_preview();
            self.sci.select(at..at);
            self.scroll_around(at);
        }
    }

    fn changed_files_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let list = &self.panel.review.list;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.notify("");
                let _ = unsafe { SetFocus(Some(list.hwnd)) };
                // Windows would take the last row for a click below it.
                if let Some(row) = list.row_at(x, y) {
                    if x < self.scale(TICK_ROOM) {
                        self.switch_tick(row);
                        return Some(LRESULT(0));
                    }
                    list.select(Some(row));
                    if message == WM_LBUTTONDBLCLK { self.open_reviewed() } else { self.show_file(Some(row)) }
                }
            }
            // The list would follow the mouse while the button is down.
            WM_LBUTTONUP => {}
            WM_MOUSEMOVE => {
                list.set_hot(list.row_at(x, y));
                track_leaving(list.hwnd);
            }
            WM_MOUSELEAVE => list.set_hot(None),
            WM_MOUSEWHEEL => list.turn_wheel(wparam),
            WM_KEYDOWN => match VIRTUAL_KEY(wparam.0 as u16) {
                VK_RETURN => self.open_reviewed(),
                VK_SPACE => {
                    if let Some(row) = list.selected() {
                        self.switch_tick(row);
                    }
                }
                VK_TAB => {
                    let _ = unsafe { SetFocus(Some(self.panel.review.edit)) };
                }
                VK_DELETE => self.discard(list.selected()),
                VK_ESCAPE => {
                    self.hide_panel();
                    self.focus_document();
                }
                _ => {
                    let before = list.selected();
                    let done = list.at_once(|| unsafe { DefSubclassProc(list.hwnd, message, wparam, lparam) });
                    list.bar.follow(list.scroll());
                    if list.selected() != before {
                        self.show_file(list.selected());
                    }
                    return Some(done);
                }
            },
            // The list would look for a row that starts with the letter.
            WM_CHAR => {}
            WM_CONTEXTMENU => self.show_file_menu(lparam),
            LB_GETTEXT | LB_GETTEXTLEN => {
                let files = self.panel.review.files.borrow();
                let text = files.get(wparam.0).map_or(String::new(), |file| {
                    let from = name_before(file).map(|from| format!(" from {from}")).unwrap_or_default();
                    let what = format!("{}{from}", word_of(file.state));
                    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                    let ticked = if self.panel.review.is_ticked(file) { "" } else { ", not for the commit" };
                    format!("{name}, {what}{ticked}")
                });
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

    pub(super) fn draw_changed_file(&self, item: &DRAWITEMSTRUCT) {
        let review = &self.panel.review;
        let files = review.files.borrow();
        let Some(file) = files.get(item.itemID as usize) else { return };
        let look = self.menu_look();
        let (theme, area) = (look.theme(), item.rcItem);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[theme.bar]);
        let is_selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let is_hot = review.list.hot() == Some(item.itemID as usize);
        if is_selected || is_hot {
            let behind = if is_hot { hover_colour(&look) } else { theme.bar };
            let (strong, faint) = if theme.dark { (60, 36) } else { (30, 18) };
            let has_focus = unsafe { GetFocus() } == review.list.hwnd;
            let strength = if !is_selected { 0 } else if has_focus { strong } else { faint };
            let inner = RECT { left: look.scale(EDGE), right: width - look.scale(EDGE), ..whole };
            canvas.shape(inner, Round::all(look.scale(ROUND)), &[mix(behind, look.gloss().accent, strength)], 256);
        }
        let (kind, letter) = look_of(file.state);
        let colour = theme.changes[kind];
        let root = review.root.borrow();
        let folder = file.path.parent().zip(root.as_deref()).and_then(|(folder, root)| folder.strip_prefix(root).ok());
        let folder = folder.map_or(String::new(), |folder| folder.to_string_lossy().into_owned());
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        let line = DT_VCENTER | DT_SINGLELINE;
        let (left, right) = (look.scale(TICK_ROOM), width - look.scale(12));
        let tick = {
            let (size, left) = (look.scale(TICK), look.scale(12));
            let top = (height - size) / 2;
            RECT { left, top, right: left + size, bottom: top + size }
        };
        let is_ticked = review.is_ticked(file);
        let (gloss, round) = (look.gloss(), Round::all(look.scale(3)));
        if is_ticked {
            gloss.lay_glass(&mut canvas, tick, round, false, false, look.dpi);
        } else {
            canvas.framed(tick, round, look.scale(1).max(1), theme.muted, &[theme.editor]);
        }
        let end = right - look.scale(16);
        let name_area = RECT { left, right: (left + look.text_width(&name)).min(end), ..whole };
        unsafe {
            // In one go, so that a row never shows without its name.
            let dc = CreateCompatibleDC(Some(item.hDC));
            let bitmap = CreateCompatibleBitmap(item.hDC, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            if is_ticked {
                write(dc, icons::CHECK, look.small_icons, tick, gloss.on_glass, DT_CENTER | line);
            }
            write(dc, &name, look.font(), name_area, colour, line | DT_END_ELLIPSIS);
            let beside = RECT { left: name_area.right + look.scale(8), right: end, ..whole };
            // Less than this only has dots in it.
            if beside.right - beside.left > look.scale(24) {
                write(dc, &folder, look.font(), beside, theme.muted, line | DT_PATH_ELLIPSIS);
            }
            write(dc, letter, look.font(), RECT { left: end, right, ..whole }, colour, line | DT_RIGHT);
            let _ = BitBlt(item.hDC, area.left, area.top, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    // ---- Both texts

    /// Puts the list and the texts into the panel.
    pub(super) fn arrange_review(&self, is_shown: bool) {
        let (review, room) = (&self.panel.review, self.panel_room());
        // The page with what was put aside has a list of its own at the same place.
        let is_aside = self.panel.page.get() == Page::Aside;
        let (list, other) = match is_aside {
            true => (&self.panel.aside.list, &review.list),
            false => (&review.list, &self.panel.aside.list),
        };
        let count = if is_aside { self.aside_rows().len() } else { review.count() };
        let height = (room.bottom - room.top).max(0);
        let is_shown = is_shown && count > 0;
        let width = room.right - room.left;
        let wide = self.list_width();
        let places = self.commit_places();
        let below = if is_aside { places.button.top } else { places.field.top };
        let height = (below - self.scale(AROUND) - room.top).min(height).max(0);
        let is_long = count as i32 * self.scale(ROW) > height;
        let bottom = room.top + height;
        let bar = RECT { left: wide - self.scale(scroll_bar::ROOM), right: wide, bottom, ..room };
        // The mouse can take the edge from both sides.
        let list_width = if is_long { bar.left } else { wide - self.scale(REACH) };
        list.bar.leave_free(self.scale(REACH));
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | if is_shown { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        let top = self.file_row().map_or(room.top - self.scale(EDGE), |row| row.bottom);
        unsafe {
            let (had_focus, other_had) = (GetFocus() == list.hwnd, GetFocus() == other.hwnd);
            let _ = SetWindowPos(list.hwnd, None, room.left, room.top, list_width, height, flags);
            let texts = (width - wide).max(0);
            let _ = SetWindowPos(review.hwnd, None, room.left + wide, top, texts, room.bottom - top, flags);
            let (field, inset) = (places.field, self.scale(6));
            let (left, top) = (field.left + inset, field.top + self.scale(4));
            let (width, height) = (field.right - inset - left, field.bottom - self.scale(4) - top);
            let has_box = GetFocus() == review.edit;
            let _ = SetWindowPos(review.edit, None, left, top, width.max(0), height, flags);
            if is_aside {
                let _ = ShowWindow(review.edit, SW_HIDE);
            }
            if has_box && is_aside || other_had {
                let _ = SetFocus(Some(if is_shown { list.hwnd } else { self.panel.hwnd }));
            } else if (had_focus || has_box) && !is_shown {
                let _ = SetFocus(Some(self.panel.hwnd));
            } else if is_shown && GetFocus() == self.panel.hwnd {
                // There was nothing to choose before.
                let _ = SetFocus(Some(list.hwnd));
            }
            let _ = ShowWindow(other.hwnd, SW_HIDE);
        }
        other.bar.place(None);
        list.bar.place((is_shown && is_long).then_some(bar));
        list.scroll_to(list.scroll().first);
        self.arrange_texts();
    }

    /// How wide the column with the list is.
    pub(super) fn list_width(&self) -> i32 {
        let room = self.panel_room();
        let most = room.right - room.left - self.scale(LEAST_TEXTS);
        self.scale(self.settings.borrow().changes_width).min(most).max(self.scale(LEAST_LIST))
    }

    /// Makes the list this wide, in pixels.
    pub(super) fn set_list_width(&self, width: i32) {
        let room = self.panel_room();
        let most = (room.right - room.left - self.scale(LEAST_TEXTS)).max(self.scale(LEAST_LIST));
        let dots = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        let wanted = (width.clamp(self.scale(LEAST_LIST), most) * 96 + dots / 2) / dots;
        if self.settings.borrow().changes_width != wanted {
            self.settings.borrow_mut().changes_width = wanted;
            self.arrange_review(true);
            self.panel.redraw();
            // All at once, also while the mouse keeps the program busy.
            unsafe {
                let _ = UpdateWindow(self.panel.hwnd);
                let _ = UpdateWindow(self.panel.review.list.hwnd);
                let _ = UpdateWindow(self.panel.aside.list.hwnd);
                let _ = UpdateWindow(self.panel.review.hwnd);
            }
        }
    }

    pub(super) fn commit_places(&self) -> CommitPlaces {
        let (room, around) = (self.panel_room(), self.scale(AROUND));
        let is_low = room.bottom - room.top < self.scale(LOW);
        let (left, right) = (around, self.list_width() - around);
        let bottom = room.bottom - around;
        let button = RECT { left, top: bottom - self.scale(BUTTON), right, bottom };
        let bottom = button.top - self.scale(6);
        let high = self.scale(if is_low { LOW_MESSAGE } else { MESSAGE });
        CommitPlaces { field: RECT { left, top: bottom - high, right, bottom }, button }
    }

    // ---- Committing

    fn switch_tick(&self, row: usize) {
        let review = &self.panel.review;
        let file = review.files.borrow().get(row).cloned();
        if let Some(file) = file {
            review.tick(std::slice::from_ref(&file), !review.is_ticked(&file));
            review.list.redraw_row(row);
            self.panel.redraw_top();
        }
    }

    /// What the button says, and whether it does something.
    pub(super) fn commit_button(&self) -> (String, bool) {
        let review = &self.panel.review;
        let count = review.ticked().len();
        let plural = if count == 1 { "" } else { "s" };
        match count {
            _ if review.is_busy.get() => ("One moment…".into(), false),
            0 => ("Commit".into(), false),
            _ => (format!("Commit {count} file{plural}"), true),
        }
    }

    pub(super) fn commit(&self) {
        let review = &self.panel.review;
        // Both now: while there is a question, another file can get in front, and that can be in another repository.
        let (files, root) = (review.ticked(), review.root.borrow().clone());
        if review.is_busy.get() {
            return;
        }
        if files.is_empty() {
            return self.notify("Tick the files for the commit first");
        }
        let message = self.commit_message();
        if message.is_empty() {
            let _ = unsafe { SetFocus(Some(review.edit)) };
            return self.notify("Write what you changed first");
        }
        let is_own = |path: &Path| files.iter().any(|file| git::lower(&file.path) == git::lower(path));
        if !self.save_for_git(is_own, "Save first, so that the commit has what you see?") {
            return;
        }
        let Some(root) = root else { return };
        let commit = git::commit_of(&root, &files, message);
        self.act(root, commit);
    }

    fn commit_message(&self) -> String {
        Dialog::text_of(self.panel.review.edit).replace("\r\n", "\n").trim().to_string()
    }

    /// Asks what to do with text that isn't saved, for the files that `is_meant` says. Returns false if somebody wants
    /// to stay.
    pub(super) fn save_for_git(&self, is_meant: impl Fn(&Path) -> bool, question: &str) -> bool {
        let count = self.tab_count();
        let is_meant = |tab: usize| self.path_of(tab).is_some_and(|path| is_meant(&path));
        let is_unsaved = |tab: &usize| self.is_tab_modified(*tab) && is_meant(*tab);
        let unsaved: Vec<usize> = (0..count).filter(is_unsaved).collect();
        if unsaved.is_empty() {
            return true;
        }
        let root = self.panel.review.root().unwrap_or_default();
        let file = |tab: &usize| {
            let path = self.path_of(*tab).unwrap_or_default();
            let name = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().into_owned();
            File { name, icon: file_icon(&path), lines: None }
        };
        let files: Vec<File> = unsaved.iter().map(file).collect();
        let first = match files.len() {
            1 => "1 file isn't saved".to_string(),
            count => format!("{count} files aren't saved"),
        };
        let answer = self.ask_about(&Message {
            title: "Save changes?",
            icon: icons::WARNING,
            first: &first,
            text: question,
            files: &files,
            note: "",
            buttons: &[(IDYES, "Save"), (IDNO, "Don't save"), (IDCANCEL, "Cancel")],
            main: IDYES,
        });
        match answer {
            Answer::Button(IDYES) => {}
            Answer::Button(IDNO) => return true,
            Answer::Button(_) => return false,
            Answer::File(index) => {
                self.go_to_tab(unsaved[index]);
                self.focus_document();
                return false;
            }
        }
        let front = self.current_tab();
        let is_done = unsaved.iter().all(|tab| self.go_to_tab(*tab) && self.save());
        self.go_to_tab(front);
        is_done
    }

    pub(super) fn act(&self, root: PathBuf, action: Action) {
        let review = &self.panel.review;
        if review.is_busy.get() {
            return self.notify("Git is still busy");
        }
        if git::act(self.hwnd, WM_GIT_DONE, root, action) {
            review.is_busy.set(true);
            self.panel.redraw_top();
        } else {
            self.notify("Git can't be started now");
        }
    }

    pub(super) fn git_done(&self, git::Done { root, action, result }: git::Done) {
        let review = &self.panel.review;
        review.is_busy.set(false);
        self.panel.redraw_top();
        // Also if it didn't work: some of it can be done.
        self.ask_git_soon();
        self.check_folder();
        let restored = review.restored.take();
        let said = match result {
            Ok(said) => said,
            Err(failed) => return self.say_failed(root, action, failed, restored),
        };
        match action {
            Action::Commit { message, .. } => {
                // It can be the next one already.
                if self.commit_message() == message {
                    let _ = unsafe { SetWindowTextW(review.edit, w!("")) };
                }
                self.notify("Committed");
            }
            Action::Switch(name) | Action::Create(name) => {
                self.reached(root, name.clone());
                self.notify(&format!("Now on {name}"));
            }
            Action::PutAside(name) => {
                self.reached(root, name);
                self.notify(&said);
            }
            Action::BringBack { id, .. } => {
                self.is_gone(&root, &id);
                if self.panel.page.get() == Page::Aside {
                    self.set_panel_page(Page::Changes);
                }
                self.check_file();
                self.notify(&said);
            }
            Action::Forget(id) => {
                self.is_gone(&root, &id);
                self.notify(&said);
            }
            Action::Restore { .. } => {
                let is_kept = restored.as_ref().is_some_and(|(_, is_kept)| *is_kept);
                self.show_restored(restored.map(|(path, _)| path));
                self.notify(if is_kept { "Done. The file as it was is in the Recycle Bin" } else { "Done" });
            }
        }
    }

    /// Another branch is there.
    fn reached(&self, root: PathBuf, name: String) {
        self.end_blocked();
        self.offer_on(root, name);
        self.check_file();
    }

    /// Says why Git didn't do something. `restored` is as in `Review`.
    fn say_failed(
        &self, root: PathBuf, action: Action, failed: git::Failed, restored: Option<(PathBuf, bool)>,
    ) {
        let mut why = plain_answer(&failed.why);
        if why.is_empty() {
            why = "Git didn't say why.".into();
        }
        let name = restored.as_ref().and_then(|(path, _)| Some(path.file_name()?.to_string_lossy().into_owned()));
        let name = name.unwrap_or_default();
        if restored.is_some_and(|(path, is_kept)| is_kept && path.symlink_metadata().is_err()) {
            why += &format!("\n\n{name} as it was is in the Recycle Bin.");
        }
        let warning = icons::WARNING;
        match (&action, failed.clash) {
            (Action::Switch(name), Some(_)) => self.say_blocked(root, name, &failed.files),
            (Action::BringBack { id, .. }, Some(clash)) => self.say_clash(root, id, clash, &failed.files),
            (Action::Switch(name) | Action::PutAside(name), _) => {
                self.say_why("Can't switch branch", icons::BRANCH, name, &why);
            }
            (Action::Create(name), _) => self.say_why("Can't make the branch", icons::BRANCH, name, &why),
            (Action::Commit { .. }, _) => self.say_why("Can't commit", warning, "Nothing was committed", &why),
            (Action::Restore { .. }, _) => self.say_why("Can't discard the changes", warning, &name, &why),
            (Action::BringBack { .. }, _) => {
                self.say_why("Can't bring the changes back", warning, "That didn't work", &why);
            }
            (Action::Forget(_), _) => self.say_why("Can't delete the changes", warning, "That didn't work", &why),
        }
    }

    fn message_box_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let review = &self.panel.review;
        match message {
            WM_KEYDOWN => {
                let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
                // Both together are AltGr, which is for letters on some keyboards.
                let has_control = down(VK_CONTROL) && !down(VK_MENU);
                match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_RETURN if has_control => self.commit(),
                    VK_ESCAPE | VK_TAB => {
                        let _ = unsafe { SetFocus(Some(review.list.hwnd)) };
                    }
                    VK_A if has_control => unsafe {
                        SendMessageW(review.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    },
                    VK_BACK if has_control => self.find.delete_word(review.edit),
                    _ => return None,
                }
            }
            // The letters that come with these keys.
            WM_CHAR if matches!(wparam.0, 1 | 9 | 10 | 27 | 127) => {}
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(review.edit, self.hwnd, &self.menu_look(), lparam);
            }
            WM_PAINT => {
                let done = unsafe { DefSubclassProc(review.edit, message, wparam, lparam) };
                paint_cue(review.edit, CUE, &self.menu_look());
                return Some(done);
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let done = unsafe { DefSubclassProc(review.edit, message, wparam, lparam) };
                // The frame shows where the keyboard is.
                self.panel.redraw_top();
                return Some(done);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ---- For one file

    fn show_file_menu(&self, lparam: LPARAM) {
        let (review, clicked) = (&self.panel.review, menu::clicked(lparam));
        let mut at = clicked.unwrap_or_default();
        unsafe {
            if clicked.is_some() {
                let _ = ScreenToClient(review.list.hwnd, &mut at);
                let Some(row) = review.list.row_at(at.x, at.y) else { return };
                let _ = SetFocus(Some(review.list.hwnd));
                review.list.select(Some(row));
                self.show_file(Some(row));
            } else {
                at = POINT { x: self.scale(TICK_ROOM), y: self.scale(ROW) };
            }
            let _ = ClientToScreen(review.list.hwnd, &mut at);
        }
        let Some(row) = review.list.selected() else { return };
        let Ok(mut menu) = Menu::new() else { return };
        let is_there = review.files.borrow().get(row).is_some_and(|file| file.state != State::Deleted);
        menu.item(OPEN, "Open\tEnter", is_there, false);
        menu.item(DISCARD, "Discard changes…\tDel", !review.is_busy.get(), false);
        menu.separator();
        menu.item(TICK_ALL, "Tick all", true, false);
        menu.item(TICK_NONE, "Tick none", true, false);
        let files = review.files.borrow().clone();
        match menu.show(self.hwnd, at.x, at.y, &self.menu_look()) {
            Some(OPEN) => self.open_reviewed(),
            Some(DISCARD) => self.discard(Some(row)),
            Some(which @ (TICK_ALL | TICK_NONE)) => {
                review.tick(&files, which == TICK_ALL);
                self.panel.redraw();
            }
            _ => {}
        }
    }

    /// Brings a file back as it was in the last commit. The one that is there now goes to the Recycle Bin.
    fn discard(&self, row: Option<usize>) {
        let review = &self.panel.review;
        if review.is_busy.get() {
            return self.notify("Git is still busy");
        }
        let file = row.and_then(|row| review.files.borrow().get(row).cloned());
        let (Some(file), Some(root)) = (file, review.root.borrow().clone()) else { return };
        let Ok(own) = file.path.strip_prefix(&root) else { return };
        // All of it, as there can be several files with the same name.
        let name = own.to_string_lossy();
        let own = name.replace('\\', "/");
        // Neither the file nor the one that comes back may be somewhere else.
        let places = [Some(file.path.clone()), file.from.as_ref().map(|from| root.join(from))];
        let is_inside = |path: &PathBuf| path.parent().is_some_and(|folder| git::is_real(&root, folder));
        if !places.iter().flatten().all(is_inside) {
            return self.notify(&format!("{name} is behind a link to another place"));
        }
        if let Some(from) = file.taken_place(&root) {
            return self.notify(&format!("{name} was {from} before, and there is another file with that name now"));
        }
        // Git would just delete it.
        if let Some(above) = git::file_above(&root, &file.was(&root).unwrap_or_else(|| file.path.clone())) {
            let above = above.strip_prefix(&root).unwrap_or(&above).to_string_lossy().into_owned();
            return self.notify(&format!("{name} can't come back: {above} was a folder before, and now it is a file"));
        }
        let is_there = file.path.symlink_metadata().is_ok();
        let [title, first, text, button] = match file.state {
            State::New => ["Delete new file?", "", "It is new, and no commit has it.", "Move to Recycle Bin"],
            State::Deleted if is_there => [
                "Bring back file?", "", "It comes back from the last commit. The file that is there now goes to the \
                 Recycle Bin.", "Bring it back",
            ],
            State::Deleted => ["Bring back file?", "", "It comes back from the last commit.", "Bring it back"],
            State::Renamed => [
                "Discard changes?", "Discard all changes to ", "It gets the name and the text from the last commit \
                 again. The file as it is now goes to the Recycle Bin.", "Discard changes",
            ],
            State::Changed => [
                "Discard changes?", "Discard all changes to ", "It will be as in the last commit. The file as it is \
                 now goes to the Recycle Bin.", "Discard changes",
            ],
        };
        let first = if first.is_empty() { name.to_string() } else { format!("{first}{name}?") };
        let buttons = [(IDYES, button), (IDNO, "Cancel")];
        // Enter changes nothing.
        let icon = icons::WARNING;
        let message = Message { title, icon, first: &first, text, files: &[], note: "", buttons: &buttons, main: IDNO };
        if self.ask_about(&message) != Answer::Button(IDYES) {
            return;
        }
        // What isn't saved yet belongs to the file that goes to the Recycle Bin.
        if let Some(tab) = self.tab_of(&file.path).filter(|tab| self.is_tab_modified(*tab)) {
            let front = self.current_tab();
            let is_saved = self.go_to_tab(tab) && self.save();
            self.go_to_tab(front);
            if !is_saved {
                return;
            }
        }
        // The file must not be gone if Git can't bring back the other one.
        if let Err(why) = git::may_change(&root) {
            return self.notify(&format!("Can't discard {name}: {why}"));
        }
        let mut is_kept = false;
        let in_tabs = self.files_in_tabs(&file.path);
        if file.path.symlink_metadata().is_ok() {
            match file_work::recycle(self.hwnd, &file.path) {
                Ok(true) => {
                    is_kept = true;
                    if file.state == State::New {
                        self.close_deleted(&in_tabs);
                    }
                }
                Ok(false) => return,
                Err(error) => return self.notify(&format!("Can't discard {name}: {}", error.message())),
            }
        }
        let (files, new) = match (file.state, file.from) {
            (State::New, _) => (Vec::new(), vec![own]),
            // It gets the name from before again.
            (_, Some(from)) => (vec![from], vec![own]),
            _ => (vec![own], Vec::new()),
        };
        review.restored.replace(Some((file.path, is_kept)));
        self.act(root, Action::Restore { files, new });
    }

    /// The file in use has its text from the last commit again. That was asked for, so there is no question.
    fn show_restored(&self, path: Option<PathBuf>) {
        let is_own = path.is_some() && *self.path.borrow() == path;
        if is_own && self.modified() {
            // Somebody went on typing meanwhile.
            return self.check_file();
        }
        if let Some(path) = path.filter(|path| is_own && path.exists())
            && let Some((content, encoding)) = self.read(&path)
        {
            self.show_again(&path, &content, encoding);
        }
    }

    // ---- Branches

    pub(super) fn ask_for_branches(&self) {
        let root = self.panel.review.root.borrow().clone();
        match root {
            Some(root) => git::branches::ask(self.hwnd, WM_BRANCHES, root),
            None => self.show_changes(),
        }
    }

    /// Shows the branches, above the status bar.
    pub(super) fn choose_branch(&self, Branches { root, names }: Branches) {
        // Meanwhile, a file of another repository can be in front.
        if self.is_asking() || *self.panel.review.root.borrow() != Some(root.clone()) {
            return;
        }
        let names = match names {
            Ok(names) => names,
            Err(why) => return self.notify(&format!("Can't read the branches: {why}")),
        };
        let parts = self.branch_parts();
        let own = parts.into_iter().find(|(_, command, _)| *command == cmd::BRANCHES);
        let mut area = own.map_or(RECT { top: self.client().bottom, ..self.client() }, |(_, _, area)| area);
        unsafe {
            MapWindowPoints(Some(self.hwnd), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        let current = self.branch_name();
        let chosen = names.iter().position(|name| Some(name) == current.as_ref());
        let list = List {
            title: "branches".into(),
            icons: Vec::new(),
            fonts: Vec::new(),
            sample: "",
            words: Vec::new(),
            typed: Some(("Search, or type a new branch", "New branch")),
            can_search: true,
            names,
        };
        self.set_status_hot(Some(cmd::BRANCHES));
        let picked = picker::pick(self.hwnd, area, &self.menu_look(), &list, chosen);
        self.set_status_hot(None);
        self.focus_document();
        let action = match picked {
            Ok(Some(Picked::Item(index))) if Some(index) == chosen => return,
            Ok(Some(Picked::Item(index))) => Action::Switch(list.names[index].clone()),
            // Branches can't have spaces in their names.
            Ok(Some(Picked::Typed(name))) => Action::Create(name.split_whitespace().collect::<Vec<_>>().join("-")),
            Ok(None) => return,
            Err(error) => return self.notify(&format!("Can't show the branches: {error}")),
        };
        self.switch_to(root, action);
    }

    /// Goes to a branch, or makes one. Text that isn't saved is asked about before.
    pub(super) fn switch_to(&self, root: PathBuf, action: Action) {
        let is_new = matches!(action, Action::Create(_));
        // A new branch starts with what is there, so no file changes.
        let folder = git::lower(&root);
        let is_inside = |path: &Path| !is_new && Path::new(&git::lower(path)).starts_with(&folder);
        if self.save_for_git(is_inside, "Save before switching to the other branch?") {
            self.act(root, action);
        }
    }

    /// Where the texts are in their window, with room for the bars.
    fn texts_area(&self) -> RECT {
        let client = self.panel.review.client();
        let bar = self.scale(scroll_bar::ROOM);
        let right = client.right - bar;
        let below = if self.is_wide(right) { bar } else { 0 };
        RECT { left: 0, top: self.scale(HEAD), right, bottom: client.bottom - below }
    }

    /// Whether some lines don't fit into their side.
    fn is_wide(&self, right: i32) -> bool {
        let review = &self.panel.review;
        let widest = review.both.borrow().as_ref().map_or(0, |both| both.widest as i32);
        widest * review.letter.get().1 > self.side_width(right)
    }

    /// How wide a side is without the numbers.
    fn side_width(&self, right: i32) -> i32 {
        (right / 2 - self.numbers_width() - self.scale(GAP)).max(1)
    }

    /// How many rows fit, and how wide a side is without the numbers.
    fn texts_page(&self) -> (usize, i32) {
        let (review, area) = (&self.panel.review, self.texts_area());
        let (row, _) = review.letter.get();
        let page = ((area.bottom - area.top) / row).max(1) as usize;
        (page, self.side_width(area.right))
    }

    fn numbers_width(&self) -> i32 {
        let review = &self.panel.review;
        let lines = review.both.borrow().as_ref().map_or(0, |both| both.lines[0].len().max(both.lines[1].len()));
        (lines.max(100).ilog10() as i32 + 1) * review.letter.get().1 + 2 * self.scale(GAP)
    }

    fn arrange_texts(&self) {
        let (review, area) = (&self.panel.review, self.texts_area());
        let (page, _) = self.texts_page();
        let rows = review.both.borrow().as_ref().map_or(0, |both| both.rows.len());
        let bar = self.scale(scroll_bar::ROOM);
        let is_long = rows > page;
        let is_wide = self.is_wide(area.right);
        review.bars[0].place(is_long.then_some(RECT { left: area.right, right: area.right + bar, ..area }));
        // The edge towards the list goes down beside it.
        let left = self.scale(REACH);
        let below = RECT { left, top: area.bottom, bottom: area.bottom + bar, ..area };
        review.bars[1].place(is_wide.then_some(below));
        let theme = self.theme.get();
        let sides = review.both.borrow().as_ref().map_or(Vec::new(), |both| {
            let of = |start: &usize| {
                let rows = &both.rows[*start..];
                let long = rows.iter().take_while(|row| row.is_changed).count();
                let has = |side: fn(&Pair) -> Option<usize>| rows[..long].iter().any(|row| side(row).is_some());
                let kind = match (has(|row| row.old), has(|row| row.new)) {
                    (false, _) => 1,
                    (_, false) => 2,
                    _ => 0,
                };
                (*start..start + long, theme.changes[kind])
            };
            both.starts.iter().map(of).collect()
        });
        review.bars[0].show_marks(&Rc::new(Marks { sides, ..Default::default() }));
        self.scroll_texts(review.first.get());
        self.scroll_across(review.across.get());
    }

    fn scroll_texts(&self, first: usize) {
        let review = &self.panel.review;
        let (page, _) = self.texts_page();
        let rows = review.both.borrow().as_ref().map_or(0, |both| both.rows.len());
        review.first.set(first.min(rows.saturating_sub(page)));
        review.bars[0].follow(Scroll { lines: rows, first: review.first.get(), page, rows: 0 });
        review.redraw_texts();
    }

    fn scroll_across(&self, across: i32) {
        let review = &self.panel.review;
        let (_, side) = self.texts_page();
        let widest = review.both.borrow().as_ref().map_or(0, |both| both.widest as i32) * review.letter.get().1;
        review.across.set(across.clamp(0, (widest - side).max(0)));
        let first = review.across.get() as usize;
        review.bars[1].follow(Scroll { lines: widest as usize, first, page: side as usize, rows: 0 });
        review.redraw_texts();
    }

    fn review_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let review = &self.panel.review;
        let is_sideways = message == WM_MOUSEHWHEEL || wparam.0 as u32 & 0x4 != 0;
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            // The edge towards the list belongs to the panel.
            WM_NCHITTEST => {
                let mut at = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
                unsafe {
                    let _ = ScreenToClient(review.hwnd, &mut at);
                }
                let is_edge = at.x < self.scale(REACH);
                return is_edge.then_some(LRESULT(HTTRANSPARENT as isize));
            }
            WM_PAINT => self.paint_texts(),
            WM_LBUTTONDOWN => {
                let is_aside = self.panel.page.get() == Page::Aside;
                let list = if is_aside { &self.panel.aside.list } else { &review.list };
                let _ = unsafe { SetFocus(Some(list.hwnd)) };
            }
            WM_BAR_MOVED if review.bars[1].sent(lparam) => self.scroll_across(wparam.0 as i32),
            WM_BAR_MOVED => self.scrolled_by_hand(wparam.0),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if is_sideways => {
                let turned = (wparam.0 >> 16) as i16 as i32 * if message == WM_MOUSEHWHEEL { -1 } else { 1 };
                let turned = turned + review.wheel[1].get();
                let letters = turned / 40;
                review.wheel[1].set(turned % 40);
                self.scroll_across(review.across.get() - letters * 3 * review.letter.get().1);
            }
            WM_MOUSEWHEEL => {
                let rows = review.both.borrow().as_ref().map_or(0, |both| both.rows.len());
                let scroll = Scroll { lines: rows, first: review.first.get(), page: self.texts_page().0, rows: 0 };
                self.scrolled_by_hand(scroll_bar::turned(scroll, &review.wheel[0], wparam));
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn scrolled_by_hand(&self, first: usize) {
        let review = &self.panel.review;
        if review.current.take().is_some() {
            self.panel.redraw_top();
        }
        self.scroll_texts(first);
    }

    fn paint_texts(&self) {
        let (review, look) = (&self.panel.review, self.menu_look());
        let (theme, client, area) = (look.theme(), review.client(), self.texts_area());
        let pixel = look.scale(1).max(1);
        let half = area.right / 2;
        let sides = [0..half, half + pixel..client.right];
        let ((row_height, _), numbers) = (review.letter.get(), self.numbers_width());
        let both = review.both.borrow();
        let mut canvas = Canvas::new(client.right, client.bottom);
        canvas.fill(client, &[theme.editor]);
        canvas.fill(RECT { bottom: area.top, ..client }, &[mix(theme.editor, theme.text, 10)]);
        let (page, _) = self.texts_page();
        let shown = both.as_ref().map_or(&[][..], |both| {
            let first = review.first.get().min(both.rows.len());
            &both.rows[first..(first + page + 1).min(both.rows.len())]
        });
        // The letters of the changes are easier to read on faint colours.
        let faint = if theme.dark { 44 } else { 30 };
        let of_side = [theme.changes[2], theme.changes[1]];
        for (index, row) in shown.iter().enumerate().filter(|(_, row)| row.is_changed) {
            let top = area.top + index as i32 * row_height;
            for (side, line) in [row.old, row.new].into_iter().enumerate() {
                let colour = match line {
                    Some(_) => mix(theme.editor, of_side[side], faint),
                    None => mix(theme.editor, theme.text, 12),
                };
                let Range { start, end } = sides[side].clone();
                canvas.fill(RECT { left: start, top, right: end, bottom: top + row_height }, &[colour]);
            }
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(review.hwnd, &mut paint);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            // The height of a letter, which is in the middle of its row.
            let letters = row_height - look.scale(LINE_ROOM);
            let single = DT_SINGLELINE | DT_VCENTER;
            // Where the letters start that are different, and where they end.
            let extent = |text: &str| {
                let units: Vec<u16> = text.encode_utf16().collect();
                SelectObject(dc, review.font.get().into());
                if units.is_empty() { 0 } else { (GetTabbedTextExtentW(dc, &units, None) & 0xFFFF) as i32 }
            };
            if let Some(both) = both.as_ref() {
                for (index, row) in shown.iter().enumerate() {
                    let (Some(old), Some(new), true) = (row.old, row.new, row.is_changed) else { continue };
                    let lines = [both.line(0, old), both.line(1, new)];
                    let parts = different_part(lines[0], lines[1]);
                    let top = area.top + index as i32 * row_height;
                    for (side, part) in [parts.0, parts.1].into_iter().enumerate() {
                        // If all of it is different, there is nothing to point at.
                        if part.is_empty() || part.len() == lines[side].trim_start().len() {
                            continue;
                        }
                        let start = sides[side].start + numbers;
                        let place = |end: usize| start + extent(&lines[side][..end]) - review.across.get();
                        let (left, right) = (place(part.start).max(start), place(part.end).min(sides[side].end));
                        if left < right {
                            let area = RECT { left, top: top + pixel, right, bottom: top + row_height - pixel };
                            let colour = mix(theme.editor, of_side[side], if theme.dark { 110 } else { 84 });
                            canvas.shape(area, Round::all(look.scale(2)), &[colour], 256);
                        }
                    }
                }
            }
            // The last row can reach below the texts, into the corner between the scroll bars.
            canvas.fill(RECT { top: area.bottom, ..client }, &[theme.editor]);
            canvas.fill(RECT { left: half, right: half + pixel, ..client }, &[theme.border]);
            let is_held = self.is_on_divider();
            let (wide, edge) = if is_held { (look.held_edge(), look.accent()) } else { (pixel, theme.border) };
            canvas.fill(RECT { right: wide, ..client }, &[edge]);
            canvas.show(dc);
            let is_aside = self.panel.page.get() == Page::Aside;
            let names = if is_aside { ["Before", "Put aside"] } else { ["Last commit", "Now"] };
            for (name, side) in names.into_iter().zip(&sides) {
                let head = RECT { left: side.start + look.scale(GAP), top: 0, right: side.end, bottom: area.top };
                write(dc, name, look.font(), head, theme.muted, single | DT_END_ELLIPSIS);
            }
            match both.as_ref() {
                Some(both) => {
                    for (side, Range { start, end }) in sides.iter().cloned().enumerate() {
                        for (index, row) in shown.iter().enumerate() {
                            let Some(line) = [row.old, row.new][side] else { continue };
                            let top = area.top + index as i32 * row_height;
                            let right = start + numbers - look.scale(GAP);
                            let number = RECT { left: start, top, right, bottom: top + row_height };
                            let text = (line + 1).to_string();
                            write(dc, &text, review.font.get(), number, theme.faint, single | DT_RIGHT);
                        }
                        let saved = SaveDC(dc);
                        IntersectClipRect(dc, start + numbers, area.top, end, area.bottom);
                        for (index, row) in shown.iter().enumerate() {
                            let Some(line) = [row.old, row.new][side] else { continue };
                            let top = area.top + index as i32 * row_height;
                            let left = start + numbers - review.across.get();
                            let (mut x, y) = (left, top + (row_height - letters) / 2);
                            SelectObject(dc, review.font.get().into());
                            for (text, colour) in both.parts(side, line, theme) {
                                if x >= end {
                                    break;
                                }
                                let units: Vec<u16> = text.encode_utf16().collect();
                                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                                // Tabs count from the start of the line.
                                x += TabbedTextOutW(dc, x, y, &units, None, left) & 0xFFFF;
                            }
                        }
                        let _ = RestoreDC(dc, saved);
                    }
                }
                None => {
                    let middle = RECT { top: area.top, ..client };
                    write(dc, review.trouble.get(), look.font(), middle, theme.muted, single | DT_CENTER);
                }
            }
            let _ = BitBlt(screen, 0, 0, client.right, client.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(review.hwnd, &paint);
        }
    }
}
