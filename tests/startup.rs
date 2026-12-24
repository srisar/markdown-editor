//! Starts the real program and checks that it draws the editor and the preview.
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Runs until both panes are drawn and returns the times it reports.
fn start(name: &str, file: Option<&Path>) -> Vec<f64> {
    let folder = std::env::temp_dir().join(format!("mdeditor-start-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let report = folder.join("report.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_markdown-editor"))
        .arg("--measure-startup")
        .arg(&report)
        .args(file)
        .env("MARKDOWN_EDITOR_CONFIG", &folder)
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("the editor did not finish drawing");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "the editor stopped with {status}");
    let times = std::fs::read_to_string(&report).expect("no report was written");
    std::fs::remove_dir_all(folder).unwrap();
    times.split_whitespace().map(|time| time.parse().unwrap()).collect()
}

#[test]
fn starts_without_a_file() {
    assert_eq!(start("empty", None).len(), 2);
}

#[test]
fn draws_a_document_that_uses_every_feature() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/everything.md");
    let times = start("everything", Some(&file));
    assert!(times.iter().all(|&time| time > 0.0), "{times:?}");
}

/// Installers and Windows itself ask programs to close this way, for example to update them.
#[test]
fn closes_when_an_update_asks_it_to() {
    let folder = std::env::temp_dir().join(format!("mdeditor-end-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_markdown-editor"))
        .env("MARKDOWN_EDITOR_CONFIG", &folder)
        .spawn()
        .unwrap();
    let started = Instant::now();
    let window = loop {
        if let Some(window) = window_of(child.id()) {
            break window;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no window appeared");
        std::thread::sleep(Duration::from_millis(20));
    };
    let agreed = unsafe {
        let agreed = SendMessageW(window, WM_QUERYENDSESSION, None, None);
        SendMessageW(window, WM_ENDSESSION, Some(WPARAM(1)), None);
        agreed
    };
    let asked = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if asked.elapsed() > Duration::from_secs(5) {
            child.kill().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let saved = folder.join("settings.txt").exists();
    std::fs::remove_dir_all(folder).unwrap();
    assert_eq!(agreed.0, 1);
    assert!(status.expect("it stayed open").success());
    assert!(saved, "settings were not saved");
}

/// The visible main window of a process.
fn window_of(process: u32) -> Option<HWND> {
    let mut window = None;
    loop {
        window = Some(unsafe { FindWindowExW(None, window, w!("MarkdownEditor"), None) }.ok()?);
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window?, Some(&mut owner)) };
        if owner == process && unsafe { IsWindowVisible(window?) }.as_bool() {
            return window;
        }
    }
}
