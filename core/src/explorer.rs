//! The tree of a folder: what was read of it, which folders are open, and the rows that follow from that.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

/// The name in the row of something new, until it is typed. No file can have it.
pub const NEW: &str = "?";

/// Something in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub is_folder: bool,
    /// Whether it is only shown if one wants to see everything.
    pub is_hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// How many folders of the tree it is in.
    pub depth: usize,
    pub is_folder: bool,
    pub is_open: bool,
}

impl Row {
    pub fn name(&self) -> Cow<'_, str> {
        self.path.file_name().unwrap_or_default().to_string_lossy()
    }
}

/// Rows that came or went in one place, as they do when a folder is opened or closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Folded {
    pub first: usize,
    pub count: usize,
    pub is_open: bool,
}

pub fn folded(before: &[Row], after: &[Row]) -> Option<Folded> {
    let is_open = after.len() > before.len();
    let (short, long) = if is_open { (before, after) } else { (after, before) };
    let is_same = |(one, other): &(&Row, &Row)| one.path == other.path;
    let first = short.iter().zip(long).take_while(is_same).count();
    let rest = short.iter().rev().zip(long.iter().rev()).take_while(is_same).count();
    let count = long.len() - short.len();
    (count > 0 && first + rest >= short.len()).then_some(Folded { first, count, is_open })
}

/// Where a file is in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// It has a row, with this path.
    Here(PathBuf),
    /// This folder has to be read first.
    Unread(PathBuf),
    Nowhere,
}

pub struct Tree {
    root: PathBuf,
    pub shows_hidden: bool,
    /// What is in the folders that were read, in the order in which it is shown.
    read: HashMap<PathBuf, Vec<Entry>>,
    open: HashSet<PathBuf>,
}

/// Names in the folder that other programs made, deleted or changed.
#[derive(Default)]
pub struct Changes {
    /// These and the folders they are in, in small letters.
    names: HashSet<String>,
    folders: HashSet<String>,
    /// Whether there were too many to know them.
    pub is_all: bool,
    /// Whether one of them isn't in a folder that is skipped.
    pub is_seen: bool,
}

impl Changes {
    /// Adds something with its path in the folder `root`.
    pub fn add(&mut self, root: &Path, name: &Path) {
        let path = root.join(name);
        let folder = name.parent().unwrap_or(Path::new(""));
        self.is_all |= folder.iter().any(is_short);
        self.is_seen |= !name.iter().any(is_skipped);
        self.folders.insert(small(path.parent().unwrap_or(root)));
        self.names.insert(small(&path));
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.is_all
    }
}

/// Whether this may be the short name that Windows gave to a long one, such as `PROGRA~1`.
fn is_short(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.split_once('~').is_some_and(|(_, end)| end.starts_with(|letter: char| letter.is_ascii_digit()))
}

fn small(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Folders that are full of files which nobody edits.
pub fn is_skipped(name: &OsStr) -> bool {
    [".git", "node_modules"].iter().any(|skipped| name.eq_ignore_ascii_case(skipped))
}

impl Tree {
    pub fn new(root: PathBuf) -> Tree {
        Tree { root, shows_hidden: false, read: HashMap::new(), open: HashSet::new() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn was_read(&self, folder: &Path) -> bool {
        self.read.contains_key(folder)
    }

    /// Takes what is in a folder. Returns false if that was known.
    pub fn fill(&mut self, folder: &Path, entries: Vec<Entry>) -> bool {
        if self.read.get(folder) == Some(&entries) {
            return false;
        }
        let before = self.read.insert(folder.to_path_buf(), entries).unwrap_or_default();
        // A folder that is gone can come back with other files in it.
        let names = |entries: &[Entry]| -> HashSet<OsString> {
            entries.iter().filter(|entry| entry.is_folder).map(|entry| entry.name.clone()).collect()
        };
        let now = names(&self.read[folder]);
        let gone: Vec<_> = names(&before).difference(&now).map(|name| folder.join(name)).collect();
        if !gone.is_empty() {
            self.read.retain(|read, _| !gone.iter().any(|gone| read.starts_with(gone)));
        }
        true
    }

    /// The folder itself, and those in it that can be seen and are open.
    pub fn shown(&self) -> Vec<PathBuf> {
        let open = self.rows().into_iter().filter(|row| row.is_open).map(|row| row.path);
        std::iter::once(self.root.clone()).chain(open).collect()
    }

    /// Those of them to read again after changes.
    pub fn touched(&self, changes: &Changes) -> Vec<PathBuf> {
        let mut folders = self.shown();
        folders.retain(|folder| {
            // Instead of a folder, there can be another one with its name now.
            let is_other = |path: &Path| changes.names.contains(&small(path));
            changes.is_all || changes.folders.contains(&small(folder)) || folder.ancestors().any(is_other)
        });
        folders
    }

    pub fn open(&mut self, folder: &Path) {
        self.open.insert(folder.to_path_buf());
    }

    pub fn close(&mut self, folder: &Path) {
        self.open.remove(folder);
    }

    /// Something has another name now. An open folder stays open, with all that is known of it.
    pub fn rename(&mut self, from: &Path, to: &Path) {
        let entries = from.parent().and_then(|folder| self.read.get_mut(folder));
        let mut entries = entries.into_iter().flatten();
        if let Some(entry) = entries.find(|entry| Some(entry.name.as_os_str()) == from.file_name()) {
            entry.name = to.file_name().unwrap_or_default().to_os_string();
        }
        let follow = |path: PathBuf| moved(&path, from, to).unwrap_or(path);
        self.read = self.read.drain().map(|(folder, entries)| (follow(folder), entries)).collect();
        self.open = self.open.drain().map(follow).collect();
    }

    /// Something is gone, and what was in it, too.
    pub fn remove(&mut self, path: &Path) {
        if let Some(entries) = path.parent().and_then(|folder| self.read.get_mut(folder)) {
            entries.retain(|entry| Some(entry.name.as_os_str()) != path.file_name());
        }
        self.read.retain(|folder, _| !folder.starts_with(path));
        self.open.retain(|folder| !folder.starts_with(path));
    }

    pub fn close_all(&mut self) {
        self.open.clear();
    }

    /// The open folders, to open them again another time. Leaves out those that are gone.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let is_there = |folder: &PathBuf| {
            let entries = folder.parent().and_then(|above| self.read.get(above));
            // Without having looked there, it can't be told.
            entries.is_none_or(|all| all.iter().any(|entry| Some(entry.name.as_os_str()) == folder.file_name()))
        };
        let mut folders: Vec<_> = self.open.iter().filter(|folder| is_there(folder)).cloned().collect();
        folders.sort();
        folders
    }

    /// Folders that can be seen and are open, but that weren't read yet.
    pub fn unread(&self) -> Vec<PathBuf> {
        let rows = self.rows().into_iter();
        rows.filter(|row| row.is_open && !self.was_read(&row.path)).map(|row| row.path).collect()
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        self.add_rows(&self.root, 0, &mut rows);
        rows
    }

    fn add_rows(&self, folder: &Path, depth: usize, rows: &mut Vec<Row>) {
        for entry in self.read.get(folder).into_iter().flatten().filter(|entry| self.shows(entry)) {
            let path = folder.join(&entry.name);
            let is_open = entry.is_folder && self.open.contains(&path);
            rows.push(Row { path: path.clone(), depth, is_folder: entry.is_folder, is_open });
            if is_open {
                self.add_rows(&path, depth + 1, rows);
            }
        }
    }

    fn shows(&self, entry: &Entry) -> bool {
        self.shows_hidden || !entry.is_hidden
    }

    /// Opens the folders above a file, so that it has a row. Leaves them as they are if it isn't in the tree.
    pub fn reveal(&mut self, path: &Path) -> Found {
        let mut parts = path.components();
        for part in self.root.components() {
            if !parts.next().is_some_and(|other| is_same(part.as_os_str(), other.as_os_str())) {
                return Found::Nowhere;
            }
        }
        let mut parts = parts.peekable();
        let (mut place, mut above) = (self.root.clone(), Vec::new());
        while let Some(part) = parts.next() {
            let Some(entries) = self.read.get(&place) else { return Found::Unread(place) };
            let mut shown = entries.iter().filter(|entry| self.shows(entry));
            let Some(entry) = shown.find(|entry| is_same(&entry.name, part.as_os_str())) else { return Found::Nowhere };
            place.push(&entry.name);
            if parts.peek().is_none() {
                self.open.extend(above);
                return Found::Here(place);
            }
            if !entry.is_folder {
                return Found::Nowhere;
            }
            above.push(place.clone());
        }
        // The root itself has no row.
        Found::Nowhere
    }
}

/// Windows doesn't tell small letters from large ones.
fn is_same(one: &OsStr, other: &OsStr) -> bool {
    one == other || one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
}

/// Where something is after `from` was renamed to `to`. `None` if it wasn't in there.
pub fn moved(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let mut goes_on = |part: &OsStr| parts.next().is_some_and(|own| is_same(own.as_os_str(), part));
    let is_in = from.components().all(|part| goes_on(part.as_os_str()));
    let rest = parts.as_path();
    is_in.then(|| if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) })
}

/// The same place without `..` in it, as Windows reads it, and without a slash at the end.
pub fn straight(path: &Path) -> PathBuf {
    let mut all = PathBuf::new();
    for part in path.components() {
        match (part, all.components().next_back()) {
            (Component::ParentDir, Some(Component::Normal(_))) => {
                all.pop();
            }
            // There is nothing above a drive.
            (Component::ParentDir, Some(Component::RootDir)) => {}
            _ => all.push(part),
        }
    }
    all
}

/// Whether an open file closes together with `folder`. What is in the folder that is opened instead stays open.
pub fn closes_with(path: &Path, folder: &Path, next: Option<&Path>) -> bool {
    let path = straight(path);
    let is_in = |folder: &Path| moved(&path, folder, folder).is_some();
    is_in(folder) && !next.is_some_and(is_in)
}

/// The name as Windows will keep it, or why there can't be one like this.
pub fn check_name(typed: &str) -> Result<String, String> {
    // Windows leaves out dots and spaces at the end.
    let name = typed.trim_start().trim_end_matches(|letter: char| letter == '.' || letter.is_whitespace());
    if name.is_empty() {
        return Err("Type a name".into());
    }
    if let Some(letter) = name.chars().find(|letter| "<>:\"/\\|?*".contains(*letter)) {
        return Err(format!("A name can't have {letter} in it"));
    }
    if name.chars().any(char::is_control) {
        return Err("A name can only have letters, digits and signs".into());
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let is_port = |port| stem.strip_prefix(port).is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']));
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || is_port("COM") || is_port("LPT") {
        return Err(format!("Windows keeps the name {stem} for itself"));
    }
    if name.encode_utf16().count() > 255 {
        return Err("This name is too long".into());
    }
    Ok(name.to_string())
}

/// Whether Windows can find something by its path. It leaves out dots and spaces at the end, and so would take another
/// file for one that got such a name from another system.
pub fn is_reachable(path: &Path) -> bool {
    path.file_name().is_none_or(|name| !matches!(name.as_encoded_bytes().last(), Some(b'.' | b' ')))
}

/// How much of a name is selected when it is changed, in the units of Windows. The ending of a file mostly stays.
pub fn stem_len(name: &str, is_folder: bool) -> usize {
    let stem = name.rfind('.').filter(|&dot| dot > 0 && !is_folder).map_or(name, |dot| &name[..dot]);
    stem.encode_utf16().count()
}

/// The ending if the name before it is selected, or else that name. Without an ending, always the whole name.
pub fn other_part(name: &str, is_folder: bool, selected: Range<usize>) -> Range<usize> {
    let (stem, all) = (stem_len(name, is_folder), name.encode_utf16().count());
    if selected == (0..stem) && stem + 1 < all { stem + 1..all } else { 0..stem }
}

/// Adds the row of something new: a folder at the top of `folder`, a file before the other files. Returns false if
/// that folder can't be seen, or is closed.
pub fn add_new(rows: &mut Vec<Row>, root: &Path, folder: &Path, is_folder: bool) -> bool {
    let (start, depth) = if folder == root {
        (0, 0)
    } else {
        match position(rows, folder) {
            Some(row) if rows[row].is_open => (row + 1, rows[row].depth + 1),
            _ => return false,
        }
    };
    let is_behind = |row: &Row| row.depth < depth || is_folder || row.depth == depth && !row.is_folder;
    let place = rows[start..].iter().position(is_behind).map_or(rows.len(), |place| start + place);
    rows.insert(place, Row { path: folder.join(NEW), depth, is_folder, is_open: false });
    true
}

/// The row to select when one is deleted: the next in its folder, or else the one before, or the folder.
pub fn after_removing(rows: &[Row], row: usize) -> Option<usize> {
    let depth = rows[row].depth;
    let next = (row + 1..rows.len()).find(|&other| rows[other].depth <= depth);
    let near = next.filter(|&next| rows[next].depth == depth);
    near.or_else(|| rows[..row].iter().rposition(|other| other.depth <= depth))
}

/// The row of the folder that a row is in.
pub fn parent(rows: &[Row], row: usize) -> Option<usize> {
    rows[..row].iter().rposition(|other| other.depth < rows[row].depth)
}

pub fn position(rows: &[Row], path: &Path) -> Option<usize> {
    rows.iter().position(|row| row.path == path)
}

/// The next row below `from` whose name starts with a letter. After the last one, it goes on at the top.
pub fn next_with(rows: &[Row], from: Option<usize>, letter: char) -> Option<usize> {
    let small = |letter: char| letter.to_lowercase().next();
    let start = from.map_or(0, |row| row + 1);
    let mut order = (start..rows.len()).chain(0..start.min(rows.len()));
    order.find(|&row| rows[row].name().chars().next().and_then(small) == small(letter))
}

/// How wide the panel is in a window. The text keeps its room; 0 if there isn't enough for both.
pub fn width(wanted: i32, window: i32, least: i32, text: i32) -> i32 {
    let width = wanted.min(window - text);
    if width < least { 0 } else { width }
}
