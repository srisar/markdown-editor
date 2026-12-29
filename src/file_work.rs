//! Makes, renames and deletes files and folders for the explorer.
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, Prefix};

use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::MoveFileW;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Result};

/// Makes an empty file or a folder. What is there already stays as it is.
pub fn create(path: &Path, is_folder: bool) -> io::Result<()> {
    let done = if is_folder {
        std::fs::create_dir(path)
    } else {
        OpenOptions::new().write(true).create_new(true).open(path).map(drop)
    };
    // For a file with the name of a folder, Windows says that the access is denied.
    done.map_err(|error| if path.symlink_metadata().is_ok() { io::ErrorKind::AlreadyExists.into() } else { error })
}

/// Gives something another name in its folder. Unlike the one in `std::fs`, this never replaces another file.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    unsafe { MoveFileW(&long(from), &long(to)) }
        .map_err(|error| io::Error::from_raw_os_error(error.code().0 & 0xFFFF))
}

/// A path that Windows takes even if it has more than 260 letters. `std::fs` does the same.
pub fn long(path: &Path) -> HSTRING {
    // Windows takes such a path as it is, with every `..` in it.
    let Ok(path) = std::path::absolute(path) else { return path.into() };
    let text = path.as_os_str();
    match path.components().next() {
        Some(Component::Prefix(prefix)) if path.is_absolute() => match prefix.kind() {
            Prefix::Disk(_) => [OsStr::new(r"\\?\"), text].join(OsStr::new("")).into(),
            Prefix::UNC(..) => {
                let rest: Vec<u16> = text.encode_wide().skip(2).collect();
                [OsStr::new(r"\\?\UNC\"), &OsString::from_wide(&rest)].join(OsStr::new("")).into()
            }
            _ => text.into(),
        },
        _ => text.into(),
    }
}

/// Moves something to the recycle bin. Where there is none, Windows asks whether to delete it for good. Windows also
/// tells what is in the way, such as a program that uses the file. Returns false if the user stopped it there.
pub fn recycle(owner: HWND, path: &Path) -> Result<bool> {
    unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        work.SetOwnerWindow(owner)?;
        // Without the last one, the folder `page_files` would go with `page.html`.
        let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NO_CONNECTED_ELEMENTS;
        work.SetOperationFlags(flags)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        work.DeleteItem(&item, None)?;
        let done = work.PerformOperations();
        if work.GetAnyOperationsAborted()?.as_bool() {
            return Ok(false);
        }
        done.map(|()| true)
    }
}

/// Why something didn't work, in words for a small place.
pub fn reason(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::AlreadyExists {
        return "This name is taken".into();
    }
    let text = error.to_string();
    text.split(" (os error").next().unwrap_or_default().trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("stryk-test-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn nothing_is_replaced() {
        let dir = folder("work");
        let (one, two, sub) = (dir.join("one.txt"), dir.join("two.txt"), dir.join("sub"));
        create(&one, false).unwrap();
        create(&sub, true).unwrap();
        fs::write(&one, "1").unwrap();
        fs::write(&two, "2").unwrap();
        for taken in [&one, &sub] {
            for is_folder in [false, true] {
                assert_eq!(reason(&create(taken, is_folder).unwrap_err()), "This name is taken");
            }
            assert_eq!(reason(&rename(&two, taken).unwrap_err()), "This name is taken");
        }
        assert_eq!(fs::read_to_string(&one).unwrap(), "1");
        assert_eq!(fs::read_to_string(&two).unwrap(), "2");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_size_of_letters_can_change() {
        let dir = folder("case");
        create(&dir.join("readme.md"), false).unwrap();
        create(&dir.join("src"), true).unwrap();
        rename(&dir.join("readme.md"), &dir.join("README.md")).unwrap();
        rename(&dir.join("src"), &dir.join("Src")).unwrap();
        let mut names: Vec<_> = fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["README.md", "Src"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn long_paths_are_marked() {
        let long = |path: &str| long(Path::new(path)).to_string_lossy();
        assert_eq!(long(r"C:\a\b.txt"), r"\\?\C:\a\b.txt");
        assert_eq!(long(r"\\server\share\b.txt"), r"\\?\UNC\server\share\b.txt");
        assert_eq!(long(r"\\?\C:\a"), r"\\?\C:\a");
        assert_eq!(long(r"C:\a\c\..\b.txt"), r"\\?\C:\a\b.txt");
    }

    #[test]
    fn reasons_are_short() {
        let dir = folder("reason");
        let error = rename(&dir.join("none"), &dir.join("other")).unwrap_err();
        let text = reason(&error);
        assert!(!text.is_empty() && !text.contains("os error") && !text.ends_with('.'), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
