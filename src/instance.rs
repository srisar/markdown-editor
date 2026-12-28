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

/// Properties of a window: what it has in common with others, and when it was last used.
const FAMILY: PCWSTR = w!("StrykFamily");
const USED: PCWSTR = w!("StrykUsed");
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
        // FNV-1a, which stays the same in every version of the program.
        let mut hash = 0xCBF2_9CE4_8422_2325u64;
        for byte in folder.bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(0x100_0000_01B3);
        }
        // A property that is 0 looks like none.
        Family(hash as usize & !ADMIN | 1 | if is_admin { ADMIN } else { 0 })
    }

    /// The window becomes one of the family.
    pub fn join(self, window: HWND) {
        unsafe {
            let _ = SetPropW(window, FAMILY, Some(HANDLE(self.0 as _)));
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

    /// Gives files to the window that was last used, and shows it. Returns false if there is none that takes them.
    pub fn hand_over(self, files: &[PathBuf]) -> bool {
        let Some(window) = self.last_used() else { return false };
        let text = pack(files);
        let data = COPYDATASTRUCT {
            dwData: PATHS,
            cbData: size_of_val(&text[..]) as u32,
            lpData: text.as_ptr().cast_mut().cast(),
        };
        let mut taken = 0;
        unsafe {
            SendMessageTimeoutW(
                window, WM_COPYDATA, WPARAM(0), LPARAM(&raw const data as isize), SMTO_ABORTIFHUNG, PATIENCE,
                Some(&mut taken),
            );
            if taken == 0 {
                return false;
            }
            if IsIconic(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_RESTORE);
            }
            // This program was just started by the user, and so it may do that. A dialog comes with its window.
            let _ = SetForegroundWindow(GetLastActivePopup(window));
        }
        true
    }

    /// Whether there is a window with the same settings, run as administrator or not.
    pub fn has_window(self) -> bool {
        windows().iter().any(|(_, family)| family & !ADMIN == self.0 & !ADMIN)
    }

    fn last_used(self) -> Option<HWND> {
        let own = windows().into_iter().filter(|(_, family)| *family == self.0);
        own.map(|(window, _)| window).max_by_key(|window| unsafe { GetPropW(*window, USED) }.0 as usize)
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
    fn only_one_at_a_time_has_the_lock() {
        let family = Family::of("a folder only for this test", false);
        let lock = family.lock(0);
        assert!(lock.is_some());
        assert!(std::thread::spawn(move || family.lock(0).is_none()).join().unwrap());
        drop(lock);
        assert!(std::thread::spawn(move || family.lock(0).is_some()).join().unwrap());
    }
}
