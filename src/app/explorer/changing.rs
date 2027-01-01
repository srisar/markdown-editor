//! New files and folders, other names, and deleting. Names are typed in the tree itself.
use mdcore::explorer::{NEW, add_new, after_removing, check_name, other_part, stem_len};
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Controls::{EM_GETSEL, EM_SETMARGINS, EM_SETSEL};

use super::*;
use crate::file_work;

/// Sizes at 96 dots per inch: the least width of the box for a name, and what is between its frame and the text.
const BOX: i32 = 90;
const INSIDE: i32 = 4;

/// The style of a text that its owner draws.
const SS_OWNERDRAW: i32 = 13;

/// The box in which a name is typed.
pub(super) struct NameBox {
    pub edit: HWND,
    /// Below it, why a name was refused.
    pub note: HWND,
    /// What the name is for, while the box is there.
    naming: RefCell<Option<Naming>>,
    /// Whether something is being deleted. Windows can show its own dialogs for that.
    is_deleting: Cell<bool>,
}

pub(super) struct Naming {
    /// The row with the box.
    path: PathBuf,
    is_folder: bool,
    /// What was selected before.
    back: Option<PathBuf>,
}

impl Naming {
    fn is_new(&self) -> bool {
        self.path.file_name() == Some(OsStr::new(NEW))
    }
}

impl NameBox {
    pub fn new(panel: HWND, instance: HINSTANCE) -> Result<NameBox> {
        let child = |class, style: i32| unsafe {
            let style = WS_CHILD | WS_CLIPSIBLINGS | WINDOW_STYLE(style as u32);
            let none = WINDOW_EX_STYLE(0);
            CreateWindowExW(none, class, None, style, 0, 0, 0, 0, Some(panel), None, Some(instance), None)
        };
        let (edit, note) = (child(w!("EDIT"), ES_AUTOHSCROLL)?, child(w!("STATIC"), SS_OWNERDRAW)?);
        let _ = unsafe { SetWindowSubclass(edit, Some(name_procedure), 1, 0) };
        crate::picker::keep_steady(edit);
        Ok(NameBox { edit, note, naming: RefCell::default(), is_deleting: Cell::default() })
    }

    /// Whether the name of this row is being typed.
    pub fn is_for(&self, path: &Path) -> bool {
        self.naming.borrow().as_ref().is_some_and(|naming| naming.path == path)
    }

    pub fn is_open(&self) -> bool {
        self.naming.borrow().is_some()
    }

    pub fn is_refused(&self) -> bool {
        unsafe { GetWindowTextLengthW(self.note) > 0 }
    }

    /// Adds the row of something new. Returns false if there is no row for the box.
    pub fn add_row(&self, rows: &mut Vec<Row>, tree: Option<&Tree>) -> bool {
        match (self.naming.borrow().as_ref(), tree) {
            (Some(naming), Some(tree)) if naming.is_new() => {
                let folder = naming.path.parent().unwrap_or(tree.root());
                add_new(rows, tree.root(), folder, naming.is_folder)
            }
            (Some(naming), _) => tree::position(rows, &naming.path).is_some(),
            (None, _) => true,
        }
    }

    fn set_note(&self, text: &str) {
        unsafe {
            let _ = SetWindowTextW(self.note, &HSTRING::from(text));
        }
    }
}

/// Where the frame of the box is in its row.
pub(super) fn name_frame(row: &Row, width: i32, height: i32, look: &menu::Look) -> RECT {
    let right = width - look.scale(EDGE);
    // The text in the box is where the name was.
    let name = look.scale(EDGE + STEP * row.depth as i32) + look.scale(ARROW) + look.scale(ICON) + look.scale(GAP);
    let left = name - look.scale(INSIDE);
    RECT { left: left.min(right - look.scale(BOX)), top: look.scale(1), right, bottom: height - look.scale(1) }
}

extern "system" fn name_procedure(
    edit: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    app()
        .filter(|app| app.explorer.name.edit == edit)
        .and_then(|app| app.name_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefSubclassProc(edit, message, wparam, lparam) })
}

impl App {
    // ---- Typing a name

    /// Asks for the name of a new file or folder in `folder`.
    pub(super) fn start_new(&self, folder: &Path, is_folder: bool) {
        self.end_naming();
        self.end_finding();
        if !self.can_reach(folder) {
            return;
        }
        let is_unread = match self.explorer.tree.borrow_mut().as_mut() {
            Some(tree) => {
                if folder != tree.root() {
                    tree.open(folder);
                }
                !tree.was_read(folder)
            }
            None => return,
        };
        self.start_naming(folder.join(NEW), is_folder, "");
        if is_unread {
            self.read_folder(folder.to_path_buf());
        }
    }

    /// The same in the folder that is selected, or that has the selected file.
    pub(super) fn start_new_here(&self, is_folder: bool) {
        self.end_naming();
        self.end_finding();
        let panel = &self.explorer;
        let chosen = panel.list.selected().map(|row| folder_of(&panel.rows.borrow()[row]));
        let folder = chosen.or_else(|| panel.tree.borrow().as_ref().map(|tree| tree.root().to_path_buf()));
        if let Some(folder) = folder {
            self.start_new(&folder, is_folder);
        }
    }

    /// Whether Windows can find something, and not another file in its place. Tells it if not.
    pub(super) fn can_reach(&self, path: &Path) -> bool {
        let is_reachable = tree::is_reachable(path);
        if !is_reachable {
            self.notify("Windows can't use a file or folder whose name ends in a dot or a space");
        }
        is_reachable
    }

    pub(super) fn start_rename(&self, path: &Path) {
        self.end_naming();
        let panel = &self.explorer;
        let row = tree::position(&panel.rows.borrow(), path).map(|row| panel.rows.borrow()[row].clone());
        if let Some(row) = row.filter(|row| self.can_reach(&row.path)) {
            self.start_naming(row.path.clone(), row.is_folder, &row.name());
        }
    }

    fn start_naming(&self, path: PathBuf, is_folder: bool, name: &str) {
        let panel = &self.explorer;
        let back = panel.list.selected().map(|row| panel.rows.borrow()[row].path.clone());
        panel.name.naming.replace(Some(Naming { path: path.clone(), is_folder, back }));
        panel.name.set_note("");
        let edit = panel.name.edit;
        unsafe {
            let _ = SetWindowTextW(edit, &HSTRING::from(name));
        }
        self.list_rows(Some(&path));
        if !panel.name.is_open() {
            return;
        }
        let what = if is_folder { "folder" } else { "file" };
        let label = if name.is_empty() { format!("Name of the new {what}") } else { format!("New name for {name}") };
        let _ = name_window(edit, &label);
        unsafe {
            let _ = SetFocus(Some(edit));
            SendMessageW(edit, EM_SETMARGINS, Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)), Some(LPARAM(0)));
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(stem_len(name, is_folder) as isize)));
        }
    }

    /// Puts the box into its row, wherever that is now, and the reason below it.
    pub(super) fn place_name_box(&self) {
        let (panel, look) = (&self.explorer, self.menu_look());
        let found = panel.rows.borrow().iter().position(|row| panel.name.is_for(&row.path));
        let Some(index) = found else { return };
        let row = panel.rows.borrow()[index].clone();
        let mut area = RECT::default();
        panel.list.ask(LB_GETITEMRECT, index, &raw mut area as isize);
        let mut list = RECT::default();
        unsafe {
            let _ = GetWindowRect(panel.list.hwnd, &mut list);
            let mut corner = POINT { x: list.left, y: list.top };
            let _ = ScreenToClient(panel.hwnd, &mut corner);
            let bottom = corner.y + list.bottom - list.top;
            list = RECT { left: corner.x, top: corner.y, right: corner.x + area.right, bottom };
        }
        let Scroll { first, page, .. } = panel.list.scroll();
        let frame = name_frame(&row, area.right - area.left, area.bottom - area.top, &look);
        let (left, right) = (list.left + frame.left, list.left + frame.right);
        let (top, bottom) = (list.top + area.top, list.top + area.bottom);
        // It only goes out of sight, as Windows takes the keyboard from a hidden window.
        let is_seen = (first..first + page.max(1)).contains(&index);
        let (inside, line) = (look.scale(INSIDE), look.text_height());
        let middle = if is_seen { (top + bottom - line) / 2 } else { -2 * line };
        let place = |window, area: RECT, flags| unsafe {
            let (width, height) = ((area.right - area.left).max(0), area.bottom - area.top);
            let _ = SetWindowPos(window, Some(HWND_TOP), area.left, area.top, width, height, SWP_NOACTIVATE | flags);
        };
        let text = RECT { left: left + inside, top: middle, right: right - inside, bottom: middle + line };
        place(panel.name.edit, text, SWP_SHOWWINDOW);
        if !panel.name.is_refused() || !is_seen {
            return place(panel.name.note, RECT::default(), SWP_HIDEWINDOW);
        }
        let height = note_height(&panel.name, right - left - 2 * look.scale(INSIDE), &look) + 2 * look.scale(5);
        let gap = look.scale(2);
        let above = bottom + gap + height > list.bottom && top - gap - height >= list.top;
        let start = if above { top - gap - height } else { bottom + gap };
        place(panel.name.note, RECT { left, top: start, right, bottom: start + height }, SWP_SHOWWINDOW);
        unsafe {
            let _ = InvalidateRect(Some(panel.name.note), None, false);
        }
    }

    /// Takes the box away without changing anything.
    pub(in crate::app) fn end_naming(&self) {
        if let Some(naming) = self.drop_name_box() {
            self.list_rows(naming.back.as_deref());
        }
    }

    pub(super) fn drop_name_box(&self) -> Option<Naming> {
        let panel = &self.explorer;
        let naming = panel.name.naming.take()?;
        unsafe {
            if GetFocus() == panel.name.edit {
                panel.focus();
            }
            let _ = ShowWindow(panel.name.edit, SW_HIDE);
            let _ = ShowWindow(panel.name.note, SW_HIDE);
        }
        Some(naming)
    }

    /// Says below the box why a name can't be, and leaves it there.
    fn refuse_name(&self, why: &str) {
        self.explorer.name.set_note(why);
        self.place_name_box();
        self.explorer.redraw();
        unsafe {
            // For screen readers.
            NotifyWinEvent(EVENT_SYSTEM_ALERT, self.explorer.name.note, OBJID_CLIENT.0, CHILDID_SELF as i32);
        }
    }

    fn accept_name(&self) {
        let panel = &self.explorer;
        let naming = panel.name.naming.borrow();
        let Some((path, is_folder, is_new)) =
            naming.as_ref().map(|naming| (naming.path.clone(), naming.is_folder, naming.is_new()))
        else {
            return;
        };
        drop(naming);
        // It could have letters that the box can't show, or that would be left out of a new name.
        let shown = path.file_name().unwrap_or_default().to_string_lossy();
        if !is_new && Dialog::text_of(panel.name.edit) == shown {
            return self.end_naming();
        }
        let name = match check_name(&Dialog::text_of(panel.name.edit)) {
            Ok(name) => name,
            Err(why) => return self.refuse_name(&why),
        };
        let to = path.with_file_name(name);
        if to == path {
            return self.end_naming();
        }
        if files::is_gone(&to) && self.tab_of(&to).is_some() {
            return self.refuse_name("A tab still has the text of a file with this name");
        }
        // They would belong to the files that come there now.
        if is_folder && self.has_lost_files(&to) {
            return self.refuse_name("A tab still has the text of a file in a folder with this name");
        }
        let done = if is_new { file_work::create(&to, is_folder) } else { file_work::rename(&path, &to) };
        if let Err(error) = done {
            return self.refuse_name(&file_work::reason(&error));
        }
        self.drop_name_box();
        if is_new {
            // The list can be empty until the folder was read again.
            panel.wants_focus.set(is_folder);
            self.show_later(None, &to);
            if !is_folder {
                self.open_file(&to);
            }
            return;
        }
        if let Some(tree) = panel.tree.borrow_mut().as_mut() {
            tree.rename(&path, &to);
        }
        self.rename_tabs(&path, &to);
        self.tell_git_renamed(&path, &to);
        self.show_later(Some(&to), &to);
        panel.focus();
    }

    /// Selects a row, and reads the folder of `path` again, as that is another one now. Then `path` is selected.
    fn show_later(&self, now: Option<&Path>, path: &Path) {
        // Not after this, or the file in use would be selected instead.
        self.follow_tabs();
        self.list_rows(now);
        self.explorer.wanted.replace(Some(path.to_path_buf()));
        if let Some(folder) = path.parent() {
            self.read_folder(folder.to_path_buf());
        }
    }

    fn name_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let edit = self.explorer.name.edit;
        match message {
            WM_KEYDOWN => {
                let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
                // Both together are AltGr, which is for letters on some keyboards.
                let has_control = down(VK_CONTROL) && !down(VK_MENU);
                match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_RETURN => self.accept_name(),
                    VK_ESCAPE => self.end_naming(),
                    // Not while it is held down, which can still be from opening the box.
                    VK_F2 if lparam.0 >> 30 & 1 == 0 => self.select_other_part(),
                    VK_A if has_control => unsafe {
                        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    },
                    VK_BACK if has_control => self.find.delete_word(edit),
                    _ => return None,
                }
            }
            // The letters that come with these keys. Windows would beep.
            WM_CHAR if is_silent(wparam) => {}
            WM_CONTEXTMENU => {
                let _ = menu::show_for_text_box(edit, self.hwnd, &self.menu_look(), lparam);
            }
            WM_KILLFOCUS => {
                let done = unsafe { DefSubclassProc(edit, message, wparam, lparam) };
                // In another program, one can look up what to type, and come back.
                if wparam.0 != 0 {
                    self.end_naming();
                }
                return Some(done);
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Selects the ending of the name, or the name without it.
    fn select_other_part(&self) {
        let name = &self.explorer.name;
        let is_folder = name.naming.borrow().as_ref().is_some_and(|naming| naming.is_folder);
        let (mut start, mut end) = (0u32, 0u32);
        let ask = |message, wparam, lparam| unsafe {
            SendMessageW(name.edit, message, Some(WPARAM(wparam)), Some(LPARAM(lparam)));
        };
        ask(EM_GETSEL, &raw mut start as usize, &raw mut end as isize);
        let part = other_part(&Dialog::text_of(name.edit), is_folder, start as usize..end as usize);
        ask(EM_SETSEL, part.start, part.end as isize);
    }

    /// The name in the box is another one.
    pub(super) fn name_typed(&self) {
        let panel = &self.explorer;
        let found = panel.rows.borrow().iter().position(|row| panel.name.is_for(&row.path));
        let Some(row) = found else { return };
        let was_refused = panel.name.is_refused();
        panel.name.set_note("");
        self.explorer.list.show(row);
        self.place_name_box();
        if was_refused {
            panel.redraw();
        }
    }

    pub(super) fn draw_note(&self, item: &DRAWITEMSTRUCT) {
        let (look, whole) = (self.menu_look(), item.rcItem);
        let theme = look.theme();
        let mut canvas = Canvas::new(whole.right, whole.bottom);
        canvas.fill(whole, &[back(&look)]);
        let fill = mix(theme.editor, theme.alerts[4], 30);
        canvas.framed(whole, Round::all(look.scale(ROUND)), look.scale(1).max(1), theme.alerts[4], &[fill]);
        let (side, top) = (look.scale(INSIDE), look.scale(5));
        let area = RECT { left: side, top, right: whole.right - side, bottom: whole.bottom };
        canvas.show(item.hDC);
        let why = Dialog::text_of(self.explorer.name.note);
        unsafe { write(item.hDC, &why, look.font(), area, theme.text, DT_WORDBREAK) };
    }

    // ---- Deleting

    pub(super) fn delete_path(&self, path: &Path) {
        let panel = &self.explorer;
        self.end_naming();
        if panel.name.is_deleting.get() || !self.can_reach(path) || !self.may_delete(path) {
            return;
        }
        let in_tabs = self.files_in_tabs(path);
        let next = {
            let rows = panel.rows.borrow();
            let row = tree::position(&rows, path);
            row.and_then(|row| after_removing(&rows, row)).map(|row| rows[row].path.clone())
        };
        panel.name.is_deleting.set(true);
        let done = file_work::recycle(self.hwnd, path);
        panel.name.is_deleting.set(false);
        if let Err(error) = &done {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            self.notify(&format!("Can't delete {name}: {}", error.message()));
        }
        // A folder can be gone in part, if it was stopped in the middle.
        self.close_deleted(&in_tabs);
        let is_gone = path.symlink_metadata().is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        if is_gone && let Some(tree) = panel.tree.borrow_mut().as_mut() {
            tree.remove(path);
        }
        let shown = if is_gone { next } else { Some(path.to_path_buf()) };
        // First the file in use is marked, which selects it. What comes next in the tree has to be selected after that,
        // or the same key would then delete something far away.
        self.follow_tabs();
        panel.wanted.take();
        self.list_rows(shown.as_deref());
        for folder in path.parent().into_iter().chain((!is_gone).then_some(path)) {
            let is_known = panel.tree.borrow().as_ref().is_some_and(|tree| tree.was_read(folder));
            if is_known {
                self.read_folder(folder.to_path_buf());
            }
        }
        if !panel.rows.borrow().is_empty() {
            panel.focus();
        }
    }

    /// Asks before unsaved text would be lost.
    fn may_delete(&self, path: &Path) -> bool {
        let is_in = |file: &PathBuf| tree::moved(file, path, path).is_some();
        let name = |file: &Path| file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let unsaved: Vec<_> = self.unsaved_paths().into_iter().filter(is_in).collect();
        let question = match &unsaved[..] {
            [] => return true,
            [file] if lower(file) == lower(path) => format!("{} has changes that aren't saved.", name(file)),
            files => {
                let names: Vec<_> = files.iter().map(|file| name(file)).collect();
                format!("{} has files with changes that aren't saved: {}.", name(path), names.join(", "))
            }
        };
        let buttons = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2;
        self.ask(&format!("{question}\n\nDelete it, and lose these changes?"), buttons) == IDYES
    }
}

/// Whether a letter comes from a key that a text box can't use, or that did something else.
pub(super) fn is_silent(letter: WPARAM) -> bool {
    matches!(letter.0, 1 | 9 | 10 | 13 | 27 | 127)
}

/// The folder for something new beside a row, or in it.
pub(super) fn folder_of(row: &Row) -> PathBuf {
    let folder = if row.is_folder { Some(row.path.as_path()) } else { row.path.parent() };
    folder.unwrap_or(&row.path).to_path_buf()
}

/// How high the reason is in lines that are `width` wide.
fn note_height(name: &NameBox, width: i32, look: &menu::Look) -> i32 {
    let mut units: Vec<u16> = Dialog::text_of(name.note).encode_utf16().collect();
    let mut area = RECT { right: width.max(1), ..Default::default() };
    unsafe {
        let dc = GetDC(Some(name.note));
        let before = SelectObject(dc, look.font().into());
        DrawTextW(dc, &mut units, &mut area, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(dc, before);
        ReleaseDC(Some(name.note), dc);
    }
    area.bottom
}
