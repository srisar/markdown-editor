//! The tree of a folder: what was read of it, which folders are open, and the rows that follow from that.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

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
        self.read.insert(folder.to_path_buf(), entries);
        true
    }

    pub fn open(&mut self, folder: &Path) {
        self.open.insert(folder.to_path_buf());
    }

    pub fn close(&mut self, folder: &Path) {
        self.open.remove(folder);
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
