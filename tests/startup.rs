//! Starts the real program and checks that it draws the editor and the preview.
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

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
