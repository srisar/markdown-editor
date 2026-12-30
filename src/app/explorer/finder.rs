//! Finding a file by its name: a box at the top of the panel, and the files that fit in place of the tree.
use std::time::{Duration, Instant};

use mdcore::file_search::Files;
use windows::Win32::UI::Controls::EM_SETSEL;

use super::changing::is_silent;
use super::*;
use crate::folder::{MOST, Walk};
use crate::picker::{keep_steady, paint_cue};

/// Sizes at 96 dots per inch: how high the frame of the box is, and the room for the icon in it.
const BOX: i32 = 28;
pub(super) const ICON: i32 = 28;

const CUE: &str = "Name of a file";

/// Only after this time, the panel says that it takes a while.
const PATIENCE: Duration = Duration::from_millis(200);

pub(super) struct Finder {
    pub edit: HWND,
    is_open: Cell<bool>,
    /// All files. `None` until the folders were looked through.
    files: RefCell<Option<Files>>,
    walk: RefCell<Option<Walk>>,
    /// Whether there were changes since the walk began.
    is_again: Cell<bool>,
    /// What was selected in the tree before.
    back: RefCell<Option<PathBuf>>,
    start: Cell<Option<Instant>>,
}

impl Finder {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<Finder> {
        let style = WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let none = WINDOW_EX_STYLE(0);
        let edit = unsafe {
            CreateWindowExW(none, w!("EDIT"), None, style, 0, 0, 0, 0, Some(panel), None, Some(instance), None)?
        };
        let _ = unsafe { SetWindowSubclass(edit, Some(finder_procedure), 1, 0) };
        keep_steady(edit);
        Ok(Finder {
            edit,
            is_open: Cell::default(),
            files: RefCell::default(),
            walk: RefCell::default(),
            is_again: Cell::default(),
            back: RefCell::default(),
            start: Cell::default(),
        })
    }

    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }

    /// Whether files are being looked for by some letters.
    pub fn has_letters(&self) -> bool {
        self.is_open() && !Dialog::text_of(self.edit).trim().is_empty()
    }

    /// The files that fit, the best ones first.
    pub fn rows(&self, root: &Path) -> Vec<Row> {
        let files = self.files.borrow();
        let Some(files) = files.as_ref() else { return Vec::new() };
        let row = |file| Row { path: root.join(files.path(file)), depth: 0, is_folder: false, is_open: false };
        files.find(&Dialog::text_of(self.edit)).into_iter().map(row).collect()
    }

    /// Why there are no rows.
    pub fn message(&self) -> &'static str {
        match self.files.borrow().as_ref() {
            Some(files) if files.is_empty() => "There are no files",
            Some(_) => "No file has this in its name",
            None if self.start.get().is_some_and(|start| start.elapsed() >= PATIENCE) => "Looking for files…",
            None => "",
        }
    }

    /// What was typed doesn't belong to the next folder.
    pub fn forget(&self) {
        unsafe {
            let _ = SetWindowTextW(self.edit, w!(""));
        }
    }
}

extern "system" fn finder_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.explorer.finder.edit == edit)
        .and_then(|app| app.finder_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(edit, message, wparam, lparam) })
}

impl App {
    /// Asks for the name of a file, and shows all files until there are letters.
    pub(in crate::app) fn start_finding(&self) {
        let panel = &self.explorer;
        if self.shows_guide() {
            return;
        }
        if !self.has_folder() {
            return self.notify("Open a folder first, to find a file in it");
        }
        self.end_naming();
        if self.explorer_width() == 0 {
            self.show_explorer(true);
        }
        if self.explorer_width() == 0 {
            return;
        }
        if self.needs_folder() {
            return self.notify(&panel.trouble.borrow());
        }
        if !panel.finder.is_open.get() {
            panel.finder.back.replace(panel.list.selected().map(|row| panel.rows.borrow()[row].path.clone()));
            panel.finder.is_open.set(true);
            panel.finder.start.set(Some(Instant::now()));
            unsafe {
                SetTimer(Some(panel.hwnd), 1, PATIENCE.as_millis() as u32, None);
            }
            let _ = name_window(panel.finder.edit, CUE);
            self.walk(Duration::ZERO);
            self.list_rows(None);
        }
        panel.focus();
        unsafe {
            SendMessageW(panel.finder.edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }

    /// Goes back to the tree. Returns false if no file was looked for.
    pub(super) fn end_finding(&self) -> bool {
        let (panel, finder) = (&self.explorer, &self.explorer.finder);
        if !finder.is_open.replace(false) {
            return false;
        }
        finder.walk.take();
        finder.files.take();
        finder.is_again.set(false);
        let back = finder.back.take();
        self.list_rows(back.as_deref());
        unsafe {
            if GetFocus() == finder.edit {
                panel.focus();
            }
            let _ = ShowWindow(finder.edit, SW_HIDE);
        }
        panel.redraw();
        true
    }

    fn walk(&self, delay: Duration) {
        let panel = &self.explorer;
        let root = panel.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf());
        let Some(root) = root else { return };
        let shows_hidden = self.settings.borrow().explorer_hidden;
        let walk = folder::walk_later(self.hwnd, WM_FOLDER_WALKED, panel.number.get(), root, shows_hidden, delay);
        panel.finder.walk.replace(Some(walk));
    }

    /// There may be other files now.
    pub(super) fn find_again(&self) {
        let finder = &self.explorer.finder;
        if !finder.is_open() {
        } else if finder.walk.borrow().is_some() {
            finder.is_again.set(true);
        } else {
            self.walk(Duration::ZERO);
        }
    }

    pub(in crate::app) fn folder_was_walked(&self, walked: folder::Walked) {
        let (panel, finder) = (&self.explorer, &self.explorer.finder);
        if walked.number != panel.number.get() || !finder.is_open() {
            return;
        }
        finder.walk.take();
        let is_cut = walked.files.is_cut;
        let before = finder.files.replace(Some(walked.files));
        if is_cut && before.is_none_or(|files| !files.is_cut) {
            self.notify(&format!("This folder has too many files. Only the first {MOST} are looked at"));
        }
        self.list_rows(None);
        if finder.is_again.take() {
            // While a program makes one file after another, most of the time is left for other things.
            self.walk((5 * walked.time).max(Duration::from_millis(500)));
        }
    }

    pub(super) fn finder_waited(&self) {
        let _ = unsafe { KillTimer(Some(self.explorer.hwnd), 1) };
        self.explorer.redraw();
    }

    /// The letters in the box are others.
    pub(super) fn finder_typed(&self) {
        let panel = &self.explorer;
        if !panel.finder.is_open() {
            return;
        }
        self.list_rows(None);
        let first = if panel.finder.has_letters() && !panel.rows.borrow().is_empty() { 0 } else { usize::MAX };
        panel.list.at_once(|| panel.list.ask(LB_SETCURSEL, first, 0));
        panel.list.scroll_to(0);
    }

    /// Where the frame of the box is in the panel.
    pub(super) fn find_frame(&self) -> RECT {
        let (edge, top) = (self.scale(EDGE), self.tab_row_height() + self.scale(EDGE + 2));
        RECT { left: edge, top, right: self.explorer.size().0 - edge, bottom: top + self.scale(BOX) }
    }

    /// Puts the box into its frame. Returns how much room it takes from the rows.
    pub(super) fn place_find_box(&self) -> i32 {
        let finder = &self.explorer.finder;
        if !finder.is_open() {
            return 0;
        }
        let (frame, line) = (self.find_frame(), self.menu_look().text_height());
        let (left, right) = (frame.left + self.scale(ICON), frame.right - self.scale(8));
        let top = (frame.top + frame.bottom - line) / 2;
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(finder.edit, None, left, top, (right - left).max(0), line, flags);
        }
        frame.bottom - self.tab_row_height()
    }

    /// The folder of a file below that of the panel. `None` if it isn't in another one.
    pub(in crate::app) fn folder_in_tree(&self, path: &Path) -> Option<String> {
        let tree = self.explorer.tree.borrow();
        let folder = path.parent()?.strip_prefix(tree.as_ref()?.root()).ok()?;
        (!folder.as_os_str().is_empty()).then(|| folder.to_string_lossy().into_owned())
    }

    /// Keys for the files that were found. Returns false for those that write in the box.
    pub(super) fn finder_key(&self, key: VIRTUAL_KEY) -> bool {
        let panel = &self.explorer;
        let (count, page) = (panel.rows.borrow().len(), panel.list.scroll().page.max(1));
        let selected = panel.list.selected();
        let row = match key {
            VK_ESCAPE => return self.end_finding(),
            VK_RETURN => {
                if let Some(row) = selected {
                    self.use_row(row);
                }
                return true;
            }
            VK_DOWN => selected.map_or(0, |row| row + 1),
            VK_NEXT => selected.map_or(0, |row| row + page),
            VK_UP => selected.unwrap_or(0).saturating_sub(1),
            VK_PRIOR => selected.unwrap_or(0).saturating_sub(page),
            _ => return false,
        };
        if count > 0 {
            self.select_row(row.min(count - 1));
        }
        true
    }

    fn finder_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let edit = self.explorer.finder.edit;
        match message {
            WM_KEYDOWN => {
                let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
                // Both together are AltGr, which is for letters on some keyboards.
                let has_control = down(VK_CONTROL) && !down(VK_MENU);
                self.notify("");
                match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_A if has_control => unsafe {
                        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    },
                    VK_BACK if has_control => self.find.delete_word(edit),
                    key if self.finder_key(key) => {}
                    _ => return None,
                }
            }
            WM_CHAR if is_silent(wparam) => {}
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, self.hwnd, &self.menu_look(), lparam);
            }
            WM_PAINT => {
                let done = unsafe { DefSubclassProc(edit, message, wparam, lparam) };
                paint_cue(edit, CUE, &self.menu_look());
                return Some(done);
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                let done = unsafe { DefSubclassProc(edit, message, wparam, lparam) };
                // The frame shows where the keyboard is.
                self.explorer.redraw();
                return Some(done);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
