//! Loading and saving, written so that a failed save never destroys the old file.
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use mdcore::insert::free_name;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, MOVE_FILE_FLAGS, MoveFileExW, REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};
use windows::core::{HSTRING, PCWSTR};

/// What Windows calls a drive that is on another computer.
const DRIVE_REMOTE: u32 = 4;

/// Identifies a version of a file, to notice changes made by other programs.
pub type Stamp = (SystemTime, u64);

/// Instead of the version of a file: it was seen that the file isn't there any more.
pub const LOST: Stamp = (SystemTime::UNIX_EPOCH, u64::MAX);
/// How long to wait for other computers.
const WAIT: Duration = Duration::from_secs(1);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Which of `paths` leads to the same file as `path`, however they are written. Looking for a file on another computer
/// that is switched off can take half a minute: without `can_wait`, only the names of those are compared.
pub fn position(paths: &[Option<PathBuf>], path: &Path, can_wait: bool) -> Option<usize> {
    let lower = |path: &Path| path.as_os_str().to_string_lossy().to_lowercase();
    let same_name = |other: &Option<PathBuf>| other.as_deref().is_some_and(|other| lower(other) == lower(path));
    paths.iter().position(same_name).or_else(|| {
        let real = std::fs::canonicalize(path).ok()?;
        let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
        paths.iter().position(|other| {
            other.as_deref().is_some_and(|other| {
                let is_likely = || name(other) == name(path) || name(other) == name(&real);
                (!is_far(other) || can_wait && is_likely())
                    && std::fs::canonicalize(other).is_ok_and(|other| other == real)
            })
        })
    })
}

/// Whether a file is on another computer.
pub fn is_far(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root = HSTRING::from(format!("{}:\\", letter as char));
            unsafe { GetDriveTypeW(&root) == DRIVE_REMOTE }
        }
        _ => false,
    }
}

/// Whether a file was deleted or got another name. That isn't known while its drive isn't there.
pub fn is_gone(path: &Path) -> bool {
    path.try_exists().is_ok_and(|exists| !exists) && path.ancestors().last().is_some_and(Path::is_dir)
}

/// What is asked about these files, such as whether they are gone. If another computer doesn't tell soon, the answer is
/// no, or none.
pub fn ask_all<T>(paths: Vec<Option<PathBuf>>, ask: fn(&Path) -> T) -> Vec<T>
where
    T: Default + Send + 'static,
{
    let mut answers: Vec<T> = paths.iter().map(|_| T::default()).collect();
    let (tell, told) = mpsc::channel();
    let mut waiting = 0;
    for (index, path) in paths.into_iter().enumerate() {
        let Some(path) = path else { continue };
        if !is_far(&path) {
            answers[index] = ask(&path);
            continue;
        }
        let tell = tell.clone();
        let look = move || {
            let _ = tell.send((index, ask(&path)));
        };
        waiting += std::thread::Builder::new().spawn(look).is_ok() as usize;
    }
    let end = Instant::now() + WAIT;
    for _ in 0..waiting {
        let Ok((index, answer)) = told.recv_timeout(end.saturating_duration_since(Instant::now())) else { break };
        answers[index] = answer;
    }
    answers
}

/// The same for one file.
pub fn soon<T: Default + Send + 'static>(path: &Path, ask: fn(&Path) -> T) -> T {
    ask_all(vec![Some(path.to_path_buf())], ask).pop().unwrap_or_default()
}

/// Writes to a temporary file next to the target, then swaps it in.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Follow links, so that a linked file is updated rather than replaced by a copy.
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let exists = target.exists();
    if exists {
        // Fail early, before writing anything, if the file is read-only or locked.
        std::fs::OpenOptions::new().write(true).open(&target)?;
    }
    let written = swap(&target, bytes);
    if written.is_err() && exists {
        // Some folders allow changing files but not creating them, and some
        // network drives can't swap files. Writing in place still works there.
        return std::fs::write(&target, bytes);
    }
    written
}

/// The same, but leaves the file as it is if that isn't possible.
pub fn swap(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = temporary_name(target);
    if let Err(error) = write_new(&temporary, bytes) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    if target.exists() {
        return replace(target, &temporary).or_else(|error| settle(target, &temporary, error));
    }
    std::fs::rename(&temporary, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// After a file couldn't be replaced. Windows can stop halfway, for example if another program opens the new file at
/// that moment. Then the old one is gone, and the new one is the only one with the text.
fn settle(target: &Path, temporary: &Path, error: io::Error) -> io::Result<()> {
    for pause in [0, 20, 100, 500] {
        std::thread::sleep(Duration::from_millis(pause));
        match target.try_exists() {
            Ok(true) => {
                let _ = std::fs::remove_file(temporary);
                return Err(error);
            }
            // This doesn't replace a file that somebody else has put there meanwhile.
            Ok(false) if rename_new(temporary, target).is_ok() => return Ok(()),
            _ => {}
        }
    }
    let name = temporary.file_name().unwrap_or_default().to_string_lossy();
    Err(io::Error::other(format!("its text is in {name} now ({error})")))
}

fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (HSTRING::from(from), HSTRING::from(to));
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(plain)
}

/// The error with the number that the functions for files of `std` give it.
fn plain(error: windows::core::Error) -> io::Error {
    match WIN32_ERROR::from_error(&error) {
        Some(number) => io::Error::from_raw_os_error(number.0 as i32),
        None => io::Error::other(error),
    }
}

/// Puts a picture into `folder` and returns where it went. An existing file is never
/// overwritten: the same picture is reused, and a different one gets a new name.
pub fn add_picture(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let differs = |name: &str| {
        let path = folder.join(name);
        path.exists() && std::fs::read(path).ok().as_deref() != Some(bytes)
    };
    let path = folder.join(free_name(name, differs));
    if !path.exists() {
        save(&path, bytes)?;
    }
    Ok(path)
}

/// The settings in `folder`. Until there are any, those that the program had under its old name.
pub fn read_settings(folder: &Path) -> Option<String> {
    let read = |folder: &Path| std::fs::read_to_string(folder.join("settings.txt")).ok();
    read(folder).or_else(|| read(&folder.with_file_name("Markdown Editor")))
}

fn temporary_name(target: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(".{}.tmp", std::process::id()));
    target.with_file_name(name)
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Unlike a rename, this keeps the original's permissions and creation date.
fn replace(target: &Path, replacement: &Path) -> io::Result<()> {
    let (target, replacement) = (HSTRING::from(target), HSTRING::from(replacement));
    let flags = REPLACEFILE_IGNORE_MERGE_ERRORS;
    unsafe { ReplaceFileW(&target, &replacement, PCWSTR::null(), flags, None, None) }.map_err(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_not_lost_if_windows_stops_halfway() {
        let dir = folder("halfway");
        let (target, temporary) = (dir.join("a.txt"), dir.join(".a.txt.1.tmp"));
        let error = || io::Error::other("stopped");
        std::fs::write(&temporary, "new").unwrap();
        assert!(settle(&target, &temporary, error()).is_ok());
        assert_eq!((std::fs::read(&target).unwrap(), temporary.exists()), (b"new".to_vec(), false));
        // The old one is still there.
        std::fs::write(&temporary, "newer").unwrap();
        assert_eq!(settle(&target, &temporary, error()).unwrap_err().to_string(), "stopped");
        assert_eq!((std::fs::read(&target).unwrap(), temporary.exists()), (b"new".to_vec(), false));
        // Another program keeps the new one from getting its name.
        std::fs::remove_file(&target).unwrap();
        std::fs::write(&temporary, "newest").unwrap();
        use std::os::windows::fs::OpenOptionsExt;
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(&temporary).unwrap();
        let told = settle(&target, &temporary, error()).unwrap_err().to_string();
        assert_eq!(told, "its text is in .a.txt.1.tmp now (stopped)");
        drop(lock);
        assert_eq!(std::fs::read(&temporary).unwrap(), b"newest");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_does_not_wait_for_other_computers() {
        let dir = folder("elsewhere");
        std::fs::write(dir.join("here.txt"), "").unwrap();
        // No computer can have this address.
        let far = |name: &str| Some(PathBuf::from(format!(r"\\0.0.0.1\none\{name}")));
        let paths = vec![Some(dir.join("here.txt")), far("a"), Some(dir.join("gone.txt")), None, far("b")];
        let start = Instant::now();
        assert_eq!(ask_all(paths, is_gone), [false, false, true, false, false]);
        assert!(start.elapsed() < WAIT * 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mdeditor-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn added_pictures_never_overwrite_others() {
        let dir = folder("pictures");
        let images = dir.join("images");
        assert_eq!(add_picture(&images, "a.png", b"one").unwrap(), images.join("a.png"));
        assert_eq!(add_picture(&images, "a.png", b"one").unwrap(), images.join("a.png"));
        assert_eq!(add_picture(&images, "a.png", b"two").unwrap(), images.join("a-2.png"));
        assert_eq!(add_picture(&images, "a.png", b"two").unwrap(), images.join("a-2.png"));
        assert_eq!(std::fs::read(images.join("a.png")).unwrap(), b"one");
        assert_eq!(names(&images), ["a-2.png", "a.png"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saves_new_and_existing_files_without_leftovers() {
        let dir = folder("both");
        let path = dir.join("é.md");
        save(&path, b"one").unwrap();
        save(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(names(&dir), ["é.md"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_replaced_keeps_its_content() {
        let dir = folder("readonly");
        let path = dir.join("a.md");
        std::fs::write(&path, "old").unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        assert!(save(&path, b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(names(&dir), ["a.md"]);
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_only_gone_if_its_drive_is_there() {
        let dir = folder("gone");
        std::fs::write(dir.join("a.md"), "").unwrap();
        assert!(!is_gone(&dir.join("a.md")));
        assert!(is_gone(&dir.join("b.md")) && is_gone(&dir.join("no folder").join("b.md")));
        let free = ('D'..='Z').find(|letter| !Path::new(&format!("{letter}:\\")).exists()).unwrap();
        assert!(!is_gone(Path::new(&format!("{free}:\\notes\\b.md"))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_from_before_the_new_name_are_used_until_there_are_new_ones() {
        let dir = folder("old name");
        let (new, old) = (dir.join("Stryk"), dir.join("Markdown Editor"));
        assert_eq!(read_settings(&new), None);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.txt"), "theme=dark").unwrap();
        assert_eq!(read_settings(&new).as_deref(), Some("theme=dark"));
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(read_settings(&new).as_deref(), Some("theme=dark"));
        std::fs::write(new.join("settings.txt"), "theme=light").unwrap();
        assert_eq!(read_settings(&new).as_deref(), Some("theme=light"));
        assert_eq!(std::fs::read(old.join("settings.txt")).unwrap(), b"theme=dark");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_the_same_however_its_path_is_written() {
        let dir = folder("same");
        let (one, other) = (dir.join("One.md"), dir.join("two.md"));
        std::fs::write(&one, "1").unwrap();
        std::fs::write(&other, "1").unwrap();
        let is_same = |one: &Path, other: &Path| position(&[None, Some(one.to_path_buf())], other, true) == Some(1);
        assert!(is_same(&one, &dir.join("ONE.MD")));
        assert!(is_same(&one, &dir.join(".").join("..").join(dir.file_name().unwrap()).join("one.md")));
        assert!(!is_same(&one, &other));
        // Files that aren't there yet only have their names.
        assert!(is_same(&dir.join("new.md"), &dir.join("New.md")));
        assert!(!is_same(&dir.join("new.md"), &dir.join("newer.md")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        assert!(save(&folder("missing").join("no/a.md"), b"x").is_err());
    }
}
