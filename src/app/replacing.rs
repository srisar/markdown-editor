//! Replaces what the search in all files found. Its page has a second row for that, and a line at the bottom that says
//! what was done and takes it back.
use std::collections::HashSet;

use mdcore::folder_search::with_commas;
use mdcore::replace::Undo;
use windows::Win32::UI::Controls::EM_SETSEL;

use super::panel::Page;
use super::searching::{REPLACE_CUE, edit_procedure};
use super::*;
use crate::file_changes::{self, Done, Failed, What};
use crate::picker::{keep_steady, name_window};

const NOT_OPENED: &str = "it can't be opened";

/// Files that weren't changed are named in the line at the bottom, and more of them when the mouse is there.
const NAMED: usize = 3;
const NAMED_IN_TIP: usize = 12;

/// What the line at the bottom says.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Told {
    pub text: String,
    /// Each file that wasn't changed, and why.
    pub more: String,
}

/// A file in which something was replaced.
struct Changed {
    path: PathBuf,
    undo: Undo,
    /// Whether that was in the file itself, and not only in its tab.
    is_saved: bool,
}

pub(super) struct Replace {
    pub edit: HWND,
    /// What is in the box.
    pub with: RefCell<String>,
    is_open: Cell<bool>,
    /// Whether files are being changed.
    is_running: Cell<bool>,
    thread: Cell<Option<std::thread::JoinHandle<()>>>,
    /// Whether that is to take something back.
    is_back: Cell<bool>,
    /// What was done in the tabs, while the files still are being changed.
    in_tabs: RefCell<Done>,
    changed: RefCell<Vec<Changed>>,
    told: RefCell<Option<Told>>,
}

impl Replace {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<Replace> {
        let style = WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let edit = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("EDIT"), None, style, 0, 0, 0, 0, Some(panel), None, Some(instance), None,
            )?
        };
        let _ = unsafe { SetWindowSubclass(edit, Some(edit_procedure), 1, 0) };
        let _ = name_window(edit, REPLACE_CUE);
        keep_steady(edit);
        Ok(Replace {
            edit,
            with: RefCell::default(),
            is_open: Cell::default(),
            is_running: Cell::default(),
            thread: Cell::default(),
            is_back: Cell::default(),
            in_tabs: RefCell::default(),
            changed: RefCell::default(),
            told: RefCell::default(),
        })
    }

    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }

    pub fn told(&self) -> Option<Told> {
        self.told.borrow().clone()
    }

    pub fn can_take_back(&self) -> bool {
        !self.changed.borrow().is_empty() && !self.is_running.get()
    }

    /// Waits until no file is being changed any more.
    pub fn wait(&self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Gives the keyboard to a text box.
pub(super) fn focus_box(edit: HWND, selects_all: bool) {
    unsafe {
        let _ = SetFocus(Some(edit));
        if selects_all {
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }
}

fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{} {}", with_commas(count), if count == 1 { one } else { more })
}

/// What was done. `unsaved` is the number of tabs with text that isn't saved now.
fn tell(is_back: bool, count: (usize, usize), unsaved: usize, failed: &[(String, String)]) -> Told {
    let what = format!("{} in {}", counted(count.0, "match", "matches"), counted(count.1, "file", "files"));
    let mut text = match (is_back, count.1) {
        (true, _) if failed.is_empty() => "Everything is as it was".into(),
        (true, 0) => "Nothing was taken back".into(),
        (true, _) => format!("Took back {what}"),
        (false, 0) => "Nothing was replaced".into(),
        (false, _) => format!("Replaced {what}"),
    };
    if unsaved > 0 {
        text += &format!(". {} open and not saved yet", counted(unsaved, "file is", "files are"));
    }
    match failed {
        [] => {}
        [(name, why)] => text += &format!(". {name} was left as it is: {why}"),
        _ => {
            let names: Vec<_> = failed.iter().take(NAMED).map(|(name, _)| name.as_str()).collect();
            let rest = if failed.len() > NAMED { " and others" } else { "" };
            text += &format!(". {} files were left as they are: {}{rest}", failed.len(), names.join(", "));
        }
    }
    let mut more: Vec<_> = failed.iter().take(NAMED_IN_TIP).map(|(name, why)| format!("{name}: {why}")).collect();
    if failed.len() > NAMED_IN_TIP {
        more.push(format!("and {} more", failed.len() - NAMED_IN_TIP));
    }
    Told { text, more: more.join("\r\n") }
}

impl App {
    // ---- The row

    /// Shows the panel with the row to replace something.
    pub(super) fn ask_what_to_replace(&self) {
        if self.has_folder() && !self.shows_guide() {
            self.panel.replace.is_open.set(true);
        }
        self.search_files();
        if self.is_page_shown(Page::Search) && !Dialog::text_of(self.panel.search.edit).is_empty() {
            focus_box(self.panel.replace.edit, true);
        }
    }

    pub(super) fn switch_replace_row(&self) {
        let replace = &self.panel.replace;
        let is_open = !replace.is_open.get();
        let had_focus = self.panel.has_focus();
        replace.is_open.set(is_open);
        self.arrange();
        if had_focus {
            focus_box(if is_open { replace.edit } else { self.panel.search.edit }, false);
        }
    }

    /// The keyboard goes from one box to the next, and to the list.
    pub(super) fn go_around_panel(&self, from: HWND, forward: bool) {
        let panel = &self.panel;
        let stops = [panel.search.edit, panel.replace.edit, panel.search.list.hwnd];
        let stops = stops.into_iter().filter(|window| unsafe { IsWindowVisible(*window) }.as_bool());
        let stops: Vec<_> = stops.collect();
        let Some(at) = stops.iter().position(|window| *window == from) else { return };
        let step = if forward { 1 } else { stops.len() - 1 };
        let next = stops[(at + step) % stops.len()];
        focus_box(next, next != panel.search.list.hwnd);
    }

    /// From the list, to the box above it.
    pub(super) fn focus_lowest_box(&self) {
        let panel = &self.panel;
        focus_box(if panel.replace.is_open() { panel.replace.edit } else { panel.search.edit }, true);
    }

    pub(super) fn replacement_typed(&self) {
        let replace = &self.panel.replace;
        *replace.with.borrow_mut() = Dialog::text_of(replace.edit);
        self.forget_told();
        self.panel.search.list.redraw();
    }

    /// What the button says, and whether it does something.
    pub(super) fn replace_button(&self) -> (String, bool) {
        let (chosen, all) = self.panel.search.counts();
        match chosen {
            _ if self.panel.replace.is_running.get() => ("One moment…".into(), false),
            0 => ("Replace all".into(), false),
            1 if all == 1 => ("Replace".into(), true),
            _ if chosen == all => (format!("Replace all {}", with_commas(all)), true),
            _ => (format!("Replace {} of {}", with_commas(chosen), with_commas(all)), true),
        }
    }

    // ---- Replacing

    /// Replaces the ticked matches: in tabs without saving that, and in all other files right away.
    pub(super) fn replace_in_files(&self) {
        let (search, replace) = (&self.panel.search, &self.panel.replace);
        if replace.is_running.get() {
            return;
        }
        if Dialog::text_of(search.edit).is_empty() {
            focus_box(search.edit, false);
            return self.notify("Type what to look for first");
        }
        // There may be others now after typing.
        self.follow_text();
        if !search.is_settled() {
            return self.notify("Wait until everything is found, and try again");
        }
        let files = search.chosen_files(replace.with.borrow().clone());
        if files.is_empty() {
            return self.notify("Tick the matches to replace first");
        }
        let files = files.into_iter().map(|(path, chosen)| (path, What::Replace(chosen), false));
        self.change_files(files.collect(), false);
    }

    /// Takes back what was replaced last, in all files.
    pub(super) fn take_back_in_files(&self) {
        let replace = &self.panel.replace;
        if !replace.can_take_back() {
            return;
        }
        let files = replace.changed.take().into_iter();
        self.change_files(files.map(|file| (file.path, What::TakeBack(file.undo), file.is_saved)).collect(), true);
    }

    /// Changes texts in their tabs, and starts to change the files that have none.
    fn change_files(&self, files: Vec<(PathBuf, What, bool)>, is_back: bool) {
        let replace = &self.panel.replace;
        replace.is_running.set(true);
        replace.is_back.set(is_back);
        self.set_told(None);
        let (mut in_tabs, mut on_disk) = (Done::default(), Vec::new());
        let (focus, mut own) = (unsafe { GetFocus() }, self.current_tab());
        let names = self.names_in_tabs();
        for (path, what, is_saved) in files {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            // To compare each file with each tab takes long if there are many.
            let tab = if names.contains(&name) { self.tab_of(&path) } else { None };
            match tab {
                Some(tab) => in_tabs.add(self.change_in_tab(path, tab, what, is_saved, &mut own)),
                None => on_disk.push((path, what)),
            }
        }
        self.go_to_tab(own);
        if self.panel.is_part(focus) {
            let _ = unsafe { SetFocus(Some(focus)) };
        }
        replace.in_tabs.replace(in_tabs);
        if on_disk.is_empty() {
            return self.files_were_changed(Done::default());
        }
        self.panel.redraw_top();
        let paths: Vec<_> = on_disk.iter().map(|(path, _)| path.clone()).collect();
        match file_changes::start(self.hwnd, WM_REPLACED, on_disk) {
            Ok(thread) => replace.thread.set(Some(thread)),
            Err(error) => {
                let failed = |path| Failed { path, why: error.to_string(), undo: None };
                let failed = paths.into_iter().map(failed).collect();
                self.files_were_changed(Done { failed, ..Default::default() });
            }
        }
    }

    /// The names of the files in tabs, in small letters, also as Windows has them.
    fn names_in_tabs(&self) -> HashSet<String> {
        let paths = (0..self.tab_count()).filter_map(|tab| self.path_of(tab));
        let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
        let names = paths.flat_map(|path| {
            let real = (!files::is_far(&path)).then(|| std::fs::canonicalize(&path).ok()).flatten();
            [name(&path), real.and_then(|real| name(&real))]
        });
        names.flatten().collect()
    }

    /// Changes the text of a tab. `own` is the tab to go back to, which moves if this one is gone.
    fn change_in_tab(&self, path: PathBuf, tab: usize, what: What, is_saved: bool, own: &mut usize) -> Done {
        let count = self.tab_count();
        if !self.go_to_tab(tab) {
            if self.tab_count() < count && tab < *own {
                *own -= 1;
            }
            return what.failed(path, NOT_OPENED.into());
        }
        if !self.modified() {
            // The search read the file, and this could be what it had before.
            self.check_file();
        }
        self.leave_preview();
        let was_modified = self.modified();
        let len = self.sci.len();
        // Damaged text has other places.
        let edit = |text: &str| if text.len() == len { what.edit(text) } else { Err(file_changes::IS_OTHER) };
        let edit = match self.sci.with_text(edit) {
            Ok(edit) => edit,
            Err(why) => return what.failed(path, why.into()),
        };
        if !edit.edits.is_empty() && !self.undo_all_of(&what) {
            self.sci.send(SCI_BEGINUNDOACTION, 0, 0);
            // From the end, so that the places before stay as they are.
            for (place, with) in edit.edits.iter().rev() {
                self.sci.replace(place.clone(), with);
            }
            self.sci.send(SCI_ENDUNDOACTION, 0, 0);
            if is_saved && !was_modified && files::stamp(&path) == self.stamp.get() {
                // The file itself was changed, so it also gets this back.
                self.write(&path);
            }
        }
        Done { unsaved: self.modified() as usize, ..Done::one(path, edit) }
    }

    /// Takes it back as Ctrl+Z does, after which a text that was saved is so again. Only if that does exactly this.
    fn undo_all_of(&self, what: &What) -> bool {
        let What::TakeBack(undo) = what else { return false };
        if self.sci.send(SCI_CANUNDO, 0, 0) == 0 {
            return false;
        }
        self.sci.send(SCI_UNDO, 0, 0);
        let is_done = self.sci.with_text(|text| undo.state(text)) == mdcore::replace::State::Before;
        if !is_done {
            self.sci.send(SCI_REDO, 0, 0);
        }
        is_done
    }

    /// All files are done: says so, and looks for the same again.
    pub(super) fn files_were_changed(&self, done: Done) {
        let replace = &self.panel.replace;
        replace.wait();
        replace.is_running.set(false);
        let (mut all, is_back) = (replace.in_tabs.take(), replace.is_back.get());
        let mut changed: Vec<_> =
            all.changed.drain(..).map(|(path, undo)| Changed { path, undo, is_saved: false }).collect();
        all.add(done);
        changed.extend(all.changed.into_iter().map(|(path, undo)| Changed { path, undo, is_saved: true }));
        let mut failed = Vec::new();
        for Failed { path, why, undo } in all.failed {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            failed.push((name, why));
            changed.extend(undo.map(|undo| Changed { path, undo, is_saved: true }));
        }
        // If nothing was replaced, the last time before can still be taken back.
        if is_back || !changed.is_empty() {
            replace.changed.replace(changed);
        }
        let told = tell(is_back, all.count, all.unsaved, &failed);
        let is_seen = self.is_page_shown(Page::Search);
        self.notify(if is_seen { "" } else { &told.text });
        self.set_told(Some(told));
        if is_seen {
            self.run_search();
        }
    }

    /// Changes the line at the bottom, which comes and goes.
    pub(super) fn set_told(&self, told: Option<Told>) {
        let is_there = told.is_some();
        let was_there = self.panel.replace.told.replace(told).is_some();
        if is_there != was_there && self.panel_height() > 0 {
            self.arrange();
        }
        self.panel.redraw_top();
    }

    /// Somebody goes on with something else. What can be taken back stays there.
    pub(super) fn forget_told(&self) {
        let replace = &self.panel.replace;
        if replace.told().is_some() && !replace.can_take_back() {
            self.set_told(None);
        }
    }

    /// Another folder is open now, or none.
    pub(super) fn forget_replaced(&self) {
        self.panel.replace.changed.take();
        self.set_told(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_was_done_and_what_was_not() {
        let failed = |count: usize| -> Vec<(String, String)> {
            (0..count).map(|n| (format!("{n}.txt"), "it is new".into())).collect()
        };
        let text = |is_back, count, unsaved, files| tell(is_back, count, unsaved, &failed(files)).text;
        assert_eq!(text(false, (1, 1), 0, 0), "Replaced 1 match in 1 file");
        assert_eq!(text(false, (1234, 4), 1, 0), "Replaced 1,234 matches in 4 files. 1 file is open and not saved yet");
        assert_eq!(
            text(false, (5, 2), 2, 1),
            "Replaced 5 matches in 2 files. 2 files are open and not saved yet. 0.txt was left as it is: it is new"
        );
        assert_eq!(text(false, (0, 0), 0, 2), "Nothing was replaced. 2 files were left as they are: 0.txt, 1.txt");
        assert_eq!(text(true, (5, 2), 0, 0), "Everything is as it was");
        assert_eq!(
            text(true, (5, 2), 0, 5),
            "Took back 5 matches in 2 files. 5 files were left as they are: 0.txt, 1.txt, 2.txt and others"
        );
        assert_eq!(text(true, (0, 0), 0, 1), "Nothing was taken back. 0.txt was left as it is: it is new");
        let more = tell(true, (5, 2), 0, &failed(14)).more;
        assert_eq!((more.lines().count(), more.lines().last()), (13, Some("and 2 more")));
    }
}
