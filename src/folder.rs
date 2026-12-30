//! Reads and watches folders for the explorer, on threads of their own, as a drive can take long to answer.
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{FileTypeExt, MetadataExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mdcore::explorer::{Changes, Entry, is_reachable, is_skipped};
use mdcore::file_search::Files;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PCWSTR, PWSTR, Result};

use crate::file_work::long;

/// Asks for a folder, at first showing `start`.
pub fn choose(owner: HWND, start: Option<&Path>) -> Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        if let Some(start) = start
            && let Ok(start) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None)
        {
            let _ = dialog.SetFolder(&start);
        }
        match dialog.Show(Some(owner)) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(Some(path))
    }
}

/// What is in a folder.
pub struct Read {
    /// That of the request.
    pub number: usize,
    pub folder: PathBuf,
    pub entries: io::Result<Vec<Entry>>,
}

/// Reads a folder and sends `message` to the window, with a `Box<Read>` in `lparam`.
pub fn read_later(window: HWND, message: u32, number: usize, folder: PathBuf) {
    let (window, name) = (window.0 as isize, folder.clone());
    let done = std::thread::Builder::new().spawn(move || {
        let entries = read(&folder);
        send(window, message, Read { number, folder, entries });
    });
    if let Err(error) = done {
        send(window, message, Read { number, folder: name, entries: Err(error) });
    }
}

/// Sends `message` with a `Box<T>` in `lparam`.
pub fn send<T>(window: isize, message: u32, content: T) {
    let content = Box::into_raw(Box::new(content));
    unsafe {
        if PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(content as isize)).is_err() {
            drop(Box::from_raw(content));
        }
    }
}

/// All files of a folder and of those in it.
pub struct Walked {
    /// That of the request.
    pub number: usize,
    pub files: Files,
    /// How long it took.
    pub time: Duration,
}

/// Looks through folders until it is done or dropped.
pub struct Walk(Arc<AtomicBool>);

impl Walk {
    /// Sets `stop` when it is dropped.
    pub fn new(stop: Arc<AtomicBool>) -> Walk {
        Walk(stop)
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// How many files, and how many folders, are looked at. A whole drive could have millions.
pub const MOST: usize = 100_000;

/// Waits for `delay`, looks through a folder and sends `message` to the window, with a `Box<Walked>` in `lparam`.
pub fn walk_later(
    window: HWND, message: u32, number: usize, folder: PathBuf, shows_hidden: bool, delay: Duration,
) -> Walk {
    let (window, stop) = (window.0 as isize, Arc::new(AtomicBool::new(false)));
    let walk_there = Walk(stop.clone());
    // Without a thread nothing is found, which is better than to end the program.
    let _ = std::thread::Builder::new().spawn(move || {
        std::thread::sleep(delay);
        let start = Instant::now();
        if let Some(files) = walk(&folder, shows_hidden, MOST, &stop) {
            send(window, message, Walked { number, files, time: start.elapsed() });
        }
    });
    walk_there
}

/// The files that the tree would show if all folders were open, sorted by their names. Those further up are looked at
/// first. `None` if it was stopped.
fn walk(root: &Path, shows_hidden: bool, most: usize, stop: &AtomicBool) -> Option<Files> {
    let mut files = Files::default();
    let mut waiting = VecDeque::from([PathBuf::new()]);
    while let Some(folder) = waiting.pop_front() {
        // What can't be read has no files that could be opened.
        let mut entries = list(&root.join(&folder)).unwrap_or_default();
        entries.retain(|listed| shows_hidden || !listed.entry.is_hidden);
        let number = files.add_folder(folder.clone());
        for Listed { entry, is_link, .. } in entries {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            // Links to folders can lead in circles.
            if entry.is_folder && !is_link {
                if number + waiting.len() + 1 < most {
                    waiting.push_back(folder.join(entry.name));
                } else {
                    files.is_cut = true;
                }
            } else if !entry.is_folder {
                if files.len() == most {
                    files.is_cut = true;
                    waiting.clear();
                    break;
                }
                files.add(number, entry.name);
            }
        }
    }
    files.sort_by_key(order);
    Some(files)
}

/// What other programs did in a folder.
pub struct Changed {
    /// That of the request.
    pub number: usize,
    /// `None` if Windows can't tell, or no longer. Then nothing more comes.
    pub changes: Option<Changes>,
}

/// Looks out for changes until it is dropped.
pub struct Watch(Arc<OwnedHandle>);

impl Drop for Watch {
    fn drop(&mut self) {
        signal(&self.0);
    }
}

/// Watches a folder with all that is in it, and sends `message` to the window, with a `Box<Changed>` in `lparam`.
pub fn watch(window: HWND, message: u32, number: usize, folder: PathBuf) -> Option<Watch> {
    let (window, stop) = (window.0 as isize, event(true).ok()?);
    let watch = Watch(stop.clone());
    let done = std::thread::Builder::new().spawn(move || {
        let tell = |changes| send(window, message, Changed { number, changes });
        if follow(&folder, &stop, |changes| tell(Some(changes))).is_err() {
            tell(None);
        }
    });
    done.ok().map(|_| watch)
}

/// Programs often change many files at once. They are told together after this time.
const GATHER: Duration = Duration::from_millis(250);

/// Tells what files and folders were made, deleted or have another name, until `stop` is set or Windows can't tell.
fn follow(folder: &Path, stop: &OwnedHandle, tell: impl Fn(Changes)) -> Result<()> {
    if is_removable(folder) {
        // Windows couldn't let go of a drive that someone wants to take out.
        return Err(ERROR_NOT_SUPPORTED.into());
    }
    let handle = |owned: &OwnedHandle| HANDLE(owned.as_raw_handle());
    let place = unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        let (name, access) = (long(folder), FILE_LIST_DIRECTORY.0);
        let place = CreateFileW(&name, access, share, None, OPEN_EXISTING, flags, None)?;
        OwnedHandle::from_raw_handle(place.0)
    };
    let ready = event(false)?;
    // Network drives take no more than 64 KB. In units of 4 bytes, as that is how what Windows writes is aligned.
    let mut buffer = vec![0u32; 16 * 1024];
    let mut changes = Changes::default();
    let mut due: Option<Instant> = None;
    loop {
        let mut state = OVERLAPPED { hEvent: handle(&ready), ..Default::default() };
        let names = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let (room, size) = (buffer.as_mut_ptr().cast(), 4 * buffer.len() as u32);
        unsafe {
            ReadDirectoryChangesW(handle(&place), room, size, true, names, None, Some(&mut state), None)?;
        }
        loop {
            if due.is_some_and(|due| due <= Instant::now()) {
                due = None;
                tell(std::mem::take(&mut changes));
            }
            // A bit longer, as it would wait for 0 ms again and again in the last one.
            let left = due.map(|due| due.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
            let events = [handle(stop), handle(&ready)];
            let event = unsafe { WaitForMultipleObjects(&events, false, left.unwrap_or(INFINITE)) };
            if event.0 == WAIT_OBJECT_0.0 + 1 {
                break;
            }
            if event != WAIT_TIMEOUT {
                // Windows still writes into the buffer until this is done.
                unsafe {
                    let _ = CancelIoEx(handle(&place), Some(&state));
                    let _ = GetOverlappedResult(handle(&place), &state, &mut 0, true);
                }
                return Ok(());
            }
        }
        let mut len = 0;
        match unsafe { GetOverlappedResult(handle(&place), &state, &mut len, false) } {
            Err(error) if error.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => len = 0,
            result => result?,
        }
        if len == 0 {
            // There were more than there is room for.
            changes.is_all = true;
        }
        for name in names_in(&buffer[..(len as usize).div_ceil(4)]) {
            changes.add(folder, Path::new(&name));
        }
        due.get_or_insert_with(|| Instant::now() + GATHER);
    }
}

/// The names in what Windows tells about changes: the place of the next one, what happened, the length and the name.
fn names_in(mut told: &[u32]) -> Vec<OsString> {
    let mut names = Vec::new();
    while let [next, _, len, rest @ ..] = told {
        let units = rest.iter().flat_map(|two| [*two as u16, (two >> 16) as u16]);
        names.push(OsString::from_wide(&units.take(*len as usize / 2).collect::<Vec<_>>()));
        told = if *next == 0 { &[] } else { told.get(*next as usize / 4..).unwrap_or_default() };
    }
    names
}

fn is_removable(folder: &Path) -> bool {
    const DRIVE_REMOVABLE: u32 = 2;
    let mut drive = [0; MAX_PATH as usize + 1];
    unsafe {
        GetVolumePathNameW(&HSTRING::from(folder), &mut drive).is_ok()
            && GetDriveTypeW(PCWSTR(drive.as_ptr())) == DRIVE_REMOVABLE
    }
}

/// Something to wait for. It stays set if `stays`, or else until one waited for it.
fn event(stays: bool) -> Result<Arc<OwnedHandle>> {
    unsafe { Ok(Arc::new(OwnedHandle::from_raw_handle(CreateEventW(None, stays, false, None)?.0))) }
}

fn signal(event: &OwnedHandle) {
    unsafe {
        let _ = SetEvent(HANDLE(event.as_raw_handle()));
    }
}

/// A file or folder in another one.
pub struct Listed {
    pub entry: Entry,
    /// Whether it is a link to another place.
    pub is_link: bool,
    /// Whether Windows would have to download it first.
    pub is_online: bool,
}

/// What is in a folder in any order.
pub fn list(folder: &Path) -> io::Result<Vec<Listed>> {
    if !is_reachable(folder) {
        return Err(io::Error::other("its name ends in a dot or a space"));
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        // Windows gave these together with the name, so they cost nothing.
        let (kind, attributes) = (entry.file_type()?, entry.metadata()?.file_attributes());
        let name = entry.file_name();
        let entry = Entry {
            is_folder: kind.is_dir() || kind.is_symlink_dir(),
            is_hidden: attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0 || is_skipped(&name),
            name,
        };
        entries.push(Listed { entry, is_link: kind.is_symlink(), is_online: is_online(attributes) });
    }
    Ok(entries)
}

/// Whether Windows would have to download a file with these attributes first.
pub fn is_online(attributes: u32) -> bool {
    let online = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    attributes & online.0 != 0
}

/// Folders first, and each in the order of their names.
fn read(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries: Vec<_> = list(folder)?.into_iter().map(|listed| listed.entry).collect();
    entries.sort_by_cached_key(|entry| (!entry.is_folder, order(&entry.name), entry.name.clone()));
    Ok(entries)
}

/// Sorts names as Windows does: `file2` comes before `file10`. Comparing such keys is much faster than asking Windows
/// about each two names.
pub fn order(name: &OsStr) -> Vec<u8> {
    let units: Vec<u16> = name.encode_wide().collect();
    let flags = LCMAP_SORTKEY | NORM_IGNORECASE.0 | SORT_DIGITSASNUMBERS.0;
    // For keys, the room is counted in bytes.
    let map = |key: Option<PWSTR>, room: usize| unsafe {
        LCMapStringW(LOCALE_USER_DEFAULT, flags, &units, key, room as i32) as usize
    };
    let mut key = vec![0; map(None, 0)];
    let len = map(Some(PWSTR(key.as_mut_ptr().cast())), key.len());
    key.truncate(len);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_as_in_windows() {
        let names = [
            "file10.txt", "file2.txt", "File1.txt", "file 3.txt", "file_4.txt", "file-5.txt", "file.txt", "file", "_a",
            ".gitignore", "a-b", "ab", "a b", "Äpfel", "Apfel", "Zebra", "zoo", "éclair", "eclair2", "007.md", "7.md",
            "10", "9", "(1)", "[x]", "#1", "~temp", "$x", "co-op", "coop", "naïve", "naive", "Straße", "Strasse",
            "தமிழ்", "日本", "a.b.c", "a.b", "1.10.0", "1.9.0", "package.json", "package-lock.json", "tsconfig.json",
            "tsconfig.node.json", "it's", "its",
        ];
        let mut ours: Vec<_> = names.to_vec();
        ours.sort_by_cached_key(|name| order(OsStr::new(name)));
        let mut theirs: Vec<_> = names.to_vec();
        theirs.sort_by(|one, other| unsafe { StrCmpLogicalW(&HSTRING::from(*one), &HSTRING::from(*other)) }.cmp(&0));
        assert_eq!(ours, theirs);
    }

    #[test]
    fn all_files_are_collected_but_not_those_of_skipped_folders() {
        let dir = std::env::temp_dir().join(format!("stryk-test-{}-walk", std::process::id()));
        for folder in ["src/app", ".git", "docs"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in ["b10.txt", "src/b9.txt", "src/app/a.txt", ".git/config", "docs/c.txt"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let stop = AtomicBool::new(false);
        let names = |shows_hidden, most| {
            let files = walk(&dir, shows_hidden, most, &stop).unwrap();
            let name = |file| files.path(file).to_string_lossy().replace('\\', "/");
            (files.find("").into_iter().map(name).collect::<Vec<_>>(), files.is_cut)
        };
        let all = ["src/app/a.txt", "src/b9.txt", "b10.txt", "docs/c.txt"];
        assert_eq!(names(false, 100), (all.map(String::from).to_vec(), false));
        assert!(names(true, 100).0.contains(&".git/config".to_string()));
        // Those further up come first.
        assert_eq!(names(false, 1), (vec!["b10.txt".to_string()], true));
        stop.store(true, Ordering::Relaxed);
        assert!(walk(&dir, false, 100, &stop).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_watched_folder_tells_what_is_different() {
        let dir = std::env::temp_dir().join(format!("stryk-test-{}-watch", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Src")).unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let stop = event(true).unwrap();
        let (folder, ask) = (dir.clone(), stop.clone());
        let thread = std::thread::spawn(move || follow(&folder, &ask, |changes| tell.send(changes).unwrap()));
        let mut tree = mdcore::explorer::Tree::new(dir.clone());
        let entries = read(&dir).unwrap();
        tree.fill(&dir, entries);
        tree.open(&dir.join("Src"));
        let next = || told.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        // It takes a moment until Windows listens.
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(dir.join("Src").join("new.rs"), "").unwrap();
        assert_eq!(tree.touched(&next()), [dir.join("Src")]);
        // Only names count, not what is in the files.
        std::fs::write(dir.join("Src").join("new.rs"), "text").unwrap();
        assert!(told.recv_timeout(std::time::Duration::from_millis(600)).is_err());
        // What happens in quick succession is told together.
        for number in 0..200 {
            std::fs::write(dir.join(format!("{number}.txt")), "").unwrap();
        }
        std::fs::remove_file(dir.join("Src").join("new.rs")).unwrap();
        let (mut touched, mut count) = (std::collections::HashSet::new(), 0);
        while touched.len() < 2 {
            touched.extend(tree.touched(&next()));
            count += 1;
        }
        assert!(count < 10, "{count} messages");
        // Asked to stop, it lets go of the folder.
        signal(&stop);
        thread.join().unwrap().unwrap();
        // It ends by itself when the folder is gone.
        let (folder, ask) = (dir.clone(), event(true).unwrap());
        let thread = std::thread::spawn(move || follow(&folder, &ask, |_| {}));
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(thread.join().unwrap().is_err());
    }

    #[test]
    fn a_folder_is_read_with_its_folders_first() {
        let dir = std::env::temp_dir().join(format!("stryk-test-{}-read", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("Node_Modules")).unwrap();
        for name in ["b10.txt", "b9.txt", "A.txt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let entries = read(&dir).unwrap();
        let names: Vec<_> = entries.iter().map(|entry| entry.name.to_str().unwrap()).collect();
        assert_eq!(names, ["Node_Modules", "src", "A.txt", "b9.txt", "b10.txt"]);
        assert_eq!(entries.iter().map(|entry| entry.is_folder).collect::<Vec<_>>(), [true, true, false, false, false]);
        assert_eq!(entries.iter().filter(|entry| entry.is_hidden).count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(read(&dir).is_err());
    }
}
