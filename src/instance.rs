//! Several windows of the program know each other, so that a file can go to one that is already open.
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

/// How long another window has to answer, in milliseconds.
const PATIENCE: u32 = 2000;
/// Says that the data of a message are paths, and in which form.
const PATHS: usize = 0x5354_0001;
/// Go with it: which windows are to take the paths. Up to version 0.25 it was 0, and every window took them.
pub const FROM_OLDER: usize = 0;
const ANY: usize = 1;
pub const IF_OPEN: usize = 2;
pub const IF_EMPTY: usize = 3;
/// The answers. Without one, it is 0.
pub const TAKEN: isize = 1;
pub const REFUSED: isize = 2;

/// Properties of a window: what it has in common with others, when it was last used, the folder in its explorer, and
/// that it knows `IF_OPEN` and `IF_EMPTY`.
const FAMILY: PCWSTR = w!("StrykFamily");
const USED: PCWSTR = w!("StrykUsed");
const FOLDER: PCWSTR = w!("StrykFolder");
const REFUSES: PCWSTR = w!("StrykRefuses");
/// The bit in the number of a family that is set for windows that run as administrator.
const ADMIN: usize = 2;

/// The windows that share their settings. One that runs as administrator doesn't take files of others, nor they its.
#[derive(Clone, Copy, PartialEq)]
pub struct Family(usize);

impl Family {
    pub fn new(config: Option<&Path>) -> Family {
        let is_admin = unsafe { IsUserAnAdmin() }.as_bool();
        Family::of(&config.map(|folder| folder.to_string_lossy().to_lowercase()).unwrap_or_default(), is_admin)
    }

    fn of(folder: &str, is_admin: bool) -> Family {
        // A property that is 0 looks like none.
        Family(hash(folder) & !ADMIN | 1 | if is_admin { ADMIN } else { 0 })
    }

    /// The window becomes one of the family.
    pub fn join(self, window: HWND) {
        unsafe {
            let _ = SetPropW(window, FAMILY, Some(HANDLE(self.0 as _)));
            let _ = SetPropW(window, REFUSES, Some(HANDLE(1 as _)));
        }
        was_used(window);
    }

    /// Lets nobody else of the family look for a window or open one. Waits this long for others.
    pub fn lock(self, patience: u32) -> Option<Lock> {
        Lock::new(&format!("Local\\Stryk-{:x}", self.0), patience)
    }

    /// Lets nobody else read or write the settings, whether run as administrator or not.
    pub fn lock_settings(self) -> Option<Lock> {
        Lock::new(&format!("Local\\Stryk-settings-{:x}", self.0 & !ADMIN), PATIENCE)
    }

    /// Gives files or folders to a window that is open, and shows it. Returns false if they are to get a new one.
    pub fn hand_over(self, paths: &[PathBuf], has_folder: bool, wants_own: bool) -> bool {
        let refuses = |window: &HWND| unsafe {
            !GetPropW(*window, REFUSES).is_invalid() && !IsHungAppWindow(*window).as_bool()
        };
        let mut windows: Vec<_> = self.windows().filter(refuses).collect();
        // One that doesn't answer isn't asked again: that would take as long once more.
        let mut silent = Vec::new();
        for window in &windows {
            match ask(*window, IF_OPEN, paths) {
                TAKEN => return true,
                0 => silent.push(*window),
                _ => {}
            }
        }
        if wants_own {
            windows.retain(|window| !silent.contains(window));
            return windows.iter().any(|window| ask(*window, IF_EMPTY, paths) == TAKEN);
        }
        let file = paths.first().filter(|_| !has_folder);
        let window = file.and_then(|file| self.with_folder_of(file)).or_else(|| self.last_used());
        window.is_some_and(|window| !silent.contains(&window) && ask(window, ANY, paths) == TAKEN)
    }

    /// Where the windows are.
    pub fn places(self) -> Vec<(i32, i32)> {
        let place = |window| {
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            unsafe { GetWindowPlacement(window, &mut place) }.ok()?;
            Some((place.rcNormalPosition.left, place.rcNormalPosition.top))
        };
        self.windows().filter_map(place).collect()
    }

    /// Whether there is a window with the same settings, run as administrator or not.
    pub fn has_window(self) -> bool {
        windows().iter().any(|(_, family)| family & !ADMIN == self.0 & !ADMIN)
    }

    /// Whether there is another window with the same settings than this one.
    pub fn has_other(self, own: HWND) -> bool {
        windows().iter().any(|(window, family)| *window != own && family & !ADMIN == self.0 & !ADMIN)
    }

    fn last_used(self) -> Option<HWND> {
        self.windows().max_by_key(|window| unsafe { GetPropW(*window, USED) }.0 as usize)
    }

    /// The window whose explorer has this folder, or the nearest one around the file.
    fn with_folder_of(self, path: &Path) -> Option<HWND> {
        let windows: Vec<_> = self.windows().collect();
        let has = |window: HWND, number| unsafe { GetPropW(window, FOLDER) }.0 as usize == number;
        path.ancestors().map(number_of).find_map(|number| windows.iter().copied().find(|window| has(*window, number)))
    }

    fn windows(self) -> impl Iterator<Item = HWND> {
        windows().into_iter().filter(move |(_, family)| *family == self.0).map(|(window, _)| window)
    }
}

/// What the window answers. If it takes the paths, it is shown.
fn ask(window: HWND, why: usize, paths: &[PathBuf]) -> isize {
    let text = pack(paths);
    let data = COPYDATASTRUCT {
        dwData: PATHS,
        cbData: size_of_val(&text[..]) as u32,
        lpData: text.as_ptr().cast_mut().cast(),
    };
    let mut answer = 0;
    unsafe {
        SendMessageTimeoutW(
            window, WM_COPYDATA, WPARAM(why), LPARAM(&raw const data as isize), SMTO_ABORTIFHUNG, PATIENCE,
            Some(&mut answer),
        );
        if answer as isize != TAKEN {
            return answer as isize;
        }
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        // This program was just started by the user, and so it may do that. A dialog comes with its window.
        let _ = SetForegroundWindow(GetLastActivePopup(window));
    }
    TAKEN
}

/// FNV-1a, which stays the same in every version of the program.
fn hash(text: &str) -> usize {
    let next = |hash: u64, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01B3);
    text.bytes().fold(0xCBF2_9CE4_8422_2325, next) as usize
}

/// The number that stands for a folder. A property that is 0 looks like none.
fn number_of(folder: &Path) -> usize {
    hash(&folder.components().collect::<PathBuf>().to_string_lossy().to_lowercase()) | 1
}

/// Lets others know which folder the explorer of this window has.
pub fn set_folder(window: HWND, folder: Option<&Path>) {
    unsafe {
        let _ = match folder {
            Some(folder) => SetPropW(window, FOLDER, Some(HANDLE(number_of(folder) as _))),
            None => RemovePropW(window, FOLDER).map(drop),
        };
    }
}

/// All windows of the program, and the family of each.
fn windows() -> Vec<(HWND, usize)> {
    let mut windows = Vec::<(HWND, usize)>::new();
    unsafe {
        while let Ok(window) = FindWindowExW(None, windows.last().map(|last| last.0), w!("Stryk"), None) {
            windows.push((window, GetPropW(window, FAMILY).0 as usize));
        }
    }
    windows
}

/// Others of the family wait until this is dropped.
pub struct Lock {
    mutex: HANDLE,
    is_mine: bool,
}

impl Lock {
    fn new(name: &str, patience: u32) -> Option<Lock> {
        unsafe {
            let mutex = CreateMutexW(None, false, &HSTRING::from(name)).ok()?;
            let is_mine = matches!(WaitForSingleObject(mutex, patience), WAIT_OBJECT_0 | WAIT_ABANDONED);
            Some(Lock { mutex, is_mine }).filter(|lock| lock.is_mine)
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            if self.is_mine {
                let _ = ReleaseMutex(self.mutex);
            }
            let _ = CloseHandle(self.mutex);
        }
    }
}

/// The user turned to this window.
pub fn was_used(window: HWND) {
    unsafe {
        let _ = SetPropW(window, USED, Some(HANDLE(GetTickCount64() as _)));
    }
}

/// The files in a `WM_COPYDATA` message from another program of the family.
pub fn received(lparam: LPARAM) -> Option<Vec<PathBuf>> {
    let data = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() }?;
    if data.dwData != PATHS || data.lpData.is_null() {
        return None;
    }
    // It may be at any address.
    let bytes = unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
    let text: Vec<_> = bytes.chunks_exact(2).map(|unit| u16::from_ne_bytes([unit[0], unit[1]])).collect();
    Some(unpack(&text))
}

/// Every path ends with a zero, which none of them can have.
fn pack(files: &[PathBuf]) -> Vec<u16> {
    files.iter().flat_map(|file| file.as_os_str().encode_wide().chain([0])).collect()
}

fn unpack(text: &[u16]) -> Vec<PathBuf> {
    text.split(|unit| *unit == 0).filter(|path| !path.is_empty()).map(|path| OsString::from_wide(path).into()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_arrive_as_they_were() {
        let files = [PathBuf::from("C:\\notes\\plan b.md"), OsString::from_wide(&[0x43, 0x3A, 0xD800, 0x65E5]).into()];
        assert_eq!(unpack(&pack(&files)), files);
        assert!(unpack(&[]).is_empty());
    }

    #[test]
    fn only_the_same_settings_and_rights_make_a_family() {
        let one = Family::of("c:\\settings", false);
        assert!(one == Family::of("c:\\settings", false));
        assert!(one != Family::of("c:\\others", false) && one != Family::of("c:\\settings", true));
        assert_eq!(one.0 & !ADMIN, Family::of("c:\\settings", true).0 & !ADMIN);
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        let number = |path: &str| number_of(Path::new(path));
        assert_eq!(number("D:\\Work\\App"), number("d:\\work\\app\\"));
        assert_ne!(number("D:\\work\\app"), number("D:\\work"));
        assert_ne!(number("D:\\work"), 0);
    }

    #[test]
    fn only_one_at_a_time_has_the_lock() {
        let family = Family::of("a folder only for this test", false);
        let lock = family.lock(0);
        assert!(lock.is_some());
        assert!(std::thread::spawn(move || family.lock(0).is_none()).join().unwrap());
        drop(lock);
        assert!(std::thread::spawn(move || family.lock(0).is_some()).join().unwrap());
    }
}
