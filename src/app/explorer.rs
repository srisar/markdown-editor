//! The panel with the files of a folder, beside the text.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use mdcore::explorer::{self as tree, Found, Row, Tree};
use mdcore::languages::kind_by_name;
use mdcore::minimap::Scroll;
use windows::Win32::UI::Controls::ODS_SELECTED;

use super::changes::look_of;
use super::panel::Page;
use super::tab_bar::{Skin, dot_colour, draw_row, show_in_folder};
use super::*;
use crate::canvas::{Canvas, Round, mix};
use crate::folder::{self, Watch};
use crate::folder_box::{self, Place};
use crate::gloss::{Behind, Button, EDGE, ROUND};
use crate::motion::{self, Picture, WM_FRAME};
use crate::picker::name_window;
use crate::tip::Tip;

mod changing;
mod finder;
mod reading;

use changing::{NameBox, folder_of, name_frame};
use finder::Finder;
use reading::Reading;

/// Sizes at 96 dots per inch: the least width of the panel, what is left for the text, and how much of the inner edge
/// can be dragged.
const LEAST: i32 = 140;
const TEXT: i32 = 320;
const GRIP: i32 = 4;
const ROW: i32 = 24;
/// How much further in the files of a folder are than the folder.
const STEP: i32 = 14;
const ARROW: i32 = 18;
const ICON: i32 = 21;
/// Between the icon and the name.
const GAP: i32 = 3;
/// The button in the header.
const MORE: i32 = 24;
/// Before the name of the folder, and around the text in an empty panel.
const PAD: i32 = 12;

/// How long the rows of a folder may take to come and still slide in. The first time, a drive can be slow.
const LATE: Duration = Duration::from_secs(3);
/// How far the mouse may move between two fast clicks on the same row, in pixels.
const SAME_PLACE: i32 = 4;

/// What can be clicked besides the rows.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The name of the folder, which only has a tip.
    Name,
    /// The button for a new file.
    New,
    /// The button for finding a file.
    Find,
    More,
    /// The button for opening a folder, while there is none.
    Open,
    /// The edge towards the text, for the width.
    Edge,
}

pub(super) struct Explorer {
    pub hwnd: HWND,
    pub list: RowList,
    tip: Tip,
    /// Where the name of something new is typed, or another name.
    name: NameBox,
    finder: Finder,
    /// Whether it is wanted. There can be no room for it.
    is_shown: Cell<bool>,
    tree: RefCell<Option<Tree>>,
    rows: RefCell<Vec<Row>>,
    /// Why there are no rows.
    trouble: RefCell<String>,
    /// Counts the folders that were opened, so that what is read of one doesn't end up in the next.
    number: Cell<usize>,
    /// The folders that are being read.
    reading: RefCell<HashMap<PathBuf, Reading>>,
    /// Tells what other programs do in the folder. There is none if Windows can't tell.
    watch: RefCell<Option<Watch>>,
    /// The file to show once the folders above it were read.
    wanted: RefCell<Option<PathBuf>>,
    /// The file in use and those that aren't saved, in small letters.
    current: RefCell<Option<String>>,
    unsaved: RefCell<Vec<String>>,
    /// Whether a message about the tabs is on its way.
    is_late: Cell<bool>,
    hot: Cell<Option<Part>>,
    pressed: Cell<Option<Part>>,
    /// How far from the edge the mouse took it.
    grip: Cell<i32>,
    /// Whether the list had the keyboard when another window came to the front.
    had_focus: Cell<bool>,
    /// Whether the keyboard goes to the list as soon as it has rows.
    wants_focus: Cell<bool>,
    /// The folder that somebody opened or closed just now. Its rows slide.
    folded: RefCell<Option<(PathBuf, Instant)>>,
    /// The last row that was clicked, with the place and the time.
    last_press: RefCell<Option<(PathBuf, (i32, i32), Instant)>>,
}

impl Explorer {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<Explorer> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykExplorer"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let none = WINDOW_EX_STYLE(0);
            let hwnd = CreateWindowExW(
                none, w!("StrykExplorer"), w!(""), WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            Ok(Explorer {
                hwnd,
                list: RowList::new(hwnd, instance, Some(list_procedure))?,
                tip: Tip::new(hwnd),
                name: NameBox::new(hwnd, instance)?,
                finder: Finder::new(hwnd, instance)?,
                is_shown: Cell::default(),
                tree: RefCell::default(),
                rows: RefCell::default(),
                trouble: RefCell::default(),
                number: Cell::default(),
                reading: RefCell::default(),
                watch: RefCell::default(),
                wanted: RefCell::default(),
                current: RefCell::default(),
                unsaved: RefCell::default(),
                is_late: Cell::default(),
                hot: Cell::default(),
                pressed: Cell::default(),
                grip: Cell::default(),
                had_focus: Cell::default(),
                wants_focus: Cell::default(),
                folded: RefCell::default(),
                last_press: RefCell::default(),
            })
        }
    }

    pub fn set_look(&self, look: &menu::Look) {
        self.tip.set_look(look);
        self.list.bar.set_look(look.theme(), back(look));
        self.list.set_row_height(look.scale(ROW));
        for edit in [self.name.edit, self.finder.edit] {
            unsafe { SendMessageW(edit, WM_SETFONT, Some(WPARAM(look.font().0 as usize)), Some(LPARAM(1))) };
        }
        self.redraw();
    }

    pub fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
        self.list.redraw();
    }

    pub fn has_focus(&self) -> bool {
        self.is_part(unsafe { GetFocus() })
    }

    /// The folder that is shown.
    pub fn root(&self) -> Option<PathBuf> {
        self.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf())
    }

    /// The boxes for the name of a file to find, and for the new name of one.
    pub fn text_boxes(&self) -> [HWND; 2] {
        [self.finder.edit, self.name.edit]
    }

    /// Whether the keyboard works in the panel when it is in this window.
    pub fn is_part(&self, window: HWND) -> bool {
        [self.list.hwnd, self.name.edit, self.finder.edit].contains(&window)
    }

    /// Where the keyboard works in the panel at the moment.
    fn target(&self) -> HWND {
        if self.name.is_open() {
            self.name.edit
        } else if self.finder.is_open() {
            self.finder.edit
        } else {
            self.list.hwnd
        }
    }

    pub fn remember_focus(&self) {
        self.had_focus.set(self.has_focus());
    }

    /// Gives the keyboard back to the list. Returns false if that didn't have it.
    pub fn restore_focus(&self) -> bool {
        let is_back = self.had_focus.take() && unsafe { IsWindowVisible(self.target()) }.as_bool();
        if is_back {
            self.focus();
        }
        is_back
    }

    fn focus(&self) {
        unsafe {
            let _ = SetFocus(Some(self.target()));
        }
    }

    /// Whether the files get the keyboard as soon as there are some.
    pub fn want_focus(&self, wants: bool) {
        self.wants_focus.set(wants);
    }

    fn size(&self) -> (i32, i32) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        (client.right, client.bottom)
    }
}

/// The colour behind the rows.
fn back(look: &menu::Look) -> u32 {
    look.theme().bar
}

/// To compare paths, as Windows doesn't tell small letters from large ones.
fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn icon_of(row: &Row) -> &'static str {
    if row.is_folder {
        return if row.is_open { icons::FOLDER_OPEN } else { icons::OPEN };
    }
    file_icon(&row.path)
}

pub(super) fn file_icon(path: &Path) -> &'static str {
    match kind_by_name(path) {
        _ if insert::is_picture(path) => icons::PICTURE,
        Some(kind) => icons::of_kind(kind),
        None => icons::NEW,
    }
}

/// What screen readers say.
fn spoken(row: &Row) -> String {
    if row.path.file_name() == Some(OsStr::new(tree::NEW)) {
        return if row.is_folder { "New folder" } else { "New file" }.into();
    }
    match (row.is_folder, row.is_open) {
        (true, true) => format!("{}, open folder", row.name()),
        (true, false) => format!("{}, closed folder", row.name()),
        _ => row.name().into_owned(),
    }
}

/// Whether a file is text, by its start.
fn starts_as_text(path: &Path) -> io::Result<bool> {
    let mut start = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(std::fs::File::open(path)?, 8192), &mut start)?;
    Ok(text::is_text(&start))
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.explorer.hwnd == hwnd)
        .and_then(|app| app.explorer_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

extern "system" fn list_procedure(
    list: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.explorer.list.hwnd == list)
        .and_then(|app| app.tree_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(list, message, wparam, lparam) })
}

impl App {
    // ---- The panel

    /// How wide the panel is, or 0 without one. While it slides, this is where it goes.
    pub(super) fn explorer_width(&self) -> i32 {
        if self.explorer.is_shown.get() { self.wide_explorer() } else { 0 }
    }

    /// How much of the panel can be seen now, as it may be on its way.
    pub(super) fn explorer_room(&self) -> i32 {
        self.sliding.explorer.get().map_or_else(|| self.explorer_width(), |slide| slide.part_of(self.wide_explorer()))
    }

    /// How wide it would be, or 0 if there can't be one.
    fn wide_explorer(&self) -> i32 {
        if self.shows_guide() {
            return 0;
        }
        let wanted = self.scale(self.settings.borrow().explorer_width);
        tree::width(wanted, self.client().right, self.scale(LEAST), self.scale(TEXT))
    }

    pub(super) fn is_explorer_right(&self) -> bool {
        self.settings.borrow().explorer_side == Side::Right
    }

    /// Whether it is shown, or `None` where there can't be one.
    pub(super) fn explorer_state(&self) -> Option<bool> {
        (!self.shows_guide()).then(|| self.explorer.is_shown.get())
    }

    /// Gives the keyboard to the files if there are any in sight, or else as soon as there are some. Returns false if
    /// not.
    pub(super) fn focus_files(&self) -> bool {
        let has_rows = self.explorer_width() > 0 && !self.explorer.rows.borrow().is_empty();
        if has_rows {
            self.explorer.focus();
        }
        self.explorer.want_focus(!has_rows);
        has_rows
    }

    /// What the opened folder is called.
    pub(super) fn folder_name(&self) -> Option<String> {
        let tree = self.explorer.tree.borrow();
        let root = tree.as_ref()?.root();
        Some(root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned())
    }

    pub(super) fn folder_root(&self) -> Option<PathBuf> {
        self.explorer.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf())
    }

    pub(super) fn has_folder(&self) -> bool {
        self.explorer.tree.borrow().is_some()
    }

    /// Whether the explorer has this folder, and could read it.
    pub(super) fn is_open_folder(&self, path: &Path) -> bool {
        let small = |path: &Path| path.components().collect::<PathBuf>().to_string_lossy().to_lowercase();
        let tree = self.explorer.tree.borrow();
        tree.as_ref().is_some_and(|tree| small(tree.root()) == small(path)) && self.explorer.trouble.borrow().is_empty()
    }

    /// Positions the panel and what is in it, between the toolbar and the status bar.
    pub(super) fn arrange_explorer(&self, top: i32, bottom: i32) {
        let (panel, width) = (&self.explorer, self.wide_explorer());
        let (is_wanted, is_moving) = (self.explorer_width() > 0, self.sliding.explorer.get().is_some());
        let is_there = is_wanted || is_moving;
        // The outer part of it is beyond the edge of the window while it slides.
        let room = self.explorer_room();
        let left = if self.is_explorer_right() { self.client().right - room } else { room - width };
        let had_focus = !is_wanted && panel.has_focus();
        unsafe {
            if is_there {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(panel.hwnd, None, left, top, width, (bottom - top).max(0), flags);
            } else {
                let _ = ShowWindow(panel.hwnd, SW_HIDE);
            }
        }
        if had_focus {
            self.focus_document();
        }
        if !is_wanted {
            self.end_naming();
        }
        if self.sliding.is_frame.get() {
            return if is_moving { panel.list.keep_still() };
        }
        panel.list.end_still();
        if is_there {
            self.arrange_rows();
        }
    }

    /// The rows have the whole width if all of them can be seen.
    fn arrange_rows(&self) {
        let (panel, (width, height)) = (&self.explorer, self.explorer.size());
        let is_empty = panel.rows.borrow().is_empty();
        let gap = self.scale(EDGE);
        let top = self.tab_row_height() + gap + self.place_find_box();
        // The line along the text stays free, also when it is thicker because the mouse has it. Between it and the scroll
        // bar, the edge can be dragged.
        let edge = self.menu_look().held_edge();
        let is_right = self.is_explorer_right();
        let (left, right) = if is_right { (edge, width) } else { (0, width - edge) };
        panel.list.bar.leave_free(if is_right { 0 } else { self.scale(GRIP) - edge });
        let height = (height - top - gap).max(0);
        let shown = if is_empty { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        let place = |right: i32| unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | shown;
            let _ = SetWindowPos(panel.list.hwnd, None, left, top, right - left, height, flags);
        };
        let is_long = panel.rows.borrow().len() as i32 * self.scale(ROW) > height && !is_empty;
        let bar = RECT { left: right - self.scale(scroll_bar::ROOM), top, right, bottom: top + height };
        place(if is_long { bar.left } else { right });
        panel.list.bar.place(is_long.then_some(bar));
        // In a higher window, more of the first rows can be seen.
        panel.list.scroll_to(panel.list.scroll().first);
        self.place_name_box();
        panel.redraw();
    }

    pub(super) fn show_explorer(&self, is_shown: bool) {
        if self.shows_guide() {
            return;
        }
        if self.explorer.is_shown.replace(is_shown) != is_shown {
            if is_shown {
                let _ = name_window(self.explorer.list.hwnd, "Files");
            }
            self.start_sliding(&self.sliding.explorer, is_shown);
            self.follow_start_page();
            if self.no_file.get() {
                // What had the keyboard may be out of sight now.
                self.focus_document();
            }
        }
        if !is_shown {
            return;
        }
        if self.explorer_width() == 0 {
            return self.notify("The window is too narrow for the explorer");
        }
        self.follow_tabs();
        if !self.explorer.rows.borrow().is_empty() {
            self.explorer.focus();
        }
    }

    pub(super) fn switch_explorer(&self) {
        self.show_explorer(!self.explorer.is_shown.get());
    }

    pub(super) fn switch_explorer_side(&self) {
        let side = if self.is_explorer_right() { Side::Left } else { Side::Right };
        self.settings.borrow_mut().explorer_side = side;
        self.arrange();
    }

    /// Follows the mouse with the inner edge. `x` is a place in the panel.
    fn drag_edge(&self, x: i32) {
        let width = self.from_outer_edge(x) + self.explorer.grip.get();
        let (least, most) = (self.scale(LEAST), self.client().right - self.scale(TEXT));
        let dots = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        let wanted = (width.clamp(least, most.max(least)) * 96 + dots / 2) / dots;
        if self.settings.borrow().explorer_width != wanted {
            self.settings.borrow_mut().explorer_width = wanted;
            self.arrange_for_drag();
        }
    }

    /// How far a place in the panel is from the edge of the window.
    fn from_outer_edge(&self, x: i32) -> i32 {
        if self.is_explorer_right() { self.explorer.size().0 - x } else { x }
    }

    fn is_on_edge(&self, x: i32) -> bool {
        self.from_outer_edge(x) >= self.explorer.size().0 - self.scale(GRIP)
    }

    // ---- Folders

    pub(super) fn choose_folder(&self) {
        let start = self.explorer.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf());
        let start = start.or_else(|| self.path.borrow().as_deref().and_then(Path::parent).map(Path::to_path_buf));
        match folder::choose(self.hwnd, start.as_deref()) {
            Ok(Some(folder)) => {
                if self.open_wanted_folder(&folder, &[]) {
                    self.explorer.wants_focus.set(true);
                }
            }
            Ok(None) => {}
            Err(error) => self.notify(&format!("Can't choose a folder: {error}")),
        }
    }

    /// Opens a folder that somebody chose or dropped here, and the files that came with it. Asks where if there is
    /// something in this window. Returns whether the folder is open here now.
    pub(super) fn open_wanted_folder(&self, folder: &Path, files: &[PathBuf]) -> bool {
        let folder: PathBuf = folder.components().collect();
        if self.shows_guide() {
            // Folders are for the windows with documents, and what came with this one goes there too.
            let all = std::iter::once(folder.as_path()).chain(files.iter().map(PathBuf::as_path));
            if let Err(error) = self.open_another(all) {
                self.notify(&format!("Can't open a window: {error}"));
            }
            return false;
        }
        let root = self.folder_root();
        let is_same = |root: &PathBuf| tree::moved(&folder, root, root).as_ref() == Some(root);
        // One that isn't there any more has nothing to show.
        let has_folder = root.is_some() && self.explorer.trouble.borrow().is_empty();
        let is_used = has_folder || self.tabs.borrow().len() > 1 || !self.is_untouched();
        let mut place = Place::Here;
        if is_used && !root.as_ref().is_some_and(is_same) {
            let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
            let closes = root.as_deref().map(|root| folder_box::closing(&name(root), root, &folder));
            match folder_box::ask(self.hwnd, self.menu_look(), &name(&folder), closes.as_deref()) {
                Ok(Some(answer)) => place = answer,
                Ok(None) => return false,
                Err(error) => {
                    self.notify(&format!("Can't ask where to open the folder: {error}"));
                    return false;
                }
            }
        }
        if place == Place::NewWindow {
            let all: Vec<_> = std::iter::once(&folder).chain(files).cloned().collect();
            // As from Windows: one that has it already is shown, and an empty one is used.
            if !self.family.hand_over(&all, true, true) {
                let arguments = std::iter::once(Path::new(NEW_WINDOW)).chain(all.iter().map(PathBuf::as_path));
                if let Err(error) = self.open_another(arguments) {
                    self.notify(&format!("Can't open a window: {error}"));
                }
            }
            return false;
        }
        if self.is_open_folder(&folder) {
            // It stays as it is.
            self.show_explorer(true);
        } else if !self.open_folder(&folder) {
            return false;
        }
        for file in files {
            self.open_file(file);
        }
        true
    }

    /// Shows the files of a folder. Another one closes with its files, unless the user wants to keep what isn't saved
    /// in them: then this returns false.
    pub(super) fn open_folder(&self, folder: &Path) -> bool {
        if self.shows_guide() {
            // Folders are for the windows with documents.
            if let Err(error) = self.open_another([folder]) {
                self.notify(&format!("Can't open a window: {error}"));
            }
            return true;
        }
        let folder: PathBuf = folder.components().collect();
        let before = self.folder_root();
        if before.as_ref().is_some_and(|before| !self.may_close_files_of(before, Some(&folder))) {
            return false;
        }
        self.set_tree(Some(Tree::new(folder.clone())));
        self.read_folder(folder.clone());
        self.show_explorer(true);
        if let Some(before) = before {
            self.close_files_of(&before, Some(&folder));
        }
        true
    }

    /// Closes the folder and the files in it, unless the user wants to keep what isn't saved in them. Files from
    /// elsewhere and documents without a name stay open.
    pub(super) fn close_folder(&self) {
        let Some(folder) = self.folder_root() else { return };
        if !self.may_close_files_of(&folder, None) {
            return;
        }
        self.set_tree(None);
        self.show_explorer(false);
        self.close_files_of(&folder, None);
        // Without a folder there is nothing to see that could slide out.
        self.stop_sliding();
        // It was closed on purpose, so it doesn't come back.
        let mut settings = self.settings.borrow_mut();
        (settings.folder, settings.folders) = Default::default();
    }

    /// Opens the folder from last time, with the same folders open in it.
    pub(super) fn reopen_folder(&self) {
        let (folder, folders, is_shown) = {
            let settings = self.settings.borrow();
            (PathBuf::from(&settings.folder), settings.folders.clone(), settings.explorer)
        };
        if folder.as_os_str().is_empty() {
            return;
        }
        let mut tree = Tree::new(folder.clone());
        for folder in &folders {
            tree.open(Path::new(folder));
        }
        self.set_tree(Some(tree));
        self.read_folder(folder);
        if is_shown {
            // The start puts everything into its place later.
            self.explorer.is_shown.set(true);
            let _ = name_window(self.explorer.list.hwnd, "Files");
        }
    }

    /// Puts the folder into the settings, for the next time. Without one, what is there stays, as this window may have
    /// been opened only for a file.
    pub(super) fn keep_folder(&self, settings: &mut Settings) {
        let tree = self.explorer.tree.borrow();
        let Some(tree) = tree.as_ref() else { return };
        let name = |path: &Path| path.to_string_lossy().into_owned();
        settings.explorer = self.explorer.is_shown.get();
        settings.folder = name(tree.root());
        settings.folders = tree.open_folders().iter().map(|folder| name(folder)).collect();
    }

    /// The setting for hidden files is different.
    pub(super) fn follow_hidden_setting(&self) {
        let unread = match self.explorer.tree.borrow_mut().as_mut() {
            Some(tree) => {
                tree.shows_hidden = self.settings.borrow().explorer_hidden;
                tree.unread()
            }
            None => return,
        };
        self.list_rows(None);
        self.read_new(unread);
        self.find_again();
        if self.is_page_shown(Page::Search) {
            self.run_search();
        }
    }

    fn set_tree(&self, mut tree: Option<Tree>) {
        let panel = &self.explorer;
        if let Some(tree) = &mut tree {
            tree.shows_hidden = self.settings.borrow().explorer_hidden;
        }
        instance::set_folder(self.hwnd, tree.as_ref().map(Tree::root));
        self.end_finding();
        panel.finder.forget();
        panel.number.set(panel.number.get() + 1);
        panel.reading.take();
        panel.tree.replace(tree);
        self.watch_folder();
        panel.trouble.take();
        panel.wanted.take();
        panel.wants_focus.set(false);
        // The file in use is to be found in the new one, too.
        panel.current.take();
        self.list_rows(None);
        self.search_other_folder();
        if self.is_blank() {
            // The hints depend on whether there is a folder.
            self.follow_start_page();
        } else {
            // The title has its name.
            self.update_title();
        }
    }

    pub(super) fn close_folders(&self) {
        self.end_finding();
        if let Some(tree) = self.explorer.tree.borrow_mut().as_mut() {
            tree.close_all();
        }
        self.list_rows(None);
    }

    // ---- The rows

    /// Fills the list. Selects `chosen` and brings it into sight, or else leaves the list as it was.
    fn list_rows(&self, chosen: Option<&Path>) {
        let panel = &self.explorer;
        let is_there = !self.needs_folder();
        let rows_of = |tree: &Tree| if panel.finder.is_open() { panel.finder.rows(tree.root()) } else { tree.rows() };
        let mut rows = panel.tree.borrow().as_ref().filter(|_| is_there).map(rows_of).unwrap_or_default();
        let has_place = panel.name.add_row(&mut rows, panel.tree.borrow().as_ref());
        if !has_place {
            self.drop_name_box();
        }
        let before = panel.list.selected().map(|row| panel.rows.borrow()[row].path.clone());
        let first = self.first_row_in(&rows);
        let selected = chosen.or(before.as_deref()).and_then(|path| tree::position(&rows, path));
        // Enter opens the one that fits best.
        let selected = selected.or((panel.finder.has_letters() && !rows.is_empty()).then_some(0));
        let count = rows.len();
        let before = self.picture_before();
        panel.list.hold(before.is_some());
        let rows_before = panel.rows.replace(rows);
        panel.list.fill(count, selected, first);
        if self.explorer_width() > 0 {
            self.arrange_rows();
        }
        if let Some(row) = selected.filter(|_| chosen.is_some()) {
            panel.list.show(row);
        }
        if before.is_some_and(|before| !self.slide_rows(before, &rows_before)) {
            panel.list.hold(false);
            panel.list.stop();
            panel.list.redraw();
        }
        let is_empty = panel.rows.borrow().is_empty();
        if is_empty && panel.has_focus() && !panel.finder.is_open() {
            self.focus_document();
        } else if !is_empty && self.explorer_width() > 0 && panel.wants_focus.take() {
            panel.focus();
        }
    }

    /// How the list looks, if the rows of a folder may slide.
    fn picture_before(&self) -> Option<(Picture, usize)> {
        let panel = &self.explorer;
        let is_new = panel.folded.borrow().as_ref().is_some_and(|(_, when)| when.elapsed() < LATE);
        let is_plain = !panel.name.is_open() && !panel.finder.is_open() && self.explorer_width() > 0;
        (is_new && is_plain && motion::is_wanted()).then(|| (Picture::of(panel.list.hwnd), panel.list.scroll().first))
    }

    fn slide_rows(&self, before: (Picture, usize), rows_before: &[Row]) -> bool {
        let panel = &self.explorer;
        let rows = panel.rows.borrow();
        let Some(folded) = tree::folded(rows_before, &rows) else { return false };
        let folder = panel.folded.take().map(|(folder, _)| folder);
        let is_its = folded.first > 0 && folder.is_some_and(|folder| rows[folded.first - 1].path == folder);
        drop(rows);
        if is_its {
            panel.list.slide(before, folded);
        }
        is_its
    }

    /// Gives the list the keyboard, and selects the row at a place. The rows can move when a name is no longer typed.
    fn press_row(&self, x: i32, y: i32) -> Option<usize> {
        let panel = &self.explorer;
        // The first of two fast clicks can move the rows, and the second one is for the same row.
        let limit = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
        let is_again = |at: (i32, i32), when: Instant| {
            (at.0 - x).abs() <= SAME_PLACE && (at.1 - y).abs() <= SAME_PLACE && when.elapsed() < limit
        };
        let again = panel.last_press.take().filter(|(_, at, when)| is_again(*at, *when)).map(|(path, ..)| path);
        let again = again.filter(|path| tree::position(&panel.rows.borrow(), path).is_some());
        let path = again.or_else(|| panel.list.row_at(x, y).map(|row| panel.rows.borrow()[row].path.clone()));
        panel.last_press.replace(path.clone().map(|path| (path, (x, y), Instant::now())));
        self.end_naming();
        panel.focus();
        let row = path.and_then(|path| tree::position(&panel.rows.borrow(), &path))?;
        self.select_row(row);
        Some(row)
    }

    fn select_row(&self, row: usize) {
        let panel = &self.explorer;
        // A late answer mustn't select something else, or a key would delete that.
        panel.wanted.take();
        panel.list.select(Some(row));
    }

    /// Opens or closes a folder, or shows a file.
    fn use_row(&self, row: usize) {
        let Some(row) = self.explorer.rows.borrow().get(row).cloned() else { return };
        if row.is_folder {
            return self.set_folder_open(&row.path, !row.is_open);
        }
        if !self.can_reach(&row.path) {
            return;
        }
        match starts_as_text(&row.path) {
            Ok(true) => {
                let was_finding = self.end_finding();
                self.open_file(&row.path);
                if was_finding {
                    self.reveal(row.path, false);
                    self.focus_document();
                }
            }
            Ok(false) => self.notify(&format!("{} isn't text", row.name())),
            Err(error) => {
                self.notify(&format!("Can't open {}: {error}", row.name()));
                if let Some(folder) = row.path.parent() {
                    self.read_folder(folder.to_path_buf());
                }
            }
        }
    }

    fn set_folder_open(&self, folder: &Path, is_open: bool) {
        if let Some(tree) = self.explorer.tree.borrow_mut().as_mut() {
            if is_open { tree.open(folder) } else { tree.close(folder) }
        }
        self.explorer.folded.replace(Some((folder.to_path_buf(), Instant::now())));
        self.list_rows(Some(folder));
        if is_open {
            // Also if it was read before, as it can be different by now.
            self.read_folder(folder.to_path_buf());
        }
    }

    // ---- The file in use

    /// Something about the tabs is different. The answer waits until they are ready to be asked.
    pub(super) fn follow_tabs_later(&self) {
        if self.explorer.is_shown.get() && !self.explorer.is_late.replace(true) {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_FOLLOW_TABS, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Marks the file in use and those that aren't saved.
    pub(super) fn follow_tabs(&self) {
        let panel = &self.explorer;
        panel.is_late.set(false);
        if self.explorer_width() == 0 || !self.has_folder() {
            return;
        }
        let unsaved = self.unsaved_paths().iter().map(|path| lower(path)).collect::<Vec<_>>();
        let is_other = *panel.unsaved.borrow() != unsaved;
        panel.unsaved.replace(unsaved);
        let path = self.path.borrow().clone();
        let current = path.as_deref().map(lower);
        if *panel.current.borrow() != current {
            panel.current.replace(current);
            panel.wanted.take();
            if let Some(path) = path {
                self.reveal(path, true);
            }
            panel.redraw();
        } else if is_other {
            panel.redraw();
        }
    }

    /// Selects the row of a file, and opens the folders above it. Those that weren't read yet are read first.
    fn reveal(&self, path: PathBuf, is_first: bool) {
        let panel = &self.explorer;
        let (found, is_known) = match panel.tree.borrow_mut().as_mut() {
            Some(tree) => (tree.reveal(&path), path.parent().is_some_and(|folder| tree.was_read(folder))),
            None => return,
        };
        match (found, path.parent()) {
            (Found::Here(path), _) => self.list_rows(Some(&path)),
            (Found::Unread(folder), _) => {
                panel.wanted.replace(Some(path));
                self.read_new(vec![folder]);
            }
            // It may have been saved there just now.
            (Found::Nowhere, Some(folder)) if is_first && is_known => {
                self.read_folder(folder.to_path_buf());
                panel.wanted.replace(Some(path));
            }
            (Found::Nowhere, _) => {}
        }
    }

    // ---- Mouse, keyboard and menus

    fn tree_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let panel = &self.explorer;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.notify("");
                // Windows would take the last row for a click below it.
                let Some(row) = self.press_row(x, y) else { return Some(LRESULT(0)) };
                // Every click counts for a folder. For Windows, each second one of fast clicks is a double click.
                let is_folder = panel.rows.borrow()[row].is_folder;
                let needs_one = self.settings.borrow().explorer_one_click;
                let click = if needs_one { WM_LBUTTONDOWN } else { WM_LBUTTONDBLCLK };
                if is_folder || message == click {
                    self.use_row(row);
                }
            }
            WM_NCHITTEST => {
                let mut at = POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(panel.hwnd, &mut at);
                }
                // There the mouse is for the panel.
                return self.is_on_edge(at.x).then_some(LRESULT(HTTRANSPARENT as isize));
            }
            // The list would follow the mouse while the button is down.
            WM_LBUTTONUP => {}
            WM_RBUTTONDOWN => {
                self.press_row(x, y);
            }
            WM_MOUSEMOVE => {
                panel.list.set_hot(panel.list.row_at(x, y));
                track_leaving(panel.list.hwnd);
            }
            WM_MOUSELEAVE => panel.list.set_hot(None),
            WM_MOUSEWHEEL => {
                panel.last_press.take();
                panel.list.turn_wheel(wparam);
                let mut at = POINT { x, y };
                unsafe {
                    let _ = ScreenToClient(panel.list.hwnd, &mut at);
                }
                panel.list.set_hot(panel.list.row_at(at.x, at.y));
                self.place_name_box();
            }
            // Held down for too long, it would delete one after another.
            WM_KEYDOWN if wparam.0 == VK_DELETE.0 as usize && lparam.0 >> 30 & 1 != 0 => {}
            WM_KEYDOWN => {
                self.notify("");
                if !self.tree_key(VIRTUAL_KEY(wparam.0 as u16)) {
                    let before = panel.list.selected();
                    let default = || unsafe { DefSubclassProc(panel.list.hwnd, message, wparam, lparam) };
                    let done = panel.list.at_once(default);
                    if panel.list.selected() != before {
                        panel.wanted.take();
                    }
                    panel.list.bar.follow(panel.list.scroll());
                    return Some(done);
                }
            }
            WM_CHAR => {
                let letter = char::from_u32(wparam.0 as u32).filter(|letter| !letter.is_control());
                let row = letter.and_then(|letter| tree::next_with(&panel.rows.borrow(), panel.list.selected(), letter));
                if let Some(row) = row {
                    self.select_row(row);
                }
            }
            LB_GETTEXT | LB_GETTEXTLEN => {
                let rows = panel.rows.borrow();
                let Some(row) = rows.get(wparam.0) else { return Some(LRESULT(LB_ERR as isize)) };
                let folder = if panel.finder.is_open() { self.folder_in_tree(&row.path) } else { None };
                let text = folder.map_or_else(|| spoken(row), |folder| format!("{}, in {folder}", row.name()));
                return Some(panel.list.give_text(message, wparam, lparam, &text));
            }
            WM_PAINT if panel.list.paint_sliding() => {}
            WM_FRAME => panel.list.next_frame(),
            WM_ERASEBKGND => return Some(panel.list.erase(wparam, back(&self.menu_look()))),
            WM_SETFOCUS | WM_KILLFOCUS => {
                if let Some(row) = panel.list.selected() {
                    panel.list.redraw_row(row);
                }
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Returns false for keys that the list handles by itself.
    fn tree_key(&self, key: VIRTUAL_KEY) -> bool {
        let panel = &self.explorer;
        if panel.finder.is_open() {
            return self.finder_key(key);
        }
        if key == VK_ESCAPE {
            self.focus_document();
            return true;
        }
        if !matches!(key, VK_RETURN | VK_RIGHT | VK_LEFT | VK_F2 | VK_DELETE) {
            return false;
        }
        let Some(row) = panel.list.selected() else { return true };
        let (Row { path, is_folder, is_open, .. }, above, has_more) = {
            let rows = panel.rows.borrow();
            let has_more = rows.get(row + 1).is_some_and(|next| next.depth > rows[row].depth);
            (rows[row].clone(), tree::parent(&rows, row), has_more)
        };
        match key {
            VK_RETURN => self.use_row(row),
            VK_F2 => self.start_rename(&path),
            VK_DELETE => self.delete_path(&path),
            VK_RIGHT if is_folder && !is_open => self.set_folder_open(&path, true),
            VK_RIGHT if has_more => self.select_row(row + 1),
            VK_LEFT if is_open => self.set_folder_open(&path, false),
            VK_LEFT => {
                if let Some(above) = above {
                    self.select_row(above);
                }
            }
            _ => {}
        }
        true
    }

    fn explorer_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let panel = &self.explorer;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => self.paint_explorer(),
            WM_DRAWITEM => {
                let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                if item.hwndItem == panel.name.note { self.draw_note(item) } else { self.draw_tree_row(item) }
            }
            WM_COMMAND if lparam.0 == panel.name.edit.0 as isize => {
                if (wparam.0 >> 16) as u32 == EN_CHANGE {
                    self.name_typed();
                }
            }
            WM_COMMAND if lparam.0 == panel.finder.edit.0 as isize => {
                if (wparam.0 >> 16) as u32 == EN_CHANGE {
                    self.finder_typed();
                }
            }
            WM_TIMER => self.finder_waited(),
            WM_CTLCOLOREDIT => unsafe {
                let (dc, look) = (HDC(wparam.0 as _), self.menu_look());
                let colour = COLORREF(bgr(look.theme().editor) as u32);
                SetTextColor(dc, COLORREF(bgr(look.theme().text) as u32));
                SetBkColor(dc, colour);
                SetDCBrushColor(dc, colour);
                return Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize));
            },
            WM_CTLCOLORLISTBOX => unsafe {
                // Windows keeps this one brush for whoever asks for it.
                let brush = GetStockObject(DC_BRUSH);
                SetDCBrushColor(HDC(wparam.0 as _), COLORREF(bgr(back(&self.menu_look())) as u32));
                return Some(LRESULT(brush.0 as isize));
            },
            WM_BAR_MOVED => {
                panel.list.scroll_to(wparam.0);
                self.place_name_box();
            }
            WM_SETCURSOR => {
                let mut at = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut at);
                    let _ = ScreenToClient(panel.hwnd, &mut at);
                    if wparam.0 != panel.hwnd.0 as usize || !self.is_on_edge(at.x) {
                        return None;
                    }
                    SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
                }
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE if panel.pressed.get() == Some(Part::Edge) => self.drag_edge(x),
            WM_MOUSEMOVE => {
                self.set_hot_part(self.explorer_part_at(x, y));
                track_leaving(panel.hwnd);
            }
            WM_MOUSELEAVE => self.set_hot_part(None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => match self.explorer_part_at(x, y) {
                Some(Part::More) => {
                    self.end_naming();
                    self.show_explorer_menu();
                }
                part => {
                    if part != Some(Part::Edge) {
                        self.end_naming();
                    }
                    panel.pressed.set(part);
                    panel.grip.set(panel.size().0 - self.from_outer_edge(x));
                    unsafe { SetCapture(panel.hwnd) };
                    panel.redraw();
                }
            },
            WM_LBUTTONUP => {
                let pressed = panel.pressed.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                if pressed == Some(Part::Edge) {
                    self.sync_viewer();
                    // The mouse can be somewhere else, if the edge couldn't follow it.
                    self.set_hot_part(self.explorer_part_at(x, y));
                }
                match pressed.filter(|_| self.explorer_part_at(x, y) == pressed) {
                    Some(Part::Open) => self.choose_folder(),
                    Some(Part::New) => self.start_new_here(false),
                    Some(Part::Find) if panel.finder.is_open() => {
                        self.end_finding();
                    }
                    Some(Part::Find) => self.start_finding(),
                    // The frame around the box.
                    None if panel.finder.is_open() => panel.focus(),
                    _ => {}
                }
            }
            WM_CAPTURECHANGED => {
                panel.pressed.set(None);
                panel.redraw();
            }
            WM_MOUSEWHEEL => {
                panel.list.turn_wheel(wparam);
                self.place_name_box();
            }
            WM_CONTEXTMENU if wparam.0 == panel.list.hwnd.0 as usize => self.show_tree_menu(menu::clicked(lparam)),
            // The name at the top, or the empty place in a folder without files.
            WM_CONTEXTMENU => self.show_tree_menu(menu::clicked(lparam)),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn set_hot_part(&self, part: Option<Part>) {
        let panel = &self.explorer;
        let before = panel.hot.replace(part);
        if before == part {
            return;
        }
        // Only the buttons and the edge look different below the mouse.
        let is_drawn = |part: &Option<Part>| {
            matches!(part, Some(Part::New | Part::Find | Part::More | Part::Open | Part::Edge))
        };
        if [before, part].iter().any(is_drawn) {
            unsafe {
                let _ = InvalidateRect(Some(panel.hwnd), None, false);
            }
        }
        let header = RECT { left: 0, top: 0, right: self.find_button().left, bottom: self.tab_row_height() };
        match (part, panel.tree.borrow().as_ref()) {
            (Some(Part::Name), Some(tree)) => panel.tip.show(0, header, &tree.root().to_string_lossy()),
            (Some(Part::More), _) => panel.tip.show(1, self.more_button(), "More"),
            (Some(Part::New), _) => panel.tip.show(2, self.new_button(), "New file"),
            (Some(Part::Find), _) => panel.tip.show(3, self.find_button(), "Find a file (Ctrl+Shift+P)"),
            _ => panel.tip.hide(),
        }
    }

    fn more_button(&self) -> RECT {
        let (size, right) = (self.scale(MORE), self.explorer.size().0 - self.scale(6));
        let room = self.tab_room();
        let top = (room.start + room.end - size) / 2;
        RECT { left: right - size, top, right, bottom: top + size }
    }

    fn new_button(&self) -> RECT {
        let (more, step) = (self.more_button(), self.scale(MORE + 2));
        RECT { left: more.left - step, right: more.right - step, ..more }
    }

    fn find_button(&self) -> RECT {
        let (new, step) = (self.new_button(), self.scale(MORE + 2));
        RECT { left: new.left - step, right: new.right - step, ..new }
    }

    fn open_button(&self) -> RECT {
        let look = self.menu_look();
        let (width, (panel, _)) = (look.text_width(OPEN_LABEL) + look.scale(28), self.explorer.size());
        let (left, top) = ((panel - width) / 2, self.tab_row_height() + look.scale(100));
        RECT { left, top, right: left + width, bottom: top + look.scale(28) }
    }

    fn explorer_part_at(&self, x: i32, y: i32) -> Option<Part> {
        let is_in = |area: RECT| (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
        if self.is_on_edge(x) {
            Some(Part::Edge)
        } else if self.needs_folder() {
            is_in(self.open_button()).then_some(Part::Open)
        } else if is_in(self.more_button()) {
            Some(Part::More)
        } else if is_in(self.new_button()) {
            Some(Part::New)
        } else if is_in(self.find_button()) {
            Some(Part::Find)
        } else {
            (y < self.tab_row_height()).then_some(Part::Name)
        }
    }

    /// Whether the panel asks for a folder, instead of showing one.
    fn needs_folder(&self) -> bool {
        !self.has_folder() || !self.explorer.trouble.borrow().is_empty()
    }

    fn show_explorer_menu(&self) {
        if !self.has_folder() {
            return;
        }
        let Ok(mut menu) = Menu::new() else { return };
        menu.item(cmd::SEARCH_FILES, "Find in files…\tCtrl+Shift+F", true, false);
        menu.item(cmd::CLOSE_FOLDERS, "Close all folders", true, false);
        let side = if self.is_explorer_right() { "Move to the left side" } else { "Move to the right side" };
        menu.item(cmd::EXPLORER_SIDE, side, true, false);
        menu.separator();
        menu.item(cmd::OPEN_FOLDER, "Open another folder…\tCtrl+Shift+O", true, false);
        menu.item(cmd::CLOSE_FOLDER, "Close the folder", true, false);
        menu.separator();
        menu.item(cmd::EXPLORER_SETTINGS, "Explorer settings…", true, false);
        let area = self.more_button();
        let mut at = POINT { x: area.left, y: area.bottom + self.scale(2) };
        unsafe {
            let _ = ClientToScreen(self.explorer.hwnd, &mut at);
        }
        let chosen = menu.show(self.hwnd, at.x, at.y, &self.menu_look());
        self.set_hot_part(None);
        if let Some(command) = chosen {
            self.command(command);
        }
    }

    /// The menu of the selected row, or of the whole folder. `clicked` is a place on the screen, if it wasn't opened
    /// with the keyboard.
    fn show_tree_menu(&self, clicked: Option<POINT>) {
        let panel = &self.explorer;
        let root = panel.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf());
        let Some(root) = root.filter(|_| !self.needs_folder()) else { return };
        self.end_naming();
        let mut at = clicked.unwrap_or_default();
        unsafe {
            let _ = ScreenToClient(panel.list.hwnd, &mut at);
        }
        let row = if clicked.is_some() { panel.list.row_at(at.x, at.y) } else { panel.list.selected() };
        if clicked.is_none() {
            let mut area = RECT::default();
            if let Some(row) = row {
                panel.list.show(row);
                panel.list.ask(LB_GETITEMRECT, row, &raw mut area as isize);
            }
            at = POINT { x: self.scale(40), y: area.bottom };
        }
        unsafe {
            let _ = ClientToScreen(panel.list.hwnd, &mut at);
        }
        let row = row.map(|row| panel.rows.borrow()[row].clone());
        // Among the files that were found, only what leaves them as they are.
        let is_tree = !panel.finder.is_open();
        if !is_tree && row.is_none() {
            return;
        }
        let Ok(mut menu) = Menu::new() else { return };
        if let Some(row) = &row {
            menu.item(cmd::TREE_OPEN, if row.is_open { "Close" } else { "Open" }, true, false);
            menu.separator();
        }
        if is_tree {
            menu.item(cmd::TREE_NEW_FILE, "New file", true, false);
            menu.item(cmd::TREE_NEW_FOLDER, "New folder", true, false);
            menu.separator();
        }
        if row.is_some() && is_tree {
            menu.item(cmd::TREE_RENAME, "Rename\tF2", true, false);
            menu.item(cmd::TREE_DELETE, "Delete\tDel", true, false);
            menu.separator();
        }
        menu.item(cmd::TAB_COPY_PATH, "Copy path", true, false);
        menu.item(cmd::TAB_FOLDER, "Show in folder", true, false);
        let chosen = menu.show(self.hwnd, at.x, at.y, &self.menu_look());
        panel.list.set_hot(None);
        let folder = row.as_ref().map_or(root.clone(), folder_of);
        let path = row.map_or(root, |row| row.path);
        match chosen {
            // The rows can be others by now.
            Some(cmd::TREE_OPEN) => {
                let index = tree::position(&panel.rows.borrow(), &path);
                if let Some(index) = index {
                    self.use_row(index);
                }
            }
            Some(cmd::TREE_NEW_FILE) => self.start_new(&folder, false),
            Some(cmd::TREE_NEW_FOLDER) => self.start_new(&folder, true),
            Some(cmd::TREE_RENAME) => self.start_rename(&path),
            Some(cmd::TREE_DELETE) => self.delete_path(&path),
            Some(cmd::TAB_COPY_PATH) => clipboard::copy(self.hwnd, &path.to_string_lossy()),
            Some(cmd::TAB_FOLDER) => {
                if let Err(error) = show_in_folder(&path) {
                    self.notify(&format!("Can't show the folder: {error}"));
                }
            }
            _ => {}
        }
    }

    // ---- Painting

    fn paint_explorer(&self) {
        let (panel, look) = (&self.explorer, self.menu_look());
        let (theme, gloss, (width, height)) = (look.theme(), look.gloss(), panel.size());
        let (pixel, header, skin) = (look.scale(1).max(1), self.tab_row_height(), Skin::of(&look));
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[back(&look)]);
        let is_right = self.is_explorer_right();
        let edge = if is_right { RECT { right: pixel, ..whole } } else { RECT { left: width - pixel, ..whole } };
        canvas.fill(edge, &[theme.border]);
        let needs_folder = self.needs_folder();
        let (find, new, more) = (self.find_button(), self.new_button(), self.more_button());
        let open = self.open_button();
        let is_finding = panel.finder.is_open();
        if needs_folder {
            let pressed = panel.pressed.get() == Some(Part::Open);
            let button = Button { is_glass: false, pressed, focus: panel.hot.get() == Some(Part::Open), round: ROUND };
            gloss.draw_button(&mut canvas, open, button, look.dpi);
        } else {
            let top = RECT { bottom: header, ..whole };
            draw_row(&mut canvas, top, skin, |size| look.scale(size));
            canvas.fill(RECT { top: 0, bottom: self.tab_room().end, ..edge }, &[skin.border]);
            for (part, area) in [(Part::Find, find), (Part::New, new), (Part::More, more)] {
                let is_on = part == Part::Find && is_finding;
                let round = Round::all(look.scale(ROUND));
                if is_on {
                    let behind = mix(skin.back[0], skin.back[1], 128);
                    canvas.shape(area, round, &[mix(behind, gloss.accent, 60)], 256);
                } else if panel.hot.get() == Some(part) {
                    canvas.shape(area, round, &[skin.hover.0], skin.hover.1);
                }
            }
            if is_finding {
                look.draw_box(&mut canvas, self.find_frame(), panel.has_focus().then_some(gloss.accent));
            }
        }
        if [panel.hot.get(), panel.pressed.get()].contains(&Some(Part::Edge)) {
            let wide = look.held_edge();
            let edge = if is_right { RECT { right: wide, ..whole } } else { RECT { left: width - wide, ..whole } };
            canvas.fill(edge, &[look.accent()]);
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(panel.hwnd, &mut paint);
            // In one go, so that the background never shows without the text.
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            let side = look.scale(PAD);
            let middle = DT_CENTER | DT_WORDBREAK;
            let line = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
            if needs_folder {
                let icon = RECT { top: header + look.scale(28), bottom: header + look.scale(56), ..whole };
                let colour = icons::colour(icons::OPEN, theme.dark).filter(|_| look.coloured.get());
                write(dc, icons::OPEN, look.icons, icon, colour.unwrap_or(theme.muted), DT_CENTER | line);
                let area = RECT { left: side, right: width - side, top: icon.bottom + look.scale(8), bottom: open.top };
                let trouble = panel.trouble.borrow();
                let text = if trouble.is_empty() { "Drop a folder here to see its files" } else { trouble.as_str() };
                write(dc, text, look.font(), area, theme.muted, middle);
                write(dc, OPEN_LABEL, look.font(), open, theme.text, DT_CENTER | line);
            } else if let Some(tree) = panel.tree.borrow().as_ref() {
                let room = self.tab_room();
                let area = RECT { left: side, top: room.start, right: find.left - look.scale(4), bottom: room.end };
                let root = tree.root();
                let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
                write(dc, &name, look.font(), area, theme.text, line);
                let colour = if is_finding { theme.text } else { theme.muted };
                write(dc, icons::FIND, look.small_icons, find, colour, DT_CENTER | line);
                write(dc, icons::NEW_FILE, look.small_icons, new, theme.muted, DT_CENTER | line);
                write(dc, icons::MORE, look.icons, more, theme.muted, DT_CENTER | line);
                let is_empty = tree.was_read(root) && panel.rows.borrow().is_empty();
                let mut top = header;
                if is_finding {
                    let frame = self.find_frame();
                    let icon = RECT { right: frame.left + look.scale(finder::ICON), ..frame };
                    write(dc, icons::FIND, look.small_icons, icon, theme.muted, DT_CENTER | line);
                    top = frame.bottom;
                }
                if is_empty {
                    let area = RECT { left: side, right: width - side, top: top + look.scale(28), ..whole };
                    let text = if is_finding { panel.finder.message() } else { "This folder is empty" };
                    write(dc, text, look.font(), area, theme.muted, middle);
                }
            }
            let _ = BitBlt(screen, 0, 0, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(panel.hwnd, &paint);
        }
    }

    fn draw_tree_row(&self, item: &DRAWITEMSTRUCT) {
        let panel = &self.explorer;
        if panel.list.is_held(item.hDC) {
            return;
        }
        let rows = panel.rows.borrow();
        let Some(row) = rows.get(item.itemID as usize) else { return };
        let look = self.menu_look();
        let (theme, gloss, area) = (look.theme(), look.gloss(), item.rcItem);
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let path = lower(&row.path);
        let is_naming = panel.name.is_for(&row.path);
        let is_current = panel.current.borrow().as_ref() == Some(&path) && !is_naming;
        let is_selected = item.itemState.0 & ODS_SELECTED.0 != 0;
        let is_hot = panel.list.hot() == Some(item.itemID as usize);
        let has_focus = panel.has_focus();

        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[back(&look)]);
        let inner = RECT { left: look.scale(EDGE), right: width - look.scale(EDGE), ..whole };
        let round = Round::all(look.scale(ROUND));
        if is_naming {
            let border = if panel.name.is_refused() { theme.alerts[4] } else { gloss.accent };
            look.draw_box(&mut canvas, name_frame(row, width, height, &look), Some(border));
        } else if is_current {
            gloss.draw_behind(&mut canvas, whole, Behind::Chosen, look.dpi);
            if is_selected && has_focus {
                gloss.lay_glass(&mut canvas, inner, round, false, true, look.dpi);
            }
        } else if is_selected || is_hot {
            let behind = if is_hot { hover(&look) } else { back(&look) };
            // The colour of the glass, but much fainter, and stronger while the keys work here.
            // On a light panel, less of it shows as much.
            let (strong, faint) = if theme.dark { (60, 36) } else { (30, 18) };
            let strength = if !is_selected { 0 } else if has_focus { strong } else { faint };
            canvas.shape(inner, round, &[mix(behind, gloss.accent, strength)], 256);
        }
        let text = if is_current { gloss.on_glass } else { theme.text };
        let state = self.state_of(&path, row.is_folder).map(look_of);
        let of_state = state.map(|(kind, _)| theme.changes[kind]).filter(|_| !is_current);
        let letter = state.map(|(_, letter)| letter).filter(|_| !row.is_folder);
        let quiet = if is_current { gloss.on_glass } else { theme.muted };
        let icon = icon_of(row);
        let colour = icons::colour(icon, theme.dark).filter(|_| look.coloured.get() && !is_current).unwrap_or(quiet);
        let line = DT_VCENTER | DT_SINGLELINE;
        let left = look.scale(EDGE + STEP * row.depth as i32);
        // Only files are found, and those have no arrow.
        let is_finding = panel.finder.is_open();
        let arrow = RECT { left, right: left + look.scale(if is_finding { 3 } else { ARROW }), ..whole };
        let picture = RECT { left: arrow.right, right: arrow.right + look.scale(ICON), ..whole };
        let is_unsaved = panel.unsaved.borrow().contains(&path);
        let edge = width - look.scale(if is_unsaved { 28 } else { 10 });
        let right = edge - if letter.is_some() { look.scale(18) } else { 0 };
        if is_unsaved {
            let (size, right) = (look.scale(8), width - look.scale(14));
            let top = (height - size) / 2;
            let dot = RECT { left: right - size, top, right, bottom: top + size };
            let colour = if is_current { gloss.on_glass } else { dot_colour(gloss.accent, theme) };
            canvas.shape(dot, Round::all(size / 2), &[colour], 256);
        }
        unsafe {
            // In one go, so that a row never shows without its name.
            let dc = CreateCompatibleDC(Some(item.hDC));
            let bitmap = CreateCompatibleBitmap(item.hDC, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            if row.is_folder {
                let icon = if row.is_open { icons::DOWN } else { icons::RIGHT };
                write(dc, icon, look.small_icons, arrow, quiet, DT_CENTER | line);
            }
            write(dc, icon, look.small_icons, picture, colour, line | DT_CENTER);
            let name = RECT { left: picture.right + look.scale(GAP), right, ..whole };
            if !is_naming {
                write(dc, &row.name(), look.font(), name, of_state.unwrap_or(text), line | DT_END_ELLIPSIS);
            }
            if let Some(letter) = letter.filter(|_| !is_naming) {
                let area = RECT { left: right, right: edge, ..whole };
                write(dc, letter, look.font(), area, of_state.unwrap_or(quiet), line | DT_RIGHT);
            }
            if is_finding && let Some(folder) = self.folder_in_tree(&row.path) {
                let area = RECT { left: name.left + look.text_width(&row.name()) + look.scale(8), ..name };
                // Less than this only has dots in it.
                if area.right - area.left > look.scale(24) {
                    write(dc, &folder, look.font(), area, quiet, line | DT_PATH_ELLIPSIS);
                }
            }
            let _ = BitBlt(item.hDC, area.left, area.top, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
        }
    }
}

const OPEN_LABEL: &str = "Open folder…";

/// Behind what the mouse is over.
pub(super) fn hover(look: &menu::Look) -> u32 {
    mix(back(look), look.theme().text, 26)
}

pub(super) fn track_leaving(window: HWND) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: window,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut track);
    }
}

pub(super) unsafe fn write(dc: HDC, text: &str, font: HFONT, mut area: RECT, colour: u32, format: DRAW_TEXT_FORMAT) {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() || area.right <= area.left {
        return; // `DrawTextW` crashes on empty text.
    }
    unsafe {
        let before = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(bgr(colour) as u32));
        DrawTextW(dc, &mut units, &mut area, format | DT_NOPREFIX);
        SelectObject(dc, before);
    }
}
