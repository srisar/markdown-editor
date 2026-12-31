//! The page of the panel that looks for a text in all files of the folder.
use std::ops::Range;

use mdcore::explorer::is_skipped;
use mdcore::folder_search::{File, LeftOut, Line, Near, Query, Results, Row, Ticks};
use windows::Win32::UI::Controls::{EM_SETSEL, ODS_SELECTED};

use super::explorer::{file_icon, track_leaving, write};
use super::panel::{Page, hover_colour};
use super::replacing::focus_box;
use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::file_changes::{Chosen, New};
use crate::folder::Walk;
use crate::gloss::{EDGE, ROUND};
use crate::hunt::{self, Catch, Job, LIMIT};
use crate::menu::text_size;
use crate::picker::{keep_steady, name_window, paint_cue};

/// Sizes at 96 dots per inch: a row, the room for the arrow and for the icon of a file, and the letters of a line.
const ROW: i32 = 24;
const ARROW: i32 = 18;
const PICTURE: i32 = 21;
const LETTERS: i32 = 13;
const GAP: i32 = 8;
/// The box to tick while something is to be replaced, and the room for it.
const TICK: i32 = 15;
const TICK_ROOM: i32 = 23;
/// From the line that leads down from a file to the numbers.
const INDENT: i32 = 14;

const CUE: &str = "Text in all files";
pub(super) const REPLACE_CUE: &str = "Replace with";

/// The timers: when typing pauses, and when what was found before is no longer worth showing.
const TYPED: usize = 1;
const PAUSE: u32 = 180;
const WAITED: usize = 2;
const PATIENCE: u32 = 400;
/// That of the window, for when typing in the text pauses.
pub(super) const FOLLOW: usize = 2;
const FOLLOW_PAUSE: u32 = 150;

/// A longer selection isn't what somebody wants to look for.
const LONGEST: usize = 500;

/// Where the list was before the same is looked for again.
struct Back {
    selected: Option<(PathBuf, Option<usize>)>,
    first: usize,
    closed: Vec<PathBuf>,
    left_out: Vec<LeftOut>,
}

/// What the user was at.
#[derive(PartialEq)]
struct Place {
    focus: HWND,
    tab: usize,
    selection: Range<usize>,
}

fn is_same_path(one: &Path, other: &Path) -> bool {
    one == other || one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
}

/// Where to go when there are results.
#[derive(Clone, Copy, PartialEq)]
enum Go {
    /// To the line that is selected, or else the first one.
    Here,
    Down,
    Up,
}

pub(super) struct Search {
    pub edit: HWND,
    pub list: RowList,
    has_case: Cell<bool>,
    is_word: Cell<bool>,
    results: RefCell<Results>,
    /// How many files were too large.
    large: Cell<usize>,
    /// Whether something was left out because of a `.gitignore`.
    has_skipped: Cell<bool>,
    /// Whether there are more files than were looked at.
    is_vast: Cell<bool>,
    /// What the results are for.
    query: RefCell<Option<(String, bool, bool)>>,
    walk: RefCell<Option<Walk>>,
    /// Counts the searches.
    number: Cell<usize>,
    /// Whether the results are still those from before.
    is_old: Cell<bool>,
    /// Whether they are even those of something else.
    are_others: Cell<bool>,
    /// Set to go to the first match when it is there, if the user is still at the same place.
    awaited: RefCell<Option<(Place, Go)>>,
    /// Whether the text in use has changed since its lines were listed.
    is_text_new: Cell<bool>,
    /// Whether it was even edited, and not only read from its file.
    is_edited: Cell<bool>,
    /// Whether that was so for a text that isn't in use any more, while a search was running.
    is_behind: Cell<bool>,
    /// The match that was gone to last: its file, its line and where it is in that. The line changes with the text.
    went_to: RefCell<Option<(PathBuf, usize, usize)>>,
    /// Set after lines with that match were taken out: where, and how many of them were before it. New ones that come
    /// to the same place are most likely instead of them.
    cut: Cell<Option<(usize, usize)>>,
    /// The row after the match that was gone to, if that isn't a match any more.
    between: Cell<Option<usize>>,
    back: RefCell<Option<Back>>,
    /// Set while the program itself fills in the box.
    is_filling: Cell<bool>,
    /// The font of the editor.
    font: Cell<HFONT>,
}

impl Search {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<Search> {
        let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let edit = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("EDIT"), None, style, 0, 0, 0, 0, Some(panel), None, Some(instance), None,
            )?
        };
        let _ = unsafe { SetWindowSubclass(edit, Some(edit_procedure), 1, 0) };
        let _ = name_window(edit, CUE);
        keep_steady(edit);
        let list = RowList::new(panel, instance, Some(list_procedure))?;
        let _ = name_window(list.hwnd, "Matches");
        Ok(Search {
            edit,
            list,
            has_case: Cell::default(),
            is_word: Cell::default(),
            results: RefCell::default(),
            large: Cell::default(),
            has_skipped: Cell::default(),
            is_vast: Cell::default(),
            query: RefCell::default(),
            walk: RefCell::default(),
            number: Cell::default(),
            is_old: Cell::default(),
            are_others: Cell::default(),
            awaited: RefCell::default(),
            is_text_new: Cell::default(),
            is_edited: Cell::default(),
            is_behind: Cell::default(),
            went_to: RefCell::default(),
            cut: Cell::default(),
            between: Cell::default(),
            back: RefCell::default(),
            is_filling: Cell::default(),
            font: Cell::default(),
        })
    }

    pub fn set_look(&self, look: &menu::Look, code_font: &str) {
        self.list.bar.set_look(look.theme(), look.theme().bar);
        self.list.set_row_height(look.scale(ROW));
        let mut font = LOGFONTW {
            lfHeight: -look.scale(LETTERS),
            lfQuality: CLEARTYPE_QUALITY,
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        for (slot, unit) in font.lfFaceName.iter_mut().zip(code_font.encode_utf16().take(31)) {
            *slot = unit;
        }
        unsafe {
            let before = self.font.replace(CreateFontIndirectW(&font));
            let _ = DeleteObject(before.into());
            SendMessageW(self.edit, WM_SETFONT, Some(WPARAM(look.font().0 as usize)), Some(LPARAM(1)));
        }
    }

    /// Whether small and large letters matter, and whether only whole words count.
    pub fn options(&self) -> (bool, bool) {
        (self.has_case.get(), self.is_word.get())
    }

    /// Gives the keyboard to the box.
    pub fn focus(&self, selects_all: bool) {
        unsafe {
            let _ = SetFocus(Some(self.edit));
            if selects_all {
                SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            }
        }
    }

    fn fill(&self, text: &str) {
        self.is_filling.set(true);
        unsafe {
            let _ = SetWindowTextW(self.edit, &HSTRING::from(text));
        }
        self.is_filling.set(false);
    }

    fn text(&self) -> String {
        Dialog::text_of(self.edit)
    }

    /// What is in the box, and how to look for it.
    fn asked(&self) -> Option<(String, bool, bool)> {
        let (has_case, is_word) = self.options();
        Some((self.text(), has_case, is_word)).filter(|(needle, ..)| !needle.is_empty())
    }

    /// Whether the list has all that was found of what is in the box.
    pub fn is_settled(&self) -> bool {
        self.walk.borrow().is_none() && self.asked().is_some() && self.asked() == *self.query.borrow()
    }

    /// How many matches are ticked, and how many there are.
    pub fn counts(&self) -> (usize, usize) {
        let results = self.results.borrow();
        (results.chosen().0, results.files().iter().map(|file| file.count).sum())
    }

    /// The files with lines that are ticked, to put `with` there.
    pub fn chosen_files(&self, with: String) -> Vec<(PathBuf, Chosen)> {
        let query = self.query.borrow().as_ref().and_then(|(needle, case, word)| Query::new(needle, *case, *word));
        let Some(query) = query else { return Vec::new() };
        let (results, new) = (self.results.borrow(), Arc::new(New { query, with }));
        let chosen = |file: &File| {
            let (lines, left_out, new) = (file.lines.clone(), file.left_out.clone(), new.clone());
            // Of a file in which the search ended, only the first matches are listed.
            let most = if results.is_cut { file.count } else { LIMIT };
            (file.path.clone(), Chosen { lines, left_out, most, new })
        };
        results.files().iter().filter(|file| file.left_out.contains(&false)).map(chosen).collect()
    }

    /// Whether the line that was selected before the search isn't there again yet.
    fn is_coming_back(&self) -> bool {
        self.back.borrow().as_ref().is_some_and(|back| back.selected.is_some())
    }

    fn comes_back_to(&self, place: Option<(PathBuf, Option<usize>)>) {
        if let Some(back) = self.back.borrow_mut().as_mut() {
            back.selected = place;
        }
    }

    /// The next or previous line from the one that is selected, or from where that was.
    fn next_row(&self, down: bool) -> Option<usize> {
        let results = self.results.borrow();
        match (self.list.selected(), self.between.get()) {
            (None, Some(row)) if down => results.after(row),
            (None, Some(row)) => results.before(row),
            (selected, _) => results.neighbour(selected, down),
        }
    }

    /// The place of a row in the files, to find it again.
    fn place_of(&self, row: usize) -> Option<(PathBuf, Option<usize>)> {
        let results = self.results.borrow();
        let (file, line) = match *results.rows().get(row)? {
            Row::File(file) => (file, None),
            Row::Line { file, line } => (file, Some(line)),
            Row::Gap => return None,
        };
        let file = &results.files()[file];
        Some((file.path.clone(), line.map(|line| file.lines[line].number)))
    }

    /// The row at a place in the list. Between two files there is none.
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        self.list.row_at(x, y).filter(|row| !matches!(self.results.borrow().rows().get(*row), Some(Row::Gap)))
    }
}

pub(super) extern "system" fn edit_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| [app.panel.search.edit, app.panel.replace.edit].contains(&edit))
        .and_then(|app| app.search_box_message(edit, message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(edit, message, wparam, lparam) })
}

extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.panel.search.list.hwnd == list)
        .and_then(|app| app.results_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(list, message, wparam, lparam) })
}

impl App {
    // ---- Looking for something

    /// Shows the panel, asks what to look for, and looks for it again if that is known.
    pub(super) fn search_files(&self) {
        if self.shows_guide() {
            return;
        }
        if !self.has_folder() {
            return self.notify("Open a folder first, to search in its files");
        }
        let search = &self.panel.search;
        if !self.is_blank() && !self.panel.has_focus() {
            let selection = self.sci.selection();
            if !selection.is_empty() && selection.len() <= LONGEST {
                let selected = self.sci.text_in(selection);
                // After going to a match, that is selected, and could only differ in its large letters.
                let is_same = !search.has_case.get() && selected.to_lowercase() == search.text().to_lowercase();
                if !is_same && !selected.contains(['\r', '\n']) {
                    search.fill(&selected);
                }
            }
        }
        self.set_panel_page(Page::Search);
        if self.show_panel() {
            search.focus(true);
            self.run_search();
        }
    }

    pub(super) fn search_typed(&self) {
        let search = &self.panel.search;
        if search.is_filling.get() {
            return;
        }
        search.awaited.take();
        self.forget_told();
        // Nothing has to be read for this.
        if search.text().is_empty() {
            return self.run_search();
        }
        unsafe {
            SetTimer(Some(self.panel.hwnd), TYPED, PAUSE, None);
        }
    }

    pub(super) fn search_waited(&self, timer: usize) {
        let _ = unsafe { KillTimer(Some(self.panel.hwnd), timer) };
        if timer == TYPED {
            return self.run_search();
        }
        if self.panel.search.is_old.get() {
            self.panel.search.results.take();
            self.list_results(None, 0);
        }
    }

    pub(super) fn switch_search_option(&self, is_case: bool) {
        let search = &self.panel.search;
        let option = if is_case { &search.has_case } else { &search.is_word };
        option.set(!option.get());
        self.run_search();
        self.panel.redraw_top();
    }

    pub(super) fn switch_search_ignored(&self) {
        {
            let mut settings = self.settings.borrow_mut();
            settings.search_ignored = !settings.search_ignored;
        }
        self.run_search();
    }

    pub(super) fn stop_searching(&self) {
        let search = &self.panel.search;
        search.walk.take();
        search.number.set(search.number.get() + 1);
        search.is_old.set(false);
        search.awaited.take();
        search.is_behind.set(false);
        for timer in [TYPED, WAITED] {
            let _ = unsafe { KillTimer(Some(self.panel.hwnd), timer) };
        }
    }

    /// Without a search, there won't be others instead of them.
    pub(super) fn drop_other_results(&self) {
        let search = &self.panel.search;
        if search.are_others.take() {
            search.query.take();
            search.results.take();
            self.list_results(None, 0);
        }
    }

    /// Another folder is open now, or none.
    pub(super) fn search_other_folder(&self) {
        self.stop_searching();
        self.forget_replaced();
        self.panel.search.are_others.set(false);
        self.panel.search.query.take();
        self.panel.search.went_to.take();
        self.panel.search.results.take();
        self.list_results(None, 0);
        if !self.has_folder() {
            self.hide_panel();
        } else if self.is_page_shown(Page::Search) {
            self.run_search();
        }
    }

    pub(super) fn run_search(&self) {
        let search = &self.panel.search;
        self.stop_searching();
        let asked = search.asked();
        let is_same = search.query.replace(asked.clone()) == asked;
        if !is_same {
            search.went_to.take();
        }
        let query = asked.and_then(|(needle, has_case, is_word)| Query::new(&needle, has_case, is_word));
        // The texts are read as they are now.
        search.is_text_new.set(false);
        search.is_edited.set(false);
        let Some((query, root)) = query.zip(self.folder_root()) else {
            search.are_others.set(false);
            search.results.take();
            self.list_results(None, 0);
            return self.look_up();
        };
        let back = || {
            let results = search.results.borrow();
            let closed = results.files().iter().filter(|file| !file.is_open).map(|file| file.path.clone()).collect();
            let selected = search.list.selected().and_then(|row| search.place_of(row));
            let left_out = results.left_out();
            Back { selected, first: search.list.scroll().first, closed, left_out }
        };
        let are_others = !is_same || search.are_others.get();
        search.back.replace((!are_others).then(back));
        search.are_others.set(are_others);
        search.is_old.set(true);
        let number = search.number.get();
        let shows_hidden = self.settings.borrow().explorer_hidden;
        let shows_ignored = self.settings.borrow().search_ignored;
        let small = |path: PathBuf| path.to_string_lossy().to_lowercase();
        let unsaved = self.unsaved_texts().into_iter().map(|(path, text)| (small(path), text)).collect();
        let job = Job { number, root, shows_hidden, shows_ignored, query, unsaved };
        search.walk.replace(Some(hunt::start(self.hwnd, WM_SEARCHED, job)));
        unsafe {
            SetTimer(Some(self.panel.hwnd), WAITED, PATIENCE, None);
        }
        self.look_up();
        self.panel.redraw_top();
    }

    pub(super) fn files_were_searched(&self, catch: Catch) {
        let search = &self.panel.search;
        if catch.number != search.number.get() {
            return;
        }
        let was_old = search.is_old.replace(false);
        {
            let mut results = search.results.borrow_mut();
            if was_old {
                *results = Results::default();
                search.large.set(0);
                search.has_skipped.set(false);
                search.is_vast.set(false);
                search.are_others.set(false);
            }
            for (path, found) in catch.files {
                results.add(path, found);
            }
            if let Some(back) = search.back.borrow_mut().as_mut() {
                results.leave_out_again(&mut back.left_out);
            }
            results.is_cut |= catch.is_cut;
        }
        search.large.set(search.large.get() + catch.large);
        search.has_skipped.set(search.has_skipped.get() | catch.has_skipped);
        search.is_vast.set(search.is_vast.get() | catch.is_vast);
        let selected = if was_old { None } else { search.list.selected().and_then(|row| search.place_of(row)) };
        // What was selected before the search is so again as soon as it is there.
        let selected = selected.or_else(|| search.back.borrow().as_ref().and_then(|back| back.selected.clone()));
        let first_before = search.back.borrow().as_ref().map_or(0, |back| back.first);
        let mut first = if was_old { first_before } else { search.list.scroll().first };
        if catch.is_done {
            search.walk.take();
            if let Some(back) = search.back.take() {
                let mut results = search.results.borrow_mut();
                for path in &back.closed {
                    if let Some(file) = results.file_at(path) {
                        results.set_open(file, false);
                    }
                }
                first = back.first;
            }
        }
        let selected = selected.and_then(|(path, line)| search.results.borrow().position(&path, line));
        if selected.is_some() {
            search.comes_back_to(None);
        }
        self.list_results(selected, first);
        if catch.is_done && search.is_text_new.get() {
            self.follow_text();
        }
        let is_behind = catch.is_done && search.is_behind.take();
        let go = search.awaited.borrow().as_ref().map(|(_, go)| *go);
        let row = match (go, search.list.selected()) {
            (Some(Go::Here), Some(row)) => Some(row),
            (Some(Go::Up), Some(_)) => search.next_row(false),
            _ => search.next_row(true),
        };
        if catch.is_done || row.is_some() && !search.is_coming_back() {
            let awaited = search.awaited.take().map(|(place, _)| place);
            if let Some(row) = row.filter(|_| awaited == Some(self.place()) && !self.is_busy()) {
                self.select_result(row);
                self.use_result(row);
            }
        }
        if is_behind {
            self.run_search();
        }
    }

    fn place(&self) -> Place {
        Place { focus: unsafe { GetFocus() }, tab: self.tab.get(), selection: self.sci.selection() }
    }

    /// Whether what was typed isn't found yet, or the line where the user was. Then it goes on when that is there.
    fn waits_for_results(&self, go: Go) -> bool {
        let search = &self.panel.search;
        if self.is_page_shown(Page::Search) && search.asked() != *search.query.borrow() {
            // It was typed just now.
            self.run_search();
        }
        let is_coming = !search.is_old.get() && search.is_coming_back();
        let has_none = search.are_others.get() || search.results.borrow().rows().is_empty() || is_coming;
        let has_to_wait = has_none && search.walk.borrow().is_some();
        search.awaited.replace(has_to_wait.then(|| (self.place(), go)));
        has_to_wait
    }

    /// The document in use was changed: its lines in the list follow when typing pauses.
    pub(super) fn searched_text_changed(&self, position: usize, lines_added: isize) {
        let search = &self.panel.search;
        if self.searched_in_files().is_none() {
            return;
        }
        search.is_text_new.set(true);
        search.is_edited.set(true);
        unsafe {
            SetTimer(Some(self.hwnd), FOLLOW, FOLLOW_PAUSE, None);
        }
        let cut = search.cut.take();
        if lines_added == 0 {
            return;
        }
        if let Some((path, number, at)) = search.went_to.borrow_mut().as_mut()
            && self.path.borrow().as_deref().is_some_and(|own| is_same_path(own, path))
        {
            let line = self.sci.line_at(position);
            if let Some((_, before)) = cut.filter(|(place, _)| *place == position && lines_added > 0) {
                *number = line + before.min(lines_added as usize);
            } else if line < *number || line == *number && position - self.sci.line_range(line).start <= *at {
                let before = *number - line;
                if lines_added < 0 && lines_added.unsigned_abs() > before {
                    search.cut.set(Some((position, before)));
                }
                *number = number.saturating_add_signed(lines_added).max(line);
            }
        }
    }

    /// Does something that reads the text again. The match that was gone to is most likely still in the same line.
    pub(super) fn keep_result(&self, load: impl FnOnce()) {
        let search = &self.panel.search;
        let (went_to, is_edited) = (search.went_to.take(), search.is_edited.get());
        load();
        search.went_to.replace(went_to);
        search.is_edited.set(is_edited);
    }

    /// Another document comes into use.
    pub(super) fn leave_searched_text(&self) {
        let search = &self.panel.search;
        if search.walk.borrow().is_some() && search.is_text_new.take() && search.is_edited.take() {
            // Its text can't be searched by itself later.
            search.is_behind.set(true);
        }
        self.follow_text();
    }

    /// Lists the lines of the document in use as they are now, if it was changed.
    pub(super) fn follow_text(&self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), FOLLOW) };
        if self.panel.search.is_text_new.take() {
            self.search_text_again();
        }
    }

    /// The text of the document in use is different, and so is what was found in it.
    fn search_text_again(&self) {
        let search = &self.panel.search;
        if !self.is_page_shown(Page::Search) {
            return;
        }
        if search.walk.borrow().is_some() {
            // When that is done.
            return search.is_text_new.set(true);
        }
        search.is_edited.set(false);
        let query = search.query.borrow().as_ref().and_then(|(needle, case, word)| Query::new(needle, *case, *word));
        let (Some(query), Some(path), Some(root)) = (query, self.path.borrow().clone(), self.folder_root()) else {
            return;
        };
        let has_it = search.results.borrow().file_at(&path).is_some();
        let shows_hidden = self.settings.borrow().explorer_hidden;
        let is_below = path.strip_prefix(&root).is_ok_and(|path| shows_hidden || !path.iter().any(is_skipped));
        if !has_it && !is_below {
            return;
        }
        let found = self.sci.with_text(|text| query.lines(text, LIMIT));
        let is_new = !has_it && found.count > 0;
        if is_new && !self.settings.borrow().search_ignored && hunt::is_ignored(&root, &path) {
            return;
        }
        let selected = search.list.selected().and_then(|row| search.place_of(row));
        let went_to = search.went_to.borrow().clone().filter(|(file, ..)| is_same_path(file, &path));
        let went_to = went_to.map(|(_, number, _)| number);
        let (row, between) = {
            let mut results = search.results.borrow_mut();
            let own = results.file_at(&path);
            // The line of this file that was selected, or the one that was gone to and has no match any more.
            let number = match &selected {
                Some((file, Some(number))) if results.file_at(file) == own => went_to.or(Some(*number)),
                None => went_to,
                _ => None,
            };
            let (head, count, before) = (results.position(&path, None), results.rows().len(), search.between.get());
            results.update(&path, found);
            match (number, selected) {
                (Some(number), _) => match results.near(&path, number) {
                    Some(Near::Row(row)) => (Some(row), None),
                    Some(Near::Before(row)) => (None, Some(row)),
                    None => (None, head.or(before)),
                },
                (None, Some((file, line))) => (results.position(&file, line), None),
                (None, None) => {
                    let moved = |row: usize| match head {
                        Some(head) if head < row => (row + results.rows().len()).saturating_sub(count).max(head),
                        _ => row,
                    };
                    (None, before.map(moved))
                }
            }
        };
        self.list_results(row, search.list.scroll().first);
        search.between.set(between);
    }

    /// What to look for in the texts while the panel is open, and how.
    pub(super) fn searched_in_files(&self) -> Option<(String, bool, bool)> {
        self.panel.search.query.borrow().clone().filter(|_| self.is_page_shown(Page::Search))
    }

    // ---- The list

    /// Shows the results, with this row selected and this one at the top.
    fn list_results(&self, selected: Option<usize>, first: usize) {
        let search = &self.panel.search;
        let count = search.results.borrow().rows().len();
        search.between.set(None);
        search.list.fill(count, selected, first);
        if selected.is_none() {
            search.list.select(None);
        }
        if self.panel_height() > 0 {
            self.arrange_results();
        }
        self.panel.redraw();
    }

    /// The rows have the whole width if all of them can be seen.
    pub(super) fn arrange_results(&self) {
        let (list, room) = (&self.panel.search.list, self.panel_room());
        let (count, height) = (self.panel.search.results.borrow().rows().len(), (room.bottom - room.top).max(0));
        let is_long = count as i32 * self.scale(ROW) > height;
        let bar = RECT { left: room.right - self.scale(scroll_bar::ROOM), ..room };
        let right = if is_long { bar.left } else { room.right };
        let is_shown = count > 0 && self.panel.page.get() == Page::Search;
        let shown = if is_shown { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        unsafe {
            let had_focus = GetFocus() == list.hwnd;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | shown;
            let _ = SetWindowPos(list.hwnd, None, room.left, room.top, right - room.left, height, flags);
            if had_focus && count == 0 {
                self.panel.search.focus(false);
                if let Some((place, _)) = self.panel.search.awaited.borrow_mut().as_mut() {
                    place.focus = GetFocus();
                }
            }
        }
        list.bar.place((is_long && is_shown).then_some(bar));
        // In a higher panel, more of the first rows can be seen.
        list.scroll_to(list.scroll().first);
    }

    /// What the row at the top says about the results.
    pub(super) fn search_summary(&self) -> String {
        let search = &self.panel.search;
        if search.query.borrow().is_none() {
            return String::new();
        }
        let results = search.results.borrow();
        let is_searching = search.walk.borrow().is_some();
        if is_searching && results.files().is_empty() {
            return "Searching…".into();
        }
        let large = match search.large.get() {
            _ if is_searching => "…".into(),
            0 => String::new(),
            1 => ". 1 file is too large to search".into(),
            large => format!(". {large} files are too large to search"),
        };
        let is_empty = results.files().is_empty() && !is_searching;
        let skipped = if is_empty && search.has_skipped.get() { ". What .gitignore lists was left out" } else { "" };
        let vast = if search.is_vast.get() { ". Only the first 100,000 files and folders were searched" } else { "" };
        results.summary() + skipped + vast + &large
    }

    /// What the empty panel says.
    pub(super) fn search_hint(&self) -> Option<String> {
        let is_empty = self.panel.search.query.borrow().is_none();
        is_empty.then(|| format!("Type what to look for in {}", self.folder_name().unwrap_or_default()))
    }

    /// Opens or closes a file in the list, or goes to a match.
    fn use_result(&self, row: usize) {
        let search = &self.panel.search;
        let kind = search.results.borrow().rows().get(row).copied();
        let (path, line) = match kind {
            Some(Row::File(file)) => {
                let is_open = search.results.borrow().files()[file].is_open;
                search.results.borrow_mut().set_open(file, !is_open);
                return self.list_results(Some(row), search.list.scroll().first);
            }
            Some(Row::Line { file, line }) => {
                let results = search.results.borrow();
                let file = &results.files()[file];
                (file.path.clone(), file.lines[line].clone())
            }
            Some(Row::Gap) | None => return,
        };
        if self.tab_of(&path).is_none() && !path.is_file() {
            return self.notify(&format!("{} isn't there any more", path.display()));
        }
        self.open_file(&path);
        if self.tab_of(&path) != Some(self.tab.get()) {
            return; // It couldn't be read.
        }
        if self.view() == View::Preview {
            self.set_view(View::Split);
        }
        self.leave_preview();
        self.find.from_preview.set(false);
        let Some((needle, has_case, is_word)) = search.query.borrow().clone() else { return };
        if self.find.is_open() && self.find.text() != needle {
            // It would mark something else.
            self.find.fill(&needle);
            self.find.case.set(has_case);
            self.find.word.set(is_word);
        }
        self.look_up();
        search.went_to.replace(Some((path, line.number, line.at)));
        let place = self.sci.line_range(line.number).start + line.at;
        let flags = find_flags(has_case, is_word);
        let len = self.sci.len();
        // The text can be another one by now. Then it is the nearest one.
        let after = self.sci.find(&needle, place.min(len), len, flags);
        let before = || self.sci.find(&needle, place.min(len), 0, flags);
        let found = match after {
            Some(found) if found.start == place => Some(found),
            after => after.into_iter().chain(before()).min_by_key(|found| found.start.abs_diff(place)),
        };
        match found {
            Some(found) => {
                self.sci.select(found.clone());
                self.show_current();
                self.scroll_around(found.start);
                // In a file that was just opened, the lines there are only wrapped when they are painted. So it may
                // not be in the middle yet.
                unsafe {
                    let _ = UpdateWindow(self.sci.hwnd);
                }
                self.scroll_around(found.start);
            }
            None => self.notify(&format!("“{needle}” isn't in {} any more", self.name())),
        }
        self.focus_document();
    }

    /// Goes to the next or previous match of all files.
    pub(super) fn next_result(&self, down: bool) {
        if self.waits_for_results(if down { Go::Down } else { Go::Up }) {
            return;
        }
        // There may be others now after typing.
        self.follow_text();
        match self.panel.search.next_row(down) {
            Some(row) => {
                self.select_result(row);
                self.use_result(row);
            }
            None => self.notify("Search in all files first, with Ctrl+Shift+F"),
        }
    }

    fn select_result(&self, row: usize) {
        let search = &self.panel.search;
        search.went_to.take();
        search.comes_back_to(if search.is_old.get() { search.place_of(row) } else { None });
        self.panel.search.list.select(Some(row));
        self.panel.search.list.show(row);
    }

    // ---- Mouse and keyboard

    /// Keys for the results. Returns false for others.
    fn results_key(&self, key: VIRTUAL_KEY, is_in_box: bool) -> bool {
        let (search, down) = (&self.panel.search, |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0);
        let (count, page) = (search.results.borrow().rows().len(), search.list.scroll().page.max(1));
        let selected = search.list.selected();
        let row = match key {
            VK_ESCAPE => {
                self.hide_panel();
                return true;
            }
            VK_RETURN => {
                if self.waits_for_results(Go::Here) {
                    return true;
                }
                if let Some(row) = selected.or_else(|| search.next_row(true)) {
                    self.select_result(row);
                    self.use_result(row);
                }
                return true;
            }
            VK_DOWN if !down(VK_MENU) => selected.map(|row| row + 1).or(search.between.get()).unwrap_or(0),
            VK_NEXT => selected.map(|row| row + page).or(search.between.get()).unwrap_or(0),
            VK_UP if !down(VK_MENU) => match selected {
                // From the first one, back to the box.
                None if search.between.get().is_some() => search.between.get().unwrap_or(0).saturating_sub(1),
                None | Some(0) if !is_in_box => {
                    self.focus_lowest_box();
                    return true;
                }
                _ => selected.unwrap_or(0).saturating_sub(1),
            },
            VK_PRIOR => selected.unwrap_or(0).saturating_sub(page),
            VK_LEFT | VK_RIGHT if !is_in_box => {
                let Some(row) = selected else { return true };
                let kind = search.results.borrow().rows().get(row).copied();
                match kind {
                    Some(Row::File(file)) => {
                        let is_open = search.results.borrow().files()[file].is_open;
                        if is_open != (key == VK_RIGHT) {
                            self.use_result(row);
                        } else if is_open {
                            self.select_result(row + 1);
                        }
                    }
                    Some(Row::Line { line, .. }) if key == VK_LEFT => self.select_result(row - line - 1),
                    _ => {}
                }
                return true;
            }
            _ => return false,
        };
        if count > 0 {
            let row = search.results.borrow().beside_gap(row, matches!(key, VK_DOWN | VK_NEXT));
            self.select_result(row);
        }
        true
    }

    fn search_box_message(&self, edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let is_replacement = edit == self.panel.replace.edit;
        let key = VIRTUAL_KEY(wparam.0 as u16);
        match message {
            WM_KEYDOWN => {
                let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
                // Both together are AltGr, which is for letters on some keyboards.
                let has_control = down(VK_CONTROL) && !down(VK_MENU);
                self.notify("");
                match key {
                    VK_A if has_control => focus_box(edit, true),
                    VK_TAB if !has_control => self.go_around_panel(edit, !down(VK_SHIFT)),
                    VK_RETURN if is_replacement && has_control => self.replace_in_files(),
                    VK_RETURN if is_replacement => self.notify("Ctrl+Enter replaces what is ticked"),
                    VK_BACK if has_control => self.find.delete_word(edit),
                    key if self.results_key(key, true) => {}
                    _ => return None,
                }
            }
            WM_SYSKEYDOWN if key == VK_C => self.switch_search_option(true),
            WM_SYSKEYDOWN if key == VK_W => self.switch_search_option(false),
            // Windows would beep for these.
            WM_CHAR if matches!(wparam.0, 0x01 | 0x09 | 0x0A | 0x0D | 0x1B | 0x7F) => {}
            WM_SYSCHAR if matches!(wparam.0 as u8 | 0x20, b'c' | b'w') => {}
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, self.hwnd, &self.menu_look(), lparam);
            }
            WM_PAINT => {
                let done = unsafe { DefSubclassProc(edit, message, wparam, lparam) };
                paint_cue(edit, if is_replacement { REPLACE_CUE } else { CUE }, &self.menu_look());
                return Some(done);
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let done = unsafe { DefSubclassProc(edit, message, wparam, lparam) };
                // The frame and the rows show where the keyboard is.
                self.panel.redraw();
                return Some(done);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn results_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let search = &self.panel.search;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.notify("");
                let _ = unsafe { SetFocus(Some(search.list.hwnd)) };
                // Windows would take the last row for a click below it, and select the space between two files.
                let Some(row) = search.row_at(x, y) else { return Some(LRESULT(0)) };
                search.went_to.take();
                search.list.select(Some(row));
                let left = self.scale(EDGE + ARROW);
                if self.panel.replace.is_open() && (left..left + self.scale(TICK_ROOM)).contains(&x) {
                    self.switch_tick_of(row);
                    return Some(LRESULT(0));
                }
                // The second click would open again what the first one closed.
                let is_file = matches!(search.results.borrow().rows().get(row), Some(Row::File(_)));
                if message == WM_LBUTTONDOWN || !is_file {
                    self.use_result(row);
                }
            }
            // The list would follow the mouse while the button is down.
            WM_LBUTTONUP => {}
            WM_MOUSEMOVE => {
                search.list.set_hot(search.row_at(x, y));
                track_leaving(search.list.hwnd);
            }
            WM_MOUSELEAVE => search.list.set_hot(None),
            WM_MOUSEWHEEL => {
                search.list.turn_wheel(wparam);
                let mut at = POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(search.list.hwnd, &mut at);
                }
                search.list.set_hot(search.row_at(at.x, at.y));
            }
            WM_KEYDOWN if self.key_to_replace(VIRTUAL_KEY(wparam.0 as u16)) => {}
            WM_KEYDOWN => {
                self.notify("");
                if !self.results_key(VIRTUAL_KEY(wparam.0 as u16), false) {
                    let default = || unsafe { DefSubclassProc(search.list.hwnd, message, wparam, lparam) };
                    let done = search.list.at_once(default);
                    search.list.bar.follow(search.list.scroll());
                    return Some(done);
                }
            }
            WM_SYSKEYDOWN if wparam.0 == VK_C.0 as usize => self.switch_search_option(true),
            WM_SYSKEYDOWN if wparam.0 == VK_W.0 as usize => self.switch_search_option(false),
            // The list would look for a row that starts with the letter.
            WM_CHAR => {}
            // Windows would beep for these.
            WM_SYSCHAR if matches!(wparam.0 as u8 | 0x20, b'c' | b'w') => {}
            LB_GETTEXT | LB_GETTEXTLEN => {
                let results = search.results.borrow();
                let ticked = |ticks| match ticks {
                    Ticks::Some if self.panel.replace.is_open() => ", partly ticked",
                    Ticks::None if self.panel.replace.is_open() => ", not ticked",
                    _ => "",
                };
                let text = match results.rows().get(wparam.0) {
                    None => return Some(LRESULT(LB_ERR as isize)),
                    Some(Row::Gap) => String::new(),
                    Some(&Row::Line { file, line }) => {
                        let ticks = if results.is_left_out(file, line) { Ticks::None } else { Ticks::All };
                        let line = &results.files()[file].lines[line];
                        format!("Line {}: {}{}", line.number + 1, line.shown, ticked(ticks))
                    }
                    Some(&Row::File(file)) => {
                        let ticks = ticked(results.ticks(file));
                        let file = &results.files()[file];
                        let state = if file.is_open { "open" } else { "closed" };
                        let matches = if file.count == 1 { "match" } else { "matches" };
                        format!("{}, {} {matches}, {state}{ticks}", self.shown_name(&file.path).0, file.count)
                    }
                };
                return Some(search.list.give_text(message, wparam, lparam, &text));
            }
            WM_ERASEBKGND => return Some(search.list.erase(wparam, self.theme.get().bar)),
            WM_SETFOCUS | WM_KILLFOCUS => search.list.redraw(),
            _ => return None,
        }
        if matches!(message, WM_SETFOCUS | WM_KILLFOCUS) { None } else { Some(LRESULT(0)) }
    }

    /// Takes a line, or all lines of a file, in or leaves them out when the others are replaced.
    fn switch_tick_of(&self, row: usize) {
        let search = &self.panel.search;
        if search.is_old.get() {
            return; // There are others in a moment.
        }
        {
            let mut results = search.results.borrow_mut();
            let (file, line, is_out) = match results.rows().get(row) {
                Some(&Row::File(file)) => (file, None, results.ticks(file) == Ticks::All),
                Some(&Row::Line { file, line }) => (file, Some(line), !results.is_left_out(file, line)),
                _ => return,
            };
            results.leave_out(file, line, is_out);
        }
        search.list.redraw();
        self.panel.redraw_top();
    }

    /// Keys in the list that are for replacing. Returns false for others.
    fn key_to_replace(&self, key: VIRTUAL_KEY) -> bool {
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        let (list, is_open) = (&self.panel.search.list, self.panel.replace.is_open());
        let has_control = down(VK_CONTROL) && !down(VK_MENU);
        match key {
            VK_TAB if !has_control => self.go_around_panel(list.hwnd, !down(VK_SHIFT)),
            VK_SPACE if is_open => {
                if let Some(row) = list.selected() {
                    self.switch_tick_of(row);
                }
            }
            VK_RETURN if is_open && has_control => self.replace_in_files(),
            VK_Z if has_control => self.take_back_in_files(),
            _ => return false,
        }
        true
    }

    /// The name of a file, and its folder below the open one.
    fn shown_name(&self, path: &Path) -> (String, String) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        (name, self.folder_in_tree(path).unwrap_or_default())
    }

    // ---- Painting

    pub(super) fn draw_result(&self, item: &DRAWITEMSTRUCT) {
        let search = &self.panel.search;
        let results = search.results.borrow();
        let Some(&row) = results.rows().get(item.itemID as usize) else { return };
        let look = self.menu_look();
        let (theme, area) = (look.theme(), item.rcItem);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let mut canvas = Canvas::new(width, height);
        canvas.fill(RECT { left: 0, top: 0, right: width, bottom: height }, &[theme.bar]);
        unsafe {
            // In one go, so that a row never shows without its text.
            let dc = CreateCompatibleDC(Some(item.hDC));
            let bitmap = CreateCompatibleBitmap(item.hDC, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            match row {
                Row::File(file) => {
                    let ticks = self.panel.replace.is_open().then(|| results.ticks(file));
                    self.draw_file(dc, canvas, item, &results.files()[file], ticks);
                }
                Row::Line { file, line } => {
                    let is_out = self.panel.replace.is_open().then(|| results.is_left_out(file, line));
                    self.draw_line(dc, canvas, item, &results.files()[file].lines[line], results.digits(), is_out);
                }
                Row::Gap => canvas.show(dc),
            }
            let _ = BitBlt(item.hDC, area.left, area.top, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }

    /// The colour of a row that is selected or under the mouse, or else `None`.
    fn row_colour(&self, item: &DRAWITEMSTRUCT, hot: u32, usual: u32) -> Option<u32> {
        let look = self.menu_look();
        let is_selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let is_hot = self.panel.search.list.hot() == Some(item.itemID as usize);
        let (strong, faint) = if look.theme().dark { (60, 36) } else { (30, 18) };
        let strength = if !is_selected { 0 } else if self.panel.has_focus() { strong } else { faint };
        let behind = if is_hot { hot } else { usual };
        (is_selected || is_hot).then(|| mix(behind, look.gloss().accent, strength))
    }

    /// A box to tick, in a row that is `height` high. Returns where it is.
    fn lay_tick(&self, canvas: &mut Canvas, height: i32, ticks: Ticks) -> RECT {
        let look = self.menu_look();
        let (size, left) = (look.scale(TICK), look.scale(EDGE + ARROW + 1));
        let top = (height - size) / 2;
        let tick = RECT { left, top, right: left + size, bottom: top + size };
        let (gloss, round) = (look.gloss(), Round::all(look.scale(3)));
        if ticks == Ticks::None {
            canvas.framed(tick, round, look.scale(1).max(1), look.theme().muted, &[look.theme().editor]);
        } else {
            gloss.lay_glass(canvas, tick, round, false, false, look.dpi);
        }
        if ticks == Ticks::Some {
            let (inset, high) = (look.scale(4), look.scale(2));
            let top = (tick.top + tick.bottom - high) / 2;
            let dash = RECT { left: tick.left + inset, right: tick.right - inset, top, bottom: top + high };
            canvas.fill(dash, &[gloss.on_glass]);
        }
        tick
    }

    /// The sign in a box that is ticked.
    fn write_tick(&self, dc: HDC, tick: RECT, ticks: Ticks) {
        if ticks == Ticks::All {
            let look = self.menu_look();
            let format = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
            unsafe { write(dc, icons::CHECK, look.small_icons, tick, look.gloss().on_glass, format) };
        }
    }

    /// A file: a band with its name, its folder and how many matches it has.
    fn draw_file(&self, dc: HDC, mut canvas: Canvas, item: &DRAWITEMSTRUCT, file: &File, ticks: Option<Ticks>) {
        let look = self.menu_look();
        let theme = look.theme();
        let (width, height) = (item.rcItem.right - item.rcItem.left, item.rcItem.bottom - item.rcItem.top);
        // The bands of closed files don't touch.
        let whole = RECT { left: 0, top: 0, right: width, bottom: height - look.scale(1).max(1) };
        let shade = |strength| mix(theme.bar, theme.text, strength);
        let behind = self.row_colour(item, shade(38), shade(20)).unwrap_or(shade(20));
        let band = RECT { left: look.scale(EDGE), right: width - look.scale(EDGE), ..whole };
        canvas.shape(band, Round::all(look.scale(ROUND)), &[behind], 256);

        let arrow = RECT { left: look.scale(EDGE), right: look.scale(EDGE + ARROW), ..whole };
        let tick = ticks.map(|ticks| (self.lay_tick(&mut canvas, whole.bottom, ticks), ticks));
        let left = arrow.right + if tick.is_some() { look.scale(TICK_ROOM) } else { 0 };
        let picture = RECT { left, right: left + look.scale(PICTURE), ..whole };
        let ((name, folder), count) = (self.shown_name(&file.path), file.count.to_string());
        let (left, gap) = (picture.right + look.scale(3), look.scale(GAP));
        let badge = look.text_width(&count) + look.scale(12);
        let room = (width - look.scale(EDGE + 6) - badge - gap - left).max(0);
        let name_width = look.text_width(&name).min(room);
        let rest = room - name_width - gap;
        // Less than this only has dots in it.
        let shows_folder = !folder.is_empty() && rest > look.scale(24);
        let folder_width = if shows_folder { look.text_width(&folder).min(rest) } else { 0 };
        let name_area = RECT { left, right: left + name_width, ..whole };
        let folder_area = RECT { left: name_area.right + gap, right: name_area.right + gap + folder_width, ..whole };
        let left = if shows_folder { folder_area.right } else { name_area.right } + gap;
        let inset = look.scale(4);
        let badge = RECT { left, right: left + badge, top: inset, bottom: whole.bottom - inset };
        canvas.shape(badge, Round::all((badge.bottom - badge.top) / 2), &[mix(behind, theme.text, 30)], 256);
        canvas.show(dc);
        if let Some((tick, ticks)) = tick {
            self.write_tick(dc, tick, ticks);
        }

        let single = DT_VCENTER | DT_SINGLELINE;
        let state = if file.is_open { icons::DOWN } else { icons::RIGHT };
        let icon = file_icon(&file.path);
        // In the toolbar, this one has no colour.
        let kind = if icon == icons::CODE { icons::FILE_CODE } else { icon };
        let colour = icons::colour(kind, theme.dark).filter(|_| look.coloured.get()).unwrap_or(theme.muted);
        unsafe {
            write(dc, state, look.small_icons, arrow, theme.muted, DT_CENTER | single);
            write(dc, icon, look.small_icons, picture, colour, DT_CENTER | single);
            write(dc, &name, look.font(), name_area, theme.text, single | DT_END_ELLIPSIS);
            if shows_folder {
                write(dc, &folder, look.font(), folder_area, theme.muted, single | DT_PATH_ELLIPSIS);
            }
            write(dc, &count, look.font(), badge, theme.muted, DT_CENTER | single);
        }
    }

    /// A line with matches. A dotted line at its left leads up to the file. While something is to be replaced, there is
    /// `is_out`, and the line has what it was and what it will be, unless it is left out.
    fn draw_line(
        &self, dc: HDC, mut canvas: Canvas, item: &DRAWITEMSTRUCT, line: &Line, digits: usize, is_out: Option<bool>,
    ) {
        let (look, font) = (self.menu_look(), self.panel.search.font.get());
        let theme = look.theme();
        let (width, height) = (item.rcItem.right - item.rcItem.left, item.rcItem.bottom - item.rcItem.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let (pixel, space) = (look.scale(1).max(1), look.scale(3));
        let guide = look.scale(EDGE + ARROW / 2);
        // As if it was one line through all rows.
        let from = item.itemID as i64 * height as i64;
        for y in (0..height).filter(|y| (from + *y as i64) % (3 * pixel as i64) < pixel as i64) {
            canvas.tint(guide, y, pixel, 1, theme.muted, 230);
        }
        let chosen = self.row_colour(item, hover_colour(&look), theme.bar);
        let behind = chosen.unwrap_or(theme.bar);
        if chosen.is_some() {
            let area = RECT { left: guide + look.scale(5), right: width - look.scale(EDGE), ..whole };
            canvas.shape(area, Round::all(look.scale(ROUND)), &[behind], 256);
        }
        let (extent, letters) = (|text: &str| text_size(dc, font, text).cx, &line.shown);
        let ticks = is_out.map(|is_out| if is_out { Ticks::None } else { Ticks::All });
        let tick = ticks.map(|ticks| (self.lay_tick(&mut canvas, height, ticks), ticks));
        let left = match tick {
            Some((tick, _)) => tick.right + look.scale(GAP),
            None => guide + look.scale(INDENT),
        };
        let number = RECT { left, right: left + extent(&"9".repeat(digits.max(3))), ..whole };
        let right = width - look.scale(EDGE + 6);
        let text = RECT { left: number.right + look.scale(GAP + 6), right, ..whole };
        let [_, green, red] = theme.changes;
        // The pieces of the text, what is around them, and whether they go.
        let mut pieces: Vec<(&str, i32, u32, bool)> = Vec::new();
        let with = self.panel.replace.with.borrow();
        if is_out == Some(false) {
            let (mut x, mut from) = (text.left, 0);
            for mark in &line.marks {
                if x >= right {
                    break; // There can be hundreds of them.
                }
                let before = &letters[from..mark.start];
                pieces.push((before, x, theme.text, false));
                x += extent(before);
                for (piece, colour, gap) in [(&letters[mark.clone()], red, 4), (with.as_str(), green, 2)] {
                    let end = x + extent(piece);
                    if !piece.is_empty() && x < right {
                        let area = RECT { left: x - pixel, top: space, right: end.min(right), bottom: height - space };
                        canvas.shape(area, Round::all(look.scale(2)), &[mix(behind, colour, 44)], 256);
                        pieces.push((piece, x, colour, colour == red));
                        x = end + look.scale(gap);
                    }
                }
                from = mark.end;
            }
            pieces.push((&letters[from..], x, theme.text, false));
        } else {
            pieces.push((letters, text.left, if is_out.is_some() { theme.muted } else { theme.text }, false));
        }
        for mark in line.marks.iter().filter(|_| is_out.is_none()) {
            let from = text.left + extent(&letters[..mark.start]);
            let to = text.left + extent(&letters[..mark.end]);
            if from < right {
                let (left, right) = (from - pixel, (to + pixel).min(right));
                let area = RECT { left, top: space, right, bottom: height - space };
                let fill = mix(behind, theme.found[0], 50);
                canvas.framed(area, Round::all(look.scale(3)), pixel, theme.found[0], &[fill]);
            }
        }
        canvas.show(dc);
        if let Some((tick, ticks)) = tick {
            self.write_tick(dc, tick, ticks);
        }
        let single = DT_VCENTER | DT_SINGLELINE;
        unsafe {
            write(dc, &(line.number + 1).to_string(), font, number, theme.muted, DT_RIGHT | single);
            for (piece, left, colour, goes) in pieces {
                write(dc, piece, font, RECT { left, ..text }, colour, single);
                if goes {
                    let top = (height - pixel) / 2 + pixel;
                    let through = RECT { left, right: (left + extent(piece)).min(right), top, bottom: top + pixel };
                    let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                    FillRect(dc, &through, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
        }
    }
}

/// What the editor is asked to look for with these options.
pub(super) fn find_flags(has_case: bool, is_word: bool) -> u32 {
    let flag = |on: bool, flag| if on { flag } else { 0 };
    flag(has_case, SCFIND_MATCHCASE) | flag(is_word, SCFIND_WHOLEWORD)
}
