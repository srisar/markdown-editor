//! Replaces something in many files, or takes that back, on threads of its own.
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

use mdcore::folder_search::{Line, Query};
use mdcore::replace::{State, Undo, apply};
use mdcore::text;
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, HWND};

use crate::file_work::long;
use crate::files;
use crate::folder::send;

/// Why nothing was done in a text.
pub const IS_OTHER: &str = "it was changed since the search";
pub const WAS_CHANGED: &str = "it was changed since then";
const NO_ENCODING: &str = "its encoding can't hold the new text";

/// What is looked for, and what to put there.
pub struct New {
    pub query: Query,
    pub with: String,
}

/// The matches to replace in a text: these lines were found, without those that are left out.
pub struct Chosen {
    pub lines: Vec<Line>,
    pub left_out: Vec<bool>,
    /// How many matches were looked for at most.
    pub most: usize,
    pub new: Arc<New>,
}

pub enum What {
    Replace(Chosen),
    TakeBack(Undo),
}

/// How a text changes.
pub struct Edit {
    /// The places in the text, in their order, and what comes there. There are none if it is as it should be.
    pub edits: Vec<(Range<usize>, String)>,
    /// What takes it back, if this isn't done for that.
    pub undo: Option<Undo>,
    /// How many matches these are.
    pub count: usize,
}

impl What {
    pub fn edit(&self, text: &str) -> Result<Edit, &'static str> {
        match self {
            What::Replace(Chosen { lines, left_out, most, new }) => {
                let places = new.query.chosen(text, lines, left_out, *most).ok_or(IS_OTHER)?;
                let undo = Undo::new(text, &places, &new.with).1;
                let edits = places.into_iter().map(|place| (place, new.with.clone())).collect();
                Ok(Edit { edits, count: undo.count(), undo: Some(undo) })
            }
            What::TakeBack(undo) => {
                let edits = match undo.state(text) {
                    State::After => undo.edits().into_iter().map(|(place, before)| (place, before.into())).collect(),
                    State::Before => Vec::new(),
                    State::Other => return Err(WAS_CHANGED),
                };
                Ok(Edit { edits, undo: None, count: undo.count() })
            }
        }
    }

    pub fn failed(self, path: PathBuf, why: String) -> Done {
        let undo = match self {
            // It isn't possible any more, or maybe later.
            What::TakeBack(undo) if why != WAS_CHANGED => Some(undo),
            _ => None,
        };
        Done { failed: vec![Failed { path, why, undo }], ..Default::default() }
    }
}

pub struct Failed {
    pub path: PathBuf,
    pub why: String,
    /// What can still be taken back, if this was to take it back.
    pub undo: Option<Undo>,
}

#[derive(Default)]
pub struct Done {
    /// What can be taken back now. There is none after taking it back.
    pub changed: Vec<(PathBuf, Undo)>,
    /// How many matches were replaced or taken back, and in how many files.
    pub count: (usize, usize),
    pub failed: Vec<Failed>,
}

impl Done {
    pub fn one(path: PathBuf, edit: Edit) -> Done {
        let changed = edit.undo.into_iter().map(|undo| (path.clone(), undo)).collect();
        Done { changed, count: (edit.count, 1), failed: Vec::new() }
    }

    pub fn add(&mut self, other: Done) {
        self.changed.extend(other.changed);
        self.count = (self.count.0 + other.count.0, self.count.1 + other.count.1);
        self.failed.extend(other.failed);
    }
}

/// Does this with all files and sends `message` to the window, with a `Box<Done>` in `lparam`.
pub fn start(window: HWND, message: u32, files: Vec<(PathBuf, What)>) -> io::Result<JoinHandle<()>> {
    let window = window.0 as isize;
    std::thread::Builder::new().spawn(move || send(window, message, work(files)))
}

fn work(files: Vec<(PathBuf, What)>) -> Done {
    // More of them don't make a drive faster, but looking for viruses in each file is.
    let count = std::thread::available_parallelism().map_or(2, |count| count.get().clamp(1, 4)).min(files.len());
    let files: Vec<_> = files.into_iter().map(|file| Mutex::new(Some(file))).collect();
    let slots: Vec<OnceLock<Done>> = files.iter().map(|_| OnceLock::new()).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((file, slot)) = files.get(index).zip(slots.get(index)) else { return };
            let Some((path, what)) = file.lock().ok().and_then(|mut file| file.take()) else { continue };
            let done = match rewrite(&path, &what) {
                Ok(edit) => Done::one(path, edit),
                Err(why) => what.failed(path, why),
            };
            let _ = slot.set(done);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..count {
            // With fewer threads it only takes longer.
            let _ = std::thread::Builder::new().spawn_scoped(scope, work);
        }
        work();
    });
    let mut all = Done::default();
    slots.into_iter().filter_map(OnceLock::into_inner).for_each(|done| all.add(done));
    all
}

/// Changes the text of a file. It keeps its encoding, or else stays as it is.
fn rewrite(path: &Path, what: &What) -> Result<Edit, String> {
    // Of a link, it is the file that changes.
    let real = match std::fs::canonicalize(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Err(reason(error)),
        // Some drives can't tell.
        real => real.unwrap_or_else(|_| PathBuf::from(long(path).to_os_string())),
    };
    let bytes = std::fs::read(&real).map_err(reason)?;
    if !text::is_text(&bytes) {
        return Err(IS_OTHER.into());
    }
    let (before, encoding) = text::decode(&bytes);
    let edit = what.edit(&before)?;
    if !edit.edits.is_empty() {
        let (bytes, used) = text::encode(&apply(&before, &edit.edits), encoding);
        if used != encoding {
            return Err(NO_ENCODING.into());
        }
        // This would swap even a file that is protected.
        std::fs::OpenOptions::new().write(true).open(&real).map_err(reason)?;
        // Unlike after saving, there is no other copy of the text if that went wrong halfway.
        files::swap(&real, &bytes).map_err(reason)?;
    }
    Ok(edit)
}

fn reason(error: io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => "it isn't there any more".into(),
        ErrorKind::PermissionDenied => "it is protected from changes".into(),
        _ if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) => "another program uses it".into(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> Query {
        Query::new("city", false, false).unwrap()
    }

    /// Writes files into a new folder, and says what to replace in them.
    fn files(name: &str, with: &str, files: &[(&str, &[u8])]) -> Vec<(PathBuf, What)> {
        let dir = std::env::temp_dir().join(format!("stryk-replace-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let new = Arc::new(New { query: query(), with: with.into() });
        let make = |(name, bytes): &(&str, &[u8])| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            let lines = query().lines(&text::decode(bytes).0, 100).lines;
            let left_out = vec![false; lines.len()];
            (path, What::Replace(Chosen { lines, left_out, most: 100, new: new.clone() }))
        };
        files.iter().map(make).collect()
    }

    fn clean(paths: &[PathBuf]) {
        paths.iter().for_each(|path| std::fs::remove_file(path).unwrap());
        // It would fail if there was something left, such as a temporary file.
        std::fs::remove_dir(paths[0].parent().unwrap()).unwrap();
    }

    #[test]
    fn files_keep_their_encoding_and_get_back_what_they_had() {
        let wide: Vec<u8> = "\u{FEFF}Große City\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let before: [(&str, &[u8]); 4] = [
            ("utf8", "\u{FEFF}größte City\r\ncity\n".as_bytes()), ("old", b"gr\xF6\xDFte City\n\rcity"),
            ("wide", &wide), ("plain", b"city"),
        ];
        let jobs = files("encodings", "Dörfer", &before);
        let paths: Vec<_> = jobs.iter().map(|(path, _)| path.clone()).collect();
        let done = work(jobs);
        assert_eq!((done.count, done.failed.len()), ((6, 4), 0));
        let read = |index: usize| std::fs::read(&paths[index]).unwrap();
        assert_eq!(read(0), "\u{FEFF}größte Dörfer\r\nDörfer\n".as_bytes());
        assert_eq!(read(1), b"gr\xF6\xDFte D\xF6rfer\n\rD\xF6rfer");
        assert_eq!(text::decode(&read(2)), ("Große Dörfer\r\n".into(), text::Encoding::Utf16Le));
        assert_eq!(read(3), "Dörfer".as_bytes());
        // One of them is as it was already, and one is another one.
        std::fs::write(&paths[0], before[0].1).unwrap();
        std::fs::write(&paths[3], "Dörfer!").unwrap();
        let jobs = done.changed.into_iter().map(|(path, undo)| (path, What::TakeBack(undo))).collect();
        let done = work(jobs);
        assert_eq!((done.count, done.changed.len(), done.failed.len()), ((5, 3), 0, 1));
        assert_eq!((done.failed[0].why.as_str(), done.failed[0].undo.is_none()), (WAS_CHANGED, true));
        (0..3).for_each(|index| assert_eq!(read(index), before[index].1));
        assert_eq!(read(3), "Dörfer!".as_bytes());
        clean(&paths);
    }

    #[test]
    fn a_file_that_cannot_be_changed_stays_as_it_is() {
        let before: [(&str, &[u8]); 5] =
            [("a", b"city"), ("b", b"\xE4 city"), ("c", b"city"), ("d", b"city"), ("e", b"city")];
        let jobs = files("refused", "→", &before);
        let paths: Vec<_> = jobs.iter().map(|(path, _)| path.clone()).collect();
        let protect = |path: &Path, is_on: bool| {
            let mut rights = std::fs::metadata(path).unwrap().permissions();
            rights.set_readonly(is_on);
            std::fs::set_permissions(path, rights).unwrap();
        };
        protect(&paths[0], true);
        std::fs::write(&paths[2], "a city").unwrap();
        std::fs::remove_file(&paths[3]).unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&paths[4]).unwrap();
        let done = work(jobs);
        drop(lock);
        let why: Vec<_> = done.failed.iter().map(|failed| failed.why.as_str()).collect();
        let gone = "it isn't there any more";
        assert_eq!(why, ["it is protected from changes", NO_ENCODING, IS_OTHER, gone, "another program uses it"]);
        assert_eq!((done.count, done.changed.len()), ((0, 0), 0));
        protect(&paths[0], false);
        assert_eq!(std::fs::read(&paths[0]).unwrap(), b"city");
        assert_eq!(std::fs::read(&paths[1]).unwrap(), b"\xE4 city");
        std::fs::write(&paths[3], "").unwrap();
        clean(&paths);
    }
}
