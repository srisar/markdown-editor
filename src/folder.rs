//! Reads folders for the explorer, on threads of their own, as a drive can take long to answer.
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use mdcore::explorer::{Entry, is_skipped};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, PWSTR, Result};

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
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let entries = read(&folder);
        let read = Box::into_raw(Box::new(Read { number, folder, entries }));
        unsafe {
            if PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(read as isize)).is_err() {
                drop(Box::from_raw(read));
            }
        }
    });
}

/// Folders first, and each in the order of their names.
fn read(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        // Windows gave these together with the name, so they cost nothing.
        let (kind, attributes) = (entry.file_type()?, entry.metadata()?.file_attributes());
        let name = entry.file_name();
        entries.push(Entry {
            is_folder: kind.is_dir() || kind.is_symlink_dir(),
            is_hidden: attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0 != 0 || is_skipped(&name),
            name,
        });
    }
    entries.sort_by_cached_key(|entry| (!entry.is_folder, order(&entry.name), entry.name.clone()));
    Ok(entries)
}

/// Sorts names as Windows does: `file2` comes before `file10`. Comparing such keys is much faster than asking Windows
/// about each two names.
fn order(name: &OsStr) -> Vec<u8> {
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
