//! Decides what a link or image in a document is allowed to reach.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A heading or footnote in this document.
    Anchor(String),
    /// Safe to hand to the browser or mail program.
    Web(String),
    /// A local text document to open in the editor.
    Document(PathBuf),
    /// Anything else, including programs and unknown schemes: never opened.
    Blocked,
}

/// Whether a file is markdown, going by its name.
pub fn is_markdown(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    matches!(extension.as_str(), "md" | "markdown" | "mdown" | "mkd")
}

pub fn classify(base: Option<&Path>, href: &str) -> Target {
    if let Some(anchor) = href.strip_prefix('#') {
        return Target::Anchor(percent_decode(anchor));
    }
    let lower = href.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme)) {
        return Target::Web(href.to_string());
    }
    let path = href.split('#').next().and_then(|path| local_path(base, path));
    let is_document = |path: &PathBuf| {
        is_markdown(path) || path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("txt"))
    };
    path.filter(is_document).map_or(Target::Blocked, Target::Document)
}

/// The local file an image refers to. Web and network-share addresses give `None`:
/// showing a document must not contact other computers.
pub fn image_path(base: Option<&Path>, src: &str) -> Option<PathBuf> {
    local_path(base, src.split(['?', '#']).next()?)
}

fn local_path(base: Option<&Path>, address: &str) -> Option<PathBuf> {
    let address = percent_decode(address);
    let is_file_url = address.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("file:///"));
    let path = if is_file_url { &address[8..] } else { &address };
    let slash = |at: usize| matches!(path.as_bytes().get(at), Some(b'/' | b'\\'));
    if path.is_empty() || (slash(0) && slash(1)) {
        return None;
    }
    let bytes = path.as_bytes();
    let has_drive = bytes[0].is_ascii_alphabetic() && bytes.get(1) == Some(&b':') && slash(2);
    // Any other colon is a scheme (`javascript:`) or a hidden stream (`a.md:b.exe`).
    if path[if has_drive { 2 } else { 0 }..].contains(':') {
        return None;
    }
    match (has_drive, is_file_url) {
        (true, _) => Some(path.into()),
        // `file:////server/x` names a network share.
        (false, true) => None,
        (false, false) => Some(base?.join(path)),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| (*bytes.get(at)? as char).to_digit(16);
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}
