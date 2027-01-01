//! Several documents in one window. `App` has the state of the one in use. That of the others waits in their tabs.
use std::ffi::CString;
use std::time::{Duration, Instant};

use mdcore::explorer::{closes_with, moved};
use mdcore::settings::Spot;
use mdcore::tabs;
use mdcore::unsaved::{Head, in_order};

use super::completing::letters_of;
use super::*;
use crate::tab_words::{self, Job, Place, Words};
use crate::unsaved::{self, Answer};
use crate::viewer::Shown as Preview;

/// How long the words of other tabs are waited for at most, the first time that they are needed: when somebody writes,
/// and when somebody asks for them. Mostly they are there much sooner.
const WAIT: [Duration; 2] = [Duration::from_millis(15), Duration::from_millis(150)];

pub(super) struct Tab {
    text: Text,
    state: State,
    /// Its words, for suggestions in others. They are only collected when they are needed.
    words: Option<Words>,
}

enum State {
    /// The tab in use. `App` has the rest.
    InUse,
    Away(Box<Away>),
    /// A file from last time that wasn't looked at yet, and so wasn't read.
    Unread(PathBuf, Spot),
    /// A text that wasn't saved last time and wasn't looked at yet, with the file that has it.
    Kept(Box<Head>, PathBuf),
}

/// A document while another one is in use.
struct Away {
    path: Option<PathBuf>,
    encoding: Encoding,
    saved_encoding: Encoding,
    is_converted: bool,
    stamp: Option<Stamp>,
    is_kept: bool,
    kept: Option<PathBuf>,
    is_modified: bool,
    is_empty: bool,
    /// What isn't saved, for the search in all files. That can't ask the editor for the text of another tab.
    unsaved: Option<Arc<str>>,
    kind: Kind,
    /// Which can differ from what is shown: code has no preview.
    view: View,
    selected: CString,
    top: (usize, isize),
    spot: Spot,
    across: isize,
    folded: Vec<usize>,
    preview: Preview,
    /// The name before, if it got another one meanwhile, and could be of another kind now.
    name_before: Option<PathBuf>,
    /// What the preview was parsed with, if it is that of the current text.
    parsed: Option<Option<Syntax>>,
    in_preview: bool,
}

impl Tab {
    pub fn new(text: Text) -> Tab {
        Tab { text, state: State::InUse, words: None }
    }
}

impl App {
    // ---- Opening

    /// Shows a file in a new tab, or in the one that has it.
    pub(super) fn open_file(&self, path: &Path) {
        // A slash at the end would make a folder look like a file that doesn't exist yet. A link can have `..` in it.
        let path = &mdcore::explorer::straight(path);
        if path.is_dir() {
            // One that is open already stays as it is.
            if self.is_open_folder(path) {
                self.show_explorer(true);
            } else {
                self.open_folder(path);
            }
            return;
        }
        let is_shown = match self.tab_of(path) {
            Some(tab) if self.go_to_tab(tab) => true,
            // It can't be read.
            Some(_) if self.tab_of(path).is_some() => return,
            _ => false,
        };
        if !is_shown {
            let Some((content, encoding)) = self.read(path) else { return };
            if !self.is_untouched() {
                self.add_tab();
            }
            self.show_text(&content, encoding, Some(path));
        }
        self.settings.borrow_mut().add_recent(&path.to_string_lossy());
        if self.find.focused().is_none() {
            self.focus_document();
        }
    }

    pub(super) fn open_waiting_later(&self) {
        if !self.waiting.borrow().is_empty() {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_OPEN_FILES, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Opens the files that other programs handed over, but not while a dialog or a menu is about the document in use.
    pub(super) fn open_waiting(&self) {
        if !self.is_busy() {
            for file in self.waiting.take() {
                self.open_file(&file);
            }
        }
    }

    /// Whether there is a dialog or a menu.
    pub(super) fn is_busy(&self) -> bool {
        let mut state = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut state) };
        self.is_asking() || state.flags.contains(GUI_INMENUMODE)
    }

    /// Whether all of these files and folders are open here.
    pub(super) fn has_all(&self, paths: &[PathBuf]) -> bool {
        let is_waiting = |path| self.waiting.borrow().contains(path);
        let tabs = self.paths();
        // Another program waits for the answer.
        let has_tab = |path| files::position(&tabs, path, false).is_some();
        paths.iter().all(|path| is_waiting(path) || self.is_open_folder(path) || has_tab(path))
    }

    /// Whether there is nothing in this window, and nothing on its way.
    pub(super) fn is_empty_window(&self) -> bool {
        let has_one_tab = self.tabs.borrow().len() == 1;
        !self.has_folder() && has_one_tab && self.is_untouched() && self.waiting.borrow().is_empty()
    }

    /// Whether the document can give way to another. The guide does, too.
    pub(super) fn is_untouched(&self) -> bool {
        let is_empty = self.path.borrow().is_none() && !self.modified() && self.sci.len() == 0;
        self.shows_guide() || is_empty && self.sci.send(SCI_CANUNDO, 0, 0) == 0
    }

    /// The tab that has a file.
    pub(super) fn tab_of(&self, path: &Path) -> Option<usize> {
        files::position(&self.paths(), path, true)
    }

    /// Starts a document beside the one in use. `show_text` has to come next.
    pub(super) fn add_tab(&self) {
        if self.shows_guide() {
            return;
        }
        self.put_away();
        let tab = self.tab.get() + 1;
        self.tabs.borrow_mut().insert(tab, Tab::new(self.sci.new_text()));
        self.tab.set(tab);
        self.show_new();
        self.tabs_changed();
    }

    /// Shows the text of the tab in use, which was never shown before.
    fn show_new(&self) {
        self.sci.show(&self.tabs.borrow()[self.tab.get()].text);
        *self.path.borrow_mut() = None;
        self.words.set(0);
        // It has no colours yet, not even for the kind that was there before.
        self.sci.set_kind(self.kind(), self.theme.get());
        self.sci.send(SCI_SETTABWIDTH, self.settings.borrow().indent as usize, 0);
        // What was found is in the other one.
        self.look_up();
    }

    /// The icon on a tab, for the kind of document.
    pub(super) fn tab_icon(&self, tab: usize) -> &'static str {
        match &self.tabs.borrow()[tab].state {
            State::InUse => icons::of_kind(self.kind()),
            State::Away(away) => icons::of_kind(away.kind),
            State::Unread(path, _) => explorer::file_icon(path),
            State::Kept(head, _) => icons::of_kind(head.kind),
        }
    }

    /// The names on the tabs.
    pub(super) fn tab_names(&self) -> Vec<String> {
        let paths = self.paths();
        let paths: Vec<_> = paths.iter().map(|path| path.as_ref().map(|path| path.to_string_lossy())).collect();
        tabs::names(&paths.iter().map(Option::as_deref).collect::<Vec<_>>())
    }

    pub(super) fn tab_count(&self) -> usize {
        self.tabs.borrow().len()
    }

    pub(super) fn current_tab(&self) -> usize {
        self.tab.get()
    }

    fn paths(&self) -> Vec<Option<PathBuf>> {
        (0..self.tabs.borrow().len()).map(|tab| self.path_of(tab)).collect()
    }

    pub(super) fn path_of(&self, tab: usize) -> Option<PathBuf> {
        match &self.tabs.borrow()[tab].state {
            State::InUse => self.path.borrow().clone(),
            State::Away(away) => away.path.clone(),
            State::Unread(path, _) => Some(path.clone()),
            State::Kept(head, _) => head.path.as_ref().map(PathBuf::from),
        }
    }

    pub(super) fn move_tab(&self, from: usize, to: usize) {
        let mut tabs = self.tabs.borrow_mut();
        let tab = tabs.remove(from);
        tabs.insert(to, tab);
        self.tab.set(tabs::after_moving(self.tab.get(), from, to));
    }

    // ---- From one to another

    pub(super) fn go_to_neighbour(&self, forward: bool) {
        let (mut tab, count) = (self.tab.get(), self.tabs.borrow().len());
        for _ in 0..count {
            tab = tabs::neighbour(tab, count, forward);
            // One that can't be shown now isn't in the way of those behind it.
            if self.go_to_tab(tab) || self.tabs.borrow().len() < count {
                return;
            }
        }
    }

    /// Returns false if that isn't possible: a file from last time may be gone.
    pub(super) fn go_to_tab(&self, tab: usize) -> bool {
        let tabs = self.tabs.borrow();
        let unread = match &tabs[tab].state {
            State::InUse => return true,
            State::Away(_) => None,
            State::Unread(path, spot) => Some((path.clone(), *spot)),
            State::Kept(head, file) => {
                let (head, file) = (head.clone(), file.clone());
                drop(tabs);
                return self.go_to_kept(tab, &head, &file);
            }
        };
        drop(tabs);
        let Some((path, spot)) = unread else {
            self.put_away();
            self.tab.set(tab);
            self.take_out();
            return true;
        };
        // This is also done before the window is there for the first time.
        let is_there = files::soon(&path, Path::exists);
        if !is_there && files::soon(&path, files::is_gone) {
            self.drop_tab(tab);
            self.notify(&format!("{} isn't there any more", path.display()));
            return false;
        }
        if !is_there {
            self.notify(&format!("{} can't be reached now", path.display()));
            return false;
        }
        let Some((content, encoding)) = self.read(&path) else { return false };
        self.put_away();
        self.tab.set(tab);
        self.tabs.borrow_mut()[tab].state = State::InUse;
        self.show_new();
        self.show_text(&content, encoding, Some(&path));
        self.show_spot(spot);
        self.tabs_changed();
        if self.find.focused().is_none() {
            self.focus_document();
        }
        true
    }

    /// Keeps the state of the document in its tab.
    fn put_away(&self) {
        self.tab_bar.end_drag();
        self.wanted_top.set(None);
        self.leave_words();
        self.hide_bulb();
        self.leave_changes();
        let in_preview = self.in_preview();
        self.leave_preview();
        self.leave_searched_text();
        let is_parsed = !self.parsing.get() && !self.stale.get();
        let away = Away {
            path: self.path.take(),
            encoding: self.encoding.get(),
            saved_encoding: self.saved_encoding.get(),
            is_converted: self.is_converted.get(),
            stamp: self.stamp.get(),
            is_kept: self.is_kept.get(),
            kept: self.kept.take(),
            is_modified: self.modified(),
            is_empty: self.sci.len() == 0,
            unsaved: self.unsaved_text(),
            kind: self.kind(),
            view: self.settings.borrow().view,
            selected: self.sci.selected(),
            top: self.top_line(),
            spot: self.spot(),
            across: self.sci.send(SCI_GETXOFFSET, 0, 0),
            folded: self.sci.folded(),
            preview: self.viewer.put_away(),
            name_before: None,
            parsed: is_parsed.then(|| self.syntax()),
            in_preview,
        };
        let tab = &mut self.tabs.borrow_mut()[self.tab.get()];
        tab.state = State::Away(Box::new(away));
        // They can be others now.
        tab.words = None;
        // What is still being parsed belongs to this document.
        self.number.set(self.number.get() + 1);
        self.parsing.set(false);
        self.stale.set(false);
        self.viewer_leads.set(false);
    }

    /// Shows the document that `tab` leads to.
    fn take_out(&self) {
        let away = {
            let mut tabs = self.tabs.borrow_mut();
            let tab = &mut tabs[self.tab.get()];
            self.sci.show(&tab.text);
            std::mem::replace(&mut tab.state, State::InUse)
        };
        let State::Away(away) = away else { return };
        *self.path.borrow_mut() = away.path;
        self.encoding.set(away.encoding);
        self.saved_encoding.set(away.saved_encoding);
        self.is_converted.set(away.is_converted);
        self.stamp.set(away.stamp);
        self.is_kept.set(away.is_kept);
        self.kept.replace(away.kept);
        self.settings.borrow_mut().view = away.view;
        self.sci.look_like(away.kind, self.theme.get());
        // The settings may be others by now.
        self.sci.send(SCI_SETTABWIDTH, self.settings.borrow().indent as usize, 0);
        self.set_indent(away.kind);
        self.words.set(away.preview.doc.words);
        self.viewer.show(away.preview);
        if self.view() == View::Preview && self.find.is_open() {
            self.hide_find();
        }
        self.size_margins();
        // The preview may come or go.
        self.update_status();
        self.arrange();
        self.sci.fold_again(&away.folded);
        self.sci.select_again(&away.selected);
        self.sci.send(SCI_SETXOFFSET, away.across as usize, 0);
        self.sci.send(SCI_SCROLLVERTICAL, away.top.0, away.top.1);
        // The preview is where it was.
        self.followed_to.set(self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0));
        self.look_up();
        self.show_brackets();
        self.map_changed();
        self.return_to_changes();
        self.update_title();
        self.update_status();
        self.show_tab();
        if away.parsed != Some(self.syntax()) {
            self.text_changed();
        }
        if away.in_preview {
            self.go_to_selection();
        }
        if away.name_before.is_some() {
            let path = self.path.borrow().clone().unwrap_or_default();
            self.follow_name(away.name_before.as_deref(), &path);
        }
        if self.find.focused().is_none() {
            self.focus_document();
        }
        unsafe {
            // It can have been changed by another program.
            let _ = PostMessageW(Some(self.hwnd), WM_CHECK_FILE, WPARAM(0), LPARAM(0));
        }
    }

    /// A file, or the folder of some, has another name now. The tabs keep all they have.
    pub(super) fn rename_tabs(&self, from: &Path, to: &Path) {
        {
            let settings = &mut *self.settings.borrow_mut();
            for path in settings.recent.iter_mut().chain(&mut settings.recent_folders) {
                if let Some(now) = moved(Path::new(path), from, to) {
                    *path = now.to_string_lossy().into_owned();
                }
            }
            settings.remove_doubles();
        }
        let count = self.tabs.borrow().len();
        for tab in 0..count {
            let Some(now) = self.path_of(tab).and_then(|path| moved(&path, from, to)) else { continue };
            let folder = now.parent().map(Path::to_path_buf);
            match &mut self.tabs.borrow_mut()[tab].state {
                State::InUse => {}
                State::Away(away) => {
                    away.preview.set_base(folder);
                    let before = away.path.replace(now);
                    away.name_before = away.name_before.take().or(before);
                    continue;
                }
                State::Unread(path, _) => {
                    *path = now;
                    continue;
                }
                State::Kept(head, _) => {
                    head.path = Some(now.to_string_lossy().into_owned());
                    continue;
                }
            }
            let before = self.path.replace(Some(now.clone()));
            self.viewer.set_base(folder);
            self.follow_name(before.as_deref(), &now);
        }
        self.update_title();
        self.show_tab();
        self.update_status();
    }

    // ---- Closing

    /// The files below a path that are in tabs and on the drive, and whether each has changes that aren't saved. A tab
    /// whose file is gone already may have the only copy of its text.
    pub(super) fn files_in_tabs(&self, path: &Path) -> Vec<(PathBuf, bool)> {
        let count = self.tabs.borrow().len();
        let files = (0..count).filter_map(|tab| Some((self.path_of(tab)?, self.is_tab_modified(tab))));
        files.filter(|(file, _)| moved(file, path, path).is_some() && !files::is_gone(file)).collect()
    }

    /// Whether a tab has the text of a file below a path that is gone.
    pub(super) fn has_lost_files(&self, path: &Path) -> bool {
        let mut files = (0..self.tabs.borrow().len()).filter_map(|tab| self.path_of(tab));
        files.any(|file| moved(&file, path, path).is_some() && files::is_gone(&file))
    }

    /// Closes the tabs of those files that are gone now, and that weren't changed meanwhile. Doesn't ask.
    pub(super) fn close_deleted(&self, before: &[(PathBuf, bool)]) {
        let is_deleted = |tab: usize| {
            let path = self.path_of(tab);
            let known = before.iter().find(|(file, _)| Some(file) == path.as_ref());
            known.is_some_and(|(file, was_modified)| {
                (*was_modified || !self.is_tab_modified(tab)) && files::is_gone(file)
            })
        };
        // As in `remove_tabs`.
        let (own, count) = (self.tab.get(), self.tabs.borrow().len());
        for tab in (0..count).rev().filter(|tab| *tab != own) {
            if is_deleted(tab) {
                self.drop_tab(tab);
            }
        }
        if is_deleted(self.tab.get()) {
            self.remove_tab(self.tab.get());
        }
    }

    /// Closes all tabs, or all but one.
    pub(super) fn close_tabs(&self, keep: Option<usize>) {
        let others: Vec<_> = (0..self.tabs.borrow().len()).filter(|tab| Some(*tab) != keep).collect();
        if self.may_discard_tabs(&others) {
            self.remove_tabs(keep);
        }
    }

    /// Offers to save what isn't saved in the files that close with a folder, when `next` is opened instead. Returns
    /// false if the user wants to stay.
    pub(super) fn may_close_files_of(&self, folder: &Path, next: Option<&Path>) -> bool {
        let (front, count) = (self.tab.get(), self.tabs.borrow().len());
        let tabs: Vec<_> = (0..count).filter(|tab| self.closes_with(*tab, folder, next)).collect();
        let may = self.may_discard_tabs(&tabs);
        if !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            // Windows was shut down during a question.
            return false;
        }
        // The questions were about others. A tab is gone if its text from last time is.
        if self.tabs.borrow().len() == count {
            self.go_to_tab(front);
        }
        may
    }

    /// Closes these files without asking. All others stay, and the one in front too if it is one of them.
    pub(super) fn close_files_of(&self, folder: &Path, next: Option<&Path>) {
        let closes = |tab: usize| self.closes_with(tab, folder, next);
        let (own, count) = (self.tab.get(), self.tabs.borrow().len());
        if closes(own) {
            // To the nearest one that stays, or else each that closes could be shown before it does.
            let mut near: Vec<_> = (0..count).filter(|tab| !closes(*tab)).collect();
            near.sort_by_key(|tab| (tab.abs_diff(own), *tab < own));
            // If one is gone, the places of the others are different ones.
            let _ = near.into_iter().find(|tab| self.go_to_tab(*tab) || self.tabs.borrow().len() != count);
        }
        let count = self.tabs.borrow().len();
        for tab in (0..count).rev() {
            if tab != self.tab.get() && closes(tab) {
                self.drop_tab(tab);
            }
        }
        if closes(self.tab.get()) {
            self.remove_tab(self.tab.get());
        }
    }

    fn closes_with(&self, tab: usize, folder: &Path, next: Option<&Path>) -> bool {
        self.path_of(tab).is_some_and(|path| closes_with(&path, folder, next))
    }

    /// The same without asking. What isn't saved is lost.
    pub(super) fn remove_tabs(&self, keep: Option<usize>) {
        let (own, count) = (self.tab.get(), self.tabs.borrow().len());
        // From the end, so that the others keep their places. The one in use is last, so that no other is shown.
        for tab in (0..count).rev().filter(|tab| *tab != own && Some(*tab) != keep) {
            self.drop_tab(tab);
        }
        if Some(own) != keep {
            self.remove_tab(self.tab.get());
        }
    }

    /// Closes a tab, unless the user wants to keep what isn't saved. After the last one there is the start page, or an
    /// empty document without the explorer.
    pub(super) fn close_tab(&self, tab: usize) {
        if self.may_discard_tabs(&[tab]) {
            self.remove_tab(tab);
        }
    }

    fn remove_tab(&self, tab: usize) {
        let scroll = self.tab_bar.scroll();
        if tab != self.tab.get() {
            self.drop_tab(tab);
        } else if let Some(tab) = self.leave_tab() {
            // The one that follows takes its place, and so the row needn't move for it.
            self.tab_bar.scroll_to(scroll);
            self.drop_tab(tab);
            self.show_tab();
        } else {
            self.show_text("", Encoding::Utf8, None);
            self.set_no_file(true);
            self.focus_document();
        }
    }

    /// Goes to the tab that follows when the one in use is closed, and returns where that one is. There may be no other
    /// that can be shown.
    fn leave_tab(&self) -> Option<usize> {
        loop {
            let (own, count) = (self.tab.get(), self.tabs.borrow().len());
            let next = tabs::after_closing(own, own, count)?;
            // That was counted without the closed one.
            let next = if next >= own { next + 1 } else { next };
            if self.go_to_tab(next) {
                return Some(own);
            }
            if self.tabs.borrow().len() == count {
                // It isn't gone, but can't be read now. One that was read before can always be shown.
                let is_read = |tab: &usize| matches!(self.tabs.borrow()[*tab].state, State::Away(_));
                let near = (0..count).filter(is_read).min_by_key(|tab| tab.abs_diff(own));
                if near.is_some_and(|tab| self.go_to_tab(tab)) {
                    return Some(own);
                }
                // From the end, because those that are gone are taken away.
                return (0..count).rev().filter(|tab| *tab != next).find_map(|tab| {
                    let own = self.tab.get();
                    (tab != own && self.go_to_tab(tab)).then_some(own)
                });
            }
        }
    }

    /// Takes away a tab that isn't in use.
    fn drop_tab(&self, tab: usize) {
        let mut tabs = self.tabs.borrow_mut();
        let next = tabs::after_closing(self.tab.get(), tab, tabs.len());
        let Tab { text, state, .. } = tabs.remove(tab);
        self.sci.release(text);
        let kept = match state {
            State::Kept(_, file) => Some(file),
            State::Away(away) => away.kept,
            State::InUse | State::Unread(..) => None,
        };
        if let Some(file) = kept {
            let _ = std::fs::remove_file(file);
        }
        self.tab.set(next.unwrap_or(0));
        drop(tabs);
        self.tab_bar.end_drag();
        self.tab_closed();
        if self.is_blank() {
            // The one that is left is only there because there always has to be one.
            self.follow_start_page();
            self.focus_document();
        }
    }

    pub(super) fn is_tab_modified(&self, tab: usize) -> bool {
        match &self.tabs.borrow()[tab].state {
            State::InUse => self.modified(),
            State::Away(away) => away.is_modified,
            State::Unread(..) => false,
            State::Kept(..) => true,
        }
    }

    pub(super) fn unsaved_paths(&self) -> Vec<PathBuf> {
        let count = self.tabs.borrow().len();
        (0..count).filter(|&tab| self.is_tab_modified(tab)).filter_map(|tab| self.path_of(tab)).collect()
    }

    /// Which of these tabs have the only copy of their text, because another program deleted the file or gave it
    /// another name.
    fn lost_tabs(&self, tabs: &[usize]) -> Vec<bool> {
        let path = |tab: &usize| match &self.tabs.borrow()[*tab].state {
            State::InUse if self.sci.len() > 0 && self.stamp.get().is_some() => self.path.borrow().clone(),
            State::Away(away) if !away.is_empty && away.stamp.is_some() => away.path.clone(),
            _ => None,
        };
        files::ask_all(tabs.iter().map(path).collect(), files::is_gone)
    }

    /// Whether something would be lost if all tabs were closed.
    pub(super) fn is_any_unsaved(&self) -> bool {
        let all: Vec<_> = (0..self.tabs.borrow().len()).collect();
        let is_unsaved = |tab: &usize| self.is_tab_modified(*tab) || self.was_lost(*tab);
        all.iter().any(is_unsaved) || self.lost_tabs(&all).contains(&true)
    }

    /// Whether it was seen that the file isn't there any more. It can be back by now.
    fn was_lost(&self, tab: usize) -> bool {
        let stamp = match &self.tabs.borrow()[tab].state {
            State::InUse => self.stamp.get(),
            State::Away(away) => away.stamp,
            State::Unread(..) => None,
            State::Kept(head, _) => head.stamp,
        };
        stamp == Some(files::LOST)
    }

    /// Offers to save what isn't saved in any tab. Returns false if the user wants to stay.
    pub(super) fn may_discard_all(&self) -> bool {
        let all: Vec<_> = (0..self.tabs.borrow().len()).collect();
        self.may_discard_tabs(&all)
    }

    /// The same for some of the tabs. Asks only once.
    fn may_discard_tabs(&self, tabs: &[usize]) -> bool {
        let (front, mut paths) = (self.tab.get(), self.paths());
        let was_lost: Vec<_> = tabs.iter().copied().filter(|tab| self.was_lost(*tab)).collect();
        let lost_paths = was_lost.iter().map(|tab| paths[*tab].take()).collect();
        let are_back = files::ask_all(lost_paths, |path| files::stamp(path).is_some());
        for (tab, _) in was_lost.iter().zip(are_back).filter(|(_, is_back)| *is_back) {
            // Another file can have taken the place of the text, which it asks about.
            self.go_to_tab(*tab);
            if self.tabs.borrow().len() != paths.len() {
                // Its text from last time is gone, and the places of the others are different ones now.
                return false;
            }
            self.check_file();
        }
        self.go_to_tab(front);
        let states = tabs.iter().zip(self.lost_tabs(tabs));
        // If the whole drive is away by now, the text here is still the only one.
        let states = states.map(|(tab, is_lost)| (*tab, is_lost || self.was_lost(*tab)));
        let unsaved = states.filter(|(tab, is_lost)| *is_lost || self.is_tab_modified(*tab));
        let unsaved: Vec<_> = unsaved.collect();
        match unsaved[..] {
            [] => return true,
            [(tab, is_lost)] => {
                // If it can't be shown, it can't be saved either, and the question would be about another one.
                return self.go_to_tab(tab) && self.may_discard(is_lost);
            }
            _ => {}
        }
        let mut names = self.tab_names();
        let name = |(tab, is_lost): &(usize, bool)| {
            let name = std::mem::take(&mut names[*tab]);
            if *is_lost { format!("{name} (file deleted)") } else { name }
        };
        let names: Vec<_> = unsaved.iter().map(name).collect();
        match unsaved::ask(self.hwnd, self.menu_look(), &names) {
            Ok(Answer::Save) => unsaved.iter().all(|(tab, _)| self.go_to_tab(*tab) && self.save()),
            Ok(Answer::Discard) => true,
            // If it can't even be asked, nothing gets lost.
            Ok(Answer::Cancel) | Err(_) => false,
        }
    }

    // ---- The files from last time

    /// Where the caret is, and what is at the top.
    fn spot(&self) -> Spot {
        let caret = self.sci_caret().1;
        let line = self.sci.line_at(caret);
        let is_hidden = self.view() == View::Preview;
        let top = if is_hidden { self.sci.line_at(self.viewer.first_shown()) } else { self.top_line().0 };
        Spot { line, column: caret - self.sci.line_range(line).start, top }
    }

    /// Goes back to where somebody was. The file can have fewer lines by now.
    fn show_spot(&self, spot: Spot) {
        let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
        let line = self.sci.line_range(spot.line.min(last));
        let mut at = line.end.min(line.start + spot.column);
        if at > line.start {
            // Not within a letter.
            let before = self.sci.send(SCI_POSITIONBEFORE, at, 0) as usize;
            at = self.sci.send(SCI_POSITIONAFTER, before, 0) as usize;
        }
        self.sci.select(at..at);
        let top = spot.top.min(last);
        self.sci.send(SCI_SCROLLVERTICAL, top, 0);
        if self.view() == View::Preview && top > 0 {
            self.wanted_top.set(Some(self.sci.line_range(top).start));
        }
    }

    /// Where the documents are that `open_files` gives.
    pub(super) fn open_spots(&self) -> Vec<Spot> {
        let tabs = self.tabs.borrow();
        let spot = |(tab, path): (&Tab, Option<PathBuf>)| {
            path.map(|_| match &tab.state {
                State::InUse => self.spot(),
                State::Away(away) => away.spot,
                State::Unread(_, spot) => *spot,
                State::Kept(head, _) => head.spot,
            })
        };
        tabs.iter().zip(self.paths()).filter_map(spot).collect()
    }

    /// The files that are open, and which of them is in front.
    pub(super) fn open_files(&self) -> (Vec<String>, usize) {
        let paths = self.paths();
        // A document without a name isn't kept. Then the file before it is in front.
        let front = paths[..=self.tab.get()].iter().flatten().count().saturating_sub(1);
        (paths.iter().flatten().map(|path| path.to_string_lossy().into_owned()).collect(), front)
    }

    /// Makes tabs for the files from last time, if that is wanted, and for the texts that weren't saved, after the one
    /// that is there. Reads only the file that was in front, or none if other files are to be shown.
    pub(super) fn reopen(&self, with_files: bool, shows_front: bool) {
        let (files, front, spots) = {
            let settings = self.settings.borrow();
            let files = if with_files { settings.open.clone() } else { Vec::new() };
            (files, settings.front, settings.spots.clone())
        };
        let (heads, texts): (Vec<Head>, Vec<PathBuf>) = self.kept_texts().into_iter().unzip();
        if files.is_empty() && heads.is_empty() {
            return;
        }
        let has_path = |head: &Head| head.path.is_some();
        self.had_files.set(self.had_files.get() || !files.is_empty() || heads.iter().any(has_path));
        let (order, front) = in_order(&files, front, &heads);
        let new = |which: std::result::Result<usize, usize>| {
            let state = match which {
                Ok(file) => State::Unread(PathBuf::from(&files[file]), spots.get(file).copied().unwrap_or_default()),
                Err(text) => State::Kept(Box::new(heads[text].clone()), texts[text].clone()),
            };
            Tab { text: self.sci.new_text(), state, words: None }
        };
        self.tabs.borrow_mut().extend(order.into_iter().map(new));
        self.tabs_changed();
        while shows_front && self.tab.get() == 0 && self.tabs.borrow().len() > 1 {
            let count = self.tabs.borrow().len();
            if !self.go_to_tab((front + 1).min(count - 1)) && self.tabs.borrow().len() == count {
                // It can't be read now. The others probably can't either, and they can be tried later.
                break;
            }
        }
        self.notify("");
    }

    // ---- Texts that weren't saved

    fn kept_folder(&self) -> Option<PathBuf> {
        self.config.as_ref().map(|folder| folder.join("unsaved"))
    }

    /// The texts from last time, with their files.
    fn kept_texts(&self) -> Vec<(Head, PathBuf)> {
        let files = self.kept_folder().and_then(|folder| std::fs::read_dir(folder).ok());
        let mut files: Vec<_> = files.into_iter().flatten().flatten().map(|file| file.path()).collect();
        // Beside them, there can be one that wasn't written to its end.
        files.retain(|file| file.extension().is_some_and(|extension| extension == "txt"));
        files.sort();
        let read = |file: PathBuf| Some((Head::read(&std::fs::read_to_string(&file).ok()?)?.0, file));
        files.into_iter().filter_map(read).collect()
    }

    /// Shows a text from last time in its tab. Returns false if that isn't possible.
    fn go_to_kept(&self, tab: usize, head: &Head, file: &Path) -> bool {
        let content = std::fs::read_to_string(file);
        let Some((_, text)) = content.as_deref().ok().and_then(Head::read) else {
            if file.try_exists().is_ok_and(|exists| !exists) {
                self.drop_tab(tab);
                self.notify("The text from last time isn't there any more");
                return false;
            }
            self.notify("The text from last time can't be read now");
            return false;
        };
        self.put_away();
        self.tab.set(tab);
        self.tabs.borrow_mut()[tab].state = State::InUse;
        self.show_new();
        let path = head.path.as_ref().map(PathBuf::from);
        self.show_text_from(text, head.encoding, path.as_deref(), head.stamp);
        self.set_no_file(false);
        self.set_kind(head.kind);
        self.saved_encoding.set(head.saved_encoding);
        // It stays unsaved, also when nothing more is changed.
        self.is_kept.set(true);
        self.kept.replace(Some(file.to_path_buf()));
        self.show_spot(head.spot);
        self.update_title();
        self.update_status();
        self.tabs_changed();
        if self.find.focused().is_none() {
            self.focus_document();
        }
        unsafe {
            // The file can be another one by now.
            let _ = PostMessageW(Some(self.hwnd), WM_CHECK_FILE, WPARAM(0), LPARAM(0));
        }
        true
    }

    /// The text in use is saved now, or given up.
    pub(super) fn forget_kept(&self) {
        if let Some(file) = self.kept.take() {
            let _ = std::fs::remove_file(file);
        }
    }

    fn forget_kept_of(&self, tab: usize) {
        if tab == self.tab.get() {
            return self.forget_kept();
        }
        if let State::Away(away) = &mut self.tabs.borrow_mut()[tab].state
            && let Some(file) = away.kept.take()
        {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Whether the window can be closed. Asks only if text can't be kept until the next time. With `is_end`, Windows is
    /// shutting down.
    pub(super) fn may_close(&self, is_end: bool) -> bool {
        if self.keep_texts(is_end) {
            return true;
        }
        let may = self.may_discard_all();
        if may {
            // What is in them was saved or given up.
            self.forget_kept();
            for tab in self.tabs.borrow_mut().iter_mut() {
                let file = match &mut tab.state {
                    State::Away(away) => away.kept.take(),
                    State::Kept(_, file) => Some(std::mem::take(file)),
                    State::InUse | State::Unread(..) => None,
                };
                if let Some(file) = file {
                    let _ = std::fs::remove_file(file);
                }
            }
        }
        may
    }

    /// Writes all texts that aren't saved into files that the next start reads. Returns false if one of them can't be
    /// kept so.
    pub(super) fn keep_texts(&self, is_end: bool) -> bool {
        let Some(folder) = self.kept_folder().filter(|_| self.settings.borrow().keep_unsaved) else { return false };
        // The next start is when no window is there any more. At the end of Windows, the others close too.
        if self.shows_guide() || !is_end && self.family.has_other(self.hwnd) {
            return false;
        }
        let all: Vec<_> = (0..self.tabs.borrow().len()).collect();
        let is_lost = self.lost_tabs(&all);
        let unsaved = |tab: &usize| self.is_tab_modified(*tab) || self.was_lost(*tab) || is_lost[*tab];
        let (unsaved, others): (Vec<_>, Vec<_>) = all.into_iter().partition(unsaved);
        // They can have a text from when Windows didn't shut down after all.
        for tab in others {
            self.forget_kept_of(tab);
        }
        if unsaved.is_empty() {
            return true;
        }
        if std::fs::create_dir_all(&folder).is_err() {
            return false;
        }
        let front = self.tab.get();
        let is_done = unsaved.iter().all(|&tab| self.keep_text(&folder, tab, tab == front, is_lost[tab]));
        self.go_to_tab(front);
        is_done
    }

    fn keep_text(&self, folder: &Path, tab: usize, is_front: bool, is_lost: bool) -> bool {
        if let State::Kept(head, file) = &mut self.tabs.borrow_mut()[tab].state {
            // Nobody has looked at it. Only its place can be another one.
            if (head.place, head.is_front) != (tab, is_front) {
                (head.place, head.is_front) = (tab, is_front);
                let content = std::fs::read_to_string(&*file).unwrap_or_default();
                if let Some((_, text)) = Head::read(&content) {
                    let _ = files::swap(file, head.write(text).as_bytes());
                }
            }
            // The text is still there, even if its place can't be written now.
            return file.exists();
        }
        if !self.go_to_tab(tab) {
            return false;
        }
        let head = Head {
            path: self.path.borrow().as_ref().map(|path| path.to_string_lossy().into_owned()),
            kind: self.kind(),
            encoding: self.encoding.get(),
            saved_encoding: self.saved_encoding.get(),
            stamp: if is_lost { Some(files::LOST) } else { self.stamp.get() },
            spot: self.spot(),
            place: tab,
            is_front,
        };
        let file = self.kept.borrow().clone().unwrap_or_else(|| {
            let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos());
            folder.join(format!("{now}-{tab}.txt"))
        });
        let is_done = self.sci.with_text(|text| files::save(&file, head.write(text).as_bytes())).is_ok();
        if is_done {
            self.kept.replace(Some(file));
        }
        is_done
    }

    /// At the start there is an empty document, which isn't needed beside files.
    pub(super) fn drop_first_if_empty(&self) {
        if self.tab.get() != 0 && self.path_of(0).is_none() {
            self.drop_tab(0);
        }
    }

    /// The files with changes that aren't saved, and their texts.
    pub(super) fn unsaved_texts(&self) -> Vec<(PathBuf, Arc<str>)> {
        let own = self.path.borrow().clone().zip(self.unsaved_text());
        let tabs = self.tabs.borrow();
        let kept = |file: &Path| Some(Arc::from(Head::read(&std::fs::read_to_string(file).ok()?)?.1));
        let others = tabs.iter().filter_map(|tab| match &tab.state {
            State::Away(away) => away.path.clone().zip(away.unsaved.clone()),
            State::Kept(head, file) => head.path.as_ref().map(PathBuf::from).zip(kept(file)),
            _ => None,
        });
        own.into_iter().chain(others).collect()
    }

    /// The words of the other tabs, those of the same language first and then those of the nearest tabs. For code, they
    /// are of code, and for markdown and plain text of such texts, or of all if `is_asked`. Those that aren't known
    /// yet are collected.
    pub(super) fn words_of_tabs(&self, is_asked: bool) -> Vec<Words> {
        let (kind, own) = (self.kind(), self.tab.get());
        let is_code = |kind: Kind| matches!(kind, Kind::Code(_));
        let (mut found, mut jobs, mut fresh) = (Vec::new(), Vec::new(), Vec::new());
        let mut tabs = self.tabs.borrow_mut();
        for (index, tab) in tabs.iter().enumerate() {
            let (other, place) = match &tab.state {
                State::InUse => continue,
                State::Away(away) => {
                    let file = || away.path.clone().map(Place::File);
                    (away.kind, away.unsaved.clone().map(Place::Unsaved).or_else(file))
                }
                State::Unread(path, _) => (kind_of(path, ""), Some(Place::File(path.clone()))),
                State::Kept(head, file) => (head.kind, Some(Place::Kept(file.clone()))),
            };
            let Some(place) = place.filter(|_| is_asked || is_code(other) == is_code(kind)) else { continue };
            let words = tab.words.clone().unwrap_or_default();
            if tab.words.is_none() {
                jobs.push(Job { place, letters: letters_of(other), words: words.clone() });
                fresh.push((index, words.clone()));
            }
            found.push(((other != kind, index.abs_diff(own)), words));
        }
        if !jobs.is_empty() && tab_words::start(jobs) {
            let end = Instant::now() + WAIT[is_asked as usize];
            while fresh.iter().any(|(_, words)| words.get().is_none()) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
            for (index, words) in fresh {
                tabs[index].words = Some(words);
            }
        }
        found.sort_by_key(|(order, _)| *order);
        found.into_iter().map(|(_, words)| words).collect()
    }

    fn unsaved_text(&self) -> Option<Arc<str>> {
        let is_wanted = self.modified() && self.sci.len() as u64 <= hunt::LARGEST;
        is_wanted.then(|| self.sci.with_text(|text| Arc::from(text)))
    }

    // ---- When the program fails

    /// Writes the text of every document that isn't saved to its own file in `folder`, the one in use first. Returns
    /// the files.
    pub(super) fn rescue(&self, folder: &Path) -> Vec<PathBuf> {
        let seconds = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs());
        let mut files = Vec::new();
        let mut write = |path: Option<&Path>| {
            let file = folder.join(rescued_name(seconds, files.len() + 1, path));
            if self.sci.with_text(|text| std::fs::write(&file, text)).is_ok() {
                files.push(file);
            }
        };
        // Another computer may not answer, and this has to be done soon.
        let is_lost = |path: Option<&Path>, stamp: Option<Stamp>| {
            let is_gone = |path: &Path| !files::is_far(path) && files::is_gone(path);
            stamp == Some(files::LOST) || stamp.is_some() && path.is_some_and(is_gone)
        };
        // It may have failed right where this is used.
        let path = self.path.try_borrow().ok().and_then(|path| path.clone());
        if self.modified() || self.sci.len() > 0 && is_lost(path.as_deref(), self.stamp.get()) {
            write(path.as_deref());
        }
        let Ok(tabs) = self.tabs.try_borrow() else { return files };
        for tab in tabs.iter() {
            if let State::Away(away) = &tab.state
                && (away.is_modified || !away.is_empty && is_lost(away.path.as_deref(), away.stamp))
            {
                self.sci.show(&tab.text);
                write(away.path.as_deref());
            }
        }
        // The message about the error comes next, over the document that was there.
        if let Some(tab) = tabs.get(self.tab.get()) {
            self.sci.show(&tab.text);
        }
        files
    }
}

/// The name of the file for the text of a document, after the program failed.
fn rescued_name(seconds: u64, number: usize, path: Option<&Path>) -> String {
    let name = path.and_then(Path::file_name).map_or("Untitled.md".into(), |name| name.to_string_lossy());
    format!("recovered-{seconds}-{number}-{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_has_the_folder_before_the_file() {
        assert_eq!(window_title("", Some("notes"), Some("plan.md")), "notes — plan.md — Stryk");
        assert_eq!(window_title("● ", Some("notes"), Some("plan.md")), "● notes — plan.md — Stryk");
        assert_eq!(window_title("● ", None, Some("plan.md")), "● plan.md — Stryk");
        assert_eq!(window_title("", Some("notes"), None), "notes — Stryk");
        assert_eq!(window_title("", None, None), "Stryk");
    }

    #[test]
    fn rescued_files_say_what_they_were() {
        assert_eq!(rescued_name(17, 1, Some(Path::new("C:\\notes\\plan.md"))), "recovered-17-1-plan.md");
        assert_eq!(rescued_name(17, 2, None), "recovered-17-2-Untitled.md");
    }
}
