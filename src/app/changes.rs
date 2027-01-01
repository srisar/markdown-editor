//! What changed since the last commit: marks beside the lines, and the window with what was there before.
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

use mdcore::changes::{Change, changes, lines};
use mdcore::git::{Aside, State};

use super::explorer::write;
use super::panel::Page;
use super::*;
use crate::change_view::{self, Answer};
use crate::code_colours::CHANGES;
use crate::git::{self, Repository, Request};
use crate::message::{self, Message};

/// The timers for asking Git, and for comparing the text after a change to it.
pub(super) const ASK: usize = 40;
pub(super) const COMPARE: usize = 41;
/// How long they wait, in milliseconds.
const SOON: u32 = 60;
const PAUSE: u32 = 200;
/// A longer text is compared on a thread of its own, and an even longer one not at all. In bytes.
const AT_ONCE: usize = 256 << 10;
const LARGEST: usize = 20 << 20;
/// Sizes at 96 dots per inch, for the branch in the status bar.
const BRANCH_PAD: i32 = 10;
const BRANCH_ICON: i32 = 20;
const BRANCH_MOST: i32 = 300;

#[derive(Default)]
pub(super) struct Changes {
    /// That of the file in use comes first.
    repositories: RefCell<Vec<Repository>>,
    /// The folder with a repository that nobody has said yes to yet.
    asks_for: RefCell<Option<PathBuf>>,
    /// Why Git can't be used here.
    trouble: RefCell<Option<String>>,
    /// The files that were looked at, with their text in a commit. A new file has none.
    before: RefCell<HashMap<PathBuf, (String, Option<Arc<str>>)>>,
    /// What is different in the text in use.
    found: RefCell<Vec<Change>>,
    /// Counts the comparisons, so that the answer about an older text isn't used.
    number: Cell<usize>,
    /// Whether the text was changed since it was compared, and whether that is being done.
    is_typed: Cell<bool>,
    is_comparing: Cell<bool>,
    /// Since when Git is being asked, how long that took the last time, and whether to ask once more.
    asked: Cell<Option<Instant>>,
    took: Cell<Duration>,
    is_again: Cell<bool>,
    waits: Cell<bool>,
}

/// The answer of the thread that compares.
pub(super) struct Compared {
    number: usize,
    found: Vec<Change>,
}

impl App {
    // ---- Asking Git

    /// Another file is in use, or it was saved.
    pub(super) fn ask_git_soon(&self) {
        self.changes.waits.set(true);
        unsafe { SetTimer(Some(self.hwnd), ASK, SOON, None) };
    }

    /// Somebody gave a file or a folder another name here. Git is told in the repositories that were said yes to.
    pub(super) fn tell_git_renamed(&self, from: &Path, to: &Path) {
        self.panel.review.follow_ticks(from, to);
        let repositories = self.changes.repositories.borrow();
        let around = repositories.iter().filter(|it| from != it.root && from.starts_with(&it.root));
        if let Some(repository) = around.max_by_key(|it| it.root.as_os_str().len()) {
            let root = repository.root.clone();
            git::renames::renamed(self.hwnd, WM_RENAMED, root, from.to_path_buf(), to.to_path_buf());
        }
    }

    /// Files in the folder changed. Asks a little later, as this often comes several times.
    pub(super) fn ask_git_later(&self) {
        if self.changes.waits.replace(true) {
            return;
        }
        // While a program makes one file after another, most of the time is left for other things.
        let wait = SOON.max(5 * self.changes.took.get().as_millis() as u32).min(10_000);
        unsafe { SetTimer(Some(self.hwnd), ASK, wait, None) };
    }

    pub(super) fn ask_git(&self) {
        let own = &self.changes;
        let _ = unsafe { KillTimer(Some(self.hwnd), ASK) };
        own.waits.set(false);
        if !self.settings.borrow().git || self.shows_guide() {
            own.repositories.take();
            own.asks_for.take();
            own.trouble.take();
            return self.show_repository();
        }
        if own.asked.get().is_some() {
            return own.is_again.set(true);
        }
        let file = self.path.borrow().clone();
        let known = file.as_ref().and_then(|file| own.before.borrow().get(file).map(|(commit, _)| commit.clone()));
        let folder = self.explorer.root();
        if file.is_none() && folder.is_none() {
            own.repositories.take();
            own.asks_for.take();
            own.trouble.take();
            return self.show_repository();
        }
        let trusted = self.settings.borrow().git_folders.clone();
        if git::ask(self.hwnd, WM_GIT, Request { folder, file, known, trusted }) {
            own.asked.set(Some(Instant::now()));
        }
    }

    pub(super) fn git_answered(&self, answer: git::Answer) {
        let own = &self.changes;
        own.took.set(own.asked.take().map_or(Duration::ZERO, |asked| asked.elapsed()));
        if !self.settings.borrow().git {
            return;
        }
        if let Some((file, before)) = answer.file.clone().zip(answer.before) {
            let mut all = own.before.borrow_mut();
            // Those of an older commit are read again when they are needed.
            all.retain(|_, (commit, _)| *commit == before.0);
            all.insert(file, before);
        }
        let is_same = *own.repositories.borrow() == answer.repositories
            && *own.asks_for.borrow() == answer.asks_for
            && *own.trouble.borrow() == answer.trouble;
        own.trouble.replace(answer.trouble);
        if is_same {
            // This comes after each switch to another file, and mostly there is nothing new.
            self.compare();
            // But another program can have written the file again.
            self.review_again(false);
        } else {
            own.repositories.replace(answer.repositories);
            own.asks_for.replace(answer.asks_for);
            self.show_repository();
        }
        if own.is_again.take() || answer.file != *self.path.borrow() {
            self.ask_git_soon();
        }
    }

    fn show_repository(&self) {
        // This file can be in it since now.
        self.size_margins();
        self.redraw_status();
        self.explorer.list.redraw();
        self.compare();
        self.list_again();
    }

    /// Fills the page of the changes with what Git said last.
    pub(super) fn list_again(&self) {
        let repository = |repository: &Repository| (Some(repository.root.clone()), repository.listed.clone());
        let (root, files) = self.changes.repositories.borrow().first().map(repository).unwrap_or_default();
        self.list_changes(root, files);
    }

    /// Asks whether Git may be used in this folder. Looking into the repository of somebody else can be harmful, as Git
    /// follows what is in it.
    pub(super) fn trust_git(&self) {
        let Some(folder) = self.changes.asks_for.borrow().clone() else { return };
        let name = folder.file_name().map_or(folder.to_string_lossy(), |name| name.to_string_lossy());
        let text = format!(
            "{}\n\nOnly use Git in folders you trust, such as your own projects. In a repository from somebody else, \
             it could start programs or connect to other computers.",
            folder.display()
        );
        let answer = self.ask_about(&Message {
            title: "Use Git here?",
            icon: icons::WARNING,
            first: &format!("Show what changed in {name} since the last commit?"),
            text: &text,
            files: &[],
            note: "",
            buttons: &[(IDYES, "Use Git here"), (IDNO, "Not now")],
            main: IDNO,
        });
        if answer == message::Answer::Button(IDYES) {
            self.follow_saved();
            let folder = git::lower(&folder);
            {
                let folders = &mut self.settings.borrow_mut().git_folders;
                if !folders.contains(&folder) {
                    folders.push(folder);
                }
            }
            self.save_settings();
            self.ask_git();
        }
    }

    /// What Git says about a file or a folder in the explorer.
    pub(super) fn state_of(&self, path: &str, is_folder: bool) -> Option<State> {
        let repositories = self.changes.repositories.borrow();
        repositories.iter().find_map(|repository| {
            if is_folder {
                return repository.folders.contains_key(path).then_some(State::Changed);
            }
            repository.files.get(path).copied()
        })
    }

    // ---- Comparing the text

    /// The text of the file in use in the last commit.
    fn text_before(&self) -> Option<Arc<str>> {
        let path = self.path.borrow();
        let before = self.changes.before.borrow();
        let (commit, text) = before.get(path.as_ref()?)?;
        // Without a repository, or in another commit, it is out of date.
        let repositories = self.changes.repositories.borrow();
        let is_now = repositories.first().is_some_and(|repository| repository.commit.as_ref() == Some(commit));
        text.clone().filter(|_| is_now)
    }

    /// The text was changed. Its marks move along until this is done.
    pub(super) fn compare_later(&self) {
        // The page with the changes shows a new file too, also before the first commit.
        if !self.changes.before.borrow().is_empty() || self.is_page_shown(Page::Changes) {
            self.changes.is_typed.set(true);
            unsafe { SetTimer(Some(self.hwnd), COMPARE, PAUSE, None) };
        }
    }

    pub(super) fn compare(&self) {
        let own = &self.changes;
        let _ = unsafe { KillTimer(Some(self.hwnd), COMPARE) };
        let number = own.number.get() + 1;
        own.number.set(number);
        let is_typed = own.is_typed.take();
        own.is_comparing.set(is_typed || own.is_comparing.get());
        let Some(before) = self.text_before().filter(|_| self.sci.len() <= LARGEST) else {
            return self.compared(Compared { number, found: Vec::new() });
        };
        if self.sci.len().max(before.len()) <= AT_ONCE {
            let found = self.sci.with_text(|text| changes(&before, text));
            return self.compared(Compared { number, found });
        }
        let (window, text) = (self.hwnd.0 as isize, self.sci.with_text(str::to_string));
        let work = move || {
            crate::folder::send(window, WM_COMPARED, Compared { number, found: changes(&before, &text) });
        };
        // Without a thread, the marks stay as they are.
        own.is_comparing.set(std::thread::Builder::new().spawn(work).is_ok());
    }

    /// Puts the marks beside the lines.
    pub(super) fn compared(&self, Compared { number, found }: Compared) {
        let own = &self.changes;
        if number != own.number.get() {
            return;
        }
        // After another document, only its marks are still there, and they can be out of date.
        let is_same = *own.found.borrow() == found && found.is_empty() != self.sci.has_change_marks();
        let is_typed = own.is_comparing.take();
        if is_same {
            if is_typed {
                // The marks are the same, but the text isn't.
                self.review_again(true);
            }
            return;
        }
        self.sci.mark_changes(&found);
        own.found.replace(found);
        self.size_margins();
        self.place_marks();
        self.review_again(true);
    }

    /// The lines of the text with changes, and their colours, for the marks beside the text.
    pub(super) fn changed_lines(&self) -> Vec<(Range<usize>, u32)> {
        let colours = self.theme.get().changes;
        self.changes.found.borrow().iter().map(|change| (change.new.clone(), colours[kind_of_change(change)])).collect()
    }

    /// Whether there is room for marks: in all files of a repository that Git is used in.
    pub(super) fn has_change_margin(&self) -> bool {
        let settings = self.settings.borrow();
        let path = self.path.borrow().as_deref().map(git::lower).unwrap_or_default();
        let is_inside = settings.git_folders.iter().any(|folder| Path::new(&path).starts_with(folder));
        settings.git && is_inside || self.sci.has_change_marks()
    }

    pub(super) fn has_changes(&self) -> bool {
        !self.changes.found.borrow().is_empty()
    }

    /// Another document gets in front, whose changes aren't known yet.
    pub(super) fn leave_changes(&self) {
        self.changes.found.take();
        self.changes.number.set(self.changes.number.get() + 1);
        self.changes.is_typed.set(false);
        self.changes.is_comparing.set(false);
    }

    /// A document is in front again. If its text in the last commit is known, there is nothing to wait for.
    pub(super) fn return_to_changes(&self) {
        if self.text_before().is_some() {
            self.compare();
        }
    }

    // ---- The window with the old lines

    /// After a click on a mark.
    pub(super) fn change_clicked(&self, line: usize) {
        if !self.compare_now() {
            return;
        }
        let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
        let is_here = |change: &Change| {
            change.new.contains(&line) || change.new.is_empty() && line == change.new.start.min(last)
        };
        let index = self.changes.found.borrow().iter().position(is_here);
        if let Some(index) = index {
            self.show_change(index);
        }
    }

    /// What was typed last may not be compared yet. Returns false if that takes longer, as the changes aren't at their
    /// lines until then.
    fn compare_now(&self) -> bool {
        if self.sci.len() <= AT_ONCE {
            self.compare();
        }
        let is_done = !self.changes.is_typed.get() && !self.changes.is_comparing.get();
        if !is_done {
            self.notify("The text is still being compared. Try again in a moment");
        }
        is_done
    }

    pub(super) fn go_to_change(&self, forward: bool) {
        if self.panel.has_focus() && (self.is_page_shown(Page::Changes) || self.is_page_shown(Page::Aside)) {
            return self.step_in_review(forward);
        }
        if self.is_blank() || self.view() == View::Preview {
            return;
        }
        if !self.compare_now() {
            return;
        }
        let line = self.sci.line_at(self.sci_caret().1);
        let index = {
            let found = self.changes.found.borrow();
            let count = found.len();
            if count == 0 {
                drop(found);
                return self.notify("Nothing changed in this file since the last commit");
            }
            if forward {
                found.iter().position(|change| change.new.start > line).unwrap_or(0)
            } else {
                found.iter().rposition(|change| change.new.start < line).unwrap_or(count - 1)
            }
        };
        self.leave_preview();
        self.reach_change(index);
        self.show_change(index);
    }

    /// Puts the caret on a change, and that into the middle.
    fn reach_change(&self, index: usize) {
        let Some(start) = self.changes.found.borrow().get(index).map(|change| change.new.start) else { return };
        let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
        let at = self.sci.line_range(start.min(last)).start;
        self.sci.select(at..at);
        self.scroll_around(at);
    }

    fn show_change(&self, index: usize) {
        let mut index = index;
        loop {
            let (count, change) = {
                let found = self.changes.found.borrow();
                let Some(change) = found.get(index).cloned() else { break };
                (found.len(), change)
            };
            let Some(before) = self.text_before() else { break };
            let lines: Vec<&str> = lines(&before).skip(change.old.start).take(change.old.len()).collect();
            let what = ["changed", "new", "deleted"][kind_of_change(&change)];
            let number = if change.new.is_empty() { change.old.len() } else { change.new.len() };
            let plural = if number == 1 { "" } else { "s" };
            let (name, size) = {
                let settings = self.settings.borrow();
                (settings.editor_font.name.clone(), settings.editor_font.size + settings.zoom)
            };
            let view = change_view::View {
                title: format!("{number} {what} line{plural}   {} of {count}", index + 1),
                lines,
                restore: if change.old.is_empty() { "Remove" } else { "Restore" },
                font: (if name.is_empty() { EDITOR_FONT } else { &name }, size),
            };
            let place = self.place_of_lines(&change.new);
            match change_view::show(self.hwnd, place, &self.menu_look(), &view) {
                Ok(Answer::Next) => index = (index + 1) % count,
                Ok(Answer::Previous) => index = (index + count - 1) % count,
                Ok(Answer::Restore) => {
                    self.restore(&change, &view.lines);
                    break;
                }
                Ok(Answer::Close) => break,
                Err(error) => {
                    self.notify(&format!("Can't show what was there before: {error}"));
                    break;
                }
            }
            if !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
                return;
            }
            self.reach_change(index);
        }
        if unsafe { IsWindow(Some(self.hwnd)) }.as_bool() && !self.is_asking() {
            self.focus_document();
        }
    }

    /// Where lines are on the screen, as far as they are in sight.
    fn place_of_lines(&self, lines: &Range<usize>) -> RECT {
        let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
        let row = |line: usize| {
            let at = self.sci.line_range(line.min(last)).end;
            self.sci.send(SCI_POINTYFROMPOSITION, 0, at as isize) as i32
        };
        let high = self.sci.send(SCI_TEXTHEIGHT, 0, 0) as i32;
        let mut client = RECT::default();
        let widths: isize = (0..=FOLD_MARGIN).map(|margin| self.sci.send(SCI_GETMARGINWIDTHN, margin, 0)).sum();
        unsafe {
            let _ = GetClientRect(self.sci.hwnd, &mut client);
        }
        // Deleted lines were above the one that is there now.
        let (first, end) = (row(lines.start), row(lines.end.saturating_sub(1).max(lines.start)) + high);
        let end = if lines.is_empty() { first + high } else { end };
        let bottom = client.bottom - high;
        let mut area = RECT {
            left: widths as i32,
            top: first.clamp(0, bottom.max(0)),
            right: client.right,
            bottom: end.clamp(high.min(client.bottom), client.bottom),
        };
        unsafe {
            MapWindowPoints(Some(self.sci.hwnd), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        area
    }

    /// Brings back the lines that were there before.
    fn restore(&self, change: &Change, lines: &[&str]) {
        if !self.can_type() {
            return;
        }
        let (count, len) = (self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize, self.sci.len());
        let start_of = |line: usize| if line < count { self.sci.line_range(line).start } else { len };
        let (start, end, eol) = (start_of(change.new.start), start_of(change.new.end), self.eol());
        let mut text: String = lines.iter().flat_map(|line| [line, eol]).collect();
        let starts_line = start == 0 || self.sci.text_in(start - 1..start) == eol[eol.len() - 1..];
        if !starts_line {
            // The last line has no end yet.
            text = format!("{eol}{}", text.strip_suffix(eol).unwrap_or(&text));
        } else if end == len && self.sci.line_range(count - 1).start != len {
            // It had none either.
            text.truncate(text.len() - if text.ends_with(eol) { eol.len() } else { 0 });
        }
        self.leave_preview();
        self.sci.replace(start..end, &text);
        self.sci.select(start..start);
        if self.sci.len() <= AT_ONCE {
            self.compare();
        }
    }

    /// Why Git can't be used here, although somebody said yes to it.
    pub(super) fn git_trouble(&self) -> Option<String> {
        self.changes.trouble.borrow().as_ref().map(|why| format!("Git can't be used here: {why}"))
    }

    // ---- The branch in the status bar

    pub(super) fn branch_name(&self) -> Option<String> {
        self.changes.repositories.borrow().first().map(|repository| repository.branch.clone())
    }

    /// Whether there is a branch, and not only a commit.
    pub(super) fn is_on_branch(&self) -> bool {
        let is_commit = |repository: &Repository| {
            repository.commit.as_ref().is_some_and(|commit| commit.starts_with(&repository.branch))
        };
        self.changes.repositories.borrow().first().is_some_and(|repository| !is_commit(repository))
    }

    /// Something isn't put aside anymore, before Git has said so.
    pub(super) fn is_gone(&self, root: &Path, id: &str) {
        let mut all = self.changes.repositories.borrow_mut();
        all.iter_mut().filter(|one| one.root == root).for_each(|one| one.asides.retain(|aside| aside.id != id));
        drop(all);
        self.list_again();
    }

    /// What was put aside in the repository that the panel shows, the last first.
    pub(super) fn asides(&self) -> Vec<Aside> {
        self.changes.repositories.borrow().first().map_or(Vec::new(), |repository| repository.asides.clone())
    }

    /// Whether there is a repository, also one that nobody said yes to yet.
    pub(super) fn has_repository(&self) -> bool {
        self.knows_changes() || self.may_trust_git()
    }

    /// Whether what changed in the folder can be listed.
    pub(super) fn knows_changes(&self) -> bool {
        !self.changes.repositories.borrow().is_empty()
    }

    /// Whether the status bar offers to use Git in this folder.
    pub(super) fn may_trust_git(&self) -> bool {
        self.settings.borrow().git && self.changes.asks_for.borrow().is_some()
    }

    /// The parts for Git in the status bar: what each says and does, and where it is. In a narrow window, there is only
    /// as much as there is room for.
    pub(super) fn branch_parts(&self) -> Vec<(String, u16, RECT)> {
        let look = self.menu_look();
        let start = self.end_of_openers();
        let end = self.status_places().last().map_or(self.client().right, |(_, part)| part.left);
        let texts = if self.may_trust_git() {
            vec![("Show Git changes…".to_string(), cmd::TRUST_GIT)]
        } else if self.changes.trouble.borrow().is_some() {
            vec![("Git can't be used here".to_string(), cmd::SHOW_CHANGES)]
        } else {
            let repositories = self.changes.repositories.borrow();
            let Some(repository) = repositories.first() else { return Vec::new() };
            let name = match repository.branch.char_indices().nth(40) {
                Some((end, _)) => format!("{}…", &repository.branch[..end]),
                None => repository.branch.clone(),
            };
            vec![(name, cmd::BRANCHES)]
        };
        let bottom = self.client().bottom;
        let top = bottom - look.scale(STATUS) + look.scale(1).max(1);
        let mut left = start;
        let place = |(text, command): (String, u16)| {
            let around = 2 * look.scale(BRANCH_PAD) + look.scale(BRANCH_ICON);
            let width = look.text_width(&text).min(look.scale(BRANCH_MOST)) + around;
            let area = RECT { left, top, right: left + width, bottom };
            left = area.right;
            (text, command, area)
        };
        texts.into_iter().map(place).take_while(|(_, _, area)| area.right <= end).collect()
    }

    pub(super) fn draw_branch(&self, dc: HDC) {
        let (look, theme) = (self.menu_look(), self.theme.get());
        let line = DT_SINGLELINE | DT_VCENTER;
        for (text, command, area) in self.branch_parts() {
            let is_lit = self.status_hot.get() == Some(command);
            let colour = if is_lit { theme.text } else { theme.muted };
            unsafe {
                if is_lit {
                    let brush = CreateSolidBrush(COLORREF(bgr(theme.hover) as u32));
                    FillRect(dc, &area, brush);
                    let _ = DeleteObject(brush.into());
                }
                let left = area.left + look.scale(BRANCH_PAD);
                let icon = RECT { left, right: left + look.scale(BRANCH_ICON), ..area };
                write(dc, icons::BRANCH, look.small_icons, icon, colour, line);
                let words = RECT { left: icon.right, right: area.right - look.scale(BRANCH_PAD), ..area };
                write(dc, &text, look.font(), words, colour, line | DT_END_ELLIPSIS);
            }
        }
    }
}

/// The place in the colours of a theme.
fn kind_of_change(change: &Change) -> usize {
    if change.old.is_empty() { 1 } else if change.new.is_empty() { 2 } else { 0 }
}

/// What a list says about a file to those who don't see its letter.
pub(super) fn word_of(state: State) -> &'static str {
    match state {
        State::Changed => "changed",
        State::Renamed => "renamed",
        State::New => "new",
        State::Deleted => "deleted",
    }
}

/// The place in the colours for a file, and the letter behind its name.
pub(super) fn look_of(state: State) -> (usize, &'static str) {
    match state {
        State::Changed => (0, "M"),
        State::Renamed => (0, "R"),
        State::New => (1, "N"),
        State::Deleted => (2, "D"),
    }
}

const _: () = assert!(CHANGES < FOLD_MARGIN);
