//! Find and Replace: what the bar's fields, buttons and keys do.
use std::ops::Range;

use mdcore::search::is_word;

use super::searching::find_flags;
use super::*;
use crate::find_bar::{LIMIT, Shown};

/// The timer that looks up the matches again after a change to the text.
pub(super) const LOOK_UP: usize = 1;
const PAUSE: u32 = 150;
/// In a longer text, a word that is selected is only looked for after the pause, in bytes.
const AT_ONCE: usize = 4 << 20;
/// Something longer is no word that anyone looks for, in bytes.
const LONGEST_WORD: usize = 200;
/// A longer selection isn't what somebody wants to look for.
const LONGEST: usize = 500;

impl App {
    pub(super) fn show_find(&self, replace: bool) {
        if self.view() == View::Preview {
            self.set_view(View::Split);
        }
        let bar = &self.find;
        if bar.focused().is_none() {
            let selection = self.sci.selection();
            if !selection.is_empty() && selection.len() <= LONGEST {
                let selected = self.sci.text_in(selection);
                if !selected.contains(['\r', '\n']) {
                    bar.fill(&selected);
                }
            }
        }
        bar.shown.set(if replace { Shown::Replace } else { Shown::Find });
        self.look_up();
        self.arrange();
        bar.focus(bar.needle);
    }

    pub(super) fn hide_find(&self) {
        let had_focus = self.find.focused().is_some();
        self.find.shown.set(Shown::Closed);
        self.forget_whole_word();
        self.look_up();
        self.arrange();
        if had_focus {
            self.focus_document();
        }
    }

    /// What was searched for, and how: what the bar is about, or else the open panel with matches in all files.
    fn searched(&self) -> Option<(String, u32)> {
        if self.find.is_open() {
            return Some((self.find.text(), self.search_flags())).filter(|(needle, _)| !needle.is_empty());
        }
        let (needle, has_case, is_word) = self.searched_in_files()?;
        Some((needle, find_flags(has_case, is_word)))
    }

    /// What has marks in the text, and how to look for it. Without a search, that is the word that is selected.
    fn marked(&self) -> Option<(String, u32)> {
        self.searched().or_else(|| self.find.same.borrow().clone().map(|word| (word, find_flags(true, true))))
    }

    /// The word that is selected, if its other places are to have marks.
    fn selected_word(&self) -> Option<String> {
        let ask = |question, start, end| self.sci.send(question, start, end);
        let selection = self.sci.selection();
        let is_possible = (1..=LONGEST_WORD).contains(&selection.len())
            && self.settings.borrow().same_word
            && self.view() != View::Preview
            && !self.find.is_open()
            && self.searched_in_files().is_none()
            && ask(SCI_GETSELECTIONS, 0, 0) == 1
            && ask(SCI_ISRANGEWORD, selection.start, selection.end as isize) != 0;
        is_possible.then(|| self.sci.text_in(selection)).filter(|word| is_word(word))
    }

    /// Another place in the text is selected, or none.
    pub(super) fn selection_changed(&self) {
        if self.selected_word() == *self.find.same.borrow() {
            return;
        }
        if self.sci.len() <= AT_ONCE {
            self.mark_matches();
        } else {
            unsafe { SetTimer(Some(self.hwnd), LOOK_UP, PAUSE, None) };
        }
    }

    /// Finds and marks all matches, if the bar or the panel is open.
    pub(super) fn look_up(&self) {
        self.mark_matches();
        self.show_count();
    }

    fn mark_matches(&self) {
        let bar = &self.find;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), LOOK_UP);
        }
        bar.stale.set(false);
        bar.current.set(None);
        bar.same.replace(self.selected_word());
        self.sci.unmark(0..self.sci.len());
        let mut matches = Vec::new();
        if let Some((needle, search)) = self.marked() {
            let len = self.sci.len();
            let mut at = 0;
            while matches.len() <= LIMIT
                && let Some(range) = self.sci.find(&needle, at, len, search)
            {
                at = range.end.max(at + 1);
                matches.push(range);
            }
        }
        let is_same = bar.same.borrow().is_some();
        if is_same && matches.len() == 1 {
            // It is only where it is selected.
            matches.clear();
        }
        for range in matches.iter().take(LIMIT) {
            if is_same { self.sci.mark_same(range.clone()) } else { self.sci.mark(range.clone()) };
        }
        bar.matches.replace(matches);
        self.place_marks();
        self.show_current();
    }

    /// Gives the match that is selected another mark than the others.
    pub(super) fn show_current(&self) {
        let bar = &self.find;
        let has_none = bar.matches.borrow().is_empty() && !bar.is_open();
        if bar.stale.get() || has_none || bar.same.borrow().is_some() {
            return;
        }
        let selection = self.sci.selection();
        let matches = bar.matches.borrow();
        let current = matches.binary_search_by_key(&selection.start, |range| range.start).ok();
        let current = current.filter(|index| *index < LIMIT && matches[*index] == selection);
        let before = bar.current.replace(current);
        if before == current {
            return;
        }
        if let Some(before) = before {
            self.sci.unmark(matches[before].clone());
            self.sci.mark(matches[before].clone());
        }
        if let Some(current) = current {
            self.sci.mark_current(matches[current].clone());
        }
        drop(matches);
        self.show_marks();
        self.show_count();
    }

    fn show_count(&self) {
        self.arrange_find();
        self.update_status();
        self.redraw();
    }

    /// The text has changed: looks for the matches again when typing pauses.
    pub(super) fn matches_changed(&self) {
        if self.marked().is_some() {
            self.find.stale.set(true);
            unsafe { SetTimer(Some(self.hwnd), LOOK_UP, PAUSE, None) };
        }
    }

    fn search_flags(&self) -> u32 {
        find_flags(self.find.case.get(), self.find.word.get())
    }

    fn select_found(&self, found: Range<usize>) {
        self.sci.select(found);
        if self.view() != View::Editor && (self.in_preview() || self.find.from_preview.get()) {
            // The preview can't show all matches, such as one in a comment. After one of those the
            // caret is in the editor, but the next match can be in the preview again.
            self.find.from_preview.set(true);
            self.go_to_selection();
        }
        self.show_current();
    }

    /// Goes to the match whose mark beside the text was clicked.
    pub(super) fn go_to_match(&self, index: usize) {
        let Some(mut found) = self.find.matches.borrow().get(index).cloned() else { return };
        if self.find.stale.get() {
            // There may be others before it now, so it is the one that is nearest to that place.
            self.look_up();
            let matches = self.find.matches.borrow();
            let Some(nearest) = matches.iter().min_by_key(|range| range.start.abs_diff(found.start)) else { return };
            found = nearest.clone();
        }
        self.select_found(found.clone());
        self.scroll_around(found.start);
    }

    /// What to look for is different: goes to the nearest match from where the selection starts.
    pub(super) fn search_changed(&self) {
        let (needle, search) = (self.find.text(), self.search_flags());
        let (start, len) = (self.sci.selection().start, self.sci.len());
        let nearest = || self.sci.find(&needle, start, len, search).or_else(|| self.sci.find(&needle, 0, len, search));
        let found = if needle.is_empty() { None } else { nearest() };
        self.look_up();
        self.notify("");
        if let Some(found) = found {
            self.select_found(found);
        }
    }

    pub(super) fn find_next(&self, down: bool) {
        let last = || Some((self.find.text(), self.search_flags())).filter(|(needle, _)| !needle.is_empty());
        let wanted = self.searched().or_else(last).or_else(|| self.marked());
        let Some((needle, search)) = wanted else { return self.show_find(false) };
        if self.view() == View::Preview && !self.in_preview() {
            self.set_view(View::Split);
        }
        if self.find.stale.get() {
            self.look_up();
        }
        match self.neighbour(&needle, search, down) {
            Some(range) => {
                self.select_found(range);
                if !self.in_preview() {
                    // It can be something that only the editor shows.
                    if self.view() == View::Preview {
                        self.set_view(View::Split);
                        self.sci.send(SCI_SCROLLCARET, 0, 0);
                    } else if unsafe { GetFocus() } == self.viewer.hwnd {
                        self.focus_document();
                    }
                }
                self.notify("");
            }
            None => self.notify(&format!("“{needle}” was not found")),
        }
    }

    /// The next or previous match from the selection, and after the last one the first.
    fn neighbour(&self, needle: &str, search: u32, down: bool) -> Option<Range<usize>> {
        let selection = self.sci.selection();
        let matches = self.find.matches.borrow();
        let is_marked = self.marked().is_some_and(|(marked, how)| marked == needle && how == search);
        if is_marked && !matches.is_empty() && matches.len() <= LIMIT {
            // Searching backwards could find others: `aa` is twice in `aaa`, but counts once.
            let found = if down {
                matches.get(matches.partition_point(|range| range.start < selection.end)).or(matches.first())
            } else {
                let before = matches.partition_point(|range| range.end <= selection.start);
                before.checked_sub(1).map(|index| &matches[index]).or(matches.last())
            };
            return found.cloned();
        }
        let len = self.sci.len();
        if down {
            self.sci.find(needle, selection.end, len, search).or_else(|| self.sci.find(needle, 0, len, search))
        } else {
            self.sci.find(needle, selection.start, 0, search).or_else(|| self.sci.find(needle, len, 0, search))
        }
    }

    pub(super) fn replace_one(&self) {
        let (needle, replacement) = (self.find.text(), Dialog::text_of(self.find.replacement));
        if needle.is_empty() {
            return;
        }
        let selection = self.sci.selection();
        if self.sci.find(&needle, selection.start, selection.end, self.search_flags()) == Some(selection.clone()) {
            let end = selection.start + replacement.len();
            self.change(selection, &replacement, end..end);
        }
        self.find_next(true);
    }

    pub(super) fn replace_all(&self) {
        if self.shows_guide() {
            return; // Nothing would change, so there would always be a next one.
        }
        let (needle, replacement) = (self.find.text(), Dialog::text_of(self.find.replacement));
        if needle.is_empty() {
            return;
        }
        let search = self.search_flags();
        let (mut count, mut at) = (0, 0);
        self.sci.send(SCI_BEGINUNDOACTION, 0, 0);
        while let Some(range) = self.sci.find(&needle, at, self.sci.len(), search) {
            self.sci.send(SCI_REPLACETARGET, replacement.len(), replacement.as_ptr() as isize);
            at = range.start + replacement.len();
            count += 1;
        }
        self.sci.send(SCI_ENDUNDOACTION, 0, 0);
        self.look_up();
        self.notify(&format!("Replaced {count}"));
    }

    /// Switches one of the two options.
    pub(super) fn switch_option(&self, command: u16) {
        let option = if command == cmd::FIND_CASE { &self.find.case } else { &self.find.word };
        option.set(!option.get());
        self.search_changed();
    }

    /// Handles a key in one of the fields. Returns true if it did.
    pub(super) fn find_key(&self, message: &MSG) -> bool {
        let field = message.hwnd;
        if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) || !self.find.is_field(field) {
            return false;
        }
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        let (control, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
        let both = self.find.shown.get() == Shown::Replace;
        match VIRTUAL_KEY(message.wParam.0 as u16) {
            VK_ESCAPE => self.hide_find(),
            VK_RETURN if control && alt => {
                if both {
                    self.replace_all();
                }
            }
            VK_RETURN if field == self.find.replacement && !shift => self.replace_one(),
            VK_RETURN => self.find_next(!shift),
            VK_TAB if !control && !alt => {
                let other = if field == self.find.needle { self.find.replacement } else { self.find.needle };
                if both {
                    self.find.focus(other);
                }
            }
            VK_C if alt && !control => self.switch_option(cmd::FIND_CASE),
            VK_W if alt && !control => self.switch_option(cmd::FIND_WORD),
            VK_A if control && !alt => self.find.focus(field),
            VK_BACK if control && !alt => self.find.delete_word(field),
            _ => return false,
        }
        true
    }

    /// The text box with the keyboard, in any part of the window.
    pub(super) fn text_box(&self) -> Option<HWND> {
        let focus = unsafe { GetFocus() };
        let [finder, name] = self.explorer.text_boxes();
        let is_it = |edit: &HWND| *edit == focus && !edit.is_invalid();
        let panel = &self.panel;
        let others = [finder, name, panel.search.edit, panel.replace.edit, panel.review.edit];
        self.find.focused().or_else(|| others.into_iter().find(is_it))
    }

    /// Does a command of the Edit menu in the text box with the keyboard. Returns true if it did.
    pub(super) fn field_command(&self, command: u16) -> bool {
        let Some(field) = self.text_box() else { return false };
        let send = |message, start, end| unsafe {
            SendMessageW(field, message, Some(WPARAM(start)), Some(LPARAM(end)));
        };
        match command {
            cmd::CUT => send(WM_CUT, 0, 0),
            cmd::COPY => send(WM_COPY, 0, 0),
            cmd::PASTE => send(WM_PASTE, 0, 0),
            cmd::DELETE => send(WM_CLEAR, 0, 0),
            cmd::SELECT_ALL => send(EM_SETSEL, 0, -1),
            _ => return false,
        }
        true
    }
}
