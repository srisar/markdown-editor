use mdcore::links::*;
use std::path::{Path, PathBuf};

fn link(href: &str) -> Target {
    classify(Some(Path::new(r"C:\docs")), href)
}
fn image(src: &str) -> Option<PathBuf> {
    image_path(Some(Path::new(r"C:\docs")), src)
}

#[test]
fn web_and_mail_links_open_externally() {
    for href in ["https://x.y/a?b#c", "HTTP://x.y", "mailto:a@b.c"] {
        assert_eq!(link(href), Target::Web(href.into()));
    }
}

#[test]
fn anchors_stay_in_the_document() {
    assert_eq!(link("#caf%C3%A9"), Target::Anchor("café".into()));
}

#[test]
fn local_documents_open_in_the_editor() {
    assert_eq!(link("sub/a%20b.md#part"), Target::Document(r"C:\docs\sub/a b.md".into()));
    assert_eq!(link("NOTES.TXT"), Target::Document(r"C:\docs\NOTES.TXT".into()));
    assert_eq!(classify(None, "a.md"), Target::Blocked);
}

#[test]
fn everything_else_is_blocked() {
    for href in [
        "evil.exe", "javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", "ms-settings:",
        r"\\server\share\a.md", "//server/share/a.md", "file://server/share/a.md", r"\\?\C:\a.md",
        "%5C%5Cserver/share/a.md", "a.md:hidden.exe", "",
    ] {
        assert_eq!(link(href), Target::Blocked, "{href}");
    }
}

#[test]
fn local_images_resolve() {
    assert_eq!(image("img/a%20b.png?raw=true"), Some(r"C:\docs\img/a b.png".into()));
    assert_eq!(image("D:/x.png"), Some("D:/x.png".into()));
    assert_eq!(image("file:///D:/x.png"), Some("D:/x.png".into()));
    assert_eq!(image("100%.png"), Some(r"C:\docs\100%.png".into()));
}

#[test]
fn images_never_reach_the_network() {
    for src in [
        "https://x.y/a.png", "//x.y/a.png", r"\\server\a.png", r"\/server/a.png", "%5C%5Cserver/a.png",
        "file://server/a.png", "file:////server/a.png", r"\\?\UNC\server\a.png", "data:image/png;base64,AA",
    ] {
        assert_eq!(image(src), None, "{src}");
    }
}

#[test]
fn documents_on_a_share_can_use_their_own_images() {
    let base = Path::new(r"\\server\docs");
    assert_eq!(image_path(Some(base), "a.png"), Some(r"\\server\docs\a.png".into()));
}
