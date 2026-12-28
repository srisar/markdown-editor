//! Several documents in one window. `App` has the state of the one in use. That of the others waits in their tabs.
use std::ffi::CString;

use mdcore::tabs;

use super::*;
use crate::unsaved::{self, Answer};
use crate::viewer::Shown as Preview;

pub(super) struct Tab {
    text: Text,
    /// `None` for the tab in use.
    away: Option<Away>,
}

/// A document while another one is in use.
struct Away {
    path: Option<PathBuf>,
    encoding: Encoding,
    saved_encoding: Encoding,
    is_converted: bool,
    stamp: Option<Stamp>,
    is_modified: bool,
    kind: Kind,
    /// Which can differ from what is shown: code has no preview.
    view: View,
    selected: CString,
    top: (usize, isize),
    across: isize,
    folded: Vec<usize>,
    preview: Preview,
    /// What the preview was parsed with, if it is that of the current text.
    parsed: Option<Option<Syntax>>,
    in_preview: bool,
}

impl Tab {
    pub fn new(text: Text) -> Tab {
        Tab { text, away: None }
    }
}

impl App {
    // ---- Opening

    /// Shows a file in a new tab, or in the one that has it.
    pub(super) fn open_file(&self, path: &Path) {
        if let Some(tab) = self.tab_of(path) {
            self.go_to_tab(tab);
        } else {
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
        let mut state = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let is_busy = unsafe {
            let _ = GetGUIThreadInfo(GetCurrentThreadId(), &mut state);
            !IsWindowEnabled(self.hwnd).as_bool() || state.flags.contains(GUI_INMENUMODE)
        };
        if !is_busy {
            for file in self.waiting.take() {
                self.open_file(&file);
            }
        }
    }

    /// Whether the document can give way to another. The guide does, too.
    fn is_untouched(&self) -> bool {
        let is_empty = self.path.borrow().is_none() && !self.modified() && self.sci.len() == 0;
        self.shows_guide() || is_empty && self.sci.send(SCI_CANUNDO, 0, 0) == 0
    }

    /// The tab that has a file.
    pub(super) fn tab_of(&self, path: &Path) -> Option<usize> {
        let is_it = |other: Option<&Path>| other.is_some_and(|other| files::is_same(other, path));
        let own = self.path.borrow();
        let tabs = self.tabs.borrow();
        tabs.iter().position(|tab| match &tab.away {
            Some(away) => is_it(away.path.as_deref()),
            None => is_it(own.as_deref()),
        })
    }

    /// Starts a document beside the one in use. `show_text` has to come next.
    pub(super) fn add_tab(&self) {
        if self.shows_guide() {
            return;
        }
        self.put_away();
        let text = self.sci.new_text();
        self.sci.show(&text);
        let tab = self.tab.get() + 1;
        self.tabs.borrow_mut().insert(tab, Tab::new(text));
        self.tab.set(tab);
        *self.path.borrow_mut() = None;
        self.words.set(0);
        // It has no colours yet, not even for the kind that was there before.
        self.sci.set_kind(self.kind(), self.theme.get());
        self.sci.send(SCI_SETTABWIDTH, self.settings.borrow().indent as usize, 0);
        self.tabs_changed();
    }

    /// The names on the tabs.
    pub(super) fn tab_names(&self) -> Vec<String> {
        let paths: Vec<_> = (0..self.tabs.borrow().len()).map(|tab| self.path_of(tab)).collect();
        let paths: Vec<_> = paths.iter().map(|path| path.as_ref().map(|path| path.to_string_lossy())).collect();
        tabs::names(&paths.iter().map(Option::as_deref).collect::<Vec<_>>())
    }

    pub(super) fn path_of(&self, tab: usize) -> Option<PathBuf> {
        let tabs = self.tabs.borrow();
        tabs[tab].away.as_ref().map_or_else(|| self.path.borrow().clone(), |away| away.path.clone())
    }

    pub(super) fn move_tab(&self, from: usize, to: usize) {
        let mut tabs = self.tabs.borrow_mut();
        let tab = tabs.remove(from);
        tabs.insert(to, tab);
        self.tab.set(tabs::after_moving(self.tab.get(), from, to));
    }

    // ---- From one to another

    pub(super) fn go_to_neighbour(&self, forward: bool) {
        let count = self.tabs.borrow().len();
        self.go_to_tab(tabs::neighbour(self.tab.get(), count, forward));
    }

    pub(super) fn go_to_tab(&self, tab: usize) {
        if tab != self.tab.get() {
            self.put_away();
            self.tab.set(tab);
            self.take_out();
        }
    }

    /// Keeps the state of the document in its tab.
    fn put_away(&self) {
        let in_preview = self.in_preview();
        self.leave_preview();
        let is_parsed = !self.parsing.get() && !self.stale.get();
        let away = Away {
            path: self.path.take(),
            encoding: self.encoding.get(),
            saved_encoding: self.saved_encoding.get(),
            is_converted: self.is_converted.get(),
            stamp: self.stamp.get(),
            is_modified: self.modified(),
            kind: self.kind(),
            view: self.settings.borrow().view,
            selected: self.sci.selected(),
            top: self.top_line(),
            across: self.sci.send(SCI_GETXOFFSET, 0, 0),
            folded: self.sci.folded(),
            preview: self.viewer.put_away(),
            parsed: is_parsed.then(|| self.syntax()),
            in_preview,
        };
        self.tabs.borrow_mut()[self.tab.get()].away = Some(away);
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
            tab.away.take()
        };
        let Some(away) = away else { return };
        *self.path.borrow_mut() = away.path;
        self.encoding.set(away.encoding);
        self.saved_encoding.set(away.saved_encoding);
        self.is_converted.set(away.is_converted);
        self.stamp.set(away.stamp);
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
        // The toolbar has more rows for markdown than for code.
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
        self.update_title();
        self.update_status();
        if away.parsed != Some(self.syntax()) {
            self.text_changed();
        }
        if away.in_preview {
            self.go_to_selection();
        }
        if self.find.focused().is_none() {
            self.focus_document();
        }
        unsafe {
            // It can have been changed by another program.
            let _ = PostMessageW(Some(self.hwnd), WM_CHECK_FILE, WPARAM(0), LPARAM(0));
        }
    }

    // ---- Closing

    /// Closes all tabs, or all but one.
    pub(super) fn close_tabs(&self, keep: Option<usize>) {
        let others: Vec<_> = (0..self.tabs.borrow().len()).filter(|tab| Some(*tab) != keep).collect();
        if self.may_discard_tabs(&others) {
            // From the end, so that the others keep their places.
            for tab in others.into_iter().rev() {
                self.remove_tab(tab);
            }
        }
    }

    /// Closes a tab, unless the user wants to keep what isn't saved. After the last one there is an empty document.
    pub(super) fn close_tab(&self, tab: usize) {
        if self.may_discard_tabs(&[tab]) {
            self.remove_tab(tab);
        }
    }

    fn remove_tab(&self, tab: usize) {
        let count = self.tabs.borrow().len();
        let Some(next) = tabs::after_closing(self.tab.get(), tab, count) else {
            self.show_text("", Encoding::Utf8, None);
            self.focus_document();
            return;
        };
        let is_shown = tab == self.tab.get();
        if is_shown {
            self.put_away();
        }
        let closed = self.tabs.borrow_mut().remove(tab);
        self.tab.set(next);
        if is_shown {
            self.take_out();
        }
        self.sci.release(closed.text);
        self.tabs_changed();
    }

    pub(super) fn is_tab_modified(&self, tab: usize) -> bool {
        let tabs = self.tabs.borrow();
        tabs[tab].away.as_ref().map_or_else(|| self.modified(), |away| away.is_modified)
    }

    /// Offers to save what isn't saved in any tab. Returns false if the user wants to stay.
    pub(super) fn may_discard_all(&self) -> bool {
        let all: Vec<_> = (0..self.tabs.borrow().len()).collect();
        self.may_discard_tabs(&all)
    }

    /// The same for some of the tabs. Asks only once.
    fn may_discard_tabs(&self, tabs: &[usize]) -> bool {
        let unsaved: Vec<_> = tabs.iter().copied().filter(|tab| self.is_tab_modified(*tab)).collect();
        match unsaved[..] {
            [] => return true,
            [tab] => {
                self.go_to_tab(tab);
                return self.may_discard();
            }
            _ => {}
        }
        let mut names = self.tab_names();
        let names: Vec<_> = unsaved.iter().map(|tab| std::mem::take(&mut names[*tab])).collect();
        match unsaved::ask(self.hwnd, self.menu_look(), &names) {
            Ok(Answer::Save) => unsaved.iter().all(|tab| {
                self.go_to_tab(*tab);
                self.save()
            }),
            Ok(Answer::Discard) => true,
            // If it can't even be asked, nothing gets lost.
            Ok(Answer::Cancel) | Err(_) => false,
        }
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
        if self.modified() {
            // It may have failed right where this is used.
            write(self.path.try_borrow().ok().and_then(|path| path.clone()).as_deref());
        }
        let Ok(tabs) = self.tabs.try_borrow() else { return files };
        for tab in tabs.iter() {
            if let Some(away) = tab.away.as_ref().filter(|away| away.is_modified) {
                self.sci.show(&tab.text);
                write(away.path.as_deref());
            }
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
    fn rescued_files_say_what_they_were() {
        assert_eq!(rescued_name(17, 1, Some(Path::new("C:\\notes\\plan.md"))), "recovered-17-1-plan.md");
        assert_eq!(rescued_name(17, 2, None), "recovered-17-2-Untitled.md");
    }
}
