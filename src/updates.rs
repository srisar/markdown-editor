//! The window that looks for a newer version. It only asks when the user opens it, and sends nothing about them.
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, channel};

use mdcore::update::{is_newer, version_in};
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;

const HOST: PCWSTR = w!("github.com");
const LATEST: PCWSTR = w!("/srisar/markdown-editor/releases/latest");
/// Where the user can download it. It leads on to the page of the newest version. Asking for that has no limit, which
/// GitHub's service for programs does have, for everybody behind the same address together.
const PAGE: PCWSTR = w!("https://github.com/srisar/markdown-editor/releases/latest");

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const DOWNLOAD: i32 = 10;
/// Not a control: the answer is there.
const ANSWERED: i32 = 11;

const WIDTH: i32 = 420;
const HEIGHT: i32 = 150;
const PAD: i32 = 20;
const BUTTON: i32 = 96;

/// How long to wait for each step, in milliseconds.
const PATIENCE: i32 = 8_000;
/// How often to try. A connection that hangs is better started again than waited for.
const TRIES: usize = 3;

struct Updates {
    lines: [HWND; 2],
    answer: Receiver<Result<(u32, String)>>,
    close: HWND,
    download: HWND,
    /// Whether there is something to download, which makes that the button for Enter.
    newer: RefCell<bool>,
}

pub fn show(owner: HWND, look: Look) -> Result<()> {
    let dialog = Dialog::new(owner, look, "Check for updates", WIDTH, HEIGHT)?;
    let line = |text: &str, row: i32| dialog.label(text, PAD, PAD - 6 + row * 26, WIDTH - 2 * PAD);
    let lines = [line("Looking for a newer version…", 0)?, line("", 1)?];
    let (top, right) = (HEIGHT - PAD - FIELD, WIDTH - PAD - BUTTON);
    let download = dialog.button(DOWNLOAD, "Open the download page", PAD, top, 190)?;
    let close = dialog.button(IDCANCEL.0, "Close", right, top, BUTTON)?;
    unsafe {
        let _ = ShowWindow(download, SW_HIDE);
    }
    let (sender, answer) = channel();
    let window = dialog.window().0 as usize;
    std::thread::spawn(move || {
        // The window can be closed by now; then nobody listens any more.
        if sender.send(ask(|| get(HOST, LATEST))).is_ok() {
            let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_COMMAND, WPARAM(ANSWERED as usize), LPARAM(0)) };
        }
    });
    let updates = Updates { lines, answer, close, download, newer: RefCell::new(false) };
    dialog.run(&updates, close);
    Ok(())
}

/// What to tell about an answer, and whether there is a newer version. `None` if there is nothing to download.
fn told(answer: &Result<(u32, String)>) -> ([String; 2], Option<bool>) {
    let failed = |why: &str| (["Couldn't look for a newer version.".to_string(), why.to_string()], Some(false));
    match answer {
        Ok((301 | 302, address)) => match version_in(address) {
            Some(version) if is_newer(version, VERSION) => {
                ([format!("Version {version} is available."), format!("You have version {VERSION}.")], Some(true))
            }
            Some(_) => (["You have the newest version.".to_string(), format!("It is version {VERSION}.")], None),
            None => failed("There is no release yet."),
        },
        Ok((404, _)) => failed("The releases can't be seen without signing in to GitHub."),
        Ok((status, _)) => failed(&format!("GitHub answered with error {status}.")),
        Err(_) => failed("Is this computer connected to the internet?"),
    }
}

impl Content for Updates {
    fn role(&self, id: i32) -> Role {
        if id == DOWNLOAD && *self.newer.borrow() { Role::Main } else { Role::Normal }
    }

    fn default_button(&self) -> i32 {
        if *self.newer.borrow() { DOWNLOAD } else { IDCANCEL.0 }
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        match id {
            ANSWERED => {
                let Ok(answer) = self.answer.try_recv() else { return };
                let (texts, page) = told(&answer);
                self.newer.replace(page == Some(true));
                unsafe {
                    for (line, text) in self.lines.iter().zip(&texts) {
                        let _ = SetWindowTextW(*line, &HSTRING::from(text));
                    }
                    if page.is_some() {
                        let _ = ShowWindow(self.download, SW_SHOW);
                    }
                    let _ = SetFocus(Some(if page == Some(true) { self.download } else { self.close }));
                }
            }
            DOWNLOAD => {
                unsafe { ShellExecuteW(Some(dialog.window()), w!("open"), PAGE, None, None, SW_SHOWNORMAL) };
                dialog.close();
            }
            _ if id == IDCANCEL.0 => dialog.close(),
            _ => {}
        }
    }
}

/// Something of WinHTTP that has to be closed.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Handle> {
        if handle.is_null() { Err(Error::from_thread()) } else { Ok(Handle(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Tries until there is an answer, whatever that is.
fn ask<T>(get: impl Fn() -> Result<T>) -> Result<T> {
    (1..TRIES).find_map(|_| get().ok()).map_or_else(get, Ok)
}

/// Asks for a page over HTTPS: the status, and the address that it leads on to.
fn get(host: PCWSTR, path: PCWSTR) -> Result<(u32, String)> {
    unsafe {
        // GitHub wants every program to have a name.
        let name = w!("Markdown-Editor");
        let session = Handle::new(WinHttpOpen(name, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE)?;
        let server = Handle::new(WinHttpConnect(session.0, host, INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let ask = WinHttpOpenRequest(server.0, w!("GET"), path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE);
        let request = Handle::new(ask)?;
        // The address is all there is to know.
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_le_bytes()))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let (mut status, mut size) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let to = Some((&raw mut status).cast());
        WinHttpQueryHeaders(request.0, what, None, to, &mut size, std::ptr::null_mut())?;
        let (mut address, mut size) = ([0u16; 1024], 2048u32);
        let to = Some(address.as_mut_ptr().cast());
        let found = WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, None, to, &mut size, std::ptr::null_mut());
        let len = if found.is_ok() { size as usize / 2 } else { 0 };
        Ok((status, String::from_utf16_lossy(&address[..len])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tell(status: u32, text: &str) -> (String, Option<bool>) {
        let ([first, _], page) = told(&Ok((status, text.to_string())));
        (first, page)
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        let (text, page) = tell(302, "https://github.com/a/b/releases/tag/v999.0.1");
        assert_eq!((text.as_str(), page), ("Version 999.0.1 is available.", Some(true)));
        let same = format!("https://github.com/a/b/releases/tag/v{VERSION}");
        assert_eq!(tell(302, &same), ("You have the newest version.".to_string(), None));
        assert_eq!(tell(302, "https://github.com/a/b/releases/tag/v0.0.1").1, None);
    }

    #[test]
    fn everything_else_is_a_failure_with_a_way_on() {
        let failures = [tell(404, ""), tell(429, ""), tell(500, ""), tell(200, ""), tell(302, "https://github.com/a/b/releases")];
        assert!(failures.iter().all(|(text, page)| text.starts_with("Couldn't") && *page == Some(false)));
        assert_eq!(told(&Err(Error::from_hresult(E_FAIL))).1, Some(false));
    }

    #[test]
    fn a_connection_that_fails_is_tried_again() {
        let after = |failures: usize| {
            let tries = std::cell::Cell::new(0);
            let answer = ask(|| {
                tries.set(tries.get() + 1);
                if tries.get() > failures { Ok(()) } else { Err(Error::from_hresult(E_FAIL)) }
            });
            (answer.is_ok(), tries.get())
        };
        assert_eq!([after(0), after(1), after(2), after(9)], [(true, 1), (true, 2), (true, 3), (false, 3)]);
    }

    /// Needs the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn github_answers() {
        let (status, address) = ask(|| get(HOST, w!("/rust-lang/rust/releases/latest"))).unwrap();
        assert_eq!(status, 302, "{address}");
        assert!(version_in(&address).is_some_and(|version| is_newer(version, "1.80.0")), "{address}");
        assert_eq!(ask(|| get(HOST, w!("/rust-lang/there-is-nothing-here/releases/latest"))).unwrap().0, 404);
        assert!(get(w!("there-is-nothing-here.invalid"), w!("/")).is_err());
    }
}
