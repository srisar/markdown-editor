//! What the tree knows of the drive: folders are read when they open, and again when other programs change them.
use super::*;

/// A folder that is being read.
#[derive(Clone, Copy, Default)]
pub(super) struct Reading {
    /// Whether to read it once more after that, as it may be another one by now.
    is_again: bool,
    /// Whether what comes is older than something that was done here, and must not be shown.
    is_old: bool,
    /// Whether nobody asked for it, so that trouble with it isn't told.
    is_quiet: bool,
}

impl App {
    /// Reads a folder for something that was done here.
    pub(super) fn read_folder(&self, folder: PathBuf) {
        self.start_reading(folder, false);
    }

    /// Reads a folder, as other programs may have changed it.
    fn read_again(&self, folder: PathBuf) {
        self.start_reading(folder, true);
    }

    fn start_reading(&self, folder: PathBuf, is_quiet: bool) {
        let panel = &self.explorer;
        if let Some(reading) = panel.reading.borrow_mut().get_mut(&folder) {
            // Two at a time could answer in the wrong order.
            reading.is_again = true;
            reading.is_old |= !is_quiet;
            reading.is_quiet &= is_quiet;
            return;
        }
        panel.reading.borrow_mut().insert(folder.clone(), Reading { is_quiet, ..Default::default() });
        folder::read_later(self.hwnd, WM_FOLDER_READ, panel.number.get(), folder);
    }

    /// Reads open folders of which nothing is known. What is being read already is new enough for that.
    pub(super) fn read_new(&self, mut folders: Vec<PathBuf>) {
        folders.retain(|folder| !self.explorer.reading.borrow().contains_key(folder));
        for folder in folders {
            self.read_folder(folder);
        }
    }

    pub(in crate::app) fn folder_was_read(&self, read: folder::Read) {
        let panel = &self.explorer;
        if read.number != panel.number.get() {
            return;
        }
        let reading = panel.reading.borrow_mut().remove(&read.folder).unwrap_or_default();
        if reading.is_again {
            self.start_reading(read.folder.clone(), reading.is_quiet);
        }
        if reading.is_old {
            return;
        }
        let is_root = panel.tree.borrow().as_ref().is_some_and(|tree| tree.root() == read.folder);
        match read.entries {
            Ok(entries) => {
                if is_root {
                    // Not before, as one that can't be read is of no use there.
                    self.settings.borrow_mut().add_recent_folder(&read.folder.to_string_lossy());
                }
                // The folder is there again.
                let is_back = is_root && !panel.trouble.take().is_empty();
                let (mut is_other, mut unread) = (false, Vec::new());
                if let Some(tree) = panel.tree.borrow_mut().as_mut() {
                    is_other = tree.fill(&read.folder, entries);
                    if is_other {
                        // Those in other folders were asked for already.
                        unread = tree.unread();
                        unread.retain(|folder| folder.parent() == Some(&read.folder));
                    }
                }
                if is_other || is_back {
                    self.list_rows(None);
                }
                self.read_new(unread);
                if is_back {
                    self.check_folder();
                }
            }
            Err(error) if is_root => self.lose_folder(&error, reading.is_quiet),
            Err(error) => {
                if !reading.is_quiet {
                    self.notify(&format!("Can't read {}: {error}", read.folder.display()));
                    if let Some(tree) = panel.tree.borrow_mut().as_mut() {
                        tree.close(&read.folder);
                    }
                    panel.wanted.take();
                    self.list_rows(None);
                }
                if let Some(above) = read.folder.parent() {
                    // It may be gone, and then its row has to go, too.
                    self.read_again(above.to_path_buf());
                }
            }
        }
        if is_root && !self.is_blank() {
            // Files that come later mustn't take the keyboard from the text.
            panel.want_focus(false);
        }
        self.reveal_wanted();
    }

    /// The folder of the panel can't be read.
    fn lose_folder(&self, error: &io::Error, is_quiet: bool) {
        let panel = &self.explorer;
        let is_gone = error.kind() == io::ErrorKind::NotFound;
        let trouble = if is_gone { "This folder isn't there any more" } else { "This folder can't be read" };
        panel.wanted.take();
        // With another name, it would still be watched, in place of one that comes here later.
        panel.watch.take();
        self.end_finding();
        if !is_quiet && let Some(tree) = panel.tree.borrow().as_ref() {
            self.notify(&format!("Can't read {}: {error}", tree.root().display()));
        }
        if *panel.trouble.borrow() != trouble {
            *panel.trouble.borrow_mut() = trouble.to_string();
            self.list_rows(None);
        }
    }

    /// Selects the file that was asked for, unless a folder above it is still being read.
    fn reveal_wanted(&self) {
        let panel = &self.explorer;
        let Some(path) = panel.wanted.take() else { return };
        let is_early = panel.reading.borrow().keys().any(|folder| tree::moved(&path, folder, folder).is_some());
        if is_early {
            panel.wanted.replace(Some(path));
        } else {
            self.reveal(path, false);
        }
    }

    // ---- Other programs

    /// Has Windows tell what happens in the folder.
    pub(super) fn watch_folder(&self) {
        let panel = &self.explorer;
        let root = panel.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf());
        let watch = root.and_then(|root| folder::watch(self.hwnd, WM_FOLDER_CHANGED, panel.number.get(), root));
        panel.watch.replace(watch);
    }

    pub(in crate::app) fn folder_changed(&self, changed: folder::Changed) {
        let panel = &self.explorer;
        if changed.number != panel.number.get() {
            return;
        }
        self.ask_git_later();
        // The search finds hidden files, too, if they are shown.
        let shows_hidden = self.settings.borrow().explorer_hidden;
        if changed.changes.as_ref().is_some_and(|changes| changes.is_all || changes.is_seen || shows_hidden) {
            self.find_again();
        }
        let folders = match (&changed.changes, panel.tree.borrow().as_ref()) {
            (Some(changes), Some(tree)) => tree.touched(changes),
            // Perhaps the folder itself is gone.
            (None, Some(tree)) => {
                panel.watch.take();
                vec![tree.root().to_path_buf()]
            }
            (_, None) => return,
        };
        for folder in folders {
            self.read_again(folder);
        }
    }

    /// The window comes to the front. Not every drive tells of changes, and none that the folder itself is gone.
    pub(in crate::app) fn check_folder(&self) {
        let panel = &self.explorer;
        let folders = match panel.tree.borrow().as_ref() {
            Some(tree) if panel.trouble.borrow().is_empty() => tree.shown(),
            Some(tree) => vec![tree.root().to_path_buf()],
            None => return,
        };
        if panel.watch.borrow().is_none() {
            self.watch_folder();
        }
        for folder in folders {
            self.read_again(folder);
        }
        self.find_again();
    }

    /// The row to begin with, so that the rows in sight stay where they are when others come or go above them.
    pub(super) fn first_row_in(&self, rows: &[Row]) -> usize {
        let panel = &self.explorer;
        let first = panel.list.scroll().first;
        let before = panel.rows.borrow().get(first).filter(|_| first > 0).map(|row| row.path.clone());
        before.and_then(|path| tree::position(rows, &path)).unwrap_or(first)
    }
}
