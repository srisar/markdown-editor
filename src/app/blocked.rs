//! What happens when a branch can't be used yet, as files with changes are in its way: a dialog says which, and a strip
//! on the page of the changes stays until the other branch is there. All changes can be put aside instead.
use std::collections::HashSet;

use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK, IDYES, MESSAGEBOX_RESULT};

use super::aside::offer_text;
use super::explorer::file_icon;
use super::panel::Page;
use super::*;
use crate::git::{self, Action, Blocking, Listed};
use crate::message::{self, Answer, File, Message};

/// The height of the strip at 96 dots per inch.
const STRIP: i32 = 34;

/// What the strip says, and its button.
pub(super) struct Strip {
    pub text: String,
    pub button: &'static str,
    /// Whether the button is what comes next.
    pub is_main: bool,
    /// Whether it is about what was put aside, and not about a branch.
    pub is_aside: bool,
}

/// Paths are whole and in small letters.
pub(super) struct Blocked {
    root: PathBuf,
    /// The branch that somebody wanted.
    branch: String,
    files: HashSet<String>,
    /// The files without a tick before, and those without one because of the strip.
    before: HashSet<String>,
    set: HashSet<String>,
}

impl Blocked {
    /// What has paths of files without a tick.
    pub(super) fn ticks(&mut self) -> [&mut HashSet<String>; 2] {
        [&mut self.before, &mut self.set]
    }
}

/// A file or a folder got another name. What has no tick has none under its new name, and none under the old one
/// either: if Git can't be told, the file is shown there as deleted.
pub(super) fn follow(paths: &mut HashSet<String>, from: &Path, to: &Path) {
    let new: Vec<String> = paths.iter().filter_map(|path| git::moved(path, from, to)).collect();
    // What was there before is something else.
    paths.retain(|path| git::moved(path, to, to).is_none());
    paths.extend(new);
}

/// The files without a tick once the strip is gone: as before, except for what somebody changed since then.
fn without_tick(before: &HashSet<String>, set: &HashSet<String>, now: &HashSet<String>) -> HashSet<String> {
    let all = before.iter().chain(set).chain(now);
    let is_without = |path: &&String| {
        let is_changed = now.contains(*path) != set.contains(*path);
        if is_changed { now } else { before }.contains(*path)
    };
    all.filter(is_without).cloned().collect()
}

/// What the strip says while this many files are left.
fn strip_text(left: usize, branch: &str) -> String {
    match left {
        0 => format!("Nothing is in the way of {branch} anymore."),
        1 => format!("1 file is in the way of {branch}. Commit or discard it."),
        _ => format!("{left} files are in the way of {branch}. Commit or discard them."),
    }
}

/// What the dialog says about the button that puts all aside. `all` is how many files changed, if that is known.
/// Without a branch, there is none to come back to.
fn aside_note(blocking: usize, all: Option<usize>, branch: Option<&str>) -> String {
    let only = if blocking == 1 { "this one" } else { &format!("these {blocking}") };
    match all.filter(|all| *all > blocking) {
        Some(all) => {
            let of = branch.map_or(String::new(), |branch| format!(" of {branch}"));
            format!("“Put aside” keeps all {all} changed files{of} for later, not only {only}.")
        }
        None => {
            let until = branch.map_or(String::new(), |branch| format!(", until you are back on {branch}"));
            format!("“Put aside” keeps all your changes for later{until}.")
        }
    }
}

impl App {
    /// Asks or says something in the look of the program.
    pub(super) fn ask_about(&self, message: &Message) -> Answer {
        message::ask(self.hwnd, self.menu_look(), message).unwrap_or_else(|error| {
            self.notify(&format!("{}: {}", message.title, error.message()));
            Answer::Button(IDCANCEL)
        })
    }

    /// Says that something didn't work, and why.
    pub(super) fn say_why(&self, title: &str, icon: &'static str, first: &str, text: &str) {
        let buttons = [(IDOK, "OK")];
        self.ask_about(&Message { title, icon, first, text, files: &[], note: "", buttons: &buttons, main: IDOK });
    }

    /// Says which files are in the way of a branch, and goes to them if that is wanted.
    pub(super) fn say_blocked(&self, root: PathBuf, branch: &str, blocking: &[Blocking]) {
        let of = |file: &Blocking| File { name: file.name.clone(), icon: file_icon(&file.path), lines: file.lines };
        let files: Vec<File> = blocking.iter().map(of).collect();
        let text = match files.len() {
            1 => "Switching would overwrite your changes in this file:".to_string(),
            count => format!("Switching would overwrite your changes in these {count} files:"),
        };
        let is_shown = self.panel.review.root().as_ref() == Some(&root);
        let all = is_shown.then(|| self.panel.review.count());
        let here = self.branch_name().filter(|_| is_shown && self.is_on_branch());
        let note = aside_note(files.len(), all, here.as_deref());
        let buttons: [(MESSAGEBOX_RESULT, &str); 3] =
            [(IDYES, "Put aside and switch"), (IDOK, "Show changes"), (IDCANCEL, "Close")];
        let answer = self.ask_about(&Message {
            title: "Can't switch branch",
            icon: icons::BRANCH,
            first: branch,
            text: &text,
            files: &files,
            note: &note,
            buttons: &buttons,
            main: IDYES,
        });
        if answer == Answer::Button(IDYES) {
            // Something can have been typed since then.
            return self.switch_to(root, Action::PutAside(branch.to_string()));
        }
        let chosen = match answer {
            Answer::File(index) => blocking.get(index),
            Answer::Button(IDOK) => blocking.first(),
            // A strip that is there already says what is true now.
            _ if self.is_blocked(branch) => None,
            _ => return,
        };
        if self.panel.review.root().as_ref() != Some(&root) {
            // Meanwhile, a file of another repository came to the front, and the page is about that one.
            if let Some(file) = chosen {
                self.open_file(&file.path);
            }
            return;
        }
        self.set_blocked(root, branch, blocking);
        if let Some(file) = chosen {
            self.show_changes_of(&file.path);
        }
    }

    fn is_blocked(&self, branch: &str) -> bool {
        self.blocked().is_some_and(|(own, _)| own == branch)
    }

    /// The branch that can't be used yet, and how many files are still in its way.
    pub(super) fn blocked(&self) -> Option<(String, usize)> {
        let review = &self.panel.review;
        let blocked = review.blocked.borrow();
        let own = blocked.as_ref().filter(|own| review.root().as_ref() == Some(&own.root))?;
        Some((own.branch.clone(), review.count_of(&own.files)))
    }

    /// The strip above the files, if there is one.
    pub(super) fn strip(&self) -> Option<Strip> {
        if self.panel.page.get() != Page::Changes {
            return None;
        }
        if let Some((branch, left)) = self.blocked() {
            let text = strip_text(left, &branch);
            return Some(Strip { text, button: "Switch again", is_main: left == 0, is_aside: false });
        }
        let text = offer_text(&self.aside_here()?);
        Some(Strip { text, button: "Bring back", is_main: true, is_aside: true })
    }

    pub(super) fn strip_height(&self) -> i32 {
        if self.strip().is_some() { self.scale(STRIP) } else { 0 }
    }

    /// A click on the button of the strip.
    pub(super) fn use_strip(&self) {
        if self.blocked().is_some() {
            self.switch_again();
        } else if let Some(aside) = self.aside_here() {
            self.bring_back(&aside, false);
        }
    }

    /// A click on the cross of the strip.
    pub(super) fn close_strip(&self) {
        if self.blocked().is_some() {
            return self.end_blocked();
        }
        self.forget_offer();
    }

    /// Puts the files in the way first, and ticks only them.
    fn set_blocked(&self, root: PathBuf, branch: &str, blocking: &[Blocking]) {
        self.forget_blocked();
        let files: HashSet<String> = blocking.iter().map(|file| git::lower(&file.path)).collect();
        let review = &self.panel.review;
        let (before, set) = review.tick_only(&files);
        review.blocked.replace(Some(Blocked { root, branch: branch.to_string(), files, before, set }));
        self.list_again();
        self.arrange();
    }

    /// Takes the strip away. The ticks are as before.
    pub(super) fn end_blocked(&self) {
        if self.forget_blocked() {
            self.list_again();
            self.arrange();
        }
    }

    fn forget_blocked(&self) -> bool {
        let review = &self.panel.review;
        let Some(own) = review.blocked.take() else { return false };
        let now = review.unticked.take();
        review.unticked.replace(without_tick(&own.before, &own.set, &now));
        true
    }

    /// Another program can have gone to the branch. Returns whether the strip is gone.
    pub(super) fn forget_reached(&self) -> bool {
        let is_reached = self.branch_name().is_some_and(|branch| self.is_blocked(&branch));
        is_reached && self.forget_blocked()
    }

    pub(super) fn is_in_the_way(&self, file: &Listed) -> bool {
        let blocked = self.panel.review.blocked.borrow();
        blocked.as_ref().is_some_and(|own| file.is_one_of(&own.root, &own.files))
    }

    fn switch_again(&self) {
        let root = self.panel.review.root();
        if let (Some((branch, _)), Some(root)) = (self.blocked(), root) {
            self.switch_to(root, Action::Switch(branch));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_counts_what_is_left() {
        assert_eq!(strip_text(2, "a/b"), "2 files are in the way of a/b. Commit or discard them.");
        assert_eq!(strip_text(1, "a/b"), "1 file is in the way of a/b. Commit or discard it.");
        assert_eq!(strip_text(0, "a/b"), "Nothing is in the way of a/b anymore.");
    }

    #[test]
    fn the_dialog_says_what_is_put_aside() {
        let all = aside_note(2, Some(8), Some("main"));
        assert_eq!(all, "“Put aside” keeps all 8 changed files of main for later, not only these 2.");
        assert!(aside_note(1, Some(2), Some("main")).ends_with("not only this one."));
        let same = "“Put aside” keeps all your changes for later, until you are back on main.";
        assert_eq!([Some(2), None].map(|all| aside_note(2, all, Some("main"))), [same, same]);
        // Another repository can be in front by now, or there is no branch.
        assert_eq!(aside_note(2, None, None), "“Put aside” keeps all your changes for later.");
    }

    #[test]
    fn a_new_name_has_no_tick_either() {
        let followed = |names: &[&str], from: &str, to: &str| -> Vec<String> {
            let mut paths = names.iter().map(|name| name.to_string()).collect();
            follow(&mut paths, Path::new(from), Path::new(to));
            let mut paths: Vec<String> = paths.into_iter().collect();
            paths.sort();
            paths
        };
        assert_eq!(followed(&["c:\\a", "c:\\x"], "C:\\a", "C:\\b"), ["c:\\a", "c:\\b", "c:\\x"]);
        // `a` is from an earlier name of the file, which has a tick by now.
        assert_eq!(followed(&["c:\\a"], "C:\\b", "C:\\a"), Vec::<String>::new());
        assert_eq!(followed(&["c:\\a\\x"], "C:\\a", "C:\\A"), ["c:\\a\\x"]);
    }

    #[test]
    fn the_ticks_come_back() {
        let of = |names: &str| -> HashSet<String> { names.split_whitespace().map(str::to_string).collect() };
        assert_eq!(without_tick(&of("b"), &of("b c"), &of("b c")), of("b"));
        // The tick of `a` was taken out meanwhile, and `c` got one again.
        assert_eq!(without_tick(&of("b"), &of("b c d"), &of("a b d")), of("a b"));
        // `b` is in the way: it had no tick before, and was ticked because of that.
        assert_eq!(without_tick(&of("b"), &of("c"), &of("c")), of("b"));
    }
}
